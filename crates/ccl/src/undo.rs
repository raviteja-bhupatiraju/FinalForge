//! Undo and redo (Qt's `QUndoStack`, WPF/WinForms undo units) and
//! `EditTransaction` (`IEditableObject`) (feature `undo`).
//!
//! - [`UndoCommand`]: a command object with `redo`/`undo`, a text for the
//!   menu ("Undo Typing"), and optional merging of consecutive commands
//!   with the same [`UndoCommand::id`].
//! - [`UndoStack`] (component): [`push`] runs a command and records it;
//!   [`undo`]/[`redo`]; `UndoLimit`; a clean marker for "modified"
//!   ([`UndoStack::set_clean`], [`UndoStack::is_clean`], `OnCleanChanged`);
//!   macros ([`UndoStack::begin_macro`]/[`UndoStack::end_macro`]); and two
//!   linked actions, `UndoAction`/`RedoAction`, whose `Enabled` and caption
//!   ("&Undo Change Text") the stack keeps current and which undo/redo it
//!   when they have no `OnExecute` of their own.
//! - [`PropertyChange`]: the command for "set a published property", made
//!   by [`set_property`] through `Reflect` (consecutive changes of the same
//!   property merge, as typing does).
//! - [`EditTransaction`]: a snapshot of an object's stored published
//!   properties, for OK/Cancel dialogs: [`EditTransaction::begin`],
//!   [`EditTransaction::cancel`] (restore), [`EditTransaction::changed`].

use std::any::Any;

use crate::actnlist::Action;
use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentBase, ComponentId, Operation};
use crate::event::Event;
use crate::reflect::{PropError, PropKind, Reflect, Value};

/// Downcasting for [`UndoCommand::merge_with`].
pub trait AsAny: Any {
    fn as_any(&self) -> &dyn Any;
}

impl<T: Any> AsAny for T {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// An undoable command (`QUndoCommand`).
pub trait UndoCommand: AsAny {
    /// What the menu shows after "Undo"/"Redo" (`Typing`, `Delete`).
    fn text(&self) -> String;
    /// Does (or re-does) the command.  [`push`] calls it first.
    fn redo(&mut self, app: &mut App);
    /// Reverts the command.
    fn undo(&mut self, app: &mut App);
    /// Commands with the same `Some` id are offered to
    /// [`merge_with`](UndoCommand::merge_with).
    fn id(&self) -> Option<u32> {
        None
    }
    /// Absorbs `next` (pushed right after this one, already done) and
    /// returns `true`, or returns `false` to keep both.
    fn merge_with(&mut self, _next: &dyn UndoCommand) -> bool {
        false
    }
}

/// A command made of others (a macro, [`UndoStack::begin_macro`]): undone
/// in reverse order.
pub struct MacroCommand {
    pub text: String,
    pub children: Vec<Box<dyn UndoCommand>>,
}

impl UndoCommand for MacroCommand {
    fn text(&self) -> String {
        self.text.clone()
    }
    fn redo(&mut self, app: &mut App) {
        for c in &mut self.children {
            c.redo(app);
        }
    }
    fn undo(&mut self, app: &mut App) {
        for c in self.children.iter_mut().rev() {
            c.undo(app);
        }
    }
}

/// The id of [`PropertyChange`] commands (for merging).
pub const PROPERTY_CHANGE_ID: u32 = 0x5052_4f50;

/// Sets published property `path` of component `target` (`Text`,
/// `Font.Size`); undo puts the old value back.  Consecutive changes of
/// the same property of the same component merge.
#[derive(Clone, Debug)]
pub struct PropertyChange {
    pub target: ComponentId,
    pub path: String,
    pub old: Value,
    pub new: Value,
    /// The menu text (default `Change <path>`).
    pub text: String,
}

impl PropertyChange {
    fn apply(&self, app: &mut App, v: &Value) {
        if let Some(c) = app.get_dyn_mut(self.target) {
            let _ = c.set_path(&self.path, v.clone());
        }
    }
}

impl UndoCommand for PropertyChange {
    fn text(&self) -> String {
        self.text.clone()
    }
    fn redo(&mut self, app: &mut App) {
        self.apply(app, &self.new.clone());
    }
    fn undo(&mut self, app: &mut App) {
        self.apply(app, &self.old.clone());
    }
    fn id(&self) -> Option<u32> {
        Some(PROPERTY_CHANGE_ID)
    }
    fn merge_with(&mut self, next: &dyn UndoCommand) -> bool {
        match next.as_any().downcast_ref::<PropertyChange>() {
            Some(n) if n.target == self.target && n.path.eq_ignore_ascii_case(&self.path) => {
                self.new = n.new.clone();
                true
            }
            _ => false,
        }
    }
}

/// `OnCleanChanged`: the stack became clean (saved) or modified.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CleanChangedArgs {
    pub clean: bool,
}

