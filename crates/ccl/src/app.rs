//! `TApplication` + `TScreen` + the glue that Delphi spreads over global
//! variables and `TComponent` methods.
//!
//! [`App`] owns the [`Registry`] of components, the [`Widgetset`], the
//! message queue, the class and method tables, and the focus/modal state.
//! Every event handler and every virtual method receives `&mut App`, so the
//! whole object graph is reachable without globals – but only one thing is
//! borrowed at a time, which is what the borrow checker needs.
//!
//! # The take-out rule
//!
//! When a message is dispatched to a component, the component is removed
//! from the registry for the duration of the call and handed to its
//! `wnd_proc` as `&mut self`; handlers receive it as `sender`.  While it is
//! out, `app.get(id)` for that id returns `None`.  Destroying a taken
//! component is deferred until it is put back.

use std::collections::{HashSet, VecDeque};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use crate::actnlist::{Action, ActionSnapshot};
use crate::component::*;
use crate::controls::{Control, Dirty, PaintInfo};
use crate::event::MethodTable;
use crate::forms::FormControl;
use crate::graphics::TextMetrics;
use crate::layout;
use crate::messages::*;
use crate::types::*;
use crate::widgetset::{InputEvent, NoGui, Widgetset};

/// A closure that can be sent from another thread to run on the UI thread
/// (`Thread.Synchronize` / `Queue`).
pub type SyncJob = Box<dyn FnOnce(&mut App) + Send>;

/// A clonable, `Send` handle for queueing work onto the UI thread.
#[derive(Clone)]
pub struct AppSender {
    tx: Sender<SyncJob>,
    /// Jobs sent and not yet taken (CCLCORE-05): `App::wait` does not sleep
    /// while one is pending.
    pending: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// Wakes the UI thread's wait, so the job runs now rather than at the
    /// next message or timeout.
    waker: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
}

impl AppSender {
    /// Queues `f` to run on the UI thread during the next message cycle.
    pub fn queue<F: FnOnce(&mut App) + Send + 'static>(&self, f: F) -> bool {
        // Counted before the send, so the consumer never subtracts a job
        // that was not added yet.
        self.pending
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let ok = self.tx.send(Box::new(f)).is_ok();
        if !ok {
            self.pending
                .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        }
        if let Some(w) = &self.waker {
            w();
        }
        ok
    }
}

/// Parent chains longer than this are treated as broken (a cycle).
pub(crate) const MAX_PARENT_DEPTH: usize = 4096;

/// A handler of an application-level event.
pub type AppHandler<A> = Box<dyn FnMut(&mut App, &mut A)>;
/// Work to run later: once a taken component is back in the registry, or a queued async call.
pub(crate) type DeferredJob = Box<dyn FnOnce(&mut App)>;

/// Handlers for application-level events (no sender component).
pub struct AppEvent<A> {
    handlers: Vec<AppHandler<A>>,
    /// Set by `set`/`clear`, so that an assignment made by a running
    /// handler is kept rather than merged with the handlers being run.
    replaced: bool,
}

impl<A> Default for AppEvent<A> {
    fn default() -> Self {
        AppEvent {
            handlers: Vec::new(),
            replaced: false,
        }
    }
}

