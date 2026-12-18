//! View > Tool Windows > Form Preview: a tile per DPI, theme and window size made
//! off-screen from the designer's text, the problems each shows (clipped
//! text at 200 %, overlaps at a narrow size, low contrast in dark
//! colors), the sizes kept in the settings, and a click on a problem
//! selecting its control in the designer.

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::DesignSurface;
use final_forge::designer::ide::features::ExtCommand;
use final_forge::designer::ide::features::form_preview::{self as fp, FormPreviewFeature};
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::designer::preview::{
    self as pv, PreviewConfig, PreviewOptions, PreviewRenderer, PreviewView, ProblemKind,
    SizePreset, Theme,
};

/// A form whose right-anchored button runs into the edit at a narrow
/// size, with a black label that vanishes in dark colors.
const FORM: &str = "object Form1: Form
  Caption = 'Orders'
  Width = 320
  Height = 240
  object Edit1: Edit
    Left = 8
    Top = 16
    Width = 150
    Height = 23
  end
  object Button1: Button
    Left = 200
    Top = 16
    Width = 100
    Height = 25
    Caption = 'Search'
    Anchors = [akTop, akRight]
  end
  object Label1: Label
    Left = 8
    Top = 80
    Caption = 'Customer notes'
    Font.Color = clBlack
  end
end
";

/// A scratch folder that is removed when the test ends, pass or fail (the IDE builds inside it, and
/// a leftover folder was about 2 GB a test).
struct TempDir(std::path::PathBuf);