struct Macro {
    text: String,
    children: Vec<Box<dyn UndoCommand>>,
}

/// A linked action as the stack found it, to put back when it is unlinked.
struct Wired {
    id: ComponentId,
    /// The caption the stack extends ("&Undo").
    base: String,
    /// Its caption before linking.
    caption: String,
    /// The stack set its `OnExecute`.
    ours: bool,
}

/// `UndoStack`: the undo history of a document or form.
pub struct UndoStack {
    pub(crate) base: ComponentBase,
    commands: Vec<Box<dyn UndoCommand>>,
    /// Commands below `index` are done; `index..` can be redone.
    index: usize,
    /// The `index` that is "saved" (`None`: unreachable).
    clean_index: Option<usize>,
    macros: Vec<Macro>,
    /// `UndoLimit`: how many commands are kept (0: no limit).
    pub(crate) undo_limit: i32,
    pub(crate) undo_action: Option<ComponentId>,
    pub(crate) redo_action: Option<ComponentId>,
    /// The next push does not merge with the top command.
    sealed: bool,
    /// Linked actions already wired.
    wired: Vec<Wired>,
    /// What the linked actions last showed.
    shown: Option<(bool, bool, u64)>,
    /// Bumped on every change of the commands or the index (so the idle
    /// check compares numbers, not the commands' texts).
    revision: u64,
    /// `OnChange`: anything was pushed, undone, redone or cleared.
    pub on_change: Event<()>,
    /// `OnCleanChanged`: [`UndoStack::is_clean`] changed.
    pub on_clean_changed: Event<CleanChangedArgs>,
}

impl std::fmt::Debug for UndoStack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "UndoStack(count={}, index={}, clean={:?})",
            self.commands.len(),
            self.index,
            self.clean_index
        )
    }
}

impl Default for UndoStack {
    fn default() -> Self {
        UndoStack {
            base: ComponentBase::default(),
            commands: Vec::new(),
            index: 0,
            clean_index: Some(0),
            macros: Vec::new(),
            undo_limit: 0,
            undo_action: None,
            redo_action: None,
            sealed: false,
            wired: Vec::new(),
            shown: None,
            revision: 0,
            on_change: Event::new(),
            on_clean_changed: Event::new(),
        }
    }
}

