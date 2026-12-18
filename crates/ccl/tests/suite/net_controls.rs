//! N13: small control and layout gaps (`viewbox`, `uniform-grid`,
//! `grid-extras`, `domainupdown`, `animation`, `help-provider`).

use std::cell::RefCell;
use std::rc::Rc;

use ccl::animation::{Animator, Easing, animate, set_reduced_motion};
use ccl::controls::{EditCommand, PaintInfo};
use ccl::domainupdown::DomainUpDown;
use ccl::graphics::{Canvas, Image, PenStyle, TextMetrics};
use ccl::grids::{ColumnStyle, GridOption};
use ccl::helpprovider::HelpProvider;
use ccl::prelude::*;
use ccl::uniformgrid::UniformGrid;
use ccl::viewbox::{Stretch, Viewbox};

/// Loads `text`, writes it, loads that and writes again: the two texts
/// must agree.  Returns the first one.
fn round_trip(text: &str) -> String {
    let mut a = App::headless();
    let r = ccl::rfm::load(&mut a, text).expect("loads");
    assert!(
        r.warnings.iter().all(|w| w.contains("is not registered")),
        "{:?}",
        r.warnings
    );
    let first = ccl::rfm::write(&a, r.root.unwrap());
    let mut b = App::headless();
    let r2 = ccl::rfm::load(&mut b, &first).expect("loads again");
    let second = ccl::rfm::write(&b, r2.root.unwrap());
    assert_eq!(first, second, "streams back the same");
    first
}

fn load(text: &str) -> (App, ComponentId) {
    let mut app = App::headless();
    let f = ccl::rfm::load(&mut app, text).unwrap().root.unwrap();
    app.show_form(f);
    app.pump(1);
    (app, f)
}

fn bounds(app: &App, f: ComponentId, name: &str) -> Rect {
    app.control(app.find_component(f, name).unwrap())
        .unwrap()
        .ctl()
        .bounds()
}

// ---- UniformGrid ---------------------------------------------------------------

#[test]
fn uniform_grid_places_children_in_equal_cells() {
    let text = "object F: Form\n  Width = 400\n  Height = 300\n  object UniformGrid1: UniformGrid\n    Width = 200\n    Height = 100\n    BevelOuter = bvNone\n    Columns = 2\n    FirstColumn = 1\n    object Button1: Button\n    end\n    object Button2: Button\n    end\n    object Button3: Button\n    end\n  end\nend\n";
    let out = round_trip(text);
    assert!(
        out.contains("Columns = 2") && out.contains("FirstColumn = 1"),
        "{out}"
    );
    let (app, f) = load(text);
    let (b1, b2, b3) = (
        bounds(&app, f, "Button1"),
        bounds(&app, f, "Button2"),
        bounds(&app, f, "Button3"),
    );
    assert_eq!(
        (b1.left, b1.top, b1.width(), b1.height()),
        (100, 0, 100, 50),
        "first child after the empty cell"
    );
    assert_eq!((b2.left, b2.top), (0, 50));
    assert_eq!((b3.left, b3.top), (100, 50));
    // Neither fixed: a square-ish grid.
    let g = UniformGrid::default();
    assert_eq!(g.grid_size(4), (2, 2));
    assert_eq!(g.grid_size(5), (3, 2));
    let mut g = UniformGrid::default();
    g.set_rows(1);
    assert_eq!(g.grid_size(4), (4, 1));
}

// ---- Viewbox ----------------------------------------------------------------------

