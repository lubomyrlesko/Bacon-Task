# Bacon Task on Linux X11

This branch is for testing on x86_64. The binary is built on Ubuntu 24.04 with the same Rust sources and logo as Windows. There is no Wayland input backend.

## Run

1. At login choose the Xorg session from the gear menu. Check that `echo "$XDG_SESSION_TYPE"` prints `x11`. XWayland in a Wayland session is insufficient.
2. Sign in to GitHub. From [Linux x86_64 runs](https://github.com/lubomyrlesko/Bacon-Task/actions/workflows/linux.yml?query=branch%3Afeature%2Flinux-support), select the successful run for this branch. Download the `bacon-task-linux-x86_64` artifact and extract it.
3. In the extracted directory run `chmod +x BaconTask && ./BaconTask`. Use a normal desktop account. No daemon, input group, root privileges or access to /dev/input is needed. The desktop needs OpenGL, XKB, XI2, XTEST and Zenity for file dialogs.
4. Focus an empty editor. Press F8, type a harmless phrase and press F8 again. Verify the destination before pressing F9. F10 toggles pause. F12 stops. Never type secrets during recording or run an untrusted macro.

Settings are in `$XDG_CONFIG_HOME/bacon-task/settings.json` or `~/.config/bacon-task/settings.json`. New files are created with owner-only permissions. Playback can hide the window. An XEmbed tray can show a restore icon. Desktops without XEmbed keep the normal taskbar. Pinning uses EWMH ABOVE without a focus request. The compositor may ignore opacity.

## Input and compatibility

The controls thread waits on X11 and a Unix socket. It first registers passive shortcut grabs for plain function keys and X11 lock-key combinations. When any plain shortcut is already taken, it automatically uses shared XI2 2.1 raw-key shortcuts instead. Settings displays "X11 shared shortcuts active"; the same keystrokes can also reach the desktop or game. Do not remove desktop shortcuts. F12 and the configured emergency stop work with held modifiers. Only one Bacon Task instance may run per settings directory, enforced with an automatically released file lock. Recording opens a separate XI2 connection only on request and closes it on stop. Raw motion is sampled at the current root pointer location. Very fast movement may be coalesced. The intended configuration is one X screen with RandR monitors. Playback uses XTEST and the shared deadline scheduler. A keyboard already grabbed by another client at playback startup still prevents playback. X11 clients taking exclusive input during playback can interfere with shortcuts. Test all controls and emergency stop in the intended environment before running unattended.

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

### Test build 39fda51, 23 December 2026

[Linux run 7](https://github.com/lubomyrlesko/Bacon-Task/actions/runs/51341100698) passed formatting, Clippy with warnings denied, 21 standard tests, both isolated Xvfb tests and the release build on Ubuntu 24.04 x86_64.

- Xvfb verified cursor positioning, capture of injected A, shortcut grab conflict, F8 start request and stop, filtering of F8, button hold, hiding the test window, F10 pause and F12 interrupt of a two-hour delay. It checked the button was up and the window visible after stop. The input source was an independent XTEST client. No physical input or game was involved.
- The initial Xvfb reset and asynchronous window restore failures were fixed with `-noreset` and a checked map request. Both regression checks passed.
- The release executable started and exited under Xvfb with Openbox and software GL. The window manager reported `_NET_WM_STATE_ABOVE` and `_NET_WM_WINDOW_OPACITY` set to 3650722200 (85%). Visual opacity, focus behavior and stacking in Zorin remain unverified.
- CI validated the desktop entry, constructed the DEB and AppImage, extracted both and compared their executables to the release binary. Installation and execution of the packaged apps on Zorin remain untested.
- [Windows run 10](https://github.com/lubomyrlesko/Bacon-Task/actions/runs/51341100611) passed formatting, Clippy, 28 tests, the release build and packaging with the full shared manifest and lockfile. Local Windows validation used a copy with only cached Windows dependencies. The two interactive tests were skipped.

The [executable ZIP](https://github.com/lubomyrlesko/Bacon-Task/actions/runs/51341100698/artifacts/17667060039) and [package ZIP](https://github.com/lubomyrlesko/Bacon-Task/actions/runs/51341100698/artifacts/17666696735) have a 14-day retention period. These are development builds of 0.1.1. No GitHub Release was published.

After uploading the executable, CI checks the release window under Openbox for ABOVE and opacity properties, then builds the optional `bacon-task-linux-packages` artifact. The DEB includes Zenity as a dependency and installs a menu entry. The AppImage includes the desktop entry and icon. Use `chmod +x BaconTask-x86_64.AppImage`, then `./BaconTask-x86_64.AppImage` or `./BaconTask-x86_64.AppImage --appimage-extract-and-run` without FUSE. It still uses host graphics libraries and Zenity. The package checks compare extracted executables with the release binary.

## Zorin OS 18.2 acceptance checks still required

- On the L540 confirm startup, Polish keyboard shortcuts, key combinations, drag, side buttons, horizontal and vertical scroll in a disposable editor. Confirm no Bacon Task controls appear in the recording.
- Verify F9, pause, resume, F12 during a long wait and cleanup of a held key and mouse button. Test shared shortcuts with a conflicting F12 grab and verify a second instance is rejected. Confirm F12 stops playback.
- Check normal and compact sizing, saved position, pinning without focus changes, opacity, minimize and restore with and without a tray, hide during playback, Zenity cancellation and overwrite confirmation.
- Repeat with an external screen on the left, unequal display sizes, changed resolution, and a Windows recording with a negative desktop origin. Check the layout warning.
- Check XDG persistence, Linux to Windows and Windows to Linux file exchange and unmappable-key warnings. Log into Wayland to verify the Xorg guidance.
- Measure idle CPU, memory, pointer accuracy and timing on Intel HD 4600, then in a permitted offline Proton game. Verify F12 before any long run. No performance or game compatibility results are inferred from Xvfb.
