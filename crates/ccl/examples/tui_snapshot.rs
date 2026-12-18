//! Renders forms on the headless terminal widgetset and writes every cell (character, colors, attributes) as JSON,
//! for `scripts/tui-shot.py` to turn into PNG screenshots: a look at the terminal widgetset without a terminal.
//!
//!   cargo run --example tui_snapshot --features tui -- OUTDIR [--size 110x34] [--light] [--depth 256|16|none]
//!       [--ascii] [--only NAME] [--hover COL,ROW [--press]] [--prefix after-]
//!
//! The look is the one a program gets: `CCL_TUI_THEME=classic` (or `textual`, the default) picks it.  Scenes:
//! `gallery-basic`, `gallery-lists`, `gallery-containers`, `gallery-bars` (the gallery's pages), `dialog` (a window
//! with fields and buttons over the gallery), `data` (a list view, a grid, a tree, a status bar, a menu with
//! shortcuts), `tabs` (a page control, check boxes, radio buttons, switches, progress, buttons of every kind), `menu`
//! (the gallery's View menu open) and `message` (a message box).
//! Each scene is written to `OUTDIR/<prefix><scene>.json`.

#[allow(dead_code, unused_imports)]
#[path = "tui_gallery.rs"]
mod gallery;

use ccl::prelude::*;
use ccl::reflect::Value;
use ccl::widgetsets::tui::{ColorDepth, Grid, HeadlessHandle, Rgb, TuiWidgetset};
use gallery::{add, dynamic, label, text};

fn json(g: &Grid, name: &str) -> String {
    let p = |c: Rgb| (u32::from(c.0) << 16) | (u32::from(c.1) << 8) | u32::from(c.2);
    let mut s = format!(
        "{{\"name\":\"{name}\",\"cols\":{},\"rows\":{},\"cells\":[",
        g.cols, g.rows
    );
    for (i, c) in g.cells.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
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
    s
}

struct Opts {
    out: String,
    size: (usize, usize),
    dark: bool,
    depth: Option<ColorDepth>,
    ascii: bool,
    hover: Option<(i32, i32)>,
    press: bool,
    prefix: String,
}

fn settle(app: &mut App) {
    for _ in 0..8 {
        app.pump(1);
    }
}

/// A fresh application on a headless screen, in the dark or light style.
fn screen(o: &Opts) -> (App, HeadlessHandle) {
    let (mut ws, h) = TuiWidgetset::headless(o.size.0, o.size.1);
    if let Some(d) = o.depth {
        ws.set_color_depth(d);
    }
    if o.ascii {
        h.set_unicode(false);
    }
    let mut app = App::new(Box::new(ws));
    gallery::widget_set_dark(&mut app, o.dark);
    (app, h)
}

fn shoot(o: &Opts, app: &mut App, h: &HeadlessHandle, name: &str) {
    settle(app);
    if let Some((c, r)) = o.hover {
        h.mouse_move(c, r);
        if o.press {
            h.mouse_down(c, r);
        }
        settle(app);
    }
    if let Some(g) = h.grid() {
        let path = format!("{}/{}{name}.json", o.out, o.prefix);
        std::fs::write(&path, json(&g, name)).expect("write the snapshot");
        println!("{path}");
    }
}

