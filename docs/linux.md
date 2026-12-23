# Bacon Task on Linux X11

This branch is for testing on x86_64. The binary is built on Ubuntu 24.04 with the same Rust sources and logo as Windows. There is no Wayland input backend.

## Run

1. At login choose the Xorg session from the gear menu. Check that `echo "$XDG_SESSION_TYPE"` prints `x11`. XWayland in a Wayland session is insufficient.
2. Sign in to GitHub. From [Linux x86_64 runs](https://github.com/lubomyrlesko/Bacon-Task/actions/workflows/linux.yml?query=branch%3Afeature%2Flinux-support), select the successful run for this branch. Download the `bacon-task-linux-x86_64` artifact and extract it.
3. In the extracted directory run `chmod +x BaconTask && ./BaconTask`. Use a normal desktop account. No daemon, input group, root privileges or access to /dev/input is needed. The desktop needs OpenGL, XKB, XI2, XTEST and Zenity for file dialogs.
4. Focus an empty editor. Press F8, type a harmless phrase and press F8 again. Verify the destination before pressing F9. F10 toggles pause. F12 stops. Never type secrets during recording or run an untrusted macro.

Settings are in `$XDG_CONFIG_HOME/bacon-task/settings.json` or `~/.config/bacon-task/settings.json`. New files are created with owner-only permissions. Playback can hide the window. An XEmbed tray can show a restore icon. Desktops without XEmbed keep the normal taskbar. Pinning uses EWMH ABOVE without a focus request. The compositor may ignore opacity.

## Input and compatibility

The controls thread waits on X11 and a Unix socket. It registers passive shortcut grabs and requests detectable key repeat. Recording opens a separate XI2 connection only on request and closes it on stop. Raw motion is sampled at the current root pointer location. Very fast movement may be coalesced. The intended configuration is one X screen with RandR monitors. Playback uses XTEST and the shared deadline scheduler. A shortcut conflict or a keyboard already grabbed by another client prevents playback. X11 clients taking exclusive input during playback can interfere with shortcuts. Avoid exclusive input games until tested.

Version 1 files always contain Windows VK, scan and extended flags. Linux translates through the server's primary keysyms and an explicit table. Use matching keyboard layouts and lock states. The format does not encode text, alternate XKB groups or IME state. Unsupported keys stop capture with a warning. Playback checks all tracks before sending input and rejects unknown mappings, control keys and fractional wheel steps. Test cross-platform transfers on copies, especially AltGr, numpad and punctuation.

## Verification

Run the following on an X11 development machine with Rust stable, Xvfb and xauth. The ignored tests inject real input. Run them **only** on an isolated X server.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
xvfb-run -a -s '-screen 0 1280x800x24 -noreset' cargo test --locked x11_integration -- --ignored --test-threads=1
cargo build --locked --release
```

The first Windows CI run with the shared lockfile completed the standard tests and release build. The local offline Windows check used a copy with only cached Windows dependencies (28 passed, two interactive checks skipped). The first Linux Xvfb run passed 21 normal tests and the low-level XTEST, XI2 and conflicting grab check. The next test lost the display connection. CI now runs with `-noreset` and tests the control service separately. The service test then reached F8 capture, F10 pause, F12 stop and held-button cleanup but detected a race restoring the window. Restoration now waits for an X11 round trip. See the [workflow history](https://github.com/lubomyrlesko/Bacon-Task/actions/workflows/linux.yml) for results by revision.

After uploading the executable, CI checks the release window under Openbox for ABOVE and opacity properties, then builds the optional `bacon-task-linux-packages` artifact. The DEB includes Zenity as a dependency and installs a menu entry. The AppImage includes the desktop entry and icon. Use `chmod +x BaconTask-x86_64.AppImage`, then `./BaconTask-x86_64.AppImage` or `./BaconTask-x86_64.AppImage --appimage-extract-and-run` without FUSE. It still uses host graphics libraries and Zenity. The package checks compare extracted executables with the release binary.

## Zorin OS 18.2 acceptance checks still required

- On the L540 confirm startup, Polish keyboard shortcuts, key combinations, drag, side buttons, horizontal and vertical scroll in a disposable editor. Confirm no Bacon Task controls appear in the recording.
- Verify F9, pause, resume, F12 during a long wait and cleanup of a held key and mouse button. Test a conflicting F12 grab and a second instance. Confirm no macro starts without a stop shortcut.
- Check normal and compact sizing, saved position, pinning without focus changes, opacity, minimize and restore with and without a tray, hide during playback, Zenity cancellation and overwrite confirmation.
- Repeat with an external screen on the left, unequal display sizes, changed resolution, and a Windows recording with a negative desktop origin. Check the layout warning.
- Check XDG persistence, Linux to Windows and Windows to Linux file exchange and unmappable-key warnings. Log into Wayland to verify the Xorg guidance.
- Measure idle CPU, memory, pointer accuracy and timing on Intel HD 4600, then in a permitted offline Proton game. Verify F12 before any long run. No performance or game compatibility results are inferred from Xvfb.
