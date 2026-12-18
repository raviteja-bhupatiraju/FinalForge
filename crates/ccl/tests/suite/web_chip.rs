//! `Chip` and `ChipGroup` (feature `chip`): layout, hit testing, keyboard,
//! selection, closing, binding, accessibility and streaming.
//!
//! `web_render` (ignored, Windows) draws the chips, badges, avatars and
//! ratings in their states at 192 DPI in light, dark and high contrast:
//! `set CCL_WEB_PNG=<dir>` and
//! `cargo test -p ccl --test suite --features ext-modern web_render -- --ignored`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ccl::access::AccessibleRole as R;
use ccl::access::tree::{AccessAction, build_control_tree, perform_action};
use ccl::chip::{CLOSE_KEY, Chip, ChipGroup, ChipItem, ChipSelectionMode, ChipVariant};
use ccl::prelude::*;
use ccl::widgetset::NoGui;

pub(crate) fn pixel_app() -> App {
    App::new(Box::new(NoGui::pixel()))
}

pub(crate) fn form(app: &mut App) -> Handle<Form> {
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    f
}

pub(crate) fn place(app: &mut App, id: impl Into<ComponentId>, name: &str, r: Rect) {
    let c = app.control_mut(id.into()).unwrap().ctl_mut();
    c.set_name(name);
    c.set_bounds(r.left, r.top, r.width(), r.height());
}

/// Writes `form` and loads it into a fresh form.
pub(crate) fn round_trip(app: &mut App, form: ComponentId) -> (String, ComponentId) {
    let text = ccl::rfm::write(app, form);
    let f2 = app.create::<Form>(None);
    let r = ccl::rfm::load_into(app, f2, &text).unwrap();
    assert!(r.warnings.is_empty(), "{:?}\n{text}", r.warnings);
    (text, f2.id())
}

fn counter() -> (Rc<Cell<i32>>, Rc<Cell<i32>>) {
    let c = Rc::new(Cell::new(0));
    (c.clone(), c)
}

// ---- Chip ---------------------------------------------------------------------

#[test]
fn chip_sizes_to_its_content() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let c = app.create_control::<Chip>(Some(f.id()), f.id());
    app[c].ctl_mut().set_caption("Rust");
    app.sync();
    let plain = app[c].ctl().width();
    app[c].set_closable(true);
    app[c].set_icon_name("star");
    app.sync();
    let full = app[c].ctl().width();
    assert!(
        full > plain + 20,
        "an icon and a close button widen it: {plain} -> {full}"
    );
    let cr = app[c].close_button_rect();
    assert!(
        cr.right <= full && cr.left > full / 2,
        "the close button is at the end: {cr:?} in {full}"
    );
    assert_eq!(app[c].ctl().height(), ccl::chip::CHIP_HEIGHT);
}

#[test]
fn chip_clicks_toggle_a_selectable_chip_and_fire_events() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let c = app.create_control::<Chip>(Some(f.id()), f.id());
    place(&mut app, c, "Chip1", Rect::bounds(10, 10, 80, 28));
    app[c].ctl_mut().set_auto_size(false);
    let (clicks, k) = counter();
    app[c]
        .ctl_mut()
        .on_click
        .set(move |_, _, _| k.set(k.get() + 1));
    let (changes, ch) = counter();
    app[c].on_change.set(move |_, _, _| ch.set(ch.get() + 1));
    app.click_at(f.id(), Point::new(20, 20));
    assert_eq!(clicks.get(), 1);
    assert!(!app[c].checked(), "not selectable: no check");
    app[c].set_selectable(true);
    app.click_at(f.id(), Point::new(20, 20));
    assert!(app[c].checked());
    app.click_at(f.id(), Point::new(20, 20));
    assert!(!app[c].checked());
    assert_eq!((clicks.get(), changes.get()), (3, 2));
}

