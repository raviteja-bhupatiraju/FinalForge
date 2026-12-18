//! Package D: containers and navigation (card panels, tabs, accordions,
//! tab bars, the navigation pane, page lists, wizards, grid and stack
//! panels, split views, splitters, button panels and the control list).
//! The new controls are behind cargo features: run with `--features
//! ext-containers` for all of their tests.

use std::cell::RefCell;
use std::rc::Rc;

#[cfg(feature = "buttongroup")]
use ccl::buttongroup::{ButtonGroup, CategoryButtons};
#[cfg(feature = "buttonpanel")]
use ccl::buttonpanel::{ButtonPanel, PanelButton};
#[cfg(feature = "captionpanel")]
use ccl::captionpanel::{CaptionButton, CaptionPanel, DividerBevel};
#[cfg(feature = "cardpanel")]
use ccl::cardpanel::{Card, CardPanel, Notebook, Page};
#[cfg(feature = "categorypanel")]
use ccl::categorypanel::{CategoryPanel, CategoryPanelGroup};
use ccl::comctrls::{TabControl, TabPosition};
#[cfg(feature = "embeddedform")]
use ccl::embeddedform::EmbeddedFormPanel;
use ccl::extctrls::{CheckGroup, ColumnLayout, RadioGroup, VerticalAlignment};
#[cfg(feature = "navpane")]
use ccl::navpane::{NavPanePage, NavigationPane};
#[cfg(feature = "pagelist")]
use ccl::pagelist::{PageList, PageListTreeView};
#[cfg(feature = "pairsplitter")]
use ccl::pairsplitter::{PairSplitter, StackPanel};
use ccl::prelude::*;
#[cfg(feature = "splitview")]
use ccl::splitview::SplitView;
#[cfg(feature = "tabbar")]
use ccl::tabbar::{TabBar, TabSet};
#[cfg(feature = "wizard")]
use ccl::wizard::{Wizard, WizardButton, WizardPage};

/// Loads `text`, writes it, loads that and writes again: the two texts
/// must agree.  Returns the first one.
fn round_trip(text: &str) -> String {
    let mut a = App::headless();
    let r = ccl::rfm::load(&mut a, text).expect("loads");
    let first = ccl::rfm::write(&a, r.root.unwrap());
    let mut b = App::headless();
    let r2 = ccl::rfm::load(&mut b, &first).expect("loads again");
    let second = ccl::rfm::write(&b, r2.root.unwrap());
    assert_eq!(first, second, "streams back the same");
    first
}

fn click(app: &mut App, id: ComponentId, x: i32, y: i32) {
    app.dispatch(
        id,
        Message::MouseDown(MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x,
            y,
        }),
    );
    app.dispatch(
        id,
        Message::MouseUp(MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x,
            y,
        }),
    );
}

// ---- D1 card panel / notebook ------------------------------------------------

#[cfg(feature = "cardpanel")]
#[test]
fn card_panel_streams_its_cards_with_children() {
    let text = "object F: Form\n  object CardPanel1: CardPanel\n    ActiveCard = Card2\n    Loop = False\n    OnCardChange = CardChanged\n    object Card1: Card\n      Caption = 'One'\n      object Button1: Button\n      end\n    end\n    object Card2: Card\n      Caption = 'Two'\n      CardVisible = False\n    end\n  end\n  object Notebook1: Notebook\n    PageIndex = 1\n    object Page1: Page\n    end\n    object Page2: Page\n    end\n  end\nend\n";
    let out = round_trip(text);
    for line in [
        "ActiveCard = Card2",
        "Loop = False",
        "OnCardChange = CardChanged",
        "CardVisible = False",
        "object Button1: Button",
        "PageIndex = 1",
    ] {
        assert!(out.contains(line), "{line}: {out}");
    }
    let mut app = App::headless();
    let f = ccl::rfm::load(&mut app, text).unwrap().root.unwrap();
    app.show_form(f);
    let cp = app.find::<CardPanel>(f, "CardPanel1").unwrap();
    let c2 = app.find::<Card>(f, "Card2").unwrap();
    assert_eq!(
        app.get::<CardPanel>(cp).unwrap().active_card(),
        Some(c2.id())
    );
    assert!(
        !app.control(app.find::<Card>(f, "Card1").unwrap().id())
            .unwrap()
            .ctl()
            .visible()
    );
    let nb = app.find::<Notebook>(f, "Notebook1").unwrap();
    let p2 = app.find::<Page>(f, "Page2").unwrap();
    assert_eq!(
        app.get::<Notebook>(nb).unwrap().active(),
        Some(p2.id()),
        "PageIndex picks the page"
    );
}

#[cfg(feature = "cardpanel")]
#[test]
fn card_change_fires_with_both_cards() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let cp = app.create_control::<CardPanel>(Some(f.id()), f.id());
    let a = app.create_control::<Card>(Some(f.id()), cp.id());
    let b = app.create_control::<Card>(Some(f.id()), cp.id());
    app.show_form(f);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let s = seen.clone();
    app.get_mut::<CardPanel>(cp)
        .unwrap()
        .on_change
        .set(move |_, _, args| s.borrow_mut().push((args.prev_card, args.next_card)));
    app.with_taken_as::<CardPanel, _>(cp, |app, c| c.next_card(app));
    assert_eq!(*seen.borrow(), vec![(Some(a.id()), Some(b.id()))]);
    assert!(app.control(b.id()).unwrap().ctl().visible());
}

// ---- D2 page control / tab control ------------------------------------------

#[test]
fn side_tabs_move_the_pages_over() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let pc = app.create_control::<PageControl>(Some(f.id()), f.id());
    let p1 = app.create_control::<TabSheet>(Some(f.id()), pc.id());
    app.create_control::<TabSheet>(Some(f.id()), pc.id());
    app.get_mut::<TabSheet>(p1).unwrap().set_caption("First");
    app.get_mut::<PageControl>(pc)
        .unwrap()
        .set_tab_position(TabPosition::Left);
    app.show_form(f);
    app.pump(2);
    let (rects, insets) = {
        let p = app.get::<PageControl>(pc).unwrap();
        (p.tab_rects(&app, app.metrics()), p.client_insets())
    };
    assert_eq!(rects.len(), 2);
    assert!(
        rects[1].1.top >= rects[0].1.bottom,
        "stacked down the left: {rects:?}"
    );
    assert!(
        insets.left > insets.top,
        "the pages start right of the tabs: {insets:?}"
    );
    let sheet = app.control(p1.id()).unwrap().ctl().bounds();
    assert!(sheet.left == 0 && sheet.width() > 0);
    // A click on the second tab, in client coordinates.
    let r = rects[1].1;
    click(
        &mut app,
        pc.id(),
        r.left + 3 - insets.left,
        r.top + 3 - insets.top,
    );
    assert_eq!(
        app.get::<PageControl>(pc).unwrap().active_page_index(&app),
        Some(1)
    );
    let idx = app
        .get::<PageControl>(pc)
        .unwrap()
        .index_of_tab_at(&app, r.left + 3, r.top + 3);
    assert_eq!(idx, 1);
}

#[test]
fn multi_line_tabs_take_more_rows() {
    // Pixel metrics: the default headless app is a character-cell canvas,
    // where tab strips never wrap (see the counterpart below).
    multi_line_tabs_rows(App::new(Box::new(ccl::widgetset::NoGui::pixel())), true);
    multi_line_tabs_rows(App::headless(), false);
}

