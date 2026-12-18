//! `Viewbox` (feature `viewbox`; WPF's `Viewbox`): scales its content to
//! fit its own size.
//!
//! CCL controls are native windows or drawn widgets with integer bounds,
//! not a retained visual tree with render transforms, so the scaling is
//! done the way WinForms' `Control.Scale` does it: the children keep
//! their *natural* bounds and font sizes (what they had when they were
//! loaded or added) and get those times the scale factor.  The direct
//! children are placed by the viewbox's layout (centered); the controls
//! inside them that are not aligned (`Align = alNone`) are scaled on the
//! next idle, and every control with its own font gets the font scaled by
//! the smaller of the two factors.  Aligned controls are left to their
//! parent's layout.  In the designer nothing is scaled.
//!
//! The children (usually one, as in WPF) are each placed at their natural
//! size times the factors, centered, on top of each other.  A child's
//! natural size is the size it has at its first layout in the viewbox;
//! the controls inside it are recorded when the form has loaded (or on
//! the first scaling).  Call [`Viewbox::refresh_natural`] after changing
//! the content's sizes or fonts in code.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentId};
use crate::controls::{Control, ControlBase, Dirty, PaintInfo};
use crate::graphics::Canvas;
use crate::types::*;

crate::ccl_enum! {
    /// `Stretch`: how the content is scaled.
    #[derive(Default)]
    pub enum Stretch {
        /// Natural size.
        None => "smNone",
        /// Both directions to the viewbox's size (the aspect changes).
        Fill => "smFill",
        /// The same factor both ways, the whole content visible.
        #[default]
        Uniform => "smUniform",
        /// The same factor both ways, the viewbox covered (content may be
        /// cut off).
        UniformToFill => "smUniformToFill",
    }
}

crate::ccl_enum! {
    /// `StretchDirection`: whether the content may grow, shrink or both.
    #[derive(Default)]
    pub enum StretchDirection {
        #[default]
        Both => "sdBoth",
        UpOnly => "sdUpOnly",
        DownOnly => "sdDownOnly",
    }
}

/// What a scaled control had before it was scaled.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Natural {
    bounds: Rect,
    /// Its font's point size, `None` when it uses its parent's font.
    font: Option<i32>,
    /// A direct child that took its font from the viewbox: it gets a
    /// scaled font of its own (which its content inherits) and goes back
    /// to the parent's font at a factor of 1.
    inherited: bool,
}

/// The point size a font of size 0 ("platform default") is taken as.
const DEFAULT_POINT_SIZE: f64 = 9.0;

/// `Viewbox`.
#[derive(Debug)]
pub struct Viewbox {
    pub ctl: ControlBase,
    stretch: Stretch,
    stretch_direction: StretchDirection,
    /// The direct children's natural sizes (recorded by the layout).
    natural_size: RefCell<HashMap<ComponentId, Size>>,
    /// The inner controls' natural bounds and every control's font.
    natural: HashMap<ComponentId, Natural>,
    /// The factors of the last layout.
    scale: Cell<(f64, f64)>,
    /// The factors applied to the descendants and fonts.
    applied: (f64, f64),
}

impl Default for Viewbox {
    fn default() -> Self {
        Viewbox {
            ctl: ControlBase::with_size(150, 100),
            stretch: Stretch::Uniform,
            stretch_direction: StretchDirection::Both,
            natural_size: RefCell::new(HashMap::new()),
            natural: HashMap::new(),
            scale: Cell::new((1.0, 1.0)),
            applied: (1.0, 1.0),
        }
    }
}

impl Viewbox {
    pub fn stretch(&self) -> Stretch {
        self.stretch
    }
    /// `Stretch`.
    pub fn set_stretch(&mut self, v: Stretch) {
        self.stretch = v;
        self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
    }
    pub fn stretch_direction(&self) -> StretchDirection {
        self.stretch_direction
    }
    /// `StretchDirection`.
    pub fn set_stretch_direction(&mut self, v: StretchDirection) {
        self.stretch_direction = v;
        self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
    }
    /// The factors (x, y) the content is scaled by after the last layout.
    pub fn scale(&self) -> (f64, f64) {
        self.scale.get()
    }

