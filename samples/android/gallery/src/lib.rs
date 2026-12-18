//! CCL Gallery: every kind of control CCL draws, in a Material look that adapts to the screen.
//!
//! * Portrait: an app bar on top, the page, a navigation bar at the bottom.
//! * Landscape or a wide window: the navigation bar becomes a rail at the left and the page keeps a readable column.
//!
//! The shell and the pages are designed forms, `forms/*.rfm`, edited in Final Forge's Form Designer (Shell, Material,
//! Modern, Classic, Data, Dialogs, All) with their handlers in `forms/*.rs`; the code below only wires the navigation
//! and the theme switch, and flows each page's sections into one or two columns.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::material::{self, MdAppBar, MdNavBar};
use ccl::prelude::*;
use ccl::widgetsets::skia::SkiaWidgetset;

// The forms: each `.rfm` has its unit beside it with the handlers of its events.
#[path = "../forms/All.rs"]
mod all_form;
#[path = "../forms/Classic.rs"]
mod classic_form;
#[path = "../forms/Data.rs"]
mod data_form;
#[path = "../forms/Dialogs.rs"]
mod dialogs_form;
#[path = "../forms/Material.rs"]
mod material_form;
#[path = "../forms/Modern.rs"]
mod modern_form;
#[path = "../forms/Shell.rs"]
mod shell_form;

/// The destinations: icon, label.
const DESTINATIONS: [(&str, &str); 6] = [
    ("palette", "Material"),
    ("sparkles", "Modern"),
    ("layout-grid", "Classic"),
    ("chart-bar", "Data"),
    ("layers", "Dialogs"),
    ("boxes", "All"),
];

/// The width at which the bottom bar becomes a rail, in dp.
const WIDE: i32 = 600;
/// The widest the content column grows, in dp.
const COLUMN: i32 = 640;
const RAIL: i32 = 88;
/// The stage width from which a page's sections flow into two columns, in dp: two columns of the designed 360 dp and the
/// gaps (a section is never made narrower than it was designed, so a tablet of 800 dp shows one column).
const TWO_COLUMNS: i32 = 784;

struct State {
    form: ComponentId,
    bar: ComponentId,
    nav: ComponentId,
    pages: Vec<ComponentId>,
    /// Per page: the canvas panel and its sections (panel, height).
    canvases: Vec<(ComponentId, Vec<(ComponentId, i32)>)>,
    current: usize,
    dark: bool,
}

type Shared = Rc<RefCell<State>>;

/// What a page's sections are put in: a scrolling canvas.
const SCROLLER: &str = "object Scroller: ScrollBox
  Align = alClient
  BorderStyle = bsNone
  VertScrollBar.Visible = False
  HorzScrollBar.Visible = False
  Visible = False
  object Canvas: Panel
    Left = 0
    Top = 0
    Width = 360
    Height = 100
    BevelOuter = bvNone
    Caption = ''
  end
end
";
/// The page titles, in the order of [`DESTINATIONS`].
const PAGE_NAMES: [&str; 6] = ["Material", "Modern", "Classic", "Data", "Dialogs", "All"];

/// Makes the forms (their handlers registered first): the shell and the pages.  The forms are pinned to Material
/// Light in the designer; at run time they follow the application's style (light or dark).
fn register_handlers(app: &mut App) {
    shell_form::register(&mut app.methods);
    material_form::register(&mut app.methods);
    modern_form::register(&mut app.methods);
    classic_form::register(&mut app.methods);
    data_form::register(&mut app.methods);
    dialogs_form::register(&mut app.methods);
    all_form::register(&mut app.methods);
}

fn create_forms(app: &mut App) -> (ComponentId, Vec<ComponentId>) {
    register_handlers(app);
    let ids = [
        shell_form::ShellForm::create(app),
        material_form::MaterialPage::create(app),
        modern_form::ModernPage::create(app),
        classic_form::ClassicPage::create(app),
        data_form::DataPage::create(app),
        dialogs_form::DialogsPage::create(app),
        all_form::AllPage::create(app),
    ];
    let ids: Vec<ComponentId> = ids
        .into_iter()
        .map(|id| id.expect("a gallery form (see forms/*.rfm)"))
        .collect();
    for id in &ids {
        if let Some(c) = app.control_mut(*id) {
            c.ctl_mut().set_style_name("");
        }
    }
    (ids[0], ids[1..].to_vec())
}

