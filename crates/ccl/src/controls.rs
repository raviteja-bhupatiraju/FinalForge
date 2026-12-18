//! `TControl`: visual components with bounds, a parent and children.
//!
//! # TControl / TWinControl, merged
//!
//! LCL distinguishes `TControl` (painted on its parent, no handle) from
//! `TWinControl` (native handle, may have children).  That split mirrors
//! Win32's HWND model.  CCL has one [`Control`] trait: every control may have
//! children and every control may – or may not – be backed by a native
//! widget, which is a widgetset decision driven by [`Control::native_kind`].
//! A custom-drawn widgetset simply paints everything through
//! [`Control::paint`].
//!
//! # The `JvExControls` layer, for free
//!
//! JVCL re-implements `VisibleChanged`, `EnabledChanged`, `TextChanged`,
//! `FontChanged`, `MouseEnter`, `MouseLeave`, `FocusChanged`,
//! `BoundsChanged`, ... in *every* base class because Delphi cannot share
//! methods across unrelated classes.  Here they are default methods of
//! [`Control`], written once.
//!
//! # Deferred side effects
//!
//! A setter such as [`ControlBase::set_bounds`] only records the change and
//! marks the control dirty.  The application's sync pass then updates the
//! widgetset, re-aligns the parent and dispatches `Size`/`Move`/... messages
//! which call the `resize`, `visible_changed`, ... hooks and fire the
//! `OnResize`-style events.  This is what LCL's `RequestAlign` /
//! `AdjustSize` machinery converges to anyway, and it keeps setters free of
//! borrow-checker entanglement.

use crate::actnlist::ActionSnapshot;
use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId};
use crate::dragdrop::{DragDropArgs, DragKind, DragMode, DragOverArgs, EndDragArgs, StartDragArgs};
use crate::event::Event;
use crate::graphics::{Canvas, TextMetrics};
use crate::messages::*;
use crate::types::*;

/// The largest coordinate or size a control may have; `SetBounds` clamps to
/// it (sizes are also kept non-negative).
pub const MAX_COORD: i32 = 1_000_000;

// ---------------------------------------------------------------------------
// Layout value objects
// ---------------------------------------------------------------------------

/// `TControlBorderSpacing`: space kept free around the control when aligned
/// or anchored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BorderSpacing {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub around: i32,
}

impl BorderSpacing {
    pub fn total_left(&self) -> i32 {
        self.left.saturating_add(self.around)
    }
    pub fn total_top(&self) -> i32 {
        self.top.saturating_add(self.around)
    }
    pub fn total_right(&self) -> i32 {
        self.right.saturating_add(self.around)
    }
    pub fn total_bottom(&self) -> i32 {
        self.bottom.saturating_add(self.around)
    }
    pub fn uniform(around: i32) -> Self {
        BorderSpacing {
            around,
            ..Default::default()
        }
    }
}

crate::published! {
    impl BorderSpacing {
        Left: Int (left);
        Top: Int (top);
        Right: Int (right);
        Bottom: Int (bottom);
        Around: Int (around);
    }
}

/// `TSizeConstraints`.  Zero means "unconstrained".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SizeConstraints {
    pub min_width: i32,
    pub min_height: i32,
    pub max_width: i32,
    pub max_height: i32,
}

impl SizeConstraints {
    pub fn apply(&self, w: i32, h: i32) -> (i32, i32) {
        let mut w = w;
        let mut h = h;
        if self.min_width > 0 {
            w = w.max(self.min_width);
        }
        if self.max_width > 0 {
            w = w.min(self.max_width);
        }
        if self.min_height > 0 {
            h = h.max(self.min_height);
        }
        if self.max_height > 0 {
            h = h.min(self.max_height);
        }
        (w, h)
    }
}

crate::published! {
    impl SizeConstraints {
        MinWidth: Int (min_width);
        MinHeight: Int (min_height);
        MaxWidth: Int (max_width);
        MaxHeight: Int (max_height);
    }
}

/// `TControlChildSizing`: automatic grid layout of the children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChildSizing {
    pub left_right_spacing: i32,
    pub top_bottom_spacing: i32,
    pub horizontal_spacing: i32,
    pub vertical_spacing: i32,
    pub layout: ControlChildrenLayout,
    pub controls_per_line: i32,
    pub enlarge_horizontal: ChildControlResizeStyle,
    pub enlarge_vertical: ChildControlResizeStyle,
    pub shrink_horizontal: ChildControlResizeStyle,
    pub shrink_vertical: ChildControlResizeStyle,
}

impl Default for ChildSizing {
    fn default() -> Self {
        ChildSizing {
            left_right_spacing: 0,
            top_bottom_spacing: 0,
            horizontal_spacing: 0,
            vertical_spacing: 0,
            layout: ControlChildrenLayout::None,
            controls_per_line: 0,
            enlarge_horizontal: ChildControlResizeStyle::Anchor,
            enlarge_vertical: ChildControlResizeStyle::Anchor,
            shrink_horizontal: ChildControlResizeStyle::Anchor,
            shrink_vertical: ChildControlResizeStyle::Anchor,
        }
    }
}

crate::published! {
    impl ChildSizing {
        LeftRightSpacing: Int (left_right_spacing);
        TopBottomSpacing: Int (top_bottom_spacing);
        HorizontalSpacing: Int (horizontal_spacing);
        VerticalSpacing: Int (vertical_spacing);
        Layout: Ident (layout);
        ControlsPerLine: Int (controls_per_line);
        EnlargeHorizontal: Ident (enlarge_horizontal);
        EnlargeVertical: Ident (enlarge_vertical);
        ShrinkHorizontal: Ident (shrink_horizontal);
        ShrinkVertical: Ident (shrink_vertical);
    }
}

/// `TAnchorSide`: glue one side of a control to a side of a sibling or of the
/// parent (`Control = Owner` in `.rfm` means the parent).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnchorSide {
    pub control: Option<ComponentId>,
    pub side: AnchorSideReference,
}

impl Default for AnchorSide {
    fn default() -> Self {
        AnchorSide {
            control: None,
            side: AnchorSideReference::Top,
        }
    }
}

crate::published! {
    impl AnchorSide {
        Control: Ref (control);
        Side: Ident (side);
    }
}

// ---------------------------------------------------------------------------
// Dirty flags
// ---------------------------------------------------------------------------

/// Pending synchronization work for a control.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Dirty(pub u32);

impl Dirty {
    pub const NONE: Dirty = Dirty(0);
    pub const BOUNDS: Dirty = Dirty(1);
    pub const TEXT: Dirty = Dirty(2);
    pub const VISIBLE: Dirty = Dirty(4);
    pub const ENABLED: Dirty = Dirty(8);
    pub const COLOR: Dirty = Dirty(16);
    pub const FONT: Dirty = Dirty(32);
    pub const PAINT: Dirty = Dirty(64);
    pub const CURSOR: Dirty = Dirty(128);
    pub const ZORDER: Dirty = Dirty(256);
    /// The children must be re-aligned.
    pub const LAYOUT: Dirty = Dirty(512);
    /// Control-specific native state (list items, check state, text edited
    /// by the user, ...).  Unlike `TEXT`, no `TextChanged` message follows.
    pub const CONTENT: Dirty = Dirty(1024);
    pub const HINT: Dirty = Dirty(2048);
    pub const ALL: Dirty = Dirty(0xFFFF);
    /// The native window must be made again (`RecreateWnd`): a style that
    /// a live window cannot change, such as a list box's multi-selection or
    /// a combo box's style.  Not part of `ALL`.
    pub const RECREATE: Dirty = Dirty(0x1_0000);
    /// A child's desired size may have changed: a container with a layout
    /// strategy must arrange again.  Not part of `ALL`; no widgetset acts on it.
    pub const MEASURE: Dirty = Dirty(0x2_0000);

    pub fn contains(self, o: Dirty) -> bool {
        self.0 & o.0 != 0
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub fn insert(&mut self, o: Dirty) {
        self.0 |= o.0;
    }
    pub fn remove(&mut self, o: Dirty) {
        self.0 &= !o.0;
    }
}

impl std::ops::BitOr for Dirty {
    type Output = Dirty;
    fn bitor(self, o: Dirty) -> Dirty {
        Dirty(self.0 | o.0)
    }
}

impl std::fmt::Debug for Dirty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names = [
            (Dirty::BOUNDS, "BOUNDS"),
            (Dirty::TEXT, "TEXT"),
            (Dirty::VISIBLE, "VISIBLE"),
            (Dirty::ENABLED, "ENABLED"),
            (Dirty::COLOR, "COLOR"),
            (Dirty::FONT, "FONT"),
            (Dirty::PAINT, "PAINT"),
            (Dirty::CURSOR, "CURSOR"),
            (Dirty::ZORDER, "ZORDER"),
            (Dirty::LAYOUT, "LAYOUT"),
            (Dirty::CONTENT, "CONTENT"),
            (Dirty::HINT, "HINT"),
            (Dirty::RECREATE, "RECREATE"),
        ];
        let v: Vec<&str> = names
            .iter()
            .filter(|(d, _)| self.contains(*d))
            .map(|(_, n)| *n)
            .collect();
        write!(f, "Dirty[{}]", v.join("|"))
    }
}