#[test]
fn viewbox_scales_its_content_and_fonts() {
    let text = "object F: Form\n  Width = 500\n  Height = 400\n  object Viewbox1: Viewbox\n    Width = 200\n    Height = 100\n    object Panel1: Panel\n      Width = 100\n      Height = 40\n      object Button1: Button\n        Left = 10\n        Top = 10\n        Width = 40\n        Height = 20\n        Font.Size = 10\n      end\n    end\n  end\nend\n";
    let out = round_trip(&text.replace(
        "    Width = 200\n",
        "    Width = 200\n    Stretch = smFill\n",
    ));
    assert!(out.contains("Stretch = smFill"), "{out}");
    let (mut app, f) = load(text);
    app.idle();
    app.idle();
    let vb = app.find::<Viewbox>(f, "Viewbox1").unwrap();
    assert_eq!(
        app[vb].scale(),
        (2.0, 2.0),
        "uniform: the smaller factor (200/100, not 100/40)"
    );
    let p = bounds(&app, f, "Panel1");
    assert_eq!(
        (p.left, p.top, p.width(), p.height()),
        (0, 10, 200, 80),
        "scaled panel, centered"
    );
    let b = bounds(&app, f, "Button1");
    assert_eq!(
        (b.left, b.top, b.width(), b.height()),
        (20, 20, 80, 40),
        "inner control scaled"
    );
    let bid = app.find_component(f, "Button1").unwrap();
    assert_eq!(
        app.control(bid).unwrap().ctl().font().size,
        20,
        "font scaled"
    );
    // The panel took the viewbox's font: it gets a scaled one of its own,
    // for the controls in it that inherit it.
    let pid = app.find_component(f, "Panel1").unwrap();
    let pf = app.control(pid).unwrap().ctl();
    assert!(
        !pf.parent_font() && pf.font().size >= 16,
        "inherited font scaled: {:?}",
        pf.font()
    );
    // Natural size again.
    app[vb].set_stretch(Stretch::None);
    app.pump(1);
    app.idle();
    app.idle();
    let b = bounds(&app, f, "Button1");
    assert_eq!((b.left, b.top, b.width(), b.height()), (10, 10, 40, 20));
    assert_eq!(app.control(bid).unwrap().ctl().font().size, 10);
    assert!(
        app.control(pid).unwrap().ctl().parent_font(),
        "back to the viewbox's font"
    );
    // Fill: each direction on its own.
    let mut v = Viewbox::default();
    v.set_stretch(Stretch::Fill);
    assert_eq!(
        v.factors(Size::new(100, 50), Size::new(200, 200)),
        (2.0, 4.0)
    );
    v.set_stretch(Stretch::UniformToFill);
    assert_eq!(
        v.factors(Size::new(100, 50), Size::new(200, 200)),
        (4.0, 4.0)
    );
    v.set_stretch(Stretch::Uniform);
    v.set_stretch_direction(ccl::viewbox::StretchDirection::DownOnly);
    assert_eq!(
        v.factors(Size::new(100, 50), Size::new(200, 200)),
        (1.0, 1.0)
    );
}

// ---- DomainUpDown -------------------------------------------------------------------

#[test]
fn domain_up_down_steps_through_items() {
    let text = "object F: Form\n  object DomainUpDown1: DomainUpDown\n    Items.Strings = (\n      'Low'\n      'Medium'\n      'High'\n    )\n    SelectedIndex = 1\n    Wrap = True\n    OnSelectedItemChanged = Changed\n  end\nend\n";
    let out = round_trip(text);
    assert!(
        out.contains("SelectedIndex = 1")
            && out.contains("Wrap = True")
            && out.contains("'Medium'"),
        "{out}"
    );
    let mut app = App::headless();
    let log = Rc::new(RefCell::new(Vec::new()));
    let l = log.clone();
    app.methods.register::<()>("Changed", move |_, sender, _| {
        let d = sender.downcast_ref::<DomainUpDown>().unwrap();
        l.borrow_mut().push(d.text().to_string());
    });
    let f = ccl::rfm::load(&mut app, text).unwrap().root.unwrap();
    app.show_form(f);
    let d = app.find::<DomainUpDown>(f, "DomainUpDown1").unwrap();
    assert_eq!(app[d].text(), "Medium");
    let edit = app[d].edit().unwrap();
    app.pump(1);
    assert_eq!(
        app.get::<Edit>(edit).unwrap().text(),
        "Medium",
        "the edit shows the item"
    );
    app.with_taken_as::<DomainUpDown, _>(d, |app, x| x.down_button(app));
    app.with_taken_as::<DomainUpDown, _>(d, |app, x| x.down_button(app));
    app.with_taken_as::<DomainUpDown, _>(d, |app, x| x.up_button(app));
    assert_eq!(*log.borrow(), ["High", "Low", "High"], "wraps round");
    app[d].set_wrap(false);
    app.with_taken_as::<DomainUpDown, _>(d, |app, x| x.down_button(app));
    assert_eq!(app[d].selected_index(), 2, "stops at the end");
    // The arrows of the inner up-down.
    let arrows = app
        .control(d.id())
        .unwrap()
        .ctl()
        .children()
        .iter()
        .copied()
        .find(|c| *c != edit)
        .unwrap();
    app.with_taken_as::<ccl::comctrls::UpDown, _>(arrows, |app, u| {
        let mut a = ccl::comctrls::UpDownClickArgs {
            button: ccl::comctrls::UpDownButton::Next,
        };
        ccl::fire!(u.on_click, app, u, &mut a);
    });
    app.pump(1);
    assert_eq!(
        app[d].selected_item(),
        Some("Medium"),
        "up arrow: the previous item"
    );
    app[d].set_sorted(true);
    assert_eq!(app[d].items(), ["High", "Low", "Medium"]);
    assert_eq!(
        app[d].selected_item(),
        Some("Medium"),
        "keeps the selection"
    );
}

