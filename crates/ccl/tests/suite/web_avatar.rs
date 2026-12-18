//! `Avatar` and `AvatarGroup` (feature `avatar`): initials, colors,
//! pictures, the stack and its "+N", accessibility and streaming.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::access::AccessibleRole as R;
use ccl::access::tree::build_control_tree;
use ccl::avatar::{
    AVATAR_PALETTE, Avatar, AvatarGroup, AvatarItem, AvatarShape, AvatarStatus, avatar_color,
    initials,
};
use ccl::graphics::{Image, RecordingCanvas};
use ccl::prelude::*;
use ccl::widgetset::NoGui;

fn pixel_app() -> App {
    App::new(Box::new(NoGui::pixel()))
}

fn form(app: &mut App) -> Handle<Form> {
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    f
}

#[test]
fn avatar_initials_from_names() {
    assert_eq!(initials("Ada Lovelace"), "AL");
    assert_eq!(initials("grace brewster murray hopper"), "GH");
    assert_eq!(initials("linus"), "L");
    assert_eq!(initials("  "), "");
    assert_eq!(initials("ken.thompson@example.com"), "KT");
    assert_eq!(initials("élodie durand"), "ÉD");
}

#[test]
fn avatar_colors_are_stable_and_readable() {
    assert_eq!(avatar_color("Ada Lovelace"), avatar_color("ada lovelace "));
    let names = [
        "Ada", "Alan", "Grace", "Linus", "Ken", "Dennis", "Barbara", "Margaret",
    ];
    let colors: std::collections::HashSet<String> = names
        .iter()
        .map(|n| format!("{:?}", avatar_color(n)))
        .collect();
    assert!(
        colors.len() >= 5,
        "names spread over the palette: {colors:?}"
    );
    // White initials at 4.5:1 or more on every color.
    let lum = |v: u8| {
        let c = f64::from(v) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    for c in AVATAR_PALETTE {
        let Color::Rgb(r, g, b) = c else { panic!() };
        let l = 0.2126 * lum(r) + 0.7152 * lum(g) + 0.0722 * lum(b);
        assert!(1.05 / (l + 0.05) >= 4.5, "{c:?}: {}", 1.05 / (l + 0.05));
    }
}

#[test]
fn avatar_paints_initials_or_its_picture() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let a = app.create_control::<Avatar>(Some(f.id()), f.id());
    app[a].ctl_mut().set_bounds(0, 0, 40, 40);
    app[a].ctl_mut().set_caption("Ada Lovelace");
    let paint = |app: &App| {
        let mut c = RecordingCanvas::default();
        let info = app.paint_info(a.id()).unwrap();
        app.control(a.id())
            .unwrap()
            .paint_with_app(app, &mut c, &info);
        c.ops.join("\n")
    };
    let ops = paint(&app);
    assert!(ops.contains("AL"), "{ops}");
    app[a].set_initials("A!");
    assert!(paint(&app).contains("A!"));
    app[a].set_picture(Some(Image::filled(16, 16, 0xFF20_8040)));
    let ops = paint(&app);
    assert!(ops.contains("image") && !ops.contains("A!"), "{ops}");
    assert_eq!(app[a].avatar_rect(), Rect::bounds(0, 0, 40, 40));
}

#[test]
fn avatar_exposes_status_in_its_name_and_round_trips_through_rfm() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let a = app.create_control::<Avatar>(Some(f.id()), f.id());
    app[a].ctl_mut().set_name("Avatar1");
    app[a].ctl_mut().set_caption("Grace Hopper");
    app[a].set_status(AvatarStatus::Busy);
    app[a].set_shape(AvatarShape::RoundedSquare);
    app[a].set_avatar_color(Color::Rgb(92, 46, 145));
    app[a].set_picture(Some(Image::filled(4, 4, 0xFF11_2233)));
    app.show_form(f.id());
    let tree = build_control_tree(&app, a.id()).unwrap();
    let n = tree.get(tree.root).unwrap();
    assert_eq!(
        (n.info.role, n.info.name.as_str()),
        (R::Graphic, "Grace Hopper, busy")
    );
    let text = ccl::rfm::write(&app, f.id());
    assert!(
        text.contains("Status = astBusy")
            && text.contains("Shape = ashRoundedSquare")
            && text.contains("Picture.Data"),
        "{text}"
    );
    let f2 = app.create::<Form>(None);
    ccl::rfm::load_into(&mut app, f2, &text).unwrap();
    let a2 = app.find::<Avatar>(f2.id(), "Avatar1").unwrap();
    assert_eq!(
        (app[a2].status(), app[a2].shape(), app[a2].avatar_color()),
        (
            AvatarStatus::Busy,
            AvatarShape::RoundedSquare,
            Color::Rgb(92, 46, 145)
        )
    );
    assert_eq!(app[a2].picture().map(|p| p.size()), Some(Size::new(4, 4)));
}