/// What a native widgetset should create for a control.  A widgetset may
/// ignore this and custom-draw everything.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NativeKind {
    /// Painted through [`Control::paint`]; no native widget required.
    Custom,
    /// A custom-painted container with native scroll bars where the
    /// widgetset has them ([`Control::scroll_bars`]); children are clipped
    /// to the client area.
    ScrollBox,
    /// A transparent layer over its siblings (the form designer's surface).
    /// The application routes mouse input inside it to it by hit testing;
    /// native widgetsets do not create a covering window for it, keep the
    /// windows below it from reacting to the mouse while they are
    /// `csDesigning`, and show its [`Control::overlay_marks`] above
    /// everything.  Character widgetsets simply paint it.
    Overlay,
    Form,
    Panel,
    GroupBox,
    Label,
    Button,
    Edit,
    Memo,
    CheckBox,
    RadioButton,
    ListBox,
    ComboBox,
    ProgressBar,
}

/// One scroll bar of a scroll box: the scrollable range, the visible page
/// and the position (all in pixels).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollBarInfo {
    pub range: i32,
    pub page: i32,
    pub position: i32,
}

/// A mark shown above all siblings by an `Overlay` control (selection
/// handles, rubber band, guide lines, their labels), in the overlay's
/// client coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct OverlayMark {
    pub rect: Rect,
    pub color: Color,
    pub style: MarkStyle,
}

/// How an [`OverlayMark`] is drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum MarkStyle {
    /// `rect` filled with the color.
    #[default]
    Fill,
    /// A line along the long side of `rect` (one pixel across), one device
    /// pixel thick whatever the DPI: on the first device pixel of `rect`
    /// across, or the last one (`at_end`: a right or bottom edge drawn on
    /// its last pixel).
    Hairline { at_end: bool },
    /// A dashed hairline (dashes of 4 pixels, 4 apart).
    Dashed,
    /// A label: `rect` filled with the color (corners rounded), `text`
    /// centered in it in `text_color`, in the regular (not bold) UI font at
    /// `size` points.
    Label {
        text: String,
        text_color: Color,
        size: i32,
    },
}

impl OverlayMark {
    /// A filled rectangle.
    pub fn fill(rect: Rect, color: Color) -> Self {
        OverlayMark {
            rect,
            color,
            style: MarkStyle::Fill,
        }
    }
    /// A hairline (see [`MarkStyle::Hairline`]).
    pub fn hairline(rect: Rect, color: Color, at_end: bool) -> Self {
        OverlayMark {
            rect,
            color,
            style: MarkStyle::Hairline { at_end },
        }
    }
    /// A dashed hairline.
    pub fn dashed(rect: Rect, color: Color) -> Self {
        OverlayMark {
            rect,
            color,
            style: MarkStyle::Dashed,
        }
    }
    /// A label (see [`MarkStyle::Label`]).
    pub fn label(
        rect: Rect,
        back: Color,
        text: impl Into<String>,
        text_color: Color,
        size: i32,
    ) -> Self {
        OverlayMark {
            rect,
            color: back,
            style: MarkStyle::Label {
                text: text.into(),
                text_color,
                size,
            },
        }
    }
    /// Whether a line mark runs down (taller than wide).
    pub fn is_vertical(&self) -> bool {
        self.rect.height() > self.rect.width()
    }
    /// The font of a label of `size` points: the UI font, regular.
    pub fn label_font(size: i32) -> Font {
        Font {
            size,
            ..Font::default()
        }
    }
    /// The dashes of a dashed mark, `dash` long and `dash` apart, in the
    /// mark's coordinates.
    pub fn dashes(&self, dash: i32, mut f: impl FnMut(Rect)) {
        let r = self.rect;
        let dash = dash.max(1);
        if self.is_vertical() {
            let mut y = r.top;
            while y < r.bottom {
                f(Rect::new(r.left, y, r.right, (y + dash).min(r.bottom)));
                y += 2 * dash;
            }
        } else {
            let mut x = r.left;
            while x < r.right {
                f(Rect::new(x, r.top, (x + dash).min(r.right), r.bottom));
                x += 2 * dash;
            }
        }
    }
    /// Draws the mark on a canvas (logical pixels: a hairline is a pixel).
    pub fn paint(&self, c: &mut dyn Canvas) {
        match &self.style {
            MarkStyle::Fill | MarkStyle::Hairline { .. } => c.fill_rect(self.rect, self.color),
            MarkStyle::Dashed => self.dashes(4, |d| c.fill_rect(d, self.color)),
            MarkStyle::Label {
                text,
                text_color,
                size,
            } => {
                c.fill_rect(self.rect, self.color);
                let font = Self::label_font(*size);
                let ext = c.text_extent(text, &font);
                let p = Point::new(
                    self.rect.left + (self.rect.width() - ext.cx) / 2,
                    self.rect.top + (self.rect.height() - ext.cy) / 2,
                );
                c.text_out(p, text, &font, *text_color);
            }
        }
    }
}

/// A widgetset-specific handle (`HWND`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NativeHandle(pub u64);

// ---------------------------------------------------------------------------
// ControlBase
// ---------------------------------------------------------------------------

/// The fields of every control.  Setters record changes; the sync pass
/// applies them.
#[derive(Debug)]
pub struct ControlBase {
    /// Extension properties installed on first use (`CausesValidation`,
    /// `OnValidating`, `AccessibleName`, ...: [`crate::ctlext`]).  First:
    /// dropped first, and its drop cannot unwind, so the other fields'
    /// drop code does not repeat it.
    pub ext: crate::reflect::ExtSlot<ControlExtKind>,
    pub base: ComponentBase,
    pub(crate) parent: Option<ComponentId>,
    pub children: Vec<ComponentId>,
    pub(crate) bounds: Rect,
    /// The character cell of the device this control last painted on (a character-grid widgetset), for controls
    /// whose frame is a cell thick there.
    pub(crate) grid_cell: std::cell::Cell<Option<Size>>,
    pub(crate) text: String,
    pub(crate) visible: bool,
    pub(crate) enabled: bool,
    pub color: Color,
    pub font: Font,
    pub parent_color: bool,
    pub(crate) parent_font: bool,
    pub(crate) parent_show_hint: bool,
    pub(crate) align: Align,
    pub(crate) anchors: Anchors,
    pub(crate) anchor_side_left: AnchorSide,
    pub(crate) anchor_side_top: AnchorSide,
    pub(crate) anchor_side_right: AnchorSide,
    pub(crate) anchor_side_bottom: AnchorSide,
    pub(crate) border_spacing: BorderSpacing,
    pub(crate) constraints: SizeConstraints,
    pub(crate) child_sizing: ChildSizing,
    pub(crate) auto_size: bool,
    pub(crate) hint: String,
    pub(crate) show_hint: bool,
    pub(crate) cursor: Cursor,
    pub(crate) tab_order: i32,
    /// `TabOrder` was set (in code or streamed) rather than given on
    /// insertion: the siblings go by it instead of by their position.
    pub(crate) tab_order_set: bool,
    pub tab_stop: bool,
    pub border_style: BorderStyle,
    pub(crate) action: Option<ComponentId>,
    pub popup_menu: Option<ComponentId>,
    pub(crate) dirty: Dirty,
    pub(crate) handle: Option<NativeHandle>,
    pub(crate) focused: bool,
    pub(crate) mouse_over: bool,
    pub(crate) mouse_down_inside: bool,
    pub(crate) moved: bool,
    pub(crate) sized: bool,
    pub(crate) align_lock: u32,
    /// What the anchoring rules work from, once a layout pass placed the
    /// control (`BaseBounds` / `BaseParentClientSize`).
    pub(crate) anchor_base: Option<AnchorBase>,
    /// The designed left and width, then the applied ones, of a control stretched for a wide terminal
    /// (`widgetsets::tui::fill`).
    #[cfg_attr(not(feature = "tui"), allow(dead_code))]
    pub(crate) fit_orig: Option<[i32; 4]>,
    /// `DataSource` / `DataField` of a data-aware control.
    pub(crate) data_link: Option<Box<crate::datalink::DataLink>>,
    pub(crate) drag_mode: DragMode,
    pub(crate) drag_cursor: Cursor,
    pub(crate) drag_kind: DragKind,
    pub(crate) help_type: HelpType,
    pub(crate) help_keyword: String,
    pub(crate) help_context: i32,

    pub on_click: Event<()>,
    pub on_dbl_click: Event<()>,
    pub on_mouse_down: Event<MouseArgs>,
    pub on_mouse_up: Event<MouseArgs>,
    pub on_mouse_move: Event<MouseMoveArgs>,
    pub on_mouse_wheel: Event<MouseWheelArgs>,
    pub on_mouse_enter: Event<()>,
    pub on_mouse_leave: Event<()>,
    pub on_key_down: Event<KeyArgs>,
    pub on_key_up: Event<KeyArgs>,
    pub on_key_press: Event<KeyPressArgs>,
    pub on_resize: Event<()>,
    pub on_change_bounds: Event<()>,
    pub on_enter: Event<()>,
    pub on_exit: Event<()>,
    /// `OnMouseWheelUp` / `OnMouseWheelDown`: the wheel turned away from /
    /// towards the user; `handled` stops the default scrolling.
    pub on_mouse_wheel_up: Event<MouseWheelArgs>,
    pub on_mouse_wheel_down: Event<MouseWheelArgs>,
    /// `OnMouseWheelHorz`: the horizontal wheel (tilt); `delta > 0` is to
    /// the right.
    pub on_mouse_wheel_horz: Event<MouseWheelArgs>,
    /// `OnContextPopup`: before the `PopupMenu` shows; `handled` stops it.
    pub on_context_popup: Event<ContextPopupArgs>,
    pub on_start_drag: Event<StartDragArgs>,
    pub on_drag_over: Event<DragOverArgs>,
    pub on_drag_drop: Event<DragDropArgs>,
    pub on_end_drag: Event<EndDragArgs>,
    /// `OnEditingDone`: the user finished editing (Enter, or focus left
    /// after a change).  Not published here: the edits publish their own.
    pub on_editing_done: Event<()>,
}

