//! The enable-touchpad desktop app.
//!
//! Windows builds the Tauri tray/settings shell. Other targets keep a tiny
//! stub for the shared release matrix and the docs gates; they are not
//! supported product targets yet.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::ffi::OsStr;

/// Long form of the version flag.
const VERSION_FLAG: &str = "--version";
/// Short form of the version flag.
const VERSION_FLAG_SHORT: &str = "-V";

#[cfg(windows)]
mod app;

fn version_requested() -> bool {
    std::env::args_os().skip(1).any(|argument| {
        argument == OsStr::new(VERSION_FLAG) || argument == OsStr::new(VERSION_FLAG_SHORT)
    })
}

fn print_version() {
    println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
}

#[cfg(windows)]
fn main() {
    if version_requested() {
        print_version();
        return;
    }
    enable_touchpad_backend::logging::init();
    log::info!(
        "enable-touchpad {} starting ({})",
        env!("CARGO_PKG_VERSION"),
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("panic: {info}");
        default_hook(info);
    }));
    if let Err(error) = app::run() {
        log::error!("fatal app error: {error}");
        eprintln!("{}: {error}", env!("CARGO_PKG_NAME"));
    }
}

#[cfg(not(windows))]
fn main() {
    if version_requested() {
        print_version();
    } else {
        println!(
            "{}: no touchpad backend on this platform (Windows 11 only)",
            env!("CARGO_PKG_NAME")
        );
    }
}
