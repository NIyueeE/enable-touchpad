//! Build script for the Tauri app.
//!
//! The non-Windows stub does not include Tauri; only a Windows target runs
//! the Tauri code generator, which embeds `ui/dist` and the Windows icon and
//! manifest resources.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        tauri_build::build();
    }
}
