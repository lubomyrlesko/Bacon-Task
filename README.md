<p align="center">
  <img src="assets/logo.svg" width="84" height="84" alt="Bacon Task logo">
</p>
<h1 align="center">Bacon Task</h1>
<p align="center"><strong>Record. Replay. Repeat.</strong></p>

Bacon Task records mouse and keyboard actions on Windows and replays them at their original rhythm or a speed you choose. Compose several recordings into a sequence, pin the controls above another app, or hide the window during playback to leave click targets clear.

**Recordings can include passwords and other sensitive keystrokes.** During an active recording, Bacon Task also accepts input from on-screen keyboards and other applications. Stop recording before entering sensitive information. Check the target window before playing anything, and only play files you trust. A macro can click buttons, type and run shortcuts with your current Windows permissions.

## Run the portable build

1. Download `BaconTask.exe` from [GitHub Releases](https://github.com/lubomyrlesko/Bacon-Task/releases) to a local folder on Windows 10 or 11 x64.
2. Run it as a regular user. The app needs a working OpenGL graphics driver. No installer, sign-in or network connection is required to run it.
3. Open an empty text document. Press **F8**, type a short test phrase and press **F8** again. The time before your first action is part of the recording.
4. Put the caret on a new line in that document and press **F9**. The default two-second countdown gives you time to check the destination. Press **F12** to stop.
5. Click the recording name to rename it. Use the disk icon to save a `.bacon` file and the folder icon to open it again.

The portable build is unsigned. There is no background service, auto-start entry, telemetry or cloud storage. The executable runs independently of the source tree. Preferences and the eight most recent file paths are stored in `%LOCALAPPDATA%\BaconTask\settings.json`. Recordings stay in memory until you choose where to save them.

## Controls

| Default | Operation |
| --- | --- |
| F8 | Start or finish recording |
| F9 | Play the loaded macro or sequence |
| F10 | Pause or resume playback, including countdowns |
| F12 | Stop the active session |

Use **Settings → Global shortcuts → Apply shortcuts** to choose individual function keys from F1 through F24. Duplicate assignments and registration conflicts are reported. [Windows reserves F12 for debugging](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey). Bacon Task handles it with a temporary keyboard hook during an active session. Choose another stop key if a debugger or another tool intercepts F12.

- **Cycles** counts complete runs. Set it to 20 with an **Interval** of 30 sec for twenty runs separated by nineteen waits. **Infinite** runs until you stop it.
- **Speed** offers 0.25×, 0.5×, 1×, 1.5×, 2× and 5×. It changes recorded timing only. Explicit waits, cycle intervals and start delay use wall-clock durations, excluding time paused.
- **Sequence editor** starts with the current recording, if any. Add saved macros, waits and repeated macros. Change a macro, drag or type a duration or count, move blocks with the arrows and remove them with ×. Choose **Done** to return to the main controls. Use **New** for a blank sequence.
- **Game compatibility (Raw Input mouse)** in Settings uses an alternative physical mouse input path during recording. Enable it if the standard Windows mouse hook misses events when another application has focus. It uses the current desktop cursor position; software-generated mouse actions may not be recorded in this mode. Keyboard and playback are unchanged, and the same `.bacon` format is used.
- **Pin** keeps the window above ordinary windows. The diagonal arrows toggle compact mode. Settings offers 50–100% opacity and an option to hide the window during playback. When minimizing to the tray is enabled, click the Bacon Task tray icon to restore the window.
- **Status** uses gray for Idle, red for Recording, green for Playing, orange for Waiting and yellow for Paused. The application shows elapsed time, events, completed cycles and the remaining wait. The bar measures events completed across planned cycles, or within the current cycle for an infinite run.

## Build from source

Use a Windows x64 machine with stable [Rust MSVC](https://rustup.rs/) and Visual Studio Build Tools with **Desktop development with C++** and a Windows SDK. The first Cargo build downloads dependencies. Open PowerShell in the repository root.

```powershell
rustup default stable-x86_64-pc-windows-msvc
rustup component add rustfmt clippy
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
.\target\release\BaconTask.exe
```

The x64 MSVC target uses the static CRT. The build script invokes the SDK resource compiler to embed the icon, version information, user-level execution policy and per-monitor DPI manifest. The source files already include the icon. To regenerate it after changing the SVG geometry, update and run `tools\icons.ps1` with PowerShell on Windows.

## Operating limits

- Windows [can block injected input](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput) across integrity levels. Secure desktops, elevated targets and applications that reject injected input may not accept playback. Bacon Task does not bypass those restrictions.
- Playback follows the foreground window, keyboard layout and desktop coordinates. It does not identify controls by name. A display-layout warning appears if recorded monitors differ from your current layout. Coordinates scale across the virtual desktop. Check the new targets before continuing.
- Keep the same display arrangement and keyboard layout throughout a session. Avoid holding physical keys while playing. During a pause, inputs already held by the macro stay down until resume or stop.
- Windows scheduling affects timing. Input cleanup is attempted after stop, errors, normal completion and graceful shutdown. A forced process kill, a blocked input desktop or a system failure can prevent cleanup. Release affected physical keys if needed.
- Files use UTF-8 JSON. They are readable and unencrypted. Store them in a private local folder. Opening a document never starts playback.

See the [format and architecture](docs/architecture.md), [Windows verification checklist](docs/testing.md), [contribution guide](CONTRIBUTING.md) and [changelog](CHANGELOG.md).

## License status

A project license has not been selected. No open-source license is granted by this repository yet. Third-party dependencies retain their own licenses.
