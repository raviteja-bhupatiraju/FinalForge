//! Phase 0 of the layout managers (docs/layout-managers-design.md): the
//! `Layout` property, the measure/arrange protocol, the strategy engine's
//! dirty handling, and the device services.  The legacy engine's own
//! behavior is pinned by `layout_golden`.

#![cfg(feature = "layout-core")]

use std::cell::RefCell;
use std::rc::Rc;

use ccl::controls::Dirty;
use ccl::ctlext::BiDiMode;
use ccl::layout::engine::{reset_stats, stats};
use ccl::layout::protocol::*;
use ccl::layout::services::*;
use ccl::prelude::*;

/// A test-only strategy: children in a row, `gap` apart, each stretched to
/// the container's height.
#[derive(Debug)]
struct RowTest {
    gap: i32,
}

impl LayoutStrategy for RowTest {
    fn kind(&self) -> &'static str {
        "RowTest"
    }
    fn measure(&self, cx: &mut MeasureCx, _avail: Avail) -> Desired {
        let mut w = 0;
        let mut h = 0;
        for i in 0..cx.children().len() {
            let d = cx.measure_child(i, Avail::UNBOUNDED);
            let m = cx.children()[i].margin;
            w += d.size.cx + m.horizontal() + if i > 0 { self.gap } else { 0 };
            h = h.max(d.size.cy + m.vertical());
        }
        Desired::of(w, h)
    }
    fn arrange(&self, cx: &mut ArrangeCx, content: Rect) {
        let mut x = content.left;
        for i in 0..cx.children().len() {
            let d = cx.measure_child(i, Avail::UNBOUNDED);
            let m = cx.children()[i].margin;
            cx.place(
                i,
                Rect::bounds(
                    x + m.left,
                    content.top + m.top,
                    d.size.cx,
                    content.height() - m.vertical(),
                ),
            );
            x += m.left + d.size.cx + m.right + self.gap;
        }
    }
}

fn bounds(app: &App, id: impl Into<ComponentId>) -> Rect {
    app.control(id.into()).unwrap().ctl().bounds()
}

/// A form with a client-aligned panel running `RowTest`, and `n` panels in it.
fn row_scene(n: usize) -> (App, ComponentId, ComponentId, Vec<ComponentId>) {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    let host = app.create_control::<Panel>(Some(f.id()), f.id());
    app.control_mut(host)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    let mut kids = Vec::new();
    for i in 0..n {
        let k = app.create_control::<Panel>(Some(f.id()), host.id());
        app.control_mut(k)
            .unwrap()
            .ctl_mut()
            .set_size(30 + 10 * i as i32, 20);
        kids.push(k.id());
    }
    app.control_mut(host)
        .unwrap()
        .ctl_mut()
        .set_layout_strategy(Some(Rc::new(RowTest { gap: 4 })));
    app.show_form(f);
    app.pump(3);
    (app, f.id(), host.id(), kids)
}

#[test]
fn layout_property_defaults_to_none_and_is_not_streamed() {
    let src = "object F: Form\n  ClientWidth = 300\n  ClientHeight = 200\n  object P: Panel\n    Align = alClient\n    object B: Button\n    end\n  end\nend\n";
    let mut app = App::headless();
    ccl::ctlext::install();
    let f = ccl::rfm::load(&mut app, src).unwrap().root.unwrap();
    let out = ccl::rfm::write(&app, f);
    for word in ["Layout =", "DesignDensity", "OnConfigurationChanged"] {
        assert!(
            !out.contains(word),
            "{word} streamed for a form that does not use it:\n{out}"
        );
    }
    let p = app.find_component(f, "P").unwrap();
    assert_eq!(app.control(p).unwrap().ctl().layout(), Layout::None);
    assert!(app.control(p).unwrap().ctl().layout_strategy().is_none());

    // Explicit defaults load and vanish again; a non-default value stays.
    let src2 = src.replace(
        "    Align = alClient\n",
        "    Align = alClient\n    Layout = lyNone\n    DesignDensity = dd96\n",
    );
    let mut app2 = App::headless();
    let f2 = ccl::rfm::load(&mut app2, &src2).unwrap().root.unwrap();
    assert_eq!(
        ccl::rfm::write(&app2, f2),
        out,
        "lyNone / dd96 are the defaults"
    );
    let src3 = src.replace(
        "  ClientWidth = 300\n",
        "  ClientWidth = 300\n  DesignDensity = dd160\n",
    );
    let mut app3 = App::headless();
    let f3 = ccl::rfm::load(&mut app3, &src3).unwrap().root.unwrap();
    assert!(ccl::rfm::write(&app3, f3).contains("DesignDensity = dd160"));
    assert_eq!(
        app3.control(f3).unwrap().ctl().design_density(),
        DesignDensity::Dd160
    );
}

