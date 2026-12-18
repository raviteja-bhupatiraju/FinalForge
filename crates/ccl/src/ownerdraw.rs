//! Owner draw: events that run while a control paints (`OnPaint`,
//! `OnDrawItem`, `OnDrawCell`, `OnMeasureItem`).
//!
//! A control paints in [`Control::paint_with_app`](crate::controls::Control::paint_with_app),
//! which gets the application *shared* (`&App`): the widgetset is in the
//! middle of drawing the whole form.  An ordinary [`Event`](crate::event::Event)
//! handler needs `&mut App`, so it cannot run there.  A [`PaintEvent`] is
//! the paint-time event kind: its handlers get
//!
//! * `app`: the application, shared (read other components, no changes),
//! * `sender`: the control that paints, shared,
//! * `canvas`: what to draw on (origin at the control's top-left corner),
//! * `args`: the event's arguments ([`PaintArgs`], [`DrawItemArgs`], ...),
//!   mutable so that a handler can say it drew an item (`handled`) or give
//!   its size ([`MeasureItemArgs`]).
//!
//! It is published like any event (`OnPaint: Event (on_paint_event)` in
//! [`published!`](crate::published)), streams as `OnPaint = PaintBox1Paint`
//! and binds by name through the [`MethodTable`]: register paint handlers
//! with [`MethodTable::register_paint`], [`register_paint_for`](MethodTable::register_paint_for)
//! or [`register_paint_form`](MethodTable::register_paint_form), or write
//! them as `&self` methods of a form view:
//!
//! ```ignore
//! #[ccl::handlers]
//! impl Form1 {
//!     fn paint_box1_paint(&self, sender: &PaintBox, canvas: &mut dyn Canvas, args: &mut PaintArgs) {
//!         canvas.fill_rect(args.rect, Color::WHITE);
//!     }
//! }
//! ```
//!
//! A handler that wants to change something (start a timer, set a caption)
//! does it from an ordinary event; painting only draws.
//!
//! A control fires a paint event from `paint_with_app` with
//! [`PaintEvent::fire`].  Nothing is taken out of the control (the
//! handlers only read it), so firing costs a check of an empty `Vec` when
//! no handler is bound.

use std::cell::RefCell;
use std::rc::Rc;

use crate::app::App;
use crate::component::Component;
use crate::controls::PaintInfo;
use crate::event::{FormView, MethodTable, Sender};
use crate::graphics::Canvas;
use crate::reflect::{ErasedHandler, PropError};
use crate::types::{Color, Font, Rect};

/// The boxed paint-time handler type.
pub type PaintHandlerFn<A> = dyn FnMut(&App, &dyn Component, &mut dyn Canvas, &mut A);
/// A shared, clonable paint-time handler.
pub type PaintHandler<A> = Rc<RefCell<PaintHandlerFn<A>>>;

/// A paint-time event property (`OnPaint`, `OnDrawItem`).  Multicast like
/// [`Event`](crate::event::Event): [`set`](Self::set) replaces,
/// [`add`](Self::add) appends.
pub struct PaintEvent<A> {
    handlers: Vec<PaintHandler<A>>,
    name: Option<String>,
}

impl<A> Default for PaintEvent<A> {
    fn default() -> Self {
        PaintEvent {
            handlers: Vec::new(),
            name: None,
        }
    }
}

impl<A> Clone for PaintEvent<A> {
    fn clone(&self) -> Self {
        PaintEvent {
            handlers: self.handlers.clone(),
            name: self.name.clone(),
        }
    }
}

impl<A> std::fmt::Debug for PaintEvent<A> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "PaintEvent({} handlers{})",
            self.handlers.len(),
            match &self.name {
                Some(n) => format!(", name={n}"),
                None => String::new(),
            }
        )
    }
}