    /// The scale factors for content of natural size `extent` in an area
    /// of size `avail`.
    pub fn factors(&self, extent: Size, avail: Size) -> (f64, f64) {
        if extent.cx <= 0 || extent.cy <= 0 || avail.cx <= 0 || avail.cy <= 0 {
            return (1.0, 1.0);
        }
        let (sx, sy) = (
            avail.cx as f64 / extent.cx as f64,
            avail.cy as f64 / extent.cy as f64,
        );
        let (sx, sy) = match self.stretch {
            Stretch::None => (1.0, 1.0),
            Stretch::Fill => (sx, sy),
            Stretch::Uniform => (sx.min(sy), sx.min(sy)),
            Stretch::UniformToFill => (sx.max(sy), sx.max(sy)),
        };
        let limit = |s: f64| match self.stretch_direction {
            StretchDirection::Both => s,
            StretchDirection::UpOnly => s.max(1.0),
            StretchDirection::DownOnly => s.min(1.0),
        };
        (limit(sx), limit(sy))
    }

    /// Forgets the natural bounds and fonts: the content's current ones
    /// (taken as unscaled) become natural on the next idle.  For changes
    /// made to the content in code.
    pub fn refresh_natural(&mut self, app: &mut App) {
        let (sx, sy) = self.applied;
        let me = self.ctl.base.id();
        let content = self.content(app);
        let map = &mut self.natural;
        map.clear();
        let mut sizes = self.natural_size.borrow_mut();
        sizes.clear();
        for id in content {
            if let Some(c) = app.control(id) {
                let b = c.ctl().bounds();
                let unscale = |v: i32, s: f64| (v as f64 / s).round() as i32;
                let bounds = Rect::bounds(
                    unscale(b.left, sx),
                    unscale(b.top, sy),
                    unscale(b.width(), sx),
                    unscale(b.height(), sy),
                );
                let s = sx.min(sy);
                let direct = c.ctl().parent() == Some(me);
                let inherited = direct && c.ctl().parent_font;
                let font = (!c.ctl().parent_font || direct).then(|| {
                    if c.ctl().font().size == 0 {
                        0
                    } else {
                        (c.ctl().font().size as f64 / s).round() as i32
                    }
                });
                map.insert(
                    id,
                    Natural {
                        bounds,
                        font,
                        inherited,
                    },
                );
                if direct {
                    sizes.insert(id, Size::new(bounds.width(), bounds.height()));
                }
            }
        }
        drop(sizes);
        self.ctl.mark_dirty(Dirty::LAYOUT);
    }

    /// Every control inside (the viewbox itself may be taken out of the
    /// registry while its hooks run, so this starts from its own list).
    fn content(&self, app: &App) -> Vec<ComponentId> {
        let mut out = Vec::new();
        for c in self.ctl.children() {
            out.push(*c);
            out.extend(app.descendants(*c));
        }
        out
    }
    /// Records the natural state of every descendant not seen yet.
    fn capture(&mut self, app: &App) {
        let me = self.ctl.base.id();
        let content = self.content(app);
        let map = &mut self.natural;
        for id in content {
            if map.contains_key(&id) {
                continue;
            }
            if let Some(c) = app.control(id) {
                // The content's root controls carry the font for the
                // controls that inherit it (most do), so theirs is scaled
                // even when it is the viewbox's.
                let inherited = c.ctl().parent() == Some(me) && c.ctl().parent_font;
                let font = (!c.ctl().parent_font || inherited).then_some(c.ctl().font().size);
                map.insert(
                    id,
                    Natural {
                        bounds: c.ctl().bounds(),
                        font,
                        inherited,
                    },
                );
            }
        }
    }

