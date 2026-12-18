//! The measure/arrange protocol (phase 0 of `docs/layout-managers-design.md`).
//!
//! Layout stays what it was: integer rectangles in logical pixels.  This
//! module adds the vocabulary a *strategy* container speaks, next to the
//! legacy `Align` / `Anchors` / `ChildSizing` engine in [`crate::layout`]:
//!
//! * [`Avail`] and [`Desired`]: what a parent offers a child ("constraints
//!   down") and what the child wants ("sizes up");
//! * [`Control::measure`](crate::controls::Control::measure) and
//!   [`Control::arranged`](crate::controls::Control::arranged), default
//!   methods that reproduce today's behavior (the control's own size);
//! * the [`LayoutStrategy`] trait and the contexts it works in;
//! * the `Layout` property (`lyNone`: the legacy engine, the only value in
//!   phase 0).
//!
//! The types are always compiled (they are small and `Control` mentions
//! them); the engine that runs a strategy needs feature `layout-core`
//! (`crate::layout::engine`).

use std::fmt::Debug;

use crate::component::ComponentId;
use crate::controls::SizeConstraints;
use crate::types::*;

/// What a parent tells a child: the room on each axis, `None` for
/// unconstrained.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Avail {
    pub w: Option<i32>,
    pub h: Option<i32>,
}

impl Avail {
    /// No limit on either axis.
    pub const UNBOUNDED: Avail = Avail { w: None, h: None };
    pub const fn new(w: Option<i32>, h: Option<i32>) -> Avail {
        Avail { w, h }
    }
    /// Exactly `s` on both axes.
    pub const fn exact(s: Size) -> Avail {
        Avail {
            w: Some(s.cx),
            h: Some(s.cy),
        }
    }
}

/// What a child wants within an [`Avail`].  `baseline` is the distance from
/// the top of the box to the first text baseline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Desired {
    pub size: Size,
    pub baseline: Option<i32>,
}

impl Desired {
    pub const fn of(cx: i32, cy: i32) -> Desired {
        Desired {
            size: Size { cx, cy },
            baseline: None,
        }
    }
}

/// Space on the four physical sides, in logical pixels (margins, padding,
/// window insets).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Insets {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Insets {
    pub const ZERO: Insets = Insets {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Insets {
        Insets {
            left,
            top,
            right,
            bottom,
        }
    }
    pub const fn uniform(v: i32) -> Insets {
        Insets {
            left: v,
            top: v,
            right: v,
            bottom: v,
        }
    }
    pub const fn horizontal(&self) -> i32 {
        self.left + self.right
    }
    pub const fn vertical(&self) -> i32 {
        self.top + self.bottom
    }
    pub const fn is_zero(&self) -> bool {
        self.left == 0 && self.top == 0 && self.right == 0 && self.bottom == 0
    }
}

crate::ccl_enum! {
    /// `Layout` of a container: which strategy places its children.
    /// `lyNone` is the legacy engine (`Align`, `Anchors`, `ChildSizing`,
    /// the panel classes' own `layout_children`) and the default; a form
    /// that never mentions `Layout` lays out as it always did.  Phase 1
    /// adds `lyStack`, `lyFlex`, `lyDock`, `lyOverlay`; later phases `lyGrid`
    /// and the rest (feature `layout-<strategy>`).
    #[derive(Default)]
    pub enum Layout {
        /// Today's Align / Anchors / ChildSizing (the default).
        #[default]
        None => "lyNone",
    }
}

crate::ccl_enum! {
    /// `DesignDensity` of a form: the physical size of its logical pixel.
    /// `dd96` (default, 1/96 inch: Windows DIPs, every existing form);
    /// `dd160` (1/160 inch, Android dp / iOS pt: a form designed with
    /// Material numbers, 48 for a touch target).
    #[derive(Default)]
    pub enum DesignDensity {
        /// 96 logical pixels per inch (desktop; the default).
        #[default]
        Dd96 => "dd96",
        /// 160 logical pixels per inch (touch platforms).
        Dd160 => "dd160",
    }
}

impl DesignDensity {
    /// Logical pixels per inch.
    pub fn base_ppi(self) -> i32 {
        match self {
            DesignDensity::Dd96 => 96,
            DesignDensity::Dd160 => 160,
        }
    }
}

/// The default of [`Control::measure`](crate::controls::Control::measure):
/// the preferred size when the control auto-sizes and has one, else its
/// current size.  Not generic and not inlined: the one copy serves every
/// class (a default method is otherwise compiled again per class).
#[inline(never)]
pub fn default_measure(ctl: &crate::controls::ControlBase, preferred: Option<Size>) -> Desired {
    Desired {
        size: preferred.unwrap_or_else(|| ctl.size()),
        baseline: None,
    }
}

