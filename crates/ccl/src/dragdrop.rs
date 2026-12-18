//! Drag and drop between controls (`TDragObject`, `BeginDrag`,
//! `OnStartDrag` / `OnDragOver` / `OnDragDrop` / `OnEndDrag`).
//!
//! The VCL drag manager, re-thought for the take-out rule: the drag state
//! lives in the application ([`App::begin_drag`]), the controls only answer
//! [`Control`](crate::controls::Control) hooks, which fire the published
//! events by default:
//!
//! | hook | default | event |
//! |---|---|---|
//! | `do_start_drag` | fires `OnStartDrag` | the source may hand over its own [`DragObject`] (data, image) |
//! | `drag_over` | `Accept` is `true` when `OnDragOver` is assigned, then fires it | `OnDragOver(Source, X, Y, State, Accept)` |
//! | `drag_drop` | fires `OnDragDrop` | `OnDragDrop(Source, X, Y)` |
//! | `do_end_drag` | fires `OnEndDrag` | `OnEndDrag(Target, X, Y)`, `Target = None`: canceled |
//! | `drag_auto_scroll` | nothing | a scrollable target scrolls when the mouse nears its edge |
//!
//! A drag starts with `DragMode = dmAutomatic` (a left press, then a move
//! past the threshold) or with `app.begin_drag(control, immediate,
//! threshold)` from `OnMouseDown`.  While it runs, mouse moves go to the
//! drag (no `OnMouseMove`), the cursor is the source's `DragCursor` over a
//! target that accepts and `crNoDrop` elsewhere, Esc cancels and the
//! release drops.  Coordinates in the arguments are the target's client
//! coordinates.  Components that drag their own items (a tree, a list)
//! put what is dragged in [`DragObject::data`] and read it back with
//! [`DragOverArgs::data`].

use std::any::Any;
use std::rc::Rc;

use crate::app::App;
use crate::component::ComponentId;
use crate::graphics::Image;
use crate::types::*;

crate::ccl_enum! {
    /// `TDragMode`: whether a left press starts a drag by itself.
    pub enum DragMode {
        Manual => "dmManual",
        Automatic => "dmAutomatic",
    }
}

crate::ccl_enum! {
    /// `TDragKind`: drag and drop, or docking (docking is wave 2: a
    /// `dkDock` drag behaves as `dkDrag` for now).
    pub enum DragKind {
        Drag => "dkDrag",
        Dock => "dkDock",
    }
}

crate::ccl_enum! {
    /// `TDragState`: why `OnDragOver` fires.
    pub enum DragState {
        Enter => "dsDragEnter",
        Leave => "dsDragLeave",
        Move => "dsDragMove",
    }
}

/// The payload of a drag (`TDragObject`): what a source hands to the drag
/// in `OnStartDrag`.  Cheap to clone (the data is shared).
#[derive(Clone, Default)]
pub struct DragObject {
    /// What is dragged (tree nodes, list items, a file name): any value.
    pub data: Option<Rc<dyn Any>>,
    /// The picture following the mouse (`GetDragImages`).
    pub image: Option<Image>,
    /// Where the mouse holds the image, in image pixels.
    pub hot_spot: Point,
    /// The cursor over a target that accepts (`None`: the source's
    /// `DragCursor`).
    pub cursor: Option<Cursor>,
}

impl std::fmt::Debug for DragObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DragObject")
            .field("data", &self.data.is_some())
            .field("image", &self.image.as_ref().map(|i| i.size()))
            .field("hot_spot", &self.hot_spot)
            .finish()
    }
}

impl DragObject {
    /// A drag object carrying `data`.
    pub fn with_data<T: 'static>(data: T) -> DragObject {
        DragObject {
            data: Some(Rc::new(data)),
            ..Default::default()
        }
    }
    /// The data, if it is a `T`.
    pub fn data<T: 'static>(&self) -> Option<&T> {
        self.data.as_deref()?.downcast_ref::<T>()
    }
    /// Uses image `index` of image list `images` as the drag image (its
    /// center under the mouse), as `TDragImageList` does.
    pub fn image_from_list(mut self, app: &App, images: ComponentId, index: i32) -> DragObject {
        if let Some(img) = app
            .get::<crate::imglist::ImageList>(images)
            .and_then(|l| l.get(index))
        {
            self.hot_spot = Point::new(img.width / 2, img.height / 2);
            self.image = Some(img.clone());
        }
        self
    }
}

