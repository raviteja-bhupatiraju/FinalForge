//! Drag and drop, file drop, context popups, hints, the screen cursor,
//! standard actions, menu merging, form window properties and async calls.
//! Application events are in app_events.rs, the clipboard in clipboard.rs.

use std::cell::RefCell;
use std::rc::Rc;

#[cfg(feature = "std-actions")]
use ccl::actnlist::Action;
use ccl::appevents::ShortCutArgs;
use ccl::controls::ContextPopupArgs;
#[cfg(feature = "std-actions")]
use ccl::controls::EditCommand;
use ccl::dragdrop::{DragMode, DragObject, DragState};
use ccl::extctrls::PaintBox;
use ccl::prelude::*;
use ccl::widgetset::{InputEvent, NoGui};

pub(super) type Log = Rc<RefCell<Vec<String>>>;

pub(super) fn log() -> Log {
    Rc::new(RefCell::new(Vec::new()))
}

/// A form 400x300 with two paint boxes: the source at (10,10) 100x100 and
/// the target at (200,10) 100x100.
fn drag_form(app: &mut App) -> (Handle<Form>, Handle<PaintBox>, Handle<PaintBox>) {
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    let src = app.create_control::<PaintBox>(Some(f.id()), f.id());
    app.control_mut(src)
        .unwrap()
        .ctl_mut()
        .set_bounds(10, 10, 100, 100);
    let dst = app.create_control::<PaintBox>(Some(f.id()), f.id());
    app.control_mut(dst)
        .unwrap()
        .ctl_mut()
        .set_bounds(200, 10, 100, 100);
    app.show_form(f);
    (f, src, dst)
}

#[test]
fn automatic_drag_respects_the_threshold_and_drops_on_an_accepting_target() {
    let mut app = App::headless();
    let (f, src, dst) = drag_form(&mut app);
    let events = log();
    app[src].set_drag_mode(DragMode::Automatic);
    let e = events.clone();
    app[src].on_start_drag.set(move |_, _, a| {
        e.borrow_mut().push("start".into());
        a.drag_object = Some(DragObject::with_data(String::from("payload")));
    });
    let e = events.clone();
    app[src].on_end_drag.set(move |_, _, a| {
        e.borrow_mut()
            .push(format!("end {:?} {},{}", a.target.is_some(), a.x, a.y))
    });
    let e = events.clone();
    app[dst].on_drag_over.set(move |_, _, a| {
        e.borrow_mut().push(format!(
            "over {:?} {},{} {}",
            a.state,
            a.x,
            a.y,
            a.data::<String>().unwrap()
        ));
        a.accept = a.x < 50;
    });
    let e = events.clone();
    app[dst].on_drag_drop.set(move |app, _, a| {
        e.borrow_mut().push(format!(
            "drop {} {},{} {}",
            app.debug_name(a.source).starts_with('?'),
            a.x,
            a.y,
            a.data::<String>().unwrap()
        ))
    });
    let moves = log();
    let m = moves.clone();
    app[src]
        .on_mouse_move
        .set(move |_, _, _| m.borrow_mut().push("move".into()));

    app.mouse_down(
        f.id(),
        MouseButton::Left,
        ShiftState::empty(),
        Point::new(20, 20),
    );
    app.mouse_move(f.id(), ShiftState::empty(), Point::new(23, 22));
    assert!(!app.dragging(), "within the threshold");
    assert_eq!(
        moves.borrow().len(),
        1,
        "a pending drag still moves the mouse normally"
    );
    app.mouse_move(f.id(), ShiftState::empty(), Point::new(40, 20));
    assert!(app.dragging());
    assert_eq!(app.drag_source(), Some(src.id()));
    assert_eq!(moves.borrow().len(), 1, "a running drag takes the moves");
    // Over the source: it does not accept (no OnDragOver), so no drop.
    assert_eq!(app.effective_screen_cursor(), Some(Cursor::NoDrop));
    // Into the target, on its accepting half.
    app.mouse_move(f.id(), ShiftState::empty(), Point::new(210, 30));
    assert_eq!(app.drag_target(), Some((dst.id(), true)));
    assert_eq!(app.effective_screen_cursor(), Some(Cursor::Drag));
    app.mouse_move(f.id(), ShiftState::empty(), Point::new(220, 30));
    // The other half does not accept.
    app.mouse_move(f.id(), ShiftState::empty(), Point::new(270, 30));
    assert_eq!(app.drag_target(), Some((dst.id(), false)));
    assert_eq!(app.effective_screen_cursor(), Some(Cursor::NoDrop));
    app.mouse_move(f.id(), ShiftState::empty(), Point::new(215, 40));
    app.mouse_up(
        f.id(),
        MouseButton::Left,
        ShiftState::empty(),
        Point::new(215, 40),
    );
    assert!(!app.dragging());
    assert_eq!(app.effective_screen_cursor(), None);
    let ev = events.borrow().clone();
    assert_eq!(
        ev,
        vec![
            "start",
            "over Enter 10,20 payload",
            "over Move 20,20 payload",
            "over Move 70,20 payload",
            "over Move 15,30 payload",
            "over Leave 15,30 payload",
            "drop true 15,30 payload",
            "end true 15,30",
        ]
    );
}