impl std::ops::Deref for TempDir {
    type Target = std::path::PathBuf;
    fn deref(&self) -> &std::path::PathBuf {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_dir(tag: &str) -> TempDir {
    let dir = std::env::temp_dir().join(format!("rs_form_preview_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    TempDir(dir)
}

/// The IDE designing `text` (saved as `Form1.rfm` in a folder of its own).
fn ide_with(text: &str, tag: &str) -> (App, Handle<Ide>, TempDir) {
    let dir = temp_dir(tag);
    let file = dir.join("Form1.rfm");
    std::fs::write(&file, text).unwrap();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, Some(&file.display().to_string()));
    app.show_form(ide);
    app.sync();
    (app, ide, dir)
}

fn preview<R>(
    app: &mut App,
    ide: Handle<Ide>,
    f: impl FnOnce(&mut FormPreviewFeature, &mut Ide, &mut App) -> R,
) -> R {
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.with_feature::<FormPreviewFeature, R>(app, f)
    })
    .flatten()
    .expect("the Form Preview feature")
}

fn show_preview(app: &mut App, ide: Handle<Ide>) {
    app.with_taken_as::<Ide, _>(ide, |app, ide| {
        ide.execute(app, IdeCommand::Ext(ExtCommand(fp::TOGGLE)))
    });
    app.sync();
}

fn tile_index(app: &mut App, ide: Handle<Ide>, scale: i32, theme: Theme, preset: &str) -> usize {
    preview(app, ide, |f, _, _| {
        f.configs()
            .iter()
            .position(|c| c.scale == scale && c.theme == theme && c.preset.name == preset)
    })
    .unwrap_or_else(|| panic!("no tile {scale}% {theme:?} {preset}"))
}

#[test]
fn preview_tiles_for_each_configuration() {
    final_forge::register_languages();
    let (mut app, ide, _dir) = ide_with(FORM, "tiles");
    show_preview(&mut app, ide);
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, ide| ide.page_visible(app, fp::PAGE))
            .unwrap(),
        "View > Form Preview shows the pane"
    );
    preview(&mut app, ide, |f, ide, app| f.render_all(ide, app));
    let view = preview(&mut app, ide, |f, _, _| f.view.unwrap());
    let tiles = app[view].tiles.clone();
    // Designed, Narrow and Large, at 100/150/200 %, light and dark.
    assert_eq!(
        tiles.len(),
        18,
        "{:?}",
        tiles.iter().map(|t| &t.label).collect::<Vec<_>>()
    );
    let mut labels: Vec<&str> = tiles.iter().map(|t| t.label.as_str()).collect();
    labels.sort();
    labels.dedup();
    assert_eq!(labels.len(), 18, "every tile has a label of its own");
    for t in &tiles {
        assert!(
            t.image.is_some() && t.error.is_none() && !t.stale,
            "{}: {:?}",
            t.label,
            t.error
        );
    }
    // The picture is at the configuration's DPI (up to the tile maximum).
    let width_of = |app: &mut App, scale, preset| {
        let i = tile_index(app, ide, scale, Theme::Light, preset);
        app[view].tiles[i].image.as_ref().unwrap().width
    };
    assert_eq!(width_of(&mut app, 100, "Designed"), 320);
    assert_eq!(width_of(&mut app, 150, "Designed"), 480);
    assert_eq!(width_of(&mut app, 200, "Designed"), 640);
    assert_eq!(width_of(&mut app, 200, "Large"), pv::THUMB_MAX);
    let i = tile_index(&mut app, ide, 100, Theme::Light, "Designed");
    assert!(
        tiles[i]
            .label
            .starts_with("100% \u{00B7} Light \u{00B7} Designed 320 \u{00D7} 240"),
        "{}",
        tiles[i].label
    );
    // Dark colors are darker (a pixel of the form's background).
    let lum = |px: u32| ((px >> 16) & 0xFF) + ((px >> 8) & 0xFF) + (px & 0xFF);
    let light = tiles[tile_index(&mut app, ide, 100, Theme::Light, "Designed")]
        .image
        .as_ref()
        .unwrap()
        .pixel(300, 220);
    let dark = tiles[tile_index(&mut app, ide, 100, Theme::Dark, "Designed")]
        .image
        .as_ref()
        .unwrap()
        .pixel(300, 220);
    assert!(
        lum(dark) + 150 < lum(light),
        "light {light:08X}, dark {dark:08X}"
    );
    // The right-anchored button runs into the edit at the narrow size only.
    let narrow = &tiles[tile_index(&mut app, ide, 100, Theme::Light, "Narrow")];
    assert_eq!(narrow.size, Size::new(480, 640));
    let large = &tiles[tile_index(&mut app, ide, 100, Theme::Light, "Large")];
    assert!(
        !large
            .problems
            .iter()
            .any(|p| p.kind == ProblemKind::Overlap),
        "{:?}",
        large.problems
    );
    let designed = &tiles[tile_index(&mut app, ide, 100, Theme::Light, "Designed")];
    assert!(
        !designed
            .problems
            .iter()
            .any(|p| matches!(p.kind, ProblemKind::Overlap | ProblemKind::OffForm)),
        "{:?}",
        designed.problems
    );
    // A narrower size than the edit leaves room for: an overlap.
    let mut o = preview(&mut app, ide, |f, _, _| f.options().clone());
    o.presets = vec![SizePreset::designed(), SizePreset::new("Phone", 200, 400)];
    o.scales = vec![100];
    o.themes = vec![Theme::Light];
    preview(&mut app, ide, |f, ide, app| {
        f.apply_options(ide, app, o, false);
        f.render_all(ide, app);
    });
    let tiles = app[view].tiles.clone();
    assert_eq!(tiles.len(), 2);
    let phone = &tiles[1];
    let overlap = phone
        .problems
        .iter()
        .find(|p| p.kind == ProblemKind::Overlap)
        .unwrap_or_else(|| panic!("{:?}", phone.problems));
    assert_eq!(overlap.control, "Button1");
    assert!(overlap.message.contains("Edit1"), "{}", overlap.message);
    // The designed form itself is untouched.
    let root = app[ide].design_root.unwrap();
    let w = app.control(root).unwrap().ctl().width();
    assert_eq!(w, 320);
}

