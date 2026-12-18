//! Shared test helper: is the cargo toolchain usable here?

/// True when the toolchain's `cargo --version` runs successfully.
pub fn cargo_here() -> bool {
    std::process::Command::new(final_forge::designer::toolchain::cargo_command())
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}