#[test]
fn escape_cancels_a_drag_and_begin_drag_works_from_mouse_down() {
    let mut app = App::headless();
    let (f, src, dst) = drag_form(&mut app);
    let events = log();
    app[src]
        .on_mouse_down
        .set(move |app, sender, _| app.begin_drag(sender.base().id(), true, -1));
    let e = events.clone();
    app[src]
        .on_start_drag
        .set(move |_, _, _| e.borrow_mut().push("start".into()));
    let e = events.clone();
    app[src]
        .on_end_drag
        .set(move |_, _, a| e.borrow_mut().push(format!("end {:?}", a.target)));
    let e = events.clone();
    app[dst]
        .on_drag_drop
        .set(move |_, _, _| e.borrow_mut().push("drop".into()));
    app[dst].on_drag_over.set(|_, _, _| {});
    app.mouse_down(
        f.id(),
        MouseButton::Left,
        ShiftState::empty(),
        Point::new(20, 20),
    );
    assert!(app.dragging(), "BeginDrag(True) starts at once");
    app.mouse_move(f.id(), ShiftState::empty(), Point::new(250, 50));
    assert_eq!(app.drag_target(), Some((dst.id(), true)));
    assert!(app.key_down(VirtualKey::ESCAPE, ShiftState::empty()));
    assert!(!app.dragging());
    assert_eq!(
        *events.borrow(),
        vec!["start".to_string(), "end None".to_string()]
    );
}

#[test]
fn drag_properties_stream() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let rfm = "object F: Form\n  object P1: PaintBox\n    DragMode = dmAutomatic\n    DragCursor = crMultiDrag\n    DragKind = dkDock\n    HelpContext = 12\n    HelpKeyword = 'paint'\n    HelpType = htKeyword\n  end\nend\n";
    let r = ccl::rfm::load_into(&mut app, f.id(), rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let p = app.find::<PaintBox>(f.id(), "P1").unwrap();
    assert_eq!(app[p].drag_mode(), DragMode::Automatic);
    assert_eq!(app[p].drag_cursor(), Cursor::MultiDrag);
    assert_eq!(DragState::Enter.to_string(), "dsDragEnter");
    let text = ccl::rfm::write(&app, f);
    for line in [
        "DragMode = dmAutomatic",
        "DragCursor = crMultiDrag",
        "DragKind = dkDock",
        "HelpContext = 12",
        "HelpKeyword = 'paint'",
        "HelpType = htKeyword",
    ] {
        assert!(text.contains(line), "{line} in {text}");
    }
}

