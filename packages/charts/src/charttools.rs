//! `ChartToolset` (TAChart's `TChartToolset`): the mouse tools of a
//! `Chart` (its `Toolset` property): zoom by dragging a rectangle or with
//! the wheel, pan by dragging or with the wheel, a hint at the data point
//! under the mouse, a crosshair, two data cursors that measure, a
//! rubber-band selection, a click on the legend that hides a series.
//! Zooming and panning work on one axis when they start on its labels.

use ccl::collection::{Collection, CollectionItem};
use ccl::component::{Component, ComponentBase};
use ccl::types::*;

ccl::ccl_enum! {
    /// What a tool does.
    #[derive(Default)]
    pub enum ChartToolKind {
        /// Drag a rectangle to zoom into it; dragging leftwards zooms out
        /// to the full extent (`TZoomDragTool`).
        #[default]
        ZoomDrag => "ctZoomDrag",
        /// The wheel zooms around the mouse (`TZoomMouseWheelTool`).
        ZoomWheel => "ctZoomWheel",
        /// Dragging moves the view (`TPanDragTool`).
        PanDrag => "ctPanDrag",
        /// The wheel moves the view sideways (`TPanMouseWheelTool`).
        PanWheel => "ctPanWheel",
        /// A hint with the value under the mouse (`TDataPointHintTool`).
        DataPointHint => "ctDataPointHint",
        /// Lines through the mouse (`TDataPointCrosshairTool`).
        Crosshair => "ctCrosshair",
        /// A click puts cursor A, the next cursor B; the readout shows
        /// both points and their difference.
        DataCursor => "ctDataCursor",
        /// Drag a rectangle to select the points in it (`OnSelectionChanged`).
        Select => "ctSelect",
        /// A click on a legend entry shows or hides its series.
        LegendToggle => "ctLegendToggle",
        /// A double click shows everything again.
        Reset => "ctReset",
    }
}

/// A tool of `Tools`: what it does and which button and keys start it.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartTool {
    pub kind: ChartToolKind,
    pub button: MouseButton,
    /// `Shift`: the keys that must be down (none: any).
    pub shift: ShiftState,
    pub enabled: bool,
}

impl Default for ChartTool {
    fn default() -> Self {
        ChartTool {
            kind: ChartToolKind::ZoomDrag,
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            enabled: true,
        }
    }
}

impl CollectionItem for ChartTool {
    fn display_name(&self) -> String {
        self.kind.ident().trim_start_matches("ct").to_string()
    }
}

ccl::published! {
    impl ChartTool {
        Kind: Ident (kind);
        Button: Ident (button);
        Shift: Set (shift);
        Enabled: Bool (enabled);
    }
}

/// A copy of what the chart's mouse handlers ask the toolset, so they can
/// use it while the chart is being changed.
#[derive(Clone, Debug, Default)]
pub struct ToolState {
    tools: Vec<ChartTool>,
    pub reset_on_double_click: bool,
}

fn keys(s: ShiftState) -> Vec<ShiftKey> {
    s.iter()
        .filter(|k| matches!(k, ShiftKey::Shift | ShiftKey::Ctrl | ShiftKey::Alt))
        .collect()
}

fn find(
    tools: &[ChartTool],
    kinds: &[ChartToolKind],
    button: MouseButton,
    shift: ShiftState,
) -> Option<ChartToolKind> {
    let pressed = keys(shift);
    let mut candidates = tools
        .iter()
        .filter(|t| t.enabled && t.button == button && kinds.contains(&t.kind));
    candidates
        .clone()
        .find(|t| !t.shift.is_empty() && keys(t.shift) == pressed)
        .or_else(|| candidates.find(|t| t.shift.is_empty()))
        .map(|t| t.kind)
}

impl ToolState {
    /// The drag tool a press starts.
    pub fn drag(&self, button: MouseButton, shift: ShiftState) -> Option<ChartToolKind> {
        find(
            &self.tools,
            &[
                ChartToolKind::ZoomDrag,
                ChartToolKind::PanDrag,
                ChartToolKind::Select,
            ],
            button,
            shift,
        )
    }
    /// Whether the press places a data cursor.
    pub fn cursor(&self, button: MouseButton, shift: ShiftState) -> bool {
        find(&self.tools, &[ChartToolKind::DataCursor], button, shift).is_some()
    }
}

/// `ChartToolset`.
#[derive(Debug, Default)]
pub struct ChartToolset {
    pub(crate) base: ComponentBase,
    tools: Collection<ChartTool>,
}

