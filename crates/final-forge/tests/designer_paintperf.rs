//! The cost of painting and editing a heavy form in the designer, and a
//! picture hash that pins what it paints.
//!
//! Run with the `fastrel` profile, `--test designer_paintperf`,
//! `-- --nocapture --test-threads=1`.  It prints a table of times per
//! operation (headless widgetset: the event side of a drag, the marks the
//! surface draws, and a whole frame of the host drawn on a counting
//! canvas).  With `PAINT_HASHES` set, the hash test fails when the pixels
//! of the sample form differ from that list.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use ccl::bitmap::{Bitmap, paint_to};
use ccl::graphics::{Canvas, FillRule, Image, ImageFilter, PenStyle, PointF, TextMetrics};
use ccl::prelude::*;
use final_forge::designer::{DesignSurface, bounds_in_root};

/// A canvas that counts and hashes what is drawn, and draws nothing.
#[derive(Default)]
struct CountCanvas {
    ops: usize,
    texts: usize,
    hash: u64,
    origin: Point,
    clip: Option<Rect>,
}

impl CountCanvas {
    fn note(&mut self, tag: u8, r: Rect, extra: u64) {
        let mut h = DefaultHasher::new();
        (
            self.hash,
            tag,
            r.offset(self.origin.x, self.origin.y),
            extra,
        )
            .hash(&mut h);
        self.hash = h.finish();
        self.ops += 1;
    }
}

impl TextMetrics for CountCanvas {
    fn text_extent(&self, text: &str, _font: &Font) -> Size {
        Size::new(7 * text.chars().count() as i32, 15)
    }
}

impl Canvas for CountCanvas {
    fn fill_rect(&mut self, r: Rect, color: Color) {
        self.note(1, r, color.to_rfm().len() as u64);
    }
    fn frame_rect(&mut self, r: Rect, color: Color) {
        self.note(2, r, color.to_rfm().len() as u64);
    }
    fn line(&mut self, from: Point, to: Point, _color: Color, _style: PenStyle) {
        self.note(3, Rect::new(from.x, from.y, to.x, to.y), 0);
    }
    fn text_out(&mut self, pos: Point, text: &str, _font: &Font, _color: Color) {
        self.texts += 1;
        self.note(4, Rect::new(pos.x, pos.y, 0, 0), text.len() as u64);
    }
    fn fill_path(&mut self, path: &[Vec<PointF>], _color: Color, _rule: FillRule) {
        self.note(5, Rect::default(), path.len() as u64);
    }
    fn draw_image_ex(
        &mut self,
        dest: Rect,
        img: &Image,
        _src: Rect,
        _opacity: u8,
        _filter: ImageFilter,
    ) {
        self.note(6, dest, img.width as u64);
    }
    fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect> {
        std::mem::replace(&mut self.clip, r)
    }
    fn set_origin(&mut self, origin: Point) -> Point {
        std::mem::replace(&mut self.origin, origin)
    }
    fn origin(&self) -> Point {
        self.origin
    }
}

/// The sample form: about 450 controls in nested panels and pages, a
/// grid, images, and 20 non-visual components.
fn heavy_form() -> String {
    let mut s = String::from("object Form1: Form\n  Width = 1200\n  Height = 1000\n");
    for p in 0..6 {
        let (x, y) = (8 + (p % 3) * 392, 8 + (p / 3) * 244);
        s += &format!(
            "  object P{p}: Panel\n    Left = {x}\n    Top = {y}\n    Width = 384\n    Height = 236\n"
        );
        s += &format!(
            "    object P{p}_sub: Panel\n      Left = 4\n      Top = 4\n      Width = 376\n      Height = 60\n"
        );
        for j in 0..12 {
            let class = ["Button", "Label", "Edit", "CheckBox"][j % 4];
            s += &format!(
                "      object P{p}_s{j}: {class}\n        Left = {}\n        Top = {}\n        Width = 56\n        Height = 21\n        Caption = 'S{j}'\n      end\n",
                4 + (j % 6) * 60,
                4 + (j / 6) * 26
            );
        }
        s += "    end\n";
        for j in 0..40 {
            let class = ["Button", "Label", "Edit", "CheckBox", "Button"][j % 5];
            s += &format!(
                "    object P{p}_c{j}: {class}\n      Left = {}\n      Top = {}\n      Width = 44\n      Height = 21\n      Caption = 'C{j}'\n    end\n",
                4 + (j % 8) * 46,
                72 + (j / 8) * 32
            );
        }
        s += "  end\n";
    }
    s += "  object Pages: PageControl\n    Left = 8\n    Top = 500\n    Width = 1176\n    Height = 200\n";
    for t in 0..3 {
        s += &format!("    object Sheet{t}: TabSheet\n      Caption = 'Page {t}'\n");
        for j in 0..24 {
            let class = ["Button", "Label", "Edit"][j % 3];
            s += &format!(
                "      object T{t}_{j}: {class}\n        Left = {}\n        Top = {}\n        Width = 88\n        Height = 24\n        Caption = 'T{j}'\n      end\n",
                8 + (j % 12) * 96,
                8 + (j / 12) * 40
            );
        }
        s += "    end\n";
    }
    s += "  end\n";
    s += "  object Grid: StringGrid\n    Left = 8\n    Top = 712\n    Width = 600\n    Height = 160\n  end\n";
    for i in 0..4 {
        s += &format!(
            "  object Pic{i}: Image\n    Left = {}\n    Top = 712\n    Width = 120\n    Height = 120\n  end\n",
            620 + i * 130
        );
    }
    for i in 0..20 {
        let class = ["Timer", "OpenDialog", "SaveDialog", "ActionList"][i % 4];
        s += &format!(
            "  object NV{i}: {class}\n    Left = {}\n    Top = {}\n  end\n",
            8 + (i % 10) * 70,
            900 + (i / 10) * 44
        );
    }
    s + "end\n"
}

