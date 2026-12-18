//! `Ribbon`: tabs, groups and buttons laid out from plain data, shrinking
//! and collapsing with the width, state changes, painting at several UI
//! sizes, mouse and keyboard use, collapse, key tips and accessibility.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ccl::access::AccessibleRole as R;
use ccl::access::tree::{AccessAction, build_control_tree, perform_action};
use ccl::forms::MenuBarContextArgs;
use ccl::prelude::*;
use ccl::ribbon::{GroupShrink, Layout, RibbonContextArgs};
use ccl::widgetset::{InputEvent, NoGui};

fn pixel_app() -> App {
    App::new(Box::new(NoGui::pixel()))
}

fn item(id: &str, caption: &str, size: RibbonItemSize) -> RibbonItem {
    RibbonItem::new(id, caption).icon("star").size(size)
}

fn sample_tabs() -> Vec<RibbonTab> {
    use RibbonItemSize::{Large, Small, SmallIconOnly};
    vec![
        RibbonTab::new(
            "home",
            "&Home",
            vec![
                RibbonGroup::new(
                    "Clipboard",
                    vec![
                        item("paste", "&Paste", Large),
                        item("cut", "Cu&t", Small),
                        item("copy", "&Copy", Small),
                        item("copy_path", "Copy pat&h", Small),
                    ],
                ),
                RibbonGroup::new(
                    "Editing",
                    vec![
                        item("find", "&Find", Large),
                        item("replace", "&Replace", Small),
                        item("select_all", "Select &all", Small),
                    ],
                ),
                RibbonGroup::new(
                    "Font",
                    vec![
                        item("bold", "&Bold", SmallIconOnly).toggle(),
                        item("italic", "&Italic", SmallIconOnly).toggle(),
                        item("underline", "&Underline", SmallIconOnly).toggle(),
                    ],
                ),
            ],
        ),
        RibbonTab::new(
            "insert",
            "&Insert",
            vec![RibbonGroup::new(
                "Tables",
                vec![
                    item("table", "&Table", Large),
                    item("picture", "&Picture", Large),
                ],
            )],
        ),
        RibbonTab::new(
            "view",
            "&View",
            vec![RibbonGroup::new(
                "Show",
                vec![
                    item("ribbon", "&Ribbon", Large).toggle(),
                    item("status", "&Status bar", Small).toggle(),
                ],
            )],
        ),
    ]
}

fn ribbon(app: &mut App, width: i32) -> Handle<Ribbon> {
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(1400, 500);
    let r = app.create_control::<Ribbon>(Some(f.id()), f.id());
    app[r].ctl_mut().set_width(width);
    app[r].set_tabs(sample_tabs());
    r
}

fn layout(app: &App, r: Handle<Ribbon>, width: i32, scale: f64) -> Layout {
    app[r].layout(width, scale, app.metrics())
}

fn paint_ops(app: &App, r: Handle<Ribbon>) -> Vec<String> {
    let mut rec = ccl::graphics::RecordingCanvas::default();
    let info = app.paint_info(r.id()).unwrap();
    app.control(r.id())
        .unwrap()
        .paint_with_app(app, &mut rec, &info);
    rec.ops
}

fn draws(ops: &[String], text: &str) -> bool {
    ops.iter()
        .any(|o| o.starts_with("text") && o.contains(&format!("{text:?}")))
}

fn shrinks(l: &Layout) -> Vec<GroupShrink> {
    l.groups.iter().map(|g| g.shrink).collect()
}

#[test]
fn ribbon_lays_out_groups_left_to_right_with_large_buttons() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 1200);
    let l = layout(&app, r, 1200, 1.0);
    assert_eq!(l.groups.len(), 3);
    assert!(
        l.groups
            .windows(2)
            .all(|w| w[0].rect.right <= w[1].rect.left),
        "groups do not overlap and run left to right"
    );
    assert!(l.groups.iter().all(|g| g.rect.right <= 1200));
    assert!(shrinks(&l).iter().all(|s| *s == GroupShrink::Full));
    let clipboard = &l.groups[0].items;
    let (paste, cut) = (&clipboard[0], &clipboard[1]);
    assert_eq!(paste.size, RibbonItemSize::Large);
    assert!(
        paste.rect.height() >= 3 * cut.rect.height(),
        "a large button is as tall as a stack of three small ones"
    );
    assert!(
        clipboard[1..]
            .windows(2)
            .all(|w| w[0].rect.bottom <= w[1].rect.top && w[0].rect.left == w[1].rect.left),
        "small buttons stack in a column"
    );
    assert!(
        cut.rect.left >= paste.rect.right,
        "the column is right of the large button"
    );
    assert_eq!(l.tabs.len(), 3);
    assert!(l.tabs.windows(2).all(|w| w[0].rect.right <= w[1].rect.left));
    assert!(
        l.tabs[0].rect.bottom <= l.groups[0].rect.top,
        "tabs are above the groups"
    );
}

#[test]
fn ribbon_shrinks_from_the_rightmost_group_and_collapses_groups_last() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 1200);
    let natural = layout(&app, r, 4000, 1.0).groups.last().unwrap().rect.right;
    let mut seen = std::collections::BTreeSet::new();
    for width in (100..=natural + 100).step_by(10) {
        let l = layout(&app, r, width, 1.0);
        let s = shrinks(&l);
        seen.extend(s.iter().copied());
        for (i, level) in s.iter().enumerate() {
            let right = &s[i + 1..];
            assert!(
                right.iter().all(|t| t >= level),
                "{width}: groups right of a shrunk group are shrunk at least as far: {s:?}"
            );
            if *level == GroupShrink::DropDown {
                assert!(
                    right.iter().all(|t| *t == GroupShrink::DropDown),
                    "{width}: groups collapse from the right: {s:?}"
                );
            }
        }
        if s.iter().any(|t| *t != GroupShrink::DropDown) {
            assert!(
                l.groups.last().unwrap().rect.right <= width,
                "{width}: it fits"
            );
        }
    }
    assert_eq!(
        layout(&app, r, natural, 1.0).groups[0].shrink,
        GroupShrink::Full
    );
    assert!(
        shrinks(&layout(&app, r, 100, 1.0))
            .iter()
            .all(|s| *s == GroupShrink::DropDown)
    );
    assert_eq!(seen.len(), 4, "every step is used on the way: {seen:?}");
}