#[test]
fn dropped_files_reach_the_form_and_the_application() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let events = log();
    let e = events.clone();
    app[f].form.on_drop_files.set(move |_, _, a| {
        e.borrow_mut()
            .push(format!("form {:?} {:?}", a.files, a.pos))
    });
    let e = events.clone();
    app.events
        .on_drop_files
        .add(move |_, a| e.borrow_mut().push(format!("app {}", a.files.len())));
    let drop = |app: &mut App| {
        app.handle_input(InputEvent::DropFiles {
            form: f.id(),
            files: vec!["a.txt".into(), "b.txt".into()],
            pos: Point::new(3, 4),
        })
    };
    drop(&mut app);
    assert_eq!(
        *events.borrow(),
        vec!["app 2".to_string()],
        "AllowDropFiles is off"
    );
    app[f].form.set_allow_drop_files(true);
    events.borrow_mut().clear();
    drop(&mut app);
    assert_eq!(
        *events.borrow(),
        vec![
            "form [\"a.txt\", \"b.txt\"] Point { x: 3, y: 4 }".to_string(),
            "app 2".to_string()
        ]
    );
}

#[test]
fn context_popup_handled_suppresses_the_popup_menu() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(300, 200);
    let menu = app.create::<PopupMenu>(Some(f.id()));
    app.get_mut::<PopupMenu>(menu).unwrap().base_mut().name = "Menu1".into();
    let b = app.create_control::<PaintBox>(Some(f.id()), f.id());
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 100, 100);
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_popup_menu(Some(menu.id()));
    app.show_form(f);
    let seen = Rc::new(RefCell::new(None::<ContextPopupArgs>));
    let s = seen.clone();
    app[b].on_context_popup.set(move |_, _, a| {
        *s.borrow_mut() = Some(a.clone());
        a.handled = true;
    });
    app.widgetset_as::<NoGui>().unwrap().take_log();
    app.mouse_down(
        f.id(),
        MouseButton::Right,
        ShiftState::empty(),
        Point::new(30, 40),
    );
    app.mouse_up(
        f.id(),
        MouseButton::Right,
        ShiftState::empty(),
        Point::new(30, 40),
    );
    assert_eq!(
        seen.borrow().as_ref().map(|a| a.mouse_pos),
        Some(Point::new(30, 40))
    );
    let popups = |app: &mut App| {
        app.widgetset_as::<NoGui>()
            .unwrap()
            .take_log()
            .into_iter()
            .filter(|l| l.starts_with("popup"))
            .count()
    };
    assert_eq!(popups(&mut app), 0);
    app[b].on_context_popup.set(|_, _, _| {});
    app.mouse_down(
        f.id(),
        MouseButton::Right,
        ShiftState::empty(),
        Point::new(30, 40),
    );
    app.mouse_up(
        f.id(),
        MouseButton::Right,
        ShiftState::empty(),
        Point::new(30, 40),
    );
    assert_eq!(popups(&mut app), 1);
}

#[test]
fn a_hint_is_anchored_to_its_owner_and_never_outlives_a_press_or_an_open_list() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(300, 200);
    let c = app.create_control::<ComboBox>(Some(f.id()), f.id());
    {
        let ctl = app.control_mut(c).unwrap().ctl_mut();
        ctl.set_bounds(10, 170, 100, 22);
        ctl.set_hint("Run configuration");
        ctl.set_show_hint(true);
    }
    app.show_form(f);
    app.screen.hint_pause = std::time::Duration::ZERO;
    let at = Point::new(20, 180);
    app.mouse_move(f.id(), ShiftState::empty(), at);
    app.idle();
    assert_eq!(app.current_hint(), Some("Run configuration"));
    let a = app.hint_anchor(at);
    assert_eq!(a.owner, Some(Rect::bounds(10, 170, 100, 22)));
    assert!(a.drop_down);
    // A press handled by the native control itself dismisses the hint, and none returns on this control.
    app.handle_input(InputEvent::NativePress);
    assert_eq!(app.current_hint(), None);
    app.idle();
    assert_eq!(app.current_hint(), None);
    // While its list is open a drop-down shows no hint.
    app.mouse_move(f.id(), ShiftState::empty(), Point::new(200, 20));
    app.get_mut::<ComboBox>(c).unwrap().set_dropped_down(true);
    app.mouse_move(f.id(), ShiftState::empty(), at);
    app.idle();
    assert_eq!(app.current_hint(), None);
}

