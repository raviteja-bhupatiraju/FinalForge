//! Scenes of the modern, dashboard and data controls in their states, to JSON grids (see tools-b/tui_png.py).
//!   tui_dashscenes OUTDIR COLSxROWS SCENE [--depth 16|256] [--light] [--hover col,row] [--press] [--disable]
//! scenes: states, graph, palette
use ccl::prelude::*;
use ccl::reflect::Value;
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

fn add<T: Component + Control + Default + 'static>(
    app: &mut App,
    parent: ComponentId,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Handle<T> {
    let handle = app.create::<T>(Some(parent));
    app.set_parent(handle.id(), Some(parent));
    app.control_mut(handle)
        .unwrap()
        .ctl_mut()
        .set_bounds_rect(Rect::bounds(x, y, w, h));
    handle
}

fn dynamic(
    app: &mut App,
    parent: ComponentId,
    class: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    props: &[(&str, Value)],
) -> Option<ComponentId> {
    let mut comp = app.classes.construct(class)?;
    comp.as_control()?;
    comp.base_mut().name = format!("{class}{}", app.registry.iter().count());
    let id = app.insert_boxed(comp, Some(parent));
    app.set_parent(id, Some(parent));
    app.control_mut(id)?.ctl_mut().set_align(Align::None);
    app.control_mut(id)?
        .ctl_mut()
        .set_bounds_rect(Rect::bounds(x, y, w, h));
    for (name, value) in props {
        if let Some(c) = app.get_dyn_mut(id) {
            let _ = c.set_path(name, value.clone());
        }
    }
    Some(id)
}

fn s(v: &str) -> Value {
    Value::Str(v.to_string())
}
fn id_(v: &str) -> Value {
    Value::Ident(v.to_string())
}

fn label(app: &mut App, p: ComponentId, caption: &str, x: i32, y: i32) {
    let l = add::<Label>(app, p, x, y, caption.len() as i32 * 8 + 16, 24);
    if let Some(c) = app.get_dyn_mut(l.id()) {
        let _ = c.set_path("AutoSize", Value::Bool(false));
    }
    app.get_mut::<Label>(l).unwrap().set_caption(caption);
    app.control_mut(l).unwrap().ctl_mut().set_font(Font {
        style: EnumSet::empty().with(FontStyle::Bold),
        ..Font::default()
    });
}

