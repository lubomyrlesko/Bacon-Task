# Contributing to Bacon Task

Develop on Windows x64 with the stable MSVC toolchain and Windows SDK described in the [README](README.md). See the [license status](README.md#license-status) before redistributing project code.

## Changes

1. Reproduce the issue with a blank, disposable target document. Never attach a real recording with private text.
2. Keep scheduling and document validation independent from the UI. Put Win32 calls under `src/native` and document the safety requirements of each unsafe block.
3. Keep input capture opt-in. Preserve emergency stop, ownership-based cleanup, local storage and the absence of telemetry. Keep blocking I/O off the UI and hook threads.
4. Add a regression test. Use a test implementation of `playback::Output` instead of sending input to the developer's desktop.
5. Update the changelog and user documentation when behavior changes. Discuss incompatible format changes before increasing the format version.

## Checks

```powershell
cargo fmt --all
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
```

Run the [interactive checks](docs/testing.md) when changing Windows integration. Describe the OS version, display layout, scaling, keyboard layout, steps, expected result and actual result. Remove personal file paths, screenshots and recorded data from reports.

The Windows workflow builds an artifact with the repository's access settings. It does not create a release. Keep `Cargo.lock` with the application and review new dependencies before adding them.