impl<A> AppEvent<A> {
    pub fn add<F: FnMut(&mut App, &mut A) + 'static>(&mut self, f: F) {
        self.handlers.push(Box::new(f));
    }
    pub fn set<F: FnMut(&mut App, &mut A) + 'static>(&mut self, f: F) {
        self.handlers.clear();
        self.add(f);
        self.replaced = true;
    }
    pub fn clear(&mut self) {
        self.handlers.clear();
        self.replaced = true;
    }
    pub fn is_assigned(&self) -> bool {
        !self.handlers.is_empty()
    }

    /// Runs the handlers of the event `field` selects.  They are taken out
    /// while running; handlers added meanwhile are appended, while a `set`
    /// or `clear` made meanwhile replaces them.
    pub(crate) fn fire(app: &mut App, field: fn(&mut App) -> &mut AppEvent<A>, args: &mut A) {
        let ev = field(app);
        let mut handlers = std::mem::take(&mut ev.handlers);
        ev.replaced = false;
        // A panicking handler does not take the others with it.
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for h in &mut handlers {
                h(app, args);
            }
        }));
        let ev = field(app);
        if !std::mem::replace(&mut ev.replaced, false) {
            handlers.append(&mut ev.handlers);
            ev.handlers = handlers;
        }
        if let Err(p) = r {
            std::panic::resume_unwind(p);
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct IdleArgs {
    /// Set to `false` to be called again immediately (`Done := False`).
    pub done: bool,
}

#[derive(Clone, Debug)]
pub struct ExceptionArgs {
    pub message: String,
}

/// `TScreen`.
#[derive(Debug, Default)]
pub struct Screen {
    pub width: i32,
    pub height: i32,
    pub pixels_per_inch: i32,
    pub(crate) forms: Vec<ComponentId>,
    pub(crate) active_form: Option<ComponentId>,
    pub focused: Option<ComponentId>,
    pub(crate) hover: Option<ComponentId>,
    pub(crate) capture: Option<ComponentId>,
    /// Focus is moving because of a left-button press (`csLButtonDown`
    /// during `DoEnter`: an edit's `AutoSelect` then leaves the caret
    /// where the click puts it).
    pub(crate) focus_by_mouse: bool,
    /// Focus is being placed by the system (a form activating, the focused control hiding), not by the user: it
    /// does not scroll the scroll boxes around the control.
    pub(crate) focus_quiet: bool,
    /// Where the mouse was last seen: the form and its client point.
    pub(crate) mouse: Option<(ComponentId, Point)>,
    /// When the mouse came to rest over the hover control.
    pub(crate) hover_since: Option<Instant>,
    /// The hint shown now, and since when.
    pub(crate) hint: Option<(String, Instant)>,
    /// Set after a mouse press: no hint until the mouse moves on.
    pub(crate) hint_done: bool,
    /// What the hint shown (or being shown) is anchored to.
    pub(crate) hint_anchor: Option<crate::hintplace::HintAnchor>,
    /// Where the pointer was when the hint of a control whose hint depends on the place in it
    /// ([`crate::controls::Control::hint_follows_pointer`]) was last asked for.
    pub(crate) hint_origin: Option<Point>,
    /// The drag image following the mouse (`show_drag_image`).
    pub(crate) drag_image: Option<crate::graphics::Image>,
    /// `Application.HintPause` / `HintHidePause`.
    pub hint_pause: Duration,
    pub hint_hide_pause: Duration,
    // ---- package F ----
    /// `Application.HintShortPause`: the pause when a hint was shown a
    /// moment ago (moving from one control to the next).
    pub hint_short_pause: Duration,
    /// `Application.HintShortCuts`: hints name the action's shortcut.
    pub hint_short_cuts: bool,
    /// `Application.ShowHint = False` (no hints at all).
    pub hints_off: bool,
    /// `Application.HintColor` (`None`: the system's).
    pub hint_color: Option<Color>,
    /// When the last hint went away.
    pub(crate) hint_hidden_at: Option<Instant>,
    /// `Screen.Cursor` (`None`: `crDefault`, the controls' own).
    pub(crate) cursor: Option<Cursor>,
    /// `BeginWaitCursor` nesting.
    pub(crate) wait_cursor: u32,
    /// The cursor of the drag under way.
    pub(crate) drag_cursor: Option<Cursor>,
    /// The cursor last given to the widgetset.
    pub(crate) shown_cursor: Option<Cursor>,
    /// The drag under way or pending (`BeginDrag`).
    pub(crate) drag: Option<crate::dragdrop::DragSession>,
    /// `Screen.Cursors[]`: pictures of custom cursors.
    pub(crate) cursor_images: Vec<(Cursor, crate::graphics::Image, Point)>,
    /// Per top-level form: keyboard cues shown (after Tab, arrows, Alt)
    /// or hidden (after a mouse press); see [`crate::visuals`].
    pub(crate) focus_cues: Vec<(ComponentId, bool)>,
}

impl Screen {
    /// `Screen.Forms` in creation order.
    pub fn forms(&self) -> &[ComponentId] {
        &self.forms
    }
    pub fn form_count(&self) -> usize {
        self.forms.len()
    }
    pub fn active_form(&self) -> Option<ComponentId> {
        self.active_form
    }
    /// `Screen.ActiveControl`.
    pub fn active_control(&self) -> Option<ComponentId> {
        self.focused
    }
}

/// The application.
pub struct App {
    pub registry: Registry,
    pub classes: ClassRegistry,
    pub methods: MethodTable,
    pub screen: Screen,
    pub title: String,
    pub on_idle: AppEvent<IdleArgs>,
    pub on_exception: AppEvent<ExceptionArgs>,
    /// Text commands from the widgetset (`InputEvent::Command`).
    pub on_command: AppEvent<String>,
    /// The other application events (`Application.OnHint`, `OnActivate`,
    /// ..., `Screen.OnActiveFormChange`): `app.events.on_hint.add(..)`.
    pub events: crate::appevents::AppEvents,
    /// Package F's state (application hint, icon, async calls, listeners).
    pub(crate) fw: crate::appevents::Framework,
    ws: Option<Box<dyn Widgetset>>,
    /// Queued messages; `true`: from the user's input (a native click or
    /// selection), not posted by the program.
    queue: VecDeque<(ComponentId, Message, bool)>,
    /// Handling the user's input now (see [`App::in_user_input`]).
    user_input_depth: u32,
    /// Counts the user's input events (see [`App::user_input_serial`]).
    user_input_serial: u64,
    /// A number unique to this `App` in the process (tables keyed by `ComponentId` tag their rows
    /// with it: CCLCORE-12).
    #[cfg_attr(not(feature = "validation"), allow(dead_code))]
    uid: u64,
    sync_tx: Sender<SyncJob>,
    sync_rx: Receiver<SyncJob>,
    shut_down: bool,
    showing_exception: bool,
    last_exception: Option<(String, Instant)>,
    sync_carry: VecDeque<SyncJob>,
    sync_pending: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    waker: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    terminated: bool,
    main_form: Option<ComponentId>,
    /// Shown forms taken out by `with_taken`, with their bounds.
    taken_forms: Vec<(ComponentId, Rect)>,
    /// Set by `create_form` (and `rfm::load`): the form being inserted
    /// becomes the main form if there is none yet.
    pub(crate) next_form_is_main: bool,
    modal_stack: Vec<ComponentId>,
    pending_layout: Vec<ComponentId>,
    /// The members of `pending_layout` (it keeps the order).
    pending_layout_set: HashSet<ComponentId>,
    pending_destroy: Vec<ComponentId>,
    /// While a `destroy` runs: every component destroyed so far, in order.
    /// The outermost call notifies the survivors and frees them all at once.
    destroy_batch: Option<Vec<ComponentId>>,
    deferred: Vec<(ComponentId, DeferredJob)>,
    /// The clipboard of widgetsets without a system one.
    clipboard: String,
    in_sync: bool,
    paint_requested: bool,
    /// Controls with a native handle, readable while they are taken.
    with_handle: HashSet<ComponentId>,
    pub(crate) last_idle: Instant,
    /// How long the last sync that changed something took (layout,
    /// widgetset updates and painting).
    frame_cost: Duration,
    /// While a handler registered with `MethodTable::register_form` runs:
    /// its form's controls (the handles struct `ccl::form!` makes).
    /// In a cell: paint-time handlers (`register_paint_form`) set it
    /// through `&App`.
    form_view: std::cell::RefCell<Option<Box<dyn std::any::Any>>>,
    /// A chord's first stroke, waiting for the second, and the control
    /// that began it (`None`: the actions' and menus' chords).
    key_chord: Option<(ShortCut, Option<ComponentId>)>,
    /// The first stroke while the control that began a chord gets the
    /// second ([`App::key_chord_prefix`]).
    chord_completing: Option<ShortCut>,
    /// The character of a chord's second stroke, not to be typed when it
    /// comes.
    swallow_char: Option<char>,
    /// A key a control used up ([`App::consume_key`]): its release reaches no control.
    swallow_key_up: Option<VirtualKey>,
}

/// Keeps only the last of mouse moves in a row (same form, same shift
/// keys): a move that takes long to handle (a drag on a big form) does not
/// fall behind the mouse.
pub fn coalesce_mouse_moves(events: &mut Vec<InputEvent>) {
    events.dedup_by(|later, earlier| match (&*later, &*earlier) {
        (
            InputEvent::MouseMove {
                form: a, shift: sa, ..
            },
            InputEvent::MouseMove {
                form: b, shift: sb, ..
            },
        ) if a == b && sa == sb => {
            *earlier = later.clone();
            true
        }
        _ => false,
    });
}

impl App {
    /// Creates an application on the given widgetset and registers every
    /// built-in component class (any `.rfm` loads).  [`App::lean`] links
    /// only the classes a program registers.
    pub fn new(ws: Box<dyn Widgetset>) -> App {
        let mut app = App::lean(ws);
        crate::register_standard_classes(&mut app.classes);
        app
    }

    /// An application that knows only `Form`: the program registers the
    /// classes its forms use (`unit1::register_classes`, made by
    /// [`form!`](crate::form)), so only those are linked into it, as a
    /// Delphi program links only the units it uses.
    pub fn lean(mut ws: Box<dyn Widgetset>) -> App {
        let info = ws.init();
        let waker = ws.waker();
        let (tx, rx) = channel();
        let mut app = App {
            registry: Registry::new(),
            classes: ClassRegistry::new(),
            methods: MethodTable::new(),
            screen: Screen {
                width: info.width,
                height: info.height,
                pixels_per_inch: info.pixels_per_inch,
                hint_pause: Duration::from_millis(500),
                hint_hide_pause: Duration::from_millis(2500),
                hint_short_pause: Duration::from_millis(50),
                hint_short_cuts: true,
                ..Default::default()
            },
            title: String::new(),
            on_idle: AppEvent::default(),
            on_exception: AppEvent::default(),
            on_command: AppEvent::default(),
            events: Default::default(),
            fw: Default::default(),
            ws: Some(ws),
            queue: VecDeque::new(),
            user_input_depth: 0,
            user_input_serial: 0,
            uid: {
                static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            },
            sync_tx: tx,
            sync_rx: rx,
            shut_down: false,
            showing_exception: false,
            last_exception: None,
            sync_carry: VecDeque::new(),
            sync_pending: Default::default(),
            waker,
            terminated: false,
            main_form: None,
            taken_forms: Vec::new(),
            next_form_is_main: false,
            modal_stack: Vec::new(),
            pending_layout: Vec::new(),
            pending_layout_set: HashSet::new(),
            pending_destroy: Vec::new(),
            destroy_batch: None,
            deferred: Vec::new(),
            clipboard: String::new(),
            in_sync: false,
            paint_requested: false,
            with_handle: HashSet::new(),
            last_idle: Instant::now(),
            frame_cost: Duration::ZERO,
            form_view: std::cell::RefCell::new(None),
            key_chord: None,
            chord_completing: None,
            swallow_char: None,
            swallow_key_up: None,
        };
        app.classes.register::<crate::forms::Form>();
        #[cfg(any(
            feature = "validation",
            feature = "accessibility",
            feature = "per-control-styles"
        ))]
        crate::ctlext::install();
        #[cfg(feature = "validation")]
        crate::validation::install();
        #[cfg(feature = "i18n")]
        crate::i18n::install(&mut app);
        app
    }

    /// An application on the headless [`NoGui`] widgetset.
    pub fn headless() -> App {
        App::new(Box::new(NoGui::new()))
    }

    // ---- widgetset --------------------------------------------------------

    /// One character cell in logical pixels: the widgetset's own, else
    /// 8 x 24 (so a view designed in cells also lays out on a GUI).
    pub fn cell_size(&self) -> Size {
        self.widgetset().cell_size().unwrap_or(CELL_SIZE)
    }
    /// The size of `cols` x `rows` cells in logical pixels.
    pub fn cells(&self, cols: i32, rows: i32) -> Size {
        let c = self.cell_size();
        Size::new(cols * c.cx, rows * c.cy)
    }
    /// The rectangle of `cols` x `rows` cells whose top-left cell is (`col`, `row`).
    pub fn cell_rect(&self, col: i32, row: i32, cols: i32, rows: i32) -> Rect {
        let c = self.cell_size();
        let s = self.cells(cols, rows);
        Rect::bounds(col * c.cx, row * c.cy, s.cx, s.cy)
    }

    pub fn widgetset(&self) -> &dyn Widgetset {
        self.ws.as_deref().expect("widgetset is in use")
    }
    /// The monitors' work areas in logical pixels, primary first; never
    /// empty (without monitor information it is the whole screen).
    pub fn work_areas(&self) -> Vec<Rect> {
        let areas: Vec<Rect> = self
            .ws
            .as_deref()
            .map(|ws| ws.work_areas())
            .unwrap_or_default()
            .into_iter()
            .filter(|r| !r.is_empty())
            .collect();
        if areas.is_empty() {
            vec![Rect::bounds(0, 0, self.screen.width, self.screen.height)]
        } else {
            areas
        }
    }
    /// The widgetset, unless a call into it is running.
    /// The name of the widgetset in use (`tui`, `text`, `qt`, ...).
    pub fn widgetset_name(&self) -> &'static str {
        self.ws_ref().map_or("", |ws| ws.name())
    }

    pub(crate) fn ws_ref(&self) -> Option<&dyn Widgetset> {
        self.ws.as_deref()
    }
    /// The widgetset, mutable, unless a call into it is running.
    pub(crate) fn ws_opt_mut(&mut self) -> Option<&mut (dyn Widgetset + 'static)> {
        self.ws.as_deref_mut()
    }
    pub fn widgetset_mut(&mut self) -> &mut dyn Widgetset {
        self.ws.as_deref_mut().expect("widgetset is in use")
    }
    /// The concrete widgetset, if it is of type `W`.
    pub fn widgetset_as<W: Widgetset + 'static>(&mut self) -> Option<&mut W> {
        self.ws.as_deref_mut()?.as_any_mut().downcast_mut::<W>()
    }
    pub(crate) fn with_ws<R>(&mut self, f: impl FnOnce(&mut App, &mut dyn Widgetset) -> R) -> R {
        let mut ws = self.ws.take().expect("widgetset re-entered");
        // Back also after a panic: without its widgetset the application
        // could not go on.
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self, ws.as_mut())));
        self.ws = Some(ws);
        r.unwrap_or_else(|p| std::panic::resume_unwind(p))
    }
    pub fn metrics(&self) -> &dyn TextMetrics {
        // A screen reader asking for a tree while the widgetset is busy
        // (inside its message loop): the widgetset lends its metrics.
        #[cfg(feature = "accessibility")]
        if self.ws.is_none()
            && let Some(m) = crate::access::tree::lent_metrics()
        {
            return m;
        }
        self.widgetset().metrics()
    }
    /// The native window of `id` (a form's `HWND` on Windows), if the
    /// widgetset has one: for embedding native views.
    pub fn native_window(&self, id: ComponentId) -> Option<usize> {
        self.widgetset().native_window(id)
    }

    /// `Clipboard.AsText`: the system clipboard, or the application's own
    /// when the widgetset has none.
    pub fn clipboard_text(&mut self) -> String {
        match self.with_ws(|_, ws| ws.clipboard_text()) {
            Some(t) => t,
            None => self.clipboard.clone(),
        }
    }

    /// Sets `Clipboard.AsText`.
    pub fn set_clipboard_text(&mut self, text: &str) {
        self.clipboard = text.to_string();
        // New content replaces every format.
        self.fw.clipboard.clear();
        self.fw.clipboard_seq += 1;
        self.with_ws(|_, ws| ws.set_clipboard_text(text));
    }
    pub fn sender(&self) -> AppSender {
        AppSender {
            tx: self.sync_tx.clone(),
            pending: self.sync_pending.clone(),
            waker: self.waker.clone(),
        }
    }

    // ---- component access -------------------------------------------------

    pub fn get<T: Component>(&self, h: impl Into<ComponentId>) -> Option<&T> {
        self.registry.get::<T>(h)
    }
    pub fn get_mut<T: Component>(&mut self, h: impl Into<ComponentId>) -> Option<&mut T> {
        self.registry.get_mut::<T>(h)
    }
    /// Whether the component behind `h` exists now (not destroyed, not
    /// taken out while one of its own hooks runs).  `app[h]` panics when it
    /// does not.
    pub fn has<T: Component>(&self, h: crate::component::Handle<T>) -> bool {
        self.get::<T>(h).is_some()
    }
    pub fn get_dyn(&self, id: ComponentId) -> Option<&dyn Component> {
        self.registry.get_dyn(id)
    }
    pub fn get_dyn_mut(&mut self, id: ComponentId) -> Option<&mut dyn Component> {
        self.registry.get_dyn_mut(id)
    }
    pub fn control(&self, id: impl Into<ComponentId>) -> Option<&dyn Control> {
        self.registry.control(id.into())
    }
    pub fn control_mut(&mut self, id: impl Into<ComponentId>) -> Option<&mut dyn Control> {
        self.registry.control_mut(id.into())
    }
    pub fn form(&self, id: impl Into<ComponentId>) -> Option<&dyn FormControl> {
        self.registry.get_dyn(id.into())?.as_form()
    }
    pub fn form_mut(&mut self, id: impl Into<ComponentId>) -> Option<&mut dyn FormControl> {
        self.registry.get_dyn_mut(id.into())?.as_form_mut()
    }
    pub fn exists(&self, id: ComponentId) -> bool {
        self.registry.contains(id)
    }
    /// A readable name for diagnostics: `Button1:Button`.
    pub fn debug_name(&self, id: ComponentId) -> String {
        match self.registry.get_dyn(id) {
            Some(c) => format!(
                "{}:{}",
                if c.name().is_empty() { "?" } else { c.name() },
                c.class_name()
            ),
            None if self.registry.is_taken(id) => format!("<taken {id:?}>"),
            None => format!("<dead {id:?}>"),
        }
    }
    /// `FindComponent` on `owner`.
    pub fn find_component(&self, owner: ComponentId, name: &str) -> Option<ComponentId> {
        self.registry.find_component(owner, name)
    }
    /// `Component.Name := name`: an identifier no other component of the
    /// same owner (nor the owner itself) is called by, or an empty name,
    /// which any number may have.  Runs the component's
    /// [`name_changed`](Component::name_changed) when the name is another.
    /// Not possible from the component's own handler, where it is out of
    /// the registry.
    pub fn rename(
        &mut self,
        id: impl Into<ComponentId>,
        name: &str,
    ) -> Result<(), crate::component::RenameError> {
        use crate::component::{RenameError, is_valid_ident};
        let id = id.into();
        let c = self.get_dyn(id).ok_or(RenameError::NotAvailable)?;
        if c.name() == name {
            return Ok(());
        }
        if !name.is_empty() {
            if !is_valid_ident(name) {
                return Err(RenameError::NotAnIdentifier(name.to_string()));
            }
            // A component's owner and siblings, and the components it owns,
            // are all looked up by name.
            let clash = |owner: ComponentId| {
                self.get_dyn(owner)
                    .is_some_and(|o| owner != id && o.name().eq_ignore_ascii_case(name))
                    || self.find_component(owner, name).is_some_and(|x| x != id)
            };
            if clash(id) || c.owner().is_some_and(clash) {
                return Err(RenameError::AlreadyExists(name.to_string()));
            }
        }
        self.with_taken(id, |app, c| {
            c.base_mut().name = name.to_string();
            c.name_changed(app);
        });
        Ok(())
    }
    /// `Owner.FindComponent(name) as T`.
    pub fn find<T: Component>(&self, owner: ComponentId, name: &str) -> Option<Handle<T>> {
        let id = self.find_component(owner, name)?;
        self.registry.get::<T>(id).map(|_| id.typed())
    }

    // ---- creation and destruction -----------------------------------------

    /// `T.Create(Owner)`.  Runs `after_construction` and, for forms,
    /// registers the form with the screen and fires `OnCreate`.
    pub fn create<T: Component + Default>(&mut self, owner: Option<ComponentId>) -> Handle<T> {
        self.create_named::<T>(owner, "")
    }

    pub fn create_named<T: Component + Default>(
        &mut self,
        owner: Option<ComponentId>,
        name: &str,
    ) -> Handle<T> {
        let mut comp: Box<dyn Component> = Box::new(T::default());
        comp.base_mut().name = name.to_string();
        self.insert_boxed(comp, owner).typed()
    }

    /// Inserts an already constructed component (used by the streaming reader).
    pub fn insert_boxed(
        &mut self,
        comp: Box<dyn Component>,
        owner: Option<ComponentId>,
    ) -> ComponentId {
        let is_form = comp.as_form().is_some();
        let make_main = std::mem::take(&mut self.next_form_is_main);
        let id = self.registry.insert(comp, owner);
        if is_form {
            self.screen.forms.push(id);
            // Only `Application.CreateForm` picks the main form; a form
            // created with `T.Create` (a dialog, say) never becomes it, so
            // freeing it cannot end the application.
            if make_main && self.main_form.is_none() {
                self.main_form = Some(id);
            }
        }
        self.with_taken(id, |app, c| c.after_construction(app));
        if is_form {
            self.with_taken(id, |app, c| {
                if let Some(f) = c.as_form_mut() {
                    f.do_create(app);
                }
            });
        }
        self.notify_all(id, Operation::Insert);
        id
    }

    /// `T.Create(Owner)` followed by `Parent := parent`.
    pub fn create_control<T: Control + Default>(
        &mut self,
        owner: Option<ComponentId>,
        parent: ComponentId,
    ) -> Handle<T> {
        let h = self.create::<T>(owner);
        self.set_parent(h.id(), Some(parent));
        h
    }

    /// `Application.CreateForm`: the first form created becomes the main form.
    pub fn create_form<T: FormControl + Default>(&mut self) -> Handle<T> {
        self.next_form_is_main = true;
        self.create::<T>(None)
    }

    pub fn main_form(&self) -> Option<ComponentId> {
        self.main_form
    }
    pub fn set_main_form(&mut self, id: Option<ComponentId>) {
        self.main_form = id;
    }

    /// `Free`: destroys the component, the components it owns, and (for
    /// controls) its child controls, notifying everyone else.
    pub fn destroy(&mut self, id: impl Into<ComponentId>) {
        let id = id.into();
        if self.registry.is_taken(id) {
            if !self.pending_destroy.contains(&id) {
                self.pending_destroy.push(id);
            }
            return;
        }
        if !self.registry.contains(id) {
            return;
        }
        if let Some(c) = self.registry.get_dyn_mut(id) {
            if c.base().is_destroying() {
                return;
            }
            c.base_mut().state.include(ComponentStateFlag::Destroying);
        }
        // The whole subtree is one batch: `Notification(opRemove)` and the
        // reference clearing run once for all of it, not once per component
        // over every live component (which made freeing big forms O(N²)).
        let outermost = self.destroy_batch.is_none();
        if outermost {
            self.destroy_batch = Some(Vec::new());
            // A panic in a destroy hook still ends the batch (else every
            // later destroy joins a batch that is never freed).
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.destroy_in_batch(id)
            }));
            let dead = self.destroy_batch.take().unwrap_or_default();
            match r {
                Ok(()) => self.finish_destroy(dead),
                Err(p) => {
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        self.finish_destroy(dead)
                    }));
                    std::panic::resume_unwind(p);
                }
            }
            return;
        }
        self.destroy_in_batch(id);
    }

    /// [`App::destroy`] of `id` inside the batch (the outermost call ends it).
    fn destroy_in_batch(&mut self, id: ComponentId) {
        // CCLCORE-09: a panicking hook must not leave a zombie flagged
        // `Destroying`; the teardown goes on and the panic is re-raised at
        // the end (the outermost `destroy` finishes the batch first).
        let hook_panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.with_taken(id, |app, c| {
                if let Some(f) = c.as_form_mut() {
                    f.do_destroy(app);
                }
                c.before_destruction(app);
            });
        }))
        .err();
        // Child controls.
        let children: Vec<ComponentId> = self
            .control(id)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default();
        for ch in children {
            self.destroy(ch);
        }
        // Owned components.
        let owned = self.registry.owned_by(id);
        for o in owned {
            self.destroy(o);
        }
        // Detach from parent and widgetset.
        let parent = self.control(id).and_then(|c| c.ctl().parent());
        // A parent dying in the same batch keeps its child list until it
        // is freed itself (unlinking 2000 children one by one is O(N²)).
        if let Some(p) = parent.filter(|p| {
            !self
                .registry
                .get_dyn(*p)
                .is_some_and(|c| c.base().is_destroying())
        }) {
            self.set_parent(id, None);
            self.request_align(p);
        }
        if let Some(h) = self.control(id).and_then(|c| c.ctl().handle()) {
            self.dispatch(id, Message::Destroy);
            self.with_ws(|app, ws| ws.destroy_handle(app, id, h));
        }
        self.with_handle.remove(&id);
        // Screen bookkeeping.
        self.screen.forms.retain(|f| *f != id);
        if self.screen.active_form == Some(id) {
            self.screen.active_form = None;
        }
        if self.screen.focused == Some(id) {
            self.screen.focused = None;
        }
        if self.screen.hover == Some(id) {
            self.screen.hover = None;
        }
        if self.screen.capture == Some(id) {
            self.screen.capture = None;
        }
        if self.screen.drag.as_ref().is_some_and(|s| s.source == id) {
            self.screen.drag = None;
            self.show_drag_image(None);
            self.set_drag_cursor(None);
        } else if let Some(s) = self.screen.drag.as_mut().filter(|s| s.target == Some(id)) {
            s.target = None;
            s.accepted = false;
        }
        self.fw.listeners.retain(|(l, _)| *l != id);
        self.modal_stack.retain(|f| *f != id);
        if self.main_form == Some(id) {
            self.main_form = None;
            self.terminated = true;
        }
        if self.pending_layout_set.remove(&id) {
            self.pending_layout.retain(|p| *p != id);
        }
        if let Some(batch) = self.destroy_batch.as_mut() {
            batch.push(id);
        }
        if let Some(p) = hook_panic {
            std::panic::resume_unwind(p);
        }
    }

    /// The end of the outermost `destroy`: every surviving component gets
    /// `Notification(c, opRemove)` for each destroyed one (components that
    /// die in the same batch are skipped), references are cleared, and the
    /// components leave the registry.  They stay registered (flagged
    /// `Destroying`) until then, so a notification handler can still look
    /// at the component going away, as in Delphi.
    fn finish_destroy(&mut self, dead: Vec<ComponentId>) {
        let dead_set: HashSet<ComponentId> = dead.iter().copied().collect();
        for id in self.registry.ids() {
            if dead_set.contains(&id) {
                continue;
            }
            self.with_taken(id, |app, c| {
                for d in &dead {
                    c.notification(app, *d, Operation::Remove);
                }
            });
        }
        self.clear_references_to(&dead_set);
        // Owners first: a freed owner's `owned` list need not be pruned.
        for d in dead.into_iter().rev() {
            self.registry.remove(d);
        }
    }

    /// Clears `Action`, `PopupMenu`, `AnchorSide`, `Menu` and `ActiveControl`
    /// references to components being destroyed (the part of
    /// `Notification` that every control would otherwise have to repeat).
    fn clear_references_to(&mut self, dead: &HashSet<ComponentId>) {
        let is_dead = |r: Option<ComponentId>| r.is_some_and(|r| dead.contains(&r));
        for id in self.registry.ids() {
            if dead.contains(&id) {
                continue;
            }
            if let Some(c) = self.control_mut(id) {
                let b = c.ctl_mut();
                if is_dead(b.action) {
                    b.action = None;
                }
                if is_dead(b.popup_menu) {
                    b.popup_menu = None;
                }
                for side in [
                    &mut b.anchor_side_left,
                    &mut b.anchor_side_top,
                    &mut b.anchor_side_right,
                    &mut b.anchor_side_bottom,
                ] {
                    if is_dead(side.control) {
                        side.control = None;
                    }
                }
            }
            if let Some(f) = self.form_mut(id) {
                let fb = f.form_mut();
                if is_dead(fb.menu) {
                    fb.menu = None;
                    fb.ctl.mark_dirty(Dirty::CONTENT);
                }
                if is_dead(fb.active_control) {
                    fb.active_control = None;
                }
                if is_dead(fb.window_menu) {
                    fb.window_menu = None;
                }
            }
        }
    }

    /// `Release`: destroy once the current message has been handled.
    pub fn release(&mut self, id: impl Into<ComponentId>) {
        let id = id.into();
        if !self.pending_destroy.contains(&id) {
            self.pending_destroy.push(id);
        }
    }

    fn notify_all(&mut self, subject: ComponentId, op: Operation) {
        // Only the components that asked for inserts; a form's controls are
        // thousands, and visiting each on every insert was quadratic.
        let ids = match op {
            Operation::Insert => self.registry.insert_listeners(),
            Operation::Remove => self.registry.ids(),
        };
        for id in ids {
            if id == subject {
                continue;
            }
            self.with_taken(id, |app, c| c.notification(app, subject, op));
        }
    }

    // ---- exclusive calls --------------------------------------------------

    /// Takes `id` out of the registry, runs `f`, and puts it back.  Returns
    /// `None` if the component does not exist or is already taken.
    pub fn with_taken<R>(
        &mut self,
        id: ComponentId,
        f: impl FnOnce(&mut App, &mut dyn Component) -> R,
    ) -> Option<R> {
        let mut comp = self.registry.take(id)?;
        // A form keeps its place on the screen while it is out (dialogs it
        // opens center on it).
        let shown = comp
            .as_form()
            .filter(|f| f.ctl().visible())
            .map(|f| (id, f.ctl().bounds()));
        if let Some(s) = shown {
            self.taken_forms.push(s);
        }
        // A panic in `f` still puts the component back (else it is lost
        // to every later message, see `crate::fault`), then goes on.
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self, comp.as_mut())));
        if shown.is_some() {
            self.taken_forms.pop();
        }
        match r {
            Ok(r) => {
                self.put_back(id, comp);
                Some(r)
            }
            Err(p) => self.put_back_after_panic(id, comp, p),
        }
    }

    /// [`App::with_taken`] after its call panicked: back into the registry
    /// (what waited for it waits for its next return), and the panic goes
    /// on.
    #[cold]
    #[inline(never)]
    fn put_back_after_panic(
        &mut self,
        id: ComponentId,
        comp: Box<dyn Component>,
        p: Box<dyn std::any::Any + Send>,
    ) -> ! {
        self.registry.put_back(id, comp);
        std::panic::resume_unwind(p)
    }

    /// Puts `id` back after [`App::with_taken`] and runs what waited for it
    /// (deferred jobs, a destroy).  Not generic and not inlined: every
    /// `with_taken` caller shares this one copy.
    #[inline(never)]
    fn put_back(&mut self, id: ComponentId, comp: Box<dyn Component>) {
        self.registry.put_back(id, comp);
        if self.deferred.iter().any(|(d, _)| *d == id) {
            let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.deferred)
                .into_iter()
                .partition(|(d, _)| *d == id);
            self.deferred = rest;
            // A job that panics does not take the others, or the destroy,
            // with it; the first panic goes on after them.
            let mut panicked = None;
            for (_, job) in mine {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(self)));
                panicked = panicked.or(r.err());
            }
            if let Some(p) = panicked {
                self.destroy_if_pending(id);
                std::panic::resume_unwind(p);
            }
        }
        self.destroy_if_pending(id);
    }

    /// Carries out a destroy of `id` asked for while it was taken out.
    fn destroy_if_pending(&mut self, id: ComponentId) {
        if let Some(pos) = self.pending_destroy.iter().position(|d| *d == id)
            && !self.in_dispatch_of(id)
        {
            self.pending_destroy.remove(pos);
            self.destroy(id);
        }
    }

    fn in_dispatch_of(&self, id: ComponentId) -> bool {
        self.registry.is_taken(id)
    }

    /// Typed exclusive call.
    pub fn with_taken_as<T: Component, R>(
        &mut self,
        h: impl Into<ComponentId>,
        f: impl FnOnce(&mut App, &mut T) -> R,
    ) -> Option<R> {
        let id = h.into();
        self.with_taken(id, |app, c| c.downcast_mut::<T>().map(|t| f(app, t)))
            .flatten()
    }

    /// Runs [`EditCommand`](crate::controls::EditCommand) `cmd` on control
    /// `id` ([`Control::edit_command`](crate::controls::Control::edit_command)):
    /// whether it did it.
    pub fn edit_command(
        &mut self,
        id: impl Into<ComponentId>,
        cmd: crate::controls::EditCommand,
    ) -> bool {
        self.with_taken(id.into(), |app, c| {
            c.as_control_mut()
                .is_some_and(|ctl| ctl.edit_command(app, cmd))
        })
        .unwrap_or(false)
    }

    /// Whether control `id` can run `cmd` now
    /// ([`Control::edit_command_enabled`](crate::controls::Control::edit_command_enabled)).
    pub fn edit_command_enabled(
        &self,
        id: impl Into<ComponentId>,
        cmd: crate::controls::EditCommand,
    ) -> bool {
        self.control(id.into())
            .is_some_and(|c| c.edit_command_enabled(cmd))
    }

    /// `SendMessage`: dispatches synchronously to a control's `wnd_proc`.
    /// Returns the (possibly modified) message, or `None` if the target is
    /// not a live control.
    pub fn dispatch(&mut self, id: ComponentId, mut msg: Message) -> Option<Message> {
        self.with_taken(id, |app, c| {
            if let Some(ctl) = c.as_control_mut() {
                ctl.wnd_proc(app, &mut msg);
            }
        })?;
        // `DoMouseWheel`: a wheel the control did not use goes to its
        // parent (an edit in a scroll box scrolls the box).
        if let Message::MouseWheel(a) | Message::MouseWheelHorz(a) = &mut msg
            && !a.handled
            && let Some(c) = self.control(id)
            && let Some(parent) = c.ctl().parent()
        {
            let b = c.ctl().bounds();
            a.pos = Point::new(a.pos.x + b.left, a.pos.y + b.top);
            return self.dispatch(parent, msg);
        }
        Some(msg)
    }

    /// `PostMessage`: queue a message for the next `process_messages`.
    pub fn post(&mut self, id: ComponentId, msg: Message) {
        self.queue.push_back((id, msg, false));
    }

    /// Whether what runs now was set off by the user's own input (a key, a
    /// click, a menu item, a native control's click or selection), directly
    /// or through what that input's handlers run before returning; not by
    /// a timer, a background job's result or idle work.  An application
    /// can tell what the user asked for from what its own work does.
    pub fn in_user_input(&self) -> bool {
        self.user_input_depth > 0
    }

    /// A number unique to this `App` in the process.
    #[cfg_attr(not(feature = "validation"), allow(dead_code))]
    pub(crate) fn uid(&self) -> u64 {
        self.uid
    }

    /// A count of the user's input events: when it has not changed between
    /// two moments, the user did nothing in between (focus that moved
    /// meanwhile was moved by the program).
    pub fn user_input_serial(&self) -> u64 {
        self.user_input_serial
    }

    /// Runs `f` as the user's input (tests, and replaying what the user
    /// asked for): [`in_user_input`](Self::in_user_input) holds inside.
    pub fn as_user_input<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> R {
        self.user_input_serial += 1;
        self.user_input_depth += 1;
        // Back also after a panic (a recovered one would leave every later
        // timer and idle job counted as the user's input).
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)));
        self.user_input_depth = self.user_input_depth.saturating_sub(1);
        r.unwrap_or_else(|p| std::panic::resume_unwind(p))
    }

    /// Simulates a click (`Button.Click`).
    pub fn click(&mut self, id: impl Into<ComponentId>) {
        self.dispatch(id.into(), Message::Click);
        self.sync();
    }

    // ---- parent / children ------------------------------------------------

    /// Runs `job` once the (currently taken) component `id` is back in the
    /// registry; runs it immediately if it is not taken.
    pub fn defer_until_back(&mut self, id: ComponentId, job: impl FnOnce(&mut App) + 'static) {
        if self.registry.is_taken(id) {
            self.deferred.push((id, Box::new(job)));
        } else {
            job(self);
        }
    }

    /// `Control.Parent := parent`.
    pub fn set_parent(&mut self, child: ComponentId, parent: Option<ComponentId>) {
        if let Some(p) = parent
            && self.registry.is_taken(p)
        {
            self.defer_until_back(p, move |app| app.set_parent(child, Some(p)));
            return;
        }
        if self.registry.is_taken(child) {
            self.defer_until_back(child, move |app| app.set_parent(child, parent));
            return;
        }
        let old = match self.control(child) {
            Some(c) => c.ctl().parent(),
            None => return,
        };
        if old == parent {
            return;
        }
        if let Some(p) = parent {
            if p == child || self.control(p).is_none() {
                return;
            }
            // A control cannot become a child of its own descendant (the
            // VCL raises "a control cannot have itself as its parent").
            if self.is_ancestor_of(child, p) {
                return;
            }
        }
        if let Some(o) = old {
            if let Some(oc) = self.control_mut(o) {
                oc.ctl_mut().children.retain(|c| *c != child);
                oc.ctl_mut().dirty.insert(Dirty::LAYOUT | Dirty::PAINT);
            }
            self.with_taken(o, |app, c| {
                if let Some(c) = c.as_control_mut() {
                    c.child_list_changed(app, child, false);
                }
            });
        }
        // Its native windows belong to the old parent (or are top-level):
        // they are made again under the new one.
        if self
            .control(child)
            .is_some_and(|c| c.ctl().handle().is_some())
        {
            self.drop_handles(child);
        }
        if let Some(c) = self.control_mut(child) {
            c.ctl_mut().parent = parent;
            c.ctl_mut().anchor_base = None;
            c.ctl_mut().dirty.insert(Dirty::ALL);
        }
        if let Some(p) = parent {
            if let Some(pc) = self.control_mut(p) {
                pc.ctl_mut().children.push(child);
                pc.ctl_mut().dirty.insert(Dirty::LAYOUT | Dirty::PAINT);
            }
            // Assign a tab order at the end, like TWinControl.InsertControl
            // (also when re-parenting: the old order meant the old parent).
            let next = self
                .control(p)
                .map_or(0, |pc| pc.ctl().children().len() as i32 - 1);
            if let Some(c) = self.control_mut(child)
                && (c.ctl().tab_order() < 0 || old.is_some())
            {
                c.ctl_mut().tab_order = next;
                c.ctl_mut().tab_order_set = false;
            }
            self.with_taken(p, |app, c| {
                if let Some(c) = c.as_control_mut() {
                    c.child_list_changed(app, child, true);
                }
            });
        }
    }

    /// All controls below `root`, depth first in z-order.
    pub fn descendants(&self, root: ComponentId) -> Vec<ComponentId> {
        let mut out = Vec::new();
        let mut stack: Vec<ComponentId> = self
            .control(root)
            .map(|c| c.ctl().children().iter().rev().copied().collect())
            .unwrap_or_default();
        while let Some(id) = stack.pop() {
            out.push(id);
            if let Some(c) = self.control(id) {
                stack.extend(c.ctl().children().iter().rev().copied());
            }
        }
        out
    }

    /// Whether `ancestor` is `id` or one of its parents.
    pub fn is_ancestor_of(&self, ancestor: ComponentId, id: ComponentId) -> bool {
        let mut cur = Some(id);
        for _ in 0..MAX_PARENT_DEPTH {
            match cur {
                Some(c) if c == ancestor => return true,
                Some(c) => cur = self.control(c).and_then(|x| x.ctl().parent()),
                None => return false,
            }
        }
        // A chain this deep is broken; treat it as a cycle.
        true
    }

    /// Runs `f` with `view` as the form view `ccl::form!` accessors read
    /// (`app.Edit1()`), restoring the previous one afterwards, so nested
    /// handlers of other forms see their own.
    #[doc(hidden)]
    pub fn with_form_view<V: Copy + 'static, R>(
        &mut self,
        view: V,
        f: impl FnOnce(&mut App) -> R,
    ) -> R {
        let outer = self.form_view.replace(Some(Box::new(view)));
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)));
        *self.form_view.get_mut() = outer;
        r.unwrap_or_else(|p| std::panic::resume_unwind(p))
    }

    /// [`with_form_view`](Self::with_form_view) for a paint-time handler,
    /// which gets the application shared.
    #[doc(hidden)]
    pub fn with_form_view_ref<V: Copy + 'static, R>(
        &self,
        view: V,
        f: impl FnOnce(&App) -> R,
    ) -> R {
        let outer = self.form_view.replace(Some(Box::new(view)));
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)));
        self.form_view.replace(outer);
        r.unwrap_or_else(|p| std::panic::resume_unwind(p))
    }

    /// The form view set by [`with_form_view`](Self::with_form_view).
    #[doc(hidden)]
    pub fn form_view<V: Copy + 'static>(&self) -> Option<V> {
        self.form_view
            .borrow()
            .as_ref()
            .and_then(|v| v.downcast_ref::<V>())
            .copied()
    }

    /// The top-level form a control sits on (`GetParentForm` with
    /// `TopForm = True`).  An embedded form (see [`App::embed_form`]) is
    /// skipped in favor of the window that hosts it.
    /// The form `near` belongs to (its top owner); `near` may be an event's
    /// sender, which is out of the registry while its handler runs.
    pub fn form_of(&self, near: &(impl Component + ?Sized)) -> Option<ComponentId> {
        // A form's own event: the sender is the form.
        let Some(mut form) = near.base().owner() else {
            return Some(near.base().id());
        };
        for _ in 0..MAX_PARENT_DEPTH {
            match self.get_dyn(form).and_then(|c| c.base().owner()) {
                Some(o) => form = o,
                None => break,
            }
        }
        Some(form)
    }

    /// The component `name` of `form` as a typed handle; `near` (the
    /// sender, out of the registry) counts as one of its components.
    pub fn handle_in<T: Component>(
        &self,
        form: ComponentId,
        near: &(impl Component + ?Sized),
        name: &str,
    ) -> Option<Handle<T>> {
        let id = if near.base().name().eq_ignore_ascii_case(name) {
            near.as_any().downcast_ref::<T>()?;
            near.base().id()
        } else {
            let id = self.find_component(form, name)?;
            // Out of the registry for an event further up (a handler
            // that runs inside another's): it is still the form's.
            if !self.registry.is_taken(id) {
                self.registry.get::<T>(id)?;
            }
            id
        };
        Some(id.typed())
    }

    /// The component called `name` on the form `near` belongs to (`near`
    /// is usually an event's sender): Delphi's `FindComponent` on the
    /// sender's form.  `None` when there is none of that class.
    pub fn try_component<T: Component>(
        &mut self,
        near: &(impl Component + ?Sized),
        name: &str,
    ) -> Option<&mut T> {
        // The sender is out of the registry while its handler runs, so the
        // search starts from its owner.
        let mut form = near.base().owner()?;
        for _ in 0..MAX_PARENT_DEPTH {
            match self.get_dyn(form).and_then(|c| c.base().owner()) {
                Some(o) if self.find_component(form, name).is_none() => form = o,
                _ => break,
            }
        }
        let id = self.find_component(form, name)?;
        self.registry.get_mut::<T>(id)
    }

    /// [`try_component`](Self::try_component) that panics with a clear
    /// message when the component is missing; what `ccl::find!` calls.
    pub fn component<T: Component>(
        &mut self,
        near: &(impl Component + ?Sized),
        name: &str,
    ) -> &mut T {
        let ty = std::any::type_name::<T>()
            .rsplit("::")
            .next()
            .unwrap_or("component");
        if near.base().name().eq_ignore_ascii_case(name) {
            panic!("{name} is the sender of this event: use `sender` instead of looking it up");
        }
        let sender_name = near.base().name().to_string();
        match self.try_component::<T>(near, name) {
            Some(c) => c,
            None => panic!("no {ty} named {name} on the form of {sender_name}"),
        }
    }

    pub fn parent_form(&self, id: ComponentId) -> Option<ComponentId> {
        let mut cur = id;
        let mut found = None;
        for _ in 0..MAX_PARENT_DEPTH {
            let c = self.control(cur)?;
            if c.as_form().is_some() {
                found = Some(cur);
            }
            match c.ctl().parent() {
                Some(p) => cur = p,
                None => return found,
            }
        }
        None
    }

    /// The nearest form up the parent chain, embedded forms included.
    pub fn nearest_form(&self, id: ComponentId) -> Option<ComponentId> {
        let mut cur = id;
        for _ in 0..MAX_PARENT_DEPTH {
            let c = self.control(cur)?;
            if c.as_form().is_some() {
                return Some(cur);
            }
            cur = c.ctl().parent()?;
        }
        None
    }

    /// Embeds a form inside `host` as an ordinary child control (the way a
    /// docked form designer shows the form being designed).  The form is
    /// made visible but is not activated.
    pub fn embed_form(&mut self, form: ComponentId, host: ComponentId) {
        if self.form(form).is_none() {
            return;
        }
        self.set_parent(form, Some(host));
        if let Some(c) = self.control_mut(form) {
            c.ctl_mut().set_visible(true);
        }
        if self.main_form == Some(form) {
            self.main_form = None;
        }
        self.sync();
    }

    /// Top-level forms (those without a parent).
    pub fn top_level_forms(&self) -> Vec<ComponentId> {
        self.screen
            .forms
            .iter()
            .copied()
            .filter(|f| self.control(*f).is_some_and(|c| c.ctl().parent().is_none()))
            .collect()
    }

    /// `Showing`: visible, and every ancestor visible.
    pub fn is_showing(&self, id: ComponentId) -> bool {
        let mut cur = id;
        for _ in 0..MAX_PARENT_DEPTH {
            // A component taken out (handling a call) is still on screen.
            let Some(c) = self.control(cur) else {
                return cur != id && self.registry.is_taken(cur);
            };
            if !c.ctl().visible() {
                return false;
            }
            match c.ctl().parent() {
                Some(p) => cur = p,
                None => return c.as_form().is_some(),
            }
        }
        false
    }

    /// Enabled, and every ancestor enabled.
    pub fn is_enabled(&self, id: ComponentId) -> bool {
        let mut cur = id;
        for _ in 0..MAX_PARENT_DEPTH {
            // A parent taken out (handling a call, e.g. the IDE while it
            // applies an edit) cannot be read; it does not disable.
            let Some(c) = self.control(cur) else {
                return cur != id && self.registry.is_taken(cur);
            };
            if !c.ctl().enabled() {
                return false;
            }
            match c.ctl().parent() {
                Some(p) => cur = p,
                None => return true,
            }
        }
        false
    }

    /// The color a control is painted with, resolving `ParentColor`.
    pub fn effective_color(&self, id: ComponentId) -> Color {
        let mut cur = id;
        for _ in 0..MAX_PARENT_DEPTH {
            let Some(c) = self.control(cur) else {
                return Color::BTN_FACE;
            };
            if !c.ctl().parent_color || c.ctl().parent().is_none() {
                return match c.ctl().color() {
                    Color::System(SystemColor::Default) => {
                        if c.as_form().is_some() {
                            Color::FORM
                        } else {
                            Color::BTN_FACE
                        }
                    }
                    other => other,
                };
            }
            cur = c.ctl().parent().unwrap();
        }
        Color::BTN_FACE
    }

    /// The font a control is painted with, resolving `ParentFont`.
    pub fn effective_font(&self, id: ComponentId) -> Font {
        let mut cur = id;
        for _ in 0..MAX_PARENT_DEPTH {
            let Some(c) = self.control(cur) else {
                return Font::default();
            };
            if !c.ctl().parent_font || c.ctl().parent().is_none() {
                return c.ctl().font().clone();
            }
            cur = c.ctl().parent().unwrap();
        }
        Font::default()
    }

    /// Everything `paint` needs for a control.
    pub fn paint_info(&self, id: ComponentId) -> Option<PaintInfo> {
        let c = self.control(id)?;
        crate::styles::select_for(self, id);
        self.select_focus_cues(id, c.ctl().focused());
        Some(PaintInfo {
            color: self.effective_color(id),
            font: self.effective_font(id),
            enabled: self.is_enabled(id),
            focused: c.ctl().focused(),
            client: c.client_rect(),
        })
    }

    /// Converts a point in `id`'s client space to its form's client space.
    pub fn client_to_form(&self, id: ComponentId, p: Point) -> Point {
        let mut p = p;
        let mut cur = id;
        for _ in 0..MAX_PARENT_DEPTH {
            let Some(c) = self.control(cur) else { return p };
            let Some(parent) = c.ctl().parent() else {
                return p;
            };
            let b = c.ctl().bounds();
            let o = c.client_origin();
            p = p.offset(b.left + o.x, b.top + o.y);
            cur = parent;
        }
        p
    }

    /// Deepest visible, enabled control under `p` (in `root`'s client
    /// coordinates); returns the control and `p` translated to its client
    /// space.
    pub fn control_at_pos(&self, root: ComponentId, p: Point) -> Option<(ComponentId, Point)> {
        let c = self.control(root)?;
        if c.native_kind() == crate::controls::NativeKind::ScrollBox {
            let origin = c.client_origin();
            let insets = c.client_insets();
            let visible = Point::new(
                p.x.saturating_add(origin.x).saturating_sub(insets.left),
                p.y.saturating_add(origin.y).saturating_sub(insets.top),
            );
            if !c.client_rect().contains(visible) {
                return None;
            }
        }
        for ch in c.ctl().children().iter().rev() {
            let Some(cc) = self.control(*ch) else {
                continue;
            };
            if !cc.ctl().visible() {
                continue;
            }
            let b = cc.ctl().bounds();
            if b.contains(p) {
                let o = cc.client_origin();
                let local = Point::new(p.x - b.left - o.x, p.y - b.top - o.y);
                return self.control_at_pos(*ch, local).or(Some((*ch, local)));
            }
        }
        if root == self.parent_form(root).unwrap_or(root) {
            return Some((root, p));
        }
        None
    }

    /// `RequestAlign` for the given parent.
    pub fn request_align(&mut self, parent: ComponentId) {
        if self.pending_layout_set.insert(parent) {
            self.pending_layout.push(parent);
        }
    }

    pub fn invalidate(&mut self, id: ComponentId) {
        if let Some(c) = self.control_mut(id) {
            c.ctl_mut().invalidate();
        }
    }

    // ---- actions ----------------------------------------------------------

    /// `Control.Action := action` (also accepts a `MenuItem`).
    pub fn set_action(&mut self, control: ComponentId, action: Option<ComponentId>) {
        if self.get::<crate::menus::MenuItem>(control).is_some() {
            return self.set_menu_item_action(control, action);
        }
        let old = match self.control(control) {
            Some(c) => c.ctl().action(),
            None => return,
        };
        if let Some(o) = old
            && let Some(a) = self.get_mut::<Action>(o)
        {
            a.clients.retain(|c| *c != control);
        }
        if let Some(c) = self.control_mut(control) {
            c.ctl_mut().action = action;
        }
        if let Some(a) = action {
            let snap = match self.get_mut::<Action>(a) {
                Some(act) => {
                    if !act.clients.contains(&control) {
                        act.clients.push(control);
                    }
                    Some(act.snapshot())
                }
                None => None,
            };
            if let Some(snap) = snap {
                self.notify_action_client(control, &snap);
            }
        }
    }

    /// `Action.Execute`.
    pub fn execute_action(&mut self, action: ComponentId) -> bool {
        self.with_taken_as::<Action, _>(action, |app, a| a.execute(app))
            .unwrap_or(false)
    }

    pub(crate) fn notify_action_client(&mut self, client: ComponentId, snap: &ActionSnapshot) {
        self.with_taken(client, |app, c| {
            if let Some(c) = c.as_control_mut() {
                c.action_changed(app, snap);
            } else if let Some(m) = c.downcast_mut::<crate::menus::MenuItem>() {
                m.action_changed(snap);
            }
        });
    }

    /// `MenuItem.Action := action`.
    pub fn set_menu_item_action(&mut self, item: ComponentId, action: Option<ComponentId>) {
        let old = match self.get::<crate::menus::MenuItem>(item) {
            Some(m) => m.action(),
            None => return,
        };
        if let Some(o) = old
            && let Some(a) = self.get_mut::<Action>(o)
        {
            a.clients.retain(|c| *c != item);
        }
        if let Some(m) = self.get_mut::<crate::menus::MenuItem>(item) {
            m.action = action;
        }
        if let Some(a) = action {
            let snap = self.get_mut::<Action>(a).map(|act| {
                if !act.clients.contains(&item) {
                    act.clients.push(item);
                }
                act.snapshot()
            });
            if let Some(snap) = snap {
                self.notify_action_client(item, &snap);
            }
        }
    }

    /// `IsShortCut`: executes the first enabled action (then menu item)
    /// whose shortcut matches.  Only components of the modal form are
    /// considered while one is up; otherwise those of the active form, then
    /// of the main form (`TCustomForm.IsShortCut` + `TApplication.IsShortCut`).
    pub fn is_shortcut(&mut self, key: VirtualKey, shift: ShiftState) -> bool {
        self.run_shortcut(&|s| s.matches(key, shift))
    }

    /// The action or menu item [`App::is_shortcut`] would run for the stroke, without running it
    /// (to check that a key reaches the command it is meant for).
    pub fn shortcut_owner(&self, key: VirtualKey, shift: ShiftState) -> Option<ComponentId> {
        let hit = |s: &ShortCut| s.matches(key, shift);
        for form in self.shortcut_forms() {
            let action = self
                .registry
                .iter()
                .filter(|(_, c)| {
                    c.downcast_ref::<Action>()
                        .is_some_and(|a| a.has_shortcut(&hit))
                })
                .map(|(id, _)| id)
                .find(|id| self.owning_form(*id) == Some(form));
            if action.is_some() {
                return action;
            }
            if let Some(item) = self
                .menu_shortcut_items(&hit)
                .into_iter()
                .find(|i| self.owning_form(*i) == Some(form))
            {
                return Some(item);
            }
        }
        None
    }

    /// Executes the first enabled action (then menu item) of the live forms
    /// whose shortcut passes `hit`.
    fn run_shortcut(&mut self, hit: &dyn Fn(&ShortCut) -> bool) -> bool {
        let forms = self.shortcut_forms();
        for form in forms {
            let actions: Vec<ComponentId> = self
                .registry
                .iter()
                .filter(|(_, c)| {
                    c.downcast_ref::<Action>()
                        .is_some_and(|a| a.has_shortcut(hit))
                })
                .map(|(id, _)| id)
                .filter(|id| self.owning_form(*id) == Some(form))
                .collect();
            for a in actions {
                // `Update` first so that OnUpdate can disable it.
                self.with_taken_as::<Action, _>(a, |app, act| act.update(app));
                if self.execute_action(a) {
                    return true;
                }
            }
            for item in self.menu_shortcut_items(hit) {
                if self.owning_form(item) == Some(form) && self.menu_click(item) {
                    return true;
                }
            }
        }
        false
    }

    /// Whether an enabled action or menu item of the live forms has a
    /// chord that begins with the stroke.
    fn has_chord_starting(&self, key: VirtualKey, shift: ShiftState) -> bool {
        let hit = |s: &ShortCut| s.starts_chord(key, shift);
        let forms = self.shortcut_forms();
        let live = |id: ComponentId| self.owning_form(id).is_some_and(|f| forms.contains(&f));
        self.registry.iter().any(|(id, c)| {
            c.downcast_ref::<Action>()
                .is_some_and(|a| a.enabled() && a.has_shortcut(&hit))
                && live(id)
        }) || self.menu_shortcut_items(&hit).into_iter().any(live)
    }

    // ---- key chords ---------------------------------------------------------

    /// Begins a chord with the stroke just pressed: the next stroke
    /// completes it.  The control `owner` (the focused one, which consumed
    /// the stroke) gets the second stroke first, with
    /// [`App::key_chord_prefix`] telling it the first; when it does not
    /// use it, the actions' and menus' chords are tried.
    pub fn begin_key_chord(
        &mut self,
        owner: Option<ComponentId>,
        key: VirtualKey,
        shift: ShiftState,
    ) {
        self.key_chord = Some((ShortCut::new(key, shift), owner));
    }

    /// While the control that began a chord gets the second stroke: the
    /// first.
    pub fn key_chord_prefix(&self) -> Option<ShortCut> {
        self.chord_completing
    }

    /// A chord's first stroke waiting for the second (for a status line:
    /// "Ctrl+K was pressed, waiting for the second key").
    pub fn key_chord_pending(&self) -> Option<ShortCut> {
        self.key_chord.map(|(s, _)| s)
    }

    /// Drops a chord's first stroke.
    pub fn cancel_key_chord(&mut self) {
        self.key_chord = None;
    }

    /// The second stroke of a chord: the control that began it, then the
    /// actions and menu items; a chord nothing has is dropped.  Escape
    /// cancels.  The stroke is consumed either way.
    fn complete_key_chord(
        &mut self,
        first: ShortCut,
        owner: Option<ComponentId>,
        key: VirtualKey,
        shift: ShiftState,
    ) {
        if key == VirtualKey::ESCAPE {
            return;
        }
        // `Ctrl+Alt+M 1`: the `1` is not typed as well.
        self.swallow_char = if shift.contains(ShiftKey::Ctrl) || shift.contains(ShiftKey::Alt) {
            None
        } else if key == VirtualKey::SPACE {
            Some(' ')
        } else {
            key.to_char()
        };
        if let Some(o) = owner.filter(|o| self.screen.focused == Some(*o) && self.is_showing(*o)) {
            self.chord_completing = Some(first);
            let r = self.dispatch(
                o,
                Message::KeyDown(KeyArgs {
                    key: Some(key),
                    shift,
                }),
            );
            self.chord_completing = None;
            if matches!(r, Some(Message::KeyDown(a)) if a.key.is_none()) {
                return;
            }
        }
        self.run_shortcut(&|s| s.matches_chord(first, key, shift));
    }

    /// The open modal forms, the innermost last (an agent driving the UI
    /// answers the innermost).
    pub fn modal_forms(&self) -> &[ComponentId] {
        &self.modal_stack
    }

    /// The forms whose shortcuts are live, in the order they are tried.
    fn shortcut_forms(&self) -> Vec<ComponentId> {
        if let Some(m) = self.modal_stack.last() {
            return vec![*m];
        }
        let mut out = Vec::new();
        for f in [self.screen.active_form, self.main_form]
            .into_iter()
            .flatten()
        {
            let top = self.parent_form(f).unwrap_or(f);
            if !out.contains(&top) {
                out.push(top);
            }
        }
        out
    }

    /// The top-level form a component belongs to, through its owners.
    pub fn owning_form(&self, id: ComponentId) -> Option<ComponentId> {
        let mut cur = id;
        for _ in 0..MAX_PARENT_DEPTH {
            let c = self.registry.get_dyn(cur)?;
            if c.as_form().is_some() {
                return Some(self.parent_form(cur).unwrap_or(cur));
            }
            cur = c.owner()?;
        }
        None
    }

    // ---- focus and keyboard -----------------------------------------------

    /// `SetFocus`.  Returns whether focus moved.
    /// Whether the focus change under way comes from a left-button press
    /// (VCL's `csLButtonDown` in `DoEnter`).
    pub fn focus_by_mouse(&self) -> bool {
        self.screen.focus_by_mouse
    }

    pub fn set_focus(&mut self, id: ComponentId) -> bool {
        let Some(c) = self.control(id) else {
            return false;
        };
        if !c.can_focus() || !self.is_showing(id) || !self.is_enabled(id) {
            return false;
        }
        if self.screen.focused == Some(id) {
            return true;
        }
        // `Validating` of the control losing focus (installed with
        // `ccl::ctlext`; a no-op otherwise) can keep it.
        if let Some(o) = self.screen.focused
            && !crate::controls::focus_may_move(self, o, Some(id))
        {
            return false;
        }
        let old = self.screen.focused.take();
        if let Some(o) = old {
            self.kill_focus(o);
        }
        self.screen.focused = Some(id);
        if let Some(form) = self.parent_form(id)
            && let Some(f) = self.form_mut(form)
        {
            f.form_mut().active_control = Some(id);
        }
        self.with_ws(|app, ws| ws.set_focus(app, id));
        self.dispatch(id, Message::SetFocus);
        if !self.screen.focus_quiet {
            crate::forms::scroll_in_view_of_scroll_boxes(self, id);
        }
        self.notify_app(crate::appevents::AppEventKind::ActiveControlChange);
        true
    }

    pub fn focused(&self) -> Option<ComponentId> {
        self.screen.focused
    }

    /// Sends `KillFocus` (`OnExit`) to the control losing focus.  When it is
    /// taken out (focus moved from inside its own handler, e.g. a button's
    /// `OnClick` calling `Edit1.SetFocus`), the message is delivered once it
    /// is back, unless focus has returned to it by then.
    fn kill_focus(&mut self, old: ComponentId) {
        if self.registry.is_taken(old) {
            self.defer_until_back(old, move |app| {
                if app.screen.focused != Some(old) {
                    app.dispatch(old, Message::KillFocus);
                }
            });
        } else {
            self.dispatch(old, Message::KillFocus);
        }
    }

    /// Moves focus from `id` (being hidden or disabled) to the next control
    /// of its form, or drops it when there is none.
    fn focus_away_from(&mut self, id: ComponentId) {
        self.screen.focus_quiet = true;
        let moved = self
            .parent_form(id)
            .is_some_and(|f| self.select_next(f, true) && self.screen.focused != Some(id));
        self.screen.focus_quiet = false;
        if !moved && self.screen.focused == Some(id) {
            self.screen.focused = None;
            self.kill_focus(id);
        }
    }

    /// The children of `parent` in tab order: by `TabOrder` once one of
    /// them was given one, otherwise as they are seen, row by row from the
    /// top and left to right in a row (right to left with `BiDiMode`
    /// right to left).
    pub fn tab_order_children(&self, parent: ComponentId) -> Vec<ComponentId> {
        let Some(p) = self.control(parent) else {
            return Vec::new();
        };
        let kids: Vec<(ComponentId, &dyn Control)> = p
            .ctl()
            .children()
            .iter()
            .filter_map(|c| self.control(*c).map(|cc| (*c, cc)))
            .collect();
        if kids.iter().any(|(_, c)| c.ctl().tab_order_set) {
            let mut v: Vec<(i32, usize, ComponentId)> = kids
                .iter()
                .enumerate()
                .map(|(i, (id, c))| (c.ctl().tab_order(), i, *id))
                .collect();
            v.sort();
            return v.into_iter().map(|(_, _, id)| id).collect();
        }
        #[cfg(feature = "i18n")]
        let rtl = crate::i18n::bidi::is_right_to_left(self, parent);
        #[cfg(not(feature = "i18n"))]
        let rtl = false;
        let mut v: Vec<(Rect, usize, ComponentId)> = kids
            .iter()
            .enumerate()
            .map(|(i, (id, c))| (c.ctl().bounds(), i, *id))
            .collect();
        v.sort_by_key(|(r, i, _)| (r.top, r.left, *i));
        // A control starts a new row when its top is below the middle of
        // the row's first control (a label beside an edit shares its row).
        let mut out = Vec::with_capacity(v.len());
        let mut row: Vec<(Rect, usize, ComponentId)> = Vec::new();
        let flush = |row: &mut Vec<(Rect, usize, ComponentId)>, out: &mut Vec<ComponentId>| {
            row.sort_by_key(|(r, i, _)| (if rtl { -r.right } else { r.left }, *i));
            out.extend(row.drain(..).map(|(_, _, id)| id));
        };
        for k in v {
            if let Some(first) = row.first()
                && k.0.top >= first.0.top + first.0.height().max(1) / 2
            {
                flush(&mut row, &mut out);
            }
            row.push(k);
        }
        flush(&mut row, &mut out);
        out
    }

    /// Controls of `form` that can take focus, in tab order.
    pub fn tab_order_list(&self, form: ComponentId) -> Vec<ComponentId> {
        let mut out = Vec::new();
        fn walk(app: &App, parent: ComponentId, out: &mut Vec<ComponentId>) {
            for c in app.tab_order_children(parent) {
                if let Some(cc) = app.control(c)
                    && cc.ctl().visible()
                    && cc.ctl().enabled()
                {
                    if cc.can_focus() && cc.ctl().tab_stop() {
                        out.push(c);
                    }
                    walk(app, c, out);
                }
            }
        }
        walk(self, form, &mut out);
        out
    }

    /// `SelectNext`: moves focus to the next/previous control in tab order.
    pub fn select_next(&mut self, form: ComponentId, forward: bool) -> bool {
        let list = self.tab_order_list(form);
        if list.is_empty() {
            return false;
        }
        let cur = self
            .screen
            .focused
            .and_then(|f| list.iter().position(|x| *x == f));
        let next = match (cur, forward) {
            (Some(i), true) => (i + 1) % list.len(),
            (Some(i), false) => (i + list.len() - 1) % list.len(),
            (None, true) => 0,
            (None, false) => list.len() - 1,
        };
        self.set_focus(list[next])
    }

    /// Top-level key routing (`TApplication` + `TWinControl.CNKeyDown`):
    /// form `KeyPreview`, focused control, dialog keys (Tab, Enter, Esc) and
    /// action shortcuts; a stroke that begins a chord waits for the next
    /// ([`App::begin_key_chord`]).  Returns whether the key was consumed.
    pub fn key_down(&mut self, key: VirtualKey, shift: ShiftState) -> bool {
        if self.drag_key(key) {
            return true;
        }
        self.note_keyboard_navigation(key);
        if self.swallow_key_up == Some(key) {
            self.swallow_key_up = None;
        }
        // Shift, Ctrl, Alt and the Windows keys alone do not complete a
        // chord.
        let modifier = matches!(key.0, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5);
        if !modifier {
            self.swallow_char = None;
            if let Some((first, owner)) = self.key_chord.take() {
                self.complete_key_chord(first, owner, key, shift);
                self.sync();
                return true;
            }
        }
        let form = self
            .modal_stack
            .last()
            .copied()
            .or(self.screen.active_form)
            .or(self.main_form);
        // `Application.OnShortCut`, then the form's `OnShortCut`.
        if self.short_cut(form, key, shift) {
            self.sync();
            return true;
        }
        let target = self.screen.focused.filter(|f| self.is_showing(*f));
        let mut args = KeyArgs {
            key: Some(key),
            shift,
        };
        if let Some(f) = form {
            let preview = self.form(f).is_some_and(|x| x.form().key_preview());
            if preview {
                if let Some(Message::KeyDown(a)) = self.dispatch(f, Message::KeyDown(args.clone()))
                {
                    args = a;
                }
                if args.key.is_none() {
                    self.sync();
                    return true;
                }
            }
        }
        if self.modal_stack.is_empty() && self.mdi_key(key, shift) {
            self.sync();
            return true;
        }
        // Ctrl+Tab / Ctrl+PgDn and Shift+Ctrl+Tab / Ctrl+PgUp: the next or
        // previous page of the page control around the focus, before the
        // focused control (as a Windows property sheet), after the
        // shortcuts that use them.
        if let (Some(forward), Some(t)) = (page_key(key, shift), target)
            && self.pages_around(t).is_some()
            && (self.is_shortcut(key, shift) || self.cycle_pages(t, forward))
        {
            self.sync();
            return true;
        }
        let wants = target
            .and_then(|t| self.control(t).map(|c| c.wants_key(key, shift)))
            .unwrap_or(false);
        if let Some(t) = target {
            if let Some(Message::KeyDown(a)) = self.dispatch(t, Message::KeyDown(args.clone())) {
                args = a;
            }
            if args.key.is_none() {
                self.sync();
                return true;
            }
        }
        if shift == ShiftState::of(&[ShiftKey::Alt])
            && form.is_some_and(|f| self.accelerator(f, key))
        {
            self.sync();
            return true;
        }
        let enter_as_tab =
            form.is_some_and(|f| self.form(f).is_some_and(|x| x.form().enter_as_tab()));
        let handled = if !wants {
            match key {
                VirtualKey::TAB if !shift.contains(ShiftKey::Ctrl) => {
                    form.is_some_and(|f| self.select_next(f, !shift.contains(ShiftKey::Shift)))
                }
                VirtualKey::RETURN if enter_as_tab && shift.is_empty() => {
                    form.is_some_and(|f| self.select_next(f, true))
                }
                VirtualKey::F1 if shift.is_empty() => self.help_for(target.or(form)),
                VirtualKey::RETURN => form
                    .and_then(|f| {
                        crate::stdctrls::find_default_button(self, f)
                            .or_else(|| self.grid_answer(f, ModalResult::Ok))
                    })
                    .map(|b| self.click(b))
                    .is_some(),
                VirtualKey::ESCAPE => {
                    form.and_then(|f| {
                        crate::stdctrls::find_cancel_button(self, f)
                            .or_else(|| self.grid_answer(f, ModalResult::Cancel))
                    })
                    .map(|b| self.click(b))
                    .is_some()
                        || form.is_some_and(|f| self.escape_closes_modal(f))
                }
                _ => false,
            }
        } else {
            false
        };
        let handled = handled || self.is_shortcut(key, shift);
        // The first stroke of an action's or menu item's chord.
        let handled = handled
            || (!modifier && self.has_chord_starting(key, shift) && {
                self.begin_key_chord(None, key, shift);
                true
            });
        self.sync();
        handled
    }

    /// Escape in a modal form without a Cancel button closes it (as its close request does), unless
    /// it asks Yes or No: that question needs an answer.
    fn escape_closes_modal(&mut self, form: ComponentId) -> bool {
        let asks = self.descendants(form).into_iter().any(|id| {
            self.get::<crate::stdctrls::Button>(id)
                .is_some_and(|b| matches!(b.modal_result, ModalResult::Yes | ModalResult::No))
        });
        self.modal_stack.last() == Some(&form) && !asks && self.close_form(form)
    }

    /// On a character grid, the button of the modal `form` that answers `result` (see `find_answering_button`).
    fn grid_answer(&self, form: ComponentId, result: ModalResult) -> Option<ComponentId> {
        (self.widgetset().cell_size().is_some() && self.modal_stack.last() == Some(&form))
            .then(|| crate::stdctrls::find_answering_button(self, form, result))
            .flatten()
    }

    /// The page control (with pages to switch to) or tab control that is
    /// or holds `from`.
    fn pages_around(&self, from: ComponentId) -> Option<ComponentId> {
        let mut cur = Some(from);
        for _ in 0..MAX_PARENT_DEPTH {
            let id = cur?;
            let tabbed = || {
                self.get::<crate::comctrls::PageControl>(id)
                    .is_some_and(|pc| pc.tabbed_pages(self).len() > 1)
                    || self
                        .get::<crate::comctrls::TabControl>(id)
                        .is_some_and(|tc| tc.tabs().len() > 1)
            };
            if self.is_showing(id) && self.is_enabled(id) && tabbed() {
                return Some(id);
            }
            cur = self.control(id).and_then(|c| c.ctl().parent());
        }
        None
    }

    /// Whether `key` switches pages where `from` is (Ctrl+Tab in a page
    /// control...): native widgetsets hand it to the application instead
    /// of the focused native control.
    pub fn takes_page_key(&self, from: ComponentId, key: VirtualKey, shift: ShiftState) -> bool {
        page_key(key, shift).is_some() && self.pages_around(from).is_some()
    }

    /// Selects the next (previous) page of the page or tab control that
    /// is or holds `from`.  Focus inside the page that goes away moves to
    /// the first control of the new one (or to the tabs).
    pub fn cycle_pages(&mut self, from: ComponentId, forward: bool) -> bool {
        let Some(id) = self.pages_around(from) else {
            return false;
        };
        if self.get::<crate::comctrls::PageControl>(id).is_some() {
            let had_focus_inside = self
                .screen
                .focused
                .is_some_and(|f| f != id && self.is_ancestor_of(id, f));
            self.with_taken_as::<crate::comctrls::PageControl, _>(id, |app, pc| {
                pc.select_next_page(app, forward)
            });
            if had_focus_inside {
                let page = self
                    .get::<crate::comctrls::PageControl>(id)
                    .and_then(|pc| pc.active_page());
                let first = page.and_then(|p| self.tab_order_list(p).first().copied());
                if !first.is_some_and(|f| self.set_focus(f)) {
                    self.set_focus(id);
                }
            }
        } else {
            self.with_taken_as::<crate::comctrls::TabControl, _>(id, |app, tc| {
                let n = tc.tabs().len() as i32;
                let i = (tc.tab_index() + if forward { 1 } else { n - 1 }).rem_euclid(n);
                tc.select_tab(app, i)
            });
        }
        true
    }

    /// Alt + a caption's accelerator (`&Save`): a label focuses its
    /// `FocusControl`, a button or check box is focused and clicked, a tab
    /// selects its page.  The form's main menu has the letter first.
    /// Whether a control took it.
    fn accelerator(&mut self, form: ComponentId, key: VirtualKey) -> bool {
        let Some(ch) = accel_key_char(key) else {
            return false;
        };
        match self.find_accelerator(form, ch) {
            Some(Accelerator::Page(pc, page)) => {
                self.with_taken_as::<crate::comctrls::PageControl, _>(pc, |app, pc| {
                    pc.select_page(app, Some(page))
                });
                self.set_focus(pc);
            }
            Some(Accelerator::Tab(tc, i)) => {
                self.with_taken_as::<crate::comctrls::TabControl, _>(tc, |app, tc| {
                    tc.select_tab(app, i as i32)
                });
                self.set_focus(tc);
            }
            Some(Accelerator::Focus(id)) => {
                self.set_focus(id);
            }
            Some(Accelerator::Click(id)) => {
                self.set_focus(id);
                self.click(id);
            }
            Some(Accelerator::Ribbon(id)) => {
                let alt = ShiftState::of(&[ShiftKey::Alt]);
                return self
                    .with_taken_as::<crate::ribbon::Ribbon, _>(id, |app, r| {
                        r.press_key(app, key, alt)
                    })
                    .unwrap_or(false);
            }
            None => return false,
        }
        true
    }

    /// Whether Alt + `ch` is the accelerator of a control of the form that
    /// has the keyboard (not of its main menu): native widgetsets keep the
    /// system from beeping for it.
    pub fn has_accelerator(&self, ch: char) -> bool {
        let form = self
            .modal_stack
            .last()
            .copied()
            .or(self.screen.active_form)
            .or(self.main_form);
        form.is_some_and(|f| self.find_accelerator(f, ch.to_ascii_lowercase()).is_some())
    }

    /// What Alt + `ch` (lower case) does in `form`.
    fn find_accelerator(&self, form: ComponentId, ch: char) -> Option<Accelerator> {
        let menu = self.form(form).and_then(|f| f.form().shown_menu());
        if menu.is_some_and(|m| {
            self.menu_items(m).iter().any(|i| {
                self.get::<crate::menus::MenuItem>(*i).is_some_and(|i| {
                    i.visible() && crate::menus::accel_char(i.caption()) == Some(ch)
                })
            })
        }) {
            return None;
        }
        let all = self.descendants(form);
        for (n, &id) in all.iter().enumerate() {
            if !self.is_showing(id) || !self.is_enabled(id) {
                continue;
            }
            let Some(c) = self.control(id) else { continue };
            // A tab's letter selects its page, and the tabs take the focus.
            if let Some(pc) = c.downcast_ref::<crate::comctrls::PageControl>() {
                let page = pc.tabbed_pages(self).into_iter().find(|p| {
                    self.control(*p).is_some_and(|t| {
                        t.ctl().enabled() && crate::menus::accel_char(t.ctl().caption()) == Some(ch)
                    })
                });
                if let Some(page) = page {
                    return Some(Accelerator::Page(id, page));
                }
                continue;
            }
            if let Some(r) = c.downcast_ref::<crate::ribbon::Ribbon>() {
                if r.has_tab_key(ch) {
                    return Some(Accelerator::Ribbon(id));
                }
                continue;
            }
            if let Some(tc) = c.downcast_ref::<crate::comctrls::TabControl>() {
                if let Some(i) = tc
                    .tabs()
                    .iter()
                    .position(|t| crate::menus::accel_char(t) == Some(ch))
                {
                    return Some(Accelerator::Tab(id, i));
                }
                continue;
            }
            if crate::menus::accel_char(c.ctl().caption()) != Some(ch) {
                continue;
            }
            if let Some(l) = c.downcast_ref::<crate::stdctrls::Label>() {
                if !l.show_accel_char {
                    continue;
                }
                if let Some(target) = l
                    .focus_control()
                    .filter(|t| self.is_showing(*t) && self.is_enabled(*t))
                {
                    return Some(Accelerator::Focus(target));
                }
                // No FocusControl: the control after the label, as the
                // Windows dialog manager does.
                if let Some(&next) = all[n + 1..].iter().find(|t| {
                    self.can_focus(**t) && self.control(**t).is_some_and(|x| x.ctl().tab_stop())
                }) {
                    return Some(Accelerator::Focus(next));
                }
            } else if matches!(
                c.class_name(),
                "Button" | "BitBtn" | "CheckBox" | "RadioButton" | "ToggleBox"
            ) {
                return Some(Accelerator::Click(id));
            }
        }
        None
    }

    pub fn key_up(&mut self, key: VirtualKey, shift: ShiftState) {
        let mut released = (key, shift);
        AppEvent::fire(self, |app| &mut app.events.on_key_up, &mut released);
        if self.swallow_key_up == Some(key) {
            self.swallow_key_up = None;
        } else if let Some(t) = self.screen.focused {
            self.dispatch(
                t,
                Message::KeyUp(KeyArgs {
                    key: Some(key),
                    shift,
                }),
            );
        }
        self.sync();
    }

    /// The key being handled is used up: the character it types and its release reach no control.  The
    /// widgetsets deliver both after the key-down (GTK and win32 queue them; a nested message loop runs them
    /// too), so a key that moves the keyboard (a ribbon key tip that opens a box) would type into the new place.
    pub fn consume_key(&mut self, key: VirtualKey) {
        self.swallow_char = if key == VirtualKey::SPACE {
            Some(' ')
        } else {
            key.to_char()
        };
        self.swallow_key_up = Some(key);
    }

    /// `OnKeyPress` routing (form preview first).
    pub fn key_press(&mut self, ch: char) -> bool {
        if std::mem::take(&mut self.swallow_char).is_some_and(|c| c.eq_ignore_ascii_case(&ch)) {
            return true;
        }
        let form = self.modal_stack.last().copied().or(self.screen.active_form);
        let mut args = KeyPressArgs { ch: Some(ch) };
        if let Some(f) = form
            && self.form(f).is_some_and(|x| x.form().key_preview())
        {
            if let Some(Message::KeyPress(a)) = self.dispatch(f, Message::KeyPress(args.clone())) {
                args = a;
            }
            if args.ch.is_none() {
                return true;
            }
        }
        if let Some(t) = self
            .screen
            .focused
            .filter(|f| self.is_showing(*f) && self.is_enabled(*f))
            && let Some(Message::KeyPress(a)) = self.dispatch(t, Message::KeyPress(args))
        {
            self.sync();
            return a.ch.is_none();
        }
        self.sync();
        false
    }

    /// Types text into the focused control, one character at a time.
    pub fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            self.key_press(ch);
        }
    }

    // ---- mouse routing (for custom-drawn widgetsets and tests) ------------

    /// Mouse button press at `p` in `form`'s client coordinates.
    pub fn mouse_down(
        &mut self,
        form: ComponentId,
        button: MouseButton,
        shift: ShiftState,
        p: Point,
    ) {
        self.hide_hint();
        self.note_pointer_down(form);
        self.screen.hint_done = true;
        self.screen.mouse = Some((form, p));
        if self.dragging() {
            // Another button during a drag: it is canceled (VCL).
            self.end_drag(false);
            return;
        }
        let mut hit = self.control_at_pos(form, p).map(|(t, _)| t);
        AppEvent::fire(self, |app| &mut app.events.on_pointer_down, &mut hit);
        let Some((target, local)) = self.control_at_pos(form, p) else {
            return;
        };
        if !self.is_enabled(target) {
            return;
        }
        self.mdi_clicked(target);
        self.screen.capture = Some(target);
        if self
            .control(target)
            .is_some_and(|c| c.can_focus() && c.takes_click_focus())
        {
            self.screen.focus_by_mouse = button == MouseButton::Left;
            let moved = self.set_focus(target);
            self.screen.focus_by_mouse = false;
            // Validation kept focus in another control: the press does not
            // reach this one (a button does not click, as in WinForms).
            #[cfg(feature = "validation")]
            if !moved && self.screen.focused.is_some_and(|f| f != target) && self.is_showing(target)
            {
                self.screen.capture = None;
                self.sync();
                return;
            }
            #[cfg(not(feature = "validation"))]
            let _ = moved;
        }
        self.drag_mouse_down(target, button);
        self.dispatch(
            target,
            Message::MouseDown(MouseArgs {
                button,
                shift,
                x: local.x,
                y: local.y,
            }),
        );
        self.sync();
    }

    pub fn mouse_up(
        &mut self,
        form: ComponentId,
        button: MouseButton,
        shift: ShiftState,
        p: Point,
    ) {
        if self.drag_mouse_up(form, p) {
            self.sync();
            return;
        }
        let target = match self.screen.capture.take() {
            Some(c) if self.exists(c) => Some((c, self.form_to_client(c, p))),
            _ => self.control_at_pos(form, p),
        };
        if let Some((t, local)) = target {
            self.dispatch(
                t,
                Message::MouseUp(MouseArgs {
                    button,
                    shift,
                    x: local.x,
                    y: local.y,
                }),
            );
            if button == MouseButton::Right {
                // `WM_CONTEXTMENU`: `OnContextPopup`, then the PopupMenu,
                // level by level up the parent chain.
                let mut cur = Some(t);
                while let Some(c) = cur {
                    let mut args = crate::controls::ContextPopupArgs {
                        mouse_pos: self.form_to_client(c, p),
                        handled: false,
                    };
                    // Overridden hooks run too (a grid selecting the cell).
                    self.with_taken(c, |app, x| {
                        if let Some(x) = x.as_control_mut() {
                            x.context_popup(app, &mut args);
                        }
                    });
                    if args.handled {
                        break;
                    }
                    let (menu, parent) = match self.control(c) {
                        Some(ctl) => (ctl.ctl().popup_menu, ctl.ctl().parent()),
                        None => break,
                    };
                    if let Some(m) = menu {
                        if self
                            .get::<crate::menus::PopupMenu>(m)
                            .is_some_and(|pm| pm.auto_popup)
                        {
                            self.popup(m, form, p, Some(t));
                        }
                        break;
                    }
                    cur = parent;
                }
            }
        }
        self.sync();
    }

    pub fn mouse_move(&mut self, form: ComponentId, shift: ShiftState, p: Point) {
        if self.drag_mouse_move(form, p) {
            self.screen.mouse = Some((form, p));
            return;
        }
        let under = self.control_at_pos(form, p);
        let new_hover = under.map(|(c, _)| c);
        self.screen.mouse = Some((form, p));
        if self.screen.hover != new_hover {
            self.hide_hint();
            self.screen.hint_done = false;
            self.screen.hover_since = Some(Instant::now());
            if let Some(old) = self.screen.hover.take() {
                self.dispatch(old, Message::MouseLeave);
            }
            if let Some(n) = new_hover {
                self.dispatch(n, Message::MouseEnter);
            }
            self.screen.hover = new_hover;
            self.screen.hint_origin = Some(p);
            // `Application.Hint`: the long part of the hint under the mouse.
            let long = new_hover
                .and_then(|h| self.hint_control(h))
                .map(|(_, h)| crate::appevents::get_long_hint(&h).to_string())
                .unwrap_or_default();
            self.set_hint(&long);
        } else if let Some(h) = new_hover
            && self.control(h).is_some_and(|c| c.hint_follows_pointer())
            && self
                .screen
                .hint_origin
                .is_none_or(|o| (o.x - p.x).abs() >= 3 || (o.y - p.y).abs() >= 3)
        {
            // A canvas whose hint depends on where in it the pointer rests (a header pill of a diagram
            // box): the hint shown, or refused, for the place the pointer came from is not the one for
            // this place.  Moving on asks again once the pointer rests.
            self.hide_hint();
            self.screen.hint_done = false;
            self.screen.hover_since = Some(Instant::now());
            self.screen.hint_origin = Some(p);
        }
        let target = match self.screen.capture {
            Some(c) if self.exists(c) => Some((c, self.form_to_client(c, p))),
            _ => under,
        };
        if let Some((t, local)) = target {
            self.dispatch(
                t,
                Message::MouseMove(MouseMoveArgs {
                    shift,
                    x: local.x,
                    y: local.y,
                }),
            );
        }
        self.sync();
    }

    /// A double click at `p` (after the second press): `DblClick` goes to
    /// the control that captured the press, or the one under the mouse.
    pub fn dbl_click(&mut self, form: ComponentId, p: Point) {
        let target = match self.screen.capture {
            Some(c) if self.exists(c) => Some(c),
            _ => self.control_at_pos(form, p).map(|(c, _)| c),
        };
        if let Some(t) = target
            && self.is_enabled(t)
        {
            self.dispatch(t, Message::DblClick);
        }
        self.sync();
    }

    /// The hint being shown, if any (`Application.Hint` while visible).
    pub fn current_hint(&self) -> Option<&str> {
        self.screen.hint.as_ref().map(|(h, _)| h.as_str())
    }

    /// `ShowHint`, following `ParentShowHint` up the parents.
    pub fn effective_show_hint(&self, id: ComponentId) -> bool {
        let mut cur = Some(id);
        while let Some(c) = cur.and_then(|i| self.control(i)) {
            if !c.ctl().parent_show_hint || c.ctl().parent().is_none() {
                return c.ctl().show_hint();
            }
            cur = c.ctl().parent();
        }
        false
    }

    /// The control that supplies the hint for `id`: the nearest one up the
    /// parents with a non-empty `Hint` (Lazarus `FindControlWithHint`).
    pub(crate) fn hint_control(&self, id: ComponentId) -> Option<(ComponentId, String)> {
        let mut cur = Some(id);
        while let Some(i) = cur {
            let c = self.control(i)?;
            if !c.ctl().hint().is_empty() {
                return self
                    .effective_show_hint(i)
                    .then(|| (i, c.ctl().hint().to_string()));
            }
            cur = c.ctl().parent();
        }
        None
    }

    /// Shows `image` beside the mouse pointer while a drag is under way,
    /// following it (call again on every move), or hides it (`None`).
    /// `TDragObject.GetDragImages`.
    pub fn show_drag_image(&mut self, image: Option<&crate::graphics::Image>) {
        if image.is_none() && self.screen.drag_image.is_none() {
            return;
        }
        self.hide_hint();
        self.screen.drag_image = image.cloned();
        self.with_ws(|app, ws| ws.show_drag_image(app, image));
    }

    /// The drag image shown now.
    pub fn drag_image(&self) -> Option<&crate::graphics::Image> {
        self.screen.drag_image.as_ref()
    }

    pub(crate) fn hide_hint(&mut self) {
        self.screen.hint_anchor = None;
        if self.screen.hint.take().is_some() {
            self.screen.hint_hidden_at = Some(Instant::now());
            if !self.present_hint(None) {
                self.with_ws(|app, ws| {
                    ws.show_hint(app, None, ComponentId::placeholder(), Point::default())
                });
            }
        }
    }

    /// What the hint about to be shown at `pos` is anchored to: its owner's rectangle when known, else the
    /// pointer alone (a widgetset places it with [`crate::hintplace::place`]).
    pub fn hint_anchor(&self, pos: Point) -> crate::hintplace::HintAnchor {
        self.screen
            .hint_anchor
            .filter(|a| a.pointer == pos)
            .unwrap_or_else(|| crate::hintplace::HintAnchor::at(pos))
    }

    /// Shows the hover control's hint after `hint_pause` (`hint_short_pause`
    /// right after another hint), hides it after `hint_hide_pause`.
    fn update_hint(&mut self) {
        let now = Instant::now();
        if let Some((_, since)) = &self.screen.hint {
            if now.duration_since(*since) >= self.screen.hint_hide_pause {
                self.hide_hint();
                self.screen.hint_done = true;
            }
            return;
        }
        if self.screen.hint_done
            || self.screen.capture.is_some()
            || self.screen.hints_off
            || self.screen.drag.is_some()
        {
            return;
        }
        let (Some(hover), Some(since), Some((form, p))) = (
            self.screen.hover,
            self.screen.hover_since,
            self.screen.mouse,
        ) else {
            return;
        };
        let recent = self
            .screen
            .hint_hidden_at
            .is_some_and(|t| now.duration_since(t) < self.screen.hint_hide_pause);
        let pause = if recent {
            self.screen.hint_short_pause
        } else {
            self.screen.hint_pause
        };
        if now.duration_since(since) < pause {
            return;
        }
        if crate::styles::tokens::chrome() && !crate::styles::tokens::appearance().tooltips {
            self.screen.hint_done = true;
            return;
        }
        match self.hint_control(hover) {
            Some((control, text)) => self.show_hint_for(control, &text, form, p),
            None => self.screen.hint_done = true,
        }
    }

    /// A full click (down + up) at `p` on `form`.
    pub fn click_at(&mut self, form: ComponentId, p: Point) {
        self.mouse_down(
            form,
            MouseButton::Left,
            ShiftState::of(&[ShiftKey::Left]),
            p,
        );
        self.mouse_up(form, MouseButton::Left, ShiftState::empty(), p);
    }

    /// Converts a form-client point to `id`'s client space.
    pub fn form_to_client(&self, id: ComponentId, p: Point) -> Point {
        let origin = self.client_to_form(id, Point::new(0, 0));
        Point::new(p.x - origin.x, p.y - origin.y)
    }

    // ---- forms ------------------------------------------------------------

    /// `Form.Show`.
    ///
    /// When the form's own handler is running, the show is carried out when
    /// the handler returns (CCLCORE-03).
    pub fn show_form(&mut self, id: impl Into<ComponentId>) {
        let id = id.into();
        if self.registry.is_taken(id) {
            self.defer_until_back(id, move |app| app.show_form(id));
            return;
        }
        let style = self.form(id).map(|f| f.form().form_style());
        // An MDI child shows inside the MDI form, which stays active (made
        // visible once it is there, so it never gets a window of its own).
        if style == Some(FormStyle::MDIChild) && self.show_mdi_child(id) {
            return;
        }
        self.place_form(id);
        if let Some(f) = self.form_mut(id) {
            f.ctl_mut().set_visible(true);
        }
        if style == Some(FormStyle::MDIForm) {
            self.mdi_client(id);
        }
        self.auto_merge_menu(id, true);
        self.activate_form(id);
        self.sync();
        #[cfg(feature = "layout-core")]
        self.refresh_form_configuration(id);
    }

    /// `Position`: a hidden form about to show is centered on the screen,
    /// the desktop, the main form or its owner form (on the screen when
    /// that form is itself or not showing), and kept in the work area.
    fn place_form(&mut self, id: ComponentId) {
        let Some(f) = self.form(id) else { return };
        if f.ctl().visible() || f.ctl().parent().is_some() {
            return;
        }
        let bounds = f.ctl().bounds();
        let showing = |app: &App, other: Option<ComponentId>| {
            let o = other.filter(|o| *o != id)?;
            match app.form(o) {
                Some(f) => f.ctl().visible().then(|| f.ctl().bounds()),
                None => app
                    .taken_forms
                    .iter()
                    .rev()
                    .find(|(t, _)| *t == o)
                    .map(|(_, b)| *b),
            }
        };
        let main = self.main_form.or(self.screen.active_form);
        let owner = f
            .base()
            .owner()
            .and_then(|o| self.parent_form(o).or(Some(o)))
            .filter(|o| self.form(*o).is_some());
        let screen = |app: &App| app.work_area_rect();
        let area = match f.form().position() {
            Position::ScreenCenter => screen(self),
            Position::DesktopCenter => self.desktop_rect(),
            Position::MainFormCenter => showing(self, main).unwrap_or_else(|| screen(self)),
            Position::OwnerFormCenter => showing(self, owner)
                .or_else(|| showing(self, main))
                .unwrap_or_else(|| screen(self)),
            _ => return,
        };
        let left = area.left + (area.width() - bounds.width()) / 2;
        let top = area.top + (area.height() - bounds.height()) / 2;
        let wa = self
            .monitor_from_point(Point::new(
                area.left + area.width() / 2,
                area.top + area.height() / 2,
            ))
            .work_area;
        let left = left.clamp(wa.left, (wa.right - bounds.width()).max(wa.left));
        let top = top.clamp(wa.top, (wa.bottom - bounds.height()).max(wa.top));
        if let Some(f) = self.form_mut(id) {
            f.ctl_mut().set_position(left, top);
        }
    }

    /// `AutoMerge`: the main menu of `form`, shown, merges into the main
    /// form's (and leaves it when hidden).
    fn auto_merge_menu(&mut self, form: ComponentId, shown: bool) {
        let Some(main) = self.main_form.filter(|m| *m != form) else {
            return;
        };
        let Some(menu) = self.form(form).and_then(|f| f.form().menu()).filter(|m| {
            self.get::<crate::menus::MainMenu>(*m)
                .is_some_and(|x| x.auto_merge())
        }) else {
            return;
        };
        let Some(main_menu) = self.form(main).and_then(|f| f.form().menu()) else {
            return;
        };
        if shown {
            self.merge_menu(main_menu, Some(menu));
        } else {
            self.unmerge_menu(main_menu, menu);
        }
    }

    /// `Form.Hide`.
    ///
    /// When the form's own handler is running, the hide is carried out when
    /// the handler returns (CCLCORE-03).
    pub fn hide_form(&mut self, id: impl Into<ComponentId>) {
        let id = id.into();
        if self.registry.is_taken(id) {
            self.defer_until_back(id, move |app| app.hide_form(id));
            return;
        }
        if let Some(f) = self.form_mut(id) {
            f.ctl_mut().set_visible(false);
        }
        self.auto_merge_menu(id, false);

        if let Some(frame) = self.mdi_frame_of(id) {
            if let Some(f) = self.control_mut(frame) {
                f.ctl_mut().set_visible(false);
            }
            if let Some(client) = self.control(frame).and_then(|f| f.ctl().parent()) {
                self.mdi_child_gone(id, frame, client);
            }
        }
        if self.screen.active_form == Some(id) {
            self.dispatch(id, Message::Deactivate);
            self.screen.active_form = None;
        }
        self.sync();
    }

    fn activate_form(&mut self, id: ComponentId) {
        if self.screen.active_form == Some(id) {
            return;
        }
        if let Some(old) = self.screen.active_form.take() {
            self.dispatch(old, Message::Deactivate);
        }
        self.screen.active_form = Some(id);
        self.dispatch(id, Message::Activate);
        self.notify_app(crate::appevents::AppEventKind::ActiveFormChange);
        let ac = self.form(id).and_then(|f| f.form().active_control());
        let target = ac
            .filter(|c| self.exists(*c))
            .or_else(|| self.tab_order_list(id).first().copied());
        if let Some(t) = target {
            self.screen.focus_quiet = true;
            self.set_focus(t);
            self.screen.focus_quiet = false;
        }
    }

    /// `Form.ShowModal`: runs a nested message loop until `ModalResult` is
    /// set, then hides the form and returns the result.
    pub fn show_modal(&mut self, id: impl Into<ComponentId>) -> ModalResult {
        let id = id.into();
        // CCLCORE-06: a second `show_modal` of the form from inside its own
        // loop would call `begin_modal` twice.
        if self.modal_stack.contains(&id) {
            return ModalResult::Cancel;
        }
        if self.registry.is_taken(id) {
            // A nested loop cannot be deferred (CCLCORE-03).
            eprintln!(
                "ccl: show_modal({}) called from the form's own handler; ignored",
                self.debug_name(id)
            );
            return ModalResult::Cancel;
        }
        {
            let Some(f) = self.form_mut(id) else {
                return ModalResult::Cancel;
            };
            f.form_mut().modal_result = ModalResult::None;
            f.form_mut().modal = true;
        }
        if let Some(max) = self.widgetset().max_modal_size(self)
            && let Some(c) = self.control_mut(id)
        {
            let (w, h) = (c.ctl().width(), c.ctl().height());
            if w > max.cx || h > max.cy {
                let mut k = c.ctl().constraints();
                k.min_width = k.min_width.min(max.cx);
                k.min_height = k.min_height.min(max.cy);
                c.ctl_mut().set_constraints(k);
                c.ctl_mut().set_size(w.min(max.cx), h.min(max.cy));
            }
        }
        if let Some(cell) = self.widgetset().cell_size() {
            crate::cellfit::fit_form(self, id, cell);
        }
        self.notify_app(crate::appevents::AppEventKind::ModalBegin);
        self.modal_stack.push(id);
        // A panic while the form opens (its `OnShow`) ends the modal state
        // below and goes on.
        let mut unheard = crate::fault::catch_payload(|| {
            // CCLCORE-07: the native window must exist before `begin_modal`
            // (GTK/Qt do nothing for a form without one).  The form is still
            // hidden, so nothing shows.
            self.sync();
            self.with_ws(|app, ws| ws.begin_modal(app, id));
            self.show_form(id);
            if let Some(cell) = self.widgetset().cell_size() {
                crate::cellfit::snap_form(self, id, cell);
            }
        })
        .err();
        let result = loop {
            if unheard.is_some() {
                break ModalResult::Abort;
            }
            unheard = self.guarded_round(|app| {
                app.process_messages();
                app.idle();
            });
            if unheard.is_some() {
                break ModalResult::Abort;
            }
            let Some(f) = self.form(id) else {
                break ModalResult::Cancel;
            };
            let r = f.form().modal_result();
            if r != ModalResult::None {
                break r;
            }
            if self.terminated {
                break ModalResult::Cancel;
            }
            unheard = self.guarded_round(|app| app.wait());
            if unheard.is_some() {
                break ModalResult::Abort;
            }
        };
        self.modal_stack.retain(|f| *f != id);
        // Also for a form destroyed in its loop: Win32 re-enables the other
        // windows only here (CCLCORE-06).
        self.with_ws(|app, ws| ws.end_modal(app, id));
        if self.exists(id) {
            if let Some(f) = self.form_mut(id) {
                f.form_mut().modal = false;
            }
            self.hide_form(id);
        }
        if let Some(prev) = self.modal_stack.last().copied().or(self.main_form)
            && self.exists(prev)
        {
            self.activate_form(prev);
        }
        self.notify_app(crate::appevents::AppEventKind::ModalEnd);
        if let Some(p) = unheard {
            std::panic::resume_unwind(p);
        }
        result
    }

    /// Pumps the modal loop of the innermost modal form once; used by
    /// headless tests that drive a modal form from outside.
    pub fn modal_result(&self, id: ComponentId) -> Option<ModalResult> {
        self.form(id).map(|f| f.form().modal_result())
    }

    /// `Form.Close`: `OnCloseQuery`, then `OnClose`, then hide/free/terminate.
    /// Returns `false` if the close was vetoed.
    ///
    /// When the form's own handler is running, the close is carried out when
    /// the handler returns; the result is then `true` (requested), and a veto
    /// by `OnCloseQuery` is not reported to the caller (CCLCORE-03).
    pub fn close_form(&mut self, id: impl Into<ComponentId>) -> bool {
        let id = id.into();
        if !self.exists(id) {
            return false;
        }
        if self.registry.is_taken(id) {
            self.defer_until_back(id, move |app| {
                app.close_form(id);
            });
            return true;
        }
        let q = self.dispatch(id, Message::CloseQuery(CloseQueryArgs { can_close: true }));
        let can_close = matches!(
            q,
            Some(Message::CloseQuery(CloseQueryArgs { can_close: true }))
        );
        if !can_close {
            self.sync();
            return false;
        }
        let is_modal = self
            .nearest_form(id)
            .and_then(|f| self.form(f))
            .is_some_and(|f| f.form().is_modal());
        if is_modal {
            // `OnClose` fires for a modal form too (default `caHide`);
            // `caNone` keeps it open.
            let c = self.dispatch(
                id,
                Message::Close(CloseArgs {
                    action: CloseAction::Hide,
                }),
            );
            if matches!(
                c,
                Some(Message::Close(CloseArgs {
                    action: CloseAction::None
                }))
            ) {
                self.sync();
                return false;
            }
            if let Some(f) = self.form_mut(id) {
                f.form_mut().set_modal_result(ModalResult::Cancel);
            }
            self.sync();
            return true;
        }
        let mdi_child = self.mdi_frame_of(id);
        let default_action = if self.main_form == Some(id) || mdi_child.is_some() {
            CloseAction::Free
        } else {
            CloseAction::Hide
        };
        let c = self.dispatch(
            id,
            Message::Close(CloseArgs {
                action: default_action,
            }),
        );
        let action = match c {
            Some(Message::Close(a)) => a.action,
            _ => default_action,
        };
        match action {
            CloseAction::None => {}
            CloseAction::Hide => self.hide_form(id),
            CloseAction::Minimize if mdi_child.is_some() => {
                self.set_mdi_child_state(id, WindowState::Minimized)
            }
            CloseAction::Minimize => {
                if let Some(f) = self.form_mut(id) {
                    f.form_mut().set_window_state(WindowState::Minimized);
                }
            }
            CloseAction::Free => {
                let main = self.main_form == Some(id);
                self.hide_form(id);
                self.release(id);
                if main {
                    self.terminate();
                }
            }
        }
        self.sync();
        true
    }

    /// `MessageDlg`.
    pub fn message_dlg(
        &mut self,
        caption: &str,
        msg: &str,
        dlg_type: MsgDlgType,
        buttons: MsgDlgButtons,
    ) -> ModalResult {
        crate::dialogs::prompt(self, caption, msg, dlg_type, buttons, None)
    }

    /// Tells the system why the session must not end now (`None` clears
    /// it).  On Windows the veto of a logoff or shutdown has to be set in
    /// advance: the system asks before the application's event loop can
    /// answer `OnQueryEndSession`.
    pub fn set_session_end_blocker(&mut self, reason: Option<&str>) {
        self.with_ws(|_, ws| ws.set_session_end_blocker(reason));
    }

    /// `ShowMessage`.
    pub fn show_message(&mut self, msg: &str) {
        let title = self.title.clone();
        self.message_dlg(
            &title,
            msg,
            MsgDlgType::Information,
            MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
        );
    }

    // ---- the message loop -------------------------------------------------

    /// `Application.Terminate`.
    pub fn terminate(&mut self) {
        self.terminated = true;
    }
    pub fn terminated(&self) -> bool {
        self.terminated
    }

    /// `Application.Run`: shows the main form, loops until terminated, then
    /// tears everything down with [`App::shutdown`].
    pub fn run(&mut self) {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.run_loop()));
        // CCLCORE-04: `OnDestroy` and `before_destruction` also run when the
        // program ends by `terminate`, `Quit` or the end of the session.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.shutdown()));
        self.with_ws(|_, ws| ws.terminate());
        if let Err(p) = r {
            std::panic::resume_unwind(p);
        }
    }

    /// [`App::run`] without the teardown: the components are still there
    /// when it returns (for tests that look at the state afterwards).
    pub fn run_loop(&mut self) {
        if let Some(mf) = self.main_form {
            self.show_form(mf);
        }
        while !self.terminated {
            if let Some(p) = self.guarded_round(|app| {
                app.process_messages();
                app.idle();
                if !app.terminated {
                    app.wait();
                }
            }) {
                std::panic::resume_unwind(p);
            }
        }
    }

    /// What [`App::run`] does when the loop ends: destroys every component
    /// that has no owner (the main form last), so `OnDestroy` and
    /// `before_destruction` run (settings are saved).  Call it yourself if you
    /// drive the loop with `process_messages` / `idle`.  Idempotent (CCLCORE-04).
    pub fn shutdown(&mut self) {
        if self.shut_down {
            return;
        }
        self.shut_down = true;
        self.terminated = true;
        // Taken out, so that `destroy_in_batch`'s main-form branch is moot.
        let main = self.main_form.take();
        let mut roots: Vec<ComponentId> = self
            .registry
            .ids()
            .into_iter()
            .filter(|id| {
                self.registry
                    .get_dyn(*id)
                    .is_some_and(|c| c.base().owner().is_none())
            })
            .collect();
        roots.reverse();
        if let Some(m) = main
            && let Some(pos) = roots.iter().position(|r| *r == m)
        {
            let m = roots.remove(pos);
            roots.push(m);
        }
        for id in roots {
            let _ = crate::fault::catch(|| self.destroy(id));
        }
        let _ = crate::fault::catch(|| self.run_pending_destroys());
    }

    /// One round of a message loop (`Run`, `ShowModal`), as the VCL's
    /// `Application.HandleException` runs it: a panic in an event handler
    /// is reported through [`App::handle_exception`] (`OnException`) and
    /// the loop goes on.  What the panic passed through was put back on
    /// the way (taken components, the widgetset, event handlers; see
    /// [`crate::fault`]).
    ///
    /// Unattended (a headless or scripted run: a test) with no `OnException`
    /// handler, nobody would see the report or end the loop (a failed
    /// assertion in a handler a modal dialog waits on would hang the test):
    /// the panic is returned, for the loop to clean up and go on with it.
    fn guarded_round(&mut self, f: impl FnOnce(&mut App)) -> Option<Box<dyn std::any::Any + Send>> {
        match crate::fault::catch_payload(|| f(self)) {
            Ok(()) => None,
            Err(p) if self.panics_unheard() => Some(p),
            Err(p) => {
                self.recover_from_panic(crate::fault::panic_message(&*p));
                None
            }
        }
    }

    /// No one hears of a recovered panic: no `OnException` handler, no
    /// framework listener, and nobody at the screen.
    fn panics_unheard(&self) -> bool {
        !self.on_exception.is_assigned()
            && self.fw.listeners.is_empty()
            && self.ws_ref().is_some_and(|ws| ws.unattended())
    }

    #[cold]
    #[inline(never)]
    fn recover_from_panic(&mut self, message: String) {
        let text = format!("Internal error (recovered): {message}");
        // A handler of the report that panics too is not reported again.
        let _ = crate::fault::catch(|| self.handle_exception(text));
    }

    /// `Application.ProcessMessages`: native events, cross-thread jobs,
    /// queued messages, then the sync pass.
    pub fn process_messages(&mut self) {
        let mut incoming = Vec::new();
        self.with_ws(|app, ws| {
            #[cfg(windows)]
            let _nested = NestedHook::install(app);
            ws.poll_events(app, &mut incoming)
        });
        coalesce_mouse_moves(&mut incoming);
        for ev in incoming {
            self.handle_input(ev);
        }
        // Panics caught inside window procedures, recursions cut off.
        if crate::fault::has_recovered() {
            for text in crate::fault::take_recovered() {
                self.handle_exception(text);
            }
        }
        // Only what is queued now: a task re-queuing itself (`yield_now`) or
        // a busy producer must not keep the loop from input and painting
        // (CCLCORE-05).  The rest runs in the next round.
        // The snapshot lives in `sync_carry`, so what a panicking job leaves
        // is not lost and a nested loop (a modal dialog opened by a job)
        // goes on with the rest.
        self.sync_carry.extend(self.sync_rx.try_iter());
        for _ in 0..self.sync_carry.len() {
            let Some(job) = self.sync_carry.pop_front() else {
                break;
            };
            self.sync_pending
                .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            job(self);
        }
        let mut guard = 0;
        while let Some((id, msg, user)) = self.queue.pop_front() {
            if user {
                self.as_user_input(|app| app.dispatch(id, msg));
            } else {
                self.dispatch(id, msg);
            }
            guard += 1;
            if guard > 10_000 {
                break;
            }
        }
        self.run_async_calls();
        self.sync();
        self.run_pending_destroys();
    }

    /// The window of `form` was moved or resized (by the user or the window manager).
    fn window_moved(&mut self, form: ComponentId, bounds: Rect) {
        let bounds = self.snap_to_screen(form, bounds);
        // A terminal cannot grow past its screen: there the minimum size of a form (a desktop window's) gives way
        // when the screen is smaller, so that nothing of the form lies off the screen.
        let terminal = self.metrics().character_cell().is_some();
        if let Some(c) = self.control_mut(form) {
            let kept = c.ctl().constraints();
            if terminal {
                let mut k = kept;
                k.min_width = k.min_width.min(bounds.width());
                k.min_height = k.min_height.min(bounds.height());
                c.ctl_mut().constraints = k;
            }
            c.ctl_mut().set_bounds_rect(bounds);
            c.ctl_mut().constraints = kept;
        }
        // (On a terminal it is the widgetset fitting the main form to the screen: a window opened over it stays active.)
        if !terminal && self.form(form).is_some() && self.screen.active_form != Some(form) {
            self.activate_form(form);
        }
        self.sync();
        #[cfg(feature = "layout-core")]
        self.refresh_form_configuration(form);
    }

    /// The window of `form` was maximized, minimized or restored.
    fn window_state_event(&mut self, form: ComponentId, state: WindowState, restored: Rect) {
        let old = self.form(form).map(|f| f.form().window_state());
        if let Some(f) = self.form_mut(form) {
            // The window is already in that state: no sync back.
            let fb = f.form_mut();
            fb.window_state = state;
            fb.restored_bounds = (state != WindowState::Normal).then_some(restored);
        }
        if let Some(old) = old
            && old != state
        {
            self.window_state_changed(form, old, state);
        }
    }

    /// Routes one widgetset event.
    pub fn handle_input(&mut self, ev: InputEvent) {
        if self.events.on_user_input.is_assigned()
            && !matches!(ev, InputEvent::Message(..) | InputEvent::Command(_))
        {
            let mut e = ev.clone();
            AppEvent::fire(self, |app| &mut app.events.on_user_input, &mut e);
        }
        // What the user did (not focus echoes, window moves, timers).
        let user = matches!(
            ev,
            InputEvent::KeyDown { .. }
                | InputEvent::KeyUp { .. }
                | InputEvent::KeyPress(_)
                | InputEvent::MouseDown { .. }
                | InputEvent::MouseUp { .. }
                | InputEvent::DblClick { .. }
                | InputEvent::CloseRequest(_)
                | InputEvent::MenuClick(_)
                | InputEvent::Command(_)
        );
        if user {
            self.as_user_input(|app| app.route_input(ev));
        } else {
            self.route_input(ev);
        }
    }

    fn route_input(&mut self, ev: InputEvent) {
        match ev {
            InputEvent::Message(id, msg) => {
                let user = matches!(
                    msg,
                    Message::Click
                        | Message::DblClick
                        | Message::NativeTextChanged(_)
                        | Message::NativeSelectionChanged(_)
                );
                if user {
                    self.user_input_serial += 1;
                }
                // A native control takes presses, wheels and list openings itself: they never pass
                // `mouse_down`, yet a hint must not outlive them.
                if matches!(
                    &msg,
                    Message::Click
                        | Message::DblClick
                        | Message::MouseWheel(_)
                        | Message::MouseWheelHorz(_)
                        | Message::NativeSelectionChanged(_)
                ) || matches!(&msg, Message::User(a) if a.id == crate::stdctrls::CB_NATIVE_DROPPED_DOWN)
                {
                    self.cancel_hint();
                }
                self.queue.push_back((id, msg, user));
            }
            InputEvent::KeyDown { key, shift } => {
                self.key_down(key, shift);
            }
            InputEvent::KeyUp { key, shift } => self.key_up(key, shift),
            InputEvent::NativePress => self.cancel_hint(),
            InputEvent::KeyPress(ch) => {
                self.key_press(ch);
            }
            InputEvent::MouseDown {
                form,
                button,
                shift,
                pos,
            } => self.mouse_down(form, button, shift, pos),
            InputEvent::DblClick { form, pos } => self.dbl_click(form, pos),
            InputEvent::MouseUp {
                form,
                button,
                shift,
                pos,
            } => self.mouse_up(form, button, shift, pos),
            InputEvent::MouseMove { form, shift, pos } => self.mouse_move(form, shift, pos),
            InputEvent::CloseRequest(form) => {
                self.close_form(form);
            }
            InputEvent::MenuClick(item) => {
                self.menu_click(item);
            }
            InputEvent::Tray(id, ev) => {
                if let Some(relay) = self.fw.tray {
                    relay(self, id, ev);
                }
                self.sync();
            }
            InputEvent::FocusChanged(target) => self.native_focus_changed(target),
            InputEvent::Activated(form) => {
                if self.form(form).is_some() {
                    self.activate_form(form);
                    self.sync();
                }
            }
            // A form whose own code is running a modal dialog is out of the
            // registry: what the window did meanwhile (maximized behind the
            // dialog) waits for it, else the form kept its old layout.
            InputEvent::WindowMoved { form, bounds } => {
                self.defer_until_back(form, move |app| app.window_moved(form, bounds))
            }
            InputEvent::WindowStateChanged {
                form,
                state,
                restored,
            } => self.defer_until_back(form, move |app| {
                app.window_state_event(form, state, restored)
            }),
            InputEvent::DpiChanged { form, ppi } => {
                self.defer_until_back(form, move |app| app.monitor_dpi_changed(form, ppi))
            }
            InputEvent::Command(cmd) => self.run_command(cmd),
            InputEvent::Quit => self.terminate(),
            InputEvent::DropFiles { form, files, pos } => self.drop_files(form, files, pos),
            InputEvent::MenuBarContext { form, pos } => self.menu_bar_context(form, pos),
            InputEvent::AppActivate(active) => self.app_activated(active),
            InputEvent::SettingChange(section) => self.setting_changed(section),
            InputEvent::QueryEndSession => {
                self.query_end_session();
            }
            InputEvent::EndSession => self.end_session(),
        }
    }

    /// Delivers a text command to `on_command` handlers.
    pub fn run_command(&mut self, cmd: String) {
        let mut cmd = cmd;
        AppEvent::fire(self, |app| &mut app.on_command, &mut cmd);
        self.sync();
    }

    /// The native focus moved on its own (the widgetset reports it); updates
    /// bookkeeping and dispatches `KillFocus`/`SetFocus` without asking the
    /// widgetset to move focus again.
    pub fn native_focus_changed(&mut self, target: Option<ComponentId>) {
        if self.screen.focused == target {
            return;
        }
        if let Some(o) = self.screen.focused
            && !crate::controls::focus_may_move(self, o, target)
        {
            // Validation kept focus where it was: back to it natively.
            self.with_ws(|app, ws| ws.set_focus(app, o));
            self.sync();
            return;
        }
        if let Some(o) = self.screen.focused.take() {
            self.kill_focus(o);
        }
        if let Some(t) = target.filter(|t| self.exists(*t)) {
            self.screen.focused = Some(t);
            if let Some(form) = self.parent_form(t) {
                if let Some(f) = self.form_mut(form) {
                    f.form_mut().active_control = Some(t);
                }
                if self.screen.active_form != Some(form) {
                    self.activate_form(form);
                }
            }
            self.dispatch(t, Message::SetFocus);
        }
        self.notify_app(crate::appevents::AppEventKind::ActiveControlChange);
        self.sync();
    }

    fn run_pending_destroys(&mut self) {
        let pending = std::mem::take(&mut self.pending_destroy);
        for id in pending {
            self.destroy(id);
        }
    }

    /// `Application.Idle`: `OnIdle`, idle components (timers, actions).
    pub fn idle(&mut self) {
        self.update_hint();
        self.drag_idle();
        crate::visuals::tick(self);
        let mut args = IdleArgs { done: true };
        AppEvent::fire(self, |app| &mut app.on_idle, &mut args);
        self.relay(crate::appevents::AppEventKind::Idle, &mut args);
        self.check_clipboard();

        // Edits in bound controls reach their records before the
        // navigators and grids look.
        #[cfg(feature = "db")]
        crate::db::sync_bindings(self);
        for id in self.registry.ids() {
            let wants = self.registry.get_dyn(id).is_some_and(|c| c.wants_idle());
            if wants {
                self.with_taken(id, |app, c| c.idle(app));
            }
        }
        // Bindings whose source or target changed (see `binding::notify`).
        #[cfg(feature = "binding")]
        crate::binding::notify::idle_pass(self);
        self.last_idle = Instant::now();
        self.sync();
        self.run_pending_destroys();
    }

    fn wait(&mut self) {
        let timeout = self
            .next_timer_deadline()
            .map(|d| d.saturating_duration_since(Instant::now()));
        let timeout = Some(idle_cadence(timeout));
        // Jobs queued during the last drain run at once (CCLCORE-05).
        let timeout = if self.sync_pending.load(std::sync::atomic::Ordering::SeqCst) > 0 {
            Some(Duration::ZERO)
        } else {
            timeout
        };
        // A hover fade under way: the next frame soon.
        let timeout = if crate::visuals::animating() {
            timeout.map(|t| t.min(Duration::from_millis(15)))
        } else {
            timeout
        };
        // A frame an animated control asked for (`motion::request_frame`).
        let timeout = crate::motion::shorten_wait(timeout);
        self.with_ws(|app, ws| ws.wait_event(app, timeout));
    }

    fn next_timer_deadline(&self) -> Option<Instant> {
        self.registry
            .iter()
            .filter_map(|(_, c)| {
                let t = c.downcast_ref::<crate::extctrls::Timer>()?;
                t.deadline()
            })
            .min()
    }

    /// How long the last update of the screen took: layout, widgetset
    /// changes and painting.  Controls that follow the mouse live (a
    /// splitter) use it to not update faster than the machine can show.
    pub fn frame_cost(&self) -> Duration {
        self.frame_cost
    }

    /// Runs `process_messages` + `idle` `n` times – useful in tests.
    pub fn pump(&mut self, n: usize) {
        for _ in 0..n {
            self.process_messages();
            self.idle();
        }
    }

    // ---- the sync pass ----------------------------------------------------

    /// Applies pending layout, auto-size and widgetset updates, dispatching
    /// `Size`/`Move`/`ShowWindow`/... messages for changed controls, until
    /// nothing is dirty; then paints.
    pub fn sync(&mut self) {
        if self.in_sync {
            return;
        }
        // What the last event changed reaches the controls bound to it
        // before they are laid out and painted.
        #[cfg(feature = "binding")]
        if crate::binding::notify::pending(self) {
            crate::binding::notify::pass(self, false);
        }
        self.in_sync = true;
        // A panic in a handler the pass runs must not leave `in_sync` set
        // (no sync, no painting ever after).
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.sync_pass()));
        crate::styles::end_paint();
        self.in_sync = false;
        if let Err(p) = r {
            std::panic::resume_unwind(p);
        }
    }

    fn sync_pass(&mut self) {
        let started = Instant::now();
        let mut changed = false;
        for _ in 0..32 {
            self.flush_menu_changes();
            // Layout requests.
            let mut parents = std::mem::take(&mut self.pending_layout);
            // A set beside the list: a loaded form has every control dirty
            // (`contains` on the list was quadratic).
            let mut listed = std::mem::take(&mut self.pending_layout_set);
            for (id, c) in self.registry.iter() {
                if let Some(c) = c.as_control()
                    && c.ctl().dirty().contains(Dirty::LAYOUT)
                    && !listed.contains(&id)
                    && self.can_have_handle(id)
                {
                    listed.insert(id);
                    parents.push(id);
                }
            }
            for p in &parents {
                layout::align_controls(self, *p);
            }
            // Dirty controls.
            let dirty: Vec<(ComponentId, Dirty)> = self
                .registry
                .iter()
                .filter_map(|(id, c)| c.as_control().map(|c| (id, c.ctl().dirty())))
                .filter(|(id, d)| !d.is_empty() && self.can_have_handle(*id))
                .collect();
            if dirty.is_empty() && parents.is_empty() {
                break;
            }
            changed = true;
            self.with_ws(|_, ws| ws.begin_sync_round());
            for (id, d) in dirty {
                if !self.exists(id) {
                    continue;
                }
                if d.contains(Dirty::TEXT | Dirty::FONT | Dirty::CONTENT)
                    || (d.contains(Dirty::BOUNDS)
                        && self
                            .control(id)
                            .is_some_and(|c| c.preferred_size(self.metrics()).is_none()))
                {
                    layout::auto_size(self, id);
                }
                if d.contains(Dirty::RECREATE) {
                    self.recreate_handle(id);
                }
                self.ensure_handle(id);
                let d = self.control(id).map_or(d, |c| c.ctl().dirty());
                self.with_ws(|app, ws| ws.sync_control(app, id, d));
                let (sized, moved, visible, parent) = match self.control_mut(id) {
                    Some(c) => {
                        let b = c.ctl_mut();
                        b.dirty = Dirty::NONE;
                        let s = std::mem::replace(&mut b.sized, false);
                        let m = std::mem::replace(&mut b.moved, false);
                        (s, m, b.visible, b.parent)
                    }
                    None => continue,
                };
                if d.contains(Dirty::BOUNDS) {
                    if sized {
                        if let Some(c) = self.control_mut(id) {
                            c.ctl_mut().dirty.insert(Dirty::LAYOUT | Dirty::PAINT);
                        }
                        self.dispatch(id, Message::Size);
                    }
                    if moved {
                        self.dispatch(id, Message::Move);
                    }
                    if let Some(p) = parent {
                        self.request_align(p);
                        if self.control(p).is_some_and(|c| c.ctl().auto_size())
                            && let Some(pc) = self.control_mut(p)
                        {
                            pc.ctl_mut().dirty.insert(Dirty::CONTENT);
                        }
                    }
                }
                if d.contains(Dirty::VISIBLE) {
                    self.dispatch(id, Message::ShowWindow(visible));
                    if let Some(p) = parent {
                        self.request_align(p);
                    }
                    // Hiding the focused control (or a container of it)
                    // moves focus on, as the native focus would.
                    if !visible
                        && self.form(id).is_none()
                        && let Some(f) = self.screen.focused.filter(|f| self.is_ancestor_of(id, *f))
                    {
                        self.focus_away_from(f);
                    }
                    if self.form(id).is_some() {
                        if visible {
                            self.with_taken(id, |app, c| c.as_form_mut().unwrap().do_show(app));
                        } else {
                            self.with_taken(id, |app, c| c.as_form_mut().unwrap().do_hide(app));
                        }
                    }
                }
                if d.contains(Dirty::ENABLED) {
                    let enabled = self.control(id).is_none_or(|c| c.ctl().enabled());
                    self.dispatch(id, Message::Enable(enabled));
                    if !enabled && self.screen.focused == Some(id) {
                        self.focus_away_from(id);
                    }
                }
                if d.contains(Dirty::TEXT) {
                    self.dispatch(id, Message::TextChanged);
                }
                if d.contains(Dirty::FONT) {
                    self.dispatch(id, Message::FontChanged);
                    self.propagate_to_children(id, |c| c.parent_font, Dirty::FONT);
                }
                if d.contains(Dirty::COLOR) {
                    self.dispatch(id, Message::ColorChanged);
                    self.propagate_to_children(id, |c| c.parent_color, Dirty::COLOR);
                }
                if d.contains(Dirty::PAINT | Dirty::BOUNDS | Dirty::VISIBLE | Dirty::CONTENT) {
                    self.paint_requested = true;
                }
            }
            self.with_ws(|app, ws| ws.end_sync_round(app));
        }
        // Overlay marks (the designer's handles and guides).
        let overlays: Vec<ComponentId> = self
            .registry
            .iter()
            .filter_map(|(id, c)| {
                c.as_control()
                    .filter(|c| {
                        c.native_kind() == crate::controls::NativeKind::Overlay
                            && c.ctl().handle().is_some()
                    })
                    .map(|_| id)
            })
            .collect();
        for id in overlays {
            let marks = self
                .control(id)
                .map(|c| {
                    if self.is_showing(id) {
                        c.overlay_marks(self)
                    } else {
                        Vec::new()
                    }
                })
                .unwrap_or_default();
            self.with_ws(|app, ws| ws.set_overlay(app, id, &marks));
        }
        self.with_ws(|app, ws| ws.paint(app));
        // A form that is taken out (it is handling a command) could not be
        // painted now; keep the request for the next sync.
        let some_form_taken = self.screen.forms.iter().any(|f| self.registry.is_taken(*f));
        if !some_form_taken {
            self.paint_requested = false;
        }
        if changed {
            self.frame_cost = started.elapsed();
        }
    }

    fn propagate_to_children(
        &mut self,
        id: ComponentId,
        pred: fn(&crate::controls::ControlBase) -> bool,
        flag: Dirty,
    ) {
        let kids: Vec<ComponentId> = self
            .control(id)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default();
        for k in kids {
            if let Some(c) = self.control_mut(k)
                && pred(c.ctl())
            {
                c.ctl_mut().dirty.insert(flag | Dirty::PAINT);
            }
        }
    }

    /// Whether `id` can get a native window now: forms always can, other
    /// controls only once their parent chain ends at a form (a native child
    /// window needs a parent).  Controls that cannot stay dirty until they
    /// are parented.  A taken ancestor counts if it already has a handle.
    fn can_have_handle(&self, id: ComponentId) -> bool {
        let mut cur = id;
        for _ in 0..MAX_PARENT_DEPTH {
            let Some(c) = self.control(cur) else {
                return self.with_handle.contains(&cur);
            };
            match c.ctl().parent() {
                Some(p) => cur = p,
                None => return c.as_form().is_some(),
            }
        }
        false
    }

    /// `RecreateWnd`: drops the native window of `id` so the next
    /// `ensure_handle` makes a new one with the current styles, and marks
    /// everything to be pushed to it.  Only for controls without child
    /// controls (their native children would die with it); others keep
    /// their window.
    fn recreate_handle(&mut self, id: ComponentId) {
        let Some(c) = self.control(id) else { return };
        let Some(h) = c.ctl().handle() else { return };
        if !c.ctl().children().is_empty() || c.as_form().is_some() {
            return;
        }
        let focused = self.screen.focused == Some(id);
        self.dispatch(id, Message::Destroy);
        self.with_ws(|app, ws| ws.destroy_handle(app, id, h));
        self.with_handle.remove(&id);
        if let Some(c) = self.control_mut(id) {
            let b = c.ctl_mut();
            b.handle = None;
            b.dirty.insert(Dirty::ALL);
            b.dirty.remove(Dirty::RECREATE);
        }
        self.ensure_handle(id);
        if focused {
            self.with_ws(|app, ws| ws.set_focus(app, id));
        }
    }

    /// Destroys the native windows of `id` and the controls inside it (the
    /// deepest first); the next sync makes them again.
    fn drop_handles(&mut self, id: ComponentId) {
        let mut ids = self.descendants(id);
        ids.reverse();
        ids.push(id);
        for c in ids {
            let Some(h) = self.control(c).and_then(|x| x.ctl().handle()) else {
                continue;
            };
            self.dispatch(c, Message::Destroy);
            self.with_ws(|app, ws| ws.destroy_handle(app, c, h));
            self.with_handle.remove(&c);
            if let Some(x) = self.control_mut(c) {
                let b = x.ctl_mut();
                b.handle = None;
                b.dirty.insert(Dirty::ALL);
            }
        }
    }

    fn ensure_handle(&mut self, id: ComponentId) {
        let (has, parent) = match self.control(id) {
            Some(c) => (c.ctl().handle().is_some(), c.ctl().parent()),
            None => return,
        };
        if has {
            return;
        }
        if let Some(p) = parent {
            self.ensure_handle(p);
        }
        let h = self.with_ws(|app, ws| ws.create_handle(app, id));
        if let Some(c) = self.control_mut(id) {
            c.ctl_mut().handle = Some(h);
        }
        self.with_handle.insert(id);
        self.dispatch(id, Message::Create);
        // A focused control made again (re-parented) keeps the keyboard.
        if self.screen.focused == Some(id) {
            self.with_ws(|app, ws| ws.set_focus(app, id));
        }
    }

    /// Visible top-level forms to repaint: all of them when anything
    /// changed since the last paint (custom-drawn widgetsets re-render
    /// whole windows; native ones invalidate per control and ignore this).
    pub fn paint_pending_forms(&self) -> Vec<ComponentId> {
        if !self.paint_requested {
            return Vec::new();
        }
        self.top_level_forms()
            .into_iter()
            .filter(|f| self.is_showing(*f))
            .collect()
    }
    /// Asks for a repaint of every visible top-level form on the next sync.
    pub fn request_paint(&mut self) {
        self.paint_requested = true;
    }

    /// The default report of [`App::handle_exception`] (CCLCORE-10).
    fn show_exception_box(&mut self, message: &str) {
        let attended = self.ws_ref().is_some_and(|ws| !ws.unattended());
        // No widgetset: we are inside one of its calls.  A report while the
        // box is up (a panic in paint) only goes to stderr.
        if !attended || self.showing_exception {
            return;
        }
        // The same message within 2 seconds is not shown again.
        let now = Instant::now();
        if let Some((m, at)) = &self.last_exception
            && m == message
            && now.duration_since(*at) < Duration::from_secs(2)
        {
            return;
        }
        self.last_exception = Some((message.to_string(), now));
        let title = if self.title.is_empty() {
            crate::extra::appstorage::application_name()
        } else {
            self.title.clone()
        };
        self.showing_exception = true;
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.message_dlg(
                &title,
                message,
                MsgDlgType::Error,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
        }));
        self.showing_exception = false;
        if let Err(p) = r {
            std::panic::resume_unwind(p);
        }
    }

    /// Handles an error reported by a handler: fires `OnException`, or
    /// prints to stderr when no handler is installed.
    ///
    /// Without a handler or listener an attended program also shows the
    /// message in an error box (as the VCL's `HandleException` does); assigning
    /// a handler to `on_exception` replaces that default (CCLCORE-10).
    pub fn handle_exception(&mut self, message: impl Into<String>) {
        let mut args = ExceptionArgs {
            message: message.into(),
        };
        if !self.on_exception.is_assigned() && self.fw.listeners.is_empty() {
            eprintln!("{}: {}", self.title, args.message);
            self.show_exception_box(&args.message);
            return;
        }
        AppEvent::fire(self, |app| &mut app.on_exception, &mut args);
        self.relay(crate::appevents::AppEventKind::Exception, &mut args);
    }
}