#[test]
fn short_and_long_hints() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(300, 200);
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_bounds(10, 10, 80, 25);
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_hint("Save|Saves the file");
    app.control_mut(b).unwrap().ctl_mut().set_show_hint(true);
    app.show_form(f);
    app.screen.hint_pause = std::time::Duration::ZERO;
    let hints = log();
    let h = hints.clone();
    app.events
        .on_hint
        .add(move |app, _| h.borrow_mut().push(app.hint().to_string()));
    let shown = log();
    let s = shown.clone();
    app.events.on_show_hint.add(move |_, a| {
        s.borrow_mut().push(a.hint_str.clone());
        a.hint_str.push('!');
    });
    app.mouse_move(f.id(), ShiftState::empty(), Point::new(20, 20));
    assert_eq!(app.hint(), "Saves the file");
    app.idle();
    assert_eq!(app.current_hint(), Some("Save!"));
    assert_eq!(*shown.borrow(), vec!["Save".to_string()]);
    app.mouse_move(f.id(), ShiftState::empty(), Point::new(200, 150));
    assert_eq!(app.hint(), "");
    assert_eq!(
        *hints.borrow(),
        vec!["Saves the file".to_string(), String::new()]
    );
    assert_eq!(ccl::appevents::get_short_hint("A|B"), "A");
    assert_eq!(ccl::appevents::get_long_hint("A|B"), "B");
    assert_eq!(ccl::appevents::get_long_hint("Only"), "Only");
}

#[test]
fn screen_cursor_overrides_and_restores() {
    let mut app = App::headless();
    assert_eq!(app.screen_cursor(), Cursor::Default);
    assert_eq!(app.effective_screen_cursor(), None);
    app.set_screen_cursor(Cursor::HandPoint);
    assert_eq!(app.effective_screen_cursor(), Some(Cursor::HandPoint));
    app.begin_wait_cursor();
    app.begin_wait_cursor();
    assert_eq!(app.effective_screen_cursor(), Some(Cursor::HourGlass));
    app.end_wait_cursor();
    assert_eq!(app.effective_screen_cursor(), Some(Cursor::HourGlass));
    app.end_wait_cursor();
    assert_eq!(app.effective_screen_cursor(), Some(Cursor::HandPoint));
    app.set_screen_cursor(Cursor::Default);
    assert_eq!(app.effective_screen_cursor(), None);
    let img = ccl::graphics::Image::new(16, 16);
    app.set_cursor_image(Cursor::Custom1, Some(img), Point::new(2, 3));
    assert_eq!(
        app.cursor_image(Cursor::Custom1).map(|(_, p)| p),
        Some(Point::new(2, 3))
    );
    // Monitors and fonts have fallbacks headless.
    assert_eq!(app.monitor_count(), 1);
    assert_eq!(app.monitor_from_point(Point::new(5000, 5)).index, 0);
    assert!(!app.screen_fonts().is_empty());
}

/// A control that copies its text to a log (as an edit would).
#[cfg(feature = "std-actions")]
#[derive(Debug, ccl::Component)]
#[ccl(class = "FwClip", size = (80, 20), own_component)]
pub struct FwClip {
    #[ccl(control)]
    ctl: ControlBase,
    #[ccl(property)]
    text: String,
    copied: Vec<String>,
}