fn button(
    app: &mut App,
    parent: ComponentId,
    caption: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Handle<Button> {
    let b = add::<Button>(app, parent, "", x, y, w, h);
    app.get_mut::<Button>(b).unwrap().set_caption(caption);
    b
}

fn edit(
    app: &mut App,
    parent: ComponentId,
    value: &str,
    hint: &str,
    x: i32,
    y: i32,
    w: i32,
) -> Handle<Edit> {
    let e = add::<Edit>(app, parent, "", x, y, w, 24);
    app.get_mut::<Edit>(e).unwrap().set_text(value);
    app.get_mut::<Edit>(e).unwrap().set_text_hint(hint);
    e
}

fn plain(app: &mut App, parent: ComponentId, caption: &str, x: i32, y: i32, w: i32) {
    let l = add::<Label>(app, parent, "", x, y, w, 24);
    app.get_mut::<Label>(l).unwrap().set_caption(caption);
}

/// The gallery's page `page`.
fn gallery_page(o: &Opts, page: &str, name: &str) {
    let (mut app, h) = screen(o);
    let (main, _, _) = gallery::build(&mut app);
    app.set_main_form(Some(main));
    app.show_form(main);
    settle(&mut app);
    h.click_text(page);
    settle(&mut app);
    // The pointer leaves the list it clicked.
    h.mouse_move(o.size.0 as i32 - 1, o.size.1 as i32 / 2);
    shoot(o, &mut app, &h, name);
}

/// The last recorded frame that shows `text`: an overlay (a menu, a message box) runs its own loop, and the frames it
/// showed are kept while recording.
fn shoot_overlay(o: &Opts, h: &HeadlessHandle, text: &str, name: &str) {
    let frames = h.recorded();
    let Some(g) = frames.iter().rev().find(|g| g.text().contains(text)) else {
        eprintln!("{name}: no frame shows {text:?}");
        return;
    };
    let path = format!("{}/{}{name}.json", o.out, o.prefix);
    std::fs::write(&path, json(g, name)).expect("write the snapshot");
    println!("{path}");
}

/// The gallery with its View menu open (F10, then the arrows), and a message box over its Dialogs page.
fn overlays(o: &Opts, want: &dyn Fn(&str) -> bool) {
    if want("menu") {
        let (mut app, h) = screen(o);
        let (main, _, _) = gallery::build(&mut app);
        app.set_main_form(Some(main));
        app.show_form(main);
        settle(&mut app);
        h.record();
        h.key(VirtualKey(0x79), ShiftState::empty());
        h.key(VirtualKey::RIGHT, ShiftState::empty());
        h.key(VirtualKey::DOWN, ShiftState::empty());
        h.key(VirtualKey::DOWN, ShiftState::empty());
        settle(&mut app);
        shoot_overlay(o, &h, "Frames", "menu");
    }
    if want("message") {
        let (mut app, h) = screen(o);
        let (main, _, _) = gallery::build(&mut app);
        app.set_main_form(Some(main));
        app.show_form(main);
        settle(&mut app);
        h.click_text("Dialogs");
        settle(&mut app);
        h.record();
        h.click_text("Message box...");
        settle(&mut app);
        shoot_overlay(o, &h, "Do you like", "message");
    }
}

/// A window with labeled fields and the usual buttons, over the gallery.
fn dialog(o: &Opts) {
    let (mut app, h) = screen(o);
    let (main, _, _) = gallery::build(&mut app);
    app.set_main_form(Some(main));
    app.show_form(main);
    settle(&mut app);
    let dlg = app.create_form::<Form>();
    let d = dlg.id();
    {
        let f = app.form_mut(dlg).unwrap();
        f.set_caption("Connect to server");
        f.ctl_mut().set_size(560, 384);
    }
    plain(&mut app, d, "Host", 16, 24, 88);
    let host = edit(&mut app, d, "db.example.com", "", 112, 24, 424);
    plain(&mut app, d, "Port", 16, 72, 88);
    dynamic(
        &mut app,
        d,
        "SpinEdit",
        112,
        72,
        104,
        24,
        &[("MaxValue", Value::Int(65535)), ("Value", Value::Int(5432))],
    );
    plain(&mut app, d, "Database", 248, 72, 80);
    let c = add::<ComboBox>(&mut app, d, "", 336, 72, 200, 24);
    for s in ["customers", "orders", "inventory"] {
        app.get_mut::<ComboBox>(c).unwrap().items_mut().add(s);
    }
    app.get_mut::<ComboBox>(c).unwrap().set_item_index(0);
    plain(&mut app, d, "User", 16, 120, 88);
    edit(&mut app, d, "ada", "", 112, 120, 120);
    plain(&mut app, d, "Password", 248, 120, 80);
    edit(&mut app, d, "", "required", 336, 120, 200);
    plain(&mut app, d, "Notes", 16, 168, 88);
    let m = add::<Memo>(&mut app, d, "", 112, 168, 424, 96);
    app.get_mut::<Memo>(m)
        .unwrap()
        .set_text("Read-only replica.\nConnects over TLS.");
    let k = add::<CheckBox>(&mut app, d, "", 112, 288, 160, 24);
    app.get_mut::<CheckBox>(k).unwrap().set_caption("Use TLS");
    app.get_mut::<CheckBox>(k).unwrap().set_checked(true);
    let k = add::<CheckBox>(&mut app, d, "", 288, 288, 200, 24);
    app.get_mut::<CheckBox>(k)
        .unwrap()
        .set_caption("Remember password");
    let test = button(&mut app, d, "Test", 16, 336, 104, 24);
    let _ = test;
    let cancel = button(&mut app, d, "Cancel", 312, 336, 104, 24);
    app.get_mut::<Button>(cancel)
        .unwrap()
        .set_modal_result(ModalResult::Cancel);
    let ok = button(&mut app, d, "&Connect", 432, 336, 104, 24);
    app.get_mut::<Button>(ok).unwrap().set_default(true);
    app.get_mut::<Button>(ok)
        .unwrap()
        .set_modal_result(ModalResult::Ok);
    app.show_form(d);
    settle(&mut app);
    app.set_focus(host.id());
    shoot(o, &mut app, &h, "dialog");
}

/// A data window: a menu with shortcuts, a list view, a grid, a tree and a status bar.
fn data(o: &Opts) {
    let (mut app, h) = screen(o);
    let form = app.create_form::<Form>();
    let me = form.id();
    {
        let f = app.form_mut(form).unwrap();
        f.set_caption("Customers");
        f.ctl_mut().set_size(880, 720);
    }
    let menu = app.create::<MainMenu>(Some(me));
    let file = app.create_menu_item(Some(me), menu.id(), "&File").id();
    for (cap, key) in [
        ("&New", "Ctrl+N"),
        ("&Open...", "Ctrl+O"),
        ("&Save", "Ctrl+S"),
        ("&Find...", "Ctrl+F"),
        ("&Refresh", "F5"),
    ] {
        let it = app.create_menu_item(Some(me), file, cap);
        if let Some(sc) = ShortCut::parse(key) {
            app.get_mut::<MenuItem>(it).unwrap().set_shortcut(sc);
        }
    }
    app.create_menu_item(Some(me), menu.id(), "&Edit");
    app.create_menu_item(Some(me), menu.id(), "&Help");
    app.form_mut(form)
        .unwrap()
        .form_mut()
        .set_menu(Some(menu.id()));
    let sb = dynamic(&mut app, me, "StatusBar", 0, 0, 100, 24, &[]).unwrap();
    app.control_mut(sb)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Bottom);
    if let Some(s) = app.get_mut::<ccl::comctrls::StatusBar>(sb) {
        for _ in 0..3 {
            s.add_panel(200);
        }
        for (i, panel) in s.panels_mut().iter_mut().enumerate() {
            panel.text = ["12 customers", "Filter: active", "Synced 2 min ago"][i].into();
        }
    }
    label(&mut app, me, "Customers", 16, 8, 300);
    if let Some(lv) = dynamic(
        &mut app,
        me,
        "ListView",
        16,
        32,
        528,
        264,
        &[
            ("ViewStyle", Value::Ident("vsReport".into())),
            ("RowSelect", Value::Bool(true)),
        ],
    ) {
        if let Some(v) = app.get_mut::<ccl::comctrls::ListView>(lv) {
            v.add_column("Name", 176);
            v.add_column("City", 128);
            v.add_column("Orders", 72);
            v.add_column("Status", 120);
            for (n, c, k, s) in [
                ("Ada Lovelace", "London", "12", "active"),
                ("Alan Turing", "Manchester", "7", "active"),
                ("Grace Hopper", "Arlington", "31", "active"),
                ("Edsger Dijkstra", "Austin", "4", "paused"),
                ("Barbara Liskov", "Cambridge", "18", "active"),
                ("Donald Knuth", "Stanford", "9", "active"),
                ("Margaret Hamilton", "Boston", "22", "active"),
                ("Ken Thompson", "Murray Hill", "3", "closed"),
                ("Niklaus Wirth", "Zurich", "15", "active"),
                ("Frances Allen", "Peru NY", "6", "paused"),
            ] {
                v.add_item(ccl::comctrls::ListItem::new(n, &[c, k, s]));
            }
            v.set_item_index(2);
        }
        app.set_focus(lv);
    }
    label(&mut app, me, "Regions", 560, 8, 300);
    let t = add::<TreeView>(&mut app, me, "", 560, 32, 304, 264);
    if let Some(tv) = app.get_mut::<TreeView>(t) {
        let root = tv.items_mut().add(None, "World");
        for (n, kids) in [
            ("Europe", vec!["London", "Manchester", "Zurich"]),
            ("Americas", vec!["Arlington", "Austin", "Boston"]),
            ("Asia", vec![]),
        ] {
            let g = tv.items_mut().add(Some(root), n);
            for k in kids {
                tv.items_mut().add(Some(g), k);
            }
        }
        tv.full_expand();
    }
    label(&mut app, me, "Orders per quarter", 16, 312, 300);
    let g = add::<StringGrid>(&mut app, me, "", 16, 336, 528, 168);
    if let Some(c) = app.get_dyn_mut(g.id()) {
        let _ = c.set_path("DefaultRowHeight", Value::Int(24));
        let _ = c.set_path("DefaultColWidth", Value::Int(104));
    }
    if let Some(sg) = app.get_mut::<StringGrid>(g) {
        sg.set_col_count(5);
        sg.set_row_count(6);
        let head = ["Region", "Q1", "Q2", "Q3", "Q4"];
        let rows = [
            ["Europe", "120", "134", "151", "160"],
            ["Americas", "98", "110", "105", "131"],
            ["Asia", "45", "61", "77", "90"],
            ["Africa", "12", "15", "21", "24"],
            ["Oceania", "8", "9", "13", "11"],
        ];
        for (c, s) in head.iter().enumerate() {
            sg.set_cell(c, 0, s.to_string());
        }
        for (r, row) in rows.iter().enumerate() {
            for (c, s) in row.iter().enumerate() {
                sg.set_cell(c, r + 1, s.to_string());
            }
        }
    }
    label(&mut app, me, "Checked", 560, 312, 300);
    dynamic(
        &mut app,
        me,
        "CheckListBox",
        560,
        336,
        304,
        120,
        &[(
            "Items",
            Value::List(vec![
                "Send invoices".into(),
                "Archive closed".into(),
                "Notify owners".into(),
            ]),
        )],
    );
    app.set_main_form(Some(me));
    app.show_form(me);
    shoot(o, &mut app, &h, "data");
}

