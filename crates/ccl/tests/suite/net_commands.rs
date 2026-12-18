//! N2: commands (`CommandAction`, relay/async/thread commands) and undo
//! (`UndoStack`, `PropertyChange`, `EditTransaction`).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ccl::commands;
use ccl::extra::ThreadComponent;
use ccl::prelude::*;
use ccl::undo::{self, EditTransaction, UndoCommand, UndoStack};

const FORM: &str = "object Form1: Form
  Caption = 'Commands'
  object Edit1: Edit
    Text = 'start'
  end
  object Save1: CommandAction
    Caption = '&Save'
    Parameter = 'doc1'
    OnExecute = Save1Execute
  end
  object UndoAct: Action
    Caption = '&Undo'
  end
  object RedoAct: Action
    Caption = '&Redo'
  end
  object Undo1: UndoStack
    UndoLimit = 10
    UndoAction = UndoAct
    RedoAction = RedoAct
  end
end
";

fn load(log: Rc<RefCell<Vec<String>>>) -> (App, ComponentId) {
    let mut app = App::headless();
    app.methods
        .register::<()>("Save1Execute", move |_, sender, _| {
            let a = sender.downcast_ref::<Action>().unwrap();
            log.borrow_mut()
                .push(format!("save {:?}", commands::parameter(a)));
        });
    let form = app.create_form::<Form>();
    let report = ccl::rfm::load_into(&mut app, form, FORM).unwrap();
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    app.show_form(form);
    (app, form.id())
}

#[test]
fn command_action_streams_and_takes_a_parameter() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let (mut app, form) = load(log.clone());
    let save = app.find::<Action>(form, "Save1").unwrap();
    assert_eq!(
        ccl::component::ComponentAccess::class_name(&app[save]),
        "CommandAction"
    );
    assert_eq!(commands::parameter(&app[save]), Value::Str("doc1".into()));
    app.idle();
    assert!(app[save].enabled(), "no target needed: stays enabled");
    assert!(
        app.with_taken_as::<Action, _>(save, |app, a| a.execute(app))
            .unwrap()
    );
    assert!(commands::execute_with(&mut app, save, "doc2"));
    assert_eq!(*log.borrow(), ["save Str(\"doc1\")", "save Str(\"doc2\")"]);

    // Round trip.
    let text = ccl::rfm::write(&app, form);
    for line in [
        "object Save1: CommandAction",
        "Parameter = 'doc2'",
        "UndoLimit = 10",
        "UndoAction = UndoAct",
        "RedoAction = RedoAct",
    ] {
        assert!(text.contains(line), "{line} in:\n{text}");
    }
    let mut app2 = App::headless();
    app2.methods.register::<()>("Save1Execute", |_, _, _| {});
    let r2 = ccl::rfm::load(&mut app2, &text).unwrap();
    assert!(r2.warnings.is_empty(), "{:?}", r2.warnings);
    assert_eq!(ccl::rfm::write(&app2, r2.root.unwrap()), text);
}

#[test]
fn relay_command_and_can_execute() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let edit = app.create_control::<Edit>(Some(form.id()), form.id());
    let hits = Rc::new(RefCell::new(Vec::new()));
    let h = hits.clone();
    let cmd = commands::relay(
        &mut app,
        Some(form.id()),
        "Go",
        move |_, p| h.borrow_mut().push(p.clone()),
        Some(Box::new(move |app: &App, _: &Value| {
            !app[edit].text().is_empty()
        })),
    );
    app.show_form(form);
    app.idle();
    assert!(!app[cmd].enabled(), "empty edit: CanExecute false");
    app[edit].set_text("x");
    app.idle();
    assert!(app[cmd].enabled());
    assert!(commands::execute_with(&mut app, cmd, "p"));
    assert_eq!(*hits.borrow(), [Value::Str("p".into())]);
    // A button linked to it executes it.
    let button = app.create_control::<Button>(Some(form.id()), form.id());
    app.set_action(button.id(), Some(cmd.id()));
    app.sync();
    app.click(button);
    assert_eq!(hits.borrow().len(), 2);

    // can_execute alone on a plain action.
    let plain = app.create::<Action>(Some(form.id()));
    commands::can_execute(&mut app, plain, |_, _| false);
    app.idle();
    assert!(!app[plain].enabled());
}