fn setup() -> (App, ComponentId, ComponentId, Handle<DesignSurface>) {
    let mut app = App::headless();
    let host = app.create_form::<Form>();
    app.control_mut(host)
        .unwrap()
        .ctl_mut()
        .set_bounds(-30000, -30000, 1300, 1100);
    app.control_mut(host)
        .unwrap()
        .ctl_mut()
        .set_caption("PaintPerf");
    let root = app.create::<Form>(None);
    {
        let f = app.get_mut::<Form>(root).unwrap();
        f.form.ctl.base.set_name("Form1");
        f.form.ctl.set_bounds(0, 0, 1200, 1000);
    }
    app.embed_form(root.id(), host.id());
    let surface = app.create::<DesignSurface>(Some(host.id()));
    app.set_parent(surface.id(), Some(host.id()));
    DesignSurface::attach(&mut app, surface, root.id());
    app.show_form(host);
    (app, host.id(), root.id(), surface)
}

fn load(app: &mut App, surface: Handle<DesignSurface>, text: &str) {
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.restore(app, text).unwrap());
    app.sync();
    app.process_messages();
}

fn at(app: &App, host: ComponentId, surface: Handle<DesignSurface>, p: Point) -> Point {
    let r = bounds_in_root(app, host, surface.id());
    Point::new(r.left + p.x, r.top + p.y)
}

