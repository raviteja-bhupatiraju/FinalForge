//! Resizing the designed form from its bottom-right corner (and its right and bottom edges) with
//! the mouse, as the real IDE has it: the form is embedded in a `DesignHost`, and the handles are
//! drawn on the corner, mostly outside the form's own rectangle.

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;
use final_forge::designer::{DesignSurface, bounds_in_root};

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app[ide].form.ctl.set_size(1400, 900);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

struct Fixture {
    app: App,
    ide: Handle<Ide>,
    surface: Handle<DesignSurface>,
    root: ComponentId,
}

impl Fixture {
    fn new() -> Self {
        let (mut app, ide) = ide();
        let surface = app[ide].surface.expect("the IDE starts with a form");
        let root = app[ide].design_root.unwrap();
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, root));
        app.sync();
        Fixture {
            app,
            ide,
            surface,
            root,
        }
    }

    /// A point of the form (client coordinates) in the IDE window's coordinates.
    fn at(&self, x: i32, y: i32) -> Point {
        let r = bounds_in_root(&self.app, self.ide.id(), self.surface.id());
        Point::new(r.left + x, r.top + y)
    }

    fn size(&self) -> (i32, i32) {
        let c = self.app.control(self.root).unwrap().ctl();
        (c.width(), c.height())
    }

    /// Presses at `from` (form coordinates), moves by (`dx`, `dy`) and releases.
    fn drag(&mut self, from: (i32, i32), dx: i32, dy: i32) {
        let ide = self.ide.id();
        let (a, b) = (self.at(from.0, from.1), self.at(from.0 + dx, from.1 + dy));
        self.app.mouse_move(ide, ShiftState::empty(), a);
        self.app
            .mouse_down(ide, MouseButton::Left, ShiftState::empty(), a);
        self.app.mouse_move(
            ide,
            ShiftState::empty(),
            Point::new((a.x + b.x) / 2, (a.y + b.y) / 2),
        );
        self.app.mouse_move(ide, ShiftState::empty(), b);
        self.app
            .mouse_up(ide, MouseButton::Left, ShiftState::empty(), b);
        self.app.sync();
    }
}

#[test]
fn the_corner_handle_works_from_every_pixel_it_is_drawn_on() {
    final_forge::register_languages();
    let mut f = Fixture::new();
    let (w, h) = f.size();
    // The handle is drawn centered on the corner (w, h): half of it is outside the form.
    for (dx, dy) in [(0, 0), (-3, -3), (2, 2), (4, 1), (1, 4), (-5, 3), (3, -5)] {
        f.drag((w + dx, h + dy), 40, 24);
        assert_eq!(
            f.size(),
            (w + 40, h + 24),
            "dragging from the corner {dx:+},{dy:+}"
        );
        f.drag((w + 40, h + 24), -40, -24);
        assert_eq!(f.size(), (w, h), "and back");
    }
}

#[test]
fn the_right_and_bottom_handles_resize_one_side() {
    final_forge::register_languages();
    let mut f = Fixture::new();
    let (w, h) = f.size();
    f.drag((w + 2, h / 2), 32, 0);
    assert_eq!(f.size(), (w + 32, h), "right edge, grabbed just outside");
    f.drag((w + 32 - 1, h / 2), -32, 0);
    assert_eq!(f.size(), (w, h), "right edge, grabbed just inside");
    f.drag(((w + 1) / 2, h + 2), 0, 24);
    assert_eq!(f.size(), (w, h + 24), "bottom edge, grabbed just outside");
}

#[test]
fn the_pointer_shows_the_resize_cursor_over_the_handles() {
    final_forge::register_languages();
    let mut f = Fixture::new();
    let (w, h) = f.size();
    let ide = f.ide.id();
    for (x, y, want) in [
        (w, h, Cursor::SizeNWSE),
        (w + 3, h + 3, Cursor::SizeNWSE),
        (w - 3, h - 3, Cursor::SizeNWSE),
        (w + 3, h / 2, Cursor::SizeWE),
        (w / 2, h + 3, Cursor::SizeNS),
    ] {
        let p = f.at(x, y);
        f.app.mouse_move(ide, ShiftState::empty(), p);
        let (target, _) = f.app.control_at_pos(ide, p).unwrap();
        assert_eq!(
            f.app.control(target).unwrap().ctl().cursor(),
            want,
            "cursor at {x},{y}"
        );
    }
    // Away from the form: the plain arrow.
    let p = f.at(w + 40, h + 40);
    f.app.mouse_move(ide, ShiftState::empty(), p);
    let (target, _) = f.app.control_at_pos(ide, p).unwrap();
    assert_eq!(
        f.app.control(target).unwrap().ctl().cursor(),
        Cursor::Default
    );
}