#[test]
fn chip_close_button_closes_unless_refused() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let c = app.create_control::<Chip>(Some(f.id()), f.id());
    place(&mut app, c, "Chip1", Rect::bounds(10, 10, 100, 28));
    app[c].ctl_mut().set_auto_size(false);
    app[c].set_closable(true);
    let keep = Rc::new(Cell::new(true));
    let k = keep.clone();
    let (closes, n) = counter();
    app[c].on_close.set(move |_, _, a| {
        n.set(n.get() + 1);
        a.allow = !k.get();
    });
    let (clicks, cl) = counter();
    app[c]
        .ctl_mut()
        .on_click
        .set(move |_, _, _| cl.set(cl.get() + 1));
    let cr = app[c].close_button_rect();
    let at = Point::new(10 + cr.left + cr.width() / 2, 10 + cr.top + cr.height() / 2);
    app.click_at(f.id(), at);
    assert_eq!(
        (closes.get(), clicks.get()),
        (1, 0),
        "the close button does not click the chip"
    );
    assert!(app[c].ctl().visible(), "OnClose refused");
    keep.set(false);
    app.click_at(f.id(), at);
    assert!(!app[c].ctl().visible());
}

#[test]
fn chip_keyboard_space_toggles_and_delete_closes() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let c = app.create_control::<Chip>(Some(f.id()), f.id());
    place(&mut app, c, "Chip1", Rect::bounds(10, 10, 100, 28));
    app[c].set_selectable(true);
    app.show_form(f.id());
    app.set_focus(c.id());
    app.key_down(VirtualKey::SPACE, ShiftState::empty());
    assert!(app[c].checked());
    app.key_down(VirtualKey::RETURN, ShiftState::empty());
    assert!(!app[c].checked());
    app.key_down(VirtualKey::DELETE, ShiftState::empty());
    assert!(app[c].ctl().visible(), "not closable");
    app[c].set_closable(true);
    app.key_down(VirtualKey::DELETE, ShiftState::empty());
    assert!(!app[c].ctl().visible());
}

#[test]
fn chip_streams() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let c = app.create_control::<Chip>(Some(f.id()), f.id());
    place(&mut app, c, "Chip1", Rect::bounds(10, 10, 100, 28));
    app[c].ctl_mut().set_caption("Open");
    app[c].set_selectable(true);
    app[c].set_checked(true);
    app[c].set_closable(true);
    app[c].set_variant(ChipVariant::Outlined);
    app[c].set_icon_name("folder");
    app[c].set_chip_color(Color::Rgb(0, 120, 212));
    let (text, f2) = round_trip(&mut app, f.id());
    assert!(
        text.contains("Variant = cvOutlined") && text.contains("IconName = 'folder'"),
        "{text}"
    );
    let c2 = app.find::<Chip>(f2, "Chip1").unwrap();
    let c2 = &app[c2];
    assert!(c2.checked() && c2.closable() && c2.selectable());
    assert_eq!(
        (c2.variant(), c2.icon_name(), c2.chip_color()),
        (ChipVariant::Outlined, "folder", Color::Rgb(0, 120, 212))
    );
}

#[test]
fn chip_accessibility() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let c = app.create_control::<Chip>(Some(f.id()), f.id());
    place(&mut app, c, "Chip1", Rect::bounds(10, 10, 100, 28));
    app[c].ctl_mut().set_caption("Wide");
    app.show_form(f.id());
    let tree = build_control_tree(&app, c.id()).unwrap();
    let n = tree.get(tree.root).unwrap();
    assert_eq!((n.info.role, n.info.name.as_str()), (R::PushButton, "Wide"));
    app[c].set_selectable(true);
    app[c].set_closable(true);
    let tree = build_control_tree(&app, c.id()).unwrap();
    let n = tree.get(tree.root).unwrap();
    assert_eq!(
        (n.info.role, n.info.states.checked),
        (R::CheckButton, Some(false))
    );
    assert!(tree.find("Remove Wide").is_some(), "{}", tree.dump());
    assert!(perform_action(&mut app, c.id(), None, &AccessAction::Click));
    assert!(app[c].checked());
    assert!(perform_action(
        &mut app,
        c.id(),
        Some(CLOSE_KEY),
        &AccessAction::Click
    ));
    assert!(!app[c].ctl().visible());
}

// ---- ChipGroup ------------------------------------------------------------------

fn group(app: &mut App, f: ComponentId, captions: &[&str], w: i32) -> Handle<ChipGroup> {
    let g = app.create_control::<ChipGroup>(Some(f), f);
    place(app, g, "Chips", Rect::bounds(10, 10, w, 120));
    for c in captions {
        app[g].add(*c);
    }
    g
}