impl UndoStack {
    /// `UndoLimit`: how many commands are kept (0: no limit).
    pub fn undo_limit(&self) -> i32 {
        self.undo_limit
    }
    /// Sets `UndoLimit`, dropping the commands past it at once (the oldest
    /// done ones first, then the far end of the redo history).
    pub fn set_undo_limit(&mut self, v: i32) {
        if self.undo_limit != v {
            self.undo_limit = v;
            let before = self.commands.len();
            self.trim();
            if self.commands.len() != before {
                self.revision += 1;
            }
        }
    }
    crate::property! {
        /// `UndoAction`: an action the stack keeps enabled/captioned and
        /// undoes through (when it has no `OnExecute` of its own).
        undo_action, set_undo_action: Option<ComponentId>;
        /// `RedoAction`: likewise for redo.
        redo_action, set_redo_action: Option<ComponentId>;
    }
    fn link_action(&mut self, redo: bool, v: Option<ComponentId>) {
        if redo {
            self.redo_action = v;
        } else {
            self.undo_action = v;
        }
        self.shown = None;
    }
    /// `Count`: commands kept.
    pub fn count(&self) -> usize {
        self.commands.len()
    }
    /// `Index`: commands done (the next undo undoes `index - 1`).
    pub fn index(&self) -> usize {
        self.index
    }
    /// `CanUndo`.
    pub fn can_undo(&self) -> bool {
        self.index > 0 && self.macros.is_empty()
    }
    /// `CanRedo`.
    pub fn can_redo(&self) -> bool {
        self.index < self.commands.len() && self.macros.is_empty()
    }
    /// `UndoText`: the text of the command [`undo`](Self::undo) reverts.
    pub fn undo_text(&self) -> String {
        if self.index > 0 {
            self.commands[self.index - 1].text()
        } else {
            String::new()
        }
    }
    /// `RedoText`.
    pub fn redo_text(&self) -> String {
        self.commands
            .get(self.index)
            .map(|c| c.text())
            .unwrap_or_default()
    }
    /// The text of command `i`.
    pub fn text(&self, i: usize) -> Option<String> {
        self.commands.get(i).map(|c| c.text())
    }
    /// `IsClean`: the document is as it was at the last
    /// [`set_clean`](Self::set_clean) (saved).
    pub fn is_clean(&self) -> bool {
        self.clean_index == Some(self.index) && self.macros.is_empty()
    }
    /// Whether a macro is open.
    pub fn in_macro(&self) -> bool {
        !self.macros.is_empty()
    }
    /// Keeps the next push from merging into the top command (ends a run of
    /// typing at a word or when focus moves).
    pub fn seal(&mut self) {
        self.sealed = true;
    }

    fn changed(&mut self, app: &mut App, was_clean: bool) {
        self.revision += 1;
        crate::fire!(self.on_change, app, self, &mut ());
        let clean = self.is_clean();
        if clean != was_clean {
            crate::fire!(
                self.on_clean_changed,
                app,
                self,
                &mut CleanChangedArgs { clean }
            );
        }
    }

    /// `Push`: runs `cmd.redo` and records it (merging it into the top
    /// command when they agree); the redo history is dropped.
    pub fn push(&mut self, app: &mut App, mut cmd: Box<dyn UndoCommand>) {
        let was_clean = self.is_clean();
        cmd.redo(app);
        if let Some(m) = self.macros.last_mut() {
            m.children.push(cmd);
            return;
        }
        self.record(cmd);
        self.changed(app, was_clean);
    }

    fn record(&mut self, cmd: Box<dyn UndoCommand>) {
        if self.index < self.commands.len() {
            self.commands.truncate(self.index);
            if self.clean_index.is_some_and(|c| c > self.index) {
                self.clean_index = None;
            }
        }
        let sealed = std::mem::take(&mut self.sealed);
        // The saved state is the top: merging would lose it.
        if !sealed
            && self.clean_index != Some(self.index)
            && let Some(top) = self.commands.last_mut()
            && cmd.id().is_some()
            && top.id() == cmd.id()
            && top.merge_with(cmd.as_ref())
        {
            return;
        }
        self.commands.push(cmd);
        self.index += 1;
        self.trim();
    }

    /// Drops the commands past `UndoLimit`: the oldest done ones first,
    /// then the far end of the redo history.
    fn trim(&mut self) {
        let limit = self.undo_limit.max(0) as usize;
        if limit == 0 || self.commands.len() <= limit {
            return;
        }
        let drop = (self.commands.len() - limit).min(self.index);
        if drop > 0 {
            self.commands.drain(..drop);
            self.index -= drop;
            self.clean_index = self.clean_index.and_then(|c| c.checked_sub(drop));
        }
        if self.commands.len() > limit {
            self.commands.truncate(limit);
            if self.clean_index.is_some_and(|c| c > limit) {
                self.clean_index = None;
            }
        }
    }

    /// `Undo`: reverts the top done command.
    pub fn undo(&mut self, app: &mut App) -> bool {
        if !self.can_undo() {
            return false;
        }
        let was_clean = self.is_clean();
        self.index -= 1;
        self.commands[self.index].undo(app);
        self.sealed = true;
        self.changed(app, was_clean);
        true
    }

    /// `Redo`: does the next undone command again.
    pub fn redo(&mut self, app: &mut App) -> bool {
        if !self.can_redo() {
            return false;
        }
        let was_clean = self.is_clean();
        self.commands[self.index].redo(app);
        self.index += 1;
        self.sealed = true;
        self.changed(app, was_clean);
        true
    }