#[test]
fn tiles_follow_the_designer() {
    final_forge::register_languages();
    let (mut app, ide, _dir) = ide_with(FORM, "follow");
    show_preview(&mut app, ide);
    let mut o = PreviewOptions {
        scales: vec![100],
        themes: vec![Theme::Light],
        presets: vec![SizePreset::designed()],
    };
    preview(&mut app, ide, |f, ide, app| {
        f.apply_options(ide, app, o.clone(), false);
        f.render_all(ide, app);
    });
    let view = preview(&mut app, ide, |f, _, _| f.view.unwrap());
    assert!(app[view].tiles[0].label.contains("320 \u{00D7} 240"));
    // The form grows in the designer: the tile follows.
    let surface = app[ide].surface.unwrap();
    let root = app[ide].design_root.unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
        s.set_property(app, root, "Width", "400").unwrap()
    });
    preview(&mut app, ide, |f, ide, app| f.render_all(ide, app));
    assert!(
        app[view].tiles[0].label.contains("400 \u{00D7} 240"),
        "{}",
        app[view].tiles[0].label
    );
    assert_eq!(app[view].tiles[0].image.as_ref().unwrap().width, 400);
    // No DPI chosen: no tiles, and the view says why.
    o.scales.clear();
    preview(&mut app, ide, |f, ide, app| {
        f.apply_options(ide, app, o, false)
    });
    assert!(app[view].tiles.is_empty());
    assert!(
        app[view].message.contains("Choose a DPI"),
        "{}",
        app[view].message
    );
}

/// A caption that is wider at 192 DPI than twice its width at 96 (text
/// does not grow exactly with the DPI), and its width at 96.
#[cfg(windows)]
fn caption_wider_at_200() -> (String, i32) {
    use ccl::graphics::TextMetrics;
    use ccl::widgetsets::win32::canvas::GdiMetrics;
    let (m96, m192) = (GdiMetrics::with_dpi(96), GdiMetrics::with_dpi(192));
    let font = Font::default();
    let candidates = [
        "Apply changes",
        "Customer details",
        "Search",
        "Save and close",
        "Print preview",
        "Settings",
        "Export to CSV",
        "Add to favorites",
        "Remember me",
        "Accept",
        "Withdrawal",
        "Mailing list",
        "Illustrations",
        "Fill in later",
        "Quarterly totals",
        "Billing address",
        "Delivery notes",
        "Willkommen",
        "Fertig",
        "Abbrechen",
    ];
    candidates
        .iter()
        .map(|c| {
            (
                c.to_string(),
                m96.text_width(c, &font),
                m192.text_width(c, &font),
            )
        })
        .filter(|(_, a, b)| b > a)
        .max_by_key(|(_, a, b)| b - a)
        .map(|(c, a, _)| (c, a))
        .expect("some caption is wider at 192 DPI")
}

#[cfg(windows)]
#[test]
fn clipped_caption_detected_at_200_percent() {
    final_forge::register_languages();
    let (caption, w96) = caption_wider_at_200();
    // Exactly wide enough at 100 % (the button keeps 12 px beside it).
    let text = format!(
        "object Form1: Form\n  Width = 300\n  Height = 120\n  object Button1: Button\n    Left = 10\n    Top = 10\n    Width = {}\n    Height = 25\n    Caption = '{caption}'\n  end\nend\n",
        w96 + 12
    );
    let app = App::new(Box::new(ccl::widgetset::NoGui::new()));
    let mut r = PreviewRenderer::new(&app.classes);
    let at = |r: &mut PreviewRenderer, scale| {
        r.render(
            &text,
            &PreviewConfig::new(scale, Theme::Light, SizePreset::designed()),
        )
        .unwrap()
    };
    let p100 = at(&mut r, 100);
    assert!(
        !p100.problems.iter().any(|p| p.kind == ProblemKind::Clipped),
        "fits at 100 %: {:?}",
        p100.problems
    );
    let p200 = at(&mut r, 200);
    let clipped = p200
        .problems
        .iter()
        .find(|p| p.kind == ProblemKind::Clipped)
        .unwrap_or_else(|| panic!("clipped at 200 %: {:?}", p200.problems));
    assert_eq!(clipped.control, "Button1");
    assert!(clipped.message.contains("200%"), "{}", clipped.message);
    assert_eq!(clipped.rect, Rect::bounds(10, 10, w96 + 12, 25));
    // A caption too long at any DPI is clipped at 100 % too.
    let long = text.replace(&format!("Width = {}", w96 + 12), "Width = 30");
    let p = r
        .render(
            &long,
            &PreviewConfig::new(100, Theme::Light, SizePreset::designed()),
        )
        .unwrap();
    assert!(
        p.problems
            .iter()
            .any(|p| p.kind == ProblemKind::Clipped && p.control == "Button1")
    );
}