#[test]
fn chip_group_wraps_into_rows() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = group(
        &mut app,
        f.id(),
        &["One", "Two", "Three", "Four", "Five", "Six"],
        400,
    );
    let wide = app[g].chip_rects(&app);
    assert!(
        wide.iter().all(|r| r.top == wide[0].top),
        "one row: {wide:?}"
    );
    app[g].ctl_mut().set_bounds(10, 10, 150, 120);
    let narrow = app[g].chip_rects(&app);
    let rows: std::collections::BTreeSet<i32> = narrow.iter().map(|r| r.top).collect();
    assert!(rows.len() >= 2, "wraps: {narrow:?}");
    assert!(
        narrow.iter().all(|r| r.right <= 150),
        "nothing past the edge: {narrow:?}"
    );
    // Rows are a chip height plus spacing apart; chips in a row do not overlap.
    let tops: Vec<i32> = rows.into_iter().collect();
    assert_eq!(tops[1] - tops[0], app[g].chip_height() + app[g].spacing());
    for w in narrow.windows(2) {
        if w[0].top == w[1].top {
            assert!(w[1].left >= w[0].right + app[g].spacing());
        }
    }
    // Auto-size fits the rows.
    app[g].ctl_mut().set_auto_size(true);
    app.sync();
    let bottom = narrow.iter().map(|r| r.bottom).max().unwrap();
    assert_eq!(app[g].ctl().height(), bottom + 3);
}

#[test]
fn chip_group_selection_modes() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = group(&mut app, f.id(), &["A", "B", "C"], 300);
    let clicks = Rc::new(RefCell::new(Vec::new()));
    let cl = clicks.clone();
    app[g]
        .on_item_click
        .set(move |_, _, a| cl.borrow_mut().push(a.index));
    let (sel, s) = counter();
    app[g]
        .on_selection_change
        .set(move |_, _, _| s.set(s.get() + 1));
    // Checked chips grow a check mark (the chips after them move): the
    // place is looked up before each click.
    let at = |app: &App, i: usize| {
        let r = app[g].chip_rects(app)[i];
        Point::new(10 + r.left + 6, 10 + r.top + 8)
    };
    let click = |app: &mut App, i: usize| {
        let p = at(app, i);
        app.click_at(f.id(), p);
    };
    click(&mut app, 1);
    assert_eq!(*clicks.borrow(), [1]);
    assert!(
        app[g].checked_indices().is_empty() && sel.get() == 0,
        "csmNone checks nothing"
    );
    app[g].set_selection_mode(ChipSelectionMode::Single);
    click(&mut app, 0);
    click(&mut app, 2);
    assert_eq!(app[g].checked_indices(), [2]);
    assert_eq!(app[g].item_index(), 2);
    click(&mut app, 2);
    assert!(
        app[g].checked_indices().is_empty(),
        "a click on the checked chip clears it"
    );
    app[g].set_selection_mode(ChipSelectionMode::Multi);
    click(&mut app, 0);
    click(&mut app, 1);
    assert_eq!(app[g].checked_captions(), ["A", "B"]);
    assert_eq!(sel.get(), 5);
    // A disabled chip does nothing.
    app[g].items_mut().get_mut(2).unwrap().enabled_off = true;
    click(&mut app, 2);
    assert_eq!(app[g].checked_indices(), [0, 1]);
}

#[test]
fn chip_group_close_buttons_remove_chips_unless_refused() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = group(&mut app, f.id(), &["Keep", "Go", "Stay"], 300);
    for i in 0..3 {
        app[g].items_mut().get_mut(i).unwrap().closable = true;
    }
    app[g].on_item_close.set(|_, s, a| {
        let g = s.downcast_ref::<ChipGroup>().unwrap();
        a.allow = g.items().get(a.index as usize).unwrap().caption != "Keep";
    });
    let rects = app[g].chip_rects(&app);
    let hit = app[g].hit_test(
        &app,
        rects[1].right - 10,
        rects[1].top + rects[1].height() / 2,
    );
    assert_eq!(hit, Some((1, true)), "the close button of chip 1");
    assert_eq!(
        app[g].hit_test(&app, rects[1].left + 8, rects[1].top + 8),
        Some((1, false))
    );
    assert_eq!(app[g].hit_test(&app, 399, 119), None);
    let close = |r: Rect| Point::new(10 + r.right - 10, 10 + r.top + r.height() / 2);
    app.click_at(f.id(), close(rects[1]));
    assert_eq!(
        app[g]
            .items()
            .iter()
            .map(|i| i.caption.as_str())
            .collect::<Vec<_>>(),
        ["Keep", "Stay"]
    );
    app.click_at(f.id(), close(rects[0]));
    assert_eq!(app[g].items().len(), 2, "OnItemClose refused");
}