#[test]
fn ribbon_shrink_steps_change_the_button_sizes() {
    use RibbonItemSize::{Large, Small, SmallIconOnly};
    let mut app = pixel_app();
    let r = ribbon(&mut app, 1200);
    let full = layout(&app, r, 4000, 1.0);
    let natural = full.groups.last().unwrap().rect.right;
    let mut icon_only_narrower = false;
    for width in (100..natural).step_by(5) {
        let l = layout(&app, r, width, 1.0);
        for (g, f) in l.groups.iter().zip(&full.groups) {
            let sizes = g.items.iter().map(|i| i.size).collect::<Vec<_>>();
            match g.shrink {
                GroupShrink::Full => {
                    assert_eq!(sizes, f.items.iter().map(|i| i.size).collect::<Vec<_>>())
                }
                GroupShrink::Small => assert!(!sizes.contains(&Large), "{width}: {sizes:?}"),
                GroupShrink::IconOnly => {
                    assert!(
                        sizes.iter().all(|s| *s == SmallIconOnly),
                        "{width}: {sizes:?}"
                    );
                    icon_only_narrower |= g.rect.width() < f.rect.width();
                }
                GroupShrink::DropDown => assert!(g.items.is_empty() && g.button.is_some()),
            }
        }
    }
    assert!(
        icon_only_narrower,
        "icon-only groups are narrower than full ones"
    );
    let small = (100..natural).map(|w| layout(&app, r, w, 1.0)).find(|l| {
        l.groups
            .iter()
            .any(|g| g.shrink == GroupShrink::Small && g.items.iter().any(|i| i.size == Small))
    });
    assert!(
        small.is_some(),
        "a group is shown with small buttons on the way"
    );
}

#[test]
fn ribbon_skips_hidden_tabs_in_layout_and_selection() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 1200);
    assert_eq!(app[r].selected_tab(), Some("home"));
    app[r].select_tab("view");
    assert_eq!(app[r].selected_tab(), Some("view"));
    app[r].select_tab("nothing");
    assert_eq!(
        app[r].selected_tab(),
        Some("view"),
        "an unknown tab is ignored"
    );
    app[r].set_tab_visible("insert", false);
    let ids = |l: &Layout| l.tabs.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&layout(&app, r, 1200, 1.0)), ["home", "view"]);
    app[r].select_tab("insert");
    assert_eq!(
        app[r].selected_tab(),
        Some("view"),
        "a hidden tab cannot be selected"
    );
    app[r].set_tab_visible("view", false);
    assert_eq!(
        app[r].selected_tab(),
        Some("home"),
        "hiding the selected tab selects a visible one"
    );
    app[r].set_tab_visible("insert", true);
    assert_eq!(ids(&layout(&app, r, 1200, 1.0)), ["home", "insert"]);
}

#[test]
fn ribbon_item_state_and_caption_change_only_that_item() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 1200);
    let snapshot = |app: &App| {
        app[r]
            .tabs()
            .iter()
            .flat_map(|t| t.groups.iter().flat_map(|g| g.items.clone()))
            .map(|i| (i.id.clone(), (i.caption.clone(), i.enabled, i.checked)))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let before = snapshot(&app);
    app[r].set_item_state("bold", false, true);
    let after = snapshot(&app);
    let changed = |a: &std::collections::BTreeMap<String, (String, bool, bool)>| {
        before
            .keys()
            .filter(|k| before[*k] != a[*k])
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(changed(&after), ["bold"]);
    assert!(!after["bold"].1 && after["bold"].2);
    app[r].set_item_caption("copy", "Copy &text");
    let after = snapshot(&app);
    assert_eq!(changed(&after), ["bold", "copy"]);
    assert_eq!(after["copy"].0, "Copy &text");
    app[r].set_item_state("no_such_item", false, false);
    assert_eq!(snapshot(&app), after, "an unknown id changes nothing");
}

#[test]
fn ribbon_paints_at_100_and_200_percent_and_the_item_rects_scale() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 1200);
    let paint = |app: &App| paint_ops(app, r);
    let at_100 = app[r].item_rect(&app, "paste").unwrap();
    let ops = paint(&app);
    for text in ["Home", "Insert", "Paste", "Clipboard", "Editing"] {
        assert!(
            ops.iter()
                .any(|o| o.starts_with("text") && o.contains(&format!("{text:?}"))),
            "{text} is drawn"
        );
    }
    app[r].ctl_mut().set_width(2400);
    app[r].set_scale(2.0);
    let at_200 = app[r].item_rect(&app, "paste").unwrap();
    assert!(
        (at_200.height() - 2 * at_100.height()).abs() <= 2,
        "{at_100:?} -> {at_200:?}"
    );
    assert!((at_200.top - 2 * at_100.top).abs() <= 2);
    assert!(!paint(&app).is_empty());
    app[r].set_scale(1.0);
    let h100 = app[r].preferred_height();
    app[r].set_scale(2.0);
    assert!((app[r].preferred_height() - 2 * h100).abs() <= 2);
}

#[test]
fn ribbon_item_rect_follows_the_selected_tab_and_collapse_shrinks_the_height() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 1200);
    assert!(
        app[r].item_rect(&app, "table").is_none(),
        "its tab is not selected"
    );
    app[r].select_tab("insert");
    assert!(app[r].item_rect(&app, "table").is_some());
    assert!(app[r].item_rect(&app, "paste").is_none());
    let full = app[r].preferred_height();
    app[r].set_collapsed(true);
    assert!(app[r].collapsed());
    assert!(app[r].preferred_height() < full);
    assert_eq!(
        app[r].ctl().height(),
        app[r].preferred_height(),
        "the control follows"
    );
    assert!(
        app[r].item_rect(&app, "table").is_none(),
        "collapsed: no groups shown"
    );
    app[r].set_collapsed(false);
    assert_eq!(app[r].preferred_height(), full);
}

// ---------------------------------------------------------------------------
// Interaction
// ---------------------------------------------------------------------------

/// A shown form with the sample ribbon (focused), an edit to move the focus
/// to, and the command ids the ribbon reports.
/// The app, the ribbon, the edit and the command ids reported so far.
type Live = (App, Handle<Ribbon>, Handle<Edit>, Rc<RefCell<Vec<String>>>);

fn live() -> Live {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 1200);
    let f = app.control(r.id()).unwrap().ctl().parent().unwrap();
    let edit = app.create_control::<Edit>(Some(f), f);
    app[edit].ctl_mut().set_bounds(10, 300, 100, 24);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = seen.clone();
    app[r]
        .on_command
        .set(move |_, _, a: &mut RibbonCommandArgs| sink.borrow_mut().push(a.id.clone()));
    app.show_form(Handle::<Form>::from_id(f));
    assert!(app.set_focus(r.id()));
    (app, r, edit, seen)
}

