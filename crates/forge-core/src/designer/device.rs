//! Device preview of the Form Designer: "Preview as" a phone, a tablet or a desktop window.
//!
//! Choosing a device sizes the form being designed to the device's screen in dp (a form is laid out in dp on the
//! Skia widgetset, so 411 x 891 is what a 6.3" phone shows) and draws the safe-area guides of its status bar and
//! navigation bar over the design surface, so a bar or a content area that must stay clear of them can be placed
//! by eye.  The choice is kept per form in the project's `.forge/preview.txt`.

use std::path::{Path, PathBuf};

/// A device the form can be previewed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Device {
    /// The key kept in the project (`phone-portrait`).
    pub key: &'static str,
    /// The menu text.
    pub title: &'static str,
    /// The screen in dp.
    pub width: i32,
    pub height: i32,
    /// The height of the status bar at the top and of the navigation bar at the bottom, in dp (0: none).
    pub status: i32,
    pub nav: i32,
}

/// The devices of the "Preview as" menu; the desktop window (no device) comes first in the menu.
pub const DEVICES: [Device; 4] = [
    Device {
        key: "phone-portrait",
        title: "Phone portrait 411x891",
        width: 411,
        height: 891,
        status: 24,
        nav: 48,
    },
    Device {
        key: "phone-landscape",
        title: "Phone landscape 891x411",
        width: 891,
        height: 411,
        status: 24,
        nav: 0,
    },
    Device {
        key: "tablet",
        title: "Tablet 1280x800",
        width: 1280,
        height: 800,
        status: 24,
        nav: 48,
    },
    Device {
        key: "small-phone",
        title: "Small phone 360x640",
        width: 360,
        height: 640,
        status: 24,
        nav: 48,
    },
];

/// The menu text of the desktop window (no device).
pub const DESKTOP_TITLE: &str = "Desktop window";

/// The device with this key (`None`: the desktop window).
pub fn find(key: &str) -> Option<&'static Device> {
    DEVICES.iter().find(|d| d.key == key)
}

/// What is kept of a form's preview.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prefs {
    /// The device key; empty: the desktop window.
    pub device: String,
    /// The form's size before a device was chosen, to give it back (the client size).
    pub desktop: Option<(i32, i32)>,
}

/// `<project>/.forge/preview.txt`: a line per form, `form file<TAB>device<TAB>desktop width<TAB>desktop height`.
pub fn prefs_path(project: &Path) -> PathBuf {
    project.join(".forge").join("preview.txt")
}

/// The preview of the form file `form` (its name in the project, with `/`) as kept in `project`.
pub fn load_prefs(project: &Path, form: &str) -> Prefs {
    let Ok(text) = std::fs::read_to_string(prefs_path(project)) else {
        return Prefs::default();
    };
    for line in text.lines() {
        let mut parts = line.split('\t');
        if parts.next() != Some(form) {
            continue;
        }
        let device = parts.next().unwrap_or("").to_string();
        let w = parts.next().and_then(|v| v.parse().ok());
        let h = parts.next().and_then(|v| v.parse().ok());
        return Prefs {
            device,
            desktop: w.zip(h),
        };
    }
    Prefs::default()
}

/// Keeps `prefs` for the form file `form` of `project` (a preview of the desktop window with nothing to give back
/// removes the line, and the file when it is empty).
pub fn save_prefs(project: &Path, form: &str, prefs: &Prefs) -> std::io::Result<()> {
    let path = prefs_path(project);
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = old
        .lines()
        .filter(|l| l.split('\t').next() != Some(form) && !l.trim().is_empty())
        .map(str::to_string)
        .collect();
    if !prefs.device.is_empty() {
        let (w, h) = prefs.desktop.unzip();
        lines.push(format!(
            "{form}\t{}\t{}\t{}",
            prefs.device,
            w.map(|v| v.to_string()).unwrap_or_default(),
            h.map(|v| v.to_string()).unwrap_or_default()
        ));
    }
    if lines.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, lines.join("\n") + "\n")
}

/// The Material style a form is shown in: "Material Light" or "Material Dark".
pub fn material_style(dark: bool) -> &'static str {
    if dark {
        "Material Dark"
    } else {
        "Material Light"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_round_trip_per_form() {
        let dir = std::env::temp_dir().join(format!("ff-device-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load_prefs(&dir, "forms/MainForm.rfm"), Prefs::default());
        let p = Prefs {
            device: "phone-portrait".into(),
            desktop: Some((640, 480)),
        };
        save_prefs(&dir, "forms/MainForm.rfm", &p).unwrap();
        save_prefs(
            &dir,
            "forms/Other.rfm",
            &Prefs {
                device: "tablet".into(),
                desktop: None,
            },
        )
        .unwrap();
        assert_eq!(load_prefs(&dir, "forms/MainForm.rfm"), p);
        assert_eq!(load_prefs(&dir, "forms/Other.rfm").device, "tablet");
        save_prefs(&dir, "forms/MainForm.rfm", &Prefs::default()).unwrap();
        assert_eq!(load_prefs(&dir, "forms/MainForm.rfm"), Prefs::default());
        assert_eq!(load_prefs(&dir, "forms/Other.rfm").device, "tablet");
        save_prefs(&dir, "forms/Other.rfm", &Prefs::default()).unwrap();
        assert!(!prefs_path(&dir).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
