# Changelog

## Unreleased

### Fixed

- Avoid hit-testing unrelated Windows applications during global mouse recording. The recorder still excludes its own controls and captures drag motion across its window.
- Refresh the recording event count while another application has focus.

### Added

- Optional Game compatibility (Raw Input mouse) recording mode for physical mouse events when another application has focus. The normal recorder, shortcut handling and file format are retained.

- Optional local input diagnostics comparing mouse hook/raw packets, candidate/stored events and independent physical mouse state polling during focus changes.

### Tests

- Added Raw Input packet translation and device registration flag checks.
- Added regressions for external clicks, scrolls, drag continuity and limiting window hit-tests to Bacon Task's bounds.

## 0.1.1

### Fixed

- Session shortcuts and recording now accept input from software keyboards and other applications. Bacon Task still excludes its own replay events and control keys from recordings.
- Unicode packets retain the full UTF-16 code unit during validation. Recording matches key releases to the corresponding scan value.

### Tested

- Added regression tests for replay filtering, software shortcuts, mouse input and Unicode packets.
- Verified recording, playback, pause, resume and emergency stop with Windows 11 Notepad. See the [test report](docs/testing.md#notepad-on-windows-11).

## 0.1.0 — Development build

### Added

- Windows x64 application with native input recording and timed playback.
- Six speed presets, finite and infinite cycles, start delay, intervals and interruptible pause.
- Configurable function keys with conflict reporting and a separate control thread.
- Sequence editing with embedded recordings, waits and counted repeats.
- Version 1 JSON documents, local settings, recent files and display-layout checks.
- Pinned and compact views, adjustable opacity, optional hiding during playback and notification-area restoration.
- SVG, PNG and multi-resolution ICO assets, executable resources and a Windows build workflow.