#[test]
fn a_drag_past_the_minimum_stops_at_it_and_a_click_on_the_handle_does_not_change_the_size() {
    final_forge::register_languages();
    let mut f = Fixture::new();
    let (w, h) = f.size();
    f.drag((w, h), 0, 0);
    assert_eq!(f.size(), (w, h), "a click is not a resize");
    f.drag((w, h), -(w + 500), -(h + 500));
    let (nw, nh) = f.size();
    assert!(nw >= 1 && nh >= 1 && nw < w && nh < h, "{nw}x{nh}");
}

#[test]
fn a_status_bar_and_a_client_panel_in_the_corner_do_not_take_the_handle() {
    final_forge::register_languages();
    let mut f = Fixture::new();
    let root = f.root;
    let bar = f
        .app
        .create_control::<ccl::comctrls::StatusBar>(Some(root), root);
    f.app
        .control_mut(bar)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Bottom);
    let panel = f.app.create_control::<Panel>(Some(root), root);
    f.app
        .control_mut(panel)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    f.app.sync();
    let (w, h) = f.size();
    for (dx, dy) in [(0, 0), (-2, -2), (-5, -5), (3, 3)] {
        f.drag((w + dx, h + dy), 24, 16);
        assert_eq!(
            f.size(),
            (w + 24, h + 16),
            "corner {dx:+},{dy:+} with a status bar and a client panel"
        );
        f.drag((w + 24, h + 16), -24, -16);
        assert_eq!(f.size(), (w, h));
    }
}

#[test]
fn the_corner_wins_over_the_edge_handles_on_a_small_form() {
    final_forge::register_languages();
    let mut f = Fixture::new();
    let root = f.root;
    f.app.control_mut(root).unwrap().ctl_mut().set_size(120, 20);
    f.app.sync();
    f.app
        .with_taken_as::<DesignSurface, _>(f.surface, |app, s| s.track_root(app));
    // The right handle (at mid height, y = 10) and the corner (y = 20) overlap around y = 14..16.
    f.drag((120, 15), 16, 16);
    assert_eq!(f.size(), (136, 36), "the corner, not just the right edge");
}

#[test]
fn the_size_shows_by_the_mouse_while_the_form_is_resized_even_past_its_edge() {
    final_forge::register_languages();
    let mut f = Fixture::new();
    let ide = f.ide.id();
    let (w, h) = f.size();
    let a = f.at(w, h);
    f.app.mouse_move(ide, ShiftState::empty(), a);
    f.app
        .mouse_down(ide, MouseButton::Left, ShiftState::empty(), a);
    f.app
        .mouse_move(ide, ShiftState::empty(), f.at(w + 48, h + 32));
    let s = f.app.get::<DesignSurface>(f.surface).unwrap();
    assert_eq!(
        s.designer.readout(),
        Some(&*format!("{} x {}", w + 48, h + 32))
    );
    // The pill is by the mouse, outside the form: it is not clipped away.
    let outside = ccl::controls::Control::overlay_marks(s, &f.app)
        .iter()
        .any(|m| m.rect.left >= w || m.rect.top >= h);
    assert!(outside, "the readout is drawn past the form's edge");
    f.app.mouse_up(
        ide,
        MouseButton::Left,
        ShiftState::empty(),
        f.at(w + 48, h + 32),
    );
    assert_eq!(f.size(), (w + 48, h + 32));
}