fn pump_until(app: &mut App, mut done: impl FnMut(&App) -> bool) {
    let t0 = Instant::now();
    while !done(app) && t0.elapsed() < Duration::from_secs(5) {
        app.pump(1);
        app.idle();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(done(app), "timed out");
}

#[test]
fn async_command_disables_itself_while_running() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let cmd = commands::create_command(&mut app, Some(form.id()), "Load1");
    let out = Rc::new(RefCell::new(Vec::new()));
    let o = out.clone();
    commands::bind_async(
        &mut app,
        cmd,
        move |_, p| {
            let o = o.clone();
            async move {
                let n = ccl::asyncui::run_blocking(|| {
                    std::thread::sleep(Duration::from_millis(30));
                    7
                })
                .await;
                o.borrow_mut().push(format!("{p:?} {n}"));
            }
        },
        None,
    );
    app.show_form(form);
    app.idle();
    assert!(app[cmd].enabled());
    assert!(commands::execute_with(&mut app, cmd, "a"));
    assert!(commands::is_busy(&app, cmd));
    app.idle();
    assert!(!app[cmd].enabled(), "still running");
    // A second execute while disabled does nothing.
    assert!(!commands::execute_with(&mut app, cmd, "b"));
    pump_until(&mut app, |app| app[cmd].enabled());
    assert_eq!(*out.borrow(), ["Str(\"a\") 7"]);
    assert!(!commands::is_busy(&app, cmd));
    // Disabled by its `can` only: not busy.
    let other = commands::create_command(&mut app, Some(form.id()), "Load2");
    commands::bind_async(
        &mut app,
        other,
        |_, _| async {},
        Some(Box::new(|_, _| false)),
    );
    app.idle();
    assert!(!app[other].enabled() && !commands::is_busy(&app, other));
}

#[test]
fn thread_command_disables_itself_until_the_job_ends() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let thread = app.create::<ThreadComponent>(Some(form.id()));
    let cmd = commands::create_command(&mut app, Some(form.id()), "Work1");
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let tx = std::sync::Mutex::new(tx);
    let go = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let g = go.clone();
    commands::bind_thread(
        &mut app,
        cmd,
        thread,
        move |p| {
            let tx = tx.lock().unwrap().clone();
            let g = g.clone();
            move |_ctx: &ccl::extra::thread::ThreadContext| {
                while !g.load(std::sync::atomic::Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                tx.send(format!("{p:?}")).unwrap();
                Ok(())
            }
        },
        None,
    );
    app.show_form(form);
    app.idle();
    assert!(commands::execute_with(&mut app, cmd, "job"));
    app.idle();
    assert!(!app[cmd].enabled());
    go.store(true, std::sync::atomic::Ordering::Release);
    pump_until(&mut app, |app| app[cmd].enabled());
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        "Str(\"job\")"
    );
}

/// A command of the test's own: appends to a shared list.
struct Append(Rc<RefCell<Vec<i32>>>, i32);

impl UndoCommand for Append {
    fn text(&self) -> String {
        format!("Append {}", self.1)
    }
    fn redo(&mut self, _app: &mut App) {
        self.0.borrow_mut().push(self.1);
    }
    fn undo(&mut self, _app: &mut App) {
        self.0.borrow_mut().pop();
    }
}

