//! `Splitter`.

use super::*;

// ---------------------------------------------------------------------------
// Splitter
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `ResizeStyle`: follow the mouse live (`rsUpdate`), or resize when
    /// the button is released (`rsLine`, `rsPattern`, `rsNone`).
    #[derive(Default)]
    pub enum ResizeStyle {
        Line => "rsLine",
        None => "rsNone",
        Pattern => "rsPattern",
        #[default]
        Update => "rsUpdate",
    }
}

/// `OnCanResize`: the resized control is about to get `new_size`; set
/// `accept` false to refuse (or change `new_size`).
#[derive(Clone, Debug, PartialEq)]
pub struct CanResizeArgs {
    pub new_size: i32,
    pub accept: bool,
}

/// `Splitter`: drag it to resize the control aligned next to it.  Give it
/// the same `Align` as that control and place it just after it.  With
/// `ShowButton` a button in its middle collapses that control and brings
/// it back (`TJvNetscapeSplitter`).
#[derive(Debug)]
pub struct Splitter {
    pub(crate) ctl: ControlBase,
    pub(crate) min_size: i32,
    pub(crate) resize_style: ResizeStyle,
    pub(crate) auto_snap: bool,
    pub(crate) beveled: bool,
    pub(crate) show_button: bool,
    /// `(target, mouse position in the parent, target size)` while dragging.
    drag: Option<(ComponentId, i32, i32)>,
    /// While dragging: the size still to apply, and when one last was.
    /// Each resize lays out and repaints the whole parent, so a fast mouse
    /// is followed at most once a frame (the rest at idle), see
    /// [`Splitter::frame_interval`].
    pending: Option<i32>,
    applied: Option<std::time::Instant>,
    /// The size the collapse button gives back.
    restore: Option<i32>,
    pub on_moved: Event<()>,
    pub on_can_resize: Event<CanResizeArgs>,
}

/// The least time between two live resizes of a dragged splitter (60 a
/// second), and the most (10 a second).
const SPLITTER_FRAME: std::time::Duration = std::time::Duration::from_millis(16);
const SPLITTER_SLOWEST: std::time::Duration = std::time::Duration::from_millis(100);

impl Default for Splitter {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(5, 100);
        ctl.align = Align::Left;
        ctl.cursor = Cursor::HSplit;
        Splitter {
            ctl,
            min_size: 30,
            resize_style: ResizeStyle::Update,
            auto_snap: false,
            beveled: false,
            show_button: false,
            drag: None,
            pending: None,
            applied: None,
            restore: None,
            on_moved: Event::new(),
            on_can_resize: Event::new(),
        }
    }
}