// ---- Animator -------------------------------------------------------------------------

#[test]
fn animator_tweens_a_property() {
    set_reduced_motion(Some(false));
    assert_eq!(Easing::QuadIn.apply(0.5), 0.25);
    assert!((Easing::CubicOut.apply(0.5) - 0.875).abs() < 1e-9);
    assert!(
        (Easing::BounceOut.apply(1.0) - 1.0).abs() < 1e-9 && Easing::ElasticOut.apply(0.0) == 0.0
    );
    let text = "object F: Form\n  object Panel1: Panel\n    Left = 0\n  end\n  object Animator1: Animator\n    Target = Panel1\n    PropertyName = 'Left'\n    From = 0\n    To = 100\n    Duration = 1000\n    AutoReverse = True\n    OnFinished = Done\n  end\nend\n";
    let out = round_trip(text);
    assert!(
        out.contains("Target = Panel1")
            && out.contains("PropertyName = 'Left'")
            && out.contains("AutoReverse = True"),
        "{out}"
    );
    let mut app = App::headless();
    let done = Rc::new(RefCell::new(0));
    let d = done.clone();
    app.methods
        .register::<()>("Done", move |_, _, _| *d.borrow_mut() += 1);
    let f = ccl::rfm::load(&mut app, text).unwrap().root.unwrap();
    app.show_form(f);
    let a = app.find::<Animator>(f, "Animator1").unwrap();
    let left = |app: &App| bounds(app, f, "Panel1").left;
    app.with_taken_as::<Animator, _>(a, |app, x| x.start(app));
    assert!(app[a].running());
    app.with_taken_as::<Animator, _>(a, |app, x| x.seek(app, 500));
    assert_eq!(left(&app), 50);
    app.with_taken_as::<Animator, _>(a, |app, x| x.seek(app, 1000));
    assert_eq!(left(&app), 100);
    app.with_taken_as::<Animator, _>(a, |app, x| x.seek(app, 1500));
    assert_eq!(left(&app), 50, "on its way back");
    assert_eq!(*done.borrow(), 0);
    app.with_taken_as::<Animator, _>(a, |app, x| x.seek(app, 2000));
    assert_eq!(
        (left(&app), *done.borrow(), app[a].running()),
        (0, 1, false),
        "finished"
    );
    // `animate`: from the current value, frees itself at the end.
    let p = app.find_component(f, "Panel1").unwrap();
    let h = animate(&mut app, p, "Width", 300.0, 200);
    app.with_taken_as::<Animator, _>(h, |app, x| x.seek(app, 200));
    assert_eq!(app.control(p).unwrap().ctl().width(), 300);
    app.idle();
    assert!(!app.exists(h.id()), "released");
    // Reduced motion: straight to the end.
    set_reduced_motion(Some(true));
    let h = animate(&mut app, p, "Top", 40.0, 10_000);
    assert_eq!(app.control(p).unwrap().ctl().top(), 40);
    app.idle();
    assert!(!app.exists(h.id()));
    set_reduced_motion(None);
}