    /// Scales the inner controls and the fonts to the last layout's
    /// factors.
    fn apply(&mut self, app: &mut App) {
        self.capture(app);
        let (sx, sy) = self.scale.get();
        self.applied = (sx, sy);
        let me = self.ctl.base.id();
        let fs = sx.min(sy);
        let map = self.natural.clone();
        for id in self.content(app) {
            let Some(n) = map.get(&id).copied() else {
                continue;
            };
            let direct = app.control(id).and_then(|c| c.ctl().parent()) == Some(me);
            let Some(c) = app.control_mut(id) else {
                continue;
            };
            if n.inherited && (fs - 1.0).abs() < 1e-9 {
                c.ctl_mut().set_parent_font(true);
            } else if let Some(size) = n.font {
                let scaled = if (fs - 1.0).abs() < 1e-9 {
                    size
                } else {
                    ((if size == 0 {
                        DEFAULT_POINT_SIZE
                    } else {
                        size as f64
                    }) * fs)
                        .round()
                        .max(1.0) as i32
                };
                if c.ctl().font().size != scaled {
                    let mut f = c.ctl().font().clone();
                    f.size = scaled;
                    c.ctl_mut().set_font(f);
                }
            }
            if !direct && c.ctl().align() == Align::None {
                let b = n.bounds;
                let r = Rect::bounds(
                    (b.left as f64 * sx).round() as i32,
                    (b.top as f64 * sy).round() as i32,
                    (b.width() as f64 * sx).round() as i32,
                    (b.height() as f64 * sy).round() as i32,
                );
                if c.ctl().bounds() != r {
                    c.ctl_mut().set_bounds_rect(r);
                }
            }
        }
    }
}

crate::impl_component!(Viewbox, class = "Viewbox", control = ctl);

impl Component for Viewbox {
    fn loaded(&mut self, app: &mut App) {
        self.capture(app);
        self.ctl.mark_dirty(Dirty::LAYOUT);
    }
    fn wants_idle(&self) -> bool {
        !self.ctl.base.is_designing() && self.scale.get() != self.applied
    }
    fn idle(&mut self, app: &mut App) {
        self.apply(app);
    }
}

impl Control for Viewbox {
    fn layout_children(
        &self,
        client: Rect,
        children: &[(ComponentId, Size, Rect)],
    ) -> Option<Vec<Rect>> {
        if self.ctl.base.is_designing() || children.is_empty() {
            return None;
        }
        let mut map = self.natural_size.borrow_mut();
        let natural: Vec<Size> = children
            .iter()
            .map(|(id, size, _)| *map.entry(*id).or_insert(*size))
            .collect();
        drop(map);
        let extent = Size::new(
            natural.iter().map(|s| s.cx).max().unwrap_or(0),
            natural.iter().map(|s| s.cy).max().unwrap_or(0),
        );
        let (sx, sy) = self.factors(extent, Size::new(client.width(), client.height()));
        self.scale.set((sx, sy));
        Some(
            natural
                .iter()
                .map(|n| {
                    let (w, h) = (
                        (n.cx as f64 * sx).round() as i32,
                        (n.cy as f64 * sy).round() as i32,
                    );
                    Rect::bounds(
                        client.left + (client.width() - w) / 2,
                        client.top + (client.height() - h) / 2,
                        w,
                        h,
                    )
                })
                .collect(),
        )
    }
    fn child_list_changed(&mut self, app: &mut App, child: ComponentId, inserted: bool) {
        let _ = app;
        if !inserted {
            self.natural_size.borrow_mut().remove(&child);
            self.natural.remove(&child);
        }
        self.ctl.mark_dirty(Dirty::LAYOUT);
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        c.fill_rect(
            Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
            info.color,
        );
    }
}

crate::published! {
    impl Viewbox {
        @base ctl;
        Stretch: Ident (stretch, set_stretch);
        StretchDirection: Ident (stretch_direction, set_stretch_direction);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<Viewbox>();
}