/// The edges are grabbed along their whole length, not only at the 13 pixel
/// handle in the middle: far from the middle, a few pixels outside and
/// inside the edge still resize.
#[test]
fn the_forms_whole_right_and_bottom_edges_resize_it() {
    final_forge::register_languages();
    let mut f = Fixture::new();
    let (w, h) = f.size();
    // The right edge near its top, a few pixels outside it.
    f.drag((w + 3, 24), 30, 0);
    // (The size follows the pointer and snaps to the grid, so a few pixels off.)
    let near = |got: i32, want: i32| (got - want).abs() <= 8;
    assert!(
        f.size().1 == h && near(f.size().0, w + 30),
        "right edge, near the top: {:?} from {:?}",
        f.size(),
        (w, h)
    );
    let (w, h) = f.size();
    // The bottom edge near its left end, a few pixels inside it.
    f.drag((24, h - 3), 0, 25);
    assert!(
        f.size().0 == w && near(f.size().1, h + 25),
        "bottom edge, near the left: {:?} from {:?}",
        f.size(),
        (w, h)
    );
}

#[test]
fn the_edge_strips_do_not_take_clicks_from_what_is_aligned_to_the_edges_or_next_to_a_selected_control()
 {
    final_forge::register_languages();
    let mut f = Fixture::new();
    let (root, ide) = (f.root, f.ide.id());
    let bar = f.app.create_control::<Panel>(Some(root), root);
    f.app.control_mut(bar).unwrap().ctl_mut().set_height(24);
    f.app
        .control_mut(bar)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Bottom);
    f.app.sync();
    let (w, h) = f.size();
    let selected = |f: &Fixture| {
        f.app
            .get::<DesignSurface>(f.surface)
            .unwrap()
            .designer
            .selected()
    };
    // A click in the status bar, away from the corner, selects the status bar and resizes nothing.
    let p = f.at(w / 4, h - 6);
    f.app.click_at(ide, p);
    assert_eq!(
        selected(&f),
        Some(bar.id()),
        "the bottom strip does not reach into what is aligned to the bottom"
    );
    assert_eq!(f.size(), (w, h));
    // A selected control's neighbor, 1 px away, is selected by a click on its edge.
    f.app
        .with_taken_as::<DesignSurface, _>(f.surface, |app, s| s.select_one(app, root));
    let a = f.app.create_control::<Button>(Some(root), root);
    f.app
        .control_mut(a)
        .unwrap()
        .ctl_mut()
        .set_bounds(16, 16, 75, 60);
    let b = f.app.create_control::<Button>(Some(root), root);
    f.app
        .control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_bounds(92, 16, 75, 25);
    f.app.sync();
    f.app
        .with_taken_as::<DesignSurface, _>(f.surface, |app, s| s.select_one(app, a.id()));
    let p = f.at(93, 30); // (away from the selected control's own handles: its corner and the middle of the shared edge)
    f.app.click_at(ide, p);
    assert_eq!(
        selected(&f),
        Some(b.id()),
        "the first pixels of the neighbor are the neighbor's"
    );
}

#[test]
fn a_bottom_aligned_panel_follows_the_resized_preview_window() {
    let mut f = Fixture::new();
    let (ide, root) = (f.ide, f.root);
    let panel = f.app.create_control::<Panel>(Some(root), root);
    {
        let p = f.app.control_mut(panel).unwrap().ctl_mut();
        p.set_align(Align::Bottom);
        p.set_height(40);
    }
    f.app.sync();
    let shown = f
        .app
        .with_taken_as::<DesignSurface, _>(f.surface, |app, s| s.preview(app))
        .flatten()
        .expect("the preview window");
    let find = |app: &App| {
        let c = app.descendants(shown).into_iter().find(|c| {
            app.get::<Panel>(*c)
                .is_some_and(|p| p.ctl.align() == Align::Bottom)
        });
        c.map(|c| {
            let ctl = app.control(c).unwrap().ctl();
            (
                ctl.top() + ctl.height(),
                app.control(shown).unwrap().ctl().height(),
            )
        })
    };
    let (bottom, client) = find(&f.app).expect("the panel is in the preview");
    assert_eq!(bottom, client);
    f.app
        .control_mut(shown)
        .unwrap()
        .ctl_mut()
        .set_size(900, 700);
    f.app.sync();
    let (bottom, client) = find(&f.app).unwrap();
    assert_eq!(
        bottom, client,
        "the panel stays on the bottom edge when the window grows"
    );
    // The window's close request (Alt+F4, the close button) closes the preview.
    f.app.close_form(shown);
    f.app.sync();
    assert!(!f.app.exists(shown), "the preview window is gone");
    let _ = ide;
}
