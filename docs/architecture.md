# Architecture and file format

## Threads and responsibilities

| Module | Responsibility |
| --- | --- |
| `ui` | egui views, English labels, document editing, mutually exclusive session state and preferences |
| `ui/files.rs` | Background file dialogs and serialized I/O jobs |
| `recorder.rs` | Monotonic event deltas and matching presses and releases |
| `playback.rs` | Deadlines, pause clock, cancellation, progress and held-input cleanup |
| `sequence.rs` | Versioned documents, ordered blocks, repeat counts, validation and coordinate mapping |
| `hotkeys.rs` | Shortcut validation and mapping from function keys to commands |
| `native` | windows-rs low-level bindings for the message loop, hooks, input, displays, window styles, dialogs and tray |
| `config.rs`, `storage.rs` | Preference defaults, range checks, bounded JSON reads and file replacement |

The UI owns one session at a time. A recording starts from Idle and returns there when finished. Playback switches between Playing and Waiting. Pause freezes the underlying playback clock and exposes Paused without discarding the active deadline. Stop signals the condition variable, including during a long wait. The UI only returns to Idle after the control thread reports completion.

Idle shortcuts use Windows thread registrations. The control thread temporarily replaces them with session hooks so it can intercept a stop key even when modifiers are down. It only installs the mouse hook during recording. During playback the keyboard callback filters shortcut keys and stores no recorded input.

Bacon Task tags its own playback and cleanup events in `dwExtraInfo`. The hooks skip these packets before shortcut handling and recording. This lets users operate session controls from a software keyboard. During ordinary explicit recording, the recorder accepts software input from other applications and excludes app controls, clicks over the tray icon's captured rectangle and unmatched releases. The opt-in Raw Input mouse mode uses the control service's hidden message window with RIDEV_INPUTSINK instead of installing WH_MOUSE_LL. It decodes physical mouse movement, buttons and wheels into the same document events using the current desktop cursor position. Only explicit recording registers the device; the service restores its previous mouse registration on stop. Keyboard shortcuts, keyboard recording and playback continue to use their existing implementations. All callbacks forward ordinary events down the hook chain.

On playback the control thread sends stop and pause directly to the shared clock, independently of the egui frame loop. The playback worker releases the clock lock before calling Windows. It schedules each event from the current track's monotonic start and accumulated microseconds. It never expands a repeated block into duplicate event arrays. A press enters the cleanup list only after successful injection. Pending releases are sent in reverse order when a track ends or execution stops. An unsuccessful release is retried during cleanup.

## Version 1 documents

A `.bacon` document is a single UTF-8 JSON object. The following example describes a pointer movement on one display.

```json
{
  "version": 1,
  "name": "Move to center",
  "created_unix_s": 1700000000,
  "content": {
    "macro": {
      "track": {
        "desktop": { "x": 0, "y": 0, "width": 1920, "height": 1080 },
        "monitors": [
          { "x": 0, "y": 0, "width": 1920, "height": 1080 }
        ],
        "events": [
          {
            "delay_us": 250000,
            "action": { "type": "move", "x": 960, "y": 540 }
          }
        ]
      }
    }
  }
}
```

The first event delay starts at the beginning of recording. Each later delay is relative to the preceding stored event. Coordinates use signed physical pixels in the recorded virtual desktop. The manifest declares per-monitor DPI awareness. Absolute mouse packets use the full Windows virtual desktop.

| Action type | Additional fields |
| --- | --- |
| `move` | `x`, `y` |
| `button` | `x`, `y`, `button` (`left`, `middle`, `right`, `x1`, `x2`), `down` |
| `wheel` | `x`, `y`, signed `delta`, `horizontal` |
| `key` | Virtual key `vk`, scan code `scan`, `extended`, `down` |

For `VK_PACKET` (231), `scan` contains one UTF-16 code unit. The recorder matches releases by virtual key, scan value and extended flag. Playback sends these packets with `KEYEVENTF_UNICODE`.

For a sequence, the content object contains `sequence` with an ordered `blocks` array. Each entry has one key.

| Key | Object contents |
| --- | --- |
| `play` | `name` and an embedded `track` |
| `repeat` | `name`, an embedded `track` and positive `count` |
| `wait` | `duration` containing positive `value` and `unit` of `seconds`, `minutes` or `hours` |

Sequences contain snapshots. Moving or editing an original recording will not change a saved sequence. Use **Change** to replace a block. Start delay, playback speed, outer cycle count and interval belong to local preferences. A file cannot enable infinite playback on load.

## Limits and failure handling

- Maximum 256 MiB per file, 1,000,000 stored events and 1,024 blocks. At least one macro is required. Nested sequences are not accepted.
- Count and interval fields allow up to 999,999 units. Start delay allows 0–86,400 seconds. A single recorded delta may span up to 365 days.
- Files with invalid JSON, unknown document fields, incompatible versions or invalid event data are rejected. The current document remains available after a failed open.
- Writes serialize to a new temporary file in the destination directory. The file is flushed and synced before replacement. Interrupted writes can leave a temporary file with sensitive data. Handle it as carefully as the original.
- Closing normally signals cancellation and joins the workers. The OS may prevent input release after an integrity change or forced termination.