#[test]
fn chip_group_roving_keyboard_focus() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = group(&mut app, f.id(), &["A", "B", "C", "D"], 300);
    app[g].set_selection_mode(ChipSelectionMode::Multi);
    app[g].items_mut().get_mut(3).unwrap().closable = true;
    app.show_form(f.id());
    app.set_focus(g.id());
    let key = |app: &mut App, k: VirtualKey| app.key_down(k, ShiftState::empty());
    key(&mut app, VirtualKey::RIGHT);
    key(&mut app, VirtualKey::RIGHT);
    assert_eq!(app[g].focus_index(), 2);
    key(&mut app, VirtualKey::SPACE);
    assert_eq!(app[g].checked_indices(), [2]);
    key(&mut app, VirtualKey::LEFT);
    key(&mut app, VirtualKey::HOME);
    assert_eq!(app[g].focus_index(), 0);
    key(&mut app, VirtualKey::DELETE);
    assert_eq!(app[g].items().len(), 4, "chip 0 is not closable");
    key(&mut app, VirtualKey::END);
    key(&mut app, VirtualKey::DELETE);
    assert_eq!(app[g].items().len(), 3);
    assert_eq!(app[g].focus_index(), 2, "the focus stays in range");
}

#[test]
fn chip_group_streams_its_items() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = group(&mut app, f.id(), &[], 300);
    app[g].set_selection_mode(ChipSelectionMode::Multi);
    app[g].set_variant(ChipVariant::Outlined);
    app[g].items_mut().push(ChipItem {
        caption: "Red".into(),
        checked: true,
        closable: true,
        hint: "Warm".into(),
        icon_name: "star".into(),
        tag: 7,
        ..Default::default()
    });
    app[g].items_mut().push(ChipItem {
        caption: "Blue".into(),
        enabled_off: true,
        ..Default::default()
    });
    let (text, f2) = round_trip(&mut app, f.id());
    assert!(
        text.contains("SelectionMode = csmMulti") && text.contains("Caption = 'Red'"),
        "{text}"
    );
    let g2 = app.find::<ChipGroup>(f2, "Chips").unwrap();
    assert_eq!(
        app[g2].items().iter().collect::<Vec<_>>(),
        app[g].items().iter().collect::<Vec<_>>()
    );
    assert_eq!(app[g2].variant(), ChipVariant::Outlined);
}

#[test]
fn chip_group_accessibility_items() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = group(&mut app, f.id(), &["Alpha", "Beta"], 300);
    app[g].set_selection_mode(ChipSelectionMode::Single);
    app[g].items_mut().get_mut(1).unwrap().closable = true;
    app.show_form(f.id());
    let tree = build_control_tree(&app, g.id()).unwrap();
    let kids = tree.children_of(tree.root);
    assert_eq!(kids.len(), 2, "{}", tree.dump());
    assert_eq!(
        (
            kids[0].info.role,
            kids[0].info.name.as_str(),
            kids[0].info.states.checked
        ),
        (R::CheckButton, "Alpha", Some(false))
    );
    assert!(tree.find("Remove Beta").is_some());
    assert!(perform_action(
        &mut app,
        g.id(),
        Some(0),
        &AccessAction::Click
    ));
    assert_eq!(app[g].checked_indices(), [0]);
    assert!(perform_action(
        &mut app,
        g.id(),
        Some(CLOSE_KEY + 1),
        &AccessAction::Click
    ));
    assert_eq!(app[g].items().len(), 1);
}

ccl::observable! {
    #[derive(Debug, Default, Clone)]
    pub struct Tag {
        name, set_name: String => Name: Str;
    }
}