fn press(app: &mut App, r: Handle<Ribbon>, at: Point) {
    let args = MouseArgs {
        button: MouseButton::Left,
        shift: ShiftState::empty(),
        x: at.x,
        y: at.y,
    };
    app.dispatch(r.id(), Message::MouseDown(args.clone()));
    app.dispatch(r.id(), Message::MouseUp(args));
}

fn center(r: Rect) -> Point {
    Point::new((r.left + r.right) / 2, (r.top + r.bottom) / 2)
}

fn key(app: &mut App, k: VirtualKey) -> bool {
    app.key_down(k, ShiftState::empty())
}

fn letter(c: char) -> VirtualKey {
    VirtualKey(c.to_ascii_uppercase() as u16)
}

const ALT: VirtualKey = VirtualKey(0x12);

fn tab_center(app: &App, r: Handle<Ribbon>, id: &str) -> Point {
    let l = layout(app, r, app[r].ctl().width(), 1.0);
    center(l.tabs.iter().find(|t| t.id == id).unwrap().rect)
}

fn tips(app: &App, r: Handle<Ribbon>) -> Vec<(String, char)> {
    app[r]
        .key_tips(app)
        .into_iter()
        .map(|t| (t.id, t.key))
        .collect()
}

#[test]
fn ribbon_click_runs_an_enabled_button_and_ignores_a_disabled_one() {
    let (mut app, r, _, seen) = live();
    let at = center(app[r].item_rect(&app, "copy").unwrap());
    press(&mut app, r, at);
    assert_eq!(*seen.borrow(), ["copy"]);
    app[r].set_item_state("cut", false, false);
    let at = center(app[r].item_rect(&app, "cut").unwrap());
    press(&mut app, r, at);
    assert_eq!(*seen.borrow(), ["copy"], "a disabled button raises nothing");
    press(&mut app, r, Point::new(1190, 85));
    assert_eq!(seen.borrow().len(), 1, "empty space raises nothing");
}

#[test]
fn ribbon_click_on_a_tab_selects_it() {
    let (mut app, r, _, seen) = live();
    let at = tab_center(&app, r, "view");
    press(&mut app, r, at);
    assert_eq!(app[r].selected_tab(), Some("view"));
    assert!(seen.borrow().is_empty());
    assert!(app[r].item_rect(&app, "status").is_some());
}

#[test]
fn ribbon_ctrl_f1_collapses_and_a_tab_click_shows_the_groups_as_an_overlay() {
    let (mut app, r, edit, seen) = live();
    let changes = Rc::new(Cell::new(0));
    let c = changes.clone();
    app[r]
        .on_collapsed_changed
        .set(move |_, _, _: &mut ()| c.set(c.get() + 1));
    let full = app[r].preferred_height();
    assert!(app.key_down(VirtualKey::F1, ShiftState::of(&[ShiftKey::Ctrl])));
    assert!(app[r].collapsed());
    assert_eq!(changes.get(), 1);
    assert!(app[r].preferred_height() < full);
    assert!(!app[r].overlay_open());
    assert!(app[r].item_rect(&app, "paste").is_none());

    let at = tab_center(&app, r, "home");
    press(&mut app, r, at);
    assert!(app[r].overlay_open(), "a tab click shows its groups");
    assert!(app[r].collapsed(), "the ribbon stays collapsed");
    assert_eq!(app[r].preferred_height(), full);
    assert_eq!(app[r].ctl().height(), full);
    assert!(app[r].item_rect(&app, "paste").is_some());

    assert!(key(&mut app, VirtualKey::ESCAPE));
    assert!(!app[r].overlay_open(), "Esc closes the overlay");
    assert!(app[r].item_rect(&app, "paste").is_none());

    press(&mut app, r, at);
    assert!(app[r].overlay_open());
    press(&mut app, r, at);
    assert!(!app[r].overlay_open(), "the open tab again closes it");

    press(&mut app, r, at);
    app.set_focus(edit.id());
    assert!(!app[r].overlay_open(), "losing the focus closes it");

    app.set_focus(r.id());
    press(&mut app, r, at);
    let copy = center(app[r].item_rect(&app, "copy").unwrap());
    press(&mut app, r, copy);
    assert_eq!(*seen.borrow(), ["copy"]);
    assert!(!app[r].overlay_open(), "a command closes the overlay");

    assert!(app.key_down(VirtualKey::F1, ShiftState::of(&[ShiftKey::Ctrl])));
    assert!(!app[r].collapsed());
    assert_eq!(changes.get(), 2);
    assert_eq!(app[r].ctl().height(), full);
}

#[test]
fn ribbon_alt_shows_key_tips_that_open_tabs_and_run_buttons() {
    let (mut app, r, _, seen) = live();
    assert!(!app[r].key_tips_visible());
    assert!(key(&mut app, ALT));
    assert!(app[r].key_tips_visible());
    assert_eq!(
        tips(&app, r),
        [
            ("home".to_string(), 'h'),
            ("insert".to_string(), 'i'),
            ("view".to_string(), 'v')
        ]
    );
    assert!(key(&mut app, letter('i')));
    assert_eq!(
        app[r].selected_tab(),
        Some("insert"),
        "the tip opens the tab"
    );
    assert_eq!(
        tips(&app, r),
        [("table".to_string(), 't'), ("picture".to_string(), 'p')]
    );
    assert!(key(&mut app, VirtualKey::ESCAPE));
    assert_eq!(tips(&app, r).len(), 3, "Esc steps back one level");
    assert!(key(&mut app, letter('h')));
    assert!(key(&mut app, letter('c')));
    assert_eq!(*seen.borrow(), ["copy"], "a tip runs the button");
    assert!(!app[r].key_tips_visible(), "and ends the tips");
    app[r].show_key_tips();
    assert!(key(&mut app, VirtualKey::ESCAPE));
    assert!(
        !app[r].key_tips_visible(),
        "Esc on the first level hides the tips"
    );
    app[r].show_key_tips();
    app[r].hide_key_tips();
    assert!(!app[r].key_tips_visible());
}

