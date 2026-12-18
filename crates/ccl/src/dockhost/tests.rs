//! `DockHost` on a headless application: panes, drops, maximize, close and float, the saved
//! layout, the drop preview and the splitters.

use super::host::*;
use super::*;
use crate::app::App;
use crate::comctrls::{TabDragArgs, TabDragPhase};
use crate::component::Handle;
use crate::forms::Form;
use crate::messages::*;
use crate::types::*;

const BAR: i32 = 5;

struct Fx {
    app: App,
    host: Handle<DockHost>,
}

impl Fx {
    fn new(panes: &[&str]) -> Fx {
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        let host = app.create_control::<DockHost>(Some(f.id()), f.id());
        app[host].ctl.set_bounds(0, 0, 605, 400);
        for p in panes {
            app.with_taken_as::<DockHost, _>(host, |app, h| h.add_pane(app, p, p, None));
        }
        app.show_form(f);
        app.sync();
        Fx { app, host }
    }

    fn run<R>(&mut self, f: impl FnOnce(&mut App, &mut DockHost) -> R) -> R {
        let r = self
            .app
            .with_taken_as::<DockHost, _>(self.host, f)
            .expect("the host exists");
        self.app.sync();
        r
    }

    fn names(&self, g: u32) -> Vec<String> {
        self.app[self.host]
            .layout()
            .group(g)
            .map(|g| g.panes.clone())
            .unwrap_or_default()
    }

    fn two_groups() -> Fx {
        let mut fx = Fx::new(&["a", "b"]);
        fx.run(|app, h| {
            h.drop_pane(
                app,
                "b",
                DropTarget::Edge {
                    group: 0,
                    side: Side::Right,
                },
                None,
            )
        });
        fx
    }
}

#[test]
fn panes_start_in_one_group() {
    let fx = Fx::new(&["a", "b", "c"]);
    assert_eq!(fx.app[fx.host].groups(), vec![0]);
    assert_eq!(fx.names(0), ["a", "b", "c"]);
    let strip = fx.app[fx.host].strip(0).unwrap();
    assert_eq!(fx.app[strip].pages(&fx.app).len(), 3);
}

#[test]
fn an_edge_drop_splits_and_lays_the_groups_out() {
    let fx = Fx::two_groups();
    let host = &fx.app[fx.host];
    assert_eq!(host.groups(), vec![0, 1]);
    let (s0, s1) = (host.strip(0).unwrap(), host.strip(1).unwrap());
    let (r0, r1) = (fx.app[s0].ctl.bounds(), fx.app[s1].ctl.bounds());
    assert_eq!(r1.left - r0.right, BAR, "{r0:?} {r1:?}");
    assert_eq!(fx.names(1), ["b"]);
    assert_eq!(
        fx.app[s1].pages(&fx.app).len(),
        1,
        "the sheet moved to the new strip"
    );
    assert_eq!(fx.app[s0].pages(&fx.app).len(), 1);
}

#[test]
fn a_drop_that_changes_nothing_is_refused() {
    let mut fx = Fx::new(&["a"]);
    assert!(!fx.run(|app, h| h.drop_pane(
        app,
        "a",
        DropTarget::Edge {
            group: 0,
            side: Side::Left
        },
        None
    )));
    assert_eq!(fx.app[fx.host].groups(), vec![0]);
}

#[test]
fn maximize_shows_one_group_and_restore_both() {
    let mut fx = Fx::new(&["a", "b"]);
    fx.run(|app, h| {
        h.drop_pane(
            app,
            "b",
            DropTarget::Edge {
                group: 0,
                side: Side::Bottom,
            },
            None,
        )
    });
    fx.run(|app, h| h.toggle_maximised(app, 1));
    let host = &fx.app[fx.host];
    assert_eq!(host.maximised(), Some(1));
    let (s0, s1) = (host.strip(0).unwrap(), host.strip(1).unwrap());
    assert!(!fx.app[s0].ctl.visible() && fx.app[s1].ctl.visible());
    assert_eq!(fx.app[s1].ctl.bounds(), Rect::bounds(0, 0, 605, 400));
    fx.run(|app, h| h.toggle_maximised(app, 1));
    assert_eq!(fx.app[fx.host].maximised(), None);
    assert!(fx.app[s0].ctl.visible());
}