/// `OnStartDrag`: set `drag_object` to hand data or an image to the drag.
#[derive(Clone, Debug, Default)]
pub struct StartDragArgs {
    pub drag_object: Option<DragObject>,
}

/// `OnDragOver`: set `accept` to say whether a drop here is welcome.
#[derive(Clone)]
pub struct DragOverArgs {
    /// The control the drag started from.
    pub source: ComponentId,
    /// The source's [`DragObject::data`].
    pub data: Option<Rc<dyn Any>>,
    /// The mouse in the target's client coordinates.
    pub x: i32,
    pub y: i32,
    pub state: DragState,
    pub accept: bool,
}

impl DragOverArgs {
    /// The dragged data, if it is a `T`.
    pub fn data<T: 'static>(&self) -> Option<&T> {
        self.data.as_deref()?.downcast_ref::<T>()
    }
}

impl std::fmt::Debug for DragOverArgs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "DragOverArgs({:?} at {},{} {:?} accept={})",
            self.source, self.x, self.y, self.state, self.accept
        )
    }
}

/// `OnDragDrop`: the drop on a target that accepted.
#[derive(Clone)]
pub struct DragDropArgs {
    pub source: ComponentId,
    pub data: Option<Rc<dyn Any>>,
    /// The mouse in the target's client coordinates.
    pub x: i32,
    pub y: i32,
}

impl DragDropArgs {
    /// The dragged data, if it is a `T`.
    pub fn data<T: 'static>(&self) -> Option<&T> {
        self.data.as_deref()?.downcast_ref::<T>()
    }
}

impl std::fmt::Debug for DragDropArgs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "DragDropArgs({:?} at {},{})",
            self.source, self.x, self.y
        )
    }
}

/// `OnEndDrag`: the drag is over; `target` is where it was dropped
/// (`None`: canceled, or released where nothing accepted).
#[derive(Clone, Debug, Default)]
pub struct EndDragArgs {
    pub target: Option<ComponentId>,
    /// The drop point in the target's client coordinates.
    pub x: i32,
    pub y: i32,
}

/// The default drag threshold in pixels (`Mouse.DragThreshold`).
pub const DRAG_THRESHOLD: i32 = 5;

/// A drag under way (kept in [`crate::app::Screen`]).
pub(crate) struct DragSession {
    pub source: ComponentId,
    pub object: DragObject,
    /// Started (past the threshold): moves go to the drag.
    pub started: bool,
    /// Where the press was (form, client point) and how far to move.
    pub origin: (ComponentId, Point),
    pub threshold: i32,
    /// The control under the mouse and whether it accepts.
    pub target: Option<ComponentId>,
    pub accepted: bool,
    /// The last mouse position (form, client point).
    pub last: (ComponentId, Point),
    pub drag_cursor: Cursor,
}

impl std::fmt::Debug for DragSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "DragSession({:?} started={} target={:?} accepted={})",
            self.source, self.started, self.target, self.accepted
        )
    }
}