#[cfg(feature = "std-actions")]
impl Component for FwClip {}
#[cfg(feature = "std-actions")]
impl Control for FwClip {
    fn can_focus(&self) -> bool {
        true
    }
    fn handles_edit_commands(&self) -> bool {
        true
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        cmd == EditCommand::Copy && !self.text.is_empty()
    }
    fn edit_command(&mut self, _app: &mut App, cmd: EditCommand) -> bool {
        cmd == EditCommand::Copy && {
            self.copied.push(self.text.clone());
            true
        }
    }
}

#[cfg(feature = "std-actions")]
#[test]
fn edit_copy_follows_the_focused_control() {
    let mut app = App::headless();
    app.classes.register::<FwClip>();
    let f = app.create_form::<Form>();
    let rfm = "object F: Form\n  object ActionList1: ActionList\n    object EditCopy1: EditCopy\n    end\n  end\n  object Clip1: FwClip\n    Text = 'abc'\n  end\n  object Clip2: FwClip\n  end\nend\n";
    let r = ccl::rfm::load_into(&mut app, f.id(), rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let copy = app.find::<Action>(f.id(), "EditCopy1").unwrap();
    assert_eq!(app[copy].caption(), "&Copy");
    assert_eq!(app[copy].shortcut().to_string(), "Ctrl+C");
    let c1 = app.find::<FwClip>(f.id(), "Clip1").unwrap();
    let c2 = app.find::<FwClip>(f.id(), "Clip2").unwrap();
    app.show_form(f);
    app.set_focus(c2.id());
    app.idle();
    assert!(!app[copy].enabled(), "nothing to copy in Clip2");
    app.set_focus(c1.id());
    app.idle();
    assert!(app[copy].enabled());
    assert!(app.execute_action(copy.id()));
    assert_eq!(app[c1].copied, vec!["abc".to_string()]);
    // The shortcut runs it too.
    app.key_down(VirtualKey(b'C' as u16), ShiftState::of(&[ShiftKey::Ctrl]));
    assert_eq!(app[c1].copied.len(), 2);
    // No edit focused: disabled.
    app.set_focus(f.id());
    app.screen.focused = None;
    app.idle();
    assert!(!app[copy].enabled());
}

#[cfg(feature = "std-actions")]
#[test]
fn standard_action_properties_stream() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let rfm = "object F: Form\n  object ActionList1: ActionList\n    State = asSuspended\n    object BrowseURL1: BrowseURL\n      URL = 'https://example.org'\n    end\n    object FileOpen1: FileOpen\n      Dialog.Filter = 'Text|*.txt'\n      Dialog.Title = 'Pick'\n      SecondaryShortCuts.Strings = (\n        'F5'\n        'Ctrl+K')\n    end\n  end\nend\n";
    let r = ccl::rfm::load_into(&mut app, f.id(), rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let open = app.find::<Action>(f.id(), "FileOpen1").unwrap();
    let ext = app[open].ext::<ccl::stdactns::FileDialogExt>().unwrap();
    assert_eq!(ext.dialog.filter, "Text|*.txt");
    assert_eq!(app[open].secondary_shortcuts().len(), 2);
    let text = ccl::rfm::write(&app, f);
    for line in [
        "URL = 'https://example.org'",
        "Dialog.Filter = 'Text|*.txt'",
        "Dialog.Title = 'Pick'",
        "State = asSuspended",
        "object FileOpen1: FileOpen",
    ] {
        assert!(text.contains(line), "{line} in {text}");
    }
    // A suspended list's actions do nothing.
    assert!(!app.execute_action(open.id()));
}

#[test]
fn mdi_child_menu_merges_by_group_index() {
    let mut app = App::headless();
    let main = app.create_form::<Form>();
    app[main].form.set_form_style(FormStyle::MDIForm);
    let mm = app.create::<MainMenu>(Some(main.id()));
    let file = app.create_menu_item(Some(main.id()), mm.id(), "&File");
    let window = app.create_menu_item(Some(main.id()), mm.id(), "&Window");
    app[window].set_group_index(9);
    app[main].form.set_menu(Some(mm.id()));
    let child = app.create::<Form>(None);
    app[child].form.set_form_style(FormStyle::MDIChild);
    let cm = app.create::<MainMenu>(Some(child.id()));
    let cfile = app.create_menu_item(Some(child.id()), cm.id(), "&File (child)");
    let edit = app.create_menu_item(Some(child.id()), cm.id(), "&Edit");
    app[edit].set_group_index(1);
    app[child].form.set_menu(Some(cm.id()));
    app.show_form(main);
    assert_eq!(app.menu_items(mm.id()), vec![file.id(), window.id()]);
    app.show_form(child);
    assert_eq!(
        app.menu_items(mm.id()),
        vec![cfile.id(), edit.id(), window.id()]
    );
    assert_eq!(
        app.menu_item_count(mm.id()),
        2,
        "Items[] are the menu's own"
    );
    app.hide_form(child);
    assert_eq!(app.menu_items(mm.id()), vec![file.id(), window.id()]);
}

#[test]
fn menu_item_methods_and_line_reduction() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let pm = app.create::<PopupMenu>(Some(f.id()));
    let sep0 = app.menu_add_separator(Some(f.id()), pm.id());
    let a = app.create_menu_item(Some(f.id()), pm.id(), "&Open");
    let s1 = app.menu_add_separator(Some(f.id()), pm.id());
    let s2 = app.menu_add_separator(Some(f.id()), pm.id());
    let b = app.create_menu_item(Some(f.id()), pm.id(), "&Close");
    let s3 = app.menu_add_separator(Some(f.id()), pm.id());
    assert_eq!(app.menu_items(pm.id()), vec![a.id(), s1.id(), b.id()]);
    app[pm].set_auto_line_reduction(ccl::menus::MenuAutoFlag::Manual);
    assert_eq!(
        app.menu_items(pm.id()),
        vec![sep0.id(), a.id(), s1.id(), s2.id(), b.id(), s3.id()]
    );
    assert_eq!(app.menu_find(pm.id(), "close"), Some(b.id()));
    assert_eq!(app.menu_index_of(pm.id(), b.id()), Some(4));
    let c = app.create_menu_item(Some(f.id()), pm.id(), "Third");
    app.menu_insert(pm.id(), 0, c.id());
    assert_eq!(app.menu_item_at(pm.id(), 0), Some(c.id()));
    app.menu_delete(pm.id(), 0);
    assert!(!app.exists(c.id()));
    assert_eq!(app.menu_item_count(pm.id()), 6);
}

