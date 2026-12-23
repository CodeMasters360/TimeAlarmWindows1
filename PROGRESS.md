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

- GUI: **Slint 1.19** (Fluent style, `renderer-software` + `backend-winit`, no GPU). Replaced the earlier native-windows-gui version because Win32 controls could not look modern. DPI, dark/light theme, fonts are handled by Slint/winit (manifest is PerMonitorV2).
- UI is declared in `ui/app.slint` (MainWindow with pages Alarms/Timer/Stopwatch/Settings + new-alarm sheet with calendar popup + toast; RingWindow popup). Rust side is `src/ui.rs` (callbacks, timers, tray via `tray-icon`).
- Tray: `tray-icon` crate; its events are forwarded to the Slint event loop with `slint::invoke_from_event_loop` + a thread_local `APP`. Left click opens, menu: Open / Stop ringing / Exit.
- Hidden-to-tray: closing the window only hides it (event loop runs with `run_event_loop_until_quit`); minimize is detected by polling `is_minimized()` on the 1 s tick.
- Single instance: named mutex + named event; second launch signals the event, a listener thread asks the UI thread to show the window.
- Preview trick (sandbox): a small crate renders `ui/app.slint` headless with the software renderer to PNG (MinimalSoftwareWindow). Used to check layout in dark/light. Not part of the repo.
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
- [x] ui/app.slint + src/ui.rs (Slint UI; see section 2)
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

1. Layout at 100% / 125% / 150% scaling and in dark and light Windows themes (previewed headless on Linux only).
2. Fonts render crisp (software renderer with system fonts).
3. Tray: left click opens, right click menu (Open / Stop ringing / Exit), no taskbar button when hidden.
4. Alarm fires with the window hidden: popup appears on top, sound loops, Snooze and Dismiss work.
5. "Start with Windows" writes the Run key and the app starts hidden after login.
6. System does not idle-sleep while an alarm is armed (check `powercfg /requests`).
7. Second launch shows the existing window instead of starting a new process.

## 6. Known limitations / ideas for next steps

- Tray icon behavior after Explorer restarts is whatever `tray-icon` does (untested).
- License: Slint is GPL-3.0 / royalty-free / commercial; repo is marked GPL-3.0-only (see README).
- No alarm editing (delete and add again), no custom sound file, no Persian UI / Jalali calendar.
- Possible next: edit alarm, custom WAV path (`SND_FILENAME`), wake-from-sleep via waitable timer, per-alarm snooze, Persian UI (needs RTL flags in nwg or raw styles).
- Clippy style warnings remain (too_many_arguments in `AlarmBook::add`, etc.); harmless.

## 7. File map

- `src/main.rs` entry (cfg windows -> `ui::run()`)
- `ui/app.slint` the whole UI (pages, theme, components)
- `src/ui.rs` callbacks, timers, tray, ring logic
- `src/winutil.rs` bring-to-front + error box
- `src/model.rs` Alarm/Repeat/AlarmBook, Countdown, Stopwatch, formatters, Settings
- `src/clock.rs` Date/DateTime, civil math, `now_local`
- `src/storage.rs` text format load/save
- `src/sound.rs` WAV synth + PlaySound
- `src/power.rs`, `src/autostart.rs`, `src/instance.rs` Win32 helpers
- `build.rs`, `resources/*` icon + manifest + rc
- `installer/alarm-app.iss` Inno Setup script