fn find(app: &App, root: ComponentId, name: &str) -> ComponentId {
    app.find_component(root, name)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn frame(app: &App, host: ComponentId) -> CountCanvas {
    let mut c = CountCanvas::default();
    paint_to(app, host, &mut c, Point::default());
    c
}

fn per(d: Duration, n: u32) -> f64 {
    d.as_secs_f64() * 1e6 / n as f64
}

struct Row(&'static str, f64, String);

fn rows_print(rows: &[Row]) {
    eprintln!("\n{:<44} {:>12}  notes", "operation", "us / op");
    for Row(n, us, note) in rows {
        eprintln!("{n:<44} {us:>12.1}  {note}");
    }
}

#[test]
#[ignore = "bench: prints a timing table and asserts nothing"]
fn heavy_form_costs() {
    final_forge::register_languages();
    let none = ShiftState::empty();
    let (mut app, host, root, surface) = setup();
    let text = heavy_form();
    let mut rows = Vec::new();
    let t = Instant::now();
    load(&mut app, surface, &text);
    rows.push(Row(
        "open the form (restore + sync)",
        per(t.elapsed(), 1),
        format!("{} components", app.registry.owned_by(root).len()),
    ));

    // Idle frame of the host, and what the surface draws alone.
    let c = frame(&app, host);
    let t = Instant::now();
    for _ in 0..20 {
        std::hint::black_box(frame(&app, host));
    }
    rows.push(Row(
        "idle frame (paint_to host, counting canvas)",
        per(t.elapsed(), 20),
        format!("{} ops, {} texts", c.ops, c.texts),
    ));
    let t = Instant::now();
    for _ in 0..20 {
        let mut c = CountCanvas::default();
        if let Some(info) = app.paint_info(root) {
            final_forge::designer::paint_form_designing(&app, root, &mut c, &info);
        }
        std::hint::black_box(c);
    }
    rows.push(Row(
        "  of it: grid + non-visual boxes",
        per(t.elapsed(), 20),
        String::new(),
    ));
    app.get_mut::<DesignSurface>(surface)
        .unwrap()
        .designer
        .show_grid = false;
    let t = Instant::now();
    for _ in 0..20 {
        let mut c = CountCanvas::default();
        if let Some(info) = app.paint_info(root) {
            final_forge::designer::paint_form_designing(&app, root, &mut c, &info);
        }
        std::hint::black_box(c);
    }
    rows.push(Row(
        "  of it: non-visual boxes alone (grid off)",
        per(t.elapsed(), 20),
        String::new(),
    ));
    app.get_mut::<DesignSurface>(surface)
        .unwrap()
        .designer
        .show_grid = true;
    let t = Instant::now();
    for _ in 0..200 {
        std::hint::black_box(app.control(surface.id()).unwrap().overlay_marks(&app));
    }
    rows.push(Row(
        "overlay_marks, root selected",
        per(t.elapsed(), 200),
        String::new(),
    ));

    // What a mouse up does for the undo step and the layout.
    let t = Instant::now();
    let mut snap_len = 0;
    for _ in 0..10 {
        snap_len = app
            .get::<DesignSurface>(surface)
            .unwrap()
            .snapshot(&app)
            .len();
    }
    rows.push(Row(
        "snapshot of the form (undo checkpoint)",
        per(t.elapsed(), 10),
        format!("{snap_len} bytes"),
    ));
    let t = Instant::now();
    for _ in 0..50 {
        app.sync();
    }
    rows.push(Row(
        "app.sync() with nothing changed",
        per(t.elapsed(), 50),
        String::new(),
    ));

    // Hover.
    let t = Instant::now();
    for i in 0..300 {
        app.mouse_move(
            host,
            none,
            at(&app, host, surface, Point::new(20 + i * 3, 20 + i * 2)),
        );
        app.process_messages();
    }
    rows.push(Row(
        "hover mouse move",
        per(t.elapsed(), 300),
        String::new(),
    ));

    // A drag: `moves` mouse moves from `start`, marks computed after each.
    let drag = |app: &mut App,
                name: &'static str,
                rows: &mut Vec<Row>,
                start: Point,
                moves: i32,
                step: (i32, i32)| {
        let (mut spent, mut marks_t, mut nmarks) = (Duration::ZERO, Duration::ZERO, 0);
        app.mouse_down(host, MouseButton::Left, none, at(app, host, surface, start));
        app.process_messages();
        for i in 1..=moves {
            let p = at(
                app,
                host,
                surface,
                Point::new(start.x + i * step.0, start.y + i * step.1),
            );
            let t = Instant::now();
            app.mouse_move(host, none, p);
            app.process_messages();
            spent += t.elapsed();
            let t = Instant::now();
            let m = app.control(surface.id()).unwrap().overlay_marks(app);
            nmarks = nmarks.max(m.len());
            marks_t += t.elapsed();
        }
        let end = at(
            app,
            host,
            surface,
            Point::new(start.x + moves * step.0, start.y + moves * step.1),
        );
        let t = Instant::now();
        app.mouse_up(host, MouseButton::Left, none, end);
        app.process_messages();
        let up = t.elapsed();
        rows.push(Row(
            name,
            per(spent, moves as u32),
            format!(
                "marks {:.1} us, up {:.0} us, max {} marks",
                per(marks_t, moves as u32),
                per(up, 1),
                nmarks
            ),
        ));
    };

    // Move one control (in a nested panel).
    let one = find(&app, root, "P1_c13");
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, one));
    let r = bounds_in_root(&app, root, one);
    drag(
        &mut app,
        "move one control (60 moves)",
        &mut rows,
        Point::new(r.left + 10, r.top + 8),
        60,
        (1, 1),
    );
    load(&mut app, surface, &text);

    // Resize one: its bottom-right handle.
    let one = find(&app, root, "P1_c13");
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, one));
    let r = bounds_in_root(&app, root, one);
    drag(
        &mut app,
        "resize one control (60 moves)",
        &mut rows,
        Point::new(r.right, r.bottom),
        60,
        (1, 1),
    );
    load(&mut app, surface, &text);

    // Move a selection of 50.
    let mut ids: Vec<ComponentId> = (0..40)
        .map(|j| find(&app, root, &format!("P0_c{j}")))
        .collect();
    ids.extend((0..10).map(|j| find(&app, root, &format!("P1_c{j}"))));
    let t = Instant::now();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select(app, ids.clone()));
    rows.push(Row(
        "select 50 controls",
        per(t.elapsed(), 1),
        String::new(),
    ));
    let t = Instant::now();
    for _ in 0..50 {
        std::hint::black_box(app.control(surface.id()).unwrap().overlay_marks(&app));
    }
    rows.push(Row(
        "overlay_marks, 50 selected",
        per(t.elapsed(), 50),
        String::new(),
    ));
    let r = bounds_in_root(&app, root, ids[3]);
    drag(
        &mut app,
        "move selection of 50 (60 moves)",
        &mut rows,
        Point::new(r.left + 10, r.top + 8),
        60,
        (1, 1),
    );
    load(&mut app, surface, &text);

    // Rubber band over empty form area.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, root));
    drag(
        &mut app,
        "rubber band (60 moves, empty area)",
        &mut rows,
        Point::new(10, 880),
        60,
        (8, -6),
    );
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, root));

    // Dragging a non-visual component.
    let nv = find(&app, root, "NV3");
    let p = app.get_dyn(nv).unwrap().base().design_position();
    drag(
        &mut app,
        "move a non-visual box (60 moves)",
        &mut rows,
        Point::new(p.x + 10, p.y + 10),
        60,
        (1, 1),
    );
    load(&mut app, surface, &text);

    // A palette drop into a nested panel.
    app.get_mut::<DesignSurface>(surface)
        .unwrap()
        .designer
        .pending_class = Some("Button".into());
    let target = bounds_in_root(&app, root, find(&app, root, "P2"));
    drag(
        &mut app,
        "palette drop of a Button (40 moves)",
        &mut rows,
        Point::new(target.left + 150, target.top + 150),
        40,
        (2, 1),
    );
    app.get_mut::<DesignSurface>(surface)
        .unwrap()
        .designer
        .pending_class = None;
    load(&mut app, surface, &text);

    // Frame cost with a selection of 50 shown.
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select(app, ids.clone()));
    let t = Instant::now();
    for _ in 0..20 {
        std::hint::black_box(frame(&app, host));
    }
    rows.push(Row(
        "frame with 50 selected",
        per(t.elapsed(), 20),
        String::new(),
    ));
    let t = Instant::now();
    let n = 30;
    for i in 0..n {
        let mut bmp = Bitmap::filled(1300, 1100, Color::WHITE);
        paint_to(&app, host, &mut bmp.canvas(), Point::default());
        std::hint::black_box((i, bmp));
    }
    rows.push(Row(
        "frame on a software bitmap canvas",
        per(t.elapsed(), n),
        String::new(),
    ));
    rows_print(&rows);
}