impl Splitter {
    crate::property! {
        /// `MinSize`: the smallest size the resized control can be dragged to.
        min_size, set_min_size: i32;
        /// `ResizeStyle`: live or on release.
        resize_style, set_resize_style: ResizeStyle;
        /// `AutoSnap`: dragged below half of `MinSize`, the control
        /// collapses to nothing.
        auto_snap, set_auto_snap: bool;
        /// `Beveled`: a 3-D edge.
        beveled, set_beveled: bool => Dirty::PAINT;
        /// `ShowButton`: a collapse button in the middle.
        show_button, set_show_button: bool => Dirty::PAINT;
    }
    fn horizontal(&self) -> bool {
        matches!(self.ctl.align(), Align::Top | Align::Bottom)
    }
    fn sync_cursor(&mut self) {
        let want = if self.horizontal() {
            Cursor::VSplit
        } else {
            Cursor::HSplit
        };
        if self.ctl.cursor() != want {
            self.ctl.set_cursor(want);
        }
    }
    /// The sibling this splitter resizes: the nearest one with the same
    /// alignment on the far side of the splitter.
    pub fn find_target(&self, app: &App) -> Option<ComponentId> {
        let parent = self.ctl.parent()?;
        let me = self.ctl.base.id();
        let al = self.ctl.align();
        let b = self.ctl.bounds();
        let mut best: Option<(i32, ComponentId)> = None;
        for s in app.control(parent)?.ctl().children() {
            if *s == me {
                continue;
            }
            let Some(c) = app.control(*s) else { continue };
            if c.ctl().align() != al || !c.ctl().visible() {
                continue;
            }
            let sb = c.ctl().bounds();
            let gap = match al {
                Align::Left => b.left - sb.right,
                Align::Right => sb.left - b.right,
                Align::Top => b.top - sb.bottom,
                Align::Bottom => sb.top - b.bottom,
                _ => continue,
            };
            if gap >= 0 && best.is_none_or(|(g, _)| gap < g) {
                best = Some((gap, *s));
            }
        }
        best.map(|(_, id)| id)
    }
    /// The time between two live resizes: a frame, or twice what the last
    /// update of the screen took when that is longer, so a window that is
    /// costly to lay out and paint keeps the processor at most half busy.
    fn frame_interval(app: &App) -> std::time::Duration {
        (app.frame_cost() * 2).clamp(SPLITTER_FRAME, SPLITTER_SLOWEST)
    }
    /// The size (height or width) of `target`.
    fn size_of(&self, app: &App, target: ComponentId) -> i32 {
        app.control(target).map_or(0, |c| {
            if self.horizontal() {
                c.ctl().height()
            } else {
                c.ctl().width()
            }
        })
    }
    /// Gives `target` `size` (its height or width).
    fn resize_target(&self, app: &mut App, target: ComponentId, size: i32) {
        let horizontal = self.horizontal();
        if let Some(c) = app.control_mut(target) {
            let b = c.ctl().bounds();
            let cur = if horizontal { b.height() } else { b.width() };
            if cur != size {
                if horizontal {
                    c.ctl_mut().set_bounds(b.left, b.top, b.width(), size);
                } else {
                    c.ctl_mut().set_bounds(b.left, b.top, size, b.height());
                }
            }
        }
    }
    /// Gives the dragged target `size`, if `OnCanResize` agrees.
    fn apply(&mut self, app: &mut App, size: i32) {
        self.pending = None;
        self.applied = Some(std::time::Instant::now());
        let Some((target, ..)) = self.drag else {
            return;
        };
        let mut a = CanResizeArgs {
            new_size: size,
            accept: true,
        };
        crate::fire!(self.on_can_resize, app, self, &mut a);
        if a.accept {
            self.resize_target(app, target, a.new_size.max(0));
        }
    }
    fn mouse_in_parent(&self, x: i32, y: i32) -> i32 {
        let b = self.ctl.bounds();
        if self.horizontal() {
            b.top + y
        } else {
            b.left + x
        }
    }
    /// The collapse button, in control coordinates.
    fn button_rect(&self) -> Rect {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        if self.horizontal() {
            Rect::new((w - 60) / 2, 0, (w + 60) / 2, h)
        } else {
            Rect::new(0, (h - 60) / 2, w, (h + 60) / 2)
        }
    }
    /// Whether the resized control is collapsed by the button.
    pub fn collapsed(&self) -> bool {
        self.restore.is_some()
    }
    /// The collapse button: collapses the resized control, or gives its
    /// size back.
    pub fn toggle_collapsed(&mut self, app: &mut App) {
        let Some(t) = self.find_target(app) else {
            return;
        };
        match self.restore.take() {
            Some(size) => self.resize_target(app, t, size),
            None => {
                self.restore = Some(self.size_of(app, t).max(self.min_size));
                self.resize_target(app, t, 0);
            }
        }
        self.ctl.invalidate();
        crate::fire!(self.on_moved, app, self, &mut ());
    }
}

crate::impl_component!(Splitter, class = "Splitter", control = ctl);

impl Component for Splitter {
    fn wants_idle(&self) -> bool {
        self.pending.is_some() && self.resize_style == ResizeStyle::Update
    }
    fn idle(&mut self, app: &mut App) {
        if let Some(size) = self.pending
            && self
                .applied
                .is_none_or(|t| t.elapsed() >= Self::frame_interval(app))
        {
            self.apply(app, size);
        }
    }
}