/// Where every control's extension properties come from (installed by
/// [`crate::ctlext::install`]).
pub static CONTROL_EXT: crate::reflect::ExtPoint = crate::reflect::ExtPoint::new();

/// Names [`CONTROL_EXT`] for `ControlBase::ext`.
pub struct ControlExtKind;

impl crate::reflect::ExtKind for ControlExtKind {
    fn point() -> &'static crate::reflect::ExtPoint {
        &CONTROL_EXT
    }
}

/// Focus-change validation, installed with the extension properties:
/// whether focus may leave `old` for `new` (`Validating` did not cancel).
pub(crate) static FOCUS_VALIDATION: std::sync::OnceLock<FocusValidator> =
    std::sync::OnceLock::new();

/// The type of [`FOCUS_VALIDATION`]'s hook.
pub(crate) type FocusValidator = fn(&mut App, ComponentId, Option<ComponentId>) -> bool;

/// Whether focus may move from `old` to `new` ([`FOCUS_VALIDATION`]; true
/// in programs without validation).
#[inline]
pub(crate) fn focus_may_move(app: &mut App, old: ComponentId, new: Option<ComponentId>) -> bool {
    match FOCUS_VALIDATION.get() {
        Some(f) => f(app, old, new),
        None => true,
    }
}

impl Default for ControlBase {
    fn default() -> Self {
        ControlBase {
            base: ComponentBase::default(),
            parent: None,
            children: Vec::new(),
            bounds: Rect::bounds(0, 0, 50, 50),
            grid_cell: std::cell::Cell::new(None),
            text: String::new(),
            visible: true,
            enabled: true,
            color: Color::DEFAULT,
            font: Font::default(),
            parent_color: true,
            parent_font: true,
            parent_show_hint: true,
            align: Align::None,
            anchors: Anchors::of(&[AnchorKind::Left, AnchorKind::Top]),
            anchor_side_left: AnchorSide::default(),
            anchor_side_top: AnchorSide::default(),
            anchor_side_right: AnchorSide::default(),
            anchor_side_bottom: AnchorSide::default(),
            border_spacing: BorderSpacing::default(),
            constraints: SizeConstraints::default(),
            child_sizing: ChildSizing::default(),
            auto_size: false,
            hint: String::new(),
            show_hint: false,
            cursor: Cursor::Default,
            tab_order: -1,
            tab_order_set: false,
            tab_stop: false,
            border_style: BorderStyle::None,
            action: None,
            popup_menu: None,
            dirty: Dirty::ALL,
            handle: None,
            focused: false,
            mouse_over: false,
            mouse_down_inside: false,
            moved: false,
            sized: false,
            align_lock: 0,
            anchor_base: None,
            fit_orig: None,
            data_link: None,
            drag_mode: DragMode::Manual,
            drag_cursor: Cursor::Drag,
            drag_kind: DragKind::Drag,
            help_type: HelpType::Context,
            help_keyword: String::new(),
            help_context: 0,
            on_click: Event::new(),
            on_dbl_click: Event::new(),
            on_mouse_down: Event::new(),
            on_mouse_up: Event::new(),
            on_mouse_move: Event::new(),
            on_mouse_wheel: Event::new(),
            on_mouse_enter: Event::new(),
            on_mouse_leave: Event::new(),
            on_key_down: Event::new(),
            on_key_up: Event::new(),
            on_key_press: Event::new(),
            on_resize: Event::new(),
            on_change_bounds: Event::new(),
            on_enter: Event::new(),
            on_exit: Event::new(),
            on_mouse_wheel_up: Event::new(),
            on_mouse_wheel_down: Event::new(),
            on_mouse_wheel_horz: Event::new(),
            on_context_popup: Event::new(),
            on_start_drag: Event::new(),
            on_drag_over: Event::new(),
            on_drag_drop: Event::new(),
            on_end_drag: Event::new(),
            on_editing_done: Event::new(),
            ext: Default::default(),
        }
    }
}