    /// `SetClean`: the current state is the saved one.
    pub fn set_clean(&mut self, app: &mut App) {
        let was_clean = self.is_clean();
        self.clean_index = Some(self.index);
        self.sealed = true;
        self.changed(app, was_clean);
    }

    /// `Clear`: forgets every command (the current state stays, and is
    /// clean).
    pub fn clear(&mut self, app: &mut App) {
        let was_clean = self.is_clean();
        self.commands.clear();
        self.macros.clear();
        self.index = 0;
        self.clean_index = Some(0);
        self.changed(app, was_clean);
    }

    /// `BeginMacro`: the commands pushed until [`end_macro`](Self::end_macro)
    /// become one (macros nest).
    pub fn begin_macro(&mut self, text: impl Into<String>) {
        self.macros.push(Macro {
            text: text.into(),
            children: Vec::new(),
        });
    }

    /// `EndMacro`: closes the innermost macro (an empty one is dropped).
    pub fn end_macro(&mut self, app: &mut App) {
        let Some(m) = self.macros.pop() else { return };
        if m.children.is_empty() {
            return;
        }
        let cmd: Box<dyn UndoCommand> = Box::new(MacroCommand {
            text: m.text,
            children: m.children,
        });
        if let Some(outer) = self.macros.last_mut() {
            outer.children.push(cmd);
            return;
        }
        let was_clean = self.is_clean();
        self.sealed = true;
        self.record(cmd);
        self.sealed = true;
        self.changed(app, was_clean);
    }

    /// Keeps the linked actions' `Enabled` and captions current, wires
    /// their `OnExecute` the first time, and unwires the ones unlinked.
    fn update_actions(&mut self, app: &mut App) {
        let me = self.base.id();
        let linked = [self.undo_action, self.redo_action];
        // Unlinked: its handler, caption and `Enabled` go back.
        for w in self.wired.iter().filter(|w| !linked.contains(&Some(w.id))) {
            if let Some(a) = app.get_mut::<Action>(w.id) {
                if w.ours {
                    a.on_execute.clear();
                }
                if a.caption() != w.caption {
                    a.set_caption(w.caption.clone());
                }
                a.set_enabled(true);
            }
        }
        self.wired.retain(|w| linked.contains(&Some(w.id)));
        let state = (self.can_undo(), self.can_redo(), self.revision);
        let mut force = false;
        for (id, redo) in [(self.undo_action, false), (self.redo_action, true)] {
            let Some(id) = id else { continue };
            if self.wired.iter().any(|w| w.id == id) {
                continue;
            }
            let Some(a) = app.get_mut::<Action>(id) else {
                continue;
            };
            let caption = a.caption().to_string();
            let base = if caption.is_empty() {
                if redo { "&Redo" } else { "&Undo" }.to_string()
            } else {
                caption.clone()
            };
            let ours = !a.on_execute.is_assigned();
            if ours {
                a.on_execute.set(move |app, _, _| {
                    if redo {
                        redo_stack(app, me);
                    } else {
                        undo_stack(app, me);
                    }
                });
            }
            self.wired.push(Wired {
                id,
                base,
                caption,
                ours,
            });
            force = true;
        }
        if !force && self.shown.as_ref() == Some(&state) {
            return;
        }
        let (undo_text, redo_text) = (self.undo_text(), self.redo_text());
        for (id, can, text) in [
            (self.undo_action, state.0, &undo_text),
            (self.redo_action, state.1, &redo_text),
        ] {
            let Some(id) = id else { continue };
            let base = self
                .wired
                .iter()
                .find(|w| w.id == id)
                .map(|w| w.base.clone())
                .unwrap_or_default();
            if let Some(a) = app.get_mut::<Action>(id) {
                a.set_enabled(can);
                let caption = if can && !text.is_empty() {
                    format!("{base} {text}")
                } else {
                    base
                };
                if a.caption() != caption {
                    a.set_caption(caption);
                }
            }
        }
        self.shown = Some(state);
    }
}

crate::impl_component!(UndoStack, class = "UndoStack", base = base);

