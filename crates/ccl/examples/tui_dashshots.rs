//! Renders every page of the samples/gallery form on the terminal widgetset into JSON grids (see tools-b/tui_png.py).
//!   tui_dashshots OUTDIR COLSxROWS [--depth 16|256] [--light] [--only c.s] [--hover col,row] [--press]
#![allow(unused_imports)]
#[path = "../../../samples/gallery/src/gallery_form.rs"]
mod gallery_form;

use ccl::comctrls::PageControl;
use ccl::prelude::*;
use ccl::widgetsets::tui::{ColorDepth, TuiWidgetset};

fn dump(g: &ccl::widgetsets::tui::Grid, path: &str) {
    let mut s = String::new();
    s.push_str(&format!(
        "{{\"cols\":{},\"rows\":{},\"cells\":[",
        g.cols, g.rows
    ));
    for (i, c) in g.cells.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let p =
            |c: ccl::widgetsets::tui::Rgb| ((c.0 as u32) << 16) | ((c.1 as u32) << 8) | c.2 as u32;
        s.push_str(&format!(
            "[{},{},{},{},{}]",
            c.ch as u32,
            p(c.fg),
            p(c.bg),
            c.attrs,
            c.width
        ));
    }
    s.push_str("]}");
    std::fs::write(path, s).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("shots".into());
    let (cols, rows) = args
        .get(2)
        .and_then(|s| s.split_once('x'))
        .and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?)))
        .unwrap_or((120, 40));
    let flag = |n: &str| {
        args.iter()
            .position(|a| a == n)
            .and_then(|j| args.get(j + 1))
            .cloned()
    };
    std::fs::create_dir_all(&out).unwrap();
    let (ws, screen) = TuiWidgetset::headless(cols, rows);
    let mut ws = ws;
    match flag("--depth").as_deref() {
        Some("16") => ws.set_color_depth(ColorDepth::Ansi16),
        Some("256") => ws.set_color_depth(ColorDepth::Ansi256),
        _ => {}
    }
    let mut app = App::lean(Box::new(ws));
    let dark = !args.iter().any(|a| a == "--light");
    {
        use ccl::styles::{StyleManager, builtin_dark};
        if dark {
            if !StyleManager::is_registered("System Dark") {
                StyleManager::register_style(builtin_dark());
            }
            StyleManager::set_style(&mut app, "System Dark");
        }
    }
    ccl::icons::use_icons(&[
        &ccl::icons::lucide::STAR,
        &ccl::icons::lucide::SEARCH,
        &ccl::icons::lucide::INFO,
    ]);
    ccl::commands::register_classes(&mut app.classes);
    ccl::binding::register_classes(&mut app.classes);
    ccl::stdactns::register_classes(&mut app.classes);
    gallery_form::register_classes(&mut app.classes);
    gallery_form::register(&mut app.methods);
    let Some(form) = gallery_form::GalleryForm::create(&mut app) else {
        return;
    };
    app.set_main_form(Some(form));
    app.show_form(form);
    app.pump(6);
    let only = flag("--only");
    let root = form;
    for c in 0..12 {
        let Some(top) = app.find_component(root, "Pages") else {
            break;
        };
        let cat = app.find_component(root, &format!("CategoryTab{c}"));
        let sub = app.find_component(root, &format!("SubPages{c}"));
        let (Some(cat), Some(sub)) = (cat, sub) else {
            continue;
        };
        app.with_taken_as::<PageControl, _>(top, |app, pc| {
            pc.select_page(app, Some(cat));
        });
        let pages = app
            .get::<PageControl>(sub)
            .map(|p| p.pages(&app))
            .unwrap_or_default();
        for (s, pg) in pages.iter().enumerate() {
            let tag = format!("{c}.{s}");
            if only.as_ref().is_some_and(|o| o != &tag) {
                continue;
            }
            app.with_taken_as::<PageControl, _>(sub, |app, pc| {
                pc.select_page(app, Some(*pg));
            });
            for _ in 0..4 {
                app.pump(1);
                std::thread::sleep(std::time::Duration::from_millis(60));
            }
            if let Some(h) = flag("--hover").and_then(|v| {
                v.split_once(',')
                    .map(|(a, b)| (a.parse::<i32>().unwrap(), b.parse::<i32>().unwrap()))
            }) {
                screen.mouse_move(h.0, h.1);
                if args.iter().any(|a| a == "--press") {
                    screen.mouse_down(h.0, h.1);
                }
                app.pump(3);
            }
            let name = app
                .get_dyn(*pg)
                .map(|c| c.base().name.clone())
                .unwrap_or_default();
            if let Some(g) = screen.grid() {
                dump(&g, &format!("{out}/{tag}_{name}.json"));
            }
            println!("{tag} {name}");
        }
    }
}