#[test]
fn undo_stack_property_changes_merge_and_undo() {
    let (mut app, form) = load(Rc::default());
    let edit = app.find::<Edit>(form, "Edit1").unwrap();
    let stack = app.find::<UndoStack>(form, "Undo1").unwrap();
    let (ua, ra) = (
        app.find::<Action>(form, "UndoAct").unwrap(),
        app.find::<Action>(form, "RedoAct").unwrap(),
    );
    let clean_log = Rc::new(RefCell::new(Vec::new()));
    let c = clean_log.clone();
    app[stack]
        .on_clean_changed
        .add(move |_, _, a| c.borrow_mut().push(a.clean));
    app.idle();
    assert!(!app[ua].enabled() && !app[ra].enabled());
    assert!(app[stack].is_clean());

    // Typing: three changes of Text merge into one command.
    for t in ["a", "ab", "abc"] {
        undo::set_property(&mut app, stack, edit, "Text", Value::Str(t.into())).unwrap();
    }
    assert_eq!(app[edit].text(), "abc");
    assert_eq!(app[stack].count(), 1);
    assert!(!app[stack].is_clean());
    app.idle();
    assert!(app[ua].enabled());
    assert_eq!(app[ua].caption(), "&Undo Change Text");
    assert_eq!(app[ra].caption(), "&Redo");

    // The linked action undoes.
    assert!(
        app.with_taken_as::<Action, _>(ua, |app, a| a.execute(app))
            .unwrap()
    );
    assert_eq!(app[edit].text(), "start");
    assert!(app[stack].is_clean());
    app.idle();
    assert!(!app[ua].enabled() && app[ra].enabled());
    assert_eq!(app[ra].caption(), "&Redo Change Text");
    assert!(undo::redo_stack(&mut app, stack));
    assert_eq!(app[edit].text(), "abc");

    // Saved here: the next change does not merge into the saved command.
    app.with_taken_as::<UndoStack, _>(stack, |app, s| s.set_clean(app));
    undo::set_property(&mut app, stack, edit, "Text", Value::Str("abcd".into())).unwrap();
    assert_eq!(app[stack].count(), 2);
    assert!(undo::undo_stack(&mut app, stack));
    assert!(app[stack].is_clean());
    assert_eq!(*clean_log.borrow(), [false, true, false, true, false, true]);
    // A new command drops the redo history.
    undo::set_property(&mut app, stack, edit, "Text", Value::Str("z".into())).unwrap();
    assert!(!app[stack].can_redo());
    assert!(undo::set_property(&mut app, stack, edit, "NoSuchProp", Value::Int(1)).is_err());
}

#[test]
fn undo_stack_macros_limit_and_seal() {
    let mut app = App::headless();
    let stack = app.create::<UndoStack>(None);
    let list = Rc::new(RefCell::new(Vec::new()));
    app[stack].set_undo_limit(3);
    for i in 1..=5 {
        undo::push(&mut app, stack, Box::new(Append(list.clone(), i)));
    }
    assert_eq!(*list.borrow(), [1, 2, 3, 4, 5]);
    assert_eq!(app[stack].count(), 3, "UndoLimit");
    assert_eq!(app[stack].undo_text(), "Append 5");
    while undo::undo_stack(&mut app, stack) {}
    assert_eq!(*list.borrow(), [1, 2]);
    assert!(!app[stack].is_clean(), "the clean state fell off the limit");

    app.with_taken_as::<UndoStack, _>(stack, |app, s| {
        s.clear(app);
        s.begin_macro("Paste");
        s.push(app, Box::new(Append(list.clone(), 10)));
        s.begin_macro("inner");
        s.push(app, Box::new(Append(list.clone(), 11)));
        s.end_macro(app);
        assert!(!s.can_undo(), "no undo inside a macro");
        s.end_macro(app);
    });
    assert_eq!(app[stack].count(), 1);
    assert_eq!(app[stack].undo_text(), "Paste");
    assert_eq!(*list.borrow(), [1, 2, 10, 11]);
    undo::undo_stack(&mut app, stack);
    assert_eq!(*list.borrow(), [1, 2]);
    undo::redo_stack(&mut app, stack);
    assert_eq!(*list.borrow(), [1, 2, 10, 11]);

    // Sealing stops merging.
    let form = app.create_form::<Form>();
    let edit = app.create_control::<Edit>(Some(form.id()), form.id());
    app.with_taken_as::<UndoStack, _>(stack, |app, s| s.clear(app));
    undo::set_property(&mut app, stack, edit, "Text", Value::Str("a".into())).unwrap();
    app[stack].seal();
    undo::set_property(&mut app, stack, edit, "Text", Value::Str("b".into())).unwrap();
    assert_eq!(app[stack].count(), 2);
}

#[test]
fn edit_transaction_restores_on_cancel() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let edit = app.create_control::<Edit>(Some(form.id()), form.id());
    app[edit].set_text("before");
    let tx = EditTransaction::begin_component(&app, edit).unwrap();
    assert!(!tx.values().is_empty());
    app[edit].set_text("after");
    app.get_dyn_mut(edit.id())
        .unwrap()
        .set_path("Font.Size", Value::Int(20))
        .unwrap();
    let changed = tx.changed(app.get_dyn(edit.id()).unwrap());
    assert!(changed.iter().any(|p| p == "Text"), "{changed:?}");
    assert!(changed.iter().any(|p| p == "Font.Size"), "{changed:?}");
    tx.cancel_component(&mut app, edit).unwrap();
    assert_eq!(app[edit].text(), "before");
    assert!(!tx.is_dirty(app.get_dyn(edit.id()).unwrap()));
    tx.commit();
}