#[test]
fn ribbon_a_button_whose_letters_are_all_taken_gets_a_free_key() {
    let (mut app, r, _, _) = live();
    app[r].set_tabs(vec![RibbonTab::new(
        "t",
        "&Test",
        vec![
            RibbonGroup::new(
                "G",
                vec![
                    item("a", "&Ab", RibbonItemSize::Small),
                    item("b", "&Ba", RibbonItemSize::Small),
                    item("ab", "AB", RibbonItemSize::Small),
                ],
            ),
            RibbonGroup::new(
                "All commands",
                (0..80)
                    .map(|i| item(&format!("o{i}"), "Other", RibbonItemSize::Small))
                    .collect(),
            )
            .overflow(),
        ],
    )]);
    app[r].show_key_tips();
    assert!(key(&mut app, letter('t')));
    let tips = tips(&app, r);
    let key_of = |id: &str| tips.iter().find(|t| t.0 == id).map(|t| t.1);
    assert_eq!((key_of("a"), key_of("b")), (Some('a'), Some('b')));
    let ab = key_of("ab").expect("the third gets a key although its letters are taken");
    assert!(ab != 'a' && ab != 'b', "{tips:?}");
    assert!(
        key_of("All commands").is_some(),
        "the drop-down button gets its key before the buttons beside it: {tips:?}"
    );
    let keys: std::collections::BTreeSet<char> = tips.iter().map(|t| t.1).collect();
    assert_eq!(keys.len(), tips.len(), "{tips:?}");
}

#[test]
fn ribbon_key_tips_are_unique_within_a_level() {
    let (mut app, r, _, _) = live();
    app[r].set_tabs(vec![RibbonTab::new(
        "t",
        "&Test",
        vec![RibbonGroup::new(
            "G",
            vec![
                item("save", "&Save", RibbonItemSize::Small),
                item("select", "&Select", RibbonItemSize::Small),
                item("send", "Se&nd", RibbonItemSize::Small),
                item("plain", "Plain", RibbonItemSize::Small),
            ],
        )],
    )]);
    app[r].show_key_tips();
    assert!(key(&mut app, letter('t')));
    let keys: Vec<char> = tips(&app, r).iter().map(|t| t.1).collect();
    assert_eq!(keys.len(), 4);
    assert_eq!(keys[0], 's', "the first keeps its key");
    assert_eq!(keys[2], 'n', "an own key that is free is kept");
    assert_eq!(
        keys.iter().collect::<std::collections::BTreeSet<_>>().len(),
        4,
        "{keys:?}"
    );
}

#[test]
fn ribbon_tab_and_arrow_keys_move_the_focus_across_tabs_and_buttons() {
    let (mut app, r, _, seen) = live();
    assert_eq!(app[r].focused_id().as_deref(), Some("home"));
    assert!(key(&mut app, VirtualKey::RIGHT));
    assert_eq!(app[r].focused_id().as_deref(), Some("insert"));
    assert_eq!(
        app[r].selected_tab(),
        Some("insert"),
        "arrows on the tabs select"
    );
    assert!(key(&mut app, VirtualKey::LEFT));
    assert_eq!(app[r].selected_tab(), Some("home"));
    assert!(key(&mut app, VirtualKey::DOWN));
    assert_eq!(app[r].focused_id().as_deref(), Some("paste"));
    assert!(key(&mut app, VirtualKey::RIGHT));
    assert_eq!(
        app[r].focused_id().as_deref(),
        Some("cut"),
        "right: the next column"
    );
    assert!(key(&mut app, VirtualKey::DOWN));
    assert_eq!(
        app[r].focused_id().as_deref(),
        Some("copy"),
        "down: the next in the column"
    );
    assert!(key(&mut app, VirtualKey::UP));
    assert!(key(&mut app, VirtualKey::RIGHT));
    assert_eq!(
        app[r].focused_id().as_deref(),
        Some("find"),
        "right: over to the next group"
    );
    assert!(key(&mut app, VirtualKey::RETURN));
    assert_eq!(*seen.borrow(), ["find"], "Enter runs the focused button");
    assert!(key(&mut app, VirtualKey::LEFT));
    assert!(key(&mut app, VirtualKey::UP));
    assert_eq!(
        app[r].focused_id().as_deref(),
        Some("home"),
        "up from the top row: the tab"
    );
    assert!(key(&mut app, VirtualKey::TAB));
    assert_eq!(
        app[r].focused_id().as_deref(),
        Some("insert"),
        "Tab: the next stop"
    );
    app.key_down(VirtualKey::TAB, ShiftState::of(&[ShiftKey::Shift]));
    assert_eq!(
        app[r].focused_id().as_deref(),
        Some("home"),
        "Shift+Tab: back"
    );
}

#[test]
fn ribbon_accessibility_tree_lists_tabs_groups_and_buttons_with_their_state() {
    let (mut app, r, _, seen) = live();
    app[r].set_item_state("cut", false, false);
    app[r].set_item_state("bold", true, true);
    let tree = build_control_tree(&app, r.id()).unwrap();
    let node = |name: &str| {
        tree.find(name)
            .unwrap_or_else(|| panic!("{name}:\n{}", tree.dump()))
    };
    assert_eq!(node("Home").info.role, R::PageTab);
    assert!(node("Home").info.states.selected);
    assert!(!node("Insert").info.states.selected);
    assert_eq!(node("Clipboard").info.role, R::Grouping);
    assert_eq!(node("Paste").info.role, R::PushButton);
    assert!(node("Cut").info.states.unavailable);
    assert!(!node("Copy").info.states.unavailable);
    assert_eq!(node("Bold").info.role, R::CheckButton);
    assert_eq!(node("Bold").info.states.checked, Some(true));
    assert_eq!(node("Italic").info.states.checked, Some(false));
    let buttons = tree
        .nodes
        .iter()
        .filter(|n| n.control == r.id() && n.item.is_some())
        .count();
    assert_eq!(
        buttons,
        3 + 3 + 10,
        "3 tabs, the 3 groups of Home and its 10 buttons"
    );
    let copy = node("Copy");
    assert!(perform_action(
        &mut app,
        r.id(),
        copy.item,
        &AccessAction::Click
    ));
    assert_eq!(*seen.borrow(), ["copy"]);
    let insert = node("Insert").item;
    assert!(perform_action(
        &mut app,
        r.id(),
        insert,
        &AccessAction::Click
    ));
    assert_eq!(app[r].selected_tab(), Some("insert"));
}