#[test]
fn the_layout_is_saved_and_restored() {
    let mut fx = Fx::new(&["a", "b", "c"]);
    fx.run(|app, h| h.drop_pane(app, "c", DropTarget::Outer { side: Side::Right }, None));
    fx.run(|app, h| {
        h.drop_pane(
            app,
            "b",
            DropTarget::Edge {
                group: 0,
                side: Side::Bottom,
            },
            None,
        )
    });
    let saved = fx.app[fx.host].layout_text();
    // A second host with the same panes, all in one group, takes the layout.
    let mut other = Fx::new(&["a", "b", "c"]);
    assert!(other.run(|app, h| h.restore_layout(app, &saved)));
    assert_eq!(other.app[other.host].layout_text(), saved);
    let gc = fx.app[fx.host].layout().group_of("c").unwrap();
    assert_eq!(other.names(gc), ["c"]);
    assert!(
        !other.run(|app, h| h.restore_layout(app, "v1|nonsense")),
        "text of another version is refused"
    );
    assert_eq!(other.app[other.host].layout_text(), saved);
}

#[test]
fn restore_ignores_unknown_panes_and_keeps_unlisted_ones() {
    let mut fx = Fx::new(&["a", "b"]);
    assert!(fx.run(|app, h| h.restore_layout(app, "v2|T=H[0@500,1@500]|G0=a,gone|G1=zzz")));
    assert_eq!(fx.app[fx.host].groups(), vec![0]);
    assert_eq!(fx.names(0), ["a", "b"]);
}

#[test]
fn close_hides_the_tab_and_a_group_with_no_tab_goes() {
    let mut fx = Fx::two_groups();
    let b = fx.app[fx.host].pane(&fx.app, "b").unwrap();
    // The handler can refuse.
    fx.app[fx.host]
        .on_pane_close
        .set(|_, _, a| a.allow = a.name != "b");
    assert!(!fx.run(|app, h| h.close_pane(app, b)));
    assert_eq!(fx.app[fx.host].groups(), vec![0, 1]);
    fx.app[fx.host].on_pane_close.set(|_, _, _| {});
    assert!(fx.run(|app, h| h.close_pane(app, b)));
    assert_eq!(fx.app[fx.host].groups(), vec![0], "the empty group went");
    assert!(fx.run(|app, h| h.show_pane(app, "b")));
}

#[test]
fn floating_needs_a_handler_and_takes_the_pane_out() {
    let mut fx = Fx::new(&["a", "b"]);
    assert!(
        !fx.run(|app, h| h.float_pane(app, "b")),
        "no handler, no float"
    );
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let s = seen.clone();
    fx.app[fx.host]
        .on_pane_float
        .set(move |_, _, a| s.borrow_mut().push(a.name.clone()));
    assert!(fx.run(|app, h| h.float_pane(app, "b")));
    assert_eq!(*seen.borrow(), ["b"]);
    assert_eq!(fx.names(0), ["a"]);
    let b = fx
        .app
        .find_component(fx.app[fx.host].ctl.base.owner().unwrap(), "b")
        .unwrap();
    assert!(fx.run(|app, h| h.dock_pane(app, b, None)));
    assert_eq!(fx.names(0), ["a", "b"]);
}

#[test]
fn dragging_a_tab_previews_the_drop_and_drops_it() {
    let mut fx = Fx::new(&["a", "b"]);
    let b = fx.app[fx.host].pane(&fx.app, "b").unwrap();
    let origin = fx.app.client_to_form(fx.host.id(), Point::new(0, 0));
    // Near the right edge of the body of the only group.
    let pos = Point::new(origin.x + 590, origin.y + 200);
    let hit = fx.app[fx.host].drag_target(&fx.app, b, pos);
    assert_eq!(
        hit.map(|h| h.target),
        Some(DropTarget::Edge {
            group: 0,
            side: Side::Right
        })
    );
    let a = TabDragArgs {
        phase: TabDragPhase::Move,
        page: b,
        pos,
        allow: true,
    };
    fx.run(|app, h| h.tab_drag(app, &a));
    let r = fx.app[fx.host]
        .drop_preview(&fx.app)
        .expect("the preview shows");
    assert!(r.left > 250 && r.right >= 600, "{r:?}");
    let a = TabDragArgs {
        phase: TabDragPhase::Drop,
        page: b,
        pos,
        allow: true,
    };
    fx.run(|app, h| h.tab_drag(app, &a));
    assert!(
        fx.app[fx.host].drop_preview(&fx.app).is_none(),
        "the preview is gone"
    );
    assert_eq!(fx.app[fx.host].groups(), vec![0, 1]);
}