thread_local! {
    static SHARED: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

/// The theme switch of the Material page and the app bar's moon or sun: light and dark.
pub fn toggle_dark_theme(app: &mut App) {
    if let Some(s) = SHARED.with(|s| s.borrow().clone()) {
        toggle_dark(app, &s);
    }
}

/// Builds the gallery's form; the caller shows it.
pub fn build(app: &mut App) -> ComponentId {
    material::install(app, app.dark_mode());
    // Snackbars float above the navigation bar.
    ccl::widgetsets::skia::set_snackbar_clearance(80);
    let (form, page_forms) = create_forms(app);
    let stage = app.find::<Panel>(form, "Stage").expect("stage");
    let mut pages = Vec::new();
    let mut canvases = Vec::new();
    for (name, page) in PAGE_NAMES.into_iter().zip(page_forms.iter().copied()) {
        // The page's sections (the panels of its designed form) go into a scrolling canvas on the stage, where the
        // layout below flows them into one or two columns.
        let sb = app.create::<ScrollBox>(Some(stage.id()));
        app.set_parent(sb.id(), Some(stage.id()));
        if let Err(e) = ccl::rfm::load_into(app, sb, SCROLLER) {
            eprintln!("gallery {name}: {e:?}");
        }
        let canvas = app.find::<Panel>(sb.id(), "Canvas").expect("canvas");
        let mut secs = Vec::new();
        if name == "All" {
            all_form::arrange(app, page);
        }
        let sections: Vec<ComponentId> = app
            .control(page)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default();
        for sec in sections {
            let Some(h) = app.control(sec).map(|c| c.ctl().height()) else {
                continue;
            };
            app.set_parent(sec, Some(canvas.id()));
            secs.push((sec, h));
        }
        pages.push(sb.id());
        canvases.push((canvas.id(), secs));
    }
    let bar = app.find::<MdAppBar>(form, "AppBar").unwrap();
    let nav = app.find::<MdNavBar>(form, "Nav").unwrap();
    let state: Shared = Rc::new(RefCell::new(State {
        form,
        bar: bar.id(),
        nav: nav.id(),
        pages,
        canvases,
        current: 0,
        dark: app.dark_mode(),
    }));

    let s = state.clone();
    app.get_mut::<MdNavBar>(nav)
        .unwrap()
        .on_select
        .set(move |app, _, i| select(app, &s, *i));
    let s = state.clone();
    app.get_mut::<MdAppBar>(bar)
        .unwrap()
        .on_action
        .set(move |app, _, _| toggle_dark(app, &s));
    let s = state.clone();
    app.control_mut(form)
        .unwrap()
        .ctl_mut()
        .on_resize
        .set(move |app, _, _| relayout(app, &s));
    // The stage is resized whenever the form is (and when the bar becomes a rail): it is what notices.
    let s = state.clone();
    app.control_mut(stage)
        .unwrap()
        .ctl_mut()
        .on_resize
        .set(move |app, _, _| relayout(app, &s));
    SHARED.with(|c| *c.borrow_mut() = Some(state.clone()));
    select(app, &state, 0);
    relayout(app, &state);
    form
}

fn select(app: &mut App, s: &Shared, i: usize) {
    let (pages, bar, nav) = {
        let mut st = s.borrow_mut();
        st.current = i;
        (st.pages.clone(), st.bar, st.nav)
    };
    for (k, p) in pages.iter().enumerate() {
        if let Some(c) = app.control_mut(*p) {
            c.ctl_mut().set_visible(k == i);
        }
    }
    if let Some(b) = app.get_mut::<MdAppBar>(bar) {
        b.ctl.set_text(DESTINATIONS[i].1);
    }
    if let Some(n) = app.get_mut::<MdNavBar>(nav) {
        n.set_selected(i);
    }
    app.request_paint();
}

fn toggle_dark(app: &mut App, s: &Shared) {
    let dark = {
        let mut st = s.borrow_mut();
        st.dark = !st.dark;
        st.dark
    };
    material::install(app, dark);
    let bar = s.borrow().bar;
    if let Some(b) = app.get_mut::<MdAppBar>(bar) {
        b.set_actions(&[if dark { "sun" } else { "moon" }]);
    }
    app.request_paint();
}

/// Rail or bar, and a centered column of the right width.
fn relayout(app: &mut App, s: &Shared) {
    let (form, nav, canvases) = {
        let st = s.borrow();
        (st.form, st.nav, st.canvases.clone())
    };
    let Some(f) = app.control(form) else { return };
    let (w, h) = (f.ctl().width(), f.ctl().height());
    let wide = w >= WIDE;
    if let Some(n) = app.get_mut::<MdNavBar>(nav) {
        if n.rail() != wide {
            n.set_rail(wide);
        }
    }
    if let Some(n) = app.control_mut(nav) {
        let c = n.ctl_mut();
        if wide {
            c.set_align(Align::Left);
            c.set_width(RAIL);
        } else {
            c.set_align(Align::Bottom);
            c.set_height(80);
        }
    }
    // The bars extend under the system bars (edge to edge): their heights grow by the status and navigation bars'.
    material::apply_safe_area(app);
    let stage_w = if wide { w - RAIL } else { w };
    // One column on a phone held upright; two where there is room (landscape, a tablet, a desktop window): the
    // window is as wide as the rail's breakpoint, or more, and the stage keeps two columns of a readable width.
    let two = stage_w >= TWO_COLUMNS;
    let (cols, col_w) = if two {
        (2, ((stage_w - 48) / 2).min(420))
    } else {
        (1, stage_w.min(COLUMN))
    };
    let total = cols * col_w + (cols - 1) * 16;
    let left0 = (stage_w - total) / 2;
    for (canvas, sections) in canvases {
        let mut ys = vec![8; cols as usize];
        let mut placed = Vec::new();
        for (sec, sh) in &sections {
            // Each section goes to the shorter column.
            let c = (0..cols as usize).min_by_key(|c| ys[*c]).unwrap_or(0);
            placed.push((*sec, left0 + c as i32 * (col_w + 16), ys[c], *sh));
            ys[c] += sh + 12;
        }
        let height = ys.iter().copied().max().unwrap_or(0) + 24;
        for (sec, x, y, sh) in placed {
            if let Some(c) = app.control_mut(sec) {
                c.ctl_mut().set_bounds(x, y, col_w, sh);
            }
        }
        if let Some(c) = app.control_mut(canvas) {
            c.ctl_mut().set_bounds(0, 0, stage_w, height.max(h));
        }
    }
    app.request_paint();
}

/// The Android entry point.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(android: ccl::widgetsets::skia::AndroidApp) {
    ccl::widgetsets::skia::android::redirect_stdio_to_logcat("gallery");
    let ws = SkiaWidgetset::new(android).expect("Skia widgetset");
    let mut app = App::new(Box::new(ws));
    let main = build(&mut app);
    app.set_main_form(Some(main));
    app.run();
}