fn multi_line_tabs_rows(mut app: App, wraps: bool) {
    let f = app.create_form::<Form>();
    let pc = app.create_control::<PageControl>(Some(f.id()), f.id());
    app.control_mut(pc.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 200, 150);
    for i in 0..6 {
        let p = app.create_control::<TabSheet>(Some(f.id()), pc.id());
        app.get_mut::<TabSheet>(p)
            .unwrap()
            .set_caption(format!("Sheet number {i}"));
    }
    app.get_mut::<PageControl>(pc).unwrap().set_multi_line(true);
    app.show_form(f);
    app.pump(2);
    let p = app.get::<PageControl>(pc).unwrap();
    if wraps {
        assert!(p.row_count() > 1, "rows: {}", p.row_count());
        assert_eq!(p.client_insets().top, p.row_count() * p.tab_height() + 2);
    } else {
        assert_eq!(p.row_count(), 1, "a character canvas keeps one row");
    }
}

#[test]
fn the_tab_list_button_menu_selects_a_tab() {
    use ccl::widgetsets::text::TextWidgetset;
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let f = app.create_form::<Form>();
    let pc = app.create_control::<PageControl>(Some(f.id()), f.id());
    let tc = app.create_control::<TabControl>(Some(f.id()), f.id());
    for (i, caption) in ["First", "Second", "Third"].into_iter().enumerate() {
        let p = app.create_control::<TabSheet>(Some(f.id()), pc.id());
        app.get_mut::<TabSheet>(p).unwrap().set_caption(caption);
        if i == 0 {
            app.get_mut::<PageControl>(pc)
                .unwrap()
                .set_active_page(Some(p.id()));
        }
    }
    app.get_mut::<PageControl>(pc)
        .unwrap()
        .set_tab_list_button(true);
    // Too narrow for its tabs: the scroll and list buttons show.
    app.control_mut(tc.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 200, 90, 100);
    app.get_mut::<TabControl>(tc).unwrap().set_tabs(vec![
        "One".into(),
        "Two".into(),
        "Three".into(),
    ]);
    app.show_form(f);
    app.pump(2);
    // The list button, in client coordinates; the menu answers by caption,
    // twice (the second time the menu is reused).
    let press = |app: &mut App, id: ComponentId, list: Rect, answer: &str| {
        app.widgetset_as::<TextWidgetset>()
            .unwrap()
            .answers
            .push_back(answer.to_string());
        let o = app.control(id).unwrap().client_origin();
        click(app, id, list.left + 2 - o.x, list.top + 2 - o.y);
    };
    let list = app
        .get::<PageControl>(pc)
        .unwrap()
        .strip_buttons(&app)
        .list
        .unwrap();
    press(&mut app, pc.id(), list, "Third");
    assert_eq!(
        app.get::<PageControl>(pc).unwrap().active_page_index(&app),
        Some(2)
    );
    press(&mut app, pc.id(), list, "Second");
    assert_eq!(
        app.get::<PageControl>(pc).unwrap().active_page_index(&app),
        Some(1)
    );
    let list = app
        .get::<TabControl>(tc)
        .unwrap()
        .strip_buttons(&app)
        .list
        .unwrap();
    press(&mut app, tc.id(), list, "Three");
    assert_eq!(app.get::<TabControl>(tc).unwrap().tab_index(), 2);
}

#[test]
fn dragging_a_tab_moves_its_page() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let pc = app.create_control::<PageControl>(Some(f.id()), f.id());
    let p1 = app.create_control::<TabSheet>(Some(f.id()), pc.id());
    let p2 = app.create_control::<TabSheet>(Some(f.id()), pc.id());
    app.get_mut::<PageControl>(pc)
        .unwrap()
        .set_allow_tab_moving(true);
    app.show_form(f);
    let moved = Rc::new(RefCell::new(None));
    let m = moved.clone();
    app.get_mut::<PageControl>(pc)
        .unwrap()
        .on_tab_moved
        .set(move |_, _, a| *m.borrow_mut() = Some((a.from_index, a.to_index)));
    let (rects, o) = {
        let p = app.get::<PageControl>(pc).unwrap();
        (p.tab_rects(&app, app.metrics()), p.client_origin())
    };
    let (r0, r1) = (rects[0].1, rects[1].1);
    app.dispatch(
        pc.id(),
        Message::MouseDown(MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x: r0.left + 2 - o.x,
            y: r0.top + 4 - o.y,
        }),
    );
    app.dispatch(
        pc.id(),
        Message::MouseMove(MouseMoveArgs {
            shift: ShiftState::empty(),
            x: r1.left + 4 - o.x,
            y: r1.top + 4 - o.y,
        }),
    );
    app.dispatch(
        pc.id(),
        Message::MouseUp(MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x: r1.left + 4 - o.x,
            y: r1.top + 4 - o.y,
        }),
    );
    assert_eq!(*moved.borrow(), Some((0, 1)));
    assert_eq!(app.get::<TabSheet>(p1).unwrap().page_index(&app), 1);
    assert_eq!(app.get::<TabSheet>(p2).unwrap().page_index(&app), 0);
    TabSheet::set_page_index(&mut app, p1.id(), 0);
    assert_eq!(
        app.get::<TabSheet>(p1).unwrap().page_index(&app),
        0,
        "PageIndex moves it back"
    );
}

/// `AllowTabDocking`: a tab dragged out of its strip fires `OnTabDrag`
/// (Begin once it moved far enough, Move, Drop at the release, in form
/// coordinates); a press without a move is a click; Escape cancels; the
/// owner places the page (`insert_position`, `move_page_before`) and shows
/// where it would land (`set_drop_hint`, painted).
#[test]
fn a_tree_node_dragged_out_fires_its_drag_events_and_a_click_still_selects() {
    use ccl::comctrls::{TabDragPhase, TreeItemDragArgs, TreeView};
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let tv = app.create_control::<TreeView>(Some(f.id()), f.id());
    app[tv].ctl.set_bounds(10, 20, 200, 160);
    let a = app[tv].items_mut().add(None, "Shop".to_string());
    let b = app[tv].items_mut().add(None, "Customers".to_string());
    app[tv].set_allow_item_drag(true);
    app.show_form(f);
    let log: Rc<RefCell<Vec<TreeItemDragArgs>>> = Rc::new(RefCell::new(Vec::new()));
    let l = log.clone();
    app[tv]
        .on_item_drag
        .set(move |_, _, a| l.borrow_mut().push(a.clone()));
    let rh = app[tv].row_height(app.metrics());
    let row = |i: i32| (60, i * rh + rh / 2);
    let down = |app: &mut App, (x, y): (i32, i32)| {
        app.dispatch(
            tv.id(),
            Message::MouseDown(MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::empty(),
                x,
                y,
            }),
        )
    };
    let mv = |app: &mut App, (x, y): (i32, i32)| {
        app.dispatch(
            tv.id(),
            Message::MouseMove(MouseMoveArgs {
                shift: ShiftState::empty(),
                x,
                y,
            }),
        )
    };
    let up = |app: &mut App, (x, y): (i32, i32)| {
        app.dispatch(
            tv.id(),
            Message::MouseUp(MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::empty(),
                x,
                y,
            }),
        )
    };
    // A click selects, with no drag.
    down(&mut app, row(1));
    up(&mut app, row(1));
    assert_eq!(app[tv].selected(), Some(b));
    assert!(log.borrow().is_empty());
    // A press and a move out: Begin, Move, then Drop where the button went
    // up (form coordinates).
    down(&mut app, row(0));
    mv(&mut app, (66, row(0).1 + 8));
    assert_eq!(app[tv].dragged_item(), Some(a));
    mv(&mut app, (400, 300));
    up(&mut app, (400, 300));
    let phases: Vec<TabDragPhase> = log.borrow().iter().map(|a| a.phase).collect();
    // (Begin is the move that went far enough; Move is the next one.)
    assert_eq!(
        phases,
        [TabDragPhase::Begin, TabDragPhase::Move, TabDragPhase::Drop]
    );
    let drop = log.borrow().last().cloned().unwrap();
    assert_eq!(
        (drop.node, drop.pos),
        (a, app.client_to_form(tv.id(), Point::new(400, 300)))
    );
    assert_eq!(app[tv].dragged_item(), None);
    // Escape cancels.
    log.borrow_mut().clear();
    down(&mut app, row(1));
    mv(&mut app, (300, 300));
    app.dispatch(
        tv.id(),
        Message::KeyDown(KeyArgs {
            key: Some(VirtualKey::ESCAPE),
            shift: ShiftState::empty(),
        }),
    );
    up(&mut app, (300, 300));
    let phases: Vec<TabDragPhase> = log.borrow().iter().map(|a| a.phase).collect();
    assert_eq!(phases, [TabDragPhase::Begin, TabDragPhase::Cancel]);
    // A refused Begin leaves a plain press.
    log.borrow_mut().clear();
    app[tv].on_item_drag.set(move |_, _, a| a.allow = false);
    down(&mut app, row(0));
    mv(&mut app, (300, 300));
    assert_eq!(app[tv].dragged_item(), None);
    up(&mut app, (300, 300));
}