fn states(app: &mut App, p: ComponentId, disable: bool) {
    let on = |app: &mut App, id: Option<ComponentId>| {
        if disable && let Some(id) = id {
            app.control_mut(id).unwrap().ctl_mut().set_enabled(false);
        }
    };
    // Column 1: switches, edits and pickers.
    label(app, p, "ToggleSwitch", 8, 0);
    let a = dynamic(
        app,
        p,
        "ToggleSwitch",
        8,
        24,
        160,
        24,
        &[("State", id_("tssOn")), ("Caption", s("Notifications"))],
    );
    on(app, a);
    let a = dynamic(
        app,
        p,
        "ToggleSwitch",
        8,
        48,
        160,
        24,
        &[("Caption", s("Dark mode"))],
    );
    on(app, a);
    label(app, p, "SearchBox / FilterEdit / NumberBox", 8, 80);
    let a = dynamic(app, p, "SearchBox", 8, 104, 240, 24, &[("Text", s("rust"))]);
    on(app, a);
    let a = dynamic(app, p, "SearchBox", 8, 128, 240, 24, &[]);
    on(app, a);
    let a = dynamic(
        app,
        p,
        "FilterEdit",
        8,
        152,
        240,
        24,
        &[("Text", s("*.rs"))],
    );
    on(app, a);
    let a = dynamic(
        app,
        p,
        "NumberBox",
        8,
        176,
        240,
        24,
        &[("Value", Value::Float(42.0))],
    );
    on(app, a);
    label(app, p, "DateEdit / CalcEdit / ColorButton", 8, 208);
    let a = dynamic(app, p, "DateEdit", 8, 232, 240, 24, &[]);
    on(app, a);
    let a = dynamic(
        app,
        p,
        "CalcEdit",
        8,
        256,
        240,
        24,
        &[("Value", Value::Float(42.5))],
    );
    on(app, a);
    let a = dynamic(app, p, "ColorButton", 8, 280, 240, 24, &[]);
    on(app, a);
    let a = dynamic(app, p, "ColorBox", 8, 304, 240, 24, &[]);
    on(app, a);
    // Column 2: gauges and heat maps.
    label(app, p, "Gauges", 288, 0);
    let a = dynamic(
        app,
        p,
        "RadialGauge",
        288,
        24,
        160,
        144,
        &[
            ("Value", Value::Float(72.0)),
            ("Title", s("CPU")),
            ("Units", s("%")),
        ],
    );
    on(app, a);
    let a = dynamic(
        app,
        p,
        "RadialGauge",
        456,
        24,
        160,
        144,
        &[("Value", Value::Float(31.0)), ("Title", s("Memory"))],
    );
    on(app, a);
    let a = dynamic(
        app,
        p,
        "LinearGauge",
        288,
        176,
        328,
        64,
        &[("Value", Value::Float(65.0)), ("Title", s("Disk"))],
    );
    on(app, a);
    let a = dynamic(
        app,
        p,
        "LinearGauge",
        288,
        240,
        328,
        24,
        &[("Value", Value::Float(15.0))],
    );
    on(app, a);
    label(app, p, "Sparkline", 288, 272);
    for (i, kind) in ["skLine", "skArea", "skBar", "skWinLoss"]
        .iter()
        .enumerate()
    {
        if let Some(id) = dynamic(
            app,
            p,
            "Sparkline",
            288 + i as i32 * 84,
            296,
            80,
            48,
            &[("Kind", id_(kind))],
        ) {
            if let Some(sp) = app.get_mut::<ccl::dashboard::sparkline::Sparkline>(id) {
                sp.set_values(&[
                    3.0, 5.0, 4.0, 8.0, 6.0, 9.0, -2.0, 7.0, 10.0, 6.0, 12.0, 9.0,
                ]);
            }
            on(app, Some(id));
        }
    }
    // Column 3: indicators and navigation.
    label(app, p, "Rating / Stepper / Breadcrumb", 640, 0);
    let a = dynamic(
        app,
        p,
        "Rating",
        640,
        24,
        128,
        24,
        &[("Value", Value::Float(3.0))],
    );
    on(app, a);
    if let Some(id) = dynamic(app, p, "Stepper", 640, 56, 328, 72, &[]) {
        if let Some(st) = app.get_mut::<ccl::stepper::Stepper>(id) {
            for c in ["Cart", "Address", "Payment", "Done"] {
                st.add_step(c, "");
            }
            st.set_current_step(1);
        }
        on(app, Some(id));
    }
    if let Some(id) = dynamic(app, p, "Breadcrumb", 640, 136, 328, 24, &[]) {
        if let Some(b) = app.get_mut::<ccl::breadcrumb::Breadcrumb>(id) {
            b.set_path("Home/Projects/CCL/src");
        }
        on(app, Some(id));
    }
    if let Some(id) = dynamic(app, p, "ChipGroup", 640, 168, 328, 48, &[]) {
        if let Some(g) = app.get_mut::<ccl::chip::ChipGroup>(id) {
            for (i, c) in ["Rust", "Zig", "Nim", "Pascal", "Python", "Haskell"]
                .iter()
                .enumerate()
            {
                let mut it = ccl::chip::ChipItem::new(*c);
                it.checked = i % 2 == 0;
                it.closable = i == 3;
                g.items_mut().push(it);
            }
        }
        on(app, Some(id));
    }
    label(app, p, "KpiCard", 640, 224);
    let a = dynamic(
        app,
        p,
        "KpiCard",
        640,
        248,
        160,
        96,
        &[
            ("Title", s("Errors")),
            ("Value", Value::Float(37.0)),
            ("Delta", Value::Float(-0.083)),
            ("HigherIsBetter", Value::Bool(false)),
            ("DeltaCaption", s("today")),
        ],
    );
    on(app, a);
    let a = dynamic(
        app,
        p,
        "KpiCard",
        808,
        248,
        160,
        96,
        &[
            ("Title", s("Uptime")),
            ("Value", Value::Float(99.95)),
            ("ValueFormat", s("0.00")),
            ("Delta", Value::Float(0.0)),
        ],
    );
    on(app, a);
    label(app, p, "Avatar / AvatarGroup / Badge", 8, 344);
    for (i, (n, st)) in [
        ("Ada Lovelace", "asOnline"),
        ("Alan Turing", "asBusy"),
        ("Grace Hopper", "asAway"),
        ("Linus Torvalds", "asOffline"),
    ]
    .iter()
    .enumerate()
    {
        let a = dynamic(
            app,
            p,
            "Avatar",
            8 + i as i32 * 56,
            368,
            48,
            24,
            &[("Caption", s(n)), ("Status", id_(st))],
        );
        on(app, a);
    }
    let a = dynamic(
        app,
        p,
        "Badge",
        240,
        368,
        48,
        24,
        &[("Count", Value::Int(12))],
    );
    on(app, a);
    let a = dynamic(app, p, "Badge", 296, 368, 24, 24, &[]);
    on(app, a);
    if let Some(id) = dynamic(
        app,
        p,
        "ButtonGroup",
        288,
        360,
        328,
        72,
        &[("ButtonWidth", Value::Int(80))],
    ) {
        if let Some(g) = app.get_mut::<ccl::buttongroup::ButtonGroup>(id) {
            for c in ["Day", "Week", "Month", "Year"] {
                g.items_mut().push(ccl::buttongroup::GrpButtonItem {
                    caption: c.into(),
                    ..Default::default()
                });
            }
            g.set_item_index(1);
        }
        on(app, Some(id));
    }
    label(app, p, "CJK / emoji", 640, 352);
    let a = dynamic(
        app,
        p,
        "Chip",
        640,
        376,
        200,
        24,
        &[
            ("Caption", s("日本語 chip")),
            ("Checked", Value::Bool(true)),
        ],
    );
    on(app, a);
    let a = dynamic(
        app,
        p,
        "KpiCard",
        8,
        408,
        240,
        96,
        &[
            ("Title", s("売上高 (Revenue)")),
            ("Value", Value::Float(1284500.0)),
            ("Delta", Value::Float(0.084)),
            ("DeltaCaption", s("前月比")),
        ],
    );
    on(app, a);
    if let Some(id) = dynamic(
        app,
        p,
        "HeatMap",
        288,
        440,
        328,
        120,
        &[("ColorScale", id_("hcsDiverging"))],
    ) {
        if let Some(h) = app.get_mut::<ccl::dashboard::heatmap::HeatMap>(id) {
            h.set_row_labels(["Mon", "Tue", "Wed", "Thu"]);
            h.set_column_labels(["Q1", "Q2", "Q3", "Q4", "Q5"]);
            h.set_values(vec![
                vec![-5.0, -2.0, 0.0, 3.0, 8.0],
                vec![-8.0, -1.0, 2.0, 4.0, 6.0],
                vec![-3.0, 0.0, 1.0, 5.0, 9.0],
                vec![1.0, 2.0, -4.0, -6.0, 7.0],
            ]);
        }
        on(app, Some(id));
    }
    let a = dynamic(app, p, "FlameGraph", 640, 416, 328, 144, &[]);
    if let Some(id) = a {
        use ccl::dashboard::flamegraph::FlameFrame;
        if let Some(f) = app.get_mut::<ccl::dashboard::flamegraph::FlameGraph>(id) {
            f.set_root(Some(FlameFrame::with_total(
                "main",
                100.0,
                vec![
                    FlameFrame::with_total(
                        "parse",
                        40.0,
                        vec![FlameFrame::new("lex", 15.0), FlameFrame::new("ast", 20.0)],
                    ),
                    FlameFrame::with_total(
                        "eval",
                        50.0,
                        vec![
                            FlameFrame::new("gc", 10.0),
                            FlameFrame::with_total(
                                "call",
                                30.0,
                                vec![FlameFrame::new("alloc", 12.0)],
                            ),
                        ],
                    ),
                ],
            )));
        }
        on(app, Some(id));
    }
}