impl App {
    /// `BeginDrag`: starts dragging `control`.  `immediate`: now;
    /// otherwise once the mouse moved `threshold` pixels from where it is
    /// (`threshold < 0`: [`DRAG_THRESHOLD`]).  A drag already under way is
    /// canceled first.  Call it from `OnMouseDown` for `dmManual`.
    pub fn begin_drag(&mut self, control: ComponentId, immediate: bool, threshold: i32) {
        if self.screen.drag.is_some() {
            self.end_drag(false);
        }
        let Some(cursor) = self
            .control(control)
            .map(|c| c.ctl().drag_cursor())
            .or_else(|| self.registry.is_taken(control).then_some(Cursor::Drag))
        else {
            return;
        };
        let at = self.screen.mouse.unwrap_or((control, Point::default()));
        self.screen.drag = Some(DragSession {
            source: control,
            object: DragObject::default(),
            started: false,
            origin: at,
            threshold: if threshold < 0 {
                DRAG_THRESHOLD
            } else {
                threshold
            },
            target: None,
            accepted: false,
            last: at,
            drag_cursor: cursor,
        });
        if immediate {
            self.start_drag_now();
            let (form, p) = at;
            self.drag_move_to(form, p);
        }
    }

    /// `EndDrag(Drop)`: ends the drag; `drop`: on the target under the
    /// mouse if it accepts.  `OnEndDrag` fires on the source.
    pub fn end_drag(&mut self, drop: bool) {
        let Some(s) = self.screen.drag.take() else {
            return;
        };
        if !s.started {
            return;
        }
        let target = s
            .target
            .filter(|t| self.exists(*t) || self.registry.is_taken(*t));
        let local = target
            .map(|t| self.drag_point_in(t, s.last))
            .unwrap_or_default();
        let mut dropped_on = None;
        if let Some(t) = target {
            let mut args = DragOverArgs {
                source: s.source,
                data: s.object.data.clone(),
                x: local.x,
                y: local.y,
                state: DragState::Leave,
                accept: s.accepted,
            };
            self.with_taken(t, |app, c| {
                if let Some(c) = c.as_control_mut() {
                    c.drag_over(app, &mut args);
                }
            });
            if drop && s.accepted {
                let mut args = DragDropArgs {
                    source: s.source,
                    data: s.object.data.clone(),
                    x: local.x,
                    y: local.y,
                };
                self.with_taken(t, |app, c| {
                    if let Some(c) = c.as_control_mut() {
                        c.drag_drop(app, &mut args);
                    }
                });
                dropped_on = Some(t);
            }
        }
        self.show_drag_image(None);
        self.set_drag_cursor(None);
        let mut args = EndDragArgs {
            target: dropped_on,
            x: if dropped_on.is_some() { local.x } else { 0 },
            y: if dropped_on.is_some() { local.y } else { 0 },
        };
        let source = s.source;
        let run = move |app: &mut App| {
            app.with_taken(source, |app, c| {
                if let Some(c) = c.as_control_mut() {
                    c.do_end_drag(app, &mut args);
                }
            });
        };
        self.defer_until_back(source, run);
        self.sync();
    }

    /// `CancelDrag`: ends the drag without a drop.
    pub fn cancel_drag(&mut self) {
        self.end_drag(false);
    }

    /// `Dragging`: whether a drag is under way (past its threshold).
    pub fn dragging(&self) -> bool {
        self.screen.drag.as_ref().is_some_and(|s| s.started)
    }

    /// The control a drag (pending or under way) started from.
    pub fn drag_source(&self) -> Option<ComponentId> {
        self.screen.drag.as_ref().map(|s| s.source)
    }

    /// The control under the mouse during a drag, and whether it accepts.
    pub fn drag_target(&self) -> Option<(ComponentId, bool)> {
        self.screen
            .drag
            .as_ref()
            .filter(|s| s.started)
            .and_then(|s| s.target.map(|t| (t, s.accepted)))
    }

    /// The drag object of the drag under way.
    pub fn drag_object(&self) -> Option<&DragObject> {
        self.screen.drag.as_ref().map(|s| &s.object)
    }

    /// Replaces the dragged data (from `OnStartDrag` or later).
    pub fn set_drag_data(&mut self, data: Option<Rc<dyn Any>>) {
        if let Some(s) = self.screen.drag.as_mut() {
            s.object.data = data;
        }
    }