/// `app[button].set_caption("OK")`: the component behind a typed handle.
/// Panics when it was destroyed, or is taken out because one of its own
/// event hooks is running (use `app.get` to handle that case).
impl<T: Component> std::ops::Index<crate::component::Handle<T>> for App {
    type Output = T;
    fn index(&self, h: crate::component::Handle<T>) -> &T {
        match self.get::<T>(h) {
            Some(c) => c,
            None => panic!(
                "app[{:?}]: no such {} (destroyed, or taken out while its own hook runs)",
                h.id(),
                std::any::type_name::<T>()
            ),
        }
    }
}

impl<T: Component> std::ops::IndexMut<crate::component::Handle<T>> for App {
    fn index_mut(&mut self, h: crate::component::Handle<T>) -> &mut T {
        let id = h.id();
        match self.get_mut::<T>(h) {
            Some(c) => c,
            None => panic!(
                "app[{:?}]: no such {} (destroyed, or taken out while its own hook runs)",
                id,
                std::any::type_name::<T>()
            ),
        }
    }
}

/// What an Alt + letter accelerator does (see `App::accelerator`).
enum Accelerator {
    /// Selects the page of the page control.
    Page(ComponentId, ComponentId),
    /// Selects the tab of the tab control.
    Tab(ComponentId, usize),
    Focus(ComponentId),
    /// Focuses and clicks a button or check box.
    Click(ComponentId),
    /// Opens the ribbon tab whose key tip is the letter.
    Ribbon(ComponentId),
}

