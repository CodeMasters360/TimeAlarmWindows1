# Alarm App (Rust, Windows) - Progress & Resume Guide

> New chat? Paste this whole file and say "continue". Update the checklist after every milestone.

## 1. Original requirements (user, Persian -> English)

- Windows alarm app in Rust, lightweight.
- Alarm at a specific date + time, repeatable.
- System must NOT go to sleep while the app is "working".
- Tray icon must work; app can live in the tray WITHOUT a taskbar button.
- Also Stopwatch and Timer.
- Optional start-with-Windows (user toggles it).
- NO Persian comments in code (the code currently has no comments at all).
- Provide the build command + GitHub Actions workflow.
- Keep notes in this md so work can resume.

## 2. Design decisions

- GUI: `native-windows-gui` 1.0.13 (pure Win32, small exe). Manual controls. DPI: nwg `high-dpi` feature is OFF; `ui.rs` scales every coordinate and font itself with `px()` (system DPI / 96, detected after `SetProcessDPIAware()`); the window is sized by CLIENT area via `AdjustWindowRectEx` (`fit_window`), and tab content is laid out from the measured tab page size (`page_size`).
- Look: header with live clock/date/next alarm, ListView tables (alarms, laps), timer presets, Segoe UI fonts; every Label/CheckBox gets `background_color(WHITE)` (otherwise nwg paints gray boxes on the white window/tab background).
- Pure logic (no Win32): `clock.rs`, `model.rs`, `storage.rs`, `sound.rs::build_wav` -> unit tested on any OS (20 tests).
- Windows only: `ui.rs`, `autostart.rs`, `instance.rs`, `power.rs` (+ `sound.rs` playback).
- Time = local wall clock via `GetLocalTime`, own civil-date math, no chrono.
- Keep awake: `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)` from the UI thread. Two settings: while alarm armed / while timer or stopwatch running. Always on while an alarm is ringing.
- On ring: topmost popup window, looping WAV (synthesized in memory, `PlaySoundW`), tray balloon, display wake via zero mouse move.
- Autostart: `HKCU\...\Run` value `AlarmApp` = `"<exe>" --minimized` (`winreg`). Path is refreshed on each start.
- Single instance: named mutex; second launch posts `WM_APP+1` to the first window (found by title "Alarm Clock") which shows itself.
- Close (X) and minimize hide to tray when setting "close_to_tray" is on (default). Exit via tray menu or Settings -> Exit.
- Data file: `%APPDATA%\AlarmApp\data.txt` (tab separated, versioned first line).
- Missed alarms: stored `next` time is kept across restarts; once-alarm always rings (marked missed), repeating alarm late by > 6h is skipped.
- UI language: English.
- Release profile: opt-level z, LTO, panic abort, strip.

## 3. Status checklist

- [x] Project structure, Cargo.toml, build.rs (embeds icon + manifest via embed-resource)
- [x] resources: icon.ico (generated with Pillow), app.manifest, app.rc
- [x] src/clock.rs, src/model.rs, src/storage.rs, src/sound.rs + unit tests (20 pass on Linux host)
- [x] src/power.rs, src/autostart.rs, src/instance.rs
- [x] src/ui.rs (tabs: Alarms, Timer, Stopwatch, Settings; tray; ring popup)
- [x] `cargo check --target x86_64-pc-windows-msvc` passes (done from Linux with `ALARM_APP_SKIP_RESOURCES=1`)
- [x] `.github/workflows/build.yml`, README.md, .gitignore, Cargo.lock
- [x] installer/alarm-app.iss (Inno Setup, per-user, tasks: desktop icon + autostart, uninstall asks to delete %APPDATA%\AlarmApp, kills the app via taskkill before install/uninstall); workflow builds it with choco + ISCC
- [ ] NOT verified: the .iss script was never compiled (no Inno Setup / Windows in sandbox). First CI run will tell.
- [ ] NOT verified: actual run on Windows (no Windows machine in the sandbox). First real-device test is the next step.

## 4. Build commands

```
cargo build --release
```

Output: `target\release\alarm-app.exe`. Installer: `iscc /DAppVersion=0.1.0 installer\alarm-app.iss` -> `dist\AlarmApp-Setup-0.1.0.exe`. CI: `.github/workflows/build.yml` (windows-latest; tag `v*` creates a release zip).

Sandbox verification trick (Linux): conda-forge `rust` + `rust-std-x86_64-pc-windows-msvc`, then
`ALARM_APP_SKIP_RESOURCES=1 cargo check --target x86_64-pc-windows-msvc`.
(`ALARM_APP_SKIP_RESOURCES=1` makes build.rs skip the .rc compile, which needs a Windows resource compiler.)

## 5. Things to test on a real Windows machine (first)

1. Layout looks right at 100% / 125% / 150% scaling (positions are fixed pixel values in `ui.rs`).
2. Labels on tab pages have the right background (nwg sometimes paints a gray box on themed tabs).
3. Tray: left click opens, right click menu (Open / Stop ringing / Exit), no taskbar button when hidden.
4. Alarm fires with the window hidden: popup appears on top, sound loops, Snooze and Dismiss work.
5. "Start with Windows" writes the Run key and the app starts hidden after login.
6. System does not idle-sleep while an alarm is armed (check `powercfg /requests`).
7. Second launch shows the existing window instead of starting a new process.

## 6. Known limitations / ideas for next steps

- Tray icon is not re-added if Explorer restarts (nwg has no TaskbarCreated handling).
- No alarm editing (delete and add again), no custom sound file, no Persian UI / Jalali calendar.
- Possible next: edit alarm, custom WAV path (`SND_FILENAME`), wake-from-sleep via waitable timer, per-alarm snooze, Persian UI (needs RTL flags in nwg or raw styles).
- Clippy style warnings remain (too_many_arguments in `AlarmBook::add`, etc.); harmless.

## 7. File map

- `src/main.rs` entry (cfg windows -> `ui::run()`)
- `src/ui.rs` all controls, event handling, ring window, tray
- `src/model.rs` Alarm/Repeat/AlarmBook, Countdown, Stopwatch, formatters, Settings
- `src/clock.rs` Date/DateTime, civil math, `now_local`
- `src/storage.rs` text format load/save
- `src/sound.rs` WAV synth + PlaySound
- `src/power.rs`, `src/autostart.rs`, `src/instance.rs` Win32 helpers
- `build.rs`, `resources/*` icon + manifest + rc
- `installer/alarm-app.iss` Inno Setup script