fn group(app: &mut App, f: ComponentId, n: usize) -> Handle<AvatarGroup> {
    let g = app.create_control::<AvatarGroup>(Some(f), f);
    app[g].ctl_mut().set_name("People");
    app[g].ctl_mut().set_bounds(10, 10, 200, 36);
    for i in 0..n {
        app[g].add(format!("Person {i}"));
    }
    g
}

#[test]
fn avatar_group_stacks_and_counts_the_rest() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = group(&mut app, f.id(), 3);
    assert_eq!(app[g].visible_counts(), (3, 0));
    let r = app[g].slot_rects();
    assert_eq!(r.len(), 3);
    assert_eq!(
        r[1].left - r[0].left,
        app[g].avatar_size() - app[g].overlap(),
        "each covers the one before by Overlap"
    );
    for i in 3..8 {
        app[g].add(format!("Person {i}"));
    }
    app[g].set_max_visible(4);
    assert_eq!(app[g].visible_counts(), (3, 5), "three avatars and +5");
    assert_eq!(app[g].slot_rects().len(), 4);
    app[g].set_max_visible(0);
    assert_eq!(app[g].visible_counts(), (8, 0));
    // Auto-size: as wide as the stack.
    app[g].set_max_visible(4);
    app[g].ctl_mut().set_auto_size(true);
    app.sync();
    let last = *app[g].slot_rects().last().unwrap();
    assert_eq!(app[g].ctl().width(), last.right + 2);
}

#[test]
fn avatar_group_hit_testing_and_clicks() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = group(&mut app, f.id(), 6);
    app[g].set_max_visible(3);
    let r = app[g].slot_rects();
    // Where two overlap, the later one is on top.
    let overlap_x = r[1].left + 2;
    assert_eq!(
        app[g].item_at(overlap_x, r[1].top + r[1].height() / 2),
        Some(1)
    );
    assert_eq!(
        app[g].item_at(r[2].right - 4, r[2].top + r[2].height() / 2),
        Some(-1),
        "the +N bubble"
    );
    assert_eq!(app[g].item_at(199, 2), None);
    let got = Rc::new(RefCell::new(Vec::new()));
    let g2 = got.clone();
    app[g]
        .on_item_click
        .set(move |_, _, a| g2.borrow_mut().push(a.index));
    app.click_at(f.id(), Point::new(10 + r[0].left + 6, 10 + r[0].top + 16));
    app.click_at(f.id(), Point::new(10 + r[2].right - 4, 10 + r[2].top + 16));
    assert_eq!(*got.borrow(), [0, -1]);
}

#[test]
fn avatar_group_collapses_overflow_into_a_more_node_and_round_trips_through_rfm() {
    let mut app = pixel_app();
    let f = form(&mut app);
    let g = group(&mut app, f.id(), 0);
    app[g].items_mut().push(AvatarItem {
        name: "Ada Lovelace".into(),
        status: AvatarStatus::Online,
        ..Default::default()
    });
    app[g].items_mut().push(AvatarItem {
        name: "Alan Turing".into(),
        picture: Some(Image::filled(2, 2, 0xFF00_0000)),
        ..Default::default()
    });
    app[g].add("Grace Hopper");
    app[g].set_max_visible(2);
    app.show_form(f.id());
    let tree = build_control_tree(&app, g.id()).unwrap();
    let kids = tree.children_of(tree.root);
    assert_eq!(
        kids.iter()
            .map(|k| k.info.name.as_str())
            .collect::<Vec<_>>(),
        ["Ada Lovelace, online", "2 more"],
        "{}",
        tree.dump()
    );
    assert_eq!(kids[1].info.description, "Alan Turing, Grace Hopper");
    let text = ccl::rfm::write(&app, f.id());
    let f2 = app.create::<Form>(None);
    ccl::rfm::load_into(&mut app, f2, &text).unwrap();
    let g2 = app.find::<AvatarGroup>(f2.id(), "People").unwrap();
    assert_eq!(
        app[g2].items().iter().collect::<Vec<_>>(),
        app[g].items().iter().collect::<Vec<_>>(),
        "{text}"
    );
    assert_eq!(app[g2].max_visible(), 2);
}