fn graph(app: &mut App, p: ComponentId) {
    use ccl::graphview::{GraphEdge, GraphEdgeKind, GraphNode, GraphRow, GraphView};
    let g = add::<GraphView>(app, p, 8, 8, 960, 560);
    {
        let gv = app.get_mut::<GraphView>(g).unwrap();
        for (id, t, rows) in [
            ("a", "Order", vec!["id", "customer_id", "total"]),
            ("b", "Customer", vec!["id", "name"]),
            ("c", "Item", vec!["order_id", "sku"]),
            ("d", "Product", vec!["sku", "title"]),
        ] {
            let mut n = GraphNode::new(id, t);
            for r in rows {
                n = n.with_row(GraphRow::new(r).with_detail("int"));
            }
            n.header_color = ccl::types::Color::Rgb(70, 110, 170);
            gv.add_node(n);
        }
        gv.add_edge(GraphEdge::new("a", "b", GraphEdgeKind::ForeignKey));
        gv.add_edge(GraphEdge::new("c", "a", GraphEdgeKind::Association).with_label("belongs to"));
        gv.add_edge(GraphEdge::new("c", "d", GraphEdgeKind::Association));
    }
    app.with_taken_as::<GraphView, _>(g.id(), |app, gv| gv.auto_layout(app, false));
}