#[test]
fn dark_contrast_detected() {
    final_forge::register_languages();
    let app = App::new(Box::new(ccl::widgetset::NoGui::new()));
    let mut r = PreviewRenderer::new(&app.classes);
    let light = r
        .render(
            FORM,
            &PreviewConfig::new(100, Theme::Light, SizePreset::designed()),
        )
        .unwrap();
    assert!(
        !light
            .problems
            .iter()
            .any(|p| p.kind == ProblemKind::LowContrast),
        "{:?}",
        light.problems
    );
    let dark = r
        .render(
            FORM,
            &PreviewConfig::new(100, Theme::Dark, SizePreset::designed()),
        )
        .unwrap();
    let low: Vec<_> = dark
        .problems
        .iter()
        .filter(|p| p.kind == ProblemKind::LowContrast)
        .collect();
    assert_eq!(low.len(), 1, "only the black label: {:?}", dark.problems);
    assert_eq!(low[0].control, "Label1");
    assert!(
        low[0].message.contains("#000000") && low[0].message.contains("dark"),
        "{}",
        low[0].message
    );
    // A system text color follows the theme: no problem.
    let fixed = FORM.replace("    Font.Color = clBlack\n", "");
    let dark = r
        .render(
            &fixed,
            &PreviewConfig::new(100, Theme::Dark, SizePreset::designed()),
        )
        .unwrap();
    assert!(
        !dark
            .problems
            .iter()
            .any(|p| p.kind == ProblemKind::LowContrast),
        "{:?}",
        dark.problems
    );
    // The IDE's own colors are back after the picture.
    assert_eq!(
        ccl::styles::current_palette().is_none(),
        ccl::styles::StyleManager::active_style().is_none_or(|s| s.palette().is_empty())
    );
}

#[test]
fn size_presets_persist_in_the_settings() {
    final_forge::register_languages();
    let dir = temp_dir("settings");
    let settings = dir.join("settings.txt");
    let presets = vec![
        SizePreset::designed(),
        SizePreset::new("Tablet", 1024, 768),
        SizePreset {
            name: "Kiosk".into(),
            width: 1920,
            height: 1080,
            enabled: false,
        },
    ];
    {
        let (mut app, ide, _d) = ide_with(FORM, "settings_a");
        app.with_taken_as::<Ide, _>(ide, |app, ide| ide.use_settings_file(app, settings.clone()));
        show_preview(&mut app, ide);
        let o = PreviewOptions {
            scales: vec![100, 200],
            themes: vec![Theme::Dark],
            presets: presets.clone(),
        };
        preview(&mut app, ide, |f, ide, app| {
            f.apply_options(ide, app, o, true)
        });
        // Only the checked sizes are previewed.
        let n = preview(&mut app, ide, |f, _, _| f.configs().len());
        assert_eq!(n, 2 * 2);
    }
    let saved = std::fs::read_to_string(&settings).unwrap();
    assert!(
        saved.contains("preview.presets=Designed=0x0;Tablet=1024x768;!Kiosk=1920x1080"),
        "{saved}"
    );
    assert!(saved.contains("preview.scales=100,200"), "{saved}");
    assert!(saved.contains("preview.themes=dark"), "{saved}");
    // A new session reads them back when the pane opens.
    let (mut app, ide, _d) = ide_with(FORM, "settings_b");
    app.with_taken_as::<Ide, _>(ide, |app, ide| ide.use_settings_file(app, settings.clone()));
    // (The saved layout may have it open already: show it, not toggle.)
    preview(&mut app, ide, |f, ide, app| f.set_shown(ide, app, true));
    let o = preview(&mut app, ide, |f, _, _| f.options().clone());
    assert_eq!(o.presets, presets);
    assert_eq!(o.scales, vec![100, 200]);
    assert_eq!(o.themes, vec![Theme::Dark]);
    // The text form reads what it wrote, and skips what it cannot read.
    assert_eq!(pv::parse_presets(&pv::format_presets(&presets)), presets);
    assert_eq!(
        pv::parse_presets("A=10x20;broken;B=axb;=1x1;C=0x0").len(),
        2
    );
}

