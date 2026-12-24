# Windows verification

## Automated checks

Run the standard [build checks](../README.md#build-from-source) in the repository root. Tests use synthetic data and a local event log for playback assertions. They cover timing at all six rates, interruption of long waits, pause continuity, cleanup after failure, repeat ordering, file replacement, validation and Win32 packet fields.

On an interactive Windows desktop, close any running copy of Bacon Task and run the additional native checks.

```powershell
cargo test --locked -- --include-ignored
```

These checks create an invisible test window, exercise topmost and opacity flags, briefly reserve F20–F23 for conflict testing and start the Windows playback control service. They cancel playback during the initial countdown. They do not record user input or deliver macro events to other applications.

## Notepad on Windows 11

The 0.1.1 Release build ran on Windows 11 x64 with one 2560 × 1440 display. Desktop automation sent keystrokes and pointer actions to the real Notepad window. Notepad had focus when the global shortcuts were used. The checks used disposable text and saved recordings.

| Action | Observed result |
| --- | --- |
| Press F8, type `Bt7` with Shift, then press F8 | The saved file contained eight key events. There were four presses and four releases for Shift, B, T and 7. Both F8 presses were excluded. |
| Add a space, then press F9 at 5× | Notepad showed `Bt7 Bt7`. The app returned to Idle with one completed cycle. |
| Play at 1× and press F10 after the first letter | Text, elapsed time and progress stayed fixed at the pause. A second F10 appended only `t7`. |
| Press F12 after the first letter during another run | The app returned to Idle with zero completed cycles. No trailing `t7` appeared after its scheduled time. |
| Set a nine-second start delay and press F12 before the first event | Notepad remained unchanged. The run ended with zero completed cycles. |
| Enable Infinite with a 12-hour interval | After one cycle, F10 paused the countdown. F12 ended the paused run. In a separate run F12 also stopped the running countdown. Both ended with one completed cycle. |
| Restart, open the saved recording from Recent and press F9 in a blank tab | Notepad displayed `Bt7`. |
| Start at column one, record a click past the end of the line and type `m`. Finish with F12 | The file contained a pointer move, left button down and up, and M down and up. After returning to column one, replay appended another `m`. The saved Notepad file contained exactly `Bt7mm`. |

After adding regression tests, all 30 tests passed including the two opt-in Windows checks. Formatting and Clippy passed with warnings treated as errors. A byte comparison of the rebuilt Release executable against the tested build found differences only in PE timestamps and the CodeView identifier.

These checks covered interruption of a 12-hour wait without waiting for it to expire. Physical input devices, Windows 10, mixed-DPI displays and long-duration timing remain unverified. The checklist below covers additional release scenarios.

## Input diagnostics

If mouse capture stops on focus changes, enable Collect input diagnostics in Settings (with or without Game compatibility). Start a short recording, focus the affected application, make several physical clicks, stop, return to Settings and select Copy input diagnostic report. The report contains cumulative counts from the control thread and an independent physical mouse state polling thread, foreground process IDs, and registration recovery/error counters. No key values, cursor coordinates or window titles are included. The polling observer runs only during a diagnostics-enabled recording and does not inject or record playback events. Very short clicks can be missed by polling.

## Manual release checklist

Use disposable local documents and a harmless test target. Do not use passwords or production data. Repeat on Windows 10 and Windows 11 x64. Mark a case passed only after observing the outcome.

| Scenario | Expected result |
| --- | --- |
| Start the executable from an otherwise empty directory | The window, taskbar and tray show the Bacon Task icon. No installer is needed. |
| In a blank editor, use F8, type a test phrase with Shift, then press F8 | Recording ends. Replaying into a fresh blank document reproduces the phrase without control keys. |
| Pin Bacon Task, start recording from its Record button, click another non-elevated app, type and scroll, then stop with F8 | The recording count updates while Bacon Task is unfocused; the saved macro contains the external clicks and keyboard input, not Bacon Task controls. |
| Enable Game compatibility (Raw Input mouse), pin Bacon Task, focus a game or another application, then click five times, move the cursor, scroll and stop | The saved file contains five mouse button down/up pairs plus the recorded movement and scrolling. Switching focus does not interrupt recording; Bacon Task controls and the F8 stop remain excluded. |
| Turn Game compatibility off and repeat the Notepad test | Ordinary mouse-hook recording still works. Raw Input registration is no longer active. |
| Repeat with Pin off and a second app covering part of Bacon Task | Input in the covering app is captured; clicks on exposed Bacon Task controls are excluded. |
| Drag from outside Bacon Task across its window and release | All movement and the release are captured, including the portion over Bacon Task. |
| Record a drag and clicks on a disposable drawing surface | Movement, down and up events retain their order. The Stop click does not replay. |
| Record vertical and horizontal scrolling and available side buttons | Both wheel directions and side-button identities are preserved in JSON. |
| Play at each speed and test finite cycles | The text or drawing repeats the requested number of times. The final cycle has no trailing interval. |
| Pause in a track, a start delay, a sequence wait and a cycle gap | Time and progress freeze. Resume continues from the same event or remaining wait. |
| Set Infinite and an interval of 12 hours, then press F12 during the pause | Playback ends immediately. No further cycle starts. |
| Hold a recorded key or button, then stop or close normally mid-play | No generated input remains held in the test target. |
| Assign the same key twice or use a key registered by another app | A conflict is shown. Earlier working assignments remain available. |
| Add one macro, a wait, a repeated second macro and a final wait | Reordering, replacement and removal work. Saved sequences play without their source files. |
| Pin, change opacity, use compact mode, minimize and click the tray icon | The controls restore. Pinning does not pull focus away from the target. Restart preserves preferences. |
| Enable hiding and play a macro with a target under the app | The target is accessible during playback and the window returns after completion. |
| Use a second display to the left of the primary at a different scale | Negative coordinates map to the expected target. A changed layout triggers a warning before replay. |
| Open invalid, truncated and newer-version documents | The app reports an error without discarding the current document. |
| Run a long recording and multiple playback hours | Observe CPU, memory, drift, responsiveness and clean shutdown. |

A test on a single desktop cannot establish compatibility across keyboard layouts, display drivers, privilege boundaries and versions of Windows. Record those conditions with the results.