    /// A press on `target`: an automatic drag source (`dmAutomatic`)
    /// becomes a pending drag.
    pub(crate) fn drag_mouse_down(&mut self, target: ComponentId, button: MouseButton) {
        if button != MouseButton::Left || self.screen.drag.is_some() {
            return;
        }
        let auto = self.control(target).is_some_and(|c| {
            c.ctl().drag_mode() == DragMode::Automatic && !c.ctl().base.is_designing()
        });
        if auto {
            self.begin_drag(target, false, -1);
        }
    }

    /// A mouse move while a drag is pending or under way; `true` when the
    /// drag took it (the controls do not see it).
    pub(crate) fn drag_mouse_move(&mut self, form: ComponentId, p: Point) -> bool {
        let Some(s) = self.screen.drag.as_mut() else {
            return false;
        };
        s.last = (form, p);
        if !s.started {
            let (_, o) = s.origin;
            if (p.x - o.x).abs() <= s.threshold && (p.y - o.y).abs() <= s.threshold {
                return false;
            }
            self.start_drag_now();
            if self.screen.drag.is_none() {
                return false;
            }
        }
        self.drag_move_to(form, p);
        true
    }

    /// The release: drops (a drag under way takes it) or forgets a drag
    /// that never started (the controls get it then).
    pub(crate) fn drag_mouse_up(&mut self, form: ComponentId, p: Point) -> bool {
        let Some(s) = self.screen.drag.as_mut() else {
            return false;
        };
        if !s.started {
            self.screen.drag = None;
            return false;
        }
        let moved = s.last != (form, p);
        s.last = (form, p);
        if moved {
            self.drag_move_to(form, p);
        }
        self.screen.capture = None;
        self.end_drag(true);
        true
    }

    /// Esc during a drag cancels it.
    pub(crate) fn drag_key(&mut self, key: VirtualKey) -> bool {
        if key == VirtualKey::ESCAPE && self.dragging() {
            self.end_drag(false);
            return true;
        }
        false
    }

    /// While a drag rests over a target: lets it scroll (`drag_auto_scroll`).
    pub(crate) fn drag_idle(&mut self) {
        let Some(s) = self.screen.drag.as_ref().filter(|s| s.started) else {
            return;
        };
        let (Some(t), last) = (s.target, s.last) else {
            return;
        };
        let local = self.drag_point_in(t, last);
        let scrolled = self
            .with_taken(t, |app, c| {
                c.as_control_mut()
                    .is_some_and(|c| c.drag_auto_scroll(app, local))
            })
            .unwrap_or(false);
        if scrolled {
            self.sync();
        }
    }

    /// Past the threshold: the drag starts (`OnStartDrag`, the drag image,
    /// the cursor).
    fn start_drag_now(&mut self) {
        let Some(source) = self.screen.drag.as_ref().map(|s| s.source) else {
            return;
        };
        let cursor = self.control_mut(source).map(|c| {
            c.ctl_mut().mouse_down_inside = false;
            c.ctl().drag_cursor()
        });
        if let Some(s) = self.screen.drag.as_mut() {
            s.started = true;
            if let Some(c) = cursor {
                s.drag_cursor = c;
            }
        }
        self.screen.hint_done = true;
        // From the source's own handler (`BeginDrag(True)` in OnMouseDown):
        // OnStartDrag once it is back.
        self.defer_until_back(source, |app| app.fire_start_drag());
    }

    fn fire_start_drag(&mut self) {
        let Some(source) = self.screen.drag.as_ref().map(|s| s.source) else {
            return;
        };
        let mut args = StartDragArgs::default();
        self.with_taken(source, |app, c| {
            if let Some(c) = c.as_control_mut() {
                c.do_start_drag(app, &mut args);
            }
        });
        let Some(s) = self.screen.drag.as_mut().filter(|s| s.source == source) else {
            return;
        };
        if let Some(obj) = args.drag_object {
            // Data set with `set_drag_data` before stays unless replaced.
            let data = if obj.data.is_none() {
                s.object.data.take()
            } else {
                None
            };
            s.object = obj;
            if data.is_some() {
                s.object.data = data;
            }
        }
        if let Some(c) = s.object.cursor {
            s.drag_cursor = c;
        }
        let image = s.object.image.clone();
        if image.is_some() {
            self.show_drag_image(image.as_ref());
        }
    }