impl Component for UndoStack {
    fn wants_idle(&self) -> bool {
        // Unlinked actions are unwired at idle too.
        self.undo_action.is_some() || self.redo_action.is_some() || !self.wired.is_empty()
    }
    fn idle(&mut self, app: &mut App) {
        if !self.base.is_designing() {
            self.update_actions(app);
        }
    }
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove {
            if self.undo_action == Some(component) {
                self.undo_action = None;
            }
            if self.redo_action == Some(component) {
                self.redo_action = None;
            }
            self.wired.retain(|w| w.id != component);
        }
    }
}

crate::published! {
    impl UndoStack {
        @base base;
        UndoLimit: Int (undo_limit, set_undo_limit);
        UndoAction: Ref { get(s) s.undo_action; set(s, v) s.link_action(false, v); }
        RedoAction: Ref { get(s) s.redo_action; set(s, v) s.link_action(true, v); }
        OnChange: Event (on_change);
        OnCleanChanged: Event (on_clean_changed);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<UndoStack>();
    crate::event::register_args_type::<CleanChangedArgs>("ccl::undo::CleanChangedArgs");
}

// ---- app-level helpers (the stack taken out while it runs) ------------

/// [`UndoStack::push`] on stack `stack`.
pub fn push(app: &mut App, stack: impl Into<ComponentId>, cmd: Box<dyn UndoCommand>) -> bool {
    app.with_taken_as::<UndoStack, _>(stack, |app, s| s.push(app, cmd))
        .is_some()
}

/// [`UndoStack::undo`] on stack `stack`.
pub fn undo_stack(app: &mut App, stack: impl Into<ComponentId>) -> bool {
    app.with_taken_as::<UndoStack, _>(stack, |app, s| s.undo(app))
        .unwrap_or(false)
}

/// [`UndoStack::redo`] on stack `stack`.
pub fn redo_stack(app: &mut App, stack: impl Into<ComponentId>) -> bool {
    app.with_taken_as::<UndoStack, _>(stack, |app, s| s.redo(app))
        .unwrap_or(false)
}

/// Sets property `path` of `target` to `value` as an undoable
/// [`PropertyChange`] on `stack` (the old value is read through
/// `Reflect`).  Fails, changing nothing, when `stack` is not an
/// available `UndoStack` (gone, or running: an edit made from its own
/// `OnChange` would not be recorded).
pub fn set_property(
    app: &mut App,
    stack: impl Into<ComponentId>,
    target: impl Into<ComponentId>,
    path: &str,
    value: Value,
) -> Result<(), PropError> {
    let (stack, target) = (stack.into(), target.into());
    if app.get::<UndoStack>(stack).is_none() {
        return Err(PropError::Invalid(
            "the undo stack is not available".to_string(),
        ));
    }
    let c = app
        .get_dyn_mut(target)
        .ok_or_else(|| PropError::NoSuchProperty(path.to_string()))?;
    let old = c
        .get_path(path)
        .ok_or_else(|| PropError::NoSuchProperty(path.to_string()))?;
    // Fails here (wrong type, read-only) rather than inside the stack.
    c.set_path(path, value.clone())?;
    let cmd = PropertyChange {
        target,
        path: path.to_string(),
        old,
        new: value,
        text: format!("Change {path}"),
    };
    push(app, stack, Box::new(cmd));
    Ok(())
}

// ---- EditTransaction ---------------------------------------------------

/// `IEditableObject` / `BeginEdit`..`CancelEdit`: the stored published
/// properties of an object (nested objects like `Font` included), to put
/// back when a dialog is canceled.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditTransaction {
    values: Vec<(String, Value)>,
}

fn snapshot(obj: &dyn Reflect, prefix: &str, depth: usize, out: &mut Vec<(String, Value)>) {
    for p in obj.prop_list() {
        if !p.stored {
            continue;
        }
        let path = format!("{prefix}{}", p.name);
        match p.kind {
            PropKind::Event | PropKind::Collection | PropKind::Picture => {}
            PropKind::Object => {
                if depth < 3
                    && let Some(sub) = obj.sub_object(p.name)
                {
                    snapshot(sub, &format!("{path}."), depth + 1, out);
                }
            }
            _ => {
                if let Some(v) = obj.get_prop(p.name) {
                    out.push((path, v));
                }
            }
        }
    }
}

