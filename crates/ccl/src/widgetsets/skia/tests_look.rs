//! The Material 3 look of the classic controls (`[design] Look = material`): the style switch and a few pixels
//! of what the Skia widgetset paints, on a touch host (no multiple windows).

use super::*;
use crate::prelude::*;
use crate::styles::tokens;

fn add<T: Component + Control + Default + 'static>(
    app: &mut App,
    parent: ComponentId,
    name: &str,
) -> Handle<T> {
    let h = app.create_named::<T>(Some(parent), name);
    app.set_parent(h.id(), Some(parent));
    h
}

/// A 360 x 400 touch window at 1:1 with a default button, an edit, a check box and a radio button.
struct Rig {
    app: App,
    host: HeadlessHandle,
    form: ComponentId,
}

fn rig(material: bool) -> Rig {
    let (ws, host) = SkiaWidgetset::headless(360, 400, 1.0, false);
    let mut app = App::new(Box::new(ws));
    if material {
        crate::material::install(&mut app, false);
    }
    let form = app.create_form::<Form>();
    let me = form.id();
    app.form_mut(form).unwrap().ctl_mut().set_size(360, 400);
    let place = |app: &mut App, id: ComponentId, x: i32, y: i32, w: i32, h: i32| {
        app.control_mut(id)
            .unwrap()
            .ctl_mut()
            .set_bounds(x, y, w, h)
    };
    let b = add::<Button>(&mut app, me, "Go");
    app.get_mut::<Button>(b).unwrap().set_caption("Go");
    app.get_mut::<Button>(b).unwrap().set_default(true);
    place(&mut app, b.id(), 20, 20, 200, 48);
    let e = add::<Edit>(&mut app, me, "Name");
    place(&mut app, e.id(), 20, 90, 200, 48);
    let ck = add::<CheckBox>(&mut app, me, "Check");
    app.get_mut::<CheckBox>(ck).unwrap().set_checked(true);
    app.get_mut::<CheckBox>(ck).unwrap().set_caption("Check");
    app.control_mut(ck).unwrap().ctl_mut().set_auto_size(false);
    place(&mut app, ck.id(), 20, 160, 200, 48);
    let rb = add::<RadioButton>(&mut app, me, "Radio");
    app.get_mut::<RadioButton>(rb).unwrap().set_checked(true);
    app.get_mut::<RadioButton>(rb).unwrap().set_caption("Radio");
    app.control_mut(rb).unwrap().ctl_mut().set_auto_size(false);
    place(&mut app, rb.id(), 20, 220, 200, 48);
    app.set_main_form(Some(me));
    app.show_form(me);
    app.pump(3);
    Rig {
        app,
        host,
        form: me,
    }
}

fn close(a: (u8, u8, u8), b: (u8, u8, u8), tol: i32) -> bool {
    (i32::from(a.0) - i32::from(b.0)).abs() <= tol
        && (i32::from(a.1) - i32::from(b.1)).abs() <= tol
        && (i32::from(a.2) - i32::from(b.2)).abs() <= tol
}

#[test]
fn the_look_follows_the_style() {
    let (ws, _host) = SkiaWidgetset::headless(100, 100, 1.0, false);
    let mut app = App::new(Box::new(ws));
    assert!(!tokens::material_look(), "off by default");
    crate::material::install(&mut app, false);
    assert!(tokens::material_look(), "the Material style asks for it");
    assert!(
        tokens::touch() && tokens::current().touch,
        "the touch host is known to the tokens"
    );
    assert_eq!(
        tokens::current().metrics.control_height,
        48,
        "48 dp targets on touch"
    );
    crate::material::install(&mut app, true);
    assert!(tokens::material_look(), "and so does Material Dark");
    app.set_style("Native");
    assert!(!tokens::material_look(), "another style does not");
    app.set_style("Material Light");
    tokens::set_chrome(false);
    assert!(
        !tokens::material_look(),
        "without the chrome the platform's look stays"
    );
}

#[test]
fn a_desktop_host_keeps_compact_sizes() {
    let (ws, _host) = SkiaWidgetset::headless(100, 100, 1.0, true);
    let mut app = App::new(Box::new(ws));
    crate::material::install(&mut app, false);
    assert!(!tokens::touch());
    assert_eq!(tokens::current().metrics.control_height, 40);
}