#[test]
fn ribbon_split_button_runs_its_own_command_and_its_arrow_is_not_that_command() {
    let (mut app, r, _, seen) = live();
    let split = item("paste", "&Paste", RibbonItemSize::Large).split(vec![RibbonMenuEntry {
        id: "paste_text".into(),
        caption: "Paste as &text".into(),
    }]);
    app[r].set_tabs(vec![RibbonTab::new(
        "t",
        "&Test",
        vec![RibbonGroup::new("G", vec![split])],
    )]);
    let l = layout(&app, r, 1200, 1.0);
    let it = l.item("paste").unwrap();
    let arrow = it.arrow.expect("a split button has an arrow part");
    assert!(it.rect.contains(Point::new(arrow.left, arrow.top)) && arrow.bottom == it.rect.bottom);
    press(&mut app, r, Point::new(center(it.rect).x, it.rect.top + 5));
    assert_eq!(*seen.borrow(), ["paste"]);
    press(&mut app, r, center(arrow));
    assert_eq!(
        *seen.borrow(),
        ["paste"],
        "the arrow only asks for the menu (none is shown headless)"
    );
}

#[test]
fn ribbon_paints_key_tips_and_collapsed_groups() {
    let (mut app, r, _, _) = live();
    assert!(!draws(&paint_ops(&app, r), "H"));
    app[r].show_key_tips();
    let ops = paint_ops(&app, r);
    assert!(
        ["H", "I", "V"].iter().all(|t| draws(&ops, t)),
        "the tab tips are drawn"
    );
    app[r].hide_key_tips();
    app[r].ctl_mut().set_width(160);
    let l = layout(&app, r, 160, 1.0);
    assert!(l.groups.iter().all(|g| g.shrink == GroupShrink::DropDown));
    let ops = paint_ops(&app, r);
    assert!(
        draws(&ops, "Clipboard") && !draws(&ops, "Paste"),
        "a collapsed group shows its caption only"
    );
    let button = l.groups[0].button.unwrap();
    press(&mut app, r, center(button));
    assert!(
        app[r].selected_tab() == Some("home"),
        "the drop-down button opens a menu (none headless)"
    );
}

/// The position of the `text` op that draws `caption`.
fn text_at(ops: &[String], caption: &str) -> Option<Point> {
    let op = ops
        .iter()
        .find(|o| o.starts_with("text Point") && o.contains(&format!("{caption:?}")))?;
    let n: Vec<i32> = op
        .split(|c: char| !c.is_ascii_digit() && c != '-')
        .filter_map(|s| s.parse().ok())
        .collect();
    Some(Point::new(n[0], n[1]))
}

#[test]
fn ribbon_small_button_captions_sit_in_their_own_row_right_of_the_icon() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 4000);
    let l = layout(&app, r, 4000, 1.0);
    let ops = paint_ops(&app, r);
    let clipboard = &l.groups[0];
    for (id, caption) in [("cut", "Cut"), ("copy", "Copy"), ("copy_path", "Copy path")] {
        let rect = clipboard.items.iter().find(|i| i.id == id).unwrap().rect;
        let at = text_at(&ops, caption).unwrap_or_else(|| panic!("{caption} is drawn"));
        assert!(
            at.y >= rect.top && at.y < rect.bottom,
            "{caption} at {at:?} is in its row {rect:?}"
        );
        assert!(
            at.x > rect.left + 16 && at.x < rect.right,
            "{caption} at {at:?} is right of the icon in {rect:?}"
        );
    }
}

#[test]
fn ribbon_shrinks_only_as_far_as_needed_leaving_left_groups_with_captions() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 1200);
    let natural = layout(&app, r, 4000, 1.0).groups.last().unwrap().rect.right;
    let mixed = (100..natural).any(|w| {
        let s = shrinks(&layout(&app, r, w, 1.0));
        s[0] < GroupShrink::IconOnly && s[2] == GroupShrink::IconOnly
    });
    assert!(
        mixed,
        "some width keeps the left group with captions while the right one is icon-only"
    );
    for w in 100..natural {
        let l = layout(&app, r, w, 1.0);
        let s = shrinks(&l);
        if s.contains(&GroupShrink::DropDown) {
            continue;
        }
        let need = l.groups.last().unwrap().rect.right + 4;
        assert_eq!(
            shrinks(&layout(&app, r, need, 1.0)),
            s,
            "{w}: these levels fit in {need}"
        );
        assert_ne!(
            shrinks(&layout(&app, r, need - 1, 1.0)),
            s,
            "{w}: {s:?} is the least shrunk that fits"
        );
    }
}

#[test]
fn ribbon_groups_left_of_a_collapsed_one_take_the_freed_width_back() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 1200);
    // No icons: this group keeps its wide captions at every shrink step.
    let long: Vec<RibbonItem> = (0..9)
        .map(|i| RibbonItem::new(&format!("x{i}"), "A rather long caption indeed"))
        .collect();
    let mut tabs = sample_tabs();
    tabs[0].groups.push(RibbonGroup::new("Rest", long));
    app[r].set_tabs(tabs);
    let natural = layout(&app, r, 4000, 1.0).groups.last().unwrap().rect.right;
    let regained = (100..natural)
        .map(|w| shrinks(&layout(&app, r, w, 1.0)))
        .find(|s| s.last() == Some(&GroupShrink::DropDown) && s[0] < GroupShrink::IconOnly);
    assert!(
        regained.is_some(),
        "a width collapses the wide group and leaves the first group with captions"
    );
}

#[test]
fn ribbon_group_caption_keeps_off_the_bottom_edge() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 4000);
    for scale in [1.0, 2.0] {
        let g = &layout(&app, r, 4000, scale).groups[0];
        assert!(
            g.caption.bottom < g.rect.bottom,
            "{scale}: {:?} inside {:?}",
            g.caption,
            g.rect
        );
    }
}

#[test]
fn ribbon_checked_buttons_highlight_only_their_own_rect() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 4000);
    for id in ["bold", "italic", "underline"] {
        app[r].set_item_state(id, true, true);
    }
    app[r].select_tab("home");
    let l = layout(&app, r, 4000, 1.0);
    let ops = paint_ops(&app, r);
    let fills: Vec<Rect> = ["bold", "italic", "underline"]
        .iter()
        .map(|id| l.item(id).unwrap().rect)
        .collect();
    for rect in &fills {
        assert!(
            !ops.iter()
                .any(|o| o.starts_with(&format!("fill {rect:?} "))),
            "{rect:?} is painted edge to edge"
        );
    }
    let face = |r: &Rect| r.inflate(-1, -1);
    assert!(fills.iter().all(|r| {
        ops.iter()
            .any(|o| o.starts_with(&format!("fill {:?} ", face(r))))
    }));
}

// ---------------------------------------------------------------------------
// Keys, focus, scale, accessibility keys
// ---------------------------------------------------------------------------