/// The same app in a window.
#[cfg(not(target_os = "android"))]
pub fn desktop_main() {
    let mut app = App::new(Box::new(SkiaWidgetset::new().expect("window")));
    let main = build(&mut app);
    app.set_main_form(Some(main));
    app.run();
}

/// A PNG of every page in portrait (411 x 891 dp at 2.625) and landscape (891 x 411) in `dir`.
#[cfg(not(target_os = "android"))]
pub fn shots(dir: &str) {
    std::fs::create_dir_all(dir).ok();
    for (tag, w, h) in [
        ("portrait", 411, 891),
        ("landscape", 891, 411),
        ("tall", 411, 2600),
        ("dark", 411, 2600),
        ("allpage", 411, 1100),
    ] {
        let scale = if tag == "tall" || tag == "dark" || tag == "allpage" {
            1.5f32
        } else {
            2.625f32
        };
        let (ws, host) = SkiaWidgetset::headless(
            (w as f32 * scale) as i32,
            (h as f32 * scale) as i32,
            scale,
            false,
        );
        let mut app = App::new(Box::new(ws));
        let main = build(&mut app);
        app.set_main_form(Some(main));
        app.show_form(main);
        app.pump(4);
        if tag == "dark" {
            toggle_dark_theme(&mut app);
            app.pump(4);
        }
        for (i, (_, label)) in DESTINATIONS.iter().enumerate() {
            // A tap on the destination, as a finger does it (portrait: the bottom bar; landscape: the rail).
            let (x, y) = if w >= WIDE {
                (RAIL as f32 / 2.0, 16.0 + 72.0 * i as f32 + 16.0)
            } else {
                (
                    w as f32 * (i as f32 + 0.5) / DESTINATIONS.len() as f32,
                    h as f32 - 40.0,
                )
            };
            host.tap(x * scale, y * scale, true);
            app.pump(6);
            if let Some(png) = host.png(0) {
                let path = format!("{dir}/{}-{}.png", label.to_lowercase(), tag);
                std::fs::write(&path, png).ok();
            }
        }
        if tag == "allpage" {
            // The 'All' page is much taller than the window: a shot per window-full of it.
            let page = SHARED
                .with(|s| s.borrow().as_ref().map(|s| s.borrow().pages[5]))
                .expect("page");
            host.tap(
                w as f32 * scale * 0.92,
                h as f32 * scale - 40.0 * scale,
                true,
            );
            app.pump(6);
            for k in 0..14 {
                app.with_taken_as::<ScrollBox, _>(page, |app, sb| sb.scroll_to(app, 0, k * 900));
                app.pump(4);
                if let Some(png) = host.png(0) {
                    std::fs::write(format!("{dir}/all-scroll{k}.png"), png).ok();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORMS: [(&str, &str); 7] = [
        ("Shell", include_str!("../forms/Shell.rfm")),
        ("Material", include_str!("../forms/Material.rfm")),
        ("Modern", include_str!("../forms/Modern.rfm")),
        ("Classic", include_str!("../forms/Classic.rfm")),
        ("Data", include_str!("../forms/Data.rfm")),
        ("Dialogs", include_str!("../forms/Dialogs.rfm")),
        ("All", include_str!("../forms/All.rfm")),
    ];

    fn classes_in(text: &str) -> Vec<String> {
        text.lines()
            .filter_map(|l| {
                l.trim_start()
                    .strip_prefix("object ")
                    .and_then(|r| r.split_once(": "))
                    .map(|(_, c)| c.trim().to_string())
            })
            .collect()
    }

    /// Every form loads with no warning (the handlers are registered), with all the features the gallery has on.
    #[test]
    fn the_forms_load_without_warnings() {
        let (ws, _host) = SkiaWidgetset::headless(411, 891, 1.0, false);
        let mut app = App::new(Box::new(ws));
        register_handlers(&mut app);
        for (name, text) in FORMS {
            let r = ccl::rfm::load(&mut app, text).unwrap_or_else(|e| panic!("{name}.rfm: {e:?}"));
            assert!(r.warnings.is_empty(), "{name}.rfm: {:?}", r.warnings);
        }
    }

    /// The pages together show every visible control class the program has registered (but the few that need a
    /// service of their own: a web engine, a code editor, a document viewer...).
    #[test]
    fn the_pages_show_every_visible_control() {
        const SKIP: &[&str] = &[
            "Form",
            "Frame",
            "WebView",
            "Terminal",
            "CodeEdit",
            "Chart",
            "PrintPreview",
            "MarkdownView",
            "RichView",
            "Wizard",
            "DockHost",
            "OverlayPanel",
        ];
        let (ws, _host) = SkiaWidgetset::headless(411, 891, 1.0, false);
        let app = App::new(Box::new(ws));
        let shown: std::collections::HashSet<String> =
            FORMS.iter().flat_map(|(_, t)| classes_in(t)).collect();
        let mut missing = Vec::new();
        for name in app.classes.names() {
            let Some(c) = app.classes.construct(name) else {
                continue;
            };
            // (An old name of a class is the class.)
            if c.as_control().is_some()
                && c.as_form().is_none()
                && c.class_name() == name.as_str()
                && !SKIP.contains(&name.as_str())
                && !shown.contains(name)
            {
                missing.push(name.clone());
            }
        }
        assert!(missing.is_empty(), "not on any page: {missing:?}");
    }
}