/// A multiple selection with item drag on: a press on one of the selected
/// nodes keeps the selection for a drag out (the columns of a table are
/// dragged together); a plain click on a selected node collapses the
/// selection to it, on release; Escape during a drag keeps it.
#[test]
fn a_multiple_selection_stays_for_a_drag_and_collapses_on_a_plain_click() {
    use ccl::comctrls::{TabDragPhase, TreeItemDragArgs, TreeView};
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let tv = app.create_control::<TreeView>(Some(f.id()), f.id());
    app[tv].ctl.set_bounds(10, 20, 200, 160);
    let nodes: Vec<_> = ["id", "customer_id", "note"]
        .iter()
        .map(|c| app[tv].items_mut().add(None, c.to_string()))
        .collect();
    app[tv].set_multi_select(true);
    app[tv].set_allow_item_drag(true);
    app.show_form(f);
    let log: Rc<RefCell<Vec<TabDragPhase>>> = Rc::new(RefCell::new(Vec::new()));
    let l = log.clone();
    app[tv]
        .on_item_drag
        .set(move |_, _, a: &mut TreeItemDragArgs| l.borrow_mut().push(a.phase));
    let rh = app[tv].row_height(app.metrics());
    let row = |i: i32| (60, i * rh + rh / 2);
    let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
    let down = |app: &mut App, (x, y): (i32, i32), shift: ShiftState| {
        app.dispatch(
            tv.id(),
            Message::MouseDown(MouseArgs {
                button: MouseButton::Left,
                shift,
                x,
                y,
            }),
        )
    };
    let mv = |app: &mut App, (x, y): (i32, i32)| {
        app.dispatch(
            tv.id(),
            Message::MouseMove(MouseMoveArgs {
                shift: ShiftState::empty(),
                x,
                y,
            }),
        )
    };
    let up = |app: &mut App, (x, y): (i32, i32)| {
        app.dispatch(
            tv.id(),
            Message::MouseUp(MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::empty(),
                x,
                y,
            }),
        )
    };
    // Ctrl+click two nodes.
    down(&mut app, row(1), ShiftState::empty());
    up(&mut app, row(1));
    down(&mut app, row(2), ctrl);
    up(&mut app, row(2));
    assert_eq!(app[tv].selections().len(), 2);
    // A press on one of them and a move out: both stay selected, through the drop.
    down(&mut app, row(1), ShiftState::empty());
    assert_eq!(
        app[tv].selections().len(),
        2,
        "the press keeps the selection"
    );
    mv(&mut app, (66, row(1).1 + 8));
    mv(&mut app, (400, 300));
    up(&mut app, (400, 300));
    assert_eq!(
        *log.borrow(),
        [TabDragPhase::Begin, TabDragPhase::Move, TabDragPhase::Drop]
    );
    assert!(
        app[tv].is_node_selected(nodes[1])
            && app[tv].is_node_selected(nodes[2])
            && app[tv].selections().len() == 2
    );
    // Escape during the drag keeps the selection too, and the release after it is no click.
    log.borrow_mut().clear();
    down(&mut app, row(2), ShiftState::empty());
    mv(&mut app, (300, 300));
    app.dispatch(
        tv.id(),
        Message::KeyDown(KeyArgs {
            key: Some(VirtualKey::ESCAPE),
            shift: ShiftState::empty(),
        }),
    );
    up(&mut app, (300, 300));
    assert_eq!(*log.borrow(), [TabDragPhase::Begin, TabDragPhase::Cancel]);
    assert_eq!(
        app[tv].selections().len(),
        2,
        "a canceled drag is not a click"
    );
    // A plain click on a selected node (no drag): the selection collapses to it, on release.
    log.borrow_mut().clear();
    down(&mut app, row(1), ShiftState::empty());
    assert_eq!(app[tv].selections().len(), 2, "not before the release");
    up(&mut app, row(1));
    assert_eq!(app[tv].selections(), vec![nodes[1]]);
    assert_eq!(app[tv].selected(), Some(nodes[1]));
    assert!(log.borrow().is_empty());
    // A press on a node that is not selected selects it at once (as before).
    down(&mut app, row(0), ShiftState::empty());
    assert_eq!(app[tv].selections(), vec![nodes[0]]);
    up(&mut app, row(0));
}