fn form_of(app: &App, r: Handle<Ribbon>) -> ComponentId {
    app.control(r.id()).unwrap().ctl().parent().unwrap()
}

#[test]
fn ribbon_a_mouse_click_does_not_take_the_keyboard_focus() {
    let (mut app, r, edit, seen) = live();
    assert!(app.set_focus(edit.id()));
    let o = app[r].ctl().bounds();
    let c = center(app[r].item_rect(&app, "copy").unwrap());
    let form = form_of(&app, r);
    app.click_at(form, Point::new(o.left + c.x, o.top + c.y));
    assert_eq!(*seen.borrow(), ["copy"], "the click ran the button");
    assert_eq!(
        app.focused(),
        Some(edit.id()),
        "and the edit kept the keyboard"
    );
}

#[test]
fn ribbon_chords_with_alt_or_ctrl_are_left_to_the_shortcuts_even_when_it_has_the_focus() {
    let (mut app, r, _, seen) = live();
    let chord =
        |app: &mut App, k: VirtualKey, mods: &[ShiftKey]| app.key_down(k, ShiftState::of(mods));
    // Shift+Alt+V, AltGr+V, Alt+Left, Alt+Enter, Ctrl+Left: none is the ribbon's.
    for (k, mods) in [
        (letter('v'), vec![ShiftKey::Alt, ShiftKey::Shift]),
        (letter('v'), vec![ShiftKey::Ctrl, ShiftKey::Alt]),
        (VirtualKey::LEFT, vec![ShiftKey::Alt]),
        (VirtualKey::RIGHT, vec![ShiftKey::Alt]),
        (VirtualKey::RETURN, vec![ShiftKey::Alt]),
        (VirtualKey::LEFT, vec![ShiftKey::Ctrl]),
    ] {
        assert!(!chord(&mut app, k, &mods), "{k:?} with {mods:?} was taken");
        assert!(!app[r].key_tips_visible());
        assert_eq!(app[r].selected_tab(), Some("home"));
        assert_eq!(app[r].focused_id().as_deref(), Some("home"));
    }
    assert!(seen.borrow().is_empty());
}

#[test]
fn ribbon_a_letter_that_matches_no_tip_ends_the_tips_and_is_not_swallowed() {
    let (mut app, r, _, _) = live();
    app[r].show_key_tips();
    assert!(
        !key(&mut app, letter('z')),
        "no tip: the key goes on to the shortcuts"
    );
    assert!(!app[r].key_tips_visible());
}

#[test]
fn ribbon_a_key_that_runs_a_button_is_neither_typed_nor_released_into_what_the_button_focuses() {
    let (mut app, r, edit, seen) = live();
    // The command moves the keyboard to the edit, as a command that opens a box does.
    let sink = seen.clone();
    app[r]
        .on_command
        .set(move |app, _, a: &mut RibbonCommandArgs| {
            sink.borrow_mut().push(a.id.clone());
            app.set_focus(edit.id());
        });
    let ups = Rc::new(Cell::new(0));
    let u = ups.clone();
    app[edit]
        .ctl_mut()
        .on_key_up
        .set(move |_, _, _| u.set(u.get() + 1));
    // Down, the character, up: what a keyboard sends.
    let stroke = |app: &mut App, k: VirtualKey, ch: char| {
        let used = key(app, k);
        app.key_press(ch);
        app.key_up(k, ShiftState::empty());
        used
    };
    assert!(key(&mut app, ALT));
    app.key_up(ALT, ShiftState::empty());
    assert!(stroke(&mut app, letter('h'), 'h'));
    assert!(stroke(&mut app, letter('c'), 'c'));
    assert_eq!(*seen.borrow(), ["copy"]);
    assert_eq!(app[edit].text(), "", "the tip's letter is not typed");
    assert_eq!(ups.get(), 0, "nor is its release seen by the edit");
    // Space on the focused button runs it the same way.
    assert!(app.set_focus(r.id()));
    assert!(key(&mut app, VirtualKey::DOWN));
    assert!(stroke(&mut app, VirtualKey::SPACE, ' '));
    assert_eq!(seen.borrow().len(), 2);
    assert_eq!(app[edit].text(), "", "the space is not typed");
    assert_eq!(ups.get(), 0);
    // The next key is the edit's again.
    assert!(!stroke(&mut app, letter('x'), 'x'));
    assert_eq!(app[edit].text(), "x");
    assert_eq!(ups.get(), 1);
}

#[test]
fn ribbon_tab_letters_are_form_accelerators_so_the_system_does_not_beep() {
    let (app, _, _, _) = live();
    assert!(app.has_accelerator('h'), "Alt+H is the Home tab");
    assert!(app.has_accelerator('V'));
    assert!(!app.has_accelerator('z'));
}

#[test]
fn ribbon_geometry_follows_the_font_size_of_the_ui_size_setting() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 4000);
    let at = |app: &mut App, size: i32| {
        app[r].ctl_mut().set_font(Font {
            size,
            ..Font::default()
        });
        (layout(app, r, 4000, 1.0), app[r].preferred_height())
    };
    let (base, base_h) = at(&mut app, 9);
    let small = |l: &Layout| {
        l.groups[0]
            .items
            .iter()
            .find(|i| i.size == RibbonItemSize::Small)
            .unwrap()
            .rect
            .height()
    };
    for size in [14, 18, 23] {
        let (l, h) = at(&mut app, size);
        let k = f64::from(size) / 9.0;
        let want = |v: i32| (f64::from(v) * k).round() as i32 - 1;
        assert!(
            l.tabs[0].rect.height() >= want(base.tabs[0].rect.height()),
            "tab strip at {size}"
        );
        assert!(small(&l) >= want(small(&base)), "small row at {size}");
        assert!(
            l.groups[0].caption.height() >= want(base.groups[0].caption.height()),
            "group caption at {size}"
        );
        assert!(h >= want(base_h), "preferred height {h} at {size}");
        assert_eq!(l.height, h, "layout and control agree");
    }
}

#[test]
fn ribbon_accessibility_clicks_run_the_right_button_in_groups_of_more_than_255() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 30000);
    let items: Vec<RibbonItem> = (0..300)
        .map(|n| {
            item(
                &format!("i{n}"),
                &format!("Item {n}"),
                RibbonItemSize::Small,
            )
        })
        .collect();
    app[r].set_tabs(vec![RibbonTab::new(
        "t",
        "&T",
        vec![RibbonGroup::new("Many", items)],
    )]);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = seen.clone();
    app[r]
        .on_command
        .set(move |_, _, a: &mut RibbonCommandArgs| sink.borrow_mut().push(a.id.clone()));
    let tree = build_control_tree(&app, r.id()).unwrap();
    for n in [255, 256, 299] {
        let node = tree.find(&format!("Item {n}")).unwrap();
        assert!(perform_action(
            &mut app,
            r.id(),
            node.item,
            &AccessAction::Click
        ));
    }
    assert_eq!(*seen.borrow(), ["i255", "i256", "i299"]);
}