fn palette(app: &mut App, p: ComponentId) -> ComponentId {
    use ccl::cmdpalette::CommandPalette;
    label(app, p, "Behind the palette: some content", 8, 8);
    let id = app.create::<CommandPalette>(Some(p)).id();
    {
        let cp = app.get_mut::<CommandPalette>(id).unwrap();
        for (i, (c, cat)) in [
            ("Open file", "File"),
            ("Save all", "File"),
            ("Toggle theme", "View"),
            ("Zoom in", "View"),
            ("Find in files", "Edit"),
            ("Go to line", "Edit"),
        ]
        .iter()
        .enumerate()
        {
            cp.add_item(c, cat, i as i64);
        }
    }
    id
}

fn dock(app: &mut App, p: ComponentId) {
    use ccl::dockhost::DockHost;
    let id = dynamic(app, p, "DockHost", 8, 8, 960, 560, &[]).unwrap();
    app.with_taken_as::<DockHost, _>(id, |app, h| {
        for (n, c) in [
            ("explorer", "Explorer"),
            ("outline", "Outline"),
            ("search", "Search"),
        ] {
            let sheet = h.add_pane(app, n, c, None);
            let _ = sheet;
        }
    });
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or("shots".into());
    let (cols, rows) = args
        .get(2)
        .and_then(|s| s.split_once('x'))
        .and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?)))
        .unwrap_or((120, 40));
    let scene = args.get(3).cloned().unwrap_or("states".into());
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
    let mut app = App::new(Box::new(ws));
    if !args.iter().any(|a| a == "--light") {
        use ccl::styles::{StyleManager, builtin_dark};
        if !StyleManager::is_registered("System Dark") {
            StyleManager::register_style(builtin_dark());
        }
        StyleManager::set_style(&mut app, "System Dark");
    }
    let form = app.create_form::<Form>();
    {
        let f = app.form_mut(form).unwrap();
        f.set_caption("scene");
        f.ctl_mut().set_size(cols as i32 * 8, rows as i32 * 24);
    }
    let p = add::<Panel>(&mut app, form.id(), 0, 0, cols as i32 * 8, rows as i32 * 24);
    app.control_mut(p)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    let mut pal_id = None;
    match scene.as_str() {
        "graph" => graph(&mut app, p.id()),
        "palette" => pal_id = Some(palette(&mut app, p.id())),
        "dock" => dock(&mut app, p.id()),
        _ => states(&mut app, p.id(), args.iter().any(|a| a == "--disable")),
    }
    app.set_main_form(Some(form.id()));
    app.show_form(form.id());
    for _ in 0..12 {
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
    if let Some(id) = pal_id {
        app.with_taken_as::<ccl::cmdpalette::CommandPalette, _>(id, |app, cp| cp.show(app));
        for _ in 0..6 {
            app.pump(1);
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
    }
    if let Some(g) = screen.grid() {
        dump(&g, &format!("{out}/{scene}.json"));
    }
}