#[test]
fn dragging_a_tab_out_docks_its_page_elsewhere() {
    use ccl::comctrls::{TabDragArgs, TabDragPhase, TabDropHint};
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let pc = app.create_control::<PageControl>(Some(f.id()), f.id());
    app[pc].ctl.set_bounds(10, 20, 300, 100);
    let pages: Vec<ComponentId> = ["One", "Two", "Three"]
        .iter()
        .map(|c| {
            let p = app.create_control::<TabSheet>(Some(f.id()), pc.id());
            app[p].set_caption(*c);
            p.id()
        })
        .collect();
    app[pc].set_allow_tab_docking(true);
    app.show_form(f);
    let log: Rc<RefCell<Vec<TabDragArgs>>> = Rc::new(RefCell::new(Vec::new()));
    let l = log.clone();
    app[pc]
        .on_tab_drag
        .set(move |_, _, a| l.borrow_mut().push(a.clone()));
    let o = app[pc].client_origin();
    let rect = |app: &App, i: usize| app[pc].tab_rects(app, app.metrics())[i].1;
    let at = |r: Rect, dx: i32| (r.left + dx - o.x, r.top + 4 - o.y);
    let down = |app: &mut App, (x, y): (i32, i32)| {
        app.dispatch(
            pc.id(),
            Message::MouseDown(MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::empty(),
                x,
                y,
            }),
        )
    };
    let mv = |app: &mut App, (x, y): (i32, i32)| {
        app.dispatch(
            pc.id(),
            Message::MouseMove(MouseMoveArgs {
                shift: ShiftState::empty(),
                x,
                y,
            }),
        )
    };
    let up = |app: &mut App, (x, y): (i32, i32)| {
        app.dispatch(
            pc.id(),
            Message::MouseUp(MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::empty(),
                x,
                y,
            }),
        )
    };
    // A click: the page is selected, no drag.
    let r2 = rect(&app, 2);
    down(&mut app, at(r2, 1));
    up(&mut app, at(r2, 1));
    assert_eq!(app[pc].active_page(), Some(pages[2]));
    assert!(log.borrow().is_empty());
    // A drag far below the strip (outside the control: the press holds
    // the mouse): Begin, Move, then Drop where the button went up.
    let r0 = rect(&app, 0);
    down(&mut app, at(r0, 1));
    mv(&mut app, at(r0, 7));
    assert_eq!(app[pc].docking_page(), Some(pages[0]));
    mv(&mut app, (40, 300));
    up(&mut app, (40, 300));
    let phases: Vec<TabDragPhase> = log.borrow().iter().map(|a| a.phase).collect();
    assert_eq!(
        phases,
        [TabDragPhase::Begin, TabDragPhase::Move, TabDragPhase::Drop]
    );
    let drop = log.borrow().last().cloned().unwrap();
    assert_eq!(
        (drop.page, drop.pos),
        (pages[0], app.client_to_form(pc.id(), Point::new(40, 300)))
    );
    assert_eq!(app[pc].docking_page(), None);
    // Escape cancels a drag.
    log.borrow_mut().clear();
    let r0 = rect(&app, 0);
    down(&mut app, at(r0, 1));
    mv(&mut app, (200, 200));
    app.dispatch(
        pc.id(),
        Message::KeyDown(KeyArgs {
            key: Some(VirtualKey::ESCAPE),
            shift: ShiftState::empty(),
        }),
    );
    up(&mut app, (200, 200));
    let phases: Vec<TabDragPhase> = log.borrow().iter().map(|a| a.phase).collect();
    assert_eq!(phases, [TabDragPhase::Begin, TabDragPhase::Cancel]);
    // Placing: before the tab under the point's first half, else at the end.
    let r2 = rect(&app, 2);
    let (x2, y2) = at(r2, 1);
    assert_eq!(app[pc].insert_position(&app, x2, y2), Some(pages[2]));
    assert_eq!(app[pc].insert_position(&app, r2.right + 5 - o.x, y2), None);
    app.with_taken_as::<PageControl, _>(pc.id(), |app, p| {
        p.move_page_before(app, pages[0], Some(pages[2]))
    });
    assert_eq!(app[pc].pages(&app), [pages[1], pages[0], pages[2]]);
    app.with_taken_as::<PageControl, _>(pc.id(), |app, p| p.move_page_before(app, pages[1], None));
    assert_eq!(app[pc].pages(&app), [pages[0], pages[2], pages[1]]);
    // The hint is drawn: a frame and a bar.
    use ccl::controls::PaintInfo;
    use ccl::graphics::RecordingCanvas;
    let info = PaintInfo {
        color: Color::BTN_FACE,
        font: Font::default(),
        enabled: true,
        focused: false,
        client: Rect::new(0, 0, 300, 100),
    };
    let paint = |app: &App| {
        let mut c = RecordingCanvas::new();
        c.metrics = None;
        app[pc].paint_with_app(app, &mut c, &info);
        c.ops
            .iter()
            .filter(|o| o.ends_with(&Color::Rgb(0x00, 0x78, 0xD4).to_rfm()))
            .count()
    };
    assert_eq!(paint(&app), 0);
    app[pc].set_drop_hint(Some(TabDropHint {
        before: Some(pages[2]),
    }));
    assert_eq!(paint(&app), 5, "four sides and the bar");
}

#[test]
fn sheets_hear_show_and_hide() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let pc = app.create_control::<PageControl>(Some(f.id()), f.id());
    let p1 = app.create_control::<TabSheet>(Some(f.id()), pc.id());
    let p2 = app.create_control::<TabSheet>(Some(f.id()), pc.id());
    app.show_form(f);
    let log = Rc::new(RefCell::new(Vec::new()));
    for (p, name) in [(p1, "1"), (p2, "2")] {
        let (a, b) = (log.clone(), log.clone());
        app.get_mut::<TabSheet>(p)
            .unwrap()
            .on_show
            .set(move |_, _, _| a.borrow_mut().push(format!("show {name}")));
        app.get_mut::<TabSheet>(p)
            .unwrap()
            .on_hide
            .set(move |_, _, _| b.borrow_mut().push(format!("hide {name}")));
    }
    app.with_taken_as::<PageControl, _>(pc, |app, p| p.select_page(app, Some(p2.id())));
    app.sync();
    let log = log.borrow();
    assert!(
        log.contains(&"show 2".to_string()) && log.contains(&"hide 1".to_string()),
        "{log:?}"
    );
}

#[test]
fn page_and_tab_control_stream_the_strip() {
    let text = "object F: Form\n  object PageControl1: PageControl\n    TabWidth = 80\n    TabPosition = tpBottom\n    MultiLine = True\n    Style = tsFlatButtons\n    ShowTabs = False\n    HotTrack = True\n    OwnerDraw = True\n    AllowTabMoving = True\n    OnDrawTab = DrawTab\n    object TabSheet1: TabSheet\n      OnShow = Shown\n    end\n  end\n  object TabControl1: TabControl\n    TabPosition = tpRight\n    Tabs.Strings = (\n      'a'\n      'b'\n    )\n    TabIndex = 1\n  end\nend\n";
    let out = round_trip(text);
    for line in [
        "TabWidth = 80",
        "TabPosition = tpBottom",
        "MultiLine = True",
        "Style = tsFlatButtons",
        "ShowTabs = False",
        "HotTrack = True",
        "OwnerDraw = True",
        "AllowTabMoving = True",
        "OnDrawTab = DrawTab",
        "OnShow = Shown",
        "TabPosition = tpRight",
    ] {
        assert!(out.contains(line), "{line}: {out}");
    }
    let mut app = App::headless();
    let f = ccl::rfm::load(&mut app, text).unwrap().root.unwrap();
    let tc = app.find::<TabControl>(f, "TabControl1").unwrap();
    assert_eq!(app.get::<TabControl>(tc).unwrap().tab_index(), 1);
}

// ---- D3 category panels -------------------------------------------------------