#[test]
fn ribbon_a_collapsed_groups_menu_keeps_the_entries_of_its_split_buttons() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 1200);
    let split = item("paste", "&Paste", RibbonItemSize::Large).split(vec![RibbonMenuEntry {
        id: "paste_text".into(),
        caption: "Paste as &text".into(),
    }]);
    app[r].set_tabs(vec![RibbonTab::new(
        "t",
        "&T",
        vec![RibbonGroup::new(
            "G",
            vec![split, item("cut", "Cut", RibbonItemSize::Small)],
        )],
    )]);
    let ids: Vec<String> = app[r]
        .group_menu_entries(0)
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(
        ids,
        ["paste", "paste_text", "cut"],
        "the button, its own entries, then the next button"
    );
}

fn overflow_tab(n: usize) -> Vec<RibbonTab> {
    let rest = (0..n)
        .map(|i| {
            item(
                &format!("o{i}"),
                &format!("Other {i}"),
                RibbonItemSize::Small,
            )
        })
        .collect();
    let first = RibbonGroup::new(
        "Clipboard",
        vec![item("paste", "&Paste", RibbonItemSize::Large)],
    );
    vec![RibbonTab::new(
        "t",
        "&T",
        vec![first, RibbonGroup::new("All commands", rest).overflow()],
    )]
}

#[test]
fn ribbon_an_overflow_group_fills_the_spare_width_and_keeps_the_rest_in_its_drop_down() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 400);
    app[r].set_tabs(overflow_tab(80));
    let narrow = layout(&app, r, 400, 1.0);
    let wide = layout(&app, r, 1400, 1.0);
    let shown = |l: &Layout| l.groups[1].items.len();
    assert!(
        shown(&narrow) > 0 && shown(&narrow) < shown(&wide),
        "more width, more buttons: {} {}",
        shown(&narrow),
        shown(&wide)
    );
    for l in [&narrow, &wide] {
        let g = &l.groups[1];
        assert_eq!(
            g.shrink,
            GroupShrink::Full,
            "the first group keeps its large button"
        );
        assert_eq!(
            g.more_from,
            g.items.len(),
            "the drop-down starts where the ribbon stops"
        );
        assert!(g.items.iter().all(|i| i.size == RibbonItemSize::Small));
        let b = g
            .button
            .expect("80 buttons do not all fit, so a drop-down holds the rest");
        assert!(
            g.items.iter().all(|i| i.rect.right <= b.left),
            "the drop-down is at the end"
        );
        assert!(
            g.rect.right <= 1400 && b.width() < 30,
            "a narrow drop-down within the width"
        );
    }
    assert!(narrow.groups[1].rect.right <= 400);
    assert!(
        wide.groups[1].rect.right > 1400 - 200,
        "the wide row is filled to near its end: {}",
        wide.groups[1].rect.right
    );
}

#[test]
fn ribbon_an_overflow_group_that_fits_has_no_drop_down_and_one_with_no_room_collapses() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 1400);
    app[r].set_tabs(overflow_tab(4));
    let l = layout(&app, r, 1400, 1.0);
    assert_eq!(
        (l.groups[1].items.len(), l.groups[1].button),
        (4, None),
        "all four fit"
    );
    app[r].set_tabs(overflow_tab(30));
    let tight = layout(&app, r, 120, 1.0);
    let g = tight.groups.last().unwrap();
    assert!(
        g.items.is_empty() && g.button.is_some() && g.more_from == 0,
        "no room: one drop-down for all"
    );
}

#[test]
fn ribbon_the_overflow_drop_down_is_a_stop_and_paints_without_text() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 600);
    app[r].set_tabs(overflow_tab(30));
    let l = layout(&app, r, 600, 1.0);
    let g = &l.groups[1];
    let b = g.button.unwrap();
    assert!(
        g.items
            .iter()
            .all(|i| app[r].item_rect(&app, &i.id) == Some(i.rect))
    );
    let ops = paint_ops(&app, r);
    assert!(draws(&ops, "Other 0") && draws(&ops, "All commands"));
    assert!(
        !draws(&ops, &format!("Other {}", g.more_from)),
        "a button in the drop-down is not drawn"
    );
    press(&mut app, r, center(b));
    assert_eq!(
        app[r].selected_tab(),
        Some("t"),
        "the drop-down opens a menu (none headless)"
    );
}

/// Where the menu of the drop-down button `b` (ribbon coordinates) opens, in the form's coordinates.
fn menu_at(app: &mut App, r: Handle<Ribbon>, b: Rect) -> Point {
    app.widgetset_as::<NoGui>().unwrap().take_log();
    press(app, r, center(b));
    let log = app.widgetset_as::<NoGui>().unwrap().take_log();
    let line = log
        .iter()
        .find(|l| l.starts_with("popup "))
        .unwrap_or_else(|| panic!("a menu opened: {log:?}"));
    let num = |key: &str| -> i32 {
        let rest = &line[line.rfind(key).unwrap() + key.len()..];
        let end = rest
            .find(|c: char| c != '-' && !c.is_ascii_digit())
            .unwrap();
        rest[..end].parse().unwrap()
    };
    Point::new(num("x: "), num("y: "))
}

#[test]
fn ribbon_the_overflow_drop_down_opens_below_the_ribbon_as_a_collapsed_group_does() {
    let mut app = pixel_app();
    let r = ribbon(&mut app, 600);
    app[r].set_tabs(overflow_tab(30));
    let l = layout(&app, r, 600, 1.0);
    let bottom = app.client_to_form(r.id(), Point::new(0, l.height)).y;
    let more = menu_at(&mut app, r, l.groups[1].button.unwrap());
    assert!(
        more.y >= bottom,
        "the overflow menu opens below the ribbon ({} < {bottom})",
        more.y
    );
    app[r].ctl_mut().set_width(120);
    let tight = layout(&app, r, 120, 1.0);
    let g = tight.groups.last().unwrap();
    assert_eq!(g.shrink, GroupShrink::DropDown);
    let collapsed = menu_at(&mut app, r, g.button.unwrap());
    assert_eq!(
        more.y, collapsed.y,
        "at the same height as a collapsed group's menu"
    );
}

