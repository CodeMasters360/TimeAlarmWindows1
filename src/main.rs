#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]

mod clock;
mod model;
mod sound;
mod storage;

#[cfg(windows)]
mod autostart;
#[cfg(windows)]
mod instance;
#[cfg(windows)]
mod power;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod winutil;

#[cfg(windows)]
fn main() {
    ui::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This program only runs on Windows.");
}