#[test]
fn default_measure_is_the_current_size_and_arranged_is_a_no_op() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let p = app.create_control::<Panel>(Some(f.id()), f.id());
    app.control_mut(p).unwrap().ctl_mut().set_size(77, 33);
    let d = app
        .control(p)
        .unwrap()
        .measure(&app, Avail::new(Some(10), None));
    assert_eq!(
        d,
        Desired::of(77, 33),
        "the avail does not change a control that does not use it"
    );
    app.with_taken(p.id(), |app, c| {
        c.as_control_mut()
            .unwrap()
            .arranged(app, Rect::bounds(0, 0, 5, 5))
    });
    assert_eq!(
        (bounds(&app, p).width(), bounds(&app, p).height()),
        (77, 33)
    );
    // An auto-sizing control reports its preferred size.
    let l = app.create_control::<Label>(Some(f.id()), f.id());
    app.get_mut::<Label>(l).unwrap().set_caption("Hello");
    app.control_mut(l).unwrap().ctl_mut().set_auto_size(true);
    app.show_form(f);
    app.pump(2);
    let want = app
        .control(l)
        .unwrap()
        .preferred_size(app.metrics())
        .unwrap();
    assert_eq!(
        app.control(l).unwrap().measure(&app, Avail::UNBOUNDED).size,
        want
    );
}

#[test]
fn a_strategy_places_children_and_the_pass_runs_once() {
    let (mut app, _f, host, kids) = row_scene(3);
    let b = |i: usize| bounds(&app, kids[i]);
    // 30, 40, 50 wide, 4 apart, the container's client height.
    let client = app.control(host).unwrap().client_rect();
    assert_eq!((b(0).left, b(0).width()), (0, 30));
    assert_eq!((b(1).left, b(1).width()), (34, 40));
    assert_eq!((b(2).left, b(2).width()), (78, 50));
    assert!(
        kids.iter()
            .all(|k| bounds(&app, *k).height() == client.height() && bounds(&app, *k).top == 0)
    );

    // Nothing changes: nothing runs.
    reset_stats();
    app.pump(3);
    assert_eq!(stats().arranges, 0, "{:?}", stats());

    // The form is resized: one pass (the children's own move-echoes are dropped).
    reset_stats();
    app.control_mut(_f).unwrap().ctl_mut().set_size(500, 400);
    app.pump(5);
    assert_eq!(stats().arranges, 1, "{:?}", stats());
    assert_eq!(
        bounds(&app, kids[0]).height(),
        app.control(host).unwrap().client_rect().height()
    );
    assert!(
        stats().skipped >= 1,
        "the echo of the pass was requested and dropped: {:?}",
        stats()
    );

    // A child's size is changed by hand: one pass puts the row right again.
    reset_stats();
    app.control_mut(kids[0]).unwrap().ctl_mut().set_size(60, 20);
    app.pump(5);
    assert_eq!(stats().arranges, 1, "{:?}", stats());
    assert_eq!(bounds(&app, kids[1]).left, 64);
}