/// The letter or digit of an accelerator key, lower case.
fn accel_key_char(key: VirtualKey) -> Option<char> {
    match key.0 {
        0x30..=0x39 | 0x41..=0x5A => Some((key.0 as u8 as char).to_ascii_lowercase()),
        _ => None,
    }
}

/// Ctrl+Tab / Ctrl+PgDn (next) and Shift+Ctrl+Tab / Ctrl+PgUp (previous):
/// the keys that switch pages.  Whether the key goes forward.
fn page_key(key: VirtualKey, shift: ShiftState) -> Option<bool> {
    let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
    match key {
        VirtualKey::TAB if shift == ctrl => Some(true),
        VirtualKey::TAB if shift == ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]) => {
            Some(false)
        }
        VirtualKey::NEXT if shift == ctrl => Some(true),
        VirtualKey::PRIOR if shift == ctrl => Some(false),
        _ => None,
    }
}

/// The longest one wait for events may last: the time to the next `Timer`
/// deadline, but never more than the 50 ms idle cadence the components
/// that advance in `idle` rely on (CTRLS-02).
fn idle_cadence(timer: Option<Duration>) -> Duration {
    let idle = Duration::from_millis(50);
    timer.map_or(idle, |t| t.min(idle))
}

#[cfg(test)]
mod idle_cadence_tests {
    use super::*;

