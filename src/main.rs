//! Binary entry point for enable-touchpad.
//!
//! On Windows this starts the headless backend from the library. On other
//! targets it only reports that no touchpad backend exists, so the shared
//! release pipeline can keep producing its stub artifacts.

/// Long form of the version flag.
const VERSION_FLAG: &str = "--version";
/// Short form of the version flag.
const VERSION_FLAG_SHORT: &str = "-V";

fn main() {
    let version_requested = std::env::args_os().skip(1).any(|arg| {
        arg.to_str()
            .is_some_and(|arg| arg == VERSION_FLAG || arg == VERSION_FLAG_SHORT)
    });
    if version_requested {
        println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
        return;
    }

    #[cfg(windows)]
    if let Err(error) = enable_touchpad::run() {
        eprintln!("{}: {error}", env!("CARGO_PKG_NAME"));
        std::process::exit(1);
    }
    #[cfg(not(windows))]
    println!(
        "{}: no touchpad backend on this platform (Windows 11 only)",
        env!("CARGO_PKG_NAME")
    );
}