#[cfg(feature = "categorypanel")]
#[test]
fn category_panels_collapse_and_the_group_restacks() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let g = app.create_control::<CategoryPanelGroup>(Some(f.id()), f.id());
    let a = app.create_control::<CategoryPanel>(Some(f.id()), g.id());
    let b = app.create_control::<CategoryPanel>(Some(f.id()), g.id());
    app.get_mut::<CategoryPanelGroup>(g)
        .unwrap()
        .set_single_expansion(true);
    app.show_form(f);
    let top_b = app.control(b.id()).unwrap().ctl().top();
    assert_eq!(
        top_b,
        app.control(a.id()).unwrap().ctl().bounds().bottom,
        "stacked"
    );
    let collapsed = Rc::new(RefCell::new(0));
    let c = collapsed.clone();
    app.get_mut::<CategoryPanel>(a)
        .unwrap()
        .on_collapse
        .set(move |_, _, _| *c.borrow_mut() += 1);
    // A click on the header (above the client area).
    click(&mut app, a.id(), 10, -5);
    app.sync();
    assert!(app.get::<CategoryPanel>(a).unwrap().collapsed());
    assert_eq!(*collapsed.borrow(), 1);
    let a_bounds = app.control(a.id()).unwrap().ctl().bounds();
    assert_eq!(
        a_bounds.height(),
        app.get::<CategoryPanel>(a).unwrap().header_height() + 1
    );
    assert_eq!(
        app.control(b.id()).unwrap().ctl().top(),
        a_bounds.bottom,
        "the next panel moved up"
    );
    // Accordion: collapsing b, then expanding a collapses b again only if expanded.
    app.with_taken_as::<CategoryPanel, _>(a, |app, p| p.expand(app));
    assert!(
        app.get::<CategoryPanel>(b).unwrap().collapsed(),
        "SingleExpansion collapses the others"
    );
    let out = ccl::rfm::write(&app, f.id());
    assert!(out.contains("Collapsed = True"), "{out}");
    let back = round_trip(&out.replace(
        "object CategoryPanelGroup
",
        "object Group1: CategoryPanelGroup
",
    ));
    let mut app = App::headless();
    let f = ccl::rfm::load(&mut app, &back).unwrap().root.unwrap();
    let panels = app
        .get::<CategoryPanelGroup>(app.find_component(f, "Group1").unwrap())
        .unwrap()
        .panels(&app);
    app.with_taken_as::<CategoryPanel, _>(panels[1], |app, p| p.expand(app));
    assert_eq!(
        app.control(panels[1]).unwrap().ctl().height(),
        200,
        "the expanded height came through the stream"
    );
}

#[cfg(all(feature = "categorypanel", feature = "captionpanel"))]
#[test]
fn roll_out_loads_as_a_category_panel() {
    let mut app = App::headless();
    let f = ccl::rfm::load(&mut app, "object F: Form\n  object RollOut1: TRollOut\n    Collapsed = True\n  end\n  object GroupHeader1: GroupHeader\n    Caption = 'Section'\n  end\nend\n").unwrap().root.unwrap();
    let r = app.find::<CategoryPanel>(f, "RollOut1").unwrap();
    assert!(app.get::<CategoryPanel>(r).unwrap().collapsed());
    assert!(app.find::<DividerBevel>(f, "GroupHeader1").is_some());
}

// ---- D4 tab bar / tab set -------------------------------------------------------

#[cfg(feature = "tabbar")]
#[test]
fn tab_bar_closes_and_moves_tabs() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let tb = app.create_control::<TabBar>(Some(f.id()), f.id());
    {
        let t = app.get_mut::<TabBar>(tb).unwrap();
        for s in ["One", "Two", "Three"] {
            t.add_tab(s);
        }
        t.set_tab_index(2);
    }
    app.show_form(f);
    let log = Rc::new(RefCell::new(Vec::new()));
    let (l1, l2, l3) = (log.clone(), log.clone(), log.clone());
    {
        let t = app.get_mut::<TabBar>(tb).unwrap();
        t.on_tab_closing.set(move |_, _, a| {
            l1.borrow_mut().push(format!("closing {}", a.index));
            a.allow = a.index != 0;
        });
        t.on_tab_closed
            .set(move |_, _, a| l2.borrow_mut().push(format!("closed {}", a.index)));
        t.on_tab_moved.set(move |_, _, a| {
            l3.borrow_mut()
                .push(format!("moved {}->{}", a.from_index, a.to_index))
        });
    }
    app.with_taken_as::<TabBar, _>(tb, |app, t| {
        assert!(!t.close_tab(app, 0), "vetoed");
        assert!(t.close_tab(app, 2));
        t.move_tab(app, 0, 1);
    });
    let t = app.get::<TabBar>(tb).unwrap();
    assert_eq!(
        t.tabs()
            .iter()
            .map(|i| i.caption.clone())
            .collect::<Vec<_>>(),
        vec!["Two", "One"]
    );
    assert_eq!(t.tab_index(), 0, "the selection moved with its tab: Two");
    assert_eq!(
        *log.borrow(),
        vec!["closing 0", "closing 2", "closed 2", "moved 0->1"]
    );
}

#[cfg(feature = "tabbar")]
#[test]
fn tab_bar_and_tab_set_stream() {
    let out = round_trip(
        "object F: Form\n  object TabBar1: TabBar\n    Tabs = <\n      item\n        Caption = 'a.rs'\n        Modified = True\n      end\n      item\n        Caption = 'b.rs'\n      end>\n    TabIndex = 1\n    Orientation = toBottom\n    CloseButton = False\n    OnTabClosed = Closed\n  end\n  object TabSet1: TabSet\n    Tabs.Strings = (\n      'Sheet1'\n      'Sheet2'\n    )\n    TabIndex = 1\n  end\nend\n",
    );
    for line in [
        "Caption = 'a.rs'",
        "Modified = True",
        "Orientation = toBottom",
        "CloseButton = False",
        "OnTabClosed = Closed",
        "'Sheet2'",
    ] {
        assert!(out.contains(line), "{line}: {out}");
    }
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let ts = app.create_control::<TabSet>(Some(f.id()), f.id());
    app.get_mut::<TabSet>(ts)
        .unwrap()
        .set_tabs(vec!["A".into(), "B".into()]);
    app.get_mut::<TabSet>(ts)
        .unwrap()
        .on_change
        .set(|_, _, a| a.allow = a.new_index != 1);
    app.with_taken_as::<TabSet, _>(ts, |app, t| {
        assert!(!t.select_tab(app, 1), "OnChange refuses")
    });
}

// ---- D5 navigation pane ---------------------------------------------------------

#[cfg(feature = "navpane")]
#[test]
fn navigation_pane_buttons_turn_the_pages() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let np = app.create_control::<NavigationPane>(Some(f.id()), f.id());
    let pages: Vec<ComponentId> = (0..3)
        .map(|_| {
            app.create_control::<NavPanePage>(Some(f.id()), np.id())
                .id()
        })
        .collect();
    app.show_form(f);
    app.pump(1);
    let (h, bh, insets) = {
        let n = app.get::<NavigationPane>(np).unwrap();
        (
            app.control(np.id()).unwrap().ctl().height(),
            n.button_height(),
            n.client_insets(),
        )
    };
    assert_eq!(insets.bottom, 3 * bh + 1, "a large button per page");
    // The last button, in client coordinates.
    click(&mut app, np.id(), 10, h - bh / 2 - insets.top);
    assert_eq!(
        app.get::<NavigationPane>(np).unwrap().active_page(),
        Some(pages[2])
    );
    app.get_mut::<NavigationPane>(np)
        .unwrap()
        .set_maximized_count(1);
    assert_eq!(
        app.get::<NavigationPane>(np)
            .unwrap()
            .client_insets()
            .bottom,
        2 * bh + 1,
        "the rest in one row of small buttons"
    );
    app.with_taken_as::<NavigationPane, _>(np, |app, n| n.toggle_collapsed(app));
    assert_eq!(app.control(np.id()).unwrap().ctl().width(), 32);
}