    #[test]
    fn idle_cadence_with_a_slow_timer() {
        let ms = Duration::from_millis;
        assert_eq!(idle_cadence(Some(Duration::from_secs(60))), ms(50));
        assert_eq!(idle_cadence(None), ms(50));
        assert_eq!(idle_cadence(Some(ms(10))), ms(10));
        assert_eq!(idle_cadence(Some(ms(0))), ms(0));
    }
}

#[cfg(windows)]
thread_local! {
    /// The application while its widgetset is inside `poll_events`, for a native modal loop
    /// (window resize, menu, scroll bar) to run application rounds (WIN32-04). Null otherwise,
    /// and while such a round runs.
    static NESTED_APP: std::cell::Cell<*mut App> = const { std::cell::Cell::new(std::ptr::null_mut()) };
    static IN_NESTED_ROUND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Makes `app` reachable by [`run_nested_round`] while it lives.
#[cfg(windows)]
struct NestedHook(*mut App);
#[cfg(windows)]
impl NestedHook {
    fn install(app: &mut App) -> NestedHook {
        if IN_NESTED_ROUND.with(|n| n.get()) {
            return NestedHook(std::ptr::null_mut());
        }
        NestedHook(NESTED_APP.with(|n| n.replace(app as *mut App)))
    }
}
#[cfg(windows)]
impl Drop for NestedHook {
    fn drop(&mut self) {
        if !IN_NESTED_ROUND.with(|n| n.get()) {
            NESTED_APP.with(|n| n.set(self.0));
        }
    }
}

/// One application round for a widgetset that is inside a native modal loop, called from its
/// window procedure while `poll_events` runs: lends it `ws` (the widgetset that is dispatching)
/// to the application again and runs the usual round, but the widgetset must not pump messages
/// in it. False when no round could run (not inside `poll_events`, or a round already runs).
#[cfg(windows)]
pub(crate) fn run_nested_round(ws: *mut dyn Widgetset) -> bool {
    let p = NESTED_APP.with(|n| n.replace(std::ptr::null_mut()));
    if p.is_null() {
        return false;
    }
    IN_NESTED_ROUND.with(|n| n.set(true));
    // SAFETY: `p` was made from the `&mut App` of the `poll_events` call that is still running
    // on this thread's stack, and is taken out of the cell, so no second round can start.
    // `ws` is the widgetset that call lent out; the box made here is put back as a raw
    // pointer before returning, so it is never dropped.
    let app = unsafe { &mut *p };
    let prior = app.ws.replace(unsafe { Box::from_raw(ws) });
    debug_assert!(prior.is_none());
    std::mem::forget(prior);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.process_messages()));
    if let Some(b) = app.ws.take() {
        let _ = Box::into_raw(b);
    }
    IN_NESTED_ROUND.with(|n| n.set(false));
    NESTED_APP.with(|n| n.set(p));
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
    true
}