#[test]
fn click_on_a_problem_selects_its_control() {
    final_forge::register_languages();
    let (mut app, ide, _dir) = ide_with(FORM, "click");
    show_preview(&mut app, ide);
    let o = PreviewOptions {
        scales: vec![100],
        themes: vec![Theme::Dark],
        presets: vec![SizePreset::designed()],
    };
    preview(&mut app, ide, |f, ide, app| {
        f.apply_options(ide, app, o, false);
        f.render_all(ide, app);
    });
    let view = preview(&mut app, ide, |f, _, _| f.view.unwrap());
    app.with_taken_as::<PreviewView, _>(view, |_, v| v.ctl.set_bounds(0, 0, 400, 600));
    let k = app[view].tiles[0]
        .problems
        .iter()
        .position(|p| p.kind == ProblemKind::LowContrast)
        .expect("the black label's problem");
    let surface = app[ide].surface.unwrap();
    let root = app[ide].design_root.unwrap();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, root));
    // A click on the tile (not on a problem) enlarges it.
    let r = app[view].problem_rect(0, k).unwrap();
    let corner = Point::new(app[view].tile_point(0).unwrap().x, r.bottom + 40);
    assert_eq!(app[view].hit(corner), Some((0, None)));
    let click = |app: &mut App, p: Point| {
        app.with_taken_as::<PreviewView, _>(view, |app, v| {
            let mut a = MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::default(),
                x: p.x,
                y: p.y,
            };
            v.mouse_up(app, &mut a);
        });
        app.pump(2);
    };
    click(&mut app, corner);
    assert_eq!(app[view].expanded, Some(0));
    // A click on the problem selects the label in the designer.
    let r = app[view].problem_rect(0, k).unwrap();
    click(
        &mut app,
        Point::new(r.left + r.width() / 2, r.top + r.height() / 2),
    );
    let label = app.find_component(root, "Label1").unwrap();
    assert_eq!(app[surface].designer.selection(), &[label]);
    assert!(
        app[ide].last_message.contains("Low contrast"),
        "{}",
        app[ide].last_message
    );
    // Esc goes back to all the tiles.
    app.with_taken_as::<PreviewView, _>(view, |app, v| {
        let mut a = KeyArgs {
            key: Some(VirtualKey::ESCAPE),
            shift: ShiftState::default(),
        };
        v.key_down(app, &mut a);
    });
    assert_eq!(app[view].expanded, None);
    // Showing the preview changed nothing on the form.
    assert!(!app[surface].designer.modified);
}

