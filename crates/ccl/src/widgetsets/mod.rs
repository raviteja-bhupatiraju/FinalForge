//! Widgetset implementations shipped with the crate.

#[cfg(feature = "gtk")]
pub mod gtk;
pub mod hairline;
pub mod overlay_geom;
#[cfg(feature = "qt")]
pub mod qt;
#[cfg(feature = "skia")]
pub mod skia;
pub mod text;
#[cfg(feature = "tui")]
pub mod tui;
#[cfg(windows)]
pub mod win32;

/// The widgetset a program runs with: the `--widgetset=NAME` command line
/// flag, else `CCL_WIDGETSET` (`win32`, `gtk`, `qt`, `skia`, `tui` or `text`) when set; else
/// Win32 on Windows (GTK with the `prefer-gtk` feature, Qt with `prefer-qt`)
/// and GTK elsewhere (with the `gtk` feature, when GTK starts), then Qt (with
/// the `qt` feature, when Qt and its shim are there); else the text
/// widgetset driven by `script` (interactive when the script is empty).  The terminal widgetset
/// (`tui`) falls back to the text widgetset when the program is not running in a terminal.
pub fn default_widgetset(script: Vec<String>) -> Box<dyn crate::widgetset::Widgetset> {
    #[cfg(any(
        feature = "qt",
        feature = "gtk",
        feature = "skia",
        feature = "tui",
        windows
    ))]
    let wanted = requested_widgetset();
    // XPLAT-31: a graphical widgetset failed and the text prompt takes over.
    #[allow(unused_mut, unused_assignments)]
    let mut gui_failed = false;
    if script.is_empty() {
        #[cfg(feature = "tui")]
        if wanted == "tui" || (wanted.is_empty() && cfg!(feature = "prefer-tui")) {
            match tui::TuiWidgetset::new() {
                Ok(ws) => return Box::new(ws),
                Err(e) => {
                    // Not a terminal (a pipe, a service): the text widgetset, which needs no screen.
                    eprintln!("Terminal widgetset: {e}; using the text widgetset");
                    if wanted == "tui" {
                        return Box::new(text::TextWidgetset::new());
                    }
                }
            }
        }
        #[cfg(all(feature = "skia", not(target_os = "android")))]
        if wanted == "skia" || (wanted.is_empty() && cfg!(feature = "prefer-skia")) {
            match skia::SkiaWidgetset::new() {
                Ok(ws) => return Box::new(ws),
                Err(e) => {
                    eprintln!("Skia: {e}");
                    gui_failed = true;
                }
            }
        }
        #[cfg(feature = "qt")]
        if wanted == "qt" || (wanted.is_empty() && cfg!(feature = "prefer-qt")) {
            match qt::QtWidgetset::new() {
                Ok(ws) => return Box::new(ws),
                Err(e) => {
                    eprintln!("Qt: {e}");
                    gui_failed = true;
                }
            }
        }
        #[cfg(feature = "gtk")]
        if wanted == "gtk"
            || (wanted.is_empty() && (cfg!(not(windows)) || cfg!(feature = "prefer-gtk")))
        {
            match gtk::GtkWidgetset::new() {
                Ok(ws) => return Box::new(ws),
                // Said once; the next widgetset takes over.
                Err(e) => {
                    eprintln!("GTK: {e}");
                    gui_failed = true;
                    #[cfg(target_os = "linux")]
                    linux_gtk_missing(&e);
                }
            }
        }
        #[cfg(feature = "qt")]
        if wanted.is_empty() && cfg!(not(windows)) && !cfg!(feature = "prefer-qt") {
            match qt::QtWidgetset::new() {
                Ok(ws) => return Box::new(ws),
                Err(e) => {
                    eprintln!("Qt: {e}");
                    gui_failed = true;
                }
            }
        }
        #[cfg(windows)]
        if wanted != "text" {
            return Box::new(win32::Win32Widgetset::new());
        }
    }
    if script.is_empty() {
        use std::io::IsTerminal;
        if let Some(n) = text_fallback_notice(
            gui_failed,
            &requested_widgetset(),
            std::io::stdin().is_terminal(),
        ) {
            eprintln!("{n}");
        }
        Box::new(text::TextWidgetset::new())
    } else {
        Box::new(text::TextWidgetset::scripted(script))
    }
}

/// XPLAT-31: what to tell the user when a failed GUI widgetset leaves only the text prompt.
fn text_fallback_notice(
    gui_failed: bool,
    wanted: &str,
    stdin_is_tty: bool,
) -> Option<&'static str> {
    (gui_failed && wanted != "text" && stdin_is_tty).then_some(
        "No graphical display is available (DISPLAY / WAYLAND_DISPLAY). Running in text mode: \
         type `help` for commands, `quit` to leave. Use ssh -X, or set DISPLAY, for the window.",
    )
}