#[test]
fn form_window_properties_stream() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let rfm = "object F: Form\n  BorderIcons = [biSystemMenu, biMinimize]\n  ShowInTaskBar = stAlways\n  AlphaBlend = True\n  AlphaBlendValue = 200\n  TransparentColor = True\n  TransparentColorValue = clFuchsia\n  PopupMode = pmAuto\n  ScreenSnap = True\n  SnapBuffer = 8\n  AllowDropFiles = True\n  EnterAsTab = True\n  object Box: ScrollBox\n    HorzScrollBar.Increment = 20\n    VertScrollBar.Visible = False\n  end\nend\n";
    let r = ccl::rfm::load_into(&mut app, f.id(), rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let fb = &app[f].form;
    assert!(!fb.border_icons().contains(ccl::forms::BorderIcon::Maximize));
    assert_eq!(fb.alpha_blend_value(), 200);
    let text = ccl::rfm::write(&app, f);
    for line in [
        "BorderIcons = [biSystemMenu, biMinimize]",
        "ShowInTaskBar = stAlways",
        "AlphaBlend = True",
        "AlphaBlendValue = 200",
        "TransparentColor = True",
        "PopupMode = pmAuto",
        "ScreenSnap = True",
        "SnapBuffer = 8",
        "AllowDropFiles = True",
        "EnterAsTab = True",
        "HorzScrollBar.Increment = 20",
        "VertScrollBar.Visible = False",
    ] {
        assert!(text.contains(line), "{line} in {text}");
    }
    assert!(
        !text.contains("AutoScroll"),
        "defaults are not written: {text}"
    );
}