/// Tabs, check boxes, radio buttons, switches, progress and the kinds of buttons.
fn tabs(o: &Opts) {
    let (mut app, h) = screen(o);
    let form = app.create_form::<Form>();
    let me = form.id();
    {
        let f = app.form_mut(form).unwrap();
        f.set_caption("Settings");
        f.ctl_mut().set_size(880, 720);
    }
    let pc = add::<PageControl>(&mut app, me, "", 16, 24, 848, 552);
    let mut first = None;
    for s in ["General", "Appearance", "Network", "Advanced"] {
        let sheet = app.create_control::<TabSheet>(Some(me), pc.id());
        app.get_mut::<TabSheet>(sheet).unwrap().set_caption(s);
        first.get_or_insert(sheet.id());
    }
    let p = first.unwrap();
    let g = add::<GroupBox>(&mut app, p, "", 16, 24, 392, 216);
    app.get_mut::<GroupBox>(g).unwrap().set_caption("Behavior");
    for (i, (cap, on)) in [
        ("Start on login", true),
        ("Check for updates", true),
        ("Send usage data", false),
    ]
    .iter()
    .enumerate()
    {
        let k = add::<CheckBox>(&mut app, g.id(), "", 16, 48 + i as i32 * 24, 300, 24);
        app.get_mut::<CheckBox>(k).unwrap().set_caption(*cap);
        app.get_mut::<CheckBox>(k).unwrap().set_checked(*on);
    }
    let rg = add::<GroupBox>(&mut app, p, "", 424, 24, 392, 216);
    app.get_mut::<GroupBox>(rg).unwrap().set_caption("Theme");
    for (i, cap) in ["Light", "Dark", "Follow the terminal"].iter().enumerate() {
        let r = add::<RadioButton>(&mut app, rg.id(), "", 16, 48 + i as i32 * 24, 300, 24);
        app.get_mut::<RadioButton>(r).unwrap().set_caption(*cap);
        app.get_mut::<RadioButton>(r).unwrap().set_checked(i == 1);
    }
    plain(&mut app, rg.id(), "Animations", 16, 120, 120);
    dynamic(
        &mut app,
        rg.id(),
        "ToggleSwitch",
        200,
        120,
        160,
        24,
        &[("State", Value::Ident("tssOn".into()))],
    );
    plain(&mut app, rg.id(), "Sounds", 16, 144, 120);
    dynamic(&mut app, rg.id(), "ToggleSwitch", 200, 144, 160, 24, &[]);
    plain(&mut app, p, "Download", 16, 240, 120);
    let pb = add::<ProgressBar>(&mut app, p, "", 144, 240, 400, 24);
    app.get_mut::<ProgressBar>(pb).unwrap().set_position(65);
    plain(&mut app, p, "Indexing", 16, 264, 120);
    dynamic(
        &mut app,
        p,
        "ProgressBar",
        144,
        264,
        400,
        24,
        &[
            ("Position", Value::Int(30)),
            ("BarShowText", Value::Bool(true)),
        ],
    );
    plain(&mut app, p, "Volume", 16, 288, 120);
    dynamic(
        &mut app,
        p,
        "TrackBar",
        144,
        288,
        400,
        24,
        &[("Max", Value::Int(100)), ("Position", Value::Int(70))],
    );
    // Buttons: one row high, and three rows high (the tall form).
    let b = button(&mut app, p, "Default", 16, 336, 120, 24);
    let _ = b;
    let b = button(&mut app, p, "Primary", 152, 336, 120, 24);
    app.get_mut::<Button>(b).unwrap().set_default(true);
    dynamic(
        &mut app,
        p,
        "BitBtn",
        288,
        336,
        120,
        24,
        &[("Kind", Value::Ident("bkOK".into()))],
    );
    dynamic(
        &mut app,
        p,
        "BitBtn",
        424,
        336,
        120,
        24,
        &[("Kind", Value::Ident("bkRetry".into()))],
    );
    dynamic(
        &mut app,
        p,
        "BitBtn",
        560,
        336,
        120,
        24,
        &[("Kind", Value::Ident("bkAbort".into()))],
    );
    let d = button(&mut app, p, "Disabled", 696, 336, 120, 24);
    app.control_mut(d).unwrap().ctl_mut().set_enabled(false);
    let b = button(&mut app, p, "Save", 16, 384, 120, 72);
    app.get_mut::<Button>(b).unwrap().set_default(true);
    button(&mut app, p, "Preview", 152, 384, 120, 72);
    dynamic(
        &mut app,
        p,
        "BitBtn",
        288,
        384,
        120,
        72,
        &[("Kind", Value::Ident("bkAbort".into()))],
    );
    let focus = button(&mut app, p, "Focused", 424, 384, 120, 72);
    plain(&mut app, me, "Ready.", 16, 600, 400);
    app.set_main_form(Some(me));
    app.show_form(me);
    settle(&mut app);
    app.set_focus(focus.id());
    shoot(o, &mut app, &h, "tabs");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let flag = |n: &str| {
        args.iter()
            .position(|a| a == n)
            .and_then(|j| args.get(j + 1))
            .cloned()
    };
    let o = Opts {
        out: args
            .get(1)
            .filter(|a| !a.starts_with("--"))
            .cloned()
            .unwrap_or_else(|| "tui-shots".into()),
        size: flag("--size")
            .and_then(|s| {
                s.split_once('x')
                    .and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?)))
            })
            .unwrap_or((110, 34)),
        dark: !args.iter().any(|a| a == "--light"),
        depth: flag("--depth").and_then(|d| match d.as_str() {
            "256" => Some(ColorDepth::Ansi256),
            "16" => Some(ColorDepth::Ansi16),
            "none" => Some(ColorDepth::Mono),
            _ => None,
        }),
        ascii: args.iter().any(|a| a == "--ascii"),
        hover: flag("--hover").and_then(|v| {
            v.split_once(',')
                .and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?)))
        }),
        press: args.iter().any(|a| a == "--press"),
        prefix: flag("--prefix").unwrap_or_default(),
    };
    std::fs::create_dir_all(&o.out).expect("make the output folder");
    let only = flag("--only");
    let want = |n: &str| only.as_deref().is_none_or(|o| o == n);
    for (page, name) in [
        ("Basic", "gallery-basic"),
        ("Lists and trees", "gallery-lists"),
        ("Containers", "gallery-containers"),
        ("Bars and switches", "gallery-bars"),
    ] {
        if want(name) {
            gallery_page(&o, page, name);
        }
    }
    if want("dialog") {
        dialog(&o);
    }
    if want("data") {
        data(&o);
    }
    if want("tabs") {
        tabs(&o);
    }
    overlays(&o, &want);
    let _ = text;
}