// ---- D6 page list + tree ------------------------------------------------------------

#[cfg(feature = "pagelist")]
#[test]
fn a_page_list_tree_turns_the_pages() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let pl = app.create_control::<PageList>(Some(f.id()), f.id());
    let mut cards = Vec::new();
    for caption in ["General", "Environment", "Environment\\Fonts"] {
        let c = app.create_control::<Card>(Some(f.id()), pl.id());
        app.get_mut::<Card>(c).unwrap().set_caption(caption);
        cards.push(c.id());
    }
    let tv = app.create_control::<PageListTreeView>(Some(f.id()), f.id());
    app.get_mut::<PageListTreeView>(tv)
        .unwrap()
        .set_page_list(Some(pl.id()));
    app.show_form(f);
    app.pump(2);
    let (tree, node) = {
        let v = app.get::<PageListTreeView>(tv).unwrap();
        (v.tree().unwrap(), v.node_of(cards[2]).unwrap())
    };
    let tree_view = app.get::<TreeView>(tree).unwrap();
    assert_eq!(
        tree_view.items().roots().len(),
        2,
        "Fonts goes under Environment"
    );
    assert_eq!(tree_view.items().get(node).unwrap().text, "Fonts");
    app.with_taken_as::<TreeView, _>(tree, |app, t| t.select(app, Some(node)));
    app.pump(1);
    assert_eq!(
        app.get::<PageList>(pl).unwrap().active_page(),
        Some(cards[2])
    );
    // Turning the page in code selects its node.
    app.with_taken_as::<PageList, _>(pl, |app, l| l.select_index(app, 0));
    app.pump(1);
    let first = app.get::<PageListTreeView>(tv).unwrap().node_of(cards[0]);
    assert_eq!(app.get::<TreeView>(tree).unwrap().selected(), first);
}

// ---- D7 wizard --------------------------------------------------------------------

#[cfg(feature = "wizard")]
#[test]
fn wizard_skips_disabled_pages_and_finishes() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let w = app.create_control::<Wizard>(Some(f.id()), f.id());
    let pages: Vec<ComponentId> = (0..3)
        .map(|_| app.create_control::<WizardPage>(Some(f.id()), w.id()).id())
        .collect();
    app.control_mut(pages[1])
        .unwrap()
        .ctl_mut()
        .set_enabled(false);
    app.show_form(f);
    app.pump(1);
    let button = |app: &App, b| app.get::<Wizard>(w).unwrap().button(b).unwrap();
    let enabled = |app: &App, b| app.control(button(app, b)).unwrap().ctl().enabled();
    assert!(
        !enabled(&app, WizardButton::Back)
            && enabled(&app, WizardButton::Next)
            && !enabled(&app, WizardButton::Finish)
    );
    let finished = Rc::new(RefCell::new(0));
    let fin = finished.clone();
    app.get_mut::<Wizard>(w)
        .unwrap()
        .on_finish
        .set(move |_, _, _| *fin.borrow_mut() += 1);
    app.click(button(&app, WizardButton::Next));
    app.pump(1);
    assert_eq!(
        app.get::<Wizard>(w).unwrap().active_page(),
        Some(pages[2]),
        "the disabled page is skipped"
    );
    assert!(
        enabled(&app, WizardButton::Back)
            && !enabled(&app, WizardButton::Next)
            && enabled(&app, WizardButton::Finish)
    );
    app.click(button(&app, WizardButton::Finish));
    app.pump(1);
    assert_eq!(*finished.borrow(), 1);
    assert_eq!(app.modal_result(f.id()), Some(ModalResult::Ok));
    app.click(button(&app, WizardButton::Back));
    app.pump(1);
    assert_eq!(app.get::<Wizard>(w).unwrap().active_page(), Some(pages[0]));
    // The button bar is not streamed.
    let out = ccl::rfm::write(&app, f.id());
    assert!(
        !out.contains("ButtonPanel") && out.matches("WizardPage").count() == 3,
        "{out}"
    );
}

// ---- D9 grid panel ----------------------------------------------------------------

#[test]
fn grid_panel_control_collection_spans_cells() {
    let text = "object F: Form\n  object GridPanel1: GridPanel\n    Width = 200\n    Height = 100\n    ControlCollection = <\n      item\n        Control = Button1\n        Column = 0\n        Row = 0\n        ColumnSpan = 2\n      end\n      item\n        Control = Button2\n        Column = 1\n        Row = 1\n      end>\n    object Button1: Button\n      Anchors = [akLeft, akRight]\n    end\n    object Button2: Button\n    end\n    object Button3: Button\n    end\n  end\nend\n";
    let out = round_trip(text);
    assert!(
        out.contains("Control = Button1") && out.contains("ColumnSpan = 2"),
        "{out}"
    );
    let mut app = App::headless();
    let f = ccl::rfm::load(&mut app, text).unwrap().root.unwrap();
    app.show_form(f);
    app.pump(1);
    let b = |n: &str| {
        app.control(app.find_component(f, n).unwrap())
            .unwrap()
            .ctl()
            .bounds()
    };
    let (b1, b2, b3) = (b("Button1"), b("Button2"), b("Button3"));
    assert!(
        b1.width() > 150,
        "Button1 spans both columns, stretched: {b1:?}"
    );
    assert!(
        b2.left >= 95 && b2.top >= 45,
        "Button2 in cell (1, 1): {b2:?}"
    );
    assert!(
        b3.left < 95 && b3.top >= 45,
        "Button3 in the free cell (0, 1): {b3:?}"
    );
}

// ---- D10 split view -----------------------------------------------------------------

#[cfg(feature = "splitview")]
#[test]
fn split_view_opens_and_closes() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let sv = app.create_control::<SplitView>(Some(f.id()), f.id());
    {
        let s = app.get_mut::<SplitView>(sv).unwrap();
        s.set_use_animation(false);
        s.set_close_style(ccl::splitview::SplitViewCloseStyle::Compact);
    }
    app.show_form(f);
    let log = Rc::new(RefCell::new(Vec::new()));
    let (a, b) = (log.clone(), log.clone());
    app.get_mut::<SplitView>(sv)
        .unwrap()
        .on_closed
        .set(move |_, _, _| a.borrow_mut().push("closed"));
    app.get_mut::<SplitView>(sv)
        .unwrap()
        .on_opening
        .set(move |_, _, args| {
            b.borrow_mut().push("opening");
            args.allow = false;
        });
    app.with_taken_as::<SplitView, _>(sv, |app, s| s.close(app));
    assert_eq!(app.control(sv.id()).unwrap().ctl().width(), 50, "compact");
    assert!(
        !app.with_taken_as::<SplitView, _>(sv, |app, s| s.open(app))
            .unwrap(),
        "refused"
    );
    assert_eq!(*log.borrow(), vec!["closed", "opening"]);
    // With animation, it slides in steps.
    app.get_mut::<SplitView>(sv).unwrap().on_opening.clear();
    app.get_mut::<SplitView>(sv)
        .unwrap()
        .set_use_animation(true);
    app.with_taken_as::<SplitView, _>(sv, |app, s| s.open(app));
    assert!(app.get::<SplitView>(sv).unwrap().animating());
    for _ in 0..20 {
        app.with_taken_as::<SplitView, _>(sv, |app, s| s.step(app));
    }
    assert!(!app.get::<SplitView>(sv).unwrap().animating());
    assert_eq!(app.control(sv.id()).unwrap().ctl().width(), 200);
}

