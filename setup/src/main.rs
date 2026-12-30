//! Parzi-Setup.exe: one small window, no wizard. It carries the NSIS installer and runs it
//! silently, so installs, upgrades and shortcuts stay in code the in-app updater also uses.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// One call to Windows, for the window's edge colour (window.rs, `edge`).
#![deny(unsafe_code)]

#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() {
    window::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Parzi Setup only runs on Windows.");
}