impl EditTransaction {
    /// `BeginEdit`: remembers `obj`'s values.
    pub fn begin(obj: &dyn Reflect) -> EditTransaction {
        let mut values = Vec::new();
        snapshot(obj, "", 0, &mut values);
        EditTransaction { values }
    }
    /// [`begin`](Self::begin) on component `id`.
    pub fn begin_component(app: &App, id: impl Into<ComponentId>) -> Option<EditTransaction> {
        app.get_dyn(id.into()).map(|c| EditTransaction::begin(c))
    }
    /// The remembered values (`path`, value).
    pub fn values(&self) -> &[(String, Value)] {
        &self.values
    }
    /// The properties of `obj` that differ from the snapshot.
    pub fn changed(&self, obj: &dyn Reflect) -> Vec<String> {
        self.values
            .iter()
            .filter(|(p, v)| obj.get_path(p).as_ref() != Some(v))
            .map(|(p, _)| p.clone())
            .collect()
    }
    /// Whether anything changed.
    pub fn is_dirty(&self, obj: &dyn Reflect) -> bool {
        self.values
            .iter()
            .any(|(p, v)| obj.get_path(p).as_ref() != Some(v))
    }
    /// `CancelEdit`: puts the changed properties back.  The first error
    /// is returned after trying them all.
    pub fn cancel(&self, obj: &mut dyn Reflect) -> Result<(), PropError> {
        let mut first = Ok(());
        for (p, v) in &self.values {
            if obj.get_path(p).as_ref() != Some(v)
                && let Err(e) = obj.set_path(p, v.clone())
                && first.is_ok()
            {
                first = Err(e);
            }
        }
        first
    }
    /// [`cancel`](Self::cancel) on component `id`.
    pub fn cancel_component(
        &self,
        app: &mut App,
        id: impl Into<ComponentId>,
    ) -> Result<(), PropError> {
        match app.get_dyn_mut(id.into()) {
            Some(c) => self.cancel(c),
            None => Ok(()),
        }
    }
    /// `EndEdit`: keeps the changes (the snapshot is dropped).
    pub fn commit(self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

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
    fn lowering_the_limit_trims_at_once() {
        let mut app = App::headless();
        let stack = app.create::<UndoStack>(None);
        let list = Rc::new(RefCell::new(Vec::new()));
        for i in 1..=5 {
            push(&mut app, stack, Box::new(Append(list.clone(), i)));
        }
        undo_stack(&mut app, stack);
        assert_eq!((app[stack].count(), app[stack].index()), (5, 4));
        app[stack].set_undo_limit(3);
        // The oldest done commands go first; the redo stays.
        assert_eq!((app[stack].count(), app[stack].index()), (3, 2));
        assert_eq!(app[stack].undo_text(), "Append 4");
        assert_eq!(app[stack].redo_text(), "Append 5");
        // With nothing done left to drop, the far end of the redo goes.
        while undo_stack(&mut app, stack) {}
        app[stack].set_undo_limit(1);
        assert_eq!((app[stack].count(), app[stack].index()), (1, 0));
        assert_eq!(app[stack].redo_text(), "Append 3");
    }

    #[test]
    fn an_unlinked_action_is_unwired() {
        let mut app = App::headless();
        let stack = app.create::<UndoStack>(None);
        let ua = app.create::<Action>(None);
        let list = Rc::new(RefCell::new(Vec::new()));
        app[stack].set_undo_action(Some(ua.id()));
        app.idle();
        push(&mut app, stack, Box::new(Append(list.clone(), 1)));
        app.idle();
        assert_eq!(app[ua].caption(), "&Undo Append 1");
        assert!(app[ua].on_execute.is_assigned());

        app[stack].set_undo_action(None);
        app.idle();
        assert!(
            !app[ua].on_execute.is_assigned(),
            "the stack's handler is gone"
        );
        assert_eq!(app[ua].caption(), "");
        assert!(app[ua].enabled());
        let _ = app.with_taken_as::<Action, _>(ua, |app, a| a.execute(app));
        assert_eq!(*list.borrow(), [1], "executing it no longer undoes");
    }
}
