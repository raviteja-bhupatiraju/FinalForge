//! Help > About Final Forge: the logo, the version, the author and the
//! license (and the environment an issue report lists).

use super::*;
use ccl::extctrls::ImageControl;
use ccl::graphics::Image;
use ccl::stdctrls::Label;

/// The Final Forge logo (the anvil of the window icon), 256 pixels square.
const LOGO_PNG: &[u8] = include_bytes!("../../../../final-forge/assets/final-forge-256.png");

/// The logo at `scale` times 16 pixels, averaged down from the 256 pixel original (area average on premultiplied
/// color, so the edges stay smooth and clear).
pub fn logo(scale: i32) -> Image {
    let src =
        forge_core::designer::picture::decode_image(LOGO_PNG).expect("the embedded logo is a PNG");
    let n = (16 * scale).max(1);
    let mut out = Image::new(n, n);
    let (sw, sh) = (src.width, src.height);
    for y in 0..n {
        let (y0, y1) = (y * sh / n, ((y + 1) * sh + n - 1) / n);
        for x in 0..n {
            let (x0, x1) = (x * sw / n, ((x + 1) * sw + n - 1) / n);
            let (mut a, mut r, mut g, mut b, mut count) = (0u64, 0u64, 0u64, 0u64, 0u64);
            for sy in y0..y1.min(sh) {
                for sx in x0..x1.min(sw) {
                    let p = src.pixel(sx, sy);
                    let pa = u64::from(p >> 24);
                    a += pa;
                    r += pa * u64::from((p >> 16) & 0xFF);
                    g += pa * u64::from((p >> 8) & 0xFF);
                    b += pa * u64::from(p & 0xFF);
                    count += 1;
                }
            }
            if count == 0 || a == 0 {
                continue;
            }
            let (alpha, ch) = (a / count, |v: u64| (v / a) as u32);
            out.set_pixel(
                x,
                y,
                (alpha as u32) << 24 | ch(r) << 16 | ch(g) << 8 | ch(b),
            );
        }
    }
    out
}

/// The author, from the package manifest.
pub fn author() -> String {
    env!("CARGO_PKG_AUTHORS").replace(':', ", ")
}

/// The third-party notices file an installed build carries (REL-02), found beside the executable, in the
/// bundle folders (`../lib/<app>`, `../share/<app>`) or in `../share/doc/<app>` (the Linux packages).
pub fn notices_file(exe_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    const NAME: &str = "THIRD-PARTY-NOTICES.txt";
    let mut dirs = crate::sysdeps::bundle_dirs(exe_dir);
    if cfg!(unix) {
        dirs.push(
            exe_dir
                .join("..")
                .join("share")
                .join("doc")
                .join(crate::sysdeps::APP_DIR),
        );
    }
    dirs.into_iter().map(|d| d.join(NAME)).find(|p| p.is_file())
}