#[test]
fn queue_async_call_runs_after_the_handler() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    let events = log();
    let e = events.clone();
    app[b].on_click.set(move |app, _, _| {
        let e2 = e.clone();
        app.queue_async_call(move |_| e2.borrow_mut().push("async".into()));
        e.borrow_mut().push("handler".into());
    });
    app.click(b);
    assert_eq!(*events.borrow(), vec!["handler".to_string()]);
    app.process_messages();
    assert_eq!(
        *events.borrow(),
        vec!["handler".to_string(), "async".to_string()]
    );
}

#[test]
fn short_cuts_go_to_the_application_then_the_form() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.show_form(f);
    let events = log();
    let e = events.clone();
    app.events.on_short_cut.add(move |_, a: &mut ShortCutArgs| {
        e.borrow_mut().push(format!("app {:?}", a.key));
        a.handled = a.key == VirtualKey::F1;
    });
    let e = events.clone();
    app[f].form.on_short_cut.set(move |_, _, a| {
        e.borrow_mut().push("form".into());
        a.handled = true;
    });
    assert!(app.key_down(VirtualKey::F1, ShiftState::empty()));
    assert!(app.key_down(VirtualKey(0x71), ShiftState::empty()));
    assert_eq!(
        *events.borrow(),
        vec![
            "app VirtualKey(112)".to_string(),
            "app VirtualKey(113)".to_string(),
            "form".to_string()
        ]
    );
}

#[test]
fn mouse_wheel_up_and_down_with_handled() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let p = app.create_control::<PaintBox>(Some(f.id()), f.id());
    let events = log();
    let e = events.clone();
    app[p].on_mouse_wheel_up.set(move |_, _, a| {
        e.borrow_mut().push("up".into());
        a.handled = true;
    });
    let e = events.clone();
    app[p]
        .on_mouse_wheel_down
        .set(move |_, _, _| e.borrow_mut().push("down".into()));
    let e = events.clone();
    app[p]
        .on_mouse_wheel
        .set(move |_, _, _| e.borrow_mut().push("wheel".into()));
    let e = events.clone();
    app[p]
        .on_mouse_wheel_horz
        .set(move |_, _, a| e.borrow_mut().push(format!("horz {}", a.delta)));
    let args = |delta| MouseWheelArgs {
        shift: ShiftState::empty(),
        delta,
        pos: Point::default(),
        handled: false,
    };
    app.dispatch(p.id(), Message::MouseWheel(args(120)));
    app.dispatch(p.id(), Message::MouseWheel(args(-120)));
    app.dispatch(p.id(), Message::MouseWheelHorz(args(120)));
    assert_eq!(
        *events.borrow(),
        vec![
            "up".to_string(),
            "down".to_string(),
            "wheel".to_string(),
            "horz 120".to_string()
        ]
    );
}

#[test]
fn z_order_screen_client_mapping_focusability_and_editing_done_event() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let a = app.create_control::<PaintBox>(Some(f.id()), f.id());
    let b = app.create_control::<PaintBox>(Some(f.id()), f.id());
    app.control_mut(b)
        .unwrap()
        .ctl_mut()
        .set_bounds(30, 40, 10, 10);
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_bounds(100, 200, 300, 300);
    app.show_form(f);
    assert_eq!(app.control(f).unwrap().ctl().children(), &[a.id(), b.id()]);
    app.bring_to_front(a);
    assert_eq!(app.control(f).unwrap().ctl().children(), &[b.id(), a.id()]);
    app.send_to_back(a);
    assert_eq!(app.control(f).unwrap().ctl().children(), &[a.id(), b.id()]);
    let s = app.client_to_screen(b.id(), Point::new(1, 2));
    assert_eq!(s, Point::new(131, 242));
    assert_eq!(app.screen_to_client(b.id(), s), Point::new(1, 2));
    assert!(!app.can_focus(b.id()));
    let fired = Rc::new(RefCell::new(false));
    let x = fired.clone();
    app[a]
        .on_editing_done
        .set(move |_, _, _| *x.borrow_mut() = true);
    app.editing_done(a.id());
    assert!(*fired.borrow());
}

