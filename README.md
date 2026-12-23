# Alarm Clock (Windows, Rust)

Small and light Windows app with:

- Alarms at an exact date and time, with repeat: once, every day, selected weekdays, every month
- Timer (countdown) and stopwatch with laps
- System tray icon; closing or minimizing hides the window, so there is no taskbar button
- Optional start with Windows (starts hidden in the tray)
- Optional sleep prevention while an alarm is armed or a timer/stopwatch is running
- Snooze, missed-alarm handling, built-in alarm sound (no external files)
- Single instance: launching it again just shows the running window

The UI is built with [Slint](https://slint.dev) (Fluent style, software renderer: no GPU needed, follows the Windows dark/light theme and display scaling). The exe is a few MB and needs no runtime.

## License

This project uses Slint, which is available under GPL-3.0 or Slint's royalty-free license (needs attribution) or a commercial license. The repository is marked GPL-3.0-only; if you prefer the royalty-free terms, read https://slint.dev/terms-and-conditions and change the `license` field accordingly.

## Build

Requirements: Rust (stable) with the MSVC toolchain on Windows.

```
cargo build --release
```

Result: `target\release\alarm-app.exe`

Run the logic tests (work on any OS):

```
cargo test
```

## Installer and uninstaller

`installer/alarm-app.iss` is an Inno Setup script. It builds `dist\AlarmApp-Setup-<version>.exe`:

- per-user install (no admin rights), default folder `%LOCALAPPDATA%\Programs\AlarmApp`
- Start menu shortcut, optional desktop shortcut, optional "Start with Windows"
- appears in Windows Settings -> Apps (uninstall from there or from the Start menu)
- uninstall stops the app, removes the files, shortcuts and the startup entry, and asks whether to also delete `%APPDATA%\AlarmApp` (your alarms and settings)

Build it locally (Inno Setup 6 installed, after `cargo build --release`):

```
iscc /DAppVersion=0.1.0 installer\alarm-app.iss
```

## GitHub Actions

`.github/workflows/build.yml` builds on `windows-latest`, runs the tests, builds the exe and the installer, and uploads both as artifacts (`AlarmApp-Setup`, `alarm-app-portable`). On tags like `v0.1.0` it attaches the installer and a portable zip to a GitHub Release.

```
git tag v0.1.0
git push origin v0.1.0
```

## Data

Alarms and settings are stored in `%APPDATA%\AlarmApp\data.txt`.
The startup entry is stored in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` under the name `AlarmApp`.

## Notes

- Sleep prevention blocks idle sleep only. Closing the laptop lid or choosing Sleep still sleeps the PC.
- A repeating alarm missed by more than 6 hours (for example PC was off) is skipped; a one-time alarm is always rung, marked as missed.
- If Explorer restarts, the tray icon disappears until the app is restarted.