// ---- D11 caption panel ---------------------------------------------------------------

#[cfg(feature = "captionpanel")]
#[test]
fn caption_panel_close_button_hides_it() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let cp = app.create_control::<CaptionPanel>(Some(f.id()), f.id());
    app.show_form(f);
    app.with_taken_as::<CaptionPanel, _>(cp, |app, p| p.button_click(app, CaptionButton::Close));
    assert!(!app.control(cp.id()).unwrap().ctl().visible());
    let out = round_trip(
        "object F: Form\n  object CaptionPanel1: CaptionPanel\n    CaptionPosition = dpLeft\n    Buttons = [capClose, capHelp]\n    GradientEnd = clWhite\n    AutoDrag = True\n  end\n  object DividerBevel1: DividerBevel\n    Caption = 'Options'\n    LeftIndent = 4\n  end\nend\n",
    );
    assert!(
        out.contains("CaptionPosition = dpLeft")
            && out.contains("capHelp")
            && out.contains("LeftIndent = 4"),
        "{out}"
    );
}

// ---- D12 button group / category buttons ------------------------------------------------

#[cfg(feature = "buttongroup")]
#[test]
fn button_group_clicks_and_keeps_the_group_style_selection() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let bg = app.create_control::<ButtonGroup>(Some(f.id()), f.id());
    {
        let g = app.get_mut::<ButtonGroup>(bg).unwrap();
        for s in ["Cut", "Copy", "Paste"] {
            g.items_mut().add().caption = s.into();
        }
        g.set_options(EnumSet::of(&[
            ccl::buttongroup::GrpButtonOption::GroupStyle,
            ccl::buttongroup::GrpButtonOption::ShowCaptions,
        ]));
    }
    app.show_form(f);
    let clicked = Rc::new(RefCell::new(-1));
    let c = clicked.clone();
    app.get_mut::<ButtonGroup>(bg)
        .unwrap()
        .on_button_clicked
        .set(move |_, _, a| *c.borrow_mut() = a.index);
    let r = app.get::<ButtonGroup>(bg).unwrap().button_rects()[1];
    click(&mut app, bg.id(), r.left + 2, r.top + 2);
    assert_eq!(*clicked.borrow(), 1);
    assert_eq!(app.get::<ButtonGroup>(bg).unwrap().item_index(), 1);
    let out = round_trip(
        "object F: Form\n  object CategoryButtons1: CategoryButtons\n    Categories.Strings = (\n      'Files'\n      '  Open'#1'ImageIndex=2'\n      'Edit'#1'Collapsed'\n    )\n    ButtonFlow = cbfHorizontal\n  end\nend\n",
    );
    assert!(
        out.contains("ButtonFlow = cbfHorizontal") && out.contains("Collapsed"),
        "{out}"
    );
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let cb = app.create_control::<CategoryButtons>(Some(f.id()), f.id());
    app.get_mut::<CategoryButtons>(cb)
        .unwrap()
        .set_categories(ccl::buttongroup::parse_categories(&[
            "A".into(),
            "  x".into(),
        ]));
    app.show_form(f);
    app.with_taken_as::<CategoryButtons, _>(cb, |app, c| c.toggle_category(app, 0));
    assert!(app.get::<CategoryButtons>(cb).unwrap().categories()[0].collapsed);
}

// ---- D13 pair splitter / stack panel ------------------------------------------------------

#[cfg(feature = "pairsplitter")]
#[test]
fn pair_splitter_makes_and_places_its_sides() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let ps = app.create_control::<PairSplitter>(Some(f.id()), f.id());
    app.control_mut(ps.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 205, 100);
    app.get_mut::<PairSplitter>(ps).unwrap().set_position(60);
    app.show_form(f);
    app.pump(1);
    let (s0, s1) = {
        let p = app.get::<PairSplitter>(ps).unwrap();
        (p.side(0).unwrap(), p.side(1).unwrap())
    };
    assert_eq!(
        app.control(s0).unwrap().ctl().bounds(),
        Rect::new(0, 0, 60, 100)
    );
    assert_eq!(
        app.control(s1).unwrap().ctl().bounds(),
        Rect::new(65, 0, 205, 100)
    );
    // Drag the bar.
    app.dispatch(
        ps.id(),
        Message::MouseDown(MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x: 62,
            y: 5,
        }),
    );
    app.dispatch(
        ps.id(),
        Message::MouseMove(MouseMoveArgs {
            shift: ShiftState::empty(),
            x: 102,
            y: 5,
        }),
    );
    app.dispatch(
        ps.id(),
        Message::MouseUp(MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x: 102,
            y: 5,
        }),
    );
    app.sync();
    assert_eq!(app.get::<PairSplitter>(ps).unwrap().position(), 100);
    let out = ccl::rfm::write(&app, f.id());
    assert!(
        out.contains("object PairSplitterSide1: PairSplitterSide")
            && out.contains("object PairSplitterSide2: PairSplitterSide"),
        "{out}"
    );
    let out2 = round_trip(&out);
    assert_eq!(
        out2.matches("PairSplitterSide").count(),
        4,
        "loading makes no extra sides: {out2}"
    );
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let sp = app.create_control::<StackPanel>(Some(f.id()), f.id());
    let a = app.create_control::<Button>(Some(f.id()), sp.id());
    let b = app.create_control::<Button>(Some(f.id()), sp.id());
    app.show_form(f);
    let (ra, rb) = (
        app.control(a.id()).unwrap().ctl().bounds(),
        app.control(b.id()).unwrap().ctl().bounds(),
    );
    assert_eq!(rb.top, ra.bottom + 2, "stacked with the spacing");
}

// ---- D14 button panel -------------------------------------------------------------------

#[cfg(feature = "buttonpanel")]
#[test]
fn button_panel_buttons_close_a_dialog() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let bp = app.create_control::<ButtonPanel>(Some(f.id()), f.id());
    app.get_mut::<ButtonPanel>(bp)
        .unwrap()
        .set_show_buttons(EnumSet::of(&[
            PanelButton::Ok,
            PanelButton::Cancel,
            PanelButton::Help,
        ]));
    app.show_form(f);
    app.pump(1);
    let p = app.get::<ButtonPanel>(bp).unwrap();
    let (ok, cancel, help) = (
        p.button(PanelButton::Ok).unwrap(),
        p.button(PanelButton::Cancel).unwrap(),
        p.button(PanelButton::Help).unwrap(),
    );
    assert!(p.button(PanelButton::Close).is_none());
    let x = |id| app.control(id).unwrap().ctl().left();
    assert!(x(help) < x(ok) && x(help) < x(cancel), "help on the left");
    assert!(app.get::<Button>(ok).unwrap().default && app.get::<Button>(cancel).unwrap().cancel);
    app.click(cancel);
    assert_eq!(app.modal_result(f.id()), Some(ModalResult::Cancel));
    let out = ccl::rfm::write(&app, f.id());
    assert!(
        out.contains("ShowButtons = [pbOK, pbCancel, pbHelp]")
            && !out.contains(
                "object Button
"
            ),
        "{out}"
    );
}

// ---- D15 splitter ------------------------------------------------------------------------