#[test]
fn invalidating_a_measure_coalesces_into_one_pass() {
    let (mut app, _f, _host, kids) = row_scene(4);
    reset_stats();
    for _ in 0..5 {
        app.invalidate_measure(kids[2]);
        app.invalidate_measure(kids[3]);
    }
    app.pump(5);
    assert_eq!(stats().arranges, 1, "{:?}", stats());
    reset_stats();
    app.pump(3);
    assert_eq!(stats().arranges, 0);
}

#[test]
fn hidden_children_take_no_room_and_the_container_measures_by_its_strategy() {
    let (mut app, _f, host, kids) = row_scene(3);
    app.control_mut(kids[1])
        .unwrap()
        .ctl_mut()
        .set_visible(false);
    app.pump(4);
    assert_eq!(
        bounds(&app, kids[2]).left,
        34,
        "the hidden child is skipped"
    );
    let d = ccl::layout::engine::measure_container(&app, host, Avail::UNBOUNDED).unwrap();
    assert_eq!(d.size.cx, 30 + 4 + 50);
    assert!(ccl::layout::engine::measure_container(&app, kids[0], Avail::UNBOUNDED).is_none());
}

#[test]
fn removing_the_strategy_returns_to_the_legacy_engine() {
    let (mut app, _f, host, kids) = row_scene(2);
    app.control_mut(host)
        .unwrap()
        .ctl_mut()
        .set_layout_strategy(None);
    app.control_mut(kids[0])
        .unwrap()
        .ctl_mut()
        .set_align(Align::Top);
    app.control_mut(kids[1])
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    app.pump(4);
    let c = app.control(host).unwrap().client_rect();
    assert_eq!(bounds(&app, kids[0]).width(), c.width());
    assert_eq!(bounds(&app, kids[1]).width(), c.width());
}

#[cfg(feature = "i18n")]
#[test]
fn right_to_left_mirrors_a_strategy_live() {
    let (mut app, _f, host, kids) = row_scene(2);
    let w = app.control(host).unwrap().client_rect().width();
    app.control_mut(host)
        .unwrap()
        .ctl_mut()
        .set_bidi_mode(BiDiMode::RightToLeft);
    app.control_mut(host)
        .unwrap()
        .ctl_mut()
        .mark_dirty(Dirty::LAYOUT);
    app.pump(4);
    let (a, b) = (bounds(&app, kids[0]), bounds(&app, kids[1]));
    assert_eq!(a.right, w, "the first child starts at the right edge");
    assert_eq!(b.right, a.left - 4);
    // Mirror symmetry: x' = W - x - w.
    app.control_mut(host)
        .unwrap()
        .ctl_mut()
        .set_bidi_mode(BiDiMode::LeftToRight);
    app.control_mut(host)
        .unwrap()
        .ctl_mut()
        .mark_dirty(Dirty::LAYOUT);
    app.pump(4);
    assert_eq!(w - bounds(&app, kids[0]).right, a.left);
}

