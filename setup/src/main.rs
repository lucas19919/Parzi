//! Parzi-Setup.exe: one small window, no wizard. It carries the NSIS installer and
//! runs it silently, so installs, upgrades and shortcuts stay in code the in-app
//! updater also uses. Where WebView2 is missing it runs with no window at all, and
//! the installer puts WebView2 on the machine.
//!
//! Built with no installer inside, the same program is the window Parzi updates
//! in: Parzi ships it, and hands it a downloaded installer (`--update`) as it closes.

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