/// The environment About lists.
pub fn about_info(rust_analyzer: &str, project: Option<&std::path::Path>) -> String {
    format!(
        "Final Forge {} (build {}) by {}\nCCL {} ({})\nOS: {} {}\nrust-analyzer: {}\nProject: {}",
        env!("CARGO_PKG_VERSION"),
        forge_core::brand::BUILD_ID,
        author(),
        ccl::VERSION,
        env!("CARGO_PKG_LICENSE"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        rust_analyzer,
        project.map_or_else(|| "(none)".into(), |p| p.display().to_string()),
    )
}

impl Ide {
    /// Help > About Final Forge.
    pub fn show_about(&mut self, app: &mut App) {
        about_dialog(app);
    }
}

/// The About box: the logo, the name, the version, the author and the
/// license, centered, and OK.
pub fn about_dialog(app: &mut App) {
    const WIDTH: i32 = 360;
    let f = app.create_form::<Form>();
    {
        let form = &mut app[f];
        form.set_caption("About Final Forge");
        form.set_size(WIDTH, 344);
        form.set_position(Position::MainFormCenter);
        form.set_border_style(FormBorderStyle::Dialog);
    }
    let image = app.create_control::<ImageControl>(Some(f.id()), f.id());
    app[image].set_bounds((WIDTH - 80) / 2, 28, 80, 80);
    app[image].set_picture(Some(logo(5)));
    let label = |app: &mut App, text: &str, top: i32, height: i32, font: Option<Font>| {
        let l = app.create_control::<Label>(Some(f.id()), f.id());
        app[l].set_auto_size(false);
        app[l].set_alignment(Alignment::Center);
        app[l].set_bounds(20, top, WIDTH - 40, height);
        app[l].set_caption(text);
        if let Some(font) = font {
            app[l].set_font(font);
        }
        l
    };
    let muted = Font {
        color: Color::GRAY_TEXT,
        ..Font::default()
    };
    label(
        app,
        "Final Forge",
        124,
        32,
        Some(
            Font {
                size: 16,
                ..Font::default()
            }
            .with_style(FontStyle::Bold),
        ),
    );
    label(
        app,
        forge_core::brand::TAGLINE,
        158,
        18,
        Some(muted.clone()),
    );
    label(
        app,
        &format!(
            "Version {} (build {})",
            env!("CARGO_PKG_VERSION"),
            forge_core::brand::BUILD_ID
        ),
        184,
        18,
        None,
    );
    label(app, &author(), 208, 18, None);
    label(
        app,
        &format!("Copyright (c) 2026 {}", author()),
        226,
        18,
        Some(muted.clone()),
    );
    label(
        app,
        &format!(
            "Licensed {}",
            env!("CARGO_PKG_LICENSE").replace(" OR ", " or ")
        ),
        246,
        18,
        Some(muted),
    );
    // REL-02: the third-party notices; the button ends the dialog with `Yes`, and the file opens afterwards.
    let licenses = app.create_control::<Button>(Some(f.id()), f.id());
    {
        let b = &mut app[licenses];
        b.set_name("LicensesButton");
        b.set_caption("Licenses...");
        b.set_bounds(WIDTH / 2 - 6 - 110, 292, 110, 28);
        b.set_modal_result(ModalResult::Yes);
    }
    let ok = app.create_control::<Button>(Some(f.id()), f.id());
    {
        let b = &mut app[ok];
        b.set_name("OkButton");
        b.set_caption("OK");
        b.set_bounds(WIDTH / 2 + 6, 292, 88, 28);
        b.set_modal_result(ModalResult::Ok);
        b.set_default(true);
        b.set_cancel(true);
    }
    app.sync();
    app.set_focus(ok.id());
    let result = app.show_modal(f.id());
    app.destroy(f);
    if result == ModalResult::Yes {
        show_notices(app);
    }
}

/// Opens `THIRD-PARTY-NOTICES.txt` in the system's viewer; a development build says where the file is.
fn show_notices(app: &mut App) {
    let found = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().and_then(notices_file));
    let opened = found
        .as_deref()
        .is_some_and(|p| ccl::utils::open_document(&p.to_string_lossy()));
    if !opened {
        app.message_dlg(
            "Final Forge",
            "The third-party notices are in THIRD-PARTY-NOTICES.txt at the repository root.",
            MsgDlgType::Information,
            MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// REL-02: the notices are found beside the executable and in the Linux packages' doc folder.
    #[test]
    fn the_notices_file_is_found_where_the_packages_put_it() {
        let root = std::env::temp_dir().join(format!("ff-notices-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        assert_eq!(notices_file(&bin), None);
        let doc = root.join("share").join("doc").join(crate::sysdeps::APP_DIR);
        std::fs::create_dir_all(&doc).unwrap();
        std::fs::write(doc.join("THIRD-PARTY-NOTICES.txt"), "x").unwrap();
        if cfg!(unix) {
            assert!(notices_file(&bin).is_some());
        }
        std::fs::write(bin.join("THIRD-PARTY-NOTICES.txt"), "x").unwrap();
        assert_eq!(
            notices_file(&bin),
            Some(bin.join("THIRD-PARTY-NOTICES.txt"))
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_logo_scales_crisply_and_the_info_names_the_version() {
        let l = logo(3);
        assert_eq!((l.width, l.height), (48, 48));
        assert_eq!(l.pixel(0, 0) >> 24, 0, "rounded corners are clear");
        assert_eq!(
            l.pixel(24, 24) >> 24,
            0xFF,
            "the middle of the icon is opaque"
        );
        let info = about_info("ready", None);
        assert!(
            info.starts_with(&format!(
                "Final Forge {} (build {}) by Ravi Teja Bhupatiraju",
                env!("CARGO_PKG_VERSION"),
                forge_core::brand::BUILD_ID
            )) && info.contains("rust-analyzer: ready")
                && info.contains(&format!("CCL {} ", ccl::VERSION))
        );
    }
}
