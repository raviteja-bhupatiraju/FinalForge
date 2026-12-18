//! `PairSplitter` / `PairSplitterSide` (LCL): two panes with a bar
//! between them to drag; and `StackPanel` (VCL): children stacked in a
//! column or a row.

use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::extctrls::Panel;
use crate::graphics::Canvas;
use crate::messages::*;
use crate::types::*;

// ---------------------------------------------------------------------------
// PairSplitter
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `SplitterType`: the sides left and right of a vertical bar
    /// (`pstHorizontal`), or above and below a horizontal one.
    #[derive(Default)]
    pub enum PairSplitterType {
        #[default]
        Horizontal => "pstHorizontal",
        Vertical => "pstVertical",
    }
}

/// `PairSplitterSide`: one pane of a [`PairSplitter`].
#[derive(Debug)]
pub struct PairSplitterSide {
    pub ctl: ControlBase,
}

impl Default for PairSplitterSide {
    fn default() -> Self {
        PairSplitterSide {
            ctl: ControlBase::with_size(90, 90),
        }
    }
}

crate::impl_component!(PairSplitterSide, class = "PairSplitterSide", control = ctl);
impl Component for PairSplitterSide {}

impl Control for PairSplitterSide {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Panel
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        c.fill_rect(
            Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
            info.color,
        );
    }
}

crate::published! {
    impl PairSplitterSide {
        @base ctl;
    }
}

/// `PairSplitter`: exactly two [`PairSplitterSide`]s (made with it,
/// streamed as its children) and the bar between them; `Position` is the
/// size of the first side.
#[derive(Debug)]
pub struct PairSplitter {
    pub ctl: ControlBase,
    position: i32,
    splitter_type: PairSplitterType,
    bar: i32,
    sides: [Option<ComponentId>; 2],
    /// The mouse (along the bar's axis) and the position when a drag began.
    drag: Option<(i32, i32)>,
    pub on_moved: Event<()>,
}

impl Default for PairSplitter {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(200, 90);
        ctl.cursor = Cursor::HSplit;
        PairSplitter {
            ctl,
            position: 90,
            splitter_type: PairSplitterType::Horizontal,
            bar: 5,
            sides: [None; 2],
            drag: None,
            on_moved: Event::new(),
        }
    }
}

impl PairSplitter {
    /// `Position`: the size of the first side.
    pub fn position(&self) -> i32 {
        self.position
    }
    pub fn set_position(&mut self, v: i32) {
        let v = v.max(0);
        if v != self.position {
            self.position = v;
            self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
        }
    }
    pub fn splitter_type(&self) -> PairSplitterType {
        self.splitter_type
    }
    pub fn set_splitter_type(&mut self, v: PairSplitterType) {
        if v != self.splitter_type {
            self.splitter_type = v;
            self.ctl.set_cursor(if v == PairSplitterType::Horizontal {
                Cursor::HSplit
            } else {
                Cursor::VSplit
            });
            self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
        }
    }
    /// `Sides[i]`.
    pub fn side(&self, i: usize) -> Option<ComponentId> {
        self.sides.get(i).copied().flatten()
    }
    fn find_sides(&mut self, app: &App) {
        let mut found = self
            .ctl
            .children()
            .iter()
            .copied()
            .filter(|c| app.get::<PairSplitterSide>(*c).is_some());
        self.sides = [found.next(), found.next()];
        self.ctl.mark_dirty(Dirty::LAYOUT);
    }
    fn length(&self) -> i32 {
        if self.splitter_type == PairSplitterType::Horizontal {
            self.client_width()
        } else {
            self.client_height()
        }
    }
    fn along(&self, x: i32, y: i32) -> i32 {
        if self.splitter_type == PairSplitterType::Horizontal {
            x
        } else {
            y
        }
    }
}

crate::impl_component!(PairSplitter, class = "PairSplitter", control = ctl);

impl Component for PairSplitter {
    fn after_construction(&mut self, app: &mut App) {
        // A new splitter makes its sides; a streamed one reads them.
        if self.ctl.base.is_loading() {
            return;
        }
        let me = self.ctl.base.id();
        let owner = self.ctl.base.owner();
        for _ in 0..2 {
            let name = (1..)
                .map(|i| format!("PairSplitterSide{i}"))
                .find(|n| owner.is_none_or(|o| app.find_component(o, n).is_none()))
                .unwrap();
            let id = app.create_named::<PairSplitterSide>(owner, &name).id();
            app.set_parent(id, Some(me));
        }
    }
    fn loaded(&mut self, app: &mut App) {
        self.find_sides(app);
    }
}