#[test]
fn density_insets_and_configuration_services() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    app.show_form(f);
    app.pump(2);

    // Density: monitor PPI over the unit base; a desktop form is 96.
    let d96 = app.density(f);
    assert_eq!(d96.base_ppi, 96);
    assert_eq!(d96.scale, app.form_ppi(f) as f32 / 96.0);
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_design_density(DesignDensity::Dd160);
    let d160 = app.density(f);
    assert_eq!(d160.base_ppi, 160);
    assert_eq!(d160.scale, app.form_ppi(f) as f32 / 160.0);
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_design_density(DesignDensity::Dd96);
    assert_eq!(DensityBucket::of_ppi(96), DensityBucket::Ldpi);
    assert_eq!(DensityBucket::of_ppi(160), DensityBucket::Mdpi);
    assert_eq!(DensityBucket::of_ppi(420), DensityBucket::Xxhdpi);

    // Insets are empty on the desktop.
    assert!(app.window_insets(f).is_empty());

    // Configuration: the baseline is silent, an actual change fires once.
    let seen: Rc<RefCell<Vec<(ConfigFlags, Size)>>> = Rc::default();
    let s = seen.clone();
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .ext_props_mut()
        .on_configuration_changed
        .add(move |_, _, a| s.borrow_mut().push((a.changed, a.config.size)));
    assert_eq!(
        app.update_configuration(f),
        None,
        "the first call records the baseline"
    );
    assert_eq!(app.update_configuration(f), None, "nothing changed");
    app.control_mut(f).unwrap().ctl_mut().set_size(500, 300);
    app.pump(2);
    let flags = app.update_configuration(f).unwrap();
    assert!(
        flags.contains(ConfigFlags::SIZE) && !flags.contains(ConfigFlags::SIZE_CLASS),
        "{flags:?}"
    );
    app.control_mut(f).unwrap().ctl_mut().set_size(900, 300);
    app.pump(2);
    let flags = app.update_configuration(f).unwrap();
    assert!(
        flags.contains(ConfigFlags::SIZE | ConfigFlags::SIZE_CLASS),
        "400 compact -> 900 expanded: {flags:?}"
    );
    assert_eq!(app.update_configuration(f), None);
    app.control_mut(f).unwrap().ctl_mut().set_size(300, 600);
    app.pump(2);
    assert!(
        app.update_configuration(f)
            .unwrap()
            .contains(ConfigFlags::ORIENTATION)
    );
    assert_eq!(
        seen.borrow().len(),
        3,
        "one event per change: {:?}",
        seen.borrow()
    );
    assert_eq!(SizeClass::of_width(599), SizeClass::Compact);
    assert_eq!(SizeClass::of_width(600), SizeClass::Medium);
    assert_eq!(SizeClass::of_width(840), SizeClass::Expanded);
    assert_eq!(SizeClass::of_height(479), SizeClass::Compact);
    assert_eq!(SizeClass::of_height(900), SizeClass::Expanded);
}

#[test]
fn window_events_deliver_each_forms_configuration_after_specialized_handlers() {
    use ccl::widgetset::InputEvent;

    let mut app = App::headless();
    let first = app.create_form::<Form>().id();
    let second = app.create_form::<Form>().id();
    let seen = Rc::new(RefCell::new(Vec::new()));
    for (form, width) in [(first, 400), (second, 700)] {
        let observed = seen.clone();
        let ctl = app.control_mut(form).unwrap().ctl_mut();
        ctl.set_size(width, 300);
        ctl.ext_props_mut()
            .on_configuration_changed
            .add(move |_, id, a| {
                observed
                    .borrow_mut()
                    .push((id.base().id(), a.config, a.changed));
            });
        app.show_form(form);
    }
    assert!(seen.borrow().is_empty());
    let resized = InputEvent::WindowMoved {
        form: first,
        bounds: Rect::bounds(0, 0, 900, 300),
    };
    app.handle_input(resized.clone());
    app.handle_input(resized);
    assert_eq!(
        &*seen.borrow(),
        &[(
            first,
            app.configuration(first).unwrap(),
            ConfigFlags::SIZE | ConfigFlags::SIZE_CLASS,
        )]
    );
    assert_eq!(seen.borrow()[0].1.size, Size::new(900, 300));
    assert_eq!(seen.borrow()[0].1.size_class_w, SizeClass::Expanded);

    let observed = seen.clone();
    app.on_after_monitor_dpi_changed(second, move |_, _, _| {
        assert_eq!(observed.borrow().len(), 1);
    });
    let dpi = InputEvent::DpiChanged {
        form: second,
        ppi: 144,
    };
    app.handle_input(dpi.clone());
    app.handle_input(dpi);
    assert_eq!(seen.borrow().len(), 2);
    assert_eq!(
        seen.borrow()[1],
        (
            second,
            app.configuration(second).unwrap(),
            ConfigFlags::DENSITY
        )
    );
    assert_eq!(seen.borrow()[1].1.density.device_ppi, 144);
    assert_eq!(seen.borrow()[1].1.size, Size::new(700, 300));
}