/// One attached (per-child) property a strategy reads, for the inspector,
/// the streaming namespace and lint.  Strategy-named: `Flex.Grow`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChildPropDef {
    /// The namespace, the strategy's name (`Flex`).
    pub namespace: &'static str,
    /// The property inside it (`Grow`).
    pub name: &'static str,
    pub description: &'static str,
}

/// What a strategy sees of one child (visible children only, in child
/// order).
#[derive(Clone, Copy, Debug)]
pub struct ChildRef {
    pub id: ComponentId,
    /// Position among the visible children.
    pub index: usize,
    /// `BorderSpacing`, the child's margin.
    pub margin: Insets,
    /// `Constraints` (0 = unconstrained); the engine applies them to
    /// [`MeasureCx::measure_child`] results and to placed rectangles.
    pub constraints: SizeConstraints,
}

/// The state both contexts share.
struct CxData<'a> {
    app: &'a crate::app::App,
    children: Vec<ChildRef>,
    rtl: bool,
    density: crate::layout::services::Density,
}

impl CxData<'_> {
    fn measure_child(&self, i: usize, avail: Avail) -> Desired {
        let Some(ch) = self.children.get(i) else {
            return Desired::default();
        };
        let Some(c) = self.app.control(ch.id) else {
            return Desired::default();
        };
        let mut d = c.measure(self.app, avail);
        let (w, h) = ch.constraints.apply(d.size.cx, d.size.cy);
        d.size = Size::new(w, h);
        d
    }
}

/// The context of [`LayoutStrategy::measure`].
pub struct MeasureCx<'a>(CxData<'a>);

impl<'a> MeasureCx<'a> {
    #[cfg_attr(not(feature = "layout-core"), allow(dead_code))]
    pub(crate) fn new(
        app: &'a crate::app::App,
        children: Vec<ChildRef>,
        rtl: bool,
        density: crate::layout::services::Density,
    ) -> Self {
        MeasureCx(CxData {
            app,
            children,
            rtl,
            density,
        })
    }
    pub fn children(&self) -> &[ChildRef] {
        &self.0.children
    }
    /// What child `i` wants within `avail`, its `Constraints` applied.
    pub fn measure_child(&self, i: usize, avail: Avail) -> Desired {
        self.0.measure_child(i, avail)
    }
    /// Whether horizontal results are mirrored (right-to-left).
    pub fn rtl(&self) -> bool {
        self.0.rtl
    }
    pub fn density(&self) -> crate::layout::services::Density {
        self.0.density
    }
}

/// The context of [`LayoutStrategy::arrange`].  Strategies work in
/// *logical* coordinates (start/end); the engine mirrors the placed
/// rectangles horizontally when [`rtl`](Self::rtl) is true.
pub struct ArrangeCx<'a> {
    data: CxData<'a>,
    placed: Vec<Option<Rect>>,
}

impl<'a> ArrangeCx<'a> {
    #[cfg_attr(not(feature = "layout-core"), allow(dead_code))]
    pub(crate) fn new(
        app: &'a crate::app::App,
        children: Vec<ChildRef>,
        rtl: bool,
        density: crate::layout::services::Density,
    ) -> Self {
        let placed = vec![None; children.len()];
        ArrangeCx {
            data: CxData {
                app,
                children,
                rtl,
                density,
            },
            placed,
        }
    }
    pub fn children(&self) -> &[ChildRef] {
        &self.data.children
    }
    pub fn measure_child(&self, i: usize, avail: Avail) -> Desired {
        self.data.measure_child(i, avail)
    }
    /// Gives child `i` the rectangle `r` (in the container's client
    /// coordinates, before the right-to-left mirror).
    pub fn place(&mut self, i: usize, r: Rect) {
        if let Some(slot) = self.placed.get_mut(i) {
            *slot = Some(r);
        }
    }
    pub fn rtl(&self) -> bool {
        self.data.rtl
    }
    pub fn density(&self) -> crate::layout::services::Density {
        self.data.density
    }
    #[cfg_attr(not(feature = "layout-core"), allow(dead_code))]
    pub(crate) fn finish(self) -> (Vec<ChildRef>, Vec<Option<Rect>>) {
        (self.data.children, self.placed)
    }
}

/// A container's layout algorithm.  Values are shared (`Rc`) by the
/// container's extension slot; a strategy keeps only its settings, never
/// per-pass state.
pub trait LayoutStrategy: Debug {
    /// The strategy's name (`"Flex"`): the `Layout.` / attached-property
    /// namespace.
    fn kind(&self) -> &'static str;
    /// The container's desired size within `avail`, from its children's.
    fn measure(&self, cx: &mut MeasureCx, avail: Avail) -> Desired;
    /// Places every child (`cx.place`) inside `content`, the container's
    /// client rectangle.
    fn arrange(&self, cx: &mut ArrangeCx, content: Rect);
    /// The attached properties this strategy reads from its children.
    fn child_props(&self) -> &'static [ChildPropDef] {
        &[]
    }
}