impl ChartToolset {
    pub fn tools(&self) -> &Collection<ChartTool> {
        &self.tools
    }
    pub fn tools_mut(&mut self) -> &mut Collection<ChartTool> {
        &mut self.tools
    }
    /// Adds a tool; its index.
    pub fn add(&mut self, kind: ChartToolKind, button: MouseButton, shift: ShiftState) -> usize {
        self.tools.push(ChartTool {
            kind,
            button,
            shift,
            enabled: true,
        })
    }
    /// The tools TAChart users expect: left drag zooms, right drag pans,
    /// the wheel zooms, hints at points.
    pub fn standard() -> Self {
        let mut t = ChartToolset::default();
        t.add(
            ChartToolKind::ZoomDrag,
            MouseButton::Left,
            ShiftState::empty(),
        );
        t.add(
            ChartToolKind::PanDrag,
            MouseButton::Right,
            ShiftState::empty(),
        );
        t.add(
            ChartToolKind::ZoomWheel,
            MouseButton::Left,
            ShiftState::empty(),
        );
        t.add(
            ChartToolKind::DataPointHint,
            MouseButton::Left,
            ShiftState::empty(),
        );
        t
    }
    /// The tools for measuring: `standard`, a crosshair, the legend toggle,
    /// a double click to reset, Ctrl+click for the data cursors, and
    /// Shift+drag selecting points.
    pub fn scientific() -> Self {
        let mut t = ChartToolset::standard();
        t.add(
            ChartToolKind::Crosshair,
            MouseButton::Left,
            ShiftState::empty(),
        );
        t.add(
            ChartToolKind::LegendToggle,
            MouseButton::Left,
            ShiftState::empty(),
        );
        t.add(ChartToolKind::Reset, MouseButton::Left, ShiftState::empty());
        t.add(
            ChartToolKind::DataCursor,
            MouseButton::Left,
            ShiftState::of(&[ShiftKey::Ctrl]),
        );
        t.add(
            ChartToolKind::Select,
            MouseButton::Left,
            ShiftState::of(&[ShiftKey::Shift]),
        );
        t
    }
    /// The enabled tool for a press of `button` with `shift` (the drag
    /// tools).
    pub fn drag_tool(&self, button: MouseButton, shift: ShiftState) -> Option<ChartToolKind> {
        self.clone_state().drag(button, shift)
    }
    /// Whether an enabled tool of `kind` is there.
    pub fn has(&self, kind: ChartToolKind) -> bool {
        self.tools.iter().any(|t| t.enabled && t.kind == kind)
    }
    /// Whether an enabled click tool of `kind` answers `button` with `shift`.
    pub fn button_tool(&self, kind: ChartToolKind, button: MouseButton, shift: ShiftState) -> bool {
        find(
            &self.tools.iter().cloned().collect::<Vec<_>>(),
            &[kind],
            button,
            shift,
        )
        .is_some()
    }
    pub fn clone_state(&self) -> ToolState {
        ToolState {
            tools: self.tools.iter().cloned().collect(),
            reset_on_double_click: self.has(ChartToolKind::Reset),
        }
    }
}

ccl::impl_component!(ChartToolset, class = "ChartToolset", base = base);
impl Component for ChartToolset {}
ccl::published! {
    impl ChartToolset {
        @base base;
        Tools: Collection (tools);
    }
}

pub fn register_classes(classes: &mut ccl::component::ClassRegistry) {
    classes.register::<ChartToolset>();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_press_picks_its_tool() {
        let t = ChartToolset::scientific();
        assert_eq!(
            t.drag_tool(MouseButton::Left, ShiftState::empty()),
            Some(ChartToolKind::ZoomDrag)
        );
        assert_eq!(
            t.drag_tool(MouseButton::Left, ShiftState::of(&[ShiftKey::Shift])),
            Some(ChartToolKind::Select)
        );
        assert_eq!(
            t.drag_tool(MouseButton::Right, ShiftState::empty()),
            Some(ChartToolKind::PanDrag)
        );
        assert!(t.button_tool(
            ChartToolKind::DataCursor,
            MouseButton::Left,
            ShiftState::of(&[ShiftKey::Ctrl])
        ));
        assert!(!t.button_tool(
            ChartToolKind::DataCursor,
            MouseButton::Left,
            ShiftState::empty()
        ));
        assert!(t.clone_state().reset_on_double_click);
    }
}