#[test]
fn chip_group_is_a_list_binding_target() {
    use ccl::binding::{ListBinding, ObservableList};
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = group(&mut app, f.id(), &[], 300);
    app[g].set_selection_mode(ChipSelectionMode::Single);
    let tag = |n: &str| {
        let mut t = Tag::default();
        t.set_name(n.into());
        t
    };
    let list = ObservableList::from_vec(vec![tag("news"), tag("sport"), tag("tech")]);
    let link = app.create::<ListBinding>(Some(f.id()));
    app[link].set_source_list(Some(list.as_object_list()));
    app[link].set_target(Some(g.id()));
    app[link].set_display_path("Name");
    app.pump(2);
    assert_eq!(
        app[g]
            .items()
            .iter()
            .map(|i| i.caption.as_str())
            .collect::<Vec<_>>(),
        ["news", "sport", "tech"]
    );
    list.push(tag("art"));
    app.pump(2);
    assert_eq!(app[g].items().len(), 4);
}

#[test]
fn chip_group_shows_sample_chips_while_designing() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = group(&mut app, f.id(), &[], 300);
    app[g]
        .ctl_mut()
        .base
        .state
        .include(ccl::component::ComponentStateFlag::Designing);
    let mut c = ccl::graphics::RecordingCanvas::default();
    let info = app.paint_info(g.id()).unwrap();
    app.control(g.id())
        .unwrap()
        .paint_with_app(&app, &mut c, &info);
    let ops = c.ops.join("\n");
    assert!(
        ops.contains("Design") && ops.contains("Accessibility"),
        "{ops}"
    );
}

// ---------------------------------------------------------------------------
// Rendering at 192 DPI (Windows, GDI): every class of this package
// ---------------------------------------------------------------------------

#[cfg(all(windows, feature = "badge", feature = "avatar", feature = "rating"))]
pub(crate) mod render {
    use super::*;
    use ccl::graphics::{Canvas, Image};
    use ccl::widgetsets::win32::canvas::{GdiCanvas, GdiMetrics};
    use ccl::widgetsets::win32::ffi::*;

    /// Paints `paint` on a `lw` x `lh` (logical) bitmap at `dpi`.
    pub fn render(lw: i32, lh: i32, dpi: i32, paint: impl FnOnce(&mut dyn Canvas)) -> Image {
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

    /// Paints control `id` at `at`, as focused or not.
    pub fn paint_control(app: &App, id: ComponentId, c: &mut dyn Canvas, at: Point, focused: bool) {
        let Some(ctl) = app.control(id) else { return };
        let mut info = app.paint_info(id).unwrap();
        info.focused = focused;
        let b = Rect::bounds(at.x, at.y, ctl.ctl().width(), ctl.ctl().height());
        let o = c.set_origin(Point::default());
        let clip = c.set_clip(Some(b));
        c.set_origin(at);
        ctl.paint_with_app(app, c, &info);
        c.set_origin(Point::default());
        c.set_clip(clip);
        c.set_origin(o);
    }

    /// The high contrast black colors.
    pub fn hc_black_style() -> ccl::styles::Style {
        use ccl::types::SystemColor as S;
        let mut st = ccl::styles::Style::new("HC Test Black", true);
        for s in S::ALL {
            let v: u32 = match s {
                S::Highlight | S::MenuHighlight | S::Accent => 0x1AEBFF,
                S::HighlightText => 0x000000,
                S::GrayText => 0x3FF23F,
                S::HotLight => 0xFFFF00,
                S::BtnText
                | S::WindowText
                | S::MenuText
                | S::InfoText
                | S::CaptionText
                | S::InactiveCaptionText => 0xFFFFFF,
                S::BtnShadow
                | S::BtnHighlight
                | S::WindowFrame
                | S::ActiveBorder
                | S::InactiveBorder
                | S::DkShadow3D
                | S::Light3D => 0xFFFFFF,
                _ => 0x000000,
            };
            st.set_color(
                *s,
                Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)),
            );
        }
        st
    }
}