/// The guide's pictures of the Preview pane at 192 DPI, light and dark,
/// drawn off-screen with GDI (no window opens):
/// `CCL_SHOTS=<dir> cargo test -p final-forge --test suite form_preview_shots -- --ignored`.
#[cfg(windows)]
#[test]
#[ignore = "tool: writes form preview pictures into $CCL_SHOTS"]
fn form_preview_shots() {
    final_forge::register_languages();
    use ccl::graphics::{Canvas, Image};
    use ccl::widgetset::NoGui;
    use ccl::widgetsets::win32::canvas::{GdiCanvas, GdiMetrics};
    use ccl::widgetsets::win32::ffi::*;
    let Ok(out) = std::env::var("CCL_SHOTS") else {
        return;
    };
    std::fs::create_dir_all(&out).unwrap();
    fn render(lw: i32, lh: i32, dpi: i32, paint: impl FnOnce(&mut dyn Canvas)) -> Image {
        let metrics = GdiMetrics::with_dpi(dpi);
        let (w, h) = (metrics.dev(lw), metrics.dev(lh));
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(std::ptr::null_mut(), screen);
            let info = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            let old = SelectObject(dc, bmp);
            {
                let mut c = GdiCanvas::new(dc, &metrics);
                paint(&mut c);
            }
            GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
            let mut img = Image::new(w, h);
            for (i, p) in px.iter().enumerate() {
                img.pixels[i] = 0xFF00_0000 | (p & 0x00FF_FFFF);
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            img
        }
    }
    const SAMPLE: &str = "object CustomerForm: Form
  Caption = 'Customer'
  Width = 420
  Height = 260
  object NameLabel: Label
    Left = 16
    Top = 18
    Caption = '&Name:'
  end
  object NameEdit: Edit
    Left = 96
    Top = 14
    Width = 200
    Height = 23
    Text = 'Ada Lovelace'
  end
  object FindButton: Button
    Left = 312
    Top = 13
    Width = 92
    Height = 25
    Caption = 'Search all'
    Anchors = [akTop, akRight]
  end
  object Notes: Label
    Left = 16
    Top = 52
    Caption = 'Preferred customer since 2019'
    Font.Color = clBlack
  end
  object Options: GroupBox
    Left = 16
    Top = 80
    Width = 388
    Height = 118
    Caption = 'Options'
    Anchors = [akLeft, akTop, akRight]
    object Mail: CheckBox
      Left = 14
      Top = 24
      Width = 200
      Caption = 'Send the monthly newsletter'
      Checked = True
    end
    object Invoice: CheckBox
      Left = 14
      Top = 52
      Width = 200
      Caption = 'Paper invoices'
    end
  end
  object OkButton: Button
    Left = 236
    Top = 218
    Width = 80
    Height = 28
    Caption = 'OK'
    Anchors = [akRight, akBottom]
  end
  object CancelButton: Button
    Left = 324
    Top = 218
    Width = 80
    Height = 28
    Caption = 'Cancel'
    Anchors = [akRight, akBottom]
  end
end
";
    let configs = [
        PreviewConfig::new(100, Theme::Light, SizePreset::designed()),
        PreviewConfig::new(100, Theme::Dark, SizePreset::designed()),
        PreviewConfig::new(200, Theme::Light, SizePreset::designed()),
        PreviewConfig::new(150, Theme::Dark, SizePreset::designed()),
        PreviewConfig::new(100, Theme::Light, SizePreset::new("Narrow", 300, 260)),
        PreviewConfig::new(100, Theme::Dark, SizePreset::new("Narrow", 300, 260)),
    ];
    // The tool bar button's glyph, 8 times as big (to look at).
    let g = ccl::glyphs::command_glyph("form_preview").unwrap();
    std::fs::write(
        format!("{out}/form-preview-glyph.png"),
        g.scaled(128, 128).save_png(),
    )
    .unwrap();
    for theme in ["light", "dark"] {
        let mut app = App::new(Box::new(NoGui::pixel()));
        ccl::styles::bundled::register_all();
        assert!(
            app.set_style(if theme == "dark" {
                "Windows11 Dark"
            } else {
                "Windows11 Light"
            }) || app.set_style("Native")
        );
        let mut r = PreviewRenderer::new(&app.classes);
        let designed = r.designed_size(SAMPLE).unwrap();
        let tiles: Vec<pv::TileView> = configs
            .iter()
            .map(|c| {
                let x = r.render(SAMPLE, c).unwrap();
                pv::TileView {
                    label: c.label(designed),
                    image: Some(x.image),
                    size: x.size,
                    problems: x.problems,
                    ..Default::default()
                }
            })
            .collect();
        let f = app.create_form::<Form>();
        app[f].form.ctl.set_bounds(0, 0, 480, 900);
        let v = app.create_control::<PreviewView>(None, f.id());
        app[v].tiles = tiles;
        let (w, h) = (480, app[v].content_height(480));
        app[v].ctl.set_bounds(0, 0, w, h);
        app.show_form(f);
        app.sync();
        let paint = |app: &App, c: &mut dyn Canvas| {
            let info = app.paint_info(v.id()).unwrap();
            app.control(v.id()).unwrap().paint_with_app(app, c, &info);
        };
        let img = render(w, h, 192, |c| paint(&app, c));
        std::fs::write(format!("{out}/form-preview-{theme}.png"), img.save_png()).unwrap();
        // The narrow dark tile enlarged, with its problems.
        app[v].set_expanded(Some(5));
        // As the pane does: a sharper picture of the enlarged tile.
        let zoomed = r.render_zoomed(SAMPLE, &configs[5], 2 * w).unwrap();
        assert!(zoomed.image.width >= 2 * w - 40, "{}", zoomed.image.width);
        app[v].tiles[5].image = Some(zoomed.image);
        let h = app[v].content_height(w);
        app[v].ctl.set_bounds(0, 0, w, h);
        app.sync();
        let img = render(w, h, 192, |c| paint(&app, c));
        std::fs::write(
            format!("{out}/form-preview-expanded-{theme}.png"),
            img.save_png(),
        )
        .unwrap();
    }
}
