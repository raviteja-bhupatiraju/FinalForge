//! Loads settings and shows each kind of error:
//! `cargo run --example load` (or `-- file.conf` for a file).

use $ID::{Settings, SettingsError, report};

/// The program's own errors.  One wraps the library's: `#[from]` lets `?`
/// convert it.
#[derive(Debug, thiserror::Error)]
enum AppError {
    #[error("the settings are not usable")]
    Settings(#[from] SettingsError),
    #[error("port {0} needs administrator rights; use one above 1023")]
    PrivilegedPort(u16),
}

fn start(text: &str) -> Result<Settings, AppError> {
    let settings = Settings::parse(text)?;
    if settings.port < 1024 {
        return Err(AppError::PrivilegedPort(settings.port));
    }
    Ok(settings)
}

fn main() {
    if let Some(path) = std::env::args().nth(1) {
        match Settings::load(&path) {
            Ok(s) => println!("{s:?}"),
            Err(e) => println!("{}", report(&e)),
        }
        return;
    }
    for text in ["name = demo\nport = 8080", "name = demo\nport = 80", "name = demo\nport = eighty", "name = demo\ncolour = blue", "port = 8080"] {
        match start(text) {
            Ok(s) => println!("ok: {s:?}"),
            Err(e) => println!("error: {}", report(&e)),
        }
    }
}