#[test]
fn material_buttons_are_pills_and_edits_outlined_fields() {
    let r = rig(true);
    let primary = (0x67, 0x50, 0xA4);
    let page = (0xFE, 0xF7, 0xFF);
    // The default button is filled with the primary color; the pill's corner shows what is behind it.
    assert!(
        close(r.host.pixel(0, 40, 44).unwrap(), primary, 2),
        "default button: {:?}",
        r.host.pixel(0, 40, 44)
    );
    assert!(
        close(r.host.pixel(0, 21, 21).unwrap(), page, 6),
        "rounded corner: {:?}",
        r.host.pixel(0, 21, 21)
    );
    // The edit: a 1 dp gray outline (clGrayText) on its top edge, a rounded corner, no bevel.
    assert!(
        close(r.host.pixel(0, 120, 90).unwrap(), (0x79, 0x74, 0x7E), 3),
        "field outline: {:?}",
        r.host.pixel(0, 120, 90)
    );
    assert!(
        close(r.host.pixel(0, 20, 90).unwrap(), page, 8),
        "field corner: {:?}",
        r.host.pixel(0, 20, 90)
    );
    // The check box and the radio button: 18 / 20 dp marks, primary when on.
    assert!(
        close(r.host.pixel(0, 20 + 14, 160 + 18).unwrap(), primary, 3),
        "check mark box: {:?}",
        r.host.pixel(0, 34, 178)
    );
    assert!(
        close(r.host.pixel(0, 20 + 20, 220 + 24).unwrap(), primary, 3),
        "radio dot: {:?}",
        r.host.pixel(0, 40, 244)
    );
    let _ = (r.form, &r.app);
}

#[test]
fn the_classic_look_is_untouched_without_the_style() {
    let r = rig(false);
    let primary = (0x67, 0x50, 0xA4);
    assert!(
        !close(r.host.pixel(0, 40, 44).unwrap(), primary, 40),
        "no primary fill on a default style"
    );
    // A square button: its corner is the face, not the page behind a pill.
    let corner = r.host.pixel(0, 21, 21).unwrap();
    assert!(
        corner.0 < 0xF8 || corner.1 < 0xF8,
        "a square corner: {corner:?}"
    );
}

#[test]
fn the_dark_style_recolors_the_look() {
    let (ws, host) = SkiaWidgetset::headless(360, 400, 1.0, false);
    let mut app = App::new(Box::new(ws));
    crate::material::install(&mut app, true);
    let form = app.create_form::<Form>();
    let me = form.id();
    app.form_mut(form).unwrap().ctl_mut().set_size(360, 400);
    let b = add::<Button>(&mut app, me, "Go");
    app.get_mut::<Button>(b).unwrap().set_default(true);
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_bounds(20, 20, 200, 48);
    app.set_main_form(Some(me));
    app.show_form(me);
    app.pump(3);
    let (r, g, bl) = host.pixel(0, 40, 44).unwrap();
    // The dark primary is a light violet, not the light theme's deep one.
    assert!(
        u32::from(r) + u32::from(g) + u32::from(bl) > 3 * 0x80,
        "dark primary: {:?}",
        (r, g, bl)
    );
}

/// On a touch host nothing shows a focus ring until Tab (or an arrow key) is used; a press hides it again.
#[test]
fn touch_hosts_show_no_focus_ring_until_a_key_is_used() {
    let mut r = rig(true);
    let form = r.form;
    assert!(!r.app.focus_cues_visible(form), "no ring at start");
    r.app.note_keyboard_navigation(VirtualKey::TAB);
    assert!(r.app.focus_cues_visible(form), "Tab brings the rings");
    r.app.note_pointer_down(form);
    assert!(!r.app.focus_cues_visible(form), "a touch hides them");
}