#[cfg(all(windows, feature = "badge", feature = "avatar", feature = "rating"))]
#[test]
#[ignore = "tool: writes PNG screenshots (CCL_SHOTS or a temp folder)"]
fn web_render() {
    use ccl::avatar::{Avatar, AvatarGroup, AvatarShape, AvatarStatus};
    use ccl::badge::Badge;
    use ccl::graphics::Canvas;
    use ccl::rating::Rating;
    use ccl::visuals;
    let dir = std::env::var("CCL_WEB_PNG").unwrap_or_else(|_| {
        std::env::temp_dir()
            .join("ccl-shots")
            .to_string_lossy()
            .into_owned()
    });
    std::fs::create_dir_all(&dir).unwrap();
    visuals::set_motion_override(Some(false));
    for theme in ["light", "dark", "hc"] {
        let mut app = pixel_app();
        ccl::styles::bundled::register_all();
        match theme {
            "dark" => {
                visuals::set_high_contrast_override(Some(false));
                assert!(app.set_style("Windows11 Dark"));
            }
            "hc" => {
                app.register_style(render::hc_black_style());
                assert!(app.set_style("HC Test Black"));
                visuals::set_high_contrast_override(Some(true));
            }
            _ => {
                visuals::set_high_contrast_override(Some(false));
                app.set_style("Native");
            }
        }
        let f = form(&mut app);
        let fid = f.id();
        // Rows: (label, controls made fresh for each state column).
        let states = ["normal", "hover", "checked / set", "focused", "disabled"];
        let (cw, lw, rh) = (190, 110, 52);
        type Make = Box<dyn Fn(&mut App, ComponentId, usize) -> ComponentId>;
        let rows: Vec<(&str, Make)> = vec![
            (
                "Chip",
                Box::new(|app, f, st| {
                    let c = app.create_control::<Chip>(Some(f), f);
                    app[c].ctl_mut().set_caption("Design");
                    app[c].set_selectable(true);
                    app[c].set_checked(st == 2);
                    app[c].ctl_mut().set_auto_size(false);
                    app[c].ctl_mut().set_bounds(0, 0, 90, 34);
                    c.id()
                }),
            ),
            (
                "Chip icon+close",
                Box::new(|app, f, st| {
                    let c = app.create_control::<Chip>(Some(f), f);
                    app[c].ctl_mut().set_caption("Folder");
                    app[c].set_icon_name("folder");
                    app[c].set_closable(true);
                    app[c].set_selectable(true);
                    app[c].set_checked(st == 2);
                    app[c].ctl_mut().set_auto_size(false);
                    app[c].ctl_mut().set_bounds(0, 0, 120, 34);
                    c.id()
                }),
            ),
            (
                "Chip outlined",
                Box::new(|app, f, st| {
                    let c = app.create_control::<Chip>(Some(f), f);
                    app[c].ctl_mut().set_caption("Outlined");
                    app[c].set_variant(ChipVariant::Outlined);
                    app[c].set_closable(st != 2);
                    app[c].set_chip_color(if st == 2 {
                        Color::Rgb(16, 124, 16)
                    } else {
                        Color::DEFAULT
                    });
                    app[c].ctl_mut().set_auto_size(false);
                    app[c].ctl_mut().set_bounds(0, 0, 120, 34);
                    c.id()
                }),
            ),
            (
                "ChipGroup",
                Box::new(|app, f, st| {
                    let g = app.create_control::<ChipGroup>(Some(f), f);
                    app[g].ctl_mut().set_bounds(0, 0, 180, 72);
                    app[g].set_selection_mode(ChipSelectionMode::Multi);
                    for (i, s) in ["Rust", "Nim", "Zig", "C"].iter().enumerate() {
                        app[g].add(*s);
                        app[g].items_mut().get_mut(i).unwrap().checked = st == 2 && i % 2 == 0;
                    }
                    app[g].items_mut().get_mut(3).unwrap().closable = true;
                    app[g].set_focus_index(1);
                    g.id()
                }),
            ),
            (
                "Badge",
                Box::new(|app, f, st| {
                    let b = app.create_control::<Badge>(Some(f), f);
                    app[b].set_count([3, 3, 120, 7, 5][st]);
                    if st == 3 {
                        app[b].set_dot(true);
                    }
                    if st == 1 {
                        app[b].set_text("New");
                    }
                    app[b].ctl_mut().set_auto_size(false);
                    app[b].ctl_mut().set_bounds(0, 0, 40, 22);
                    b.id()
                }),
            ),
            (
                "Avatar",
                Box::new(|app, f, st| {
                    let a = app.create_control::<Avatar>(Some(f), f);
                    app[a].ctl_mut().set_bounds(0, 0, 44, 44);
                    app[a].ctl_mut().set_caption(
                        [
                            "Ada Lovelace",
                            "Grace Hopper",
                            "Alan Turing",
                            "Linus",
                            "Barbara Liskov",
                        ][st],
                    );
                    app[a].set_status(
                        [
                            AvatarStatus::Online,
                            AvatarStatus::Away,
                            AvatarStatus::Busy,
                            AvatarStatus::Offline,
                            AvatarStatus::None,
                        ][st],
                    );
                    if st == 3 {
                        app[a].set_shape(AvatarShape::RoundedSquare);
                        let mut img = ccl::graphics::Image::new(32, 32);
                        for y in 0..32 {
                            for x in 0..32 {
                                img.set_pixel(
                                    x,
                                    y,
                                    0xFF00_0000
                                        | ((x as u32 * 8) << 16)
                                        | ((y as u32 * 8) << 8)
                                        | 0xA0,
                                );
                            }
                        }
                        app[a].set_picture(Some(img));
                    }
                    a.id()
                }),
            ),
            (
                "AvatarGroup",
                Box::new(|app, f, _st| {
                    let g = app.create_control::<AvatarGroup>(Some(f), f);
                    app[g].ctl_mut().set_auto_size(false);
                    app[g].ctl_mut().set_bounds(0, 0, 170, 40);
                    for n in [
                        "Ada Lovelace",
                        "Alan Turing",
                        "Grace Hopper",
                        "Linus Torvalds",
                        "Ken Thompson",
                        "Dennis Ritchie",
                    ] {
                        app[g].add(n);
                    }
                    app[g].set_max_visible(4);
                    g.id()
                }),
            ),
            (
                "Rating",
                Box::new(|app, f, st| {
                    let r = app.create_control::<Rating>(Some(f), f);
                    app[r].set_allow_half(true);
                    app[r].set_value([3.5, 2.0, 5.0, 4.0, 2.5][st]);
                    app[r].ctl_mut().set_auto_size(false);
                    app[r].ctl_mut().set_bounds(0, 0, 140, 30);
                    r.id()
                }),
            ),
        ];
        // The chip group wraps into two rows.
        let row_h = |row: usize| if rows[row].0 == "ChipGroup" { 84 } else { rh };
        let row_y = |row: usize| 24 + (0..row).map(row_h).sum::<i32>();
        let (w, h) = (lw + cw * states.len() as i32, row_y(rows.len()));
        let img = render::render(w, h, 192, |c: &mut dyn Canvas| {
            let font = Font::default();
            c.fill_rect(Rect::new(0, 0, w, h), Color::FORM);
            for (i, s) in states.iter().enumerate() {
                c.text_out(
                    Point::new(lw + i as i32 * cw + 8, 4),
                    s,
                    &font,
                    Color::WINDOW_TEXT,
                );
            }
            for (row, (name, make)) in rows.iter().enumerate() {
                let y = row_y(row);
                c.text_out(Point::new(6, y + 12), name, &font, Color::WINDOW_TEXT);
                for col in 0..states.len() {
                    let id = make(&mut app, fid, col);
                    if col == 1 {
                        app.dispatch(id, Message::MouseEnter);
                        app.dispatch(
                            id,
                            Message::MouseMove(MouseMoveArgs {
                                shift: ShiftState::empty(),
                                x: 12,
                                y: 12,
                            }),
                        );
                    }
                    if col == 4 {
                        app.control_mut(id).unwrap().ctl_mut().set_enabled(false);
                    }
                    visuals::set_focus_cues_for_paint(true);
                    render::paint_control(
                        &app,
                        id,
                        c,
                        Point::new(lw + col as i32 * cw + 8, y + 6),
                        col == 3,
                    );
                    app.destroy(id);
                }
            }
        });
        std::fs::write(format!("{dir}/web-{theme}.png"), img.save_png()).unwrap();
    }
    visuals::set_high_contrast_override(None);
    visuals::set_motion_override(None);
}