#[test]
fn ribbon_a_group_menu_is_a_drop_down_of_the_group_so_a_long_list_stays_below_the_ribbon() {
    // A popup at a point is moved up when it is taller than the room below (GTK slid the Home
    // tab's All commands list over the ribbon); a drop-down keeps below its anchor and scrolls.
    let mut app = pixel_app();
    let r = ribbon(&mut app, 600);
    app[r].set_tabs(overflow_tab(30));
    let l = layout(&app, r, 600, 1.0);
    let bottom = app.client_to_form(r.id(), Point::new(0, l.height)).y;
    app.widgetset_as::<NoGui>().unwrap().take_log();
    press(&mut app, r, center(l.groups[1].button.unwrap()));
    let log = app.widgetset_as::<NoGui>().unwrap().take_log();
    let line = log
        .iter()
        .find(|l| l.starts_with("popup "))
        .unwrap_or_else(|| panic!("a menu opened: {log:?}"));
    assert!(
        line.contains("drop-down of") && line.ends_with(&format!("bottom: {bottom} }}")),
        "the menu drops down from the group to the ribbon's bottom edge: {line}"
    );
    assert!(
        !line.contains("taken"),
        "the ribbon is back (and painted) while its menu is open: {line}"
    );
}

#[test]
fn a_native_window_swallows_the_key_menu_request_when_no_menu_bar_shows() {
    use ccl::widgetset::swallow_keymenu;
    assert!(
        swallow_keymenu(false, 0),
        "Alt alone: the tips show, the system menu stays shut"
    );
    assert!(
        swallow_keymenu(false, 'h' as u32),
        "Alt+letter: no menu to search, no beep"
    );
    assert!(
        !swallow_keymenu(false, ' ' as u32),
        "Alt+Space stays the system menu"
    );
    assert!(
        !swallow_keymenu(true, 0),
        "with a menu bar the system opens it as always"
    );
    assert!(!swallow_keymenu(true, 'f' as u32));
}

#[test]
fn a_native_window_follows_the_menu_bar_by_what_state_it_is_in() {
    use ccl::types::WindowState as W;
    use ccl::widgetset::{BarResize as B, bar_resize, is_snapped};
    assert_eq!(bar_resize(W::Normal, false), B::Resize);
    assert_eq!(
        bar_resize(W::Normal, true),
        B::Keep,
        "a snapped window reports normal but keeps its rectangle"
    );
    assert_eq!(bar_resize(W::Maximized, false), B::AdjustRestore);
    assert_eq!(bar_resize(W::Minimized, false), B::AdjustRestore);
    assert_eq!(bar_resize(W::FullScreen, false), B::Keep);
    assert!(!is_snapped([100, 100, 900, 700], [100, 100, 900, 700]));
    assert!(
        !is_snapped([101, 100, 900, 699], [100, 100, 900, 700]),
        "a pixel off is rounding, not a snap"
    );
    assert!(
        is_snapped([0, 0, 960, 1040], [100, 100, 900, 700]),
        "the left half of a screen"
    );
}

// ---------------------------------------------------------------------------
// Right click
// ---------------------------------------------------------------------------

fn right_click(app: &mut App, form: ComponentId, at: Point) {
    app.mouse_down(
        form,
        MouseButton::Right,
        ShiftState::of(&[ShiftKey::Right]),
        at,
    );
    app.mouse_up(form, MouseButton::Right, ShiftState::empty(), at);
}

#[test]
fn a_right_click_on_the_ribbon_raises_the_context_event_with_the_form_position() {
    let (mut app, r, _, seen) = live();
    let hits = Rc::new(RefCell::new(Vec::new()));
    let sink = hits.clone();
    app[r]
        .on_context
        .set(move |_, _, a: &mut RibbonContextArgs| sink.borrow_mut().push(a.pos));
    let form = form_of(&app, r);
    let o = app[r].ctl().bounds();
    let tab = tab_center(&app, r, "home");
    let button = center(app[r].item_rect(&app, "copy").unwrap());
    let empty = Point::new(1190, 5);
    for p in [tab, button, empty] {
        right_click(&mut app, form, Point::new(o.left + p.x, o.top + p.y));
    }
    let at = |p: Point| Point::new(o.left + p.x, o.top + p.y);
    assert_eq!(
        *hits.borrow(),
        [at(tab), at(button), at(empty)],
        "tab strip, a button and empty space each raise it"
    );
    assert!(seen.borrow().is_empty(), "a right click runs no command");
}

#[test]
fn a_left_click_on_the_ribbon_raises_no_context_event() {
    let (mut app, r, _, _) = live();
    let n = Rc::new(Cell::new(0));
    let c = n.clone();
    app[r].on_context.set(move |_, _, _| c.set(c.get() + 1));
    let p = tab_center(&app, r, "home");
    press(&mut app, r, p);
    assert_eq!(n.get(), 0);
}

#[test]
fn the_menu_bar_context_event_is_raised_for_the_form_and_carries_the_position() {
    let mut app = pixel_app();
    let f = app.create_form::<Form>();
    let got = Rc::new(RefCell::new(Vec::new()));
    let sink = got.clone();
    app[f]
        .form
        .on_menu_bar_context
        .set(move |_, _, a: &mut MenuBarContextArgs| sink.borrow_mut().push(a.pos));
    app.handle_input(InputEvent::MenuBarContext {
        form: f.id(),
        pos: Point::new(300, -10),
    });
    assert_eq!(*got.borrow(), [Point::new(300, -10)]);
}

#[test]
fn the_menu_bar_row_is_the_strip_above_the_client_area_and_nothing_else() {
    use ccl::widgetset::{is_menu_bar_hit, menu_bar_row};
    let client = Rect::new(0, 32, 800, 600);
    let row = menu_bar_row(client, 32);
    assert_eq!(row, Rect::new(0, 0, 800, 32));
    assert!(
        row.contains(Point::new(790, 10)),
        "the empty part right of the last item"
    );
    assert!(row.contains(Point::new(5, 0)), "a menu title");
    assert!(
        !row.contains(Point::new(400, 32)),
        "the client area starts at its top edge"
    );
    assert!(!row.contains(Point::new(400, 300)));
    assert!(is_menu_bar_hit(5), "HTMENU");
    assert!(!is_menu_bar_hit(1), "HTCLIENT");
    assert!(!is_menu_bar_hit(2), "HTCAPTION");
}