impl Control for Splitter {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn mouse_enter(&mut self, app: &mut App) {
        self.sync_cursor();
        // The bar's color follows the mouse (`paint`): a change of it needs a paint, or the old
        // color stays until something else repaints the bar.
        self.ctl.invalidate();
        crate::fire!(self.ctl.on_mouse_enter, app, self, &mut ());
    }
    fn mouse_leave(&mut self, app: &mut App) {
        self.ctl.invalidate();
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        if self.show_button && self.button_rect().contains(Point::new(args.x, args.y)) {
            self.toggle_collapsed(app);
            return;
        }
        self.sync_cursor();
        if let Some(t) = self.find_target(app) {
            let size = self.size_of(app, t);
            self.drag = Some((t, self.mouse_in_parent(args.x, args.y), size));
            self.restore = None;
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let Some((_, start, size)) = self.drag else {
            return;
        };
        let delta = self.mouse_in_parent(args.x, args.y) - start;
        let grow = match self.ctl.align() {
            Align::Left | Align::Top => delta,
            _ => -delta,
        };
        let parent_client = self
            .ctl
            .parent()
            .and_then(|p| app.control(p))
            .map_or(i32::MAX, |p| {
                if self.horizontal() {
                    p.client_height()
                } else {
                    p.client_width()
                }
            });
        let max = (parent_client
            - self.min_size
            - if self.horizontal() {
                self.ctl.height()
            } else {
                self.ctl.width()
            })
        .max(self.min_size);
        let raw = size + grow;
        let new_size = if raw < self.min_size && self.auto_snap && raw < self.min_size / 2 {
            0
        } else {
            raw.clamp(self.min_size, max)
        };
        if self.resize_style != ResizeStyle::Update {
            // Applied when the button is released.
            self.pending = Some(new_size);
            self.ctl.invalidate();
        } else if self
            .applied
            .is_some_and(|t| t.elapsed() < Self::frame_interval(app))
        {
            self.pending = Some(new_size);
        } else {
            self.apply(app, new_size);
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        if let Some(size) = self.pending {
            self.apply(app, size);
        }
        self.applied = None;
        if self.drag.take().is_some() {
            // Released off the bar (it trails the mouse while dragged): no MouseLeave comes, so the
            // hover color would stay.
            if args.x < 0 || args.y < 0 || args.x >= self.ctl.width() || args.y >= self.ctl.height()
            {
                self.ctl.mouse_over = false;
            }
            self.ctl.invalidate();
            crate::fire!(self.on_moved, app, self, &mut ());
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        let dragging = self.drag.is_some();
        if crate::visuals::ml::on() && c.character_cell().is_none() && !self.show_button {
            // Material: a thin rounded handle (32 x 4 dp) in the middle of the gap.
            use crate::visuals::ml;
            c.fill_rect(r, info.color);
            let (long, thick) = (
                32.min(r.width().max(r.height())),
                4.min(r.width().min(r.height()).max(1)),
            );
            let (w, h) = if self.horizontal() {
                (long, thick)
            } else {
                (thick, long)
            };
            let hr = Rect::bounds((r.width() - w) / 2, (r.height() - h) / 2, w, h);
            ml::fill_rr(
                c,
                hr,
                2,
                if dragging {
                    ml::primary()
                } else if self.ctl.mouse_over {
                    ml::on_variant()
                } else {
                    ml::outline()
                },
            );
            return;
        }
        let fill = if dragging && self.resize_style != ResizeStyle::Update {
            crate::graphics::themed_color(
                Color::Rgb(160, 160, 160),
                Color::BTN_FACE,
                Color::BTN_TEXT,
                0.4,
            )
        } else if dragging {
            crate::graphics::themed_color(
                Color::Rgb(200, 200, 200),
                Color::BTN_FACE,
                Color::BTN_TEXT,
                0.25,
            )
        } else {
            info.color
        };
        let fill = match crate::visuals::chrome_tokens() {
            Some(t) if dragging => t.accent,
            Some(t) if self.ctl.mouse_over && self.ctl.enabled() => t.accent_hover,
            _ => fill,
        };
        c.fill_rect(r, fill);
        if self.beveled && c.character_cell().is_none() {
            c.frame_3d(r, true, 1);
        }
        if self.show_button {
            let b = self.button_rect();
            c.fill_rect(
                b,
                crate::graphics::themed_color(
                    Color::Rgb(180, 190, 205),
                    Color::BTN_FACE,
                    Color::HIGHLIGHT,
                    0.5,
                ),
            );
            // Which way the button moves the edge.
            let towards_start =
                matches!(self.ctl.align(), Align::Left | Align::Top) != self.collapsed();
            if self.horizontal() {
                crate::containers::draw_chevron(c, b, !towards_start, Color::BTN_TEXT);
            } else {
                crate::containers::draw_side_chevron(c, b, towards_start, Color::BTN_TEXT);
            }
        }
    }
}

crate::published! {
    impl Splitter {
        @base ctl;
        MinSize: Int (min_size, set_min_size);
        ResizeStyle: Ident (resize_style, set_resize_style);
        AutoSnap: Bool (auto_snap, set_auto_snap);
        Beveled: Bool (beveled, set_beveled);
        ShowButton: Bool (show_button, set_show_button);
        OnMoved: Event (on_moved);
        OnCanResize: Event (on_can_resize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bar's color follows the mouse, so entering and leaving must ask for a paint: without it the
    /// hover (or drag) color stayed on a bar the mouse had left, until a minimize and restore.
    #[test]
    fn entering_and_leaving_repaint_the_bar() {
        let mut app = App::headless();
        let f = app.create_form::<crate::forms::Form>();
        let sp = app.create_control::<Splitter>(Some(f.id()), f.id());
        app.show_form(f);
        app.sync();
        let painted = |app: &App| {
            !app.control(sp.id())
                .unwrap()
                .ctl()
                .dirty()
                .contains(Dirty::PAINT)
        };
        assert!(painted(&app), "clean after a sync");
        app.dispatch(sp.id(), Message::MouseEnter);
        assert!(!painted(&app), "entering asks for a paint");
        app.sync();
        app.dispatch(sp.id(), Message::MouseLeave);
        assert!(!painted(&app), "leaving asks for a paint");
    }

    #[test]
    fn hover_ends_when_a_drag_is_released_off_the_bar() {
        let mut app = App::headless();
        let f = app.create_form::<crate::forms::Form>();
        let left = app.create_control::<Panel>(Some(f.id()), f.id());
        app.control_mut(left.id())
            .unwrap()
            .ctl_mut()
            .set_align(Align::Left);
        app.control_mut(left.id()).unwrap().ctl_mut().set_width(100);
        let sp = app.create_control::<Splitter>(Some(f.id()), f.id());
        app.control_mut(sp.id()).unwrap().ctl_mut().set_left(100);
        app.show_form(f);
        let hot = |app: &App| app.control(sp.id()).unwrap().ctl().mouse_over;
        let args = |x| MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x,
            y: 5,
        };
        app.dispatch(sp.id(), Message::MouseEnter);
        assert!(hot(&app));
        app.dispatch(sp.id(), Message::MouseDown(args(2)));
        app.dispatch(
            sp.id(),
            Message::MouseMove(MouseMoveArgs {
                shift: ShiftState::empty(),
                x: 60,
                y: 5,
            }),
        );
        // No MouseLeave comes while the bar has the mouse: released off the bar, it must not stay hot.
        app.dispatch(sp.id(), Message::MouseUp(args(60)));
        assert!(
            !hot(&app),
            "the hover color stays after a drag that ends off the bar"
        );
        // Released on the bar: it is still under the mouse.
        app.dispatch(sp.id(), Message::MouseEnter);
        app.dispatch(sp.id(), Message::MouseDown(args(2)));
        app.dispatch(sp.id(), Message::MouseUp(args(2)));
        assert!(hot(&app));
    }
}