#[cfg(test)]
mod xplat31_tests {
    use super::text_fallback_notice as n;
    #[test]
    fn xplat_31_notice_only_after_a_gui_failure_on_a_terminal() {
        assert!(n(true, "", true).is_some());
        assert!(n(true, "", false).is_none());
        assert!(n(false, "", true).is_none());
        assert!(n(true, "text", true).is_none());
    }
}

/// The widgetset asked for (lower case; empty: the default): `--widgetset=NAME` or
/// `--widgetset NAME` on the command line, else `CCL_WIDGETSET`.
pub fn requested_widgetset() -> String {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if let Some(v) = a.strip_prefix("--widgetset=") {
            return v.to_ascii_lowercase();
        }
        if a == "--widgetset" {
            return args.next().unwrap_or_default().to_ascii_lowercase();
        }
    }
    std::env::var("CCL_WIDGETSET")
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// The GTK 3 package of the running distribution (from `/etc/os-release`), for the message
/// that says what to install when the GTK libraries are not there.
#[cfg(target_os = "linux")]
pub fn gtk_package_hint(os_release: &str) -> String {
    let field = |k: &str| {
        os_release
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{k}=")))
            .map(|v| v.trim().trim_matches('"').to_ascii_lowercase())
            .unwrap_or_default()
    };
    let words: Vec<String> = std::iter::once(field("ID"))
        .chain(field("ID_LIKE").split_whitespace().map(str::to_string))
        .collect();
    let has = |names: &[&str]| words.iter().any(|w| names.contains(&w.as_str()));
    if has(&["debian", "ubuntu", "linuxmint", "pop", "raspbian"]) {
        "sudo apt install libgtk-3-0t64    (older releases: libgtk-3-0)".into()
    } else if has(&["fedora", "rhel", "centos", "rocky", "almalinux"]) {
        "sudo dnf install gtk3".into()
    } else if has(&["arch", "manjaro", "endeavouros", "steamos"]) {
        "sudo pacman -S gtk3".into()
    } else if has(&["suse", "opensuse", "opensuse-leap", "opensuse-tumbleweed"]) {
        "sudo zypper install libgtk-3-0".into()
    } else if has(&["alpine"]) {
        "doas apk add gtk+3.0".into()
    } else {
        "install the GTK 3 runtime package of your distribution (Debian: libgtk-3-0t64, Fedora and Arch: gtk3)".into()
    }
}

/// No GTK 3 on Linux: says which package to install, and shows it in a window when the
/// program was not started from a terminal (a desktop launcher hides stderr).
#[cfg(all(target_os = "linux", feature = "gtk"))]
fn linux_gtk_missing(err: &str) {
    // A failure of a display (no DISPLAY) is not a missing package.
    let missing_lib = err.contains("libgtk")
        || err.contains("libgdk")
        || err.contains("not found")
        || err.contains("cannot open shared object");
    if !missing_lib {
        return;
    }
    let os = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let how = gtk_package_hint(&os);
    let qt = cfg!(feature = "qt");
    let text = format!(
        "The GTK 3 runtime is not installed.\nInstall it with: {how}{}",
        if qt {
            "\nOr start with --widgetset=qt when Qt 6 is installed."
        } else {
            ""
        }
    );
    eprintln!("{text}");
    use std::io::IsTerminal;
    if !std::io::stderr().is_terminal() && !std::io::stdin().is_terminal() {
        for (prog, args) in [
            (
                "zenity",
                vec![
                    "--error".to_string(),
                    "--no-markup".into(),
                    "--title=Final Forge".into(),
                    format!("--text={text}"),
                ],
            ),
            (
                "kdialog",
                vec![
                    "--error".to_string(),
                    text.clone(),
                    "--title".into(),
                    "Final Forge".into(),
                ],
            ),
            (
                "notify-send",
                vec!["--".to_string(), "Final Forge".to_string(), text.clone()],
            ),
        ] {
            if std::process::Command::new(prog)
                .args(&args)
                .stdin(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
            {
                break;
            }
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod gtk_hint_tests {
    use super::gtk_package_hint;

    #[test]
    fn names_the_package_of_each_family() {
        assert!(gtk_package_hint("ID=debian\n").contains("libgtk-3-0t64"));
        assert!(gtk_package_hint("ID=ubuntu\nID_LIKE=debian\n").contains("apt install"));
        assert!(gtk_package_hint("ID=fedora\n").contains("dnf install gtk3"));
        assert!(gtk_package_hint("ID=\"endeavouros\"\nID_LIKE=arch\n").contains("pacman -S gtk3"));
        assert!(gtk_package_hint("ID=opensuse-tumbleweed\n").contains("zypper"));
        assert!(gtk_package_hint("ID=nixos\n").contains("distribution"));
    }
}