/// The arrows of a spin edit sit inside the outline of its field, at the right end.
#[test]
fn spin_arrows_are_inside_the_field() {
    let mut r = rig(true);
    let sp = add::<crate::spin::SpinEdit>(&mut r.app, r.form, "Spin");
    r.app
        .control_mut(sp.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(20, 300, 200, 48);
    r.app.pump(3);
    let s = r.app.get::<crate::spin::SpinEdit>(sp).unwrap();
    let (e, a) = (
        s.edit().unwrap(),
        r.app
            .control(
                r.app
                    .get::<crate::spin::SpinEdit>(sp)
                    .unwrap()
                    .edit()
                    .unwrap(),
            )
            .unwrap()
            .ctl()
            .bounds(),
    );
    let _ = e;
    assert_eq!(
        a.right, 200,
        "the edit (its outline) spans the whole control"
    );
}

/// A notebook shows a Material tab strip (48 dp, the active tab under a primary indicator) and a tap on a tab turns the page.
#[test]
fn a_notebook_has_a_material_tab_strip() {
    let mut r = rig(true);
    let nb = add::<crate::cardpanel::Notebook>(&mut r.app, r.form, "Book");
    r.app
        .control_mut(nb.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 280, 360, 120);
    for name in ["One", "Two"] {
        let p = add::<crate::cardpanel::Page>(&mut r.app, nb.id(), name);
        r.app
            .get_mut::<crate::cardpanel::Page>(p)
            .unwrap()
            .set_caption(name);
    }
    r.app.pump(4);
    let primary = (0x67, 0x50, 0xA4);
    assert!(
        close(r.host.pixel(0, 90, 280 + 46).unwrap(), primary, 3),
        "indicator under the first tab: {:?}",
        r.host.pixel(0, 90, 326)
    );
    assert!(
        !close(r.host.pixel(0, 270, 280 + 46).unwrap(), primary, 30),
        "none under the second"
    );
    let page = r
        .app
        .get::<crate::cardpanel::Notebook>(nb)
        .unwrap()
        .page(&r.app, 0)
        .unwrap();
    assert_eq!(
        r.app.control(page).unwrap().ctl().height(),
        120 - 48,
        "the page sits under the strip"
    );
    r.host.tap(270.0, 300.0, true);
    r.app.pump(8);
    assert_eq!(
        r.app
            .get::<crate::cardpanel::Notebook>(nb)
            .unwrap()
            .active_index(),
        1,
        "a tap on the second tab"
    );
}

/// The tab strips and the header are flat Material bars: the selected tab has the primary indicator, the header is the tonal container.
#[test]
fn tab_bars_and_headers_are_material() {
    let mut r = rig(true);
    let tb = add::<crate::tabbar::TabBar>(&mut r.app, r.form, "Tabs");
    r.app
        .get_mut::<crate::tabbar::TabBar>(tb)
        .unwrap()
        .set_tab_index(0);
    r.app
        .control_mut(tb.id())
        .unwrap()
        .ctl_mut()
        .set_align(Align::None);
    r.app
        .control_mut(tb.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 280, 360, 48);
    let hd = add::<crate::headerctrl::HeaderControl>(&mut r.app, r.form, "Head");
    r.app
        .control_mut(hd.id())
        .unwrap()
        .ctl_mut()
        .set_align(Align::None);
    r.app
        .control_mut(hd.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 340, 360, 48);
    r.app.pump(4);
    // The header: the tonal container (clBtnFace), no classic 3-D.
    assert!(
        close(r.host.pixel(0, 300, 360).unwrap(), (0xF3, 0xED, 0xF7), 3),
        "header fill: {:?}",
        r.host.pixel(0, 300, 360)
    );
    // A hairline along the strip's content edge, in the outline-variant tone.
    let line = r.host.pixel(0, 300, 280 + 47).unwrap();
    assert!(
        !close(line, (0xFE, 0xF7, 0xFF), 2),
        "the strip's line: {line:?}"
    );
}

/// A form that opens does not scroll its scroll boxes to the first control it focuses; a later focus change does.
#[test]
fn opening_a_form_leaves_the_scroll_at_the_top() {
    let mut r = rig(true);
    let sb = add::<ScrollBox>(&mut r.app, r.form, "Scroller");
    r.app
        .control_mut(sb.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 360, 200);
    let far = add::<Edit>(&mut r.app, sb.id(), "Far");
    r.app
        .control_mut(far.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(10, 700, 200, 48);
    r.app.pump(4);
    r.app.set_focus(r.form);
    // The focus moving because a control hides or a form activates is not the user's.
    let first = r.app.get::<Edit>(far).map(|_| ());
    assert!(first.is_some());
    assert_eq!(
        r.app.get::<ScrollBox>(sb).unwrap().position().y,
        0,
        "still at the top"
    );
    r.app.set_focus(far.id());
    r.app.pump(2);
    assert!(
        r.app.get::<ScrollBox>(sb).unwrap().position().y > 0,
        "focusing the control scrolls to it"
    );
}

/// A control that sets a clip of its own (a list, a button group) cannot paint outside what its parents show: a
/// scrolled control partly out of its scroller does not cover the bar above it.
#[derive(Debug)]
struct Flood {
    ctl: ControlBase,
}

impl Default for Flood {
    fn default() -> Self {
        Flood {
            ctl: ControlBase::with_size(100, 100),
        }
    }
}

crate::impl_component!(Flood, class = "Flood", control = ctl);
impl Component for Flood {}
impl Control for Flood {
    fn paint(&self, c: &mut dyn Canvas, _info: &crate::controls::PaintInfo) {
        let all = Rect::new(-2000, -2000, 2000, 2000);
        c.set_clip(Some(all));
        c.fill_rect(all, Color::RED);
    }
}

crate::published! {
    impl Flood {
        @base ctl;
    }
}

#[test]
fn a_controls_own_clip_stays_inside_its_parents() {
    let mut r = rig(true);
    let holder = add::<Panel>(&mut r.app, r.form, "Holder");
    r.app
        .control_mut(holder.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(230, 100, 120, 150);
    let flood = add::<Flood>(&mut r.app, holder.id(), "Flood");
    r.app
        .control_mut(flood.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(10, -60, 100, 100);
    r.app.pump(4);
    let page = (0xFE, 0xF7, 0xFF);
    // Above the holder (where the control reaches): the page, not red.
    assert!(
        close(r.host.pixel(0, 300, 70).unwrap(), page, 8),
        "above the holder: {:?}",
        r.host.pixel(0, 300, 70)
    );
    // Inside it: the control's own fill.
    assert!(
        close(r.host.pixel(0, 260, 120).unwrap(), (0xFF, 0, 0), 2),
        "inside the holder: {:?}",
        r.host.pixel(0, 260, 120)
    );
}

/// The category headers are 48 dp tonal strips with a chevron expander.
#[test]
fn category_headers_are_material() {
    let mut r = rig(true);
    let tonal = (0xE6, 0xDC, 0xF0);
    let cp = add::<crate::categorypanel::CategoryPanel>(&mut r.app, r.form, "Cat");
    r.app
        .control_mut(cp.id())
        .unwrap()
        .ctl_mut()
        .set_align(Align::None);
    r.app
        .control_mut(cp.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 280, 360, 120);
    r.app.pump(4);
    let px = r.host.pixel(0, 200, 300).unwrap();
    assert!(close(px, tonal, 6), "panel header strip: {px:?}");
    let below = r.host.pixel(0, 200, 280 + 60).unwrap();
    assert!(!close(below, tonal, 6), "the body is not tonal: {below:?}");
    // The chevron (right end) is drawn in a darker color than the strip.
    let mut dark = false;
    for y in 296..312 {
        for x in 310..350 {
            dark |= !close(r.host.pixel(0, x, y).unwrap(), tonal, 40);
        }
    }
    assert!(dark, "a chevron");
    r.app
        .get_mut::<crate::categorypanel::CategoryPanel>(cp)
        .unwrap()
        .set_collapsed(true);
    assert_eq!(
        r.app.control(cp.id()).unwrap().ctl().height(),
        49,
        "collapsed to a 48 dp header"
    );

    let cb = add::<crate::buttongroup::CategoryButtons>(&mut r.app, r.form, "Btns");
    r.app
        .control_mut(cb.id())
        .unwrap()
        .ctl_mut()
        .set_align(Align::None);
    r.app
        .control_mut(cb.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 100, 200, 120);
    r.app
        .get_mut::<crate::buttongroup::CategoryButtons>(cb)
        .unwrap()
        .set_categories(vec![crate::buttongroup::ButtonCategory {
            caption: "Files".into(),
            collapsed: false,
            buttons: vec![("Open".into(), -1)],
        }]);
    r.app.pump(4);
    let px = r.host.pixel(0, 150, 120).unwrap();
    assert!(close(px, tonal, 6), "buttons header strip: {px:?}");
}