impl Control for PairSplitter {
    fn child_list_changed(&mut self, app: &mut App, _child: ComponentId, _inserted: bool) {
        self.find_sides(app);
    }
    fn layout_children(
        &self,
        client: Rect,
        children: &[(ComponentId, Size, Rect)],
    ) -> Option<Vec<Rect>> {
        let len = self.length();
        let pos = self.position.clamp(0, (len - self.bar).max(0));
        let horizontal = self.splitter_type == PairSplitterType::Horizontal;
        Some(
            children
                .iter()
                .map(|(id, s, _)| {
                    let (a, b) = match self.sides.iter().position(|x| *x == Some(*id)) {
                        Some(0) => (0, pos),
                        Some(_) => (pos + self.bar, len),
                        None => return Rect::bounds(client.left, client.top, s.cx, s.cy),
                    };
                    if horizontal {
                        Rect::new(client.left + a, client.top, client.left + b, client.bottom)
                    } else {
                        Rect::new(client.left, client.top + a, client.right, client.top + b)
                    }
                })
                .collect(),
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left {
            self.drag = Some((self.along(args.x, args.y), self.position));
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        if let Some((start, pos)) = self.drag {
            let v = (pos + self.along(args.x, args.y) - start)
                .clamp(0, (self.length() - self.bar).max(0));
            self.set_position(v);
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        if self.drag.take().is_some() {
            crate::fire!(self.on_moved, app, self, &mut ());
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        c.fill_rect(
            Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
            if self.drag.is_some() {
                crate::graphics::themed_color(
                    Color::Rgb(200, 200, 200),
                    Color::BTN_FACE,
                    Color::BTN_TEXT,
                    0.25,
                )
            } else {
                info.color
            },
        );
    }
}

crate::published! {
    impl PairSplitter {
        @base ctl;
        Position: Int (position, set_position);
        SplitterType: Ident (splitter_type, set_splitter_type);
        OnMoved: Event (on_moved);
    }
}

// ---------------------------------------------------------------------------
// StackPanel
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `Orientation` of a [`StackPanel`].
    #[derive(Default)]
    pub enum StackPanelOrientation {
        #[default]
        Vertical => "spoVertical",
        Horizontal => "spoHorizontal",
    }
}

crate::ccl_enum! {
    /// `HorizontalPositioning`: where children of a vertical stack sit
    /// across it.
    #[derive(Default)]
    pub enum StackHorizontalPositioning {
        #[default]
        Left => "sphpLeft",
        Center => "sphpCenter",
        Right => "sphpRight",
        Fill => "sphpFill",
    }
}

crate::ccl_enum! {
    /// `VerticalPositioning`: where children of a horizontal stack sit
    /// across it.
    #[derive(Default)]
    pub enum StackVerticalPositioning {
        #[default]
        Top => "spvpTop",
        Center => "spvpCenter",
        Bottom => "spvpBottom",
        Fill => "spvpFill",
    }
}

/// `StackPanel`: its children one under another (or side by side), each
/// keeping its size along the stack, `Spacing` apart.  It has all of
/// `Panel`'s properties.
#[derive(Debug)]
pub struct StackPanel {
    pub(crate) panel: Panel,
    orientation: StackPanelOrientation,
    spacing: i32,
    horizontal_positioning: StackHorizontalPositioning,
    vertical_positioning: StackVerticalPositioning,
}

impl Default for StackPanel {
    fn default() -> Self {
        let mut panel = Panel::default();
        panel.ctl.set_size(185, 200);
        StackPanel {
            panel,
            orientation: StackPanelOrientation::Vertical,
            spacing: 2,
            horizontal_positioning: StackHorizontalPositioning::Left,
            vertical_positioning: StackVerticalPositioning::Top,
        }
    }
}

impl StackPanel {
    pub fn orientation(&self) -> StackPanelOrientation {
        self.orientation
    }
    pub fn set_orientation(&mut self, v: StackPanelOrientation) {
        self.orientation = v;
        self.panel.ctl.mark_dirty(Dirty::LAYOUT);
    }
    pub fn spacing(&self) -> i32 {
        self.spacing
    }
    /// `Spacing`: the gap between two children.
    pub fn set_spacing(&mut self, v: i32) {
        self.spacing = v;
        self.panel.ctl.mark_dirty(Dirty::LAYOUT);
    }
    pub fn horizontal_positioning(&self) -> StackHorizontalPositioning {
        self.horizontal_positioning
    }
    pub fn set_horizontal_positioning(&mut self, v: StackHorizontalPositioning) {
        self.horizontal_positioning = v;
        self.panel.ctl.mark_dirty(Dirty::LAYOUT);
    }
    pub fn vertical_positioning(&self) -> StackVerticalPositioning {
        self.vertical_positioning
    }
    pub fn set_vertical_positioning(&mut self, v: StackVerticalPositioning) {
        self.vertical_positioning = v;
        self.panel.ctl.mark_dirty(Dirty::LAYOUT);
    }
}

/// The stack of `items` (size, margins) in `client`.
pub fn stack(
    client: Rect,
    vertical: bool,
    spacing: i32,
    across: i8,
    items: &[(Size, Rect)],
) -> Vec<Rect> {
    let mut pos = 0;
    items
        .iter()
        .map(|(s, m)| {
            // Across the stack: -1 start, 0 center, 1 end, 2 fill.
            let (room, size, m0, m1) = if vertical {
                (client.width(), s.cx, m.left, m.right)
            } else {
                (client.height(), s.cy, m.top, m.bottom)
            };
            let avail = room - m0 - m1;
            let (off, len) = match across {
                2 => (0, avail.max(0)),
                0 => ((avail - size) / 2, size),
                1 => (avail - size, size),
                _ => (0, size),
            };
            let r = if vertical {
                Rect::bounds(
                    client.left + m.left + off,
                    client.top + pos + m.top,
                    len,
                    s.cy,
                )
            } else {
                Rect::bounds(
                    client.left + pos + m.left,
                    client.top + m.top + off,
                    s.cx,
                    len,
                )
            };
            pos += if vertical {
                s.cy + m.top + m.bottom
            } else {
                s.cx + m.left + m.right
            } + spacing;
            r
        })
        .collect()
}

crate::impl_component!(StackPanel, class = "StackPanel", control = panel.ctl);
impl Component for StackPanel {}

impl Control for StackPanel {
    fn layout_children(
        &self,
        client: Rect,
        children: &[(ComponentId, Size, Rect)],
    ) -> Option<Vec<Rect>> {
        let client = client.inflate(-self.panel.border_width, -self.panel.border_width);
        let vertical = self.orientation == StackPanelOrientation::Vertical;
        let across = if vertical {
            match self.horizontal_positioning {
                StackHorizontalPositioning::Left => -1,
                StackHorizontalPositioning::Center => 0,
                StackHorizontalPositioning::Right => 1,
                StackHorizontalPositioning::Fill => 2,
            }
        } else {
            match self.vertical_positioning {
                StackVerticalPositioning::Top => -1,
                StackVerticalPositioning::Center => 0,
                StackVerticalPositioning::Bottom => 1,
                StackVerticalPositioning::Fill => 2,
            }
        };
        let items: Vec<(Size, Rect)> = children.iter().map(|(_, s, m)| (*s, *m)).collect();
        Some(stack(client, vertical, self.spacing, across, &items))
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.panel.paint_with_app(app, c, info);
    }
    fn client_insets(&self) -> Rect {
        self.panel.client_insets()
    }
}

crate::published! {
    impl StackPanel {
        @base panel;
        Orientation: Ident (orientation, set_orientation);
        Spacing: Int (spacing, set_spacing);
        HorizontalPositioning: Ident (horizontal_positioning, set_horizontal_positioning);
        VerticalPositioning: Ident (vertical_positioning, set_vertical_positioning);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<PairSplitter>();
    classes.register::<PairSplitterSide>();
    classes.register::<StackPanel>();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stack_keeps_sizes_and_spacing() {
        let items = [
            (Size::new(40, 20), Rect::default()),
            (Size::new(60, 10), Rect::default()),
        ];
        let r = stack(Rect::new(0, 0, 100, 100), true, 2, 0, &items);
        assert_eq!(
            r,
            vec![Rect::bounds(30, 0, 40, 20), Rect::bounds(20, 22, 60, 10)]
        );
        let r = stack(Rect::new(0, 0, 100, 50), false, 0, 2, &items);
        assert_eq!(r[1], Rect::bounds(40, 0, 60, 50), "fills across a row");
    }
}