#[test]
fn f1_asks_for_the_help_topic_up_the_parents() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_help_context(77);
    let e = app.create_control::<Edit>(Some(f.id()), f.id());
    app.show_form(f);
    app.set_focus(e.id());
    let asked = Rc::new(RefCell::new(None));
    let a = asked.clone();
    app.events.on_help.add(move |_, h| {
        *a.borrow_mut() = Some((h.context, h.control));
        h.handled = true;
    });
    assert!(app.key_down(VirtualKey::F1, ShiftState::empty()));
    assert_eq!(*asked.borrow(), Some((77, Some(e.id()))));
}

/// A form whose own code runs a modal dialog is out of the app (`with_taken`):
/// the window moved or maximized meanwhile used to be dropped, and the form
/// kept its old size once the dialog closed.  It is applied when the form is back.
#[test]
fn a_window_resized_while_its_form_runs_a_modal_dialog_is_applied_when_it_is_back() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 400, 300);
    app.show_form(f);
    app.with_taken(f.id(), |app, _form| {
        // The dialog's loop sees the window manager maximize the window.
        app.handle_input(InputEvent::WindowMoved {
            form: f.id(),
            bounds: Rect::bounds(0, 0, 1200, 800),
        });
        app.handle_input(InputEvent::WindowStateChanged {
            form: f.id(),
            state: WindowState::Maximized,
            restored: Rect::bounds(0, 0, 400, 300),
        });
        // Not yet: the form is out.
        assert!(app.control(f).is_none());
    });
    assert_eq!(
        app.control(f).unwrap().ctl().bounds(),
        Rect::bounds(0, 0, 1200, 800),
        "the new size is applied when the form is back"
    );
    assert_eq!(
        app.form(f).unwrap().form().window_state(),
        WindowState::Maximized
    );
    assert_eq!(
        app.form(f).unwrap().form().restored_bounds(),
        Rect::bounds(0, 0, 400, 300)
    );
    // Not taken: applied at once, as before.
    app.handle_input(InputEvent::WindowMoved {
        form: f.id(),
        bounds: Rect::bounds(10, 10, 500, 400),
    });
    assert_eq!(
        app.control(f).unwrap().ctl().bounds(),
        Rect::bounds(10, 10, 500, 400)
    );
}

#[test]
fn monitor_lookup_screen_snap_and_make_fully_visible_use_the_work_areas() {
    let mut app = App::headless();
    app.widgetset_as::<NoGui>().unwrap().work_areas = vec![
        Rect::bounds(0, 0, 1000, 700),
        Rect::bounds(1000, 0, 800, 600),
    ];
    assert_eq!(app.monitor_count(), 2);
    assert_eq!(app.monitor_from_point(Point::new(1200, 10)).index, 1);
    assert_eq!(app.desktop_rect(), Rect::bounds(0, 0, 1800, 768));
    let f = app.create_form::<Form>();
    app[f].form.set_screen_snap(true);
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_bounds(0, 0, 200, 100);
    app.show_form(f);
    app.handle_input(InputEvent::WindowMoved {
        form: f.id(),
        bounds: Rect::bounds(6, 593, 200, 100),
    });
    assert_eq!(
        app.control(f).unwrap().ctl().bounds(),
        Rect::bounds(0, 600, 200, 100)
    );
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_bounds(1700, -50, 200, 100);
    app.make_fully_visible(f.id(), None);
    assert_eq!(
        app.control(f).unwrap().ctl().bounds(),
        Rect::bounds(1600, 0, 200, 100)
    );
}
