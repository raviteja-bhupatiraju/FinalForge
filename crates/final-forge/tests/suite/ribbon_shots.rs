//! Pictures of the IDE ribbon, one per tab, painted with the software canvas (text is Pango with GTK).
//! Run on purpose: `CCL_SHOTS=dir cargo nextest run -p final-forge --test suite ribbon_shots --run-ignored all`.

use std::path::PathBuf;

use ccl::bitmap::BitmapCanvas;
use ccl::controls::{Control, PaintInfo};
use ccl::prelude::*;
use ccl::ribbon::Ribbon;
use ccl::widgetset::NoGui;
use final_forge::designer::ide::{Ide, IdeCommand};

const TABS: [&str; 10] = [
    "file", "home", "project", "design", "code", "debug", "data", "tools", "view", "help",
];

fn shot(
    app: &mut App,
    r: Handle<Ribbon>,
    width: i32,
    scale: f64,
    collapsed: bool,
    out: &std::path::Path,
) {
    app[r].set_collapsed(collapsed);
    app[r].set_scale(scale);
    let h = app[r].preferred_height();
    app[r].ctl.set_bounds(0, 0, width, h);
    let info = PaintInfo {
        color: Color::WINDOW,
        font: Font::default(),
        enabled: true,
        focused: false,
        client: Rect::new(0, 0, width, h),
    };
    let mut img = Image::new(width, h);
    BitmapCanvas::new(&mut img).fill_rect(Rect::new(0, 0, width, h), Color::WINDOW);
    app[r].paint_with_app(app, &mut BitmapCanvas::new(&mut img), &info);
    std::fs::write(out, img.save_png()).unwrap();
}

#[test]
#[ignore = "external: writes pictures to CCL_SHOTS"]
fn ribbon_shots() {
    let dir = PathBuf::from(std::env::var("CCL_SHOTS").expect("CCL_SHOTS"));
    std::fs::create_dir_all(&dir).unwrap();
    let work = std::env::temp_dir().join(format!("ribbon_shots_{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("settings.txt"), "ribbon=on\n").unwrap();
    final_forge::designer::ide::features::set_extra_features(None);
    final_forge::register_languages();
    let mut app = App::new(Box::new(NoGui::pixel()));
    let ide = final_forge::open_ide(&mut app, None);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.use_settings_file(app, work.join("settings.txt"))
    });
    app.show_form(ide);
    app.sync();
    let r = app[ide].ribbon.expect("ribbon");
    // A form and a source file open, so the contextual Design and Code tabs can be selected.
    let src = work.join("main.rs");
    std::fs::write(&src, "fn main() {}\n").unwrap();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file_now(app, &src, None));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::New));
    app.idle();
    app.sync();
    app.with_taken_as::<Ide, _>(ide, |app, i| i.show_design_page(app));
    app.idle();
    app.sync();
    for tab in TABS {
        app[r].select_tab(tab);
        if app[r].selected_tab() != Some(tab) {
            eprintln!("tab {tab}: cannot be selected here");
            continue;
        }
        for (w, s) in [(1400, 1.0), (1400, 2.0)] {
            shot(
                &mut app,
                r,
                w,
                s,
                false,
                &dir.join(format!("ribbon-{tab}-{w}-{s}x.png")),
            );
        }
    }
    // Source in front: the Code tab shows (and Design hides).
    app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file_now(app, &src, None));
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::ToggleSnap));
    app.idle();
    app.sync();
    app[r].select_tab("code");
    if app[r].selected_tab() == Some("code") {
        for s in [1.0, 2.0] {
            shot(
                &mut app,
                r,
                1400,
                s,
                false,
                &dir.join(format!("ribbon-code-1400-{s}x.png")),
            );
        }
    } else {
        eprintln!("tab code: cannot be selected here");
    }
    app[r].select_tab("home");
    shot(
        &mut app,
        r,
        700,
        1.0,
        false,
        &dir.join("ribbon-home-narrow700.png"),
    );
    app[r].select_tab("view");
    shot(
        &mut app,
        r,
        700,
        1.0,
        false,
        &dir.join("ribbon-view-narrow700.png"),
    );
    app[r].select_tab("home");
    shot(
        &mut app,
        r,
        1400,
        1.0,
        true,
        &dir.join("ribbon-collapsed.png"),
    );
    // The UI size setting enlarges the control's font; the metrics follow it (no second scaling).
    for (tab, pct, points) in [
        ("home", 150, 14),
        ("view", 150, 14),
        ("home", 200, 18),
        ("view", 200, 18),
        ("home", 250, 23),
        ("view", 250, 23),
    ] {
        app[r].select_tab(tab);
        app[r].ctl.set_font(Font {
            size: points,
            ..Font::default()
        });
        shot(
            &mut app,
            r,
            1800,
            1.0,
            false,
            &dir.join(format!("ribbon-{tab}-ui{pct}.png")),
        );
    }
    app[r].show_key_tips();
    shot(
        &mut app,
        r,
        1800,
        1.0,
        false,
        &dir.join("ribbon-tips-ui250.png"),
    );
}