impl<A: 'static> PaintEvent<A> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces all handlers with `f` (`OnPaint := Handler`).
    pub fn set<F>(&mut self, f: F) -> &mut Self
    where
        F: FnMut(&App, &dyn Component, &mut dyn Canvas, &mut A) + 'static,
    {
        self.handlers.clear();
        self.handlers.push(Rc::new(RefCell::new(f)));
        self
    }

    /// Appends a handler (multicast).
    pub fn add<F>(&mut self, f: F) -> &mut Self
    where
        F: FnMut(&App, &dyn Component, &mut dyn Canvas, &mut A) + 'static,
    {
        self.handlers.push(Rc::new(RefCell::new(f)));
        self
    }

    /// Appends an already shared handler.
    pub fn add_shared(&mut self, h: PaintHandler<A>) -> &mut Self {
        self.handlers.push(h);
        self
    }

    /// Removes all handlers (`OnPaint := nil`).
    pub fn clear(&mut self) {
        self.handlers.clear();
        self.name = None;
    }

    /// `Assigned(OnPaint)`.
    pub fn is_assigned(&self) -> bool {
        !self.handlers.is_empty()
    }

    pub fn len(&self) -> usize {
        self.handlers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.handlers.is_empty()
    }

    /// The method name this event was bound with (for streaming).
    pub fn handler_name(&self) -> Option<String> {
        self.name.clone()
    }

    /// Records a method name without binding (the `.rfm` reader binds it
    /// afterwards through the [`MethodTable`]).
    pub fn set_handler_name(&mut self, name: Option<String>) {
        if name.is_none() {
            self.handlers.clear();
        }
        self.name = name;
    }

    /// Binds a type-erased handler made by [`MethodTable::register_paint`]
    /// (and its typed variants) for this argument type.
    pub fn bind_erased(&mut self, h: ErasedHandler, prop: &str) -> Result<(), PropError> {
        match h.downcast::<PaintHandler<A>>() {
            Ok(h) => {
                self.handlers.clear();
                self.handlers.push(*h);
                Ok(())
            }
            Err(_) => Err(PropError::Invalid(format!(
                "handler bound to '{prop}' has the wrong argument type (a paint handler takes the canvas)"
            ))),
        }
    }

    /// Runs every handler; `false` when none is bound (the control then
    /// draws its default).  A handler that is already running (painting
    /// from inside a paint handler) is skipped.
    pub fn fire(
        &self,
        app: &App,
        sender: &dyn Component,
        canvas: &mut dyn Canvas,
        args: &mut A,
    ) -> bool {
        for h in &self.handlers {
            if let Ok(mut f) = h.try_borrow_mut() {
                f(app, sender, canvas, args);
            }
        }
        !self.handlers.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Binding by name
// ---------------------------------------------------------------------------

impl MethodTable {
    /// Registers a paint-time handler for argument type `A` under `name`
    /// (the paint counterpart of [`MethodTable::register`]).
    pub fn register_paint<A: 'static>(
        &mut self,
        name: &str,
        f: impl FnMut(&App, &dyn Component, &mut dyn Canvas, &mut A) + 'static,
    ) {
        let shared: PaintHandler<A> = Rc::new(RefCell::new(f));
        self.insert_erased(
            name,
            Box::new(move || Box::new(shared.clone()) as ErasedHandler),
        );
    }

    /// Registers a paint-time handler whose sender comes typed: `fn(&App,
    /// &PaintBox, &mut dyn Canvas, &mut PaintArgs)`.  A component of
    /// another class firing it does nothing (and says so on stderr).
    pub fn register_paint_for<S: Sender + ?Sized + 'static, A: 'static>(
        &mut self,
        name: &str,
        mut f: impl FnMut(&App, &S, &mut dyn Canvas, &mut A) + 'static,
    ) {
        let method = name.to_string();
        self.register_paint::<A>(name, move |app, sender, canvas, args| {
            match S::cast_ref(sender) {
                Some(s) => f(app, s, canvas, args),
                None => eprintln!(
                    "{method}: fired by {} ({}), which is not a {}",
                    sender.name(),
                    sender.class_name(),
                    std::any::type_name::<S>()
                ),
            }
        });
    }

    /// Registers a paint-time handler that gets its form's view of the
    /// application, shared: `fn(&Form1, &PaintBox, &mut dyn Canvas, &mut
    /// PaintArgs)`.  What `#[ccl::handlers]` makes of a `&self` method
    /// taking the canvas.
    pub fn register_paint_form<V: FormView, S: Sender + ?Sized + 'static, A: 'static>(
        &mut self,
        name: &str,
        mut f: impl FnMut(&V, &S, &mut dyn Canvas, &mut A) + 'static,
    ) {
        let method = name.to_string();
        self.register_paint::<A>(name, move |app, sender, canvas, args| {
            let Some(controls) = V::controls_of(app, sender) else {
                eprintln!(
                    "{method}: {} is not on a form {} can view",
                    sender.name(),
                    std::any::type_name::<V>()
                );
                return;
            };
            match S::cast_ref(sender) {
                Some(s) => {
                    app.with_form_view_ref(controls, |app| f(V::view_ref(app), s, canvas, args))
                }
                None => eprintln!(
                    "{method}: fired by {} ({}), which is not a {}",
                    sender.name(),
                    sender.class_name(),
                    std::any::type_name::<S>()
                ),
            }
        });
    }
}

// ---------------------------------------------------------------------------
// Argument types
// ---------------------------------------------------------------------------

/// How an item is to be drawn (`TOwnerDrawState`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OwnerDrawState {
    pub selected: bool,
    pub focused: bool,
    pub disabled: bool,
    /// Under the mouse.
    pub hot: bool,
    pub checked: bool,
    /// The default item (a default button, the default menu item).
    pub default: bool,
}

/// `OnPaint`: the whole control is drawn by the handler.
#[derive(Clone, Debug)]
pub struct PaintArgs {
    /// The client rectangle (origin at 0,0).
    pub rect: Rect,
    /// The control's effective font and background color.
    pub font: Font,
    pub color: Color,
    pub enabled: bool,
    pub focused: bool,
}

impl PaintArgs {
    /// The arguments for a paint with state `info`.
    pub fn new(info: &PaintInfo) -> Self {
        PaintArgs {
            rect: info.client,
            font: info.font.clone(),
            color: info.color,
            enabled: info.enabled,
            focused: info.focused,
        }
    }
}

/// `OnDrawItem`: draw item `index` of a list (ListBox, ComboBox, tabs,
/// status panels) in `rect`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawItemArgs {
    pub index: i32,
    pub rect: Rect,
    pub state: OwnerDrawState,
    /// Set by a handler that drew the item completely: the control skips
    /// its own drawing of it.
    pub handled: bool,
}

/// `OnMeasureItem`: the size of item `index` (variable-height owner-draw
/// lists).  The handler changes `height` (and `width` where it counts).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeasureItemArgs {
    pub index: i32,
    pub width: i32,
    pub height: i32,
}

/// `OnDrawCell`: draw cell (`col`, `row`) of a grid in `rect`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawCellArgs {
    pub col: i32,
    pub row: i32,
    pub rect: Rect,
    pub state: OwnerDrawState,
    /// Set by a handler that drew the cell completely: the grid skips its
    /// default drawing of it.
    pub handled: bool,
}