// ---- HelpProvider ----------------------------------------------------------------------

#[test]
fn help_provider_shows_help_on_f1() {
    let text = "object F: Form\n  object Edit1: Edit\n  end\n  object Edit2: Edit\n  end\n  object HelpProvider1: HelpProvider\n    HelpNamespace = 'https://example.com/help/'\n    Items = <\n      item\n        Control = Edit1\n        HelpString = 'Type your name'\n      end>\n  end\nend\n";
    let out = round_trip(text);
    assert!(
        out.contains("HelpString = 'Type your name'") && out.contains("HelpNamespace"),
        "{out}"
    );
    let (mut app, f) = load(text);
    let hp = app.find::<HelpProvider>(f, "HelpProvider1").unwrap();
    let e1 = app.find_component(f, "Edit1").unwrap();
    let e2 = app.find_component(f, "Edit2").unwrap();
    app.set_focus(e1);
    assert!(
        app.key_down(VirtualKey::F1, ShiftState::empty()),
        "F1 taken"
    );
    assert_eq!(app[hp].last_help(), Some((e1, "Type your name")));
    // A keyword: its topic, through OnHelpRequested.
    let asked = Rc::new(RefCell::new(String::new()));
    let a2 = asked.clone();
    app.with_taken_as::<HelpProvider, _>(hp, |app, h| {
        h.set_help_keyword(app, e2, "address");
        h.on_help_requested.set(move |_, _, args| {
            *a2.borrow_mut() = args.topic.clone();
            args.handled = true;
        });
    });
    app.set_focus(e2);
    assert!(app.key_down(VirtualKey::F1, ShiftState::empty()));
    assert_eq!(*asked.borrow(), "https://example.com/help/address");
    // No help: F1 goes on.
    app.with_taken_as::<HelpProvider, _>(hp, |app, h| h.set_show_help(app, e2, false));
    assert!(!app.key_down(VirtualKey::F1, ShiftState::empty()));
    let mut h = HelpProvider::default();
    h.set_help_namespace("https://x.org/docs?topic={keyword}".to_string());
    assert_eq!(h.topic_for("intro"), "https://x.org/docs?topic=intro");
    let dir = std::env::temp_dir();
    h.set_help_namespace(dir.to_string_lossy().into_owned());
    assert_eq!(h.topic_for("intro"), dir.join("intro.md").to_string_lossy());
}

// ---- grid extras ---------------------------------------------------------------------------

#[derive(Default)]
struct Ops {
    ops: Vec<String>,
    origin: Point,
}

impl TextMetrics for Ops {
    fn text_extent(&self, text: &str, _font: &Font) -> Size {
        Size::new(text.chars().count() as i32 * 7, 14)
    }
}

impl Canvas for Ops {
    fn fill_rect(&mut self, r: Rect, color: Color) {
        self.ops.push(format!("fill {r:?} {}", color.to_rfm()));
    }
    fn frame_rect(&mut self, _r: Rect, _color: Color) {}
    fn line(&mut self, _a: Point, _b: Point, _color: Color, _style: PenStyle) {}
    fn text_out(&mut self, _p: Point, t: &str, f: &Font, _c: Color) {
        self.ops.push(format!(
            "text {t}{}",
            if f.style.contains(FontStyle::Underline) {
                " (link)"
            } else {
                ""
            }
        ));
    }
    fn draw_image(&mut self, pos: Point, img: &Image) {
        self.ops
            .push(format!("image {pos:?} {}x{}", img.width, img.height));
    }
    fn set_clip(&mut self, _r: Option<Rect>) -> Option<Rect> {
        None
    }
    fn set_origin(&mut self, o: Point) -> Point {
        std::mem::replace(&mut self.origin, o)
    }
    fn origin(&self) -> Point {
        self.origin
    }
}