/// What the sample form paints: the hash of its pixels (grid, boxes, handles and all) with nothing,
/// one control, many controls and another control selected. Each selection paints differently and
/// painting the same state again gives the same pixels; `PAINT_HASHES=<hashes>` also pins them.
#[test]
fn the_sample_forms_pixels_change_with_the_selection_and_repeat_exactly() {
    final_forge::register_languages();
    let (mut app, host, root, surface) = setup();
    load(&mut app, surface, &heavy_form());
    let mut out = Vec::new();
    let shot = |app: &App| -> u64 {
        let mut bmp = Bitmap::filled(1300, 1100, Color::WHITE);
        paint_to(app, host, &mut bmp.canvas(), Point::default());
        let mut h = DefaultHasher::new();
        bmp.image.pixels.hash(&mut h);
        h.finish()
    };
    out.push(shot(&app));
    let one = find(&app, root, "P1_c13");
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, one));
    out.push(shot(&app));
    let ids: Vec<ComponentId> = (0..40)
        .map(|j| find(&app, root, &format!("P0_c{j}")))
        .collect();
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select(app, ids));
    out.push(shot(&app));
    let nv = find(&app, root, "NV3");
    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, nv));
    out.push(shot(&app));
    assert_eq!(out[3], shot(&app), "painting the same state twice differs");
    let distinct: std::collections::HashSet<_> = out.iter().collect();
    assert_eq!(
        distinct.len(),
        out.len(),
        "a selection paints like another state: {out:?}"
    );
    let c = frame(&app, host);
    let mut h = DefaultHasher::new();
    app.get::<DesignSurface>(surface)
        .unwrap()
        .snapshot(&app)
        .hash(&mut h);
    eprintln!("snapshot hash {}", h.finish());
    eprintln!("pixel hashes {out:?}, ops {} hash {}", c.ops, c.hash);
    if let Ok(want) = std::env::var("PAINT_HASHES") {
        assert_eq!(format!("{out:?}"), want);
    }
}