#[test]
fn escape_during_a_drag_moves_nothing() {
    let mut fx = Fx::new(&["a", "b"]);
    let b = fx.app[fx.host].pane(&fx.app, "b").unwrap();
    let pos = Point::new(590, 200);
    let a = TabDragArgs {
        phase: TabDragPhase::Move,
        page: b,
        pos,
        allow: true,
    };
    fx.run(|app, h| h.tab_drag(app, &a));
    let a = TabDragArgs {
        phase: TabDragPhase::Cancel,
        page: b,
        pos,
        allow: true,
    };
    fx.run(|app, h| h.tab_drag(app, &a));
    assert!(fx.app[fx.host].drop_preview(&fx.app).is_none());
    assert_eq!(fx.app[fx.host].groups(), vec![0]);
}

#[test]
fn a_splitter_drag_resizes_and_is_saved() {
    let mut fx = Fx::two_groups();
    let id = fx.host.id();
    let bar = fx.app[fx.host].geometry().bars[0].rect;
    let x = (bar.left + bar.right) / 2;
    let args = |x| MouseArgs {
        button: MouseButton::Left,
        shift: ShiftState::empty(),
        x,
        y: 100,
    };
    fx.app.dispatch(id, Message::MouseDown(args(x)));
    fx.app.dispatch(
        id,
        Message::MouseMove(MouseMoveArgs {
            shift: ShiftState::empty(),
            x: x - 100,
            y: 100,
        }),
    );
    fx.app.dispatch(id, Message::MouseUp(args(x - 100)));
    fx.app.sync();
    let moved = fx.app[fx.host].geometry().bars[0].rect;
    assert!(
        (moved.left - (bar.left - 100)).abs() <= 1,
        "shares are permille: {moved:?} {bar:?}"
    );
    assert!(
        !fx.app[fx.host].layout_text().contains("@500,"),
        "the shares are part of the saved layout"
    );
    // Dragged past the minimum: it stops there.
    fx.app
        .dispatch(id, Message::MouseDown(args(moved.left + 2)));
    fx.app.dispatch(
        id,
        Message::MouseMove(MouseMoveArgs {
            shift: ShiftState::empty(),
            x: -500,
            y: 100,
        }),
    );
    fx.app.dispatch(id, Message::MouseUp(args(-500)));
    assert_eq!(fx.app[fx.host].geometry().groups[0].1.width(), 60);
}

#[test]
fn a_double_click_on_a_splitter_equalizes() {
    let mut fx = Fx::two_groups();
    assert!(fx.run(|app, h| h.set_shares(app, &[], &[200, 800])));
    let id = fx.host.id();
    let bar = fx.app[fx.host].geometry().bars[0].rect;
    let x = bar.left + 1;
    let args = MouseArgs {
        button: MouseButton::Left,
        shift: ShiftState::empty(),
        x,
        y: 100,
    };
    fx.app.dispatch(id, Message::MouseDown(args.clone()));
    fx.app.dispatch(id, Message::MouseUp(args));
    fx.app.dispatch(id, Message::DblClick);
    let g = fx.app[fx.host].geometry();
    assert!(
        (g.groups[0].1.width() - g.groups[1].1.width()).abs() <= 1,
        "{:?}",
        g.groups
    );
}

#[test]
fn the_overlay_and_host_classes_are_registered() {
    let mut classes = crate::component::ClassRegistry::new();
    register_classes(&mut classes);
    assert!(classes.contains("DockHost") && classes.contains("OverlayPanel"));
}
