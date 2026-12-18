//! Component model: ownership, destruction, notifications, handles.

use ccl::prelude::*;

#[test]
fn create_owner_tree_and_destroy() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let panel = app.create_control::<Panel>(Some(form.id()), form.id());
    let button = app.create_control::<Button>(Some(form.id()), panel.id());
    let timer = app.create::<Timer>(Some(form.id()));
    app.sync();

    assert_eq!(app.registry.len(), 4);
    assert_eq!(
        app.registry.owned_by(form.id()),
        vec![panel.id(), button.id(), timer.id()]
    );
    assert_eq!(app.control(panel).unwrap().ctl().children(), &[button.id()]);
    assert_eq!(
        app.control(button).unwrap().ctl().parent(),
        Some(panel.id())
    );
    assert_eq!(app.main_form(), Some(form.id()));

    // Destroying the panel destroys its child control even though the form owns it.
    app.destroy(panel);
    assert!(!app.exists(panel.id()));
    assert!(!app.exists(button.id()));
    assert!(app.exists(timer.id()));
    assert_eq!(app.registry.owned_by(form.id()), vec![timer.id()]);

    // Destroying the owner destroys everything it owns; a stale handle resolves to None.
    app.destroy(form);
    assert!(app.get::<Timer>(timer).is_none());
    assert_eq!(app.registry.len(), 0);
    assert!(
        app.terminated(),
        "destroying the main form terminates the application"
    );
}

#[test]
fn generational_ids_do_not_alias() {
    let mut app = App::headless();
    let a = app.create::<Timer>(None);
    let a_id = a.id();
    app.destroy(a);
    let b = app.create::<Timer>(None);
    assert_eq!(a_id.index(), b.id().index(), "slot is reused");
    assert_ne!(a_id, b.id(), "but the generation differs");
    assert!(app.get::<Timer>(a).is_none());
    assert!(app.get::<Timer>(b).is_some());
}

#[test]
fn typed_access_and_names() {
    let mut app = App::headless();
    let form = app.create_form::<Form>();
    let b = app.create_named::<Button>(Some(form.id()), "OkButton");
    app.set_parent(b.id(), Some(form.id()));
    assert!(app.get::<Label>(b).is_none(), "wrong type yields None");
    assert_eq!(app.find_component(form.id(), "okbutton"), Some(b.id()));
    assert_eq!(app.find::<Button>(form.id(), "OkButton"), Some(b));
    assert!(app.find::<Label>(form.id(), "OkButton").is_none());
    assert_eq!(app.debug_name(b.id()), "OkButton:Button");
    assert_eq!(app.get_dyn(b.id()).unwrap().class_name(), "Button");
}

#[derive(Default)]
struct Watcher {
    base: ccl::component::ComponentBase,
    seen: Vec<(ComponentId, Operation)>,
    watched: Option<ComponentId>,
}
impl_component!(Watcher, class = "Watcher", base = base);
impl Component for Watcher {
    fn wants_insert_notification(&self) -> bool {
        true
    }
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        self.seen.push((component, op));
        if op == Operation::Remove && self.watched == Some(component) {
            self.watched = None;
        }
    }
}
published! { impl Watcher { @base base; } }

#[test]
fn notifications_clear_references() {
    let mut app = App::headless();
    let w = app.create::<Watcher>(None);
    let t = app.create::<Timer>(None);
    app.get_mut::<Watcher>(w).unwrap().watched = Some(t.id());
    assert!(
        app.get::<Watcher>(w)
            .unwrap()
            .seen
            .contains(&(t.id(), Operation::Insert))
    );
    app.destroy(t);
    let watcher = app.get::<Watcher>(w).unwrap();
    assert!(watcher.seen.contains(&(t.id(), Operation::Remove)));
    assert_eq!(
        watcher.watched, None,
        "the reference was cleared in notification()"
    );
}

#[derive(Default)]
struct Builder {
    form: FormBase,
    button: Option<Handle<Button>>,
    label: Option<Handle<Label>>,
}
impl_component!(Builder, class = "Builder", form = form);
impl Component for Builder {
    fn after_construction(&mut self, app: &mut App) {
        let me = self.form.ctl.base.id();
        let b = app.create_named::<Button>(Some(me), "Go");
        app.set_parent(b.id(), Some(me));
        let l = app.create_control::<Label>(Some(me), me);
        self.button = Some(b);
        self.label = Some(l);
    }
}
impl Control for Builder {}
impl FormControl for Builder {}
published! { impl Builder { @base form; } }

#[test]
fn children_created_in_after_construction_are_owned_and_parented() {
    let mut app = App::headless();
    let f = app.create_form::<Builder>();
    app.sync();
    let (b, l) = {
        let f = app.get::<Builder>(f).unwrap();
        (f.button.unwrap(), f.label.unwrap())
    };
    assert_eq!(app.registry.owned_by(f.id()), vec![b.id(), l.id()]);
    assert_eq!(app.control(f).unwrap().ctl().children(), &[b.id(), l.id()]);
    assert_eq!(app.control(b).unwrap().ctl().parent(), Some(f.id()));
    assert_eq!(app.find::<Button>(f.id(), "Go"), Some(b));
    assert_eq!(app.control(b).unwrap().ctl().tab_order(), 0);
    assert_eq!(app.control(l).unwrap().ctl().tab_order(), 1);
}

