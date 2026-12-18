//! Smoke test for the product binary.

use std::error::Error;
use std::process::Command;

#[test]
fn binary_reports_its_version() -> Result<(), Box<dyn Error>> {
    let output = Command::new(env!("CARGO_BIN_EXE_enable-touchpad"))
        .arg("--version")
        .output()?;

    assert!(output.status.success(), "binary exited with failure");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("enable-touchpad"),
        "version output missing product name: {stdout}"
    );
    assert!(
        stdout.contains(env!("CARGO_PKG_VERSION")),
        "version output missing package version: {stdout}"
    );
    Ok(())
}