    /// The drag is at `(form, p)`: Enter / Move / Leave to the targets, the
    /// cursor, auto-scroll.
    fn drag_move_to(&mut self, form: ComponentId, p: Point) {
        let (old, source, data) = match self.screen.drag.as_ref() {
            Some(s) => (s.target, s.source, s.object.data.clone()),
            None => return,
        };
        let under = self.drag_target_at(form, p);
        if let Some(t) = old
            && Some(t) != under.map(|(c, _)| c)
        {
            let local = self.drag_point_in(t, (form, p));
            let mut args = DragOverArgs {
                source,
                data: data.clone(),
                x: local.x,
                y: local.y,
                state: DragState::Leave,
                accept: false,
            };
            self.with_taken(t, |app, c| {
                if let Some(c) = c.as_control_mut() {
                    c.drag_over(app, &mut args);
                }
            });
        }
        let mut accepted = false;
        if let Some((t, local)) = under {
            let state = if old == Some(t) {
                DragState::Move
            } else {
                DragState::Enter
            };
            let mut args = DragOverArgs {
                source,
                data,
                x: local.x,
                y: local.y,
                state,
                accept: false,
            };
            let ran = self.with_taken(t, |app, c| {
                if let Some(c) = c.as_control_mut() {
                    c.drag_over(app, &mut args);
                }
            });
            accepted = ran.is_some() && args.accept;
            self.with_taken(t, |app, c| {
                c.as_control_mut()
                    .is_some_and(|c| c.drag_auto_scroll(app, local))
            });
        }
        let Some(s) = self.screen.drag.as_mut() else {
            return;
        };
        s.target = under.map(|(c, _)| c);
        s.accepted = accepted;
        let cursor = if accepted {
            s.drag_cursor
        } else {
            Cursor::NoDrop
        };
        self.set_drag_cursor(Some(cursor));
        if self.screen.drag_image.is_some() {
            self.with_ws(|app, ws| ws.show_drag_image(app, app.screen.drag_image.as_ref()));
        }
        self.sync();
    }

    /// The mouse at `p` on `form` in the client coordinates of target `t`,
    /// which may be on another top-level form (through the screen).
    fn drag_point_in(&self, t: ComponentId, (form, p): (ComponentId, Point)) -> Point {
        if self.control(t).is_none() || self.is_ancestor_of(form, t) {
            self.form_to_client(t, p)
        } else {
            self.screen_to_client(t, self.client_to_screen(form, p))
        }
    }

    /// The enabled control under `(form, p)`, also on another top-level
    /// form when the mouse left `form`.
    fn drag_target_at(&self, form: ComponentId, p: Point) -> Option<(ComponentId, Point)> {
        let inside = self
            .control(form)
            .is_some_and(|f| Rect::bounds(0, 0, f.client_width(), f.client_height()).contains(p));
        let hit = if inside {
            self.control_at_pos(form, p)
        } else {
            let screen = self.client_to_screen(form, p);
            self.top_level_forms()
                .into_iter()
                .filter(|f| *f != form && self.is_showing(*f))
                .find_map(|f| {
                    let local = self.screen_to_client(f, screen);
                    let fc = self.control(f)?;
                    Rect::bounds(0, 0, fc.client_width(), fc.client_height())
                        .contains(local)
                        .then(|| self.control_at_pos(f, local))
                        .flatten()
                })
        };
        let (mut c, mut local) = hit?;
        // A disabled control does not take part; its parent may.
        for _ in 0..crate::app::MAX_PARENT_DEPTH {
            if self.is_enabled(c) {
                return Some((c, local));
            }
            let parent = self.control(c)?.ctl().parent()?;
            let b = self.control(c)?.ctl().bounds();
            let o = self.control(c)?.client_origin();
            local = Point::new(local.x + b.left + o.x, local.y + b.top + o.y);
            c = parent;
        }
        None
    }
}