/// Typed accessors for plain property fields, Delphi style: a getter named
/// like the field and a `set_` setter that stores the value and, for a
/// control, marks it dirty so the native control and the paint follow.
///
/// ```ignore
/// impl Label {
///     crate::property! {
///         /// `WordWrap`: wrap the caption at the control's width.
///         word_wrap, set_word_wrap: bool => Dirty::PAINT | Dirty::LAYOUT;
///         /// `Caption`-like text: the getter returns `&str`, the setter
///         /// takes anything `Into<String>`.
///         text_hint, set_text_hint: String => Dirty::PAINT;
///         /// A non-visual component's property: no `=> dirty`.
///         tag_line, set_tag_line: i32;
///     }
/// }
/// ```
#[macro_export]
macro_rules! property {
    () => {};
    ($(#[$m:meta])* $field:ident, $setter:ident : String $(=> $dirty:expr)? ; $($rest:tt)*) => {
        $(#[$m])*
        pub fn $field(&self) -> &str {
            &self.$field
        }
        $(#[$m])*
        pub fn $setter(&mut self, v: impl Into<String>) {
            let v = v.into();
            if self.$field != v {
                self.$field = v;
                $( $crate::controls::ControlAccess::ctl_mut(self).mark_dirty($dirty); )?
            }
        }
        $crate::property!($($rest)*);
    };
    ($(#[$m:meta])* $field:ident, $setter:ident : $t:ty $(=> $dirty:expr)? ; $($rest:tt)*) => {
        $(#[$m])*
        #[allow(clippy::clone_on_copy)]
        pub fn $field(&self) -> $t {
            self.$field.clone()
        }
        $(#[$m])*
        pub fn $setter(&mut self, v: $t) {
            if self.$field != v {
                self.$field = v;
                $( $crate::controls::ControlAccess::ctl_mut(self).mark_dirty($dirty); )?
            }
        }
        $crate::property!($($rest)*);
    };
}

/// The design an anchored control is laid out from.  It changes when the
/// bounds, the anchors or the parent are set, not when the parent's size
/// moves the control: shrinking a form and growing it again gives the same
/// bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AnchorBase {
    /// The designed bounds.
    pub(crate) bounds: Rect,
    /// The parent's client size they were designed for.
    pub(crate) client: Size,
    /// The parent's client size of the last layout pass: what the control's
    /// present bounds belong to.
    pub(crate) current: Size,
}

impl AnchorBase {
    pub(crate) fn new(bounds: Rect, client: Size) -> Self {
        AnchorBase {
            bounds,
            client,
            current: client,
        }
    }

    /// The base of `c` for a layout pass in a parent of client size `client`.
    pub(crate) fn of(c: &ControlBase, client: Size) -> Self {
        c.anchor_base.map_or_else(
            || AnchorBase::new(c.bounds, client),
            |b| AnchorBase {
                current: client,
                ..b
            },
        )
    }

    /// The bounds were set from `old` to `new`.  Each direction is its own
    /// design: a new height does not make a width the layout squeezed the
    /// designed one.
    fn rebase(&mut self, old: Rect, new: Rect) {
        if (old.left, old.right) != (new.left, new.right) {
            (self.bounds.left, self.bounds.right) = (new.left, new.right);
            self.client.cx = self.current.cx;
        }
        if (old.top, old.bottom) != (new.top, new.bottom) {
            (self.bounds.top, self.bounds.bottom) = (new.top, new.bottom);
            self.client.cy = self.current.cy;
        }
    }
}

/// `TComponent`'s properties on every control (`button.name()`).
impl std::ops::Deref for ControlBase {
    type Target = ComponentBase;
    fn deref(&self) -> &ComponentBase {
        &self.base
    }
}

impl std::ops::DerefMut for ControlBase {
    fn deref_mut(&mut self) -> &mut ComponentBase {
        &mut self.base
    }
}

impl ControlBase {
    /// A base with the given initial size (`SetInitialBounds`).
    /// The insets of a framed control on a character grid: a cell on each side (none above and below when it is
    /// less than three cells high); the usual hairline elsewhere.
    pub(crate) fn cell_frame_insets(&self) -> Rect {
        match (self.border_style, self.grid_cell.get()) {
            (BorderStyle::None, _) => Rect::default(),
            (BorderStyle::Single, Some(c)) => {
                let dy = if self.bounds.height() >= 3 * c.cy {
                    c.cy
                } else {
                    0
                };
                Rect::new(c.cx, dy, c.cx, dy)
            }
            (BorderStyle::Single, None) => Rect::new(1, 1, 1, 1),
        }
    }

    pub fn with_size(w: i32, h: i32) -> Self {
        ControlBase {
            bounds: Rect::bounds(0, 0, w, h),
            ..Default::default()
        }
    }

    // ---- geometry ---------------------------------------------------------

    pub fn bounds(&self) -> Rect {
        self.bounds
    }
    pub fn left(&self) -> i32 {
        self.bounds.left
    }
    pub fn top(&self) -> i32 {
        self.bounds.top
    }
    pub fn width(&self) -> i32 {
        self.bounds.width()
    }
    pub fn height(&self) -> i32 {
        self.bounds.height()
    }
    pub fn size(&self) -> Size {
        self.bounds.size()
    }

    /// `SetBounds`.  Constraints are applied; the parent is re-aligned and
    /// `OnResize`/`OnChangeBounds` fire during the next sync.
    pub fn set_bounds(&mut self, left: i32, top: i32, width: i32, height: i32) {
        // Keep geometry in a sane range so that edge arithmetic elsewhere
        // cannot overflow (`Left = 2147483647` in a hand-edited form).
        let (left, top) = (
            left.clamp(-MAX_COORD, MAX_COORD),
            top.clamp(-MAX_COORD, MAX_COORD),
        );
        let (w, h) = self
            .constraints
            .apply(width.clamp(0, MAX_COORD), height.clamp(0, MAX_COORD));
        let (w, h) = (w.clamp(0, MAX_COORD), h.clamp(0, MAX_COORD));
        let new = Rect::bounds(left, top, w, h);
        if new == self.bounds {
            return;
        }
        if new.size() != self.bounds.size() {
            self.sized = true;
        }
        if new.top_left() != self.bounds.top_left() {
            self.moved = true;
        }
        let old = std::mem::replace(&mut self.bounds, new);
        // An explicit change becomes the new anchor base (`UpdateBaseBounds`).
        if let Some(base) = &mut self.anchor_base {
            base.rebase(old, new);
        }
        self.dirty.insert(Dirty::BOUNDS | Dirty::PAINT);
    }
    /// Places the control where the layout put it, which is not a new
    /// design: `base` stays what the anchoring rules work from.
    pub(crate) fn set_placed_bounds(&mut self, r: Rect, base: AnchorBase) {
        self.set_bounds_rect(r);
        self.anchor_base = Some(base);
    }
    pub fn set_bounds_rect(&mut self, r: Rect) {
        self.set_bounds(r.left, r.top, r.width(), r.height());
    }
    pub fn set_left(&mut self, v: i32) {
        self.set_bounds(v, self.top(), self.width(), self.height());
    }
    pub fn set_top(&mut self, v: i32) {
        self.set_bounds(self.left(), v, self.width(), self.height());
    }
    pub fn set_width(&mut self, v: i32) {
        self.set_bounds(self.left(), self.top(), v, self.height());
    }
    pub fn set_height(&mut self, v: i32) {
        self.set_bounds(self.left(), self.top(), self.width(), v);
    }
    pub fn set_size(&mut self, w: i32, h: i32) {
        self.set_bounds(self.left(), self.top(), w, h);
    }
    pub fn set_position(&mut self, l: i32, t: i32) {
        self.set_bounds(l, t, self.width(), self.height());
    }

    // ---- simple properties ------------------------------------------------

    pub fn parent(&self) -> Option<ComponentId> {
        self.parent
    }
    /// Child controls in z-order (first = bottom).
    pub fn children(&self) -> &[ComponentId] {
        &self.children
    }
    pub fn handle(&self) -> Option<NativeHandle> {
        self.handle
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn caption(&self) -> &str {
        &self.text
    }
    pub fn set_text(&mut self, s: impl Into<String>) {
        let s = s.into();
        if s != self.text {
            self.text = s;
            self.dirty.insert(Dirty::TEXT | Dirty::PAINT);
        }
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.set_text(s);
    }
    pub fn visible(&self) -> bool {
        self.visible
    }
    pub fn set_visible(&mut self, v: bool) {
        if v != self.visible {
            self.visible = v;
            self.dirty.insert(Dirty::VISIBLE | Dirty::PAINT);
        }
    }
    pub fn show(&mut self) {
        self.set_visible(true);
    }
    pub fn hide(&mut self) {
        self.set_visible(false);
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn set_enabled(&mut self, v: bool) {
        if v != self.enabled {
            self.enabled = v;
            self.dirty.insert(Dirty::ENABLED | Dirty::PAINT);
        }
    }
    pub fn color(&self) -> Color {
        self.color
    }
    pub fn set_color(&mut self, c: Color) {
        if c != self.color || self.parent_color {
            self.color = c;
            self.parent_color = false;
            self.dirty.insert(Dirty::COLOR | Dirty::PAINT);
        }
    }
    pub fn font(&self) -> &Font {
        &self.font
    }
    /// Mutable access to the font; marks the control dirty.
    pub fn font_mut(&mut self) -> &mut Font {
        self.parent_font = false;
        self.dirty.insert(Dirty::FONT | Dirty::PAINT);
        &mut self.font
    }
    pub fn set_font(&mut self, f: Font) {
        if f != self.font || self.parent_font {
            self.font = f;
            self.parent_font = false;
            self.dirty.insert(Dirty::FONT | Dirty::PAINT);
        }
    }
    /// `ParentColor`: use the parent's color instead of `Color`.
    pub fn parent_color(&self) -> bool {
        self.parent_color
    }
    /// `ParentColor`: use the parent's color instead of `Color`.
    pub fn set_parent_color(&mut self, v: bool) {
        if v != self.parent_color {
            self.parent_color = v;
            self.dirty.insert(Dirty::COLOR | Dirty::PAINT);
        }
    }
    /// `ParentFont`: use the parent's font instead of `Font`.
    pub fn parent_font(&self) -> bool {
        self.parent_font
    }
    /// `ParentFont`: use the parent's font instead of `Font`.
    pub fn set_parent_font(&mut self, v: bool) {
        if v != self.parent_font {
            self.parent_font = v;
            self.dirty.insert(Dirty::FONT | Dirty::PAINT);
        }
    }
    /// `ParentShowHint`: take `ShowHint` from the parent.
    pub fn parent_show_hint(&self) -> bool {
        self.parent_show_hint
    }
    /// `ParentShowHint`: take `ShowHint` from the parent.
    pub fn set_parent_show_hint(&mut self, v: bool) {
        if v != self.parent_show_hint {
            self.parent_show_hint = v;
            self.dirty.insert(Dirty::HINT);
        }
    }
    pub fn align(&self) -> Align {
        self.align
    }
    pub fn set_align(&mut self, a: Align) {
        if a != self.align {
            self.align = a;
            self.dirty.insert(Dirty::BOUNDS);
        }
    }
    pub fn anchors(&self) -> Anchors {
        self.anchors
    }
    pub fn set_anchors(&mut self, a: Anchors) {
        if a != self.anchors {
            self.anchors = a;
            self.anchor_base = None;
            self.dirty.insert(Dirty::BOUNDS);
        }
    }
    pub fn anchor_side(&self, kind: AnchorKind) -> &AnchorSide {
        match kind {
            AnchorKind::Left => &self.anchor_side_left,
            AnchorKind::Top => &self.anchor_side_top,
            AnchorKind::Right => &self.anchor_side_right,
            AnchorKind::Bottom => &self.anchor_side_bottom,
        }
    }
    /// `AnchorToNeighbour` / `AnchorParallel`: glue `kind` to `side` of
    /// `sibling` (or of the parent when `sibling` is `None`).
    pub fn set_anchor_side(
        &mut self,
        kind: AnchorKind,
        sibling: Option<ComponentId>,
        side: AnchorSideReference,
    ) {
        let s = AnchorSide {
            control: sibling,
            side,
        };
        match kind {
            AnchorKind::Left => self.anchor_side_left = s,
            AnchorKind::Top => self.anchor_side_top = s,
            AnchorKind::Right => self.anchor_side_right = s,
            AnchorKind::Bottom => self.anchor_side_bottom = s,
        }
        self.anchors.include(kind);
        self.dirty.insert(Dirty::BOUNDS);
    }
    /// `AnchorSideLeft`: what the left side is glued to.
    pub fn anchor_side_left(&self) -> AnchorSide {
        self.anchor_side_left
    }
    /// `AnchorSideLeft`: what the left side is glued to.
    /// (Unlike `set_anchor_side`, `Anchors` is left as it is.)
    pub fn set_anchor_side_left(&mut self, s: AnchorSide) {
        if s != self.anchor_side_left {
            self.anchor_side_left = s;
            self.dirty.insert(Dirty::BOUNDS);
        }
    }
    /// `AnchorSideTop`: what the top side is glued to.
    pub fn anchor_side_top(&self) -> AnchorSide {
        self.anchor_side_top
    }
    /// `AnchorSideTop`: what the top side is glued to.
    /// (Unlike `set_anchor_side`, `Anchors` is left as it is.)
    pub fn set_anchor_side_top(&mut self, s: AnchorSide) {
        if s != self.anchor_side_top {
            self.anchor_side_top = s;
            self.dirty.insert(Dirty::BOUNDS);
        }
    }
    /// `AnchorSideRight`: what the right side is glued to.
    pub fn anchor_side_right(&self) -> AnchorSide {
        self.anchor_side_right
    }
    /// `AnchorSideRight`: what the right side is glued to.
    /// (Unlike `set_anchor_side`, `Anchors` is left as it is.)
    pub fn set_anchor_side_right(&mut self, s: AnchorSide) {
        if s != self.anchor_side_right {
            self.anchor_side_right = s;
            self.dirty.insert(Dirty::BOUNDS);
        }
    }
    /// `AnchorSideBottom`: what the bottom side is glued to.
    pub fn anchor_side_bottom(&self) -> AnchorSide {
        self.anchor_side_bottom
    }
    /// `AnchorSideBottom`: what the bottom side is glued to.
    /// (Unlike `set_anchor_side`, `Anchors` is left as it is.)
    pub fn set_anchor_side_bottom(&mut self, s: AnchorSide) {
        if s != self.anchor_side_bottom {
            self.anchor_side_bottom = s;
            self.dirty.insert(Dirty::BOUNDS);
        }
    }
    /// The spacing, clamped to `MAX_COORD` (a form file may hold any number; CCLCORE-18).
    pub fn border_spacing(&self) -> BorderSpacing {
        let c = |v: i32| v.clamp(-MAX_COORD, MAX_COORD);
        let b = self.border_spacing;
        BorderSpacing {
            left: c(b.left),
            top: c(b.top),
            right: c(b.right),
            bottom: c(b.bottom),
            around: c(b.around),
        }
    }
    pub fn set_border_spacing(&mut self, b: BorderSpacing) {
        if b != self.border_spacing {
            self.border_spacing = b;
            self.dirty.insert(Dirty::BOUNDS);
        }
    }
    pub fn constraints(&self) -> SizeConstraints {
        self.constraints
    }
    pub fn set_constraints(&mut self, c: SizeConstraints) {
        self.constraints = c;
        let (w, h) = c.apply(self.width(), self.height());
        self.set_size(w, h);
        self.dirty.insert(Dirty::BOUNDS);
    }
    /// The sizing, spacings clamped to `MAX_COORD` (CCLCORE-18).
    pub fn child_sizing(&self) -> ChildSizing {
        let c = |v: i32| v.clamp(-MAX_COORD, MAX_COORD);
        let mut s = self.child_sizing;
        s.left_right_spacing = c(s.left_right_spacing);
        s.top_bottom_spacing = c(s.top_bottom_spacing);
        s.horizontal_spacing = c(s.horizontal_spacing);
        s.vertical_spacing = c(s.vertical_spacing);
        s
    }
    pub fn set_child_sizing(&mut self, c: ChildSizing) {
        self.child_sizing = c;
        self.dirty.insert(Dirty::LAYOUT);
    }
    pub fn auto_size(&self) -> bool {
        self.auto_size
    }
    pub fn set_auto_size(&mut self, v: bool) {
        if v != self.auto_size {
            self.auto_size = v;
            self.dirty.insert(Dirty::TEXT);
        }
    }
    pub fn hint(&self) -> &str {
        &self.hint
    }
    pub fn set_hint(&mut self, s: impl Into<String>) {
        self.hint = s.into();
        self.dirty.insert(Dirty::HINT);
    }
    pub fn show_hint(&self) -> bool {
        self.show_hint
    }
    pub fn set_show_hint(&mut self, v: bool) {
        self.show_hint = v;
        self.parent_show_hint = false;
        self.dirty.insert(Dirty::HINT);
    }
    pub fn cursor(&self) -> Cursor {
        self.cursor
    }
    pub fn set_cursor(&mut self, c: Cursor) {
        self.cursor = c;
        self.dirty.insert(Dirty::CURSOR);
    }
    pub fn tab_order(&self) -> i32 {
        self.tab_order
    }
    pub fn set_tab_order(&mut self, v: i32) {
        self.tab_order = v;
        self.tab_order_set = true;
    }
    pub fn tab_stop(&self) -> bool {
        self.tab_stop
    }
    pub fn set_tab_stop(&mut self, v: bool) {
        self.tab_stop = v;
    }
    pub fn border_style(&self) -> BorderStyle {
        self.border_style
    }
    pub fn set_border_style(&mut self, b: BorderStyle) {
        if b != self.border_style {
            self.border_style = b;
            self.dirty
                .insert(Dirty::BOUNDS | Dirty::LAYOUT | Dirty::PAINT);
        }
    }
    pub fn action(&self) -> Option<ComponentId> {
        self.action
    }
    /// `PopupMenu`: the context menu shown on right-click.
    pub fn popup_menu(&self) -> Option<ComponentId> {
        self.popup_menu
    }
    /// `PopupMenu`: the context menu shown on right-click.
    pub fn set_popup_menu(&mut self, m: Option<ComponentId>) {
        self.popup_menu = m;
    }
    pub fn focused(&self) -> bool {
        self.focused
    }
    pub fn mouse_over(&self) -> bool {
        self.mouse_over
    }
    pub fn dirty(&self) -> Dirty {
        self.dirty
    }
    pub fn mark_dirty(&mut self, d: Dirty) {
        self.dirty.insert(d);
    }
    /// `Invalidate`.
    pub fn invalidate(&mut self) {
        self.dirty.insert(Dirty::PAINT);
    }
    /// `DisableAlign` – suspend child alignment until `enable_align`.
    pub fn disable_align(&mut self) {
        self.align_lock += 1;
    }
    pub fn enable_align(&mut self) {
        if self.align_lock > 0 {
            self.align_lock -= 1;
            if self.align_lock == 0 {
                self.dirty.insert(Dirty::LAYOUT);
            }
        }
    }
    pub fn align_disabled(&self) -> bool {
        self.align_lock > 0
    }

    // ---- drag and drop, help, anchoring helpers (package F) ----------------

    crate::property! {
        /// `DragMode`: `dmAutomatic` starts a drag on a left press and move.
        drag_mode, set_drag_mode: DragMode;
        /// `DragCursor`: the cursor over a target that accepts the drag.
        drag_cursor, set_drag_cursor: Cursor;
        /// `DragKind`: drag and drop, or docking.
        drag_kind, set_drag_kind: DragKind;
        /// `HelpType`: whether F1 asks for `HelpContext` or `HelpKeyword`.
        help_type, set_help_type: HelpType;
        /// `HelpKeyword`: the help topic F1 asks for (`htKeyword`).
        help_keyword, set_help_keyword: String;
        /// `HelpContext`: the help topic number F1 asks for (`htContext`).
        help_context, set_help_context: i32;
    }

    /// `AnchorToNeighbour`: glues side `kind` to the facing side of
    /// `sibling` (`None`: the parent), `space` pixels apart.
    pub fn anchor_to_neighbour(
        &mut self,
        kind: AnchorKind,
        space: i32,
        sibling: Option<ComponentId>,
    ) {
        let side = match (kind, sibling.is_some()) {
            (AnchorKind::Left | AnchorKind::Top, true) => AnchorSideReference::Bottom,
            (AnchorKind::Right | AnchorKind::Bottom, true) => AnchorSideReference::Top,
            (AnchorKind::Left | AnchorKind::Top, false) => AnchorSideReference::Top,
            (AnchorKind::Right | AnchorKind::Bottom, false) => AnchorSideReference::Bottom,
        };
        self.set_anchor_side(kind, sibling, side);
        self.set_side_spacing(kind, space);
    }
    /// `AnchorParallel`: glues side `kind` to the same side of `sibling`
    /// (`None`: the parent), `space` pixels in.
    pub fn anchor_parallel(&mut self, kind: AnchorKind, space: i32, sibling: Option<ComponentId>) {
        let side = match kind {
            AnchorKind::Left | AnchorKind::Top => AnchorSideReference::Top,
            AnchorKind::Right | AnchorKind::Bottom => AnchorSideReference::Bottom,
        };
        self.set_anchor_side(kind, sibling, side);
        self.set_side_spacing(kind, space);
    }
    /// `AnchorHorizontalCenterTo`: centered horizontally on `sibling`.
    pub fn anchor_horizontal_center_to(&mut self, sibling: Option<ComponentId>) {
        self.set_anchor_side(AnchorKind::Left, sibling, AnchorSideReference::Center);
        self.anchors.exclude(AnchorKind::Right);
    }
    /// `AnchorVerticalCenterTo`: centered vertically on `sibling`.
    pub fn anchor_vertical_center_to(&mut self, sibling: Option<ComponentId>) {
        self.set_anchor_side(AnchorKind::Top, sibling, AnchorSideReference::Center);
        self.anchors.exclude(AnchorKind::Bottom);
    }
    /// `AnchorClient`: all four sides to the parent, `space` pixels in.
    pub fn anchor_client(&mut self, space: i32) {
        for k in [
            AnchorKind::Left,
            AnchorKind::Top,
            AnchorKind::Right,
            AnchorKind::Bottom,
        ] {
            self.anchor_parallel(k, space, None);
        }
    }
    fn set_side_spacing(&mut self, kind: AnchorKind, space: i32) {
        let mut b = self.border_spacing;
        match kind {
            AnchorKind::Left => b.left = space,
            AnchorKind::Top => b.top = space,
            AnchorKind::Right => b.right = space,
            AnchorKind::Bottom => b.bottom = space,
        }
        self.set_border_spacing(b);
    }
}

crate::ccl_enum! {
    /// `THelpType`: what F1 asks the help system for.
    pub enum HelpType {
        Keyword => "htKeyword",
        Context => "htContext",
    }
}

/// `OnContextPopup` arguments: where the menu would show (client
/// coordinates; `(-1, -1)` from the keyboard); set `handled` to show none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextPopupArgs {
    pub mouse_pos: Point,
    pub handled: bool,
}

crate::published! {
    impl ControlBase {
        @base base;
        @ext ext;
        Left: Int { get(s) s.left(); set(s, v) s.set_left(v); }
        Top: Int { get(s) s.top(); set(s, v) s.set_top(v); }
        Width: Int { get(s) s.width(); set(s, v) s.set_width(v); }
        Height: Int { get(s) s.height(); set(s, v) s.set_height(v); }
        Align: Ident { get(s) s.align; set(s, v) s.set_align(v); }
        Anchors: Set { get(s) s.anchors; set(s, v) s.set_anchors(v); }
        AnchorSideLeft: Object (anchor_side_left);
        AnchorSideTop: Object (anchor_side_top);
        AnchorSideRight: Object (anchor_side_right);
        AnchorSideBottom: Object (anchor_side_bottom);
        AutoSize: Bool { get(s) s.auto_size; set(s, v) s.set_auto_size(v); }
        BorderSpacing: Object (border_spacing);
        Constraints: Object (constraints);
        ChildSizing: Object (child_sizing);
        Visible: Bool { get(s) s.visible; set(s, v) s.set_visible(v); }
        Enabled: Bool { get(s) s.enabled; set(s, v) s.set_enabled(v); }
        Color: Color { get(s) s.color; set(s, v) s.set_color(v); }
        Font: Object (font, font_mut);
        ParentColor: Bool (parent_color, set_parent_color);
        ParentFont: Bool (parent_font, set_parent_font);
        ParentShowHint: Bool (parent_show_hint, set_parent_show_hint);
        Hint: Str { get(s) s.hint.clone(); set(s, v) s.set_hint(v); }
        ShowHint: Bool { get(s) s.show_hint; set(s, v) s.set_show_hint(v); }
        Cursor: Ident { get(s) s.cursor; set(s, v) s.set_cursor(v); }
        TabOrder: Int { get(s) s.tab_order; set(s, v) s.set_tab_order(v); }
        TabStop: Bool (tab_stop);
        Action: Ref (action);
        PopupMenu: Ref (popup_menu);
        OnClick: Event (on_click);
        OnDblClick: Event (on_dbl_click);
        OnMouseDown: Event (on_mouse_down);
        OnMouseUp: Event (on_mouse_up);
        OnMouseMove: Event (on_mouse_move);
        OnMouseWheel: Event (on_mouse_wheel);
        OnMouseEnter: Event (on_mouse_enter);
        OnMouseLeave: Event (on_mouse_leave);
        OnKeyDown: Event (on_key_down);
        OnKeyUp: Event (on_key_up);
        OnKeyPress: Event (on_key_press);
        OnResize: Event (on_resize);
        OnChangeBounds: Event (on_change_bounds);
        OnEnter: Event (on_enter);
        OnExit: Event (on_exit);
        DragMode: Ident (drag_mode, set_drag_mode);
        DragCursor: Ident (drag_cursor, set_drag_cursor);
        DragKind: Ident (drag_kind, set_drag_kind);
        HelpType: Ident (help_type, set_help_type);
        HelpKeyword: Str (help_keyword, set_help_keyword);
        HelpContext: Int (help_context, set_help_context);
        OnMouseWheelUp: Event (on_mouse_wheel_up);
        OnMouseWheelDown: Event (on_mouse_wheel_down);
        OnMouseWheelHorz: Event (on_mouse_wheel_horz);
        OnContextPopup: Event (on_context_popup);
        OnStartDrag: Event (on_start_drag);
        OnDragOver: Event (on_drag_over);
        OnDragDrop: Event (on_drag_drop);
        OnEndDrag: Event (on_end_drag);
    }
}

// ---------------------------------------------------------------------------
// Paint context
// ---------------------------------------------------------------------------

/// Effective (parent-resolved) state handed to [`Control::paint`].
#[derive(Clone, Debug)]
pub struct PaintInfo {
    pub color: Color,
    pub font: Font,
    pub enabled: bool,
    pub focused: bool,
    /// The client rectangle in canvas coordinates (origin at 0,0).
    pub client: Rect,
}

// ---------------------------------------------------------------------------
// Control traits
// ---------------------------------------------------------------------------

/// Accessors generated by [`crate::impl_component!`].
pub trait ControlAccess {
    fn ctl(&self) -> &ControlBase;
    fn ctl_mut(&mut self) -> &mut ControlBase;
}

/// `TControl`'s virtual methods.  All have defaults; override to specialize.
///
/// The sender passed to events is `self` (taken out of the registry), see
/// [`crate::event`].
pub trait Control: Component + ControlAccess {
    /// A data-aware control's value as text (the field it shows), `None`
    /// for a control that shows no field.
    fn data_value(&self) -> Option<String> {
        None
    }
    /// Shows a field's value (text, `True` / `False` for a check box).
    fn set_data_value(&mut self, _value: &str) {}

    /// Where text is typed: the caret's rectangle in the control's client coordinates, for a
    /// widgetset to place an input method's composition and candidate window (and a GTK input
    /// method context's cursor location) next to it. `None` (the default): the control takes no
    /// text, or has not been painted yet. Only committed text is delivered, through
    /// `key_press`; pre-edit text is not.
    fn text_input_rect(&self) -> Option<Rect> {
        None
    }

    /// What a native widgetset should create for this control.
    fn native_kind(&self) -> NativeKind {
        if self.as_form().is_some() {
            NativeKind::Form
        } else {
            NativeKind::Custom
        }
    }

    /// Space taken by borders on each side, in control coordinates
    /// (`Rect{left, top, right, bottom}` are inset amounts).
    fn client_insets(&self) -> Rect {
        match self.ctl().border_style {
            BorderStyle::None => Rect::default(),
            BorderStyle::Single => Rect::new(1, 1, 1, 1),
        }
    }
    /// Places the children itself (a flow or grid panel): their bounds in
    /// `client` coordinates, given each child's id and current size.
    /// `None` (the default): the usual alignment, anchors and
    /// `ChildSizing`.
    fn layout_children(
        &self,
        _client: Rect,
        _children: &[(crate::component::ComponentId, Size, Rect)],
    ) -> Option<Vec<Rect>> {
        None
    }
    /// Whether the parent's alignment places this control while it is
    /// hidden (VCL's `csNoDesignVisible` containers: the pages of a page
    /// control, notebook or wizard).  A hidden page then has the size it
    /// shows with, so the anchors of the controls on it keep the distances
    /// of the form file.
    fn aligned_while_hidden(&self) -> bool {
        false
    }
    /// `ClientRect`: `(0, 0, ClientWidth, ClientHeight)`.
    fn client_rect(&self) -> Rect {
        let i = self.client_insets();
        let b = self.ctl().bounds;
        Rect::new(
            0,
            0,
            (b.width() - i.left - i.right).max(0),
            (b.height() - i.top - i.bottom).max(0),
        )
    }
    /// Whether children are clipped to the client area rather than the whole control (a framed group on a character
    /// grid: its children must not paint over the frame).
    fn clips_children_to_client(&self) -> bool {
        false
    }
    /// Where the client area starts, relative to the control's own origin.
    fn client_origin(&self) -> Point {
        let i = self.client_insets();
        Point::new(i.left, i.top)
    }
    fn client_width(&self) -> i32 {
        self.client_rect().width()
    }
    fn client_height(&self) -> i32 {
        self.client_rect().height()
    }

    /// Whether this control accepts child controls (`ChildClassAllowed`).
    fn accepts_children(&self) -> bool {
        true
    }

    /// `CanFocus` for the control itself (the application also checks that
    /// it is showing and enabled).
    fn can_focus(&self) -> bool {
        self.ctl().tab_stop
    }

    /// Whether a mouse press on the control gives it the keyboard focus (a command surface such as
    /// the ribbon says no: it runs its command and leaves the keyboard where it was).
    fn takes_click_focus(&self) -> bool {
        true
    }

    /// Whether the control wants to receive `key` instead of the form
    /// (`WantKey` / `GetDlgCode`).
    fn wants_key(&self, _key: VirtualKey, _shift: ShiftState) -> bool {
        false
    }

    /// The preferred size for auto-sizing, if the control supports it.
    fn preferred_size(&self, _m: &dyn TextMetrics) -> Option<Size> {
        None
    }

    /// What the control wants within `avail` (the measure pass of a layout
    /// strategy; see `ccl::layout::protocol`).  The default reproduces
    /// today's behavior: the preferred size of an auto-sizing control, else
    /// the control's current size.  A class overrides it to honor `avail`
    /// (a label that wraps reports a height for the width it is offered).
    fn measure(
        &self,
        app: &App,
        avail: crate::layout::protocol::Avail,
    ) -> crate::layout::protocol::Desired {
        let _ = avail;
        let preferred = if self.ctl().auto_size() {
            self.preferred_size(app.metrics())
        } else {
            None
        };
        crate::layout::protocol::default_measure(self.ctl(), preferred)
    }

    /// Called by the layout engine after it set this control's bounds
    /// (strategy containers only): wrapped text re-flows here.  The default
    /// does nothing.
    fn arranged(&mut self, _app: &mut App, _bounds: Rect) {}

    /// Custom drawing.  The canvas origin is the control's top-left corner.
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        if self.ctl().color != Color::NONE {
            c.fill_rect(
                Rect::bounds(0, 0, self.ctl().width(), self.ctl().height()),
                info.color,
            );
        }
        if self.ctl().border_style == BorderStyle::Single {
            c.frame_rect(
                Rect::bounds(0, 0, self.ctl().width(), self.ctl().height()),
                Color::System(SystemColor::BtnShadow),
            );
        }
    }

    /// The marks an `Overlay` control shows above its siblings.
    fn overlay_marks(&self, _app: &App) -> Vec<OverlayMark> {
        Vec::new()
    }

    /// Like [`Control::paint`], with read access to the application for
    /// controls that draw other components (the designer overlay).
    /// Widgetsets call this one.
    fn paint_with_app(&self, _app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint(c, info);
    }

    // ---- message dispatch -------------------------------------------------

    /// `WndProc`: routes a message to the hooks below.
    fn wnd_proc(&mut self, app: &mut App, msg: &mut Message) {
        // One shared dispatcher instead of one copy per control class.
        if let Some(c) = self.as_control_mut() {
            dispatch_message(c, app, msg);
        }
    }

    // ---- hooks (the JvExControls layer) ----------------------------------

    fn handle_created(&mut self, _app: &mut App) {}
    fn handle_destroyed(&mut self, _app: &mut App) {}

    /// `Resize` – fires `OnResize` (not while loading).
    fn resize(&mut self, app: &mut App) {
        if self.ctl().base.is_loading() {
            return;
        }
        fire_ctl(app, self.as_component_mut(), |c| &mut c.on_resize, &mut ());
    }
    /// Fires `OnChangeBounds` (not while loading).
    fn moved(&mut self, app: &mut App) {
        if self.ctl().base.is_loading() {
            return;
        }
        fire_ctl(
            app,
            self.as_component_mut(),
            |c| &mut c.on_change_bounds,
            &mut (),
        );
    }
    fn visible_changed(&mut self, _app: &mut App) {}
    fn enabled_changed(&mut self, _app: &mut App) {}
    fn text_changed(&mut self, _app: &mut App) {}
    fn font_changed(&mut self, _app: &mut App) {}
    fn color_changed(&mut self, _app: &mut App) {}

    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        fire_ctl(app, self.as_component_mut(), |c| &mut c.on_mouse_down, args);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        fire_ctl(app, self.as_component_mut(), |c| &mut c.on_mouse_up, args);
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        fire_ctl(app, self.as_component_mut(), |c| &mut c.on_mouse_move, args);
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        fire_ctl(
            app,
            self.as_component_mut(),
            |c| &mut c.on_mouse_wheel,
            args,
        );
    }
    /// The horizontal wheel: fires `OnMouseWheelHorz`.
    fn mouse_wheel_horz(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        fire_ctl(
            app,
            self.as_component_mut(),
            |c| &mut c.on_mouse_wheel_horz,
            args,
        );
    }
    fn mouse_enter(&mut self, app: &mut App) {
        fire_ctl(
            app,
            self.as_component_mut(),
            |c| &mut c.on_mouse_enter,
            &mut (),
        );
    }
    fn mouse_leave(&mut self, app: &mut App) {
        fire_ctl(
            app,
            self.as_component_mut(),
            |c| &mut c.on_mouse_leave,
            &mut (),
        );
    }
    /// `Click`: executes the linked action if any, otherwise fires `OnClick`.
    fn click(&mut self, app: &mut App) {
        if let Some(action) = self.ctl().action
            && !self.ctl().on_click.is_assigned()
        {
            app.execute_action(action);
            return;
        }
        fire_ctl(app, self.as_component_mut(), |c| &mut c.on_click, &mut ());
    }
    fn dbl_click(&mut self, app: &mut App) {
        fire_ctl(
            app,
            self.as_component_mut(),
            |c| &mut c.on_dbl_click,
            &mut (),
        );
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        fire_ctl(app, self.as_component_mut(), |c| &mut c.on_key_down, args);
    }
    fn key_up(&mut self, app: &mut App, args: &mut KeyArgs) {
        fire_ctl(app, self.as_component_mut(), |c| &mut c.on_key_up, args);
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        fire_ctl(app, self.as_component_mut(), |c| &mut c.on_key_press, args);
    }
    /// `DoEnter` – the control received focus.
    fn do_enter(&mut self, app: &mut App) {
        fire_ctl(app, self.as_component_mut(), |c| &mut c.on_enter, &mut ());
    }
    /// `DoExit` – the control lost focus.
    fn do_exit(&mut self, app: &mut App) {
        fire_ctl(app, self.as_component_mut(), |c| &mut c.on_exit, &mut ());
    }
    /// The user changed the text in the native widget.
    fn native_text_changed(&mut self, _app: &mut App, text: String) {
        self.ctl_mut().text = text;
    }
    fn native_toggled(&mut self, _app: &mut App, _checked: bool) {}
    fn native_selection_changed(&mut self, _app: &mut App, _index: i32) {}
    fn user_message(&mut self, _app: &mut App, _args: &mut UserArgs) {}
    /// A native scroll bar of the control was used.
    fn scroll(&mut self, _app: &mut App, _args: ScrollArgs) {}
    /// Scroll bars a native widgetset should show for this control (a
    /// [`NativeKind::ScrollBox`]); `None` hides one.
    fn scroll_bars(&self) -> (Option<ScrollBarInfo>, Option<ScrollBarInfo>) {
        (None, None)
    }

    /// `ActionChange`: mirror the linked action's state (`TControlActionLink`).
    fn action_changed(&mut self, _app: &mut App, action: &ActionSnapshot) {
        let c = self.ctl_mut();
        c.set_caption(action.caption.clone());
        c.set_enabled(action.enabled);
        c.set_visible(action.visible);
        c.set_hint(action.hint.clone());
    }

    /// A child was inserted into or removed from `children`.
    fn child_list_changed(&mut self, _app: &mut App, _child: ComponentId, _inserted: bool) {}

    // ---- context menu, drag and drop, hints (package F) ---------------------

    /// `DoContextPopup`: fires `OnContextPopup` before the `PopupMenu`
    /// shows; `args.handled` stops it.
    fn context_popup(&mut self, app: &mut App, args: &mut ContextPopupArgs) {
        fire_ctl(
            app,
            self.as_component_mut(),
            |c| &mut c.on_context_popup,
            args,
        );
    }
    /// `DoStartDrag`: fires `OnStartDrag`; set `args.drag_object` to drag
    /// data or an image.
    fn do_start_drag(&mut self, app: &mut App, args: &mut StartDragArgs) {
        fire_ctl(app, self.as_component_mut(), |c| &mut c.on_start_drag, args);
    }
    /// `DragOver`: whether a drop is welcome here.  By default the control
    /// accepts when `OnDragOver` is assigned and the handler leaves
    /// `accept` set.
    fn drag_over(&mut self, app: &mut App, args: &mut DragOverArgs) {
        args.accept = self.ctl().on_drag_over.is_assigned();
        if args.accept {
            fire_ctl(app, self.as_component_mut(), |c| &mut c.on_drag_over, args);
        }
    }
    /// `DragDrop`: the drop; fires `OnDragDrop`.
    fn drag_drop(&mut self, app: &mut App, args: &mut DragDropArgs) {
        fire_ctl(app, self.as_component_mut(), |c| &mut c.on_drag_drop, args);
    }
    /// `DoEndDrag`: the drag that started here is over; fires `OnEndDrag`.
    fn do_end_drag(&mut self, app: &mut App, args: &mut EndDragArgs) {
        fire_ctl(app, self.as_component_mut(), |c| &mut c.on_end_drag, args);
    }
    /// A drag rests or moves at `pos` (client coordinates) over this
    /// control: a scrollable one scrolls when `pos` is near its edge.
    /// Whether it scrolled.
    fn drag_auto_scroll(&mut self, _app: &mut App, _pos: Point) -> bool {
        false
    }
    /// `EditingDone`: fires `OnEditingDone` (an edit calls it on Enter or
    /// when it loses focus after a change; `App::editing_done` too).
    fn editing_done(&mut self, app: &mut App) {
        fire_ctl(
            app,
            self.as_component_mut(),
            |c| &mut c.on_editing_done,
            &mut (),
        );
    }
    /// `CM_HINTSHOW`: the control's say on the hint about to show (a
    /// truncated caption's full text, the item under the mouse); clear
    /// `args.can_show` to show none.
    fn hint_show(&mut self, _app: &mut App, _args: &mut crate::appevents::ShowHintArgs) {}
    /// Whether the hint depends on where in the control the pointer rests (a canvas with parts
    /// that each have a tip): moving the pointer then asks for the hint again, instead of keeping
    /// the answer given for the place it came from.
    fn hint_follows_pointer(&self) -> bool {
        false
    }
    /// For a drop-down (a combo box, a date edit): `Some(open)`, whether its list is open now.  Its hint
    /// keeps the side where the list opens clear and is not shown while the list is open.
    fn drop_down_state(&self) -> Option<bool> {
        None
    }

    // ---- edit commands (standard actions, clipboard) ------------------------

    /// Whether the control takes [`EditCommand`]s at all (an edit, a memo,
    /// a grid): the standard edit actions target it when it is focused
    /// (`HandlesTarget`).
    fn handles_edit_commands(&self) -> bool {
        false
    }
    /// Whether `cmd` can run now (`Copy` with a selection, `Undo` with
    /// something to undo): the standard edit actions' `Enabled`.
    fn edit_command_enabled(&self, _cmd: EditCommand) -> bool {
        false
    }
    /// Runs `cmd` (`CopyToClipboard`, `SelectAll`, `Undo`...); `false`
    /// when the control does not do it.
    fn edit_command(&mut self, _app: &mut App, _cmd: EditCommand) -> bool {
        false
    }
}

/// Places control `id` on a grid of cells: `cols` x `rows` cells from cell (`col`, `row`).
pub fn set_cell_bounds(app: &mut App, id: ComponentId, col: i32, row: i32, cols: i32, rows: i32) {
    let r = app.cell_rect(col, row, cols, rows);
    if let Some(c) = app.control_mut(id) {
        c.ctl_mut().set_bounds_rect(r);
    }
}

/// [`Control::wnd_proc`]'s default: routes a message to the hooks.
#[inline(never)]
pub fn dispatch_message(c: &mut dyn Control, app: &mut App, msg: &mut Message) {
    match msg {
        Message::Create => c.handle_created(app),
        Message::Destroy => c.handle_destroyed(app),
        Message::Size => c.resize(app),
        Message::Move => c.moved(app),
        Message::ShowWindow(_) => c.visible_changed(app),
        Message::Enable(_) => c.enabled_changed(app),
        Message::TextChanged => c.text_changed(app),
        Message::FontChanged => c.font_changed(app),
        Message::ColorChanged => c.color_changed(app),
        Message::MouseDown(a) => {
            c.ctl_mut().mouse_down_inside = true;
            c.mouse_down(app, a);
        }
        Message::MouseUp(a) => {
            let was_inside = std::mem::replace(&mut c.ctl_mut().mouse_down_inside, false);
            let inside = Rect::bounds(0, 0, c.ctl().width(), c.ctl().height())
                .contains(Point::new(a.x, a.y));
            let left = a.button == MouseButton::Left;
            c.mouse_up(app, a);
            if left && was_inside && inside && c.ctl().enabled {
                c.click(app);
            }
        }
        Message::MouseMove(a) => c.mouse_move(app, a),
        Message::MouseWheel(a) => {
            // `DoMouseWheelDown` / `Up` first; `Handled` stops the
            // default (OnMouseWheel and the control's scrolling).
            let down = a.delta < 0;
            if if down {
                c.ctl().on_mouse_wheel_down.is_assigned()
            } else {
                c.ctl().on_mouse_wheel_up.is_assigned()
            } {
                if down {
                    fire_ctl(app, c.as_component_mut(), |c| &mut c.on_mouse_wheel_down, a);
                } else {
                    fire_ctl(app, c.as_component_mut(), |c| &mut c.on_mouse_wheel_up, a);
                }
            }
            if !a.handled {
                c.mouse_wheel(app, a);
            }
        }
        Message::MouseWheelHorz(a) => c.mouse_wheel_horz(app, a),
        Message::MouseEnter => {
            c.ctl_mut().mouse_over = true;
            c.mouse_enter(app);
        }
        Message::MouseLeave => {
            c.ctl_mut().mouse_over = false;
            c.mouse_leave(app);
        }
        Message::Click => {
            if c.ctl().enabled {
                c.click(app);
            }
        }
        Message::DblClick => c.dbl_click(app),
        Message::KeyDown(a) => c.key_down(app, a),
        Message::KeyUp(a) => c.key_up(app, a),
        Message::KeyPress(a) => c.key_press(app, a),
        Message::SetFocus => {
            c.ctl_mut().focused = true;
            c.ctl_mut().dirty.insert(Dirty::PAINT);
            c.do_enter(app);
        }
        Message::KillFocus => {
            c.ctl_mut().focused = false;
            c.ctl_mut().dirty.insert(Dirty::PAINT);
            c.do_exit(app);
        }
        Message::NativeTextChanged(s) => {
            let s = s.clone();
            c.native_text_changed(app, s);
        }
        Message::NativeToggled(b) => {
            let b = *b;
            c.native_toggled(app, b);
        }
        Message::NativeSelectionChanged(i) => {
            let i = *i;
            c.native_selection_changed(app, i);
        }
        Message::Activate | Message::Deactivate | Message::CloseQuery(_) | Message::Close(_) => {
            if let Some(f) = c.as_form_mut() {
                f.form_wnd_proc(app, msg);
            }
        }
        Message::Scroll(a) => {
            let a = a.clone();
            c.scroll(app, a);
        }
        Message::User(u) => c.user_message(app, u),
    }
}

/// Fires one of [`ControlBase`]'s events with `sender` as the sender (the
/// shared body of the default hooks, so a control class does not carry
/// its own copy of each).
#[inline(never)]
pub fn fire_ctl<A: 'static>(
    app: &mut App,
    sender: &mut dyn Component,
    field: fn(&mut ControlBase) -> &mut Event<A>,
    args: &mut A,
) {
    let Some(c) = sender.as_control_mut() else {
        return;
    };
    let taken = std::mem::take(field(c.ctl_mut()));
    if taken.is_assigned() {
        taken.fire(app, sender, args);
    }
    if let Some(c) = sender.as_control_mut() {
        field(c.ctl_mut()).restore(taken);
    }
}

/// What the standard edit actions and the clipboard shortcuts ask of a
/// control (see [`Control::edit_command`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EditCommand {
    Cut,
    Copy,
    Paste,
    /// Deletes the selection (`ClearSelection`).
    Delete,
    SelectAll,
    Undo,
    Redo,
}

impl dyn Control {
    pub fn id(&self) -> ComponentId {
        self.base().id()
    }
    pub fn downcast_ref<T: Control>(&self) -> Option<&T> {
        self.as_any().downcast_ref::<T>()
    }
    pub fn downcast_mut<T: Control>(&mut self) -> Option<&mut T> {
        self.as_any_mut().downcast_mut::<T>()
    }
}

// ---------------------------------------------------------------------------
// Control methods that need the application (package F)
// ---------------------------------------------------------------------------

impl App {
    /// `BringToFront`: `id` on top of its siblings (a top-level form: in
    /// front of the other windows).
    pub fn bring_to_front(&mut self, id: impl Into<ComponentId>) {
        self.restack(id.into(), true);
    }

    /// `SendToBack`: `id` below its siblings.
    pub fn send_to_back(&mut self, id: impl Into<ComponentId>) {
        self.restack(id.into(), false);
    }

    fn restack(&mut self, id: ComponentId, front: bool) {
        let Some(parent) = self.control(id).map(|c| c.ctl().parent()) else {
            return;
        };
        let Some(p) = parent else {
            if front && self.form(id).is_some() {
                self.with_ws(|app, ws| ws.bring_to_front(app, id));
            }
            return;
        };
        if let Some(pc) = self.control_mut(p) {
            let kids = &mut pc.ctl_mut().children;
            kids.retain(|k| *k != id);
            if front {
                kids.push(id);
            } else {
                kids.insert(0, id);
            }
            pc.ctl_mut().mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
        }
        if let Some(c) = self.control_mut(id) {
            c.ctl_mut().mark_dirty(Dirty::ZORDER | Dirty::PAINT);
        }
        self.sync();
    }

    /// `CanFocus` (the VCL's, with the parents): showing, enabled, and a
    /// control that takes focus.
    pub fn can_focus(&self, id: impl Into<ComponentId>) -> bool {
        let id = id.into();
        self.control(id).is_some_and(|c| c.can_focus())
            && self.is_showing(id)
            && self.is_enabled(id)
    }

    /// `Focused`: whether `id` has the keyboard.
    pub fn is_focused(&self, id: impl Into<ComponentId>) -> bool {
        self.screen.focused == Some(id.into())
    }

    /// `Repaint` / `Refresh`: paints `id` now.
    pub fn repaint(&mut self, id: impl Into<ComponentId>) {
        self.invalidate(id.into());
        self.sync();
    }

    /// `Update`: paints what is invalid now.
    pub fn update_control(&mut self, id: impl Into<ComponentId>) {
        let _ = id.into();
        self.sync();
    }

    /// `InvalidateRect`: `r` (client coordinates) of `id` needs painting.
    /// Widgetsets repaint whole controls, so it invalidates `id`.
    pub fn invalidate_rect(&mut self, id: impl Into<ComponentId>, r: Rect) {
        if !r.is_empty() {
            self.invalidate(id.into());
        }
    }

    /// `EditingDone`: tells `id` the user finished editing
    /// ([`Control::editing_done`], `OnEditingDone`).
    pub fn editing_done(&mut self, id: impl Into<ComponentId>) {
        self.with_taken(id.into(), |app, c| {
            if let Some(c) = c.as_control_mut() {
                c.editing_done(app);
            }
        });
        self.sync();
    }
}