#[test]
fn release_during_own_event_is_deferred() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let b = app.create_control::<Button>(Some(f.id()), f.id());
    app.get_mut::<Button>(b)
        .unwrap()
        .on_click
        .set(|app, sender, _| {
            let id = sender.id();
            app.destroy(id); // while the sender is taken out: deferred
            assert!(!app.exists(id) || app.registry.is_taken(id));
        });
    app.click(b);
    assert!(!app.exists(b.id()));
    assert!(app.control(f).unwrap().ctl().children().is_empty());
}

#[test]
fn destroying_a_big_form_still_notifies_outsiders() {
    let mut app = App::headless();
    let w = app.create::<Watcher>(None);
    let f = app.create_form::<Form>();
    let labels: Vec<_> =
        std::iter::repeat_with(|| app.create_control::<Label>(Some(f.id()), f.id()))
            .take(2000)
            .collect();
    let other = app.create_form::<Form>();
    let b = app.create_control::<Button>(Some(other.id()), other.id());
    // A control outside the form that refers into it.
    {
        let c = app.control_mut(b).unwrap().ctl_mut();
        let mut side = c.anchor_side_left();
        side.control = Some(labels[7].id());
        c.set_anchor_side_left(side);
    }
    app.get_mut::<Watcher>(w).unwrap().watched = Some(labels[1999].id());
    app.get_mut::<Watcher>(w).unwrap().seen.clear();
    app.sync();

    app.destroy(f);

    assert!(!app.exists(f.id()) && labels.iter().all(|l| !app.exists(l.id())));
    assert_eq!(app.registry.len(), 3);
    let watcher = app.get::<Watcher>(w).unwrap();
    let removed: Vec<ComponentId> = watcher
        .seen
        .iter()
        .filter(|(_, op)| *op == Operation::Remove)
        .map(|(c, _)| *c)
        .collect();
    assert_eq!(removed.len(), 2001, "one Remove per destroyed component");
    assert_eq!(
        removed.last(),
        Some(&f.id()),
        "children go before their parent"
    );
    assert_eq!(watcher.watched, None);
    assert_eq!(
        app.control(b).unwrap().ctl().anchor_side_left().control,
        None
    );
}

/// Destroying a form of 2000 labels takes well under 100 ms (best of three runs).
#[test]
fn destroying_a_big_form_is_cheap() {
    let best = (0..3)
        .map(|_| {
            let mut app = App::headless();
            let f = app.create_form::<Form>();
            for _ in 0..2000 {
                app.create_control::<Label>(Some(f.id()), f.id());
            }
            app.sync();
            let t = std::time::Instant::now();
            app.destroy(f);
            t.elapsed()
        })
        .min()
        .unwrap();
    assert!(
        best < std::time::Duration::from_millis(100),
        "destroying 2000 labels took {best:?}"
    );
}

#[derive(Default)]
struct Peeker {
    base: ccl::component::ComponentBase,
    /// Whether the component was still readable during its Remove.
    alive_during_remove: Vec<bool>,
}
impl_component!(Peeker, class = "Peeker", base = base);
impl Component for Peeker {
    fn notification(&mut self, app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove {
            self.alive_during_remove
                .push(app.get_dyn(component).is_some());
        }
    }
}
published! { impl Peeker { @base base; } }

#[test]
fn removed_component_is_readable_during_notification() {
    let mut app = App::headless();
    let p = app.create::<Peeker>(None);
    let f = app.create_form::<Form>();
    app.create_control::<Button>(Some(f.id()), f.id());
    app.destroy(f);
    assert_eq!(
        app.get::<Peeker>(p).unwrap().alive_during_remove,
        vec![true, true]
    );
}

/// Counts its `name_changed` calls.
#[derive(Debug, Default)]
struct NameWatcher {
    base: ccl::component::ComponentBase,
    seen: Vec<String>,
}
ccl::impl_component!(NameWatcher, class = "NameWatcher", base = base);
ccl::published! {
    impl NameWatcher { @base base; }
}
impl Component for NameWatcher {
    fn name_changed(&mut self, _app: &mut App) {
        self.seen.push(self.base.name().to_string());
    }
}

#[test]
fn rename_checks_the_name_and_tells_the_component() {
    use ccl::component::RenameError;
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.rename(f, "Form1").unwrap();
    let w = app.create_named::<NameWatcher>(Some(f.id()), "Watcher1");
    let t = app.create_named::<Timer>(Some(f.id()), "Timer1");
    let taken = |n: &str| Err(RenameError::AlreadyExists(n.to_string()));
    let invalid = |n: &str| Err(RenameError::NotAnIdentifier(n.to_string()));
    assert_eq!(app.rename(w, "timer1"), taken("timer1"));
    assert_eq!(app.rename(w, "Form1"), taken("Form1"));
    assert_eq!(app.rename(f, "Timer1"), taken("Timer1"));
    assert_eq!(app.rename(w, "1st"), invalid("1st"));
    assert_eq!(app.rename(w, "a b"), invalid("a b"));
    assert!(app[w].seen.is_empty());
    assert_eq!(app.rename(w, "Other"), Ok(()));
    assert_eq!(app.rename(w, "Other"), Ok(()), "the name it has");
    assert_eq!(app.rename(w, "other"), Ok(()), "its own, in another case");
    assert_eq!(app[w].seen, ["Other", "other"]);
    assert_eq!(app.find_component(f.id(), "Other"), Some(w.id()));
    // Any number of components may have no name.
    assert_eq!(app.rename(t, ""), Ok(()));
    assert_eq!(app.rename(w, ""), Ok(()));
    app.destroy(t.id());
    assert_eq!(app.rename(t, "Gone"), Err(RenameError::NotAvailable));
}