#[test]
fn grid_extras_format_parse_and_column_styles() {
    let text = "object F: Form\n  object StringGrid1: StringGrid\n    Width = 400\n    Height = 200\n    ColCount = 4\n    Columns = <\n      item\n        Title = 'Price'\n        Width = 80\n      end\n      item\n        Title = 'Site'\n        Width = 80\n        Style = csLink\n      end\n      item\n        Title = 'Done'\n        Width = 80\n        Style = csProgress\n        MaxValue = 10\n      end>\n    OnLinkClick = LinkClicked\n  end\nend\n";
    let out = round_trip(text);
    assert!(
        out.contains("Style = csLink")
            && out.contains("Style = csProgress")
            && out.contains("MaxValue = 10")
            && out.contains("OnLinkClick = LinkClicked"),
        "{out}"
    );
    let mut app = App::headless();
    let clicked = Rc::new(RefCell::new(Vec::new()));
    let c2 = clicked.clone();
    app.methods
        .register::<ccl::grids::GridCellArgs>("LinkClicked", move |_, _, a| {
            c2.borrow_mut().push((a.col, a.row))
        });
    let f = ccl::rfm::load(&mut app, text).unwrap().root.unwrap();
    app.show_form(f);
    app.pump(1);
    let g = app.find::<StringGrid>(f, "StringGrid1").unwrap();
    assert_eq!(app[g].column_style(2), ColumnStyle::Link);
    app[g].set_cell(1, 1, "1234.5");
    app[g].set_cell(2, 1, "x.org");
    app[g].set_cell(3, 1, "5");
    // Formatting: the stored value stays, the shown text is formatted.
    app[g].on_get_cell_text.set(|_, _, _, a| {
        if a.col == 1
            && let Ok(v) = a.value.parse::<f64>()
        {
            a.text = format!("${v:.2}");
        }
    });
    let mut c = Ops::default();
    let info = PaintInfo {
        color: Color::WINDOW,
        font: Font::default(),
        enabled: true,
        focused: false,
        client: Rect::new(0, 0, 400, 200),
    };
    app[g].paint_with_app(&app, &mut c, &info);
    assert!(c.ops.iter().any(|o| o == "text $1234.50"), "{:?}", c.ops);
    assert!(
        c.ops.iter().any(|o| o == "text x.org (link)"),
        "{:?}",
        c.ops
    );
    assert!(
        c.ops.iter().any(|o| o == "text 50%"),
        "progress text {:?}",
        c.ops
    );
    assert_eq!(app[g].cell(1, 1), "1234.5");
    // Parsing: pasted text through OnSetCellText.
    let opts = app[g].options().with(GridOption::Editing);
    app[g].set_options(opts);
    app[g]
        .on_set_cell_text
        .set(|_, _, a| a.value = a.text.trim_start_matches('$').replace(',', ""));
    app.with_taken_as::<StringGrid, _>(g, |app, x| {
        x.select(app, 1, 2);
    });
    app.set_clipboard_text("$1,000");
    assert!(app.edit_command(g, EditCommand::Paste));
    assert_eq!(app[g].cell(1, 2), "1000");
    // A click on a link cell.
    let r = app[g].cell_rect(2, 1);
    app.dispatch(
        g.id(),
        Message::MouseDown(MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x: r.left + 3,
            y: r.top + 3,
        }),
    );
    app.dispatch(
        g.id(),
        Message::MouseUp(MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x: r.left + 3,
            y: r.top + 3,
        }),
    );
    assert_eq!(*clicked.borrow(), [(2, 1)]);
    // Sorting by a column from code shows the glyph's column.
    app[g].set_cell(1, 3, "5");
    app.with_taken_as::<StringGrid, _>(g, |app, x| x.sort_by_column(app, 1, false));
    assert_eq!(app[g].sorted_column(), Some((1, false)));
    let col: Vec<String> = (1..5).map(|r| app[g].cell(1, r).to_string()).collect();
    assert_eq!(
        col,
        ["5", "1000", "1234.5", ""],
        "numbers by value, before texts"
    );
}