#[test]
fn splitter_snaps_asks_and_collapses() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let left = app.create_control::<Panel>(Some(f.id()), f.id());
    app.control_mut(left.id())
        .unwrap()
        .ctl_mut()
        .set_align(Align::Left);
    app.control_mut(left.id()).unwrap().ctl_mut().set_width(100);
    let sp = app.create_control::<Splitter>(Some(f.id()), f.id());
    app.control_mut(sp.id()).unwrap().ctl_mut().set_left(150);
    app.get_mut::<Splitter>(sp).unwrap().set_auto_snap(true);
    app.show_form(f);
    let width = |app: &App| app.control(left.id()).unwrap().ctl().width();
    let drag = |app: &mut App, dx: i32| {
        app.dispatch(
            sp.id(),
            Message::MouseDown(MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::empty(),
                x: 2,
                y: 5,
            }),
        );
        app.dispatch(
            sp.id(),
            Message::MouseMove(MouseMoveArgs {
                shift: ShiftState::empty(),
                x: 2 + dx,
                y: 5,
            }),
        );
        app.dispatch(
            sp.id(),
            Message::MouseUp(MouseArgs {
                button: MouseButton::Left,
                shift: ShiftState::empty(),
                x: 2 + dx,
                y: 5,
            }),
        );
        app.sync();
    };
    app.get_mut::<Splitter>(sp)
        .unwrap()
        .on_can_resize
        .set(|_, _, a| a.accept = a.new_size != 150);
    drag(&mut app, 50);
    assert_eq!(width(&app), 100, "OnCanResize refused 150");
    drag(&mut app, -90);
    assert_eq!(width(&app), 0, "AutoSnap below half of MinSize");
    drag(&mut app, 80);
    assert_eq!(width(&app), 80);
    app.with_taken_as::<Splitter, _>(sp, |app, s| s.toggle_collapsed(app));
    app.sync();
    assert_eq!(width(&app), 0);
    app.with_taken_as::<Splitter, _>(sp, |app, s| s.toggle_collapsed(app));
    app.sync();
    assert_eq!(width(&app), 80, "the button gives the size back");
}

// ---- D16 panel / radio group ---------------------------------------------------------------

#[test]
fn panel_and_groups_stream_their_new_properties() {
    let out = round_trip(
        "object F: Form\n  object Panel1: Panel\n    ShowCaption = False\n    VerticalAlignment = taAlignTop\n    WordWrap = True\n    BevelColor = clRed\n    OnPaint = PanelPaint\n  end\n  object RadioGroup1: RadioGroup\n    Items.Strings = (\n      'a'\n      'b'\n      'c'\n    )\n    Columns = 2\n    AutoFill = False\n    ColumnLayout = clVerticalThenHorizontal\n    OnItemEnter = Entered\n  end\n  object FlowPanel1: FlowPanel\n    ControlCollection = <\n      item\n        Control = Label1\n        WrapAfter = True\n      end>\n    object Label1: Label\n    end\n  end\nend\n",
    );
    for line in [
        "ShowCaption = False",
        "VerticalAlignment = taAlignTop",
        "WordWrap = True",
        "BevelColor = clRed",
        "OnPaint = PanelPaint",
        "AutoFill = False",
        "ColumnLayout = clVerticalThenHorizontal",
        "OnItemEnter = Entered",
        "WrapAfter = True",
    ] {
        assert!(out.contains(line), "{line}: {out}");
    }
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let rg = app.create_control::<RadioGroup>(Some(f.id()), f.id());
    {
        let g = app.get_mut::<RadioGroup>(rg).unwrap();
        g.set_items(vec!["a".into(), "b".into(), "c".into()]);
        g.set_columns(2);
        g.set_column_layout(ColumnLayout::VerticalThenHorizontal);
        g.set_item_enabled(1, false);
    }
    app.show_form(f);
    app.pump(1);
    let buttons = app.get::<RadioGroup>(rg).unwrap().buttons().to_vec();
    assert!(!app.control(buttons[1]).unwrap().ctl().enabled());
    let (b0, b1) = (
        app.control(buttons[0]).unwrap().ctl().bounds(),
        app.control(buttons[1]).unwrap().ctl().bounds(),
    );
    assert!(
        b1.top > b0.top && b1.left == b0.left,
        "down the first column: {b0:?} {b1:?}"
    );
    let cg = app.create_control::<CheckGroup>(Some(f.id()), f.id());
    app.get_mut::<CheckGroup>(cg)
        .unwrap()
        .set_items(vec!["x".into()]);
    app.get_mut::<CheckGroup>(cg)
        .unwrap()
        .set_check_enabled(0, false);
    app.pump(1);
    let bx = app.get::<CheckGroup>(cg).unwrap().boxes()[0];
    assert!(!app.control(bx).unwrap().ctl().enabled());
    let _ = VerticalAlignment::Center;
}

// ---- D17 embedded form ----------------------------------------------------------------------

#[cfg(feature = "embeddedform")]
#[test]
fn a_form_embeds_in_a_panel() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let host = app.create_control::<EmbeddedFormPanel>(Some(f.id()), f.id());
    let inner = app.create_form::<Form>();
    app.show_form(f);
    EmbeddedFormPanel::embed(&mut app, host.id(), inner.id(), false);
    assert_eq!(
        app.get::<EmbeddedFormPanel>(host).unwrap().form(),
        Some(inner.id())
    );
    assert_eq!(
        app.control(inner.id()).unwrap().ctl().parent(),
        Some(host.id())
    );
    assert_eq!(
        app.control(inner.id()).unwrap().ctl().align(),
        Align::Client
    );
    EmbeddedFormPanel::release(&mut app, host.id(), true);
    assert!(!app.exists(inner.id()));
}

// ---- D8 control list ----------------------------------------------------------------------------

#[cfg(feature = "controllist")]
#[test]
fn control_list_asks_only_for_the_visible_items() {
    use ccl::controllist::ControlList;
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let cl = app.create_control::<ControlList>(Some(f.id()), f.id());
    app.control_mut(cl.id())
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 200, 202);
    let label = app.create_control::<Label>(Some(f.id()), cl.id());
    {
        let l = app.get_mut::<ControlList>(cl).unwrap();
        l.set_item_height(20);
        l.set_item_count(10_000);
    }
    let asked = Rc::new(RefCell::new(Vec::new()));
    let a = asked.clone();
    app.get_mut::<ControlList>(cl)
        .unwrap()
        .on_before_draw_item
        .set(move |app, _, args| {
            a.borrow_mut().push(args.index);
            if let Some(l) = app.get_mut::<Label>(label) {
                l.set_caption(format!("Row {}", args.index));
            }
        });
    app.show_form(f);
    app.pump(1);
    let first: Vec<i32> = asked.borrow().clone();
    assert_eq!(
        first,
        (0..10).collect::<Vec<_>>(),
        "ten rows of 20 in 200 pixels"
    );
    // The template is hidden; the rows are recorded drawings of it.
    assert!(!app.is_showing(label.id()));
    asked.borrow_mut().clear();
    app.dispatch(
        cl.id(),
        Message::Scroll(ScrollArgs {
            horizontal: false,
            code: ScrollCode::Track(9_000 * 20),
        }),
    );
    assert_eq!(asked.borrow().first(), Some(&9_000));
    assert!(asked.borrow().len() <= 11);
    let cl_ref = app.get::<ControlList>(cl).unwrap();
    assert_eq!(cl_ref.item_at_pos(5, 25), 9_001);
}
