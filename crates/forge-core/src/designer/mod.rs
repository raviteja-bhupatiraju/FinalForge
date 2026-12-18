//! The form designer.
//!
//! Lazarus floats the designer, the object inspector and the palette as
//! separate windows; modern Delphi docks everything into one window with the
//! designed form embedded in the editor area.  CCL follows the Delphi
//! layout: [`ide::Ide`] is one form, and the form being designed is an
//! *embedded* form (see `App::embed_form`) inside a [`DesignHost`] that
//! draws window chrome around it, under a [`DesignSurface`] that owns all
//! mouse and keyboard interaction.
//!
//! The surface is an `Overlay` control (see [`NativeKind::Overlay`]): the
//! application hands it every mouse event inside the designed form by hit
//! testing, native widgetsets keep the real controls from reacting while
//! they are `csDesigning`, and the selection handles, anchor pins, guide
//! lines and rubber band are overlay marks shown above everything.  This is
//! Delphi's arrangement (grab handles are separate small windows) and it
//! works with native child windows; character widgetsets simply paint the
//! surface on top.
//!
//! The designer state ([`Designer`]) is platform independent and fully
//! scriptable, so it can be tested headlessly: selection, drag-move with
//! alignment guides, drag-resize, rubber-band selection, creating
//! components from the palette, deleting, z-order, alignment, visual anchor
//! editing, property editing through the object inspector, and undo/redo
//! (snapshots are `.rfm` text, the same format the designer saves).

pub use forge_kit::build;
pub mod assistant;
pub mod mcp;
pub use forge_kit::codegen;
pub use forge_kit::configs;
pub use forge_kit::frontend;
pub mod datamodule;
pub use forge_kit::gtk_runtime;
// `ide` (the shell) is in the forge-shell crate.
pub mod inspector;
pub mod rfm_assist;
pub use forge_kit::packages;
pub mod filterbox;
pub mod icon_picker;
pub mod palette;
pub mod picture;
pub mod style_designer;
pub use forge_kit::project;
pub mod apps;
pub mod style_text;
pub mod templates;
pub mod templates_pro;
pub use forge_kit::toolchain;
pub mod gallery;
pub mod guides;
pub mod wizard_cats;
pub mod wizards;
pub use forge_kit::workspace;
pub mod roots;
pub use forge_kit::textfile;
pub mod action_editor;
pub mod android_forms;
pub mod binding_designer;
pub mod bindings;
pub mod bindings_manager;
pub mod class_icons;
pub mod common_props;
pub mod conndefs;
pub mod credstore;
pub mod data_editors;
pub mod db_wizard;
pub mod dbmodule;
pub mod device;
pub mod editors2;
pub mod erd;
pub mod fields_editor;
pub(crate) mod fsutil;
pub mod iconbar;
pub mod inherit;
pub mod items_editor;
pub mod livedata;
pub mod menu_tree;
pub mod preview;
pub mod prop_guide;
pub mod propgrid;
pub mod shared;
pub mod size_dialogs;
pub mod sql_assist;
pub mod sshtunnel;
pub mod toolbar_editor;
pub mod uml;
pub mod uses;

use ccl::app::App;
use ccl::comctrls::{PageControl, TabControl, TabSheet, ToolBar};
use ccl::component::{Component, ComponentId, ComponentStateFlag, Handle};
use ccl::controls::{Control, ControlBase, Dirty, NativeKind, OverlayMark, PaintInfo};
use ccl::event::Event;
use ccl::graphics::{Canvas, PenStyle};
use ccl::messages::*;
use ccl::reflect::Value;
use ccl::types::*;

/// Where the designed form is drawn in its host (top left, below its caption bar; on a character-cell screen
/// on cell boundaries, with room for the frame, its caption row and the menu bar row above it).  Its own `Left`
/// and `Top` are where the program's window opens: the designer keeps them (see [`form_position`]) and saves
/// them.
pub fn design_origin(m: &dyn ccl::graphics::TextMetrics) -> Point {
    cells(m).map_or_else(
        || Point::new(24, 24 + DESIGN_CAPTION),
        |c| Point::new(2 * c.cx, 3 * c.cy),
    )
}

/// The cell of a screen that lays out and draws in whole cells (the terminal widgetset), where the designer
/// works on the cell grid: `None` on a pixel screen (and on the text widgetset, whose cells are pixels).
fn cells(m: &dyn ccl::graphics::TextMetrics) -> Option<Size> {
    m.whole_cells().then(|| m.character_cell()).flatten()
}

/// `v` px in whole cells of `cell` px (at least one cell, unless `v` is 0).
fn round_cells(v: i32, cell: i32) -> i32 {
    if v <= 0 {
        v
    } else {
        ((v + cell / 2) / cell).max(1) * cell
    }
}

/// The rubber band drawn from `a` to `b`: on a cell screen the cells it passes through, so a band along one row
/// still has a height.
fn rubber_band(a: Point, b: Point, cell: Option<Size>) -> Rect {
    let (lo, hi) = (
        Point::new(a.x.min(b.x), a.y.min(b.y)),
        Point::new(a.x.max(b.x), a.y.max(b.y)),
    );
    match cell {
        Some(c) => Rect::new(
            lo.x.div_euclid(c.cx) * c.cx,
            lo.y.div_euclid(c.cy) * c.cy,
            (hi.x.div_euclid(c.cx) + 1) * c.cx,
            (hi.y.div_euclid(c.cy) + 1) * c.cy,
        ),
        None => Rect::new(lo.x, lo.y, hi.x, hi.y),
    }
}

/// `v` px at the nearest cell boundary of `cell` px.
fn nearest_cell(v: i32, cell: i32) -> i32 {
    (v + cell / 2).div_euclid(cell) * cell
}

/// Height of the menu bar above a designed form: a cell row on a cell screen.
fn menu_bar_height(m: &dyn ccl::graphics::TextMetrics) -> i32 {
    cells(m).map_or(MENU_BAR, |c| c.cy)
}

thread_local! {
    /// The `Left` and `Top` of each designed form, by its root.
    static FORM_POSITIONS: std::cell::RefCell<std::collections::HashMap<ComponentId, Point>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// The designed form `root`'s own `Left` and `Top` (it is drawn at
/// [`design_origin`]).
pub fn form_position(root: ComponentId) -> Option<Point> {
    FORM_POSITIONS.with_borrow(|m| m.get(&root).copied())
}

/// `.rfm` text with the root's `Left` and `Top` set to `p`.
pub fn with_form_position(text: &str, p: Point) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut root_props = true;
    let mut seen = (false, false);
    for (i, line) in text.lines().enumerate() {
        if i > 0
            && root_props
            && (line.starts_with("  object ") || line.starts_with("  inherited ") || line == "end")
        {
            // The root's properties end here: add what was missing.
            let at = out.len();
            if !seen.1 {
                out.insert(at.min(1), format!("  Top = {}", p.y));
            }
            if !seen.0 {
                out.insert(at.min(1), format!("  Left = {}", p.x));
            }
            root_props = false;
        }
        if root_props && i > 0 {
            if line.starts_with("  Left = ") {
                out.push(format!("  Left = {}", p.x));
                seen.0 = true;
                continue;
            }
            if line.starts_with("  Top = ") {
                out.push(format!("  Top = {}", p.y));
                seen.1 = true;
                continue;
            }
        }
        out.push(line.to_string());
    }
    let mut t = out.join("\n");
    if text.ends_with('\n') {
        t.push('\n');
    }
    t
}

/// Height of the caption bar [`DesignHost`] draws above the designed form.
pub const DESIGN_CAPTION: i32 = 30;
/// Height of the designed form's main menu bar, drawn under the caption.
pub const MENU_BAR: i32 = 20;
/// Color of anchors to the parent (lines and pins).
pub const ANCHOR_PARENT: Color = Color::Rgb(0, 120, 215);
/// Color of anchors glued to a sibling.
pub const ANCHOR_SIBLING: Color = Color::Rgb(0, 160, 60);
/// The classic color of alignment guide lines (the guides take theirs
/// from [`guides::GuideColors`]).
pub const GUIDE: Color = Color::Rgb(255, 0, 128);
/// Color of the badge on the components an inherited form inherits.
pub const INHERITED: Color = Color::Rgb(140, 70, 200);
/// The outline of a component dragged from the palette.
pub const DROP_PREVIEW: Color = Color::Rgb(0, 120, 215);

/// How many pixels inside the form's right and bottom edges still grab them.
const ROOT_EDGE_INSIDE: i32 = 3;
/// Most controls of a multiple selection that get a frame (each mark is a
/// native window on Win32; the dashed group box shows the rest).
const MAX_FRAMED_SELECTION: usize = 100;
/// The undo steps together may hold this much form text (DESIGN-06).
const UNDO_BYTES: usize = 64 << 20;

/// How far past the form's far edges the marks of a form resize may go: the readout pill.
const READOUT_ROOM: i32 = 160;

/// Resize handle positions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandleKind {
    TopLeft,
    Top,
    TopRight,
    Left,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl HandleKind {
    /// Corners first: where handles overlap (a small control) the first one under the mouse wins,
    /// and the corner is the one that was aimed at.
    pub const ALL: [HandleKind; 8] = [
        HandleKind::TopLeft,
        HandleKind::TopRight,
        HandleKind::BottomLeft,
        HandleKind::BottomRight,
        HandleKind::Top,
        HandleKind::Left,
        HandleKind::Right,
        HandleKind::Bottom,
    ];
    /// The handles of the root form: it is resized from its far edges.
    pub const ROOT: [HandleKind; 3] = [
        HandleKind::BottomRight,
        HandleKind::Right,
        HandleKind::Bottom,
    ];
    fn anchor(self, r: Rect) -> Point {
        let cx = i32::midpoint(r.left, r.right);
        let cy = i32::midpoint(r.top, r.bottom);
        match self {
            HandleKind::TopLeft => Point::new(r.left, r.top),
            HandleKind::Top => Point::new(cx, r.top),
            HandleKind::TopRight => Point::new(r.right, r.top),
            HandleKind::Left => Point::new(r.left, cy),
            HandleKind::Right => Point::new(r.right, cy),
            HandleKind::BottomLeft => Point::new(r.left, r.bottom),
            HandleKind::Bottom => Point::new(cx, r.bottom),
            HandleKind::BottomRight => Point::new(r.right, r.bottom),
        }
    }
    fn moves_left(self) -> bool {
        matches!(
            self,
            HandleKind::TopLeft | HandleKind::Left | HandleKind::BottomLeft
        )
    }
    fn moves_right(self) -> bool {
        matches!(
            self,
            HandleKind::TopRight | HandleKind::Right | HandleKind::BottomRight
        )
    }
    fn moves_top(self) -> bool {
        matches!(
            self,
            HandleKind::TopLeft | HandleKind::Top | HandleKind::TopRight
        )
    }
    fn moves_bottom(self) -> bool {
        matches!(
            self,
            HandleKind::BottomLeft | HandleKind::Bottom | HandleKind::BottomRight
        )
    }
    fn cursor(self) -> Cursor {
        match self {
            HandleKind::TopLeft | HandleKind::BottomRight => Cursor::SizeNWSE,
            HandleKind::TopRight | HandleKind::BottomLeft => Cursor::SizeNESW,
            HandleKind::Left | HandleKind::Right => Cursor::SizeWE,
            HandleKind::Top | HandleKind::Bottom => Cursor::SizeNS,
        }
    }
}

/// Alignment and sizing commands (Lazarus' Align and Size dialogs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignCommand {
    Lefts,
    Tops,
    Rights,
    Bottoms,
    HorizontalCenters,
    VerticalCenters,
    SameWidth,
    SameHeight,
    /// Center the selection (as a group) in its parent.
    CenterHorizontallyInWindow,
    CenterVerticallyInWindow,
    /// Equal gaps between the selected controls, the outer ones fixed.
    SpaceEquallyHorizontally,
    SpaceEquallyVertically,
    ShrinkWidthToSmallest,
    GrowWidthToLargest,
    ShrinkHeightToSmallest,
    GrowHeightToLargest,
}

/// A command a component offers in the designer's context menu (Lazarus
/// component editor verbs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verb {
    AddPage,
    DeletePage,
    NextPage,
    PreviousPage,
    NewButton,
    NewSeparator,
    /// Open the Toolbar Editor of a tool bar.
    ToolbarEditor,
    /// Edit a string-list property (`Items`, `Lines`, `Tabs`) in a dialog.
    EditStrings(String),
    /// Run a dialog component to see it.
    TestDialog,
    /// Open the menu designer of a main or popup menu.
    MenuDesigner,
    /// Open the image list editor.
    ImageListEditor,
    /// Open the action list editor.
    ActionListEditor,
    /// Open a dataset's Fields Editor.
    FieldsEditor,
    /// Open a DBGrid's Columns Editor.
    ColumnsEditor,
    /// A data component's editor ([`data_editors`]).
    Data(data_editors::DataVerb),
    /// A verb of the newer components' editors ([`editors2`]).
    Ext(editors2::Verb2),
    /// A verb the component declares itself ([`ccl::component::Component::design_verbs`]),
    /// by its id: a package's "Auto-detect Python...".
    Design(String),
}

/// The image list an `ImageIndex` of `target` picks from: its own
/// `Images`, or that of the menu, tool bar, page control or action list it
/// is in.
pub fn image_list_for(app: &App, target: ComponentId) -> Option<ComponentId> {
    let mut cur = Some(target);
    for _ in 0..64 {
        let c = app.get_dyn(cur?)?;
        if let Some(ccl::reflect::Value::Ref(Some(il))) = c.get_prop("Images")
            && app.get::<ccl::imglist::ImageList>(il).is_some()
        {
            return Some(il);
        }
        cur = match c.downcast_ref::<ccl::menus::MenuItem>() {
            Some(m) => m.parent(),
            None => app
                .control(c.base().id())
                .and_then(|ctl| ctl.ctl().parent())
                .or_else(|| c.parent_component()),
        };
    }
    None
}

/// The verbs of component `id`, with their menu captions.
pub fn component_verbs(app: &App, id: ComponentId) -> Vec<(String, Verb)> {
    let mut out = Vec::new();
    let Some(c) = app.get_dyn(id) else { return out };
    let pc = DesignSurface::ancestor_of::<PageControl>(app, id);
    if let Some(pc) = pc {
        out.push(("Add Page".to_string(), Verb::AddPage));
        if app
            .get::<PageControl>(pc)
            .is_some_and(|p| p.active_page().is_some())
        {
            out.push(("Delete Page".to_string(), Verb::DeletePage));
        }
        out.push(("Next Page".to_string(), Verb::NextPage));
        out.push(("Previous Page".to_string(), Verb::PreviousPage));
    }
    if DesignSurface::ancestor_of::<ToolBar>(app, id).is_some() {
        out.push(("New Button".to_string(), Verb::NewButton));
        out.push(("New Separator".to_string(), Verb::NewSeparator));
        out.push(("Toolbar Editor...".to_string(), Verb::ToolbarEditor));
    }
    for prop in ["Items", "Lines", "Tabs"] {
        if c.prop_info(prop)
            .is_some_and(|p| p.kind == ccl::reflect::PropKind::Strings)
        {
            let caption = if prop == "Items" && items_editor::handles(app, id) {
                "Items Editor...".to_string()
            } else {
                format!("Edit {prop}...")
            };
            out.push((caption, Verb::EditStrings(prop.to_string())));
        }
    }
    if app.get::<ccl::menus::MainMenu>(id).is_some()
        || app.get::<ccl::menus::PopupMenu>(id).is_some()
    {
        out.push(("Menu Designer...".to_string(), Verb::MenuDesigner));
    }
    if app.get::<ccl::imglist::ImageList>(id).is_some() {
        out.push(("ImageList Editor...".to_string(), Verb::ImageListEditor));
    }
    if app.get::<ccl::actnlist::ActionList>(id).is_some() {
        out.push(("Action List Editor...".to_string(), Verb::ActionListEditor));
    }
    if fields_editor::is_data_set(app, id) {
        out.push(("Fields Editor...".to_string(), Verb::FieldsEditor));
    }
    if fields_editor::is_db_grid(app, id) {
        out.push(("Columns Editor...".to_string(), Verb::ColumnsEditor));
    }
    out.extend(
        data_editors::verbs(app, id)
            .into_iter()
            .map(|(c, v)| (c, Verb::Data(v))),
    );
    if c.class_name().ends_with("Dialog") {
        out.push(("Test Dialog".to_string(), Verb::TestDialog));
    }
    out.extend(
        editors2::verbs(app, id)
            .into_iter()
            .map(|(c, v)| (c, Verb::Ext(v))),
    );
    out.extend(
        c.design_verbs()
            .into_iter()
            .map(|(i, caption)| (caption, Verb::Design(i))),
    );
    out
}

#[derive(Clone, Debug)]
enum Drag {
    Move {
        start: Point,
        orig: Vec<(ComponentId, Rect)>,
        moved: bool,
    },
    Resize {
        handle: HandleKind,
        start: Point,
        target: ComponentId,
        orig: Rect,
        changed: bool,
    },
    Rubber {
        start: Point,
        current: Point,
    },
    NonVisual {
        id: ComponentId,
        start: Point,
        orig: Point,
        moved: bool,
    },
    /// Dragging the anchor pin of `side` of `target`.
    Anchor {
        target: ComponentId,
        side: AnchorKind,
        start: Point,
        current: Point,
    },
    /// Placing a palette class: a click gives the default size, a drag
    /// draws the bounds (Delphi, WinForms).
    Place {
        class: String,
        start: Point,
        current: Point,
    },
}

/// What a drag lines up with, made once when it starts (or when a
/// placement moves into another container).
#[derive(Clone, Debug)]
struct SnapState {
    /// The container (`None`: the non-visual components' boxes).
    parent: Option<ComponentId>,
    ctx: guides::SnapContext,
    /// The bounds (root coordinates) of what moves, when the drag started.
    group: Rect,
    /// Its text baseline (offset from the group's top).
    baseline: Option<i32>,
}

/// The `(name, Rust type)` of every named component of the form `root`,
/// in creation order: the fields of the unit's `ccl::form!`.
pub fn form_fields(app: &App, root: ComponentId) -> Vec<(String, String)> {
    app.registry
        .owned_by(root)
        .into_iter()
        .filter_map(|id| {
            let c = app.get_dyn(id)?;
            let ty = codegen::sender_type_for(app, c.class_name());
            let ok = !c.name().is_empty()
                && ty != "dyn Component"
                && c.name().chars().all(|ch| ch.is_alphanumeric() || ch == '_');
            ok.then(|| (c.name().to_string(), ty))
        })
        .collect()
}

/// The `(handler, event, argument type, sender type)` the events of
/// `root` and the components it owns are bound to, each handler once.  The
/// sender is the components' class (`Button`), or `dyn Component` when
/// components of different classes share the handler.
pub fn form_handlers(app: &App, root: ComponentId) -> Vec<(String, String, &'static str, String)> {
    let mut ids = vec![root];
    ids.extend(app.registry.owned_by(root));
    let mut out: Vec<(String, String, &'static str, String)> = Vec::new();
    for id in ids {
        let class = app.get_dyn(id).map(|c| c.class_name()).unwrap_or_default();
        // A user component's events fire from inside it: the sender is the
        // inner component.
        let sender = if ccl::frames::is_user_component(class) {
            "dyn Component".to_string()
        } else {
            codegen::sender_type_for(app, class)
        };
        for r in inspector::rows(app, id, true) {
            // An inherited event's handler is the ancestor's unit's.
            if r.value.is_empty() || inherit::handler_is_inherited(app, id, &r.name, &r.value) {
                continue;
            }
            match out.iter_mut().find(|h| h.0 == r.value) {
                Some(h) if h.3 != sender => h.3 = "dyn Component".to_string(),
                Some(_) => {}
                None => {
                    let args = codegen::event_args_type_for(app, class, &r.name);
                    out.push((r.value.clone(), r.name.clone(), args, sender.clone()));
                }
            }
        }
    }
    out
}

/// The handlers event `event` of `target` (designed under `root`) can be
/// given: those of the form's other events and those in the unit's code
/// (`unit`: its text, assigned or not) that take the same arguments and a
/// sender of the target's class or any (`dyn Component`).  One handler
/// can serve several events, as in Delphi.  Sorted, after an empty entry
/// (no handler).
pub fn handler_candidates(
    app: &App,
    root: ComponentId,
    target: ComponentId,
    event: &str,
    unit: Option<&str>,
) -> Vec<String> {
    handler_candidates_in(
        app,
        root,
        target,
        event,
        unit.map(codegen::unit_handlers).unwrap_or_default(),
    )
}

/// [`handler_candidates`] with the unit's handlers as its language reads
/// them ([`crate::lang::FormUnits::handlers`]).
pub fn handler_candidates_in(
    app: &App,
    root: ComponentId,
    target: ComponentId,
    event: &str,
    unit: Vec<crate::lang::UnitHandler>,
) -> Vec<String> {
    let class = app
        .get_dyn(target)
        .map(|c| c.class_name())
        .unwrap_or_default();
    let want_sender = codegen::sender_type_for(app, class);
    let want_args = codegen::event_args_type_for(app, class, event);
    let fits = |sender: &str, args: &str| {
        (sender == "dyn Component" || codegen::same_type(sender, &want_sender))
            && codegen::same_type(args, want_args)
    };
    let mut v: Vec<String> = Vec::new();
    let push = |v: &mut Vec<String>, m: &str| {
        if !v.iter().any(|x| ccl::event::same_method(x, m)) {
            v.push(m.to_string());
        }
    };
    for (method, _, args, sender) in form_handlers(app, root) {
        if fits(&sender, args) {
            push(&mut v, &method);
        }
    }
    for h in unit {
        if fits(&h.sender, &h.args) {
            push(&mut v, &h.method);
        }
    }
    v.sort_by_key(|m| m.to_ascii_lowercase());
    v.insert(0, String::new());
    v
}

/// The next number of an edit (one sequence for all forms, so a number names one edit for good).
static NEXT_STEP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// What a checkpoint took off the stacks: the redo steps, and the oldest undo step past the
/// limit, with their numbers.
#[derive(Debug, Default)]
struct TakenSteps {
    redo: Vec<String>,
    redo_ids: Vec<u64>,
    evicted: Option<(String, u64)>,
}

/// Designer state for one root form.
#[derive(Debug)]
pub struct Designer {
    pub root: ComponentId,
    pub selection: Vec<ComponentId>,
    /// A tool button dragged along its tool bar: the bar and its buttons'
    /// order before the drag (the drag reorders them as it goes).
    toolbar_drag: Option<(ComponentId, Vec<ComponentId>)>,
    pub grid: Size,
    pub snap_to_grid: bool,
    pub show_grid: bool,
    /// A larger dot at every 5th or 10th grid dot (0: none).
    pub grid_major: u8,
    /// Snap to the edges of sibling controls while moving (guide lines).
    pub use_guides: bool,
    /// Show anchor lines and pins on the selected control.
    pub show_anchors: bool,
    /// Class to create on the next click on the surface (palette selection).
    pub pending_class: Option<String>,
    /// Edit > Lock Controls: controls are neither moved nor resized, by
    /// mouse or keyboard (they can still be selected and edited).
    pub locked: bool,
    /// DESIGN-28: a failed reload could not be rolled back; the form is
    /// incomplete and must not be saved.
    pub broken: bool,
    drag: Option<Drag>,
    /// Spacing, padding, baselines, distances and colors of the guides.
    pub guide_options: guides::GuideOptions,
    /// What the current drag lines up with (made when it starts).
    snap: Option<SnapState>,
    /// The guides of the current drag (or keyboard nudge), in root
    /// coordinates.
    guides: Vec<guides::Guide>,
    /// The position or size readout by the mouse: where (root
    /// coordinates) and what.
    readout: Option<(Point, String)>,
    /// The guides show a keyboard nudge (they go when the key is let go).
    nudge_guides: bool,
    /// The mouse position and keys of the drag (to apply it again when
    /// Alt is pressed or let go).
    last_drag: Option<(Point, ShiftState)>,
    pub undo: Vec<String>,
    pub redo: Vec<String>,
    /// The number of the edit each step of `undo` and `redo` is of (see `sync_steps`).
    undo_ids: Vec<u64>,
    redo_ids: Vec<u64>,
    /// Counts the changes of the form, undone and redone ones too.
    revision: u64,
    /// The renames of a data module's components, for the forms that refer to them.
    pub renames: uses::RenameLog,
    /// What the last checkpoint took off the stacks, put back if its edit fails.
    checkpoint_taken: Option<TakenSteps>,
    /// Whether the last checkpoint pushed a step (it does not when the
    /// state equals the last step already).
    checkpoint_pushed: bool,
    /// The keyboard nudge run in progress (DESIGN-05): resize or move, and
    /// the selection; its first step already recorded the state before it.
    nudge_run: Option<(bool, Vec<ComponentId>)>,
    /// What the file loaded with could not be read and a save would drop.
    pub load_warnings: Vec<String>,
    pub modified: bool,
    /// The `.rfm` text as last saved or loaded (to tell whether undo got
    /// back to it).
    pub saved: Option<String>,
    pub file_name: Option<String>,
    /// Why the last command did nothing (for the status bar).
    pub last_error: Option<String>,
    /// The device the form is previewed on (Preview as); `None`: a desktop window.
    pub device: Option<&'static device::Device>,
    /// The client size the form had before a device was chosen.
    pub desktop_size: Option<(i32, i32)>,
}

impl Designer {
    pub fn new(root: ComponentId) -> Self {
        Designer {
            root,
            selection: vec![root],
            toolbar_drag: None,
            grid: Size::new(8, 8),
            snap_to_grid: true,
            show_grid: true,
            grid_major: 0,
            use_guides: true,
            show_anchors: true,
            pending_class: None,
            locked: false,
            broken: false,
            drag: None,
            guide_options: guides::GuideOptions::default(),
            snap: None,
            guides: Vec::new(),
            readout: None,
            nudge_guides: false,
            last_drag: None,
            undo: Vec::new(),
            redo: Vec::new(),
            undo_ids: Vec::new(),
            redo_ids: Vec::new(),
            renames: Default::default(),
            revision: 0,
            checkpoint_taken: None,
            checkpoint_pushed: false,
            nudge_run: None,
            load_warnings: Vec::new(),
            modified: false,
            saved: None,
            file_name: None,
            last_error: None,
            device: None,
            desktop_size: None,
        }
    }
    pub fn selection(&self) -> &[ComponentId] {
        &self.selection
    }
    /// The primary (first) selected component.
    pub fn selected(&self) -> Option<ComponentId> {
        self.selection.first().copied()
    }
    pub fn is_selected(&self, id: ComponentId) -> bool {
        self.selection.contains(&id)
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    /// Pushes `snap` (the state before an edit) as an undo step; the redo
    /// steps it clears are kept until the next checkpoint for
    /// `abort_checkpoint`.
    fn push_checkpoint(&mut self, snap: String) {
        self.sync_steps();
        // DESIGN-06: a no-op edit does not add a step.
        if self.redo.is_empty() && self.undo.last() == Some(&snap) {
            self.checkpoint_pushed = false;
            self.checkpoint_taken = Some(TakenSteps::default());
            return;
        }
        self.checkpoint_pushed = true;
        self.undo.push(snap);
        self.undo_ids
            .push(NEXT_STEP.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        // Past 100 steps or UNDO_BYTES of text the oldest go (at least one stays).
        let mut evicted = None;
        let mut bytes: usize = self.undo.iter().map(String::len).sum();
        while self.undo.len() > 1 && (self.undo.len() > 100 || bytes > UNDO_BYTES) {
            let e = self.undo.remove(0);
            bytes -= e.len();
            evicted = Some((e, self.undo_ids.remove(0)));
        }
        self.checkpoint_taken = Some(TakenSteps {
            redo: std::mem::take(&mut self.redo),
            redo_ids: std::mem::take(&mut self.redo_ids),
            evicted,
        });
    }
    /// Brings the step numbers in line with the stacks, which commands made of several edits
    /// shorten from the end themselves (0: a step without a number).
    fn sync_steps(&mut self) {
        for (ids, n) in [
            (&mut self.undo_ids, self.undo.len()),
            (&mut self.redo_ids, self.redo.len()),
        ] {
            ids.truncate(n);
            let missing = n - ids.len();
            ids.splice(0..0, std::iter::repeat_n(0, missing));
        }
    }
    /// The form was changed.
    pub fn touch(&mut self) {
        self.modified = true;
        self.revision += 1;
    }
    /// Another value whenever the form may have changed.
    pub fn version(&self) -> (u64, Option<u64>) {
        (self.revision, self.last_step())
    }
    /// The number of the last edit that can be undone (it keeps it when undone and redone).
    pub fn last_step(&self) -> Option<u64> {
        self.undo_ids[..self.undo.len().min(self.undo_ids.len())]
            .last()
            .copied()
    }
    /// Whether edit `step` is in effect (`Some(true)`) or undone (`Some(false)`); `None` when it
    /// can no longer be undone or redone.
    pub fn step_applied(&self, step: u64) -> Option<bool> {
        let has = |ids: &[u64], n: usize| ids[..n.min(ids.len())].contains(&step);
        if has(&self.undo_ids, self.undo.len()) {
            Some(true)
        } else {
            has(&self.redo_ids, self.redo.len()).then_some(false)
        }
    }
    /// Takes back the last checkpoint (its edit failed): the stacks are as
    /// before it.  Returns the state it recorded.
    fn abort_checkpoint(&mut self) -> Option<String> {
        self.sync_steps();
        let snap = if self.checkpoint_pushed {
            self.undo_ids.pop();
            self.undo.pop()
        } else {
            self.undo.last().cloned()
        };
        self.checkpoint_pushed = true;
        if let Some(taken) = self.checkpoint_taken.take() {
            self.redo = taken.redo;
            self.redo_ids = taken.redo_ids;
            if let Some((e, id)) = taken.evicted {
                self.undo.insert(0, e);
                self.undo_ids.insert(0, id);
            }
        }
        snap
    }
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }
    /// The guides of the current drag or nudge, in root coordinates.
    pub fn guides(&self) -> &[guides::Guide] {
        &self.guides
    }
    /// The position or size readout shown by the mouse while dragging.
    pub fn readout(&self) -> Option<&str> {
        self.readout.as_ref().map(|r| r.1.as_str())
    }
    /// Drops the guides, the readout and what the drag lined up with.
    fn clear_guides(&mut self) {
        self.guides.clear();
        self.readout = None;
        self.snap = None;
        self.nudge_guides = false;
    }
    fn snap(&self, v: i32, step: i32) -> i32 {
        if self.snap_to_grid && step > 0 {
            ((v as f64 / step as f64).round() as i32) * step
        } else {
            v
        }
    }
    fn snap_point(&self, p: Point) -> Point {
        Point::new(self.snap(p.x, self.grid.cx), self.snap(p.y, self.grid.cy))
    }
}

/// Bounds of `id` in the design root's client coordinates.
pub fn bounds_in_root(app: &App, root: ComponentId, id: ComponentId) -> Rect {
    let Some(c) = app.control(id) else {
        return Rect::default();
    };
    let mut r = c.ctl().bounds();
    let mut cur = c.ctl().parent();
    while let Some(p) = cur {
        if p == root {
            break;
        }
        let Some(pc) = app.control(p) else { break };
        let o = pc.client_origin();
        let b = pc.ctl().bounds();
        r = r.offset(b.left + o.x, b.top + o.y);
        cur = pc.ctl().parent();
    }
    r
}

/// The client area of `id` in the design root's client coordinates.
/// Whether the design root `root` is a data module (non-visual components
/// only).
pub fn is_data_module(app: &App, root: ComponentId) -> bool {
    app.get::<datamodule::DataModuleDesign>(root).is_some()
}

pub fn client_in_root(app: &App, root: ComponentId, id: ComponentId) -> Rect {
    let Some(c) = app.control(id) else {
        return Rect::default();
    };
    if id == root {
        return c.client_rect();
    }
    let b = bounds_in_root(app, root, id);
    let o = c.client_origin();
    let cr = c.client_rect();
    Rect::bounds(b.left + o.x, b.top + o.y, cr.width(), cr.height())
}

/// Marks a component (and what it owns) as `csDesigning`.
pub fn mark_designing(app: &mut App, root: ComponentId, designing: bool) {
    let mut ids = vec![root];
    ids.extend(app.registry.owned_by(root));
    for id in ids {
        if let Some(c) = app.get_dyn_mut(id) {
            if designing {
                c.base_mut().state.include(ComponentStateFlag::Designing);
            } else {
                c.base_mut().state.exclude(ComponentStateFlag::Designing);
            }
        }
    }
}

/// Size of the box that stands for a non-visual component on the form.
pub const NON_VISUAL_BOX: i32 = 28;

/// The components the form shows as boxes: the non-visual ones that no other component owns (bindings are
/// listed in the Structure view, not drawn).
fn non_visual_ids(app: &App, root: ComponentId) -> Vec<ComponentId> {
    let shown = |c: &dyn Component| {
        c.as_control().is_none()
            && c.parent_component().is_none()
            && !bindings::is_binding_class(c.class_name())
    };
    app.registry
        .owned_by(root)
        .into_iter()
        .filter(|id| app.get_dyn(*id).is_some_and(shown))
        .collect()
}

/// Height of the strip below a form on a cell screen, where its non-visual components are shown (outside the
/// frame, so they never cover a control).
fn non_visual_strip(m: &dyn ccl::graphics::TextMetrics) -> i32 {
    cells(m).map_or(0, |c| 3 * c.cy)
}

/// The boxes of the form `root`'s non-visual components: at their design positions on a pixel screen; on a cell
/// screen (`cell`) named cell boxes side by side in a row below the form's frame.
fn non_visual_boxes(app: &App, root: ComponentId, cell: Option<Size>) -> Vec<(ComponentId, Rect)> {
    let h = app.control(root).map_or(0, |f| f.ctl().height());
    let mut x = 0;
    non_visual_ids(app, root)
        .into_iter()
        .filter_map(|id| {
            let c = app.get_dyn(id)?;
            let r = match cell {
                Some(cs) => {
                    let w = (c.name().chars().count() as i32 + 2) * cs.cx;
                    x += w + cs.cx;
                    Rect::bounds(x - w - cs.cx, h + 2 * cs.cy, w, cs.cy)
                }
                None => {
                    let p = c.base().design_position();
                    Rect::bounds(p.x, p.y, NON_VISUAL_BOX, NON_VISUAL_BOX)
                }
            };
            Some((id, r))
        })
        .collect()
}

/// Gives non-visual components that have no design position (files
/// written without `DesignInfo`) distinct places along the form's bottom
/// edge, so their boxes do not pile up at the origin.
pub fn place_non_visual(app: &mut App, root: ComponentId) {
    let h = app.control(root).map_or(300, |c| c.client_height());
    let ids: Vec<ComponentId> = app
        .registry
        .owned_by(root)
        .into_iter()
        .filter(|id| {
            app.get_dyn(*id).is_some_and(|c| {
                c.as_control().is_none()
                    && c.parent_component().is_none()
                    && !bindings::is_binding_class(c.class_name())
            })
        })
        .collect();
    let mut taken: Vec<Point> = ids
        .iter()
        .filter_map(|id| app.get_dyn(*id).map(|c| c.base().design_position()))
        .filter(|p| *p != Point::default())
        .collect();
    let mut x = 8;
    for id in ids {
        if app
            .get_dyn(id)
            .is_some_and(|c| c.base().design_position() == Point::default())
        {
            let mut p = Point::new(x, (h - NON_VISUAL_BOX - 20).max(8));
            while taken.contains(&p) {
                x += NON_VISUAL_BOX + 24;
                p = Point::new(x, p.y);
            }
            if let Some(c) = app.get_dyn_mut(id) {
                c.base_mut().set_design_position(p);
            }
            taken.push(p);
            x += NON_VISUAL_BOX + 24;
        }
    }
}

/// [`ccl::glyphs::class_glyph`], built once per class (a paint draws one per
/// non-visual component, and the art is rebuilt pixel by pixel otherwise).
fn class_glyph_cached(class: &'static str) -> std::rc::Rc<ccl::graphics::Image> {
    thread_local! {
        static GLYPHS: std::cell::RefCell<std::collections::HashMap<&'static str, std::rc::Rc<ccl::graphics::Image>>> = Default::default();
    }
    GLYPHS.with_borrow_mut(|m| {
        m.entry(class)
            .or_insert_with(|| std::rc::Rc::new(ccl::glyphs::class_glyph(class)))
            .clone()
    })
}

/// The colors of the grid's dots on a form of color `back`: a tint of the
/// form's own ink (so they read on a light, a dark or a custom form), subtle
/// for the plain dots and firmer for the major ones.  High contrast: firm.
fn grid_colors(back: Color) -> (Color, Color) {
    let hc = ccl::styles::tokens::current().high_contrast;
    let (r, g, b) = back.to_rgb_default();
    let back = Color::Rgb(r, g, b);
    let ink = if ccl::styles::luminance(back) >= 128 {
        Color::BLACK
    } else {
        Color::WHITE
    };
    let (a, b) = if hc { (0.65, 0.9) } else { (0.40, 0.68) };
    (
        ccl::graphics::blend_colors(back, ink, a),
        ccl::graphics::blend_colors(back, ink, b),
    )
}

/// The major grid dots: a 2 px dot at every `every`-th grid step.  Drawn
/// one by one (there are a few dozen on a form) over the canvas' own tiled
/// dots, which paint the background between them.
fn major_dots(c: &mut dyn Canvas, area: Rect, step: Size, every: i32, color: Color) {
    let (sx, sy) = (step.cx * every, step.cy * every);
    let vis = c.visible_rect().map_or(area, |v| v.intersect(&area));
    let first = |from: i32, step: i32| {
        if from <= step {
            step
        } else {
            (from + step - 1) / step * step
        }
    };
    let mut y = first(vis.top, sy);
    while y < vis.bottom {
        let mut x = first(vis.left, sx);
        while x < vis.right {
            c.fill_rect(Rect::bounds(x, y, 2, 2), color);
            x += sx;
        }
        y += sy;
    }
}

/// The soft shadow under a designed form's `frame`, on a flat `canvas`:
/// bands of the canvas blended toward the shadow color, fading out over the
/// token's blur (the form elevation).  A few dozen fills, no bitmap, and
/// exact because the canvas under it is one color.
fn paint_form_shadow(
    c: &mut dyn Canvas,
    frame: Rect,
    canvas: Color,
    e: &ccl::styles::tokens::Elevation,
) {
    const BAND: i32 = 2;
    if e.alpha == 0 || e.blur < BAND {
        return;
    }
    let base = frame.offset(0, e.offset_y);
    let alpha_at = |d: i32| {
        let t = 1.0 - f64::from(d + BAND / 2) / f64::from(e.blur);
        f64::from(e.alpha) / 255.0 * t * t
    };
    // The bands lie outside `base`; the rows of it below the frame (the offset) are not covered by the form,
    // so they get the innermost color or they show as a light strip under the form.
    c.fill_rect(
        base,
        ccl::graphics::blend_colors(canvas, e.color, alpha_at(0)),
    );
    for k in 0..e.blur / BAND {
        let d = k * BAND;
        let a = alpha_at(d);
        if a < 0.004 {
            break;
        }
        let color = ccl::graphics::blend_colors(canvas, e.color, a);
        let (inner, outer) = (base.inflate(d, d), base.inflate(d + BAND, d + BAND));
        c.fill_rect(
            Rect::new(outer.left, outer.top, outer.right, inner.top),
            color,
        );
        c.fill_rect(
            Rect::new(outer.left, inner.bottom, outer.right, outer.bottom),
            color,
        );
        c.fill_rect(
            Rect::new(outer.left, inner.top, inner.left, inner.bottom),
            color,
        );
        c.fill_rect(
            Rect::new(inner.right, inner.top, outer.right, inner.bottom),
            color,
        );
    }
}

/// Paints what a form shows while it is designed: the grid and the boxes of
/// its non-visual components.  Called by the form's paint (Delphi's
/// `TCustomForm.PaintGrid`).
pub fn paint_form_designing(app: &App, root: ComponentId, c: &mut dyn Canvas, info: &PaintInfo) {
    // The surface is out of the registry while it handles a call (an edit
    // in progress); paint with the default settings then, and it repaints
    // once it is back.
    let surface = surface_for(app, root).and_then(|h| app.get::<DesignSurface>(h));
    let Some(rc) = app.control(root) else { return };
    let (w, h) = (rc.ctl().width(), rc.ctl().height());
    let coarse = c.character_cell().is_some();
    // (Only without a surface: a paint must not build a designer.)
    let defaults;
    let d = match surface {
        Some(s) => &s.designer,
        None => {
            defaults = Designer::new(root);
            &defaults
        }
    };
    if let (true, Some(cell)) = (d.show_grid, cells(c)) {
        // A dot in each cell (the grid is the cell grid there).
        let (minor, _) = grid_colors(info.color);
        let dot = Font::default();
        for y in (0..h).step_by(cell.cy as usize) {
            for x in (0..w).step_by(cell.cx as usize) {
                c.text_out(Point::new(x, y), "\u{b7}", &dot, minor);
            }
        }
    } else if d.show_grid && !coarse && d.grid.cx > 2 && d.grid.cy > 2 {
        let area = Rect::bounds(0, 0, w, h);
        let (minor, major) = grid_colors(info.color);
        c.dot_grid(area, d.grid, minor, info.color);
        if d.grid_major > 1 {
            major_dots(c, area, d.grid, i32::from(d.grid_major), major);
        }
    }
    let font = Font::default();
    // (A cell screen shows them under the form, where the surface draws them.)
    let boxes = if cells(c).is_some() {
        Vec::new()
    } else {
        app.registry.owned_by(root)
    };
    for id in boxes {
        let Some(comp) = app.get_dyn(id) else {
            continue;
        };
        // Bindings are listed in the Structure view, not drawn.
        if comp.as_control().is_some()
            || comp.parent_component().is_some()
            || bindings::is_binding_class(comp.class_name())
        {
            continue;
        }
        let p = comp.base().design_position();
        let r = Rect::bounds(p.x, p.y, NON_VISUAL_BOX, NON_VISUAL_BOX);
        let selected = d.is_selected(id);
        c.fill_rect(r, Color::BTN_FACE);
        c.frame_rect(
            r,
            if selected {
                Color::HIGHLIGHT
            } else {
                Color::System(SystemColor::BtnShadow)
            },
        );
        if inherit::is_inherited(app, id) {
            c.fill_rect(Rect::bounds(r.left + 2, r.top + 2, 6, 6), INHERITED);
        }
        if coarse {
            let abbrev: String = ccl::component::modern_class_name(comp.class_name())
                .chars()
                .take(2)
                .collect();
            c.text_rect(
                r,
                &abbrev,
                &font,
                Color::BTN_TEXT,
                Alignment::Center,
                TextLayout::Center,
            );
        } else {
            let g = class_glyph_cached(comp.class_name());
            c.draw_image(
                Point::new(
                    r.left + (r.width() - g.width) / 2,
                    r.top + (r.height() - g.height) / 2,
                ),
                &g,
            );
            // The name, centered under the box but kept inside the form.
            let tw = c.text_width(comp.name(), &font);
            let left = (r.left + (r.width() - tw) / 2).clamp(0, (w - tw).max(0));
            c.text_out(
                Point::new(left, r.bottom + 1),
                comp.name(),
                &font,
                Color::BTN_TEXT,
            );
            if selected {
                for (x, y) in [
                    (r.left, r.top),
                    (r.right - 4, r.top),
                    (r.left, r.bottom - 4),
                    (r.right - 4, r.bottom - 4),
                ] {
                    c.fill_rect(Rect::bounds(x, y, 4, 4), Color::BLACK);
                }
            }
        }
    }
}

/// What [`paint_cell_chrome`] draws.
#[derive(Clone, Copy)]
struct CellChrome<'a> {
    caption: &'a str,
    has_menu: bool,
    selected: bool,
    cell: Size,
    canvas: Color,
}

/// What a character-cell screen shows around the form `r` (host pixels): a box one cell out with the caption in
/// its top edge, and the menu bar's row (the menus are drawn over it with the other bars).
fn paint_cell_chrome(c: &mut dyn Canvas, r: Rect, chrome: &CellChrome, font: &Font) {
    let CellChrome {
        caption,
        has_menu,
        selected,
        cell,
        canvas,
    } = *chrome;
    let frame = Rect::new(
        r.left - cell.cx,
        r.top - 2 * cell.cy,
        r.right + cell.cx,
        r.bottom + cell.cy,
    );
    // (Bright: a dim frame is lost against the terminal's dark canvas.)
    let tk = ccl::styles::tokens::current();
    let line = if selected {
        ccl::graphics::blend_colors(tk.accent, Color::WHITE, 0.4)
    } else {
        tk.text
    };
    c.frame_rect(frame, line);
    if has_menu {
        c.fill_rect(
            Rect::new(r.left, r.top - cell.cy, r.right, r.top),
            Color::BTN_FACE,
        );
    }
    let title = format!(" {caption} ");
    let width = c.text_width(&title, font).min(frame.width() - 4 * cell.cx);
    let cap = Rect::bounds(frame.left + 2 * cell.cx, frame.top, width, cell.cy);
    c.fill_rect(cap, canvas);
    c.text_rect(
        cap,
        &title,
        font,
        Color::BTN_TEXT,
        Alignment::LeftJustify,
        TextLayout::Center,
    );
}

/// How [`DesignHost`] draws a designed form's title bar: its colors
/// from the form's `TitleBarTheme`, `CaptionColor` and `BorderColor`, and
/// a note naming its `Backdrop` (shown only when the program runs).
struct CaptionChrome {
    bar: Color,
    ink: Color,
    glyph: Color,
    /// `None`: `BorderColor = clNone`.
    border: Option<Color>,
    note: Option<&'static str>,
    pill: Color,
}

fn caption_chrome(app: &App, f: &ccl::forms::FormBase) -> CaptionChrome {
    use ccl::forms::{Backdrop, TitleBarTheme};
    let pick = ccl::styles::pick;
    let dark = match f.title_bar_theme() {
        TitleBarTheme::Default => ccl::styles::is_dark(),
        TitleBarTheme::System => app.dark_mode(),
        TitleBarTheme::Light => false,
        TitleBarTheme::Dark => true,
    };
    let material = f.backdrop() != Backdrop::None && f.backdrop() != Backdrop::Auto;
    let bar = match f.caption_color() {
        Color::System(SystemColor::Default | SystemColor::None) if material => {
            if dark {
                Color::Rgb(32, 36, 44)
            } else {
                Color::Rgb(236, 241, 248)
            }
        }
        Color::System(SystemColor::Default | SystemColor::None) => {
            if dark {
                Color::Rgb(32, 32, 32)
            } else {
                Color::WHITE
            }
        }
        c => c,
    };
    let light_bar = ccl::styles::luminance(bar) >= 128;
    let ink = if light_bar {
        Color::BLACK
    } else {
        Color::WHITE
    };
    let border = match f.border_color() {
        Color::System(SystemColor::None) => None,
        Color::System(SystemColor::Default) => {
            Some(pick(Color::Rgb(160, 160, 160), Color::Rgb(80, 80, 80)))
        }
        c => Some(c),
    };
    let note = match f.backdrop() {
        Backdrop::None => None,
        Backdrop::Auto => Some("Backdrop: auto"),
        Backdrop::Mica => Some("Mica when run"),
        Backdrop::MicaAlt => Some("Mica Alt when run"),
        Backdrop::Acrylic => Some("Acrylic when run"),
    };
    CaptionChrome {
        bar,
        ink,
        glyph: if light_bar {
            Color::Rgb(40, 40, 40)
        } else {
            Color::Rgb(220, 220, 220)
        },
        border,
        note,
        pill: ccl::graphics::blend_colors(
            bar,
            if light_bar {
                Color::BLACK
            } else {
                Color::WHITE
            },
            if light_bar { 0.07 } else { 0.12 },
        ),
    }
}

// ---------------------------------------------------------------------------
// DesignHost
// ---------------------------------------------------------------------------

/// The editor area that holds the designed form: a plain background with
/// window chrome (caption bar, border, title buttons) drawn around the
/// embedded form, so it looks like the window it will become.
///
/// The form's menu bar is live, as in Delphi: a click on a menu selects it
/// and opens its items below it (a [`menu_tree::MenuTree`]: drag them, F2
/// renames, "Type here" adds), a double click renames the menu in place,
/// and "Type here" at the end of the bar adds a menu.
#[derive(Debug)]
pub struct DesignHost {
    pub ctl: ControlBase,
    /// The designer of the form (set when a form is attached).
    pub surface: Option<ComponentId>,
    /// The open drop-down: its tree, its caption editor, the menu shown.
    drop: Option<(ComponentId, ComponentId, ComponentId)>,
    /// The caption editor over the bar, and the menu it renames.
    bar_edit: Option<(ComponentId, ComponentId)>,
    /// The menu last clicked on the bar (a double click renames it).
    clicked: Option<BarSlot>,
    /// A drag begun on a handle that lies outside the form (the corner handle is centered on the
    /// form's corner): the host gets that mouse, not the form's overlay, so it passes it on until
    /// the button goes up.
    forwarding: bool,
}

/// A place on a designed form's menu bar: a menu, or (`item` `None`) the
/// "Type here" slot of `menu`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarSlot {
    pub rect: Rect,
    pub item: Option<ComponentId>,
    pub menu: ComponentId,
}

impl DesignHost {
    fn new_host() -> Self {
        let mut ctl = ControlBase::with_size(400, 300);
        ctl.color = Color::Rgb(243, 243, 243);
        ctl.parent_color = false;
        DesignHost {
            ctl,
            surface: None,
            drop: None,
            bar_edit: None,
            clicked: None,
            forwarding: false,
        }
    }

    /// The handle under the host's mouse at `p` when it lies outside the form's own rectangle: the
    /// surface that owns it, `p` in its coordinates and the handle.  The overlay only gets the mouse
    /// inside the form, but the handles are drawn centered on the form's right and bottom edges, so
    /// most of the corner handle is out there.
    fn handle_outside(&self, app: &App, p: Point) -> Option<(ComponentId, Point, HandleKind)> {
        let sid = self.surface?;
        let b = app.control(sid)?.ctl().bounds();
        let local = Point::new(p.x - b.left, p.y - b.top);
        if (0..b.width()).contains(&local.x) && (0..b.height()).contains(&local.y) {
            return None;
        }
        let s = app.get::<DesignSurface>(sid)?;
        if s.designer.locked {
            return None;
        }
        let (h, _) = s.handle_at(app, local)?;
        Some((sid, local, h))
    }

    /// The slots of the menu bars of the embedded forms (host coordinates).
    pub fn bar_slots(
        &self,
        app: &App,
        m: &dyn ccl::graphics::TextMetrics,
        font: &Font,
    ) -> Vec<BarSlot> {
        let mut out = Vec::new();
        for ch in self.ctl.children() {
            let Some(f) = app.form(*ch) else { continue };
            let Some(menu) = f.form().menu() else {
                continue;
            };
            let r = f.ctl().bounds();
            let (top, bottom) = (r.top - menu_bar_height(m), r.top);
            let mut x = r.left + 6;
            for i in app.menu_items(menu) {
                let Some(mi) = app.get::<ccl::menus::MenuItem>(i).filter(|i| i.visible()) else {
                    continue;
                };
                let w = m.text_width(&mi.plain_caption(), font) + 14;
                out.push(BarSlot {
                    rect: Rect::new(x, top, x + w, bottom),
                    item: Some(i),
                    menu,
                });
                x += w;
            }
            let w = m.text_width("Type here", font) + 14;
            if x + w <= r.right {
                out.push(BarSlot {
                    rect: Rect::new(x, top, x + w, bottom),
                    item: None,
                    menu,
                });
            }
        }
        out
    }

    /// The menu whose items are open below the bar, and the tree showing
    /// them.
    pub fn open_menu_tree(&self) -> Option<(ComponentId, ComponentId)> {
        self.drop.map(|(tree, _, item)| (item, tree))
    }

    /// The caption editor open over the bar, and the menu it renames.
    pub fn bar_editor(&self) -> Option<(ComponentId, ComponentId)> {
        self.bar_edit
    }

    /// Closes the drop-down and the bar's caption editor.
    pub fn close_menu(app: &mut App, host: ComponentId) {
        let (drop, edit) = match app.get_mut::<DesignHost>(host) {
            Some(h) => (h.drop.take(), h.bar_edit.take()),
            None => return,
        };
        if let Some((tree, editor, _)) = drop {
            app.destroy(tree);
            app.destroy(editor);
        }
        if let Some((editor, _)) = edit {
            app.destroy(editor);
        }
        if let Some(h) = app.control_mut(host) {
            h.ctl_mut().invalidate();
        }
    }

    /// Opens the items of the menu `item` below its place on the bar.
    fn open_menu(app: &mut App, host: ComponentId, item: ComponentId, select: Option<ComponentId>) {
        Self::close_menu(app, host);
        let Some(surface) = app.get::<DesignHost>(host).and_then(|h| h.surface) else {
            return;
        };
        let font = app.effective_font(host);
        let Some(slot) = app.get::<DesignHost>(host).and_then(|h| {
            h.bar_slots(app, app.metrics(), &font)
                .into_iter()
                .find(|s| s.item == Some(item))
        }) else {
            return;
        };
        let tree = app
            .create_control::<menu_tree::MenuTree>(Some(host), host)
            .id();
        let editor = app
            .create_control::<ccl::stdctrls::Edit>(Some(host), host)
            .id();
        if let Some(e) = app.get_mut::<ccl::stdctrls::Edit>(editor) {
            e.ctl.set_visible(false);
        }
        if let Some(h) = app.get_mut::<DesignHost>(host) {
            h.drop = Some((tree, editor, item));
        }
        // The tree's size follows its rows.
        let show: menu_tree::ShowItem =
            std::rc::Rc::new(move |app: &mut App, sel: Option<ComponentId>| {
                if !app.exists(tree) || !app.exists(item) {
                    Self::close_menu(app, host);
                    return;
                }
                app.with_taken_as::<menu_tree::MenuTree, _>(tree, |app, t| {
                    t.refresh(app, item, sel);
                    let n = t.rows().len() as i32;
                    let h = (n * t.row_height + 4).min(420);
                    t.ctl.set_bounds(slot.rect.left, slot.rect.bottom, 300, h);
                });
                if let Some(h) = app.control_mut(host) {
                    h.ctl_mut().invalidate();
                }
            });
        let selected: menu_tree::ShowItem =
            std::rc::Rc::new(move |app: &mut App, sel: Option<ComponentId>| {
                if let Some(sel) = sel {
                    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.select_one(app, sel));
                }
            });
        menu_tree::wire(app, tree, editor, surface, show.clone(), selected.clone());
        show(app, select);
        let first = select
            .or_else(|| {
                app.get::<menu_tree::MenuTree>(tree)
                    .and_then(|t| t.selected_item())
            })
            .unwrap_or(item);
        selected(app, Some(first));
        app.set_focus(tree);
        // Esc closes it (a click on the form or elsewhere on the host too).
        if let Some(t) = app.get_mut::<menu_tree::MenuTree>(tree) {
            t.ctl.on_key_down.set(move |app, sender, args| {
                if args.key == Some(VirtualKey::ESCAPE) {
                    args.key = None;
                    app.defer_until_back(sender.base().id(), move |app| {
                        Self::close_menu(app, host)
                    });
                }
            });
        }
    }

    /// The caption editor over the bar's `slot`, for the menu `item`.
    fn rename_on_bar(app: &mut App, host: ComponentId, item: ComponentId, slot: Rect) {
        Self::close_menu(app, host);
        let Some(surface) = app.get::<DesignHost>(host).and_then(|h| h.surface) else {
            return;
        };
        let editor = app
            .create_control::<ccl::stdctrls::Edit>(Some(host), host)
            .id();
        let caption = app
            .get::<ccl::menus::MenuItem>(item)
            .map(|m| m.caption().to_string())
            .unwrap_or_default();
        if let Some(e) = app.get_mut::<ccl::stdctrls::Edit>(editor) {
            e.set_text(caption);
            e.ctl.set_bounds(
                slot.left,
                slot.top - 2,
                slot.width().max(120),
                slot.height() + 4,
            );
        }
        if let Some(h) = app.get_mut::<DesignHost>(host) {
            h.bar_edit = Some((editor, item));
        }
        let end = move |app: &mut App, keep: bool| {
            let Some((e, item)) = app
                .get_mut::<DesignHost>(host)
                .and_then(|h| h.bar_edit.take())
            else {
                return;
            };
            let text = app
                .get::<ccl::stdctrls::Edit>(e)
                .map(|e| e.text().to_string())
                .unwrap_or_default();
            app.destroy(e);
            if keep && app.exists(item) {
                app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
                    let _ = s.set_property(app, item, "Caption", &text);
                    s.select_one(app, item);
                });
            }
            if let Some(h) = app.control_mut(host) {
                h.ctl_mut().invalidate();
            }
        };
        if let Some(e) = app.get_mut::<ccl::stdctrls::Edit>(editor) {
            e.ctl.on_key_down.set(move |app, sender, args| {
                let keep = match args.key {
                    Some(VirtualKey::RETURN) => true,
                    Some(VirtualKey::ESCAPE) => false,
                    _ => return,
                };
                args.key = None;
                app.defer_until_back(sender.base().id(), move |app| end(app, keep));
            });
            e.ctl.on_exit.set(move |app, sender, _| {
                app.defer_until_back(sender.base().id(), move |app| end(app, true));
            });
        }
        app.set_focus(editor);
    }
}

impl Default for DesignHost {
    fn default() -> Self {
        Self::new_host()
    }
}

ccl::impl_component!(DesignHost, class = "DesignHost", control = ctl);

impl Component for DesignHost {}

impl Control for DesignHost {
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        // The area around the form in the IDE's colors; the form's frame
        // in its project's (the host's `StyleName`).
        // (A character-cell canvas has one palette, the terminal theme's, and the form is drawn in it too.)
        let coarse = c.character_cell().is_some();
        let own = ccl::styles::current_palette();
        if !coarse {
            ccl::styles::set_current_palette(ccl::styles::StyleManager::base_palette());
        }
        let panel = ccl::styles::adapt(info.color);
        ccl::styles::set_current_palette(own);
        // The canvas is a touch off the panel (darker in a light theme,
        // lighter in a dark one) so the form lifts off it; plain in high contrast.
        let tk = ccl::styles::tokens::current();
        let canvas = if tk.high_contrast {
            panel
        } else {
            ccl::graphics::blend_colors(
                panel,
                if tk.dark { Color::WHITE } else { Color::BLACK },
                if tk.dark { 0.05 } else { 0.035 },
            )
        };
        c.fill_rect(
            Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
            canvas,
        );
        let pick = ccl::styles::pick;
        for ch in self.ctl.children() {
            let Some(f) = app.form(*ch) else { continue };
            let r = f.ctl().bounds();
            let mut title = f.form().caption().to_string();
            if title.is_empty() {
                // (A data module or a frame has no caption: its name.)
                title = app
                    .get_dyn(*ch)
                    .map_or(String::new(), |c| c.name().to_string());
            }
            if let Some(cell) = cells(c) {
                let selected = surface_for(app, *ch)
                    .and_then(|h| app.get::<DesignSurface>(h))
                    .is_some_and(|s| s.designer.is_selected(*ch));
                let chrome = CellChrome {
                    caption: &title,
                    has_menu: f.form().menu().is_some(),
                    selected,
                    cell,
                    canvas,
                };
                paint_cell_chrome(c, r, &chrome, &info.font);
                continue;
            }
            if coarse {
                let row = c.character_cell().map_or(16, |cc| cc.cy);
                let cap = Rect::new(r.left, r.top - row, r.right, r.top);
                c.text_rect(
                    cap,
                    &format!("[ {title} ]"),
                    &info.font,
                    Color::BTN_TEXT,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
                continue;
            }
            let menu: Vec<String> = f
                .form()
                .menu()
                .map(|m| {
                    app.menu_items(m)
                        .iter()
                        .filter_map(|i| app.get::<ccl::menus::MenuItem>(*i))
                        .filter(|i| i.visible())
                        .map(|i| i.plain_caption())
                        .collect()
                })
                .unwrap_or_default();
            let menu_h = if menu.is_empty() { 0 } else { MENU_BAR };
            let r = Rect::new(r.left, r.top - menu_h, r.right, r.bottom);
            let frame = Rect::new(
                r.left - 1,
                r.top - DESIGN_CAPTION - 1,
                r.right + 1,
                r.bottom + 1,
            );
            // A soft shadow, the border, the caption bar: in the form's own
            // title bar theme, caption and border colors.
            let chrome = caption_chrome(app, f.form());
            if !tk.appearance.reduce_effects {
                paint_form_shadow(c, frame, canvas, &tk.shadows.form);
            }
            let bar = Rect::new(r.left, r.top - DESIGN_CAPTION, r.right, r.top);
            c.fill_rect(bar, chrome.bar);
            if let Some(border) = chrome.border {
                c.frame_rect(frame, border);
            }
            let icon = ccl::glyphs::class_glyph("Form");
            c.draw_image(
                Point::new(
                    r.left + 8,
                    r.top - DESIGN_CAPTION + (DESIGN_CAPTION - 16) / 2,
                ),
                &icon,
            );
            // The backdrop only shows in the running program: a note says
            // which one, at the right end of the bar.
            let mut note_w = 0;
            if let Some(note) = chrome.note {
                let mut small = info.font.clone();
                small.size = (small.size - 1).max(7);
                let tw = c.text_width(note, &small) + 16;
                let right = r.right - 46 * 3 - 8;
                if right - tw > r.left + 120 {
                    let pill = Rect::new(right - tw, bar.top + 7, right, bar.bottom - 7);
                    let mut cv = ccl::graphics::Painter::new(c);
                    cv.brush.color = chrome.pill;
                    cv.pen.color = chrome.pill;
                    cv.round_rect(pill, pill.height(), pill.height());
                    drop(cv);
                    c.text_rect(
                        pill,
                        note,
                        &small,
                        chrome.ink,
                        Alignment::Center,
                        TextLayout::Center,
                    );
                    note_w = tw + 8;
                }
            }
            let tr = Rect::new(
                r.left + 32,
                r.top - DESIGN_CAPTION,
                r.right - 140 - note_w,
                r.top,
            );
            let title = ccl::graphics::fit_text(c, &title, tr.width().max(0), &info.font);
            c.text_rect(
                tr,
                &title,
                &info.font,
                chrome.ink,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            // Minimize, maximize, close.
            let cy = r.top - DESIGN_CAPTION / 2;
            let bx = r.right - 46 * 3;
            if bx > r.left + 40 {
                let k = chrome.glyph;
                c.line(
                    Point::new(bx + 18, cy),
                    Point::new(bx + 27, cy),
                    k,
                    PenStyle::Solid,
                );
                c.frame_rect(Rect::bounds(bx + 46 + 18, cy - 5, 10, 10), k);
                let x0 = bx + 92 + 18;
                c.line(
                    Point::new(x0, cy - 5),
                    Point::new(x0 + 9, cy + 4),
                    k,
                    PenStyle::Solid,
                );
                c.line(
                    Point::new(x0, cy + 4),
                    Point::new(x0 + 9, cy - 5),
                    k,
                    PenStyle::Solid,
                );
            }
            if menu_h > 0 {
                let bar = Rect::new(r.left, r.top, r.right, r.top + menu_h);
                c.fill_rect(bar, pick(Color::WHITE, Color::Rgb(32, 32, 32)));
            }
        }
        // The menus on the bars: the open one highlighted, "Type here" faint.
        let open = self.drop.map(|(_, _, item)| item);
        for slot in self.bar_slots(app, c, &info.font) {
            match slot.item {
                Some(item) => {
                    let Some(m) = app.get::<ccl::menus::MenuItem>(item) else {
                        continue;
                    };
                    if open == Some(item) {
                        c.fill_rect(
                            slot.rect,
                            pick(Color::Rgb(204, 228, 247), Color::Rgb(45, 45, 45)),
                        );
                        c.frame_rect(
                            slot.rect,
                            pick(Color::Rgb(153, 209, 255), Color::Rgb(90, 90, 90)),
                        );
                    }
                    let (text, accel) = ccl::menus::split_accel(m.caption());
                    let ink = pick(Color::BLACK, Color::WHITE);
                    c.text_rect(
                        slot.rect,
                        &text,
                        &info.font,
                        ink,
                        Alignment::Center,
                        TextLayout::Center,
                    );
                    if let Some(at) = accel.filter(|a| *a < text.len()) {
                        let tw = c.text_width(&text, &info.font);
                        let x = slot.rect.left
                            + (slot.rect.width() - tw) / 2
                            + c.text_width(&text[..at], &info.font);
                        let end = at + text[at..].chars().next().map_or(0, char::len_utf8);
                        let y = slot.rect.top
                            + (slot.rect.height() + c.text_height(&info.font)) / 2
                            - 1;
                        c.line(
                            Point::new(x, y),
                            Point::new(x + c.text_width(&text[at..end], &info.font), y),
                            ink,
                            PenStyle::Solid,
                        );
                    }
                }
                None => c.text_rect(
                    slot.rect,
                    "Type here",
                    &info.font,
                    pick(Color::Rgb(170, 170, 170), Color::Rgb(120, 120, 120)),
                    Alignment::Center,
                    TextLayout::Center,
                ),
            }
        }
    }

    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left
            && let Some((sid, local, _)) = self.handle_outside(app, Point::new(args.x, args.y))
        {
            // A handle outside the form: the surface starts the resize.
            let mut a = MouseArgs {
                button: args.button,
                shift: args.shift,
                x: local.x,
                y: local.y,
            };
            app.set_focus(sid);
            app.with_taken_as::<DesignSurface, _>(sid, |app, s| s.mouse_down(app, &mut a));
            self.forwarding = true;
            return;
        }
        let me = self.ctl.base.id();
        let font = app.effective_font(me);
        let p = Point::new(args.x, args.y);
        let slot = self
            .bar_slots(app, app.metrics(), &font)
            .into_iter()
            .find(|s| s.rect.contains(p));
        let open = self.drop.map(|(_, _, item)| item);
        let surface = self.surface;
        self.clicked = slot.filter(|s| s.item.is_some());
        // The drop-down and the editors are children of the host: made
        // once it is back.
        app.defer_until_back(me, move |app| match slot {
            Some(BarSlot {
                item: Some(item), ..
            }) if open == Some(item) => DesignHost::close_menu(app, me),
            Some(BarSlot {
                item: Some(item), ..
            }) => DesignHost::open_menu(app, me, item, None),
            Some(BarSlot {
                item: None,
                menu,
                rect,
            }) => {
                // A new menu, named straight away.
                let Some(surface) = surface else { return };
                let n = app.menu_items(menu).len();
                let item = app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
                    s.insert_menu_item(app, menu, n, false)
                });
                if let Some(item) = item {
                    let _ = rect;
                    let font = app.effective_font(me);
                    let slot = app.get::<DesignHost>(me).and_then(|h| {
                        h.bar_slots(app, app.metrics(), &font)
                            .into_iter()
                            .find(|s| s.item == Some(item))
                    });
                    if let Some(slot) = slot {
                        DesignHost::rename_on_bar(app, me, item, slot.rect);
                    }
                }
            }
            None => DesignHost::close_menu(app, me),
        });
    }

    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        ccl::fire!(self.ctl.on_mouse_move, app, self, args);
        let p = Point::new(args.x, args.y);
        if self.forwarding {
            if let Some(sid) = self.surface {
                let b = app
                    .control(sid)
                    .map(|c| c.ctl().bounds())
                    .unwrap_or_default();
                let mut a = MouseMoveArgs {
                    shift: args.shift,
                    x: p.x - b.left,
                    y: p.y - b.top,
                };
                app.with_taken_as::<DesignSurface, _>(sid, |app, s| s.mouse_move(app, &mut a));
            }
            return;
        }
        // The resize cursor over a handle out here, as over the ones inside the form.
        let cursor = self
            .handle_outside(app, p)
            .map_or(Cursor::Default, |(_, _, h)| h.cursor());
        if self.ctl.cursor() != cursor {
            self.ctl.set_cursor(cursor);
        }
    }

    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_up, app, self, args);
        if !std::mem::take(&mut self.forwarding) {
            return;
        }
        if let Some(sid) = self.surface {
            let b = app
                .control(sid)
                .map(|c| c.ctl().bounds())
                .unwrap_or_default();
            let mut a = MouseArgs {
                button: args.button,
                shift: args.shift,
                x: args.x - b.left,
                y: args.y - b.top,
            };
            app.with_taken_as::<DesignSurface, _>(sid, |app, s| s.mouse_up(app, &mut a));
        }
    }

    fn dbl_click(&mut self, app: &mut App) {
        ccl::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        // The menu under the mouse (its click opened it) is renamed.
        let me = self.ctl.base.id();
        let Some(BarSlot {
            item: Some(item),
            rect,
            ..
        }) = self.clicked
        else {
            return;
        };
        app.defer_until_back(me, move |app| {
            DesignHost::rename_on_bar(app, me, item, rect)
        });
    }
}

ccl::published! { impl DesignHost { @base ctl; } }

// ---------------------------------------------------------------------------
// DesignSurface
// ---------------------------------------------------------------------------

/// The transparent overlay that implements the designer interaction.
pub struct DesignSurface {
    pub ctl: ControlBase,
    pub designer: Designer,
    pub handle_size: i32,
    pub on_selection_change: Event<()>,
    pub on_modified: Event<()>,
    /// Fired after a component was created from the palette.
    pub on_component_created: Event<ComponentId>,
    /// Fired with the reason when a key press asked for what the form does not allow (Del on a component the
    /// ancestor form owns), for the status bar.
    pub on_refused: Event<String>,
    /// Where a class dragged from the palette would land (root client
    /// coordinates), and whether it may go there.
    drop_preview: Option<(Rect, bool)>,
    /// The default size of the class last previewed.
    preview_size: Option<(String, Size)>,
    /// The control under the mouse (not a selected one) while nothing is dragged: outlined.
    hover: Option<ComponentId>,
    /// The form Run > Preview Form made (one at a time).
    preview_form: Option<ComponentId>,
}

impl std::fmt::Debug for DesignSurface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "DesignSurface(root={:?}, selection={:?})",
            self.designer.root, self.designer.selection
        )
    }
}

impl Default for DesignSurface {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(320, 240);
        ctl.tab_stop = true;
        ctl.color = Color::NONE;
        // Transparent: its own color (none), not the host's, or a canvas that paints controls covers the form.
        ctl.parent_color = false;
        DesignSurface {
            ctl,
            designer: Designer::new(ComponentId::placeholder()),
            handle_size: 7,
            on_selection_change: Event::new(),
            on_modified: Event::new(),
            on_component_created: Event::new(),
            on_refused: Event::new(),
            drop_preview: None,
            preview_size: None,
            hover: None,
            preview_form: None,
        }
    }
}

ccl::impl_component!(DesignSurface, class = "DesignSurface", control = ctl);

impl Component for DesignSurface {
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: ccl::component::Operation,
    ) {
        if op == ccl::component::Operation::Remove {
            self.designer.selection.retain(|s| *s != component);
        }
    }
}

ccl::published! {
    impl DesignSurface {
        @base ctl;
        OnSelectionChange: Event (on_selection_change);
        OnModified: Event (on_modified);
    }
}

/// The Alt key (`VK_MENU`): held during a drag, no guides and no grid.
const VK_ALT: VirtualKey = VirtualKey(0x12);

/// The four anchor sides in pin order.
const SIDES: [AnchorKind; 4] = [
    AnchorKind::Left,
    AnchorKind::Top,
    AnchorKind::Right,
    AnchorKind::Bottom,
];

fn side_name(k: AnchorKind) -> &'static str {
    match k {
        AnchorKind::Left => "Left",
        AnchorKind::Top => "Top",
        AnchorKind::Right => "Right",
        AnchorKind::Bottom => "Bottom",
    }
}

/// A dashed hairline as one overlay mark.
fn dashed(out: &mut Vec<OverlayMark>, from: Point, to: Point, color: Color) {
    let r = if from.y == to.y {
        Rect::new(from.x.min(to.x), from.y, from.x.max(to.x), from.y + 1)
    } else {
        Rect::new(from.x, from.y.min(to.y), from.x + 1, from.y.max(to.y))
    };
    if !r.is_empty() {
        out.push(OverlayMark::dashed(r, color));
    }
}

fn frame_marks(out: &mut Vec<OverlayMark>, r: Rect, color: Color) {
    out.push(OverlayMark::fill(
        Rect::new(r.left, r.top, r.right, r.top + 1),
        color,
    ));
    out.push(OverlayMark::fill(
        Rect::new(r.left, r.bottom - 1, r.right, r.bottom),
        color,
    ));
    out.push(OverlayMark::fill(
        Rect::new(r.left, r.top, r.left + 1, r.bottom),
        color,
    ));
    out.push(OverlayMark::fill(
        Rect::new(r.right - 1, r.top, r.right, r.bottom),
        color,
    ));
}

impl DesignSurface {
    /// Attaches the surface to a design root.  The surface is placed over the
    /// root (same parent, same bounds, above it in z-order).
    pub fn attach(app: &mut App, surface: Handle<DesignSurface>, root: ComponentId) {
        ccl::forms::set_design_painter(paint_form_designing);
        // A form may name a Material style (`StyleName = 'Material Light'`): it must be known to paint in it.
        ccl::material::register_styles();
        let (parent, bounds) = match app.control(root) {
            Some(c) => (c.ctl().parent(), c.ctl().bounds()),
            None => return,
        };
        if let Some(s) = app.get_mut::<DesignSurface>(surface) {
            let locked = s.designer.locked;
            s.designer = Designer::new(root);
            s.designer.locked = locked;
        }
        if let Some(p) = parent {
            app.set_parent(surface.id(), None);
            app.set_parent(surface.id(), Some(p));
        }
        if let Some(c) = app.control_mut(surface.id()) {
            c.ctl_mut().set_bounds_rect(bounds);
        }
        // DESIGN-16: roots destroyed since the last attach leave nothing behind.
        inherit::forget_dead_roots(app);
        FORM_POSITIONS.with_borrow_mut(|m| m.retain(|r, _| app.exists(*r)));
        mark_designing(app, root, true);
        app.sync();
        FORM_POSITIONS.with_borrow_mut(|m| m.remove(&root));
        app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.pin_root(app));
    }

    fn root(&self) -> ComponentId {
        self.designer.root
    }

    fn me(&self) -> ComponentId {
        self.ctl.base.id()
    }

    /// Keeps the overlay the same size as the root (call after the root was
    /// resized, e.g. through the inspector).
    pub fn track_root(&mut self, app: &App) {
        if let Some(c) = app.control(self.root()) {
            let mut b = c.ctl().bounds();
            // (A cell screen shows the non-visual components in a strip below the form.)
            b.bottom += non_visual_strip(app.metrics());
            if b != self.ctl.bounds() {
                self.ctl.set_bounds_rect(b);
            }
        }
    }

    /// Repaints the form (grid, non-visual boxes) and the host (chrome).
    fn repaint_design(&self, app: &mut App) {
        let root = self.root();
        let host = self.ctl.parent();
        let invalidate = move |app: &mut App| {
            for id in std::iter::once(root).chain(host) {
                if let Some(c) = app.control_mut(id) {
                    c.ctl_mut().invalidate();
                }
            }
        };
        invalidate(app);
        // The form's paint reads this surface (grid, non-visual boxes).  A
        // paint while the surface is out handling a call cannot see it, so
        // paint again once it is back.
        app.defer_until_back(self.ctl.base.id(), invalidate);
        // A drag on a handle outside the form comes through the host's own
        // mouse handlers: the host is out then, and repaints once it is back
        // (else its caption and frame stay at the old size).
        if let Some(h) = host {
            app.defer_until_back(h, move |app| {
                if let Some(c) = app.control_mut(h) {
                    c.ctl_mut().invalidate();
                }
            });
        }
    }

    // ---- selection ------------------------------------------------------

    pub fn select(&mut self, app: &mut App, ids: Vec<ComponentId>) {
        let mut ids: Vec<ComponentId> = ids.into_iter().filter(|i| app.exists(*i)).collect();
        if ids.is_empty() {
            ids.push(self.root());
        }
        if ids != self.designer.selection {
            self.designer.nudge_run = None;
            self.designer.selection = ids;
            self.ctl.invalidate();
            self.repaint_design(app);
            ccl::fire!(self.on_selection_change, app, self, &mut ());
        }
    }
    pub fn select_one(&mut self, app: &mut App, id: ComponentId) {
        self.select(app, vec![id]);
    }
    pub fn select_all(&mut self, app: &mut App) {
        let root = self.root();
        let all: Vec<ComponentId> = app
            .descendants(root)
            .into_iter()
            .filter(|c| *c != self.me() && app.get_dyn(*c).is_some_and(|x| x.owner() == Some(root)))
            .collect();
        self.select(app, all);
    }

    /// The deepest designed control under `p` (root client coordinates),
    /// or the root.  Parts a control owns itself (the edit of a spin edit,
    /// the buttons of a radio group) stand for their owner.
    pub fn hit_control(&self, app: &App, p: Point) -> ComponentId {
        let root = self.root();
        let mut id = match app.control_at_pos(root, p) {
            Some((id, _)) if id != self.me() => id,
            _ => return root,
        };
        while id != root && app.get_dyn(id).is_some_and(|c| c.owner() != Some(root)) {
            match app.control(id).and_then(|c| c.ctl().parent()) {
                Some(parent) => id = parent,
                None => return root,
            }
        }
        id
    }

    /// Outlines the control under `p` (root coordinates) when nothing is
    /// dragged and it is not selected; repaints only when that changes.
    fn update_hover(&mut self, app: &App, p: Point) {
        let root = self.root();
        let h = if self.designer.drag.is_none() && self.drop_preview.is_none() {
            Some(self.hit_control(app, p))
                .filter(|id| *id != root && !self.designer.is_selected(*id))
        } else {
            None
        };
        if h != self.hover {
            self.hover = h;
            self.ctl.invalidate();
        }
    }

    /// Non-visual component whose box contains `p`.
    fn hit_non_visual(&self, app: &App, p: Point) -> Option<ComponentId> {
        let boxes = non_visual_boxes(app, self.root(), cells(app.metrics()));
        boxes
            .into_iter()
            .rev()
            .find_map(|(id, r)| r.contains(p).then_some(id))
    }

    fn handle_at(&self, app: &App, p: Point) -> Option<(HandleKind, ComponentId)> {
        if self.designer.selection.len() != 1 {
            return None;
        }
        let id = self.designer.selection[0];
        let root = self.root();
        let (r, kinds): (Rect, &[HandleKind]) = if id == root {
            let c = app.control(root)?;
            (
                Rect::bounds(0, 0, c.ctl().width(), c.ctl().height()),
                &HandleKind::ROOT,
            )
        } else if app.control(id).is_some() {
            (bounds_in_root(app, root, id), &HandleKind::ALL)
        } else {
            return None;
        };
        let hs = self.handle_size;
        // A cell screen shows the corners only, each as a mark in the cells around it.
        let cell = cells(app.metrics());
        let kinds = if cell.is_some() && id != root {
            &kinds[..4]
        } else {
            kinds
        };
        for h in kinds {
            let a = h.anchor(r);
            let target = match cell {
                Some(c) => Rect::bounds(a.x - c.cx, a.y - c.cy, 2 * c.cx, 2 * c.cy),
                None => Rect::bounds(a.x - hs, a.y - hs, 2 * hs + 1, 2 * hs + 1),
            };
            if target.contains(p) {
                return Some((*h, id));
            }
        }
        // Then the form's whole right and bottom edges: a handle is not a 13 pixel target to aim at.
        // Mostly outside the form, where nothing else is (the host passes that mouse on, see
        // `DesignHost::handle_outside`) and a thin strip inside, which would otherwise take clicks
        // from a status bar or a control aligned to those edges.  A control has its handles only:
        // a strip along its border would take the clicks of its neighbors and of what is inside it.
        if id == root {
            let (out, inside) = (hs, ROOT_EDGE_INSIDE);
            for h in kinds {
                let on = match h {
                    HandleKind::Right => {
                        (r.right - inside..=r.right + out).contains(&p.x)
                            && p.y >= r.top
                            && p.y <= r.bottom
                    }
                    HandleKind::Bottom => {
                        (r.bottom - inside..=r.bottom + out).contains(&p.y)
                            && p.x >= r.left
                            && p.x <= r.right
                    }
                    _ => false,
                };
                if on {
                    return Some((*h, id));
                }
            }
        }
        None
    }

    /// The control whose anchors are shown: the single selected control,
    /// when it is positioned by anchors (not aligned).
    fn anchor_subject(&self, app: &App, grid: bool) -> Option<ComponentId> {
        // (A cell screen draws no pins, so there are none to hit; the Anchors property sets them.)
        if !self.designer.show_anchors || self.designer.selection.len() != 1 || grid {
            return None;
        }
        let id = self.designer.selection[0];
        if id == self.root() {
            return None;
        }
        let c = app.control(id)?;
        matches!(c.ctl().align(), Align::None | Align::Custom).then_some(id)
    }

    /// The pin rectangle of `side` around `r`, kept inside the root.
    fn pin_rect(&self, app: &App, r: Rect, side: AnchorKind) -> Rect {
        let (cx, cy) = (
            i32::midpoint(r.left, r.right),
            i32::midpoint(r.top, r.bottom),
        );
        let center = match side {
            AnchorKind::Left => Point::new(r.left - 13, cy),
            AnchorKind::Right => Point::new(r.right + 12, cy),
            AnchorKind::Top => Point::new(cx, r.top - 13),
            AnchorKind::Bottom => Point::new(cx, r.bottom + 12),
        };
        let (w, h) = app.control(self.root()).map_or((i32::MAX, i32::MAX), |c| {
            (c.ctl().width(), c.ctl().height())
        });
        let x = (center.x - 4).clamp(0, (w - 9).max(0));
        let y = (center.y - 4).clamp(0, (h - 9).max(0));
        Rect::bounds(x, y, 9, 9)
    }

    fn pin_at(&self, app: &App, p: Point) -> Option<(ComponentId, AnchorKind)> {
        let id = self.anchor_subject(app, cells(app.metrics()).is_some())?;
        let r = bounds_in_root(app, self.root(), id);
        SIDES
            .iter()
            .find(|k| self.pin_rect(app, r, **k).inflate(2, 2).contains(p))
            .map(|k| (id, *k))
    }

    /// The overlay marks: selection handles, anchors, rubber band, guides.
    /// `full` adds the decorations a character canvas cannot show.
    fn marks(&self, app: &App, full: bool) -> Vec<OverlayMark> {
        let grid = cells(app.metrics()).is_some();
        self.marks_measured(app, full, None, grid, &|text| guides::label_size(app, text))
    }

    /// [`Self::marks`] with `measure` giving the size of a label: a painting widgetset has no
    /// metrics to lend while it draws (the application's own are in use then), but its canvas has.
    fn marks_measured(
        &self,
        app: &App,
        full: bool,
        on_cells: Option<Size>,
        grid: bool,
        measure: &dyn Fn(&str) -> Size,
    ) -> Vec<OverlayMark> {
        let mut out = Vec::new();
        let root = self.root();
        let hs = self.handle_size;
        let multi = self.designer.selection.len() > 1;
        let dragging = matches!(
            self.designer.drag,
            Some(Drag::Move { .. } | Drag::Resize { .. })
        );
        // Anchors (under the handles).
        // (Not while guides show: their lines would mix.)
        if full
            && !dragging
            && !self.designer.nudge_guides
            && let Some(id) = self.anchor_subject(app, grid)
        {
            self.anchor_marks(app, id, &mut out);
        }
        // Handles.
        let tk = ccl::styles::tokens::current();
        let mut bounds: Option<Rect> = None;
        let mut framed = 0usize;
        for id in &self.designer.selection {
            let (r, kinds): (Rect, &[HandleKind]) = if *id == root {
                if multi || !full {
                    continue;
                }
                let Some(c) = app.control(root) else { continue };
                (
                    Rect::bounds(0, 0, c.ctl().width(), c.ctl().height()),
                    &HandleKind::ROOT,
                )
            } else if app.control(*id).is_some() {
                (bounds_in_root(app, root, *id), &HandleKind::ALL)
            } else {
                continue;
            };
            // Accent selection: a 1 px frame on a control, handles with an accent border and a white (dark
            // themes: dark) fill so they show on any background; in a multiple selection the first is the
            // primary one (accent handles), the others are plain.
            if multi && *id != root {
                bounds = Some(bounds.map_or(r, |b| b.union(&r)));
            }
            let primary = self.designer.selected() == Some(*id);
            let color = if multi && !primary {
                tk.text_muted
            } else {
                tk.accent
            };
            if *id != root && full && (!multi || framed < MAX_FRAMED_SELECTION) {
                frame_marks(&mut out, r, color);
                framed += 1;
            }
            // DESIGN-04: a multiple selection is not resized by handle: the
            // primary control keeps its corners, the others only a frame.
            if multi && *id != root && !primary {
                continue;
            }
            let color = if on_cells.is_some() { tk.text } else { color };
            // (A cell screen has room for the corners only.)
            let kinds = if (multi || on_cells.is_some()) && *id != root {
                &kinds[..4]
            } else {
                kinds
            };
            let inner = if tk.dark { tk.surface } else { Color::WHITE };
            for h in kinds {
                let a = h.anchor(r);
                let hr = Rect::bounds(a.x - hs / 2, a.y - hs / 2, hs, hs);
                out.push(OverlayMark::fill(hr, color));
                if hs > 3 && !multi && on_cells.is_none() {
                    out.push(OverlayMark::fill(
                        hr.inflate(-1, -1),
                        if multi && primary { color } else { inner },
                    ));
                }
            }
        }
        if full
            && !dragging
            && let Some(h) = self
                .hover
                .filter(|h| app.control(*h).is_some() && !self.designer.is_selected(*h))
        {
            frame_marks(&mut out, bounds_in_root(app, root, h), tk.accent);
        }
        // A dashed box around a multiple selection, outside the frames.
        if full
            && multi
            && let Some(b) = bounds.map(|r| r.inflate(6, 6))
        {
            let color = tk.accent;
            dashed(
                &mut out,
                Point::new(b.left, b.top),
                Point::new(b.right, b.top),
                color,
            );
            dashed(
                &mut out,
                Point::new(b.left, b.bottom - 1),
                Point::new(b.right, b.bottom - 1),
                color,
            );
            dashed(
                &mut out,
                Point::new(b.left, b.top),
                Point::new(b.left, b.bottom),
                color,
            );
            dashed(
                &mut out,
                Point::new(b.right - 1, b.top),
                Point::new(b.right - 1, b.bottom),
                color,
            );
        }
        match &self.designer.drag {
            Some(Drag::Rubber { start, current }) => {
                let band = match on_cells {
                    Some(_) => rubber_band(*start, *current, on_cells),
                    None => Rect::new(
                        start.x.min(current.x),
                        start.y.min(current.y),
                        start.x.max(current.x) + 1,
                        start.y.max(current.y) + 1,
                    ),
                };
                frame_marks(
                    &mut out,
                    band,
                    if on_cells.is_some() {
                        tk.accent
                    } else {
                        Color::GRAY
                    },
                );
            }
            _ if self.drop_preview.is_some() => {
                let (r, ok) = self.drop_preview.unwrap();
                let color = if ok {
                    tk.accent
                } else {
                    tk.severity.error.icon
                };
                frame_marks(&mut out, r, color);
                if full {
                    frame_marks(&mut out, r.inflate(-1, -1), color);
                    // The class being dropped, in a small pill over its corner (an
                    // overlay mark is opaque: there is no translucent ghost).
                    if let Some((class, _)) = &self.preview_size {
                        let text = ccl::component::modern_class_name(class);
                        let size = measure(text);
                        let y = if r.top - size.cy - 2 >= 0 {
                            r.top - size.cy - 2
                        } else {
                            r.bottom + 2
                        };
                        out.push(OverlayMark::label(
                            Rect::bounds(r.left, y, size.cx, size.cy),
                            color,
                            text,
                            if ok { tk.on_accent } else { Color::WHITE },
                            guides::LABEL_POINTS,
                        ));
                    }
                }
            }
            Some(Drag::Place { start, current, .. }) if Self::drawn(*start, *current) => {
                let band = self.place_rect(*start, *current);
                frame_marks(
                    &mut out,
                    Rect::new(band.left, band.top, band.right + 1, band.bottom + 1),
                    Color::GRAY,
                );
            }
            Some(Drag::Anchor {
                target,
                side,
                current,
                ..
            }) if full => {
                let r = bounds_in_root(app, root, *target);
                let pin = self.pin_rect(app, r, *side);
                let from = Point::new(
                    i32::midpoint(pin.left, pin.right),
                    i32::midpoint(pin.top, pin.bottom),
                );
                let horizontal = matches!(side, AnchorKind::Left | AnchorKind::Right);
                let corner = if horizontal {
                    Point::new(current.x, from.y)
                } else {
                    Point::new(from.x, current.y)
                };
                dashed(&mut out, from, corner, ANCHOR_SIBLING);
                if let Some((t, _)) = self.anchor_drop_target(app, *target, *current) {
                    let tr = if Some(t) == app.control(*target).and_then(|c| c.ctl().parent()) {
                        client_in_root(app, root, t)
                    } else {
                        bounds_in_root(app, root, t)
                    };
                    frame_marks(&mut out, tr, ANCHOR_SIBLING);
                }
            }
            _ => {}
        }
        if full {
            // A badge on each control the form inherits.
            if inherit::is_inherited_form(root) {
                for id in app.registry.owned_by(root) {
                    if app.control(id).is_some() && inherit::is_inherited(app, id) {
                        let r = bounds_in_root(app, root, id);
                        out.push(OverlayMark::fill(
                            Rect::bounds(r.left + 3, r.top + 3, 7, 7),
                            INHERITED,
                        ));
                    }
                }
            }
            self.device_marks(app, measure, &mut out);
        }
        // The guides and the readout above everything (a cell screen shows them too).
        if full || on_cells.is_some() {
            self.guide_marks(app, measure, &mut out);
        }
        out
    }

    /// The safe-area guides of the device the form is previewed on: dashed lines under its status bar and over its
    /// navigation bar, each with a small label.
    fn device_marks(&self, app: &App, measure: &dyn Fn(&str) -> Size, out: &mut Vec<OverlayMark>) {
        let Some(d) = self.designer.device else {
            return;
        };
        let Some(f) = app.control(self.root()) else {
            return;
        };
        let (w, h) = (f.ctl().width(), f.ctl().height());
        let line = Color::Rgb(0xD9, 0x48, 0x5B);
        let mut guide = |y: i32, text: String| {
            dashed(out, Point::new(0, y), Point::new(w, y), line);
            let t = measure(&text);
            let r = Rect::bounds(
                (w - t.cx - 4).max(0),
                if y < h / 2 { y + 2 } else { y - t.cy - 2 },
                t.cx,
                t.cy,
            );
            out.push(OverlayMark::label(r, line, text, Color::WHITE, 8));
        };
        if d.status > 0 {
            guide(d.status, format!("status bar {} dp", d.status));
        }
        if d.nav > 0 {
            guide(h - d.nav, format!("navigation bar {} dp", d.nav));
        }
    }

    /// The marks that draw the guides and the readout: hairlines (one
    /// device pixel at any DPI) and small labels in the regular UI font.
    fn guide_marks(&self, app: &App, measure: &dyn Fn(&str) -> Size, out: &mut Vec<OverlayMark>) {
        use guides::Guide;
        let d = &self.designer;
        if d.guides.is_empty() && d.readout.is_none() {
            return;
        }
        let mut colors = d.guide_options.colors;
        // The readout (position, size) in the IDE's accent.
        let readout_text = if colors.themed {
            let tk = ccl::styles::tokens::current();
            colors.readout = tk.accent;
            tk.on_accent
        } else {
            colors.text
        };
        let form = app.control(self.root()).map_or(Rect::default(), |c| {
            Rect::bounds(0, 0, c.ctl().width(), c.ctl().height())
        });
        // Inside the visible part of the container the drag is in.
        let clip = d
            .snap
            .as_ref()
            .map_or(form, |s| s.ctx.clip().intersect(&form));
        let line = |out: &mut Vec<OverlayMark>, r: Rect, color: Color, at_end: bool| {
            let r = r.intersect(&clip);
            if !r.is_empty() {
                out.push(OverlayMark::hairline(r, color, at_end));
            }
        };
        let mut labels: Vec<(Point, String, Color, bool, i32)> = Vec::new();
        for g in &d.guides {
            match *g {
                Guide::Line {
                    vertical,
                    pos,
                    a,
                    b,
                    kind,
                    end,
                } => {
                    let r = if vertical {
                        Rect::new(pos, a, pos + 1, b + 1)
                    } else {
                        Rect::new(a, pos, b + 1, pos + 1)
                    };
                    line(out, r, colors.of(kind), end);
                }
                Guide::Measure {
                    horizontal,
                    a,
                    b,
                    at,
                    kind,
                } => {
                    let c = colors.of(kind);
                    if horizontal {
                        line(out, Rect::new(a, at, b, at + 1), c, false);
                        line(out, Rect::new(a, at - 3, a + 1, at + 4), c, false);
                        line(out, Rect::new(b - 1, at - 3, b, at + 4), c, true);
                        labels.push((
                            Point::new(i32::midpoint(a, b), at),
                            (b - a).to_string(),
                            c,
                            true,
                            b - a,
                        ));
                    } else {
                        line(out, Rect::new(at, a, at + 1, b), c, false);
                        line(out, Rect::new(at - 3, a, at + 4, a + 1), c, false);
                        line(out, Rect::new(at - 3, b - 1, at + 4, b), c, true);
                        labels.push((
                            Point::new(at, i32::midpoint(a, b)),
                            (b - a).to_string(),
                            c,
                            false,
                            b - a,
                        ));
                    }
                }
                Guide::Size { rect, horizontal } => {
                    let c = colors.size;
                    if horizontal {
                        let y = rect.bottom + 3;
                        line(out, Rect::new(rect.left, y, rect.right, y + 1), c, false);
                        line(
                            out,
                            Rect::new(rect.left, y - 2, rect.left + 1, y + 3),
                            c,
                            false,
                        );
                        line(
                            out,
                            Rect::new(rect.right - 1, y - 2, rect.right, y + 3),
                            c,
                            true,
                        );
                    } else {
                        let x = rect.right + 3;
                        line(out, Rect::new(x, rect.top, x + 1, rect.bottom), c, false);
                        line(
                            out,
                            Rect::new(x - 2, rect.top, x + 3, rect.top + 1),
                            c,
                            false,
                        );
                        line(
                            out,
                            Rect::new(x - 2, rect.bottom - 1, x + 3, rect.bottom),
                            c,
                            true,
                        );
                    }
                }
            }
        }
        // The numbers on the lines, kept inside the container.
        let pill = |out: &mut Vec<OverlayMark>,
                    at: Point,
                    text: &str,
                    size: Size,
                    back: Color,
                    ink: Color,
                    bounds: Rect| {
            let x =
                at.x.clamp(bounds.left, (bounds.right - size.cx).max(bounds.left));
            let y =
                at.y.clamp(bounds.top, (bounds.bottom - size.cy).max(bounds.top));
            out.push(OverlayMark::label(
                Rect::bounds(x, y, size.cx, size.cy),
                back,
                text,
                ink,
                guides::LABEL_POINTS,
            ));
        };
        for (center, text, c, horizontal, len) in &labels {
            let size = measure(text);
            let (w, h) = (size.cx, size.cy);
            // On the line when it is long enough; beside a short one (above
            // a gap across, right of a gap down), not over the controls.
            let at = match (*horizontal, *len < w + 6, *len < h + 6) {
                (true, true, _) => Point::new(center.x - w / 2, center.y - h - 4),
                (false, _, true) => Point::new(center.x + 5, center.y - h / 2),
                _ => Point::new(center.x - w / 2, center.y - h / 2),
            };
            pill(out, at, text, size, *c, colors.text, clip);
        }
        if let Some((at, text)) = &d.readout {
            pill(
                out,
                *at,
                text,
                measure(text),
                colors.readout,
                readout_text,
                form,
            );
        }
    }

    fn anchor_marks(&self, app: &App, id: ComponentId, out: &mut Vec<OverlayMark>) {
        let root = self.root();
        let Some(c) = app.control(id) else { return };
        let Some(parent) = c.ctl().parent() else {
            return;
        };
        let r = bounds_in_root(app, root, id);
        let pr = client_in_root(app, root, parent);
        let anchors = c.ctl().anchors();
        let (cx, cy) = (
            i32::midpoint(r.left, r.right),
            i32::midpoint(r.top, r.bottom),
        );
        for k in SIDES {
            let anchored = anchors.contains(k);
            let side = c.ctl().anchor_side(k);
            let sibling = side.control.filter(|t| *t != parent && app.exists(*t));
            let color = if sibling.is_some() {
                ANCHOR_SIBLING
            } else {
                ANCHOR_PARENT
            };
            if anchored {
                match sibling {
                    None => {
                        let (a, b) = match k {
                            AnchorKind::Left => (Point::new(pr.left, cy), Point::new(r.left, cy)),
                            AnchorKind::Right => {
                                (Point::new(r.right, cy), Point::new(pr.right, cy))
                            }
                            AnchorKind::Top => (Point::new(cx, pr.top), Point::new(cx, r.top)),
                            AnchorKind::Bottom => {
                                (Point::new(cx, r.bottom), Point::new(cx, pr.bottom))
                            }
                        };
                        dashed(out, a, b, color);
                    }
                    Some(t) => {
                        let tr = bounds_in_root(app, root, t);
                        let horizontal = matches!(k, AnchorKind::Left | AnchorKind::Right);
                        if horizontal {
                            let x = match side.side {
                                AnchorSideReference::Top => tr.left,
                                AnchorSideReference::Bottom => tr.right,
                                AnchorSideReference::Center => i32::midpoint(tr.left, tr.right),
                            };
                            let edge = if k == AnchorKind::Left {
                                r.left
                            } else {
                                r.right
                            };
                            dashed(out, Point::new(x, cy), Point::new(edge, cy), color);
                            out.push(OverlayMark::fill(
                                Rect::new(x, tr.top.min(cy), x + 1, tr.bottom.max(cy + 1)),
                                color,
                            ));
                        } else {
                            let y = match side.side {
                                AnchorSideReference::Top => tr.top,
                                AnchorSideReference::Bottom => tr.bottom,
                                AnchorSideReference::Center => i32::midpoint(tr.top, tr.bottom),
                            };
                            let edge = if k == AnchorKind::Top {
                                r.top
                            } else {
                                r.bottom
                            };
                            dashed(out, Point::new(cx, y), Point::new(cx, edge), color);
                            out.push(OverlayMark::fill(
                                Rect::new(tr.left.min(cx), y, tr.right.max(cx + 1), y + 1),
                                color,
                            ));
                        }
                    }
                }
            }
            let pin = self.pin_rect(app, r, k);
            if anchored {
                out.push(OverlayMark::fill(pin, color));
            } else {
                out.push(OverlayMark::fill(pin, Color::GRAY));
                out.push(OverlayMark::fill(pin.inflate(-1, -1), Color::WHITE));
            }
        }
    }

    /// Where an anchor pin dragged from `subject` to `p` would glue: the
    /// parent (plain anchor) or a sibling, with the side reference nearest
    /// to `p`.
    fn anchor_drop_target(
        &self,
        app: &App,
        subject: ComponentId,
        p: Point,
    ) -> Option<(ComponentId, AnchorSideReference)> {
        let root = self.root();
        let parent = app.control(subject)?.ctl().parent()?;
        let mut hit = self.hit_control(app, p);
        // Climb to a sibling of the subject (or the parent itself).
        loop {
            if hit == subject {
                return None;
            }
            let hp = app.control(hit).and_then(|c| c.ctl().parent());
            if hit == parent || hp == Some(parent) {
                break;
            }
            {
                let x = hp?;
                hit = x;
            }
        }
        let _ = root;
        Some((hit, AnchorSideReference::Top))
    }

    // ---- undo -----------------------------------------------------------

    /// The root as `.rfm` text (with its own `Left` and `Top`, not where
    /// the designer draws it).
    pub fn snapshot(&self, app: &App) -> String {
        let text = ccl::rfm::write_designed(app, self.root());
        match form_position(self.root()) {
            Some(p) => with_form_position(&text, p),
            None => text,
        }
    }

    /// Notes where the root says it goes (`Left`, `Top`: a load, an undo,
    /// an edit) and draws it at the top left of its host again.
    pub fn pin_root(&mut self, app: &mut App) {
        let root = self.root();
        let Some(b) = app.control(root).map(|c| c.ctl().bounds()) else {
            return;
        };
        let o = design_origin(app.metrics());
        if b.left == o.x && b.top == o.y && form_position(root).is_some() {
            return;
        }
        FORM_POSITIONS.with_borrow_mut(|m| {
            m.entry(root).or_insert(Point::new(b.left, b.top));
        });
        // On a character-cell screen the grid is the cell grid (unless the user chose another).
        if let Some(cell) = cells(app.metrics())
            && self.designer.grid == Size::new(8, 8)
        {
            self.designer.grid = cell;
        }
        if let Some(c) = app.control_mut(root) {
            c.ctl_mut().set_position(o.x, o.y);
        }
        app.sync();
        self.track_root(app);
    }

    /// Records the current state for undo.
    pub fn checkpoint(&mut self, app: &mut App) {
        self.designer.nudge_run = None;
        let snap = self.snapshot(app);
        self.designer.push_checkpoint(snap);
    }

    /// Forgets the last checkpoint (the change it was for did not happen):
    /// the redo steps it cleared come back.  Returns the state it recorded.
    pub fn drop_checkpoint(&mut self) -> Option<String> {
        self.designer.abort_checkpoint()
    }

    fn set_modified(&mut self, app: &mut App) {
        self.designer.touch();
        ccl::fire!(self.on_modified, app, self, &mut ());
    }

    /// Replaces the designed tree with `.rfm` text (the whole root is
    /// rebuilt; the selection is restored by name).  If the text does not
    /// load, the previous tree is put back, so a bad file never leaves the
    /// designer with a half-built form.
    pub fn restore(
        &mut self,
        app: &mut App,
        text: &str,
    ) -> Result<ccl::rfm::LoadReport, ccl::rfm::RfmError> {
        let before = self.snapshot(app);
        match self.rebuild(app, text) {
            Ok(r) => Ok(r),
            Err(e) => {
                if let Err(e2) = self.rebuild(app, &before) {
                    // DESIGN-28: do not let a Save write the broken form over the file.
                    self.designer.last_error = Some(format!(
                        "The form could not be restored ({e2}); do not save it. Close it without saving and open it again."
                    ));
                    self.designer.broken = true;
                }
                Err(e)
            }
        }
    }

    fn rebuild(
        &mut self,
        app: &mut App,
        text: &str,
    ) -> Result<ccl::rfm::LoadReport, ccl::rfm::RfmError> {
        let root = self.root();
        self.designer.nudge_run = None;
        let names: Vec<String> = self
            .designer
            .selection
            .iter()
            .filter_map(|s| app.get_dyn(*s).map(|c| c.name().to_string()))
            .collect();
        for id in app.registry.owned_by(root) {
            app.destroy(id);
        }
        // Reset the root's own properties to defaults before loading.
        if let Some(class) = app.get_dyn(root).map(|c| c.class_name())
            && let Some(default) = app.classes.construct(class)
        {
            let props: Vec<(String, Value)> = default
                .prop_list()
                .into_iter()
                .filter(|p| {
                    p.stored
                        && p.kind != ccl::reflect::PropKind::Event
                        && !matches!(p.name, "Name" | "Left" | "Top" | "Visible")
                })
                .filter_map(|p| default.get_prop(p.name).map(|v| (p.name.to_string(), v)))
                .collect();
            if let Some(c) = app.get_dyn_mut(root) {
                // Only what differs: setting a property can change
                // another (ShowHint clears ParentShowHint).
                for (n, v) in props {
                    if c.get_prop(&n).as_ref() != Some(&v) {
                        let _ = c.set_prop(&n, v);
                    }
                }
            }
        }
        let report = ccl::rfm::load_into(app, root, text)?;
        // The form's name is the one in the text (`object MainForm: Form`),
        // not the one it had before.
        let root_name = text
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .and_then(|l| l.split_once(' '))
            .and_then(|(_, rest)| rest.split(':').next())
            .map(str::trim);
        if let (Some(n), Some(c)) = (
            root_name
                .filter(|n| !n.is_empty() && n.chars().all(|ch| ch.is_alphanumeric() || ch == '_')),
            app.get_dyn_mut(root),
        ) {
            c.base_mut().name = n.to_string();
        }
        mark_designing(app, root, true);
        place_non_visual(app, root);
        FORM_POSITIONS.with_borrow_mut(|m| m.remove(&root));
        self.pin_root(app);
        let sel: Vec<ComponentId> = names
            .iter()
            .filter_map(|n| {
                app.find_component(root, n)
                    .or_else(|| app.get_dyn(root).filter(|c| c.name() == n).map(|_| root))
            })
            .collect();
        self.designer.selection = if sel.is_empty() { vec![root] } else { sel };
        self.track_root(app);
        self.ctl.invalidate();
        self.repaint_design(app);
        app.sync();
        ccl::fire!(self.on_selection_change, app, self, &mut ());
        Ok(report)
    }

    pub fn undo(&mut self, app: &mut App) -> bool {
        if self.refuse_in_drag() {
            return false;
        }
        self.designer.nudge_run = None;
        self.designer.sync_steps();
        let Some(text) = self.designer.undo.pop() else {
            return false;
        };
        self.designer.checkpoint_taken = None;
        let current = self.snapshot(app);
        if self.restore(app, &text).is_err() {
            self.designer.undo.push(text);
            return false;
        }
        self.designer.redo.push(current);
        let step = self.designer.undo_ids.pop().unwrap_or_default();
        self.designer.redo_ids.push(step);
        self.designer.renames.undo(step);
        self.update_modified(app, &text);
        true
    }

    pub fn redo(&mut self, app: &mut App) -> bool {
        if self.refuse_in_drag() {
            return false;
        }
        self.designer.nudge_run = None;
        self.designer.sync_steps();
        let Some(text) = self.designer.redo.pop() else {
            return false;
        };
        self.designer.checkpoint_taken = None;
        let current = self.snapshot(app);
        if self.restore(app, &text).is_err() {
            self.designer.redo.push(text);
            return false;
        }
        self.designer.undo.push(current);
        let step = self.designer.redo_ids.pop().unwrap_or_default();
        self.designer.undo_ids.push(step);
        self.designer.renames.redo(step);
        self.update_modified(app, &text);
        true
    }

    /// After undo/redo: modified unless the form is back to what was last
    /// saved or loaded.
    fn update_modified(&mut self, app: &mut App, restored: &str) {
        let clean = self.designer.saved.as_deref() == Some(restored);
        self.designer.touch();
        self.designer.modified = !clean;
        ccl::fire!(self.on_modified, app, self, &mut ());
    }

    // ---- editing commands -----------------------------------------------

    /// Controls in the selection other than the root.
    fn selected_controls(&self, app: &App) -> Vec<ComponentId> {
        self.designer
            .selection
            .iter()
            .copied()
            .filter(|id| *id != self.root() && app.control(*id).is_some())
            .collect()
    }

    /// Moves the selected controls by `(dx, dy)`.
    pub fn move_selection(&mut self, app: &mut App, dx: i32, dy: i32) {
        self.move_selection_run(app, dx, dy, false);
    }

    /// `move_selection`; `from_key`: a keyboard nudge, whose repeats make
    /// one undo step (DESIGN-05).
    fn move_selection_run(&mut self, app: &mut App, dx: i32, dy: i32, from_key: bool) {
        if self.refuse_in_drag() || self.refuse_locked() {
            return;
        }
        let ids = self.selected_controls(app);
        let nvs: Vec<ComponentId> = self
            .designer
            .selection
            .iter()
            .copied()
            .filter(|id| *id != self.root() && app.control(*id).is_none())
            .collect();
        if (ids.is_empty() && nvs.is_empty()) || (dx == 0 && dy == 0) {
            return;
        }
        self.nudge_checkpoint(app, false, from_key);
        for id in ids {
            if let Some(c) = app.control_mut(id) {
                let b = c.ctl().bounds();
                c.ctl_mut().set_position(b.left + dx, b.top + dy);
            }
        }
        for id in nvs {
            if let Some(c) = app.get_dyn_mut(id) {
                let p = c.base().design_position();
                c.base_mut()
                    .set_design_position(Point::new((p.x + dx).max(0), (p.y + dy).max(0)));
            }
        }
        self.after_change(app);
    }

    /// Grows the selected controls by `(dw, dh)`.
    pub fn resize_selection(&mut self, app: &mut App, dw: i32, dh: i32) {
        self.resize_selection_run(app, dw, dh, false);
    }

    fn resize_selection_run(&mut self, app: &mut App, dw: i32, dh: i32, from_key: bool) {
        if self.refuse_in_drag() || self.refuse_locked() {
            return;
        }
        let ids = self.selected_controls(app);
        if ids.is_empty() || (dw == 0 && dh == 0) {
            return;
        }
        self.nudge_checkpoint(app, true, from_key);
        for id in ids {
            if let Some(c) = app.control_mut(id) {
                let b = c.ctl().bounds();
                c.ctl_mut()
                    .set_size((b.width() + dw).max(1), (b.height() + dh).max(1));
            }
        }
        self.after_change(app);
    }

    /// The checkpoint of a nudge: the repeats of a held key (same kind, same
    /// selection) share the first one's step.
    fn nudge_checkpoint(&mut self, app: &mut App, resize: bool, from_key: bool) {
        let run = (resize, self.designer.selection.clone());
        if from_key && self.designer.nudge_run.as_ref() == Some(&run) {
            return;
        }
        self.checkpoint(app);
        if from_key {
            self.designer.nudge_run = Some(run);
        }
    }

    /// Sets the bounds of one control.
    pub fn set_control_bounds(&mut self, app: &mut App, id: ComponentId, r: Rect) {
        self.checkpoint(app);
        if let Some(c) = app.control_mut(id) {
            c.ctl_mut().set_bounds_rect(r);
        }
        self.after_change(app);
    }

    pub fn after_change(&mut self, app: &mut App) {
        app.sync();
        self.track_root(app);
        self.ctl.invalidate();
        self.repaint_design(app);
        self.set_modified(app);
        app.sync();
    }

    /// A unique name for a new component of `class` (`Button1`, `Button2`…).
    pub fn unique_name(&self, app: &App, class: &str) -> String {
        self.unique_name_except(app, class, &[])
    }

    /// `unique_name`, also avoiding the names in `taken`.
    fn unique_name_except(&self, app: &App, class: &str, taken: &[String]) -> String {
        let mut base = ccl::component::modern_class_name(class).to_string();
        // A form saved in a project of a language whose code names components as values:
        // `button1`, not `Button1` (a form not saved yet keeps the class's name).
        if self
            .designer
            .file_name
            .as_deref()
            .is_some_and(|f| crate::lang::form_units_for(std::path::Path::new(f)).lowercase_names())
        {
            let mut c = base.chars();
            base = c
                .next()
                .map(|f| f.to_lowercase().collect::<String>() + c.as_str())
                .unwrap_or_default();
        }
        let mut n = 1;
        loop {
            let candidate = format!("{base}{n}");
            if (app.find_component(self.root(), &candidate).is_none()
                && !app
                    .get_dyn(self.root())
                    .is_some_and(|c| c.name().eq_ignore_ascii_case(&candidate))
                && !taken.iter().any(|t| t.eq_ignore_ascii_case(&candidate)))
                || n > 100_000
            {
                return candidate;
            }
            n += 1;
        }
    }

    /// The nearest control at or above `id` of type `T`.
    fn ancestor_of<T: Component>(app: &App, mut id: ComponentId) -> Option<ComponentId> {
        loop {
            if app.get::<T>(id).is_some() {
                return Some(id);
            }
            // The designed root is the top: above it is the IDE's own tab strip (its PageControl is
            // not a page control of the form: "Add Page" there made an unclosable "TabSheet1").
            if app
                .get_dyn(id)
                .is_some_and(|c| c.as_form().is_some() || c.class_name() == "Frame")
                || app.get::<datamodule::DataModuleDesign>(id).is_some()
            {
                return None;
            }
            id = app.control(id)?.ctl().parent()?;
        }
    }

    /// Creates a component of `class` at `p` (root client coordinates).  A
    /// control is parented to the deepest container under `p` (a tab sheet
    /// to the page control, a tool button to the tool bar); a non-visual
    /// component is placed at `p` as its design position.
    /// The container a control of `class_lc` created at `p` (snapped, root
    /// client coordinates) goes in; `None` for a non-visual component.
    fn drop_parent(
        &self,
        app: &App,
        class_lc: &str,
        is_control: bool,
        p: Point,
    ) -> Result<Option<ComponentId>, &'static str> {
        if !is_control {
            return Ok(None);
        }
        let root = self.root();
        let hit = self.hit_control(app, p);
        match class_lc {
            "tabsheet" => Self::ancestor_of::<PageControl>(app, hit)
                .map(Some)
                .ok_or("A TabSheet goes on a PageControl."),
            "toolbutton" => Self::ancestor_of::<ToolBar>(app, hit)
                .map(Some)
                .ok_or("A ToolButton goes on a ToolBar."),
            _ => {
                let mut parent = hit;
                while parent != root && !app.control(parent).is_some_and(|c| c.accepts_children()) {
                    parent = app
                        .control(parent)
                        .and_then(|c| c.ctl().parent())
                        .unwrap_or(root);
                }
                Ok(Some(parent))
            }
        }
    }

    /// Shows where `class` would land if dropped at `p` (root client
    /// coordinates): an outline of its default size in the container it
    /// would go in, red where it cannot go.  `None` hides it.
    pub fn set_drop_preview(&mut self, app: &App, target: Option<(&str, Point)>) {
        let had_guides = !self.designer.guides.is_empty() || self.designer.readout.is_some();
        let preview = target.and_then(|(class, raw)| {
            let size = self.default_size(app, class)?;
            let p = self.designer.snap_point(raw);
            let is_control = size.cx > 0 || size.cy > 0;
            if !is_control {
                self.designer.clear_guides();
                return Some((Rect::bounds(p.x, p.y, NON_VISUAL_BOX, NON_VISUAL_BOX), true));
            }
            // Lined up with the container and its controls, as it will land.
            if let Some((r, _)) = self.guided_drop(app, class, raw, false) {
                return Some((r, true));
            }
            self.designer.clear_guides();
            match self.drop_parent(app, &class.to_ascii_lowercase(), true, p) {
                Ok(Some(parent)) => {
                    let pr = client_in_root(app, self.root(), parent);
                    let at = Point::new(p.x.max(pr.left), p.y.max(pr.top));
                    Some((
                        Rect::bounds(at.x, at.y, size.cx.max(1), size.cy.max(1)),
                        true,
                    ))
                }
                _ => Some((
                    Rect::bounds(p.x, p.y, size.cx.max(1), size.cy.max(1)),
                    false,
                )),
            }
        });
        if preview.is_none() {
            self.designer.clear_guides();
        }
        let has_guides = !self.designer.guides.is_empty() || self.designer.readout.is_some();
        if preview != self.drop_preview || had_guides || has_guides {
            self.drop_preview = preview;
            self.ctl.invalidate();
        }
    }

    /// Adds `class` where the guides of its drop preview put it: `p`
    /// (root client coordinates) lined up with its container and the
    /// controls in it, else on the grid (a drop from the palette).
    pub fn add_component_guided(
        &mut self,
        app: &mut App,
        class: &str,
        p: Point,
    ) -> Option<ComponentId> {
        let placed = self.guided_drop(app, class, p, false);
        self.designer.clear_guides();
        self.ctl.invalidate();
        match placed {
            Some((r, parent)) => {
                self.add_component_at(app, class, r.top_left(), false, Some(parent))
            }
            None => self.add_component(app, class, p),
        }
    }

    /// The outline `set_drop_preview` shows, and whether the drop is allowed.
    pub fn drop_preview(&self) -> Option<(Rect, bool)> {
        self.drop_preview
    }

    pub fn add_component(&mut self, app: &mut App, class: &str, p: Point) -> Option<ComponentId> {
        self.add_component_at(app, class, p, true, None)
    }

    /// [`add_component`](Self::add_component) at `p`, on the grid
    /// (`grid`) or exactly, in `parent` when given (a control).
    fn add_component_at(
        &mut self,
        app: &mut App,
        class: &str,
        p: Point,
        grid: bool,
        parent: Option<ComponentId>,
    ) -> Option<ComponentId> {
        let root = self.root();
        self.designer.last_error = None;
        let Some(mut comp) = app.classes.construct(class) else {
            self.designer.last_error = Some(format!("Unknown class {class}."));
            return None;
        };
        let is_control = comp.as_control().is_some();
        if is_control && is_data_module(app, root) {
            self.designer.last_error = Some(format!(
                "{class} is a visual control: a data module holds non-visual components only (data sources, datasets, connections, timers...). Put controls on a form."
            ));
            return None;
        }
        let p = if grid { self.designer.snap_point(p) } else { p };
        // Choose the parent first: some classes only live in one container.
        let class_lc = comp.class_name().to_ascii_lowercase();
        let chosen = match parent
            .filter(|_| is_control && class_lc != "tabsheet" && class_lc != "toolbutton")
        {
            Some(parent) => Ok(Some(parent)),
            None => self.drop_parent(app, &class_lc, is_control, p),
        };
        let parent = match chosen {
            Ok(parent) => parent,
            Err(msg) => {
                self.designer.last_error = Some(msg.to_string());
                return None;
            }
        };
        let name = self.unique_name(app, comp.class_name());
        comp.base_mut().name = name;
        comp.base_mut().state.include(ComponentStateFlag::Designing);
        self.checkpoint(app);
        let id = app.insert_boxed(comp, Some(root));
        if let Some(parent) = parent {
            let pr = client_in_root(app, root, parent);
            let mut local = Point::new(p.x - pr.left, p.y - pr.top);
            // (On a cell screen a container's own offset must not put the control between cells.)
            if let Some(cell) = cells(app.metrics()) {
                local = Point::new(
                    nearest_cell(local.x, cell.cx),
                    nearest_cell(local.y, cell.cy),
                );
            }
            app.set_parent(id, Some(parent));
            if let Some(c) = app.control_mut(id) {
                c.ctl_mut().set_position(local.x.max(0), local.y.max(0));
            }
            // On a cell screen a new control's size is whole cells.
            if let Some(cell) = cells(app.metrics())
                && let Some(c) = app.control_mut(id)
            {
                let (w, h) = (c.ctl().width(), c.ctl().height());
                c.ctl_mut()
                    .set_size(round_cells(w, cell.cx), round_cells(h, cell.cy));
            }
            // Dropped in a grid panel: a ControlCollection item at that cell.
            editors2::gridpanel::placed(app, parent, id, local);
            // Caption defaults to the name, as in the IDE.
            if let Some(c) = app.get_dyn_mut(id)
                && c.has_prop("Caption")
                && c.get_prop("Caption")
                    .is_some_and(|v| v.to_text().is_empty())
            {
                let n = c.name().to_string();
                let _ = c.set_prop("Caption", Value::Str(n));
            }
            match class_lc.as_str() {
                "tabsheet" => {
                    app.with_taken_as::<PageControl, _>(parent, |app, pc| {
                        pc.select_page(app, Some(id));
                    });
                }
                "pagecontrol" => {
                    // A page control starts with one page, ready to drop on.
                    let mut sheet = TabSheet::default();
                    let sname = self.unique_name(app, "TabSheet");
                    sheet.ctl.base.name = sname.clone();
                    sheet.set_caption(sname);
                    sheet.ctl.base.state.include(ComponentStateFlag::Designing);
                    let sid = app.insert_boxed(Box::new(sheet), Some(root));
                    app.set_parent(sid, Some(id));
                    app.with_taken_as::<PageControl, _>(id, |app, pc| {
                        pc.select_page(app, Some(sid));
                    });
                }
                _ => {}
            }
        } else if let Some(c) = app.get_dyn_mut(id) {
            c.base_mut().set_design_position(p);
        }
        self.designer.pending_class = None;
        self.designer.selection = vec![id];
        self.after_change(app);
        ccl::fire!(self.on_component_created, app, self, &mut id.clone());
        ccl::fire!(self.on_selection_change, app, self, &mut ());
        Some(id)
    }

    /// Deletes the selected components (never the root).
    pub fn delete_selection(&mut self, app: &mut App) {
        if self.refuse_in_drag() {
            return;
        }
        let ids: Vec<ComponentId> = self
            .designer
            .selection
            .iter()
            .copied()
            .filter(|i| *i != self.root())
            .collect();
        if ids.is_empty() {
            return;
        }
        // An inherited form keeps what its ancestor has.
        self.designer.last_error = inherit::refuse_delete(app, &ids);
        if self.designer.last_error.is_some() {
            return;
        }
        // Deleting a tab sheet leaves its neighbor page (or the page
        // control) selected, not the form.
        let after = Self::selection_after_page_delete(app, &ids);
        self.checkpoint(app);
        let bound = bindings::bindings_of_targets(app, self.root(), &ids);
        for id in ids.into_iter().chain(bound) {
            if app.exists(id) {
                Self::destroy_with_parented(app, id);
            }
        }
        self.designer.selection = vec![after.unwrap_or_else(|| self.root())];
        self.after_change(app);
        ccl::fire!(self.on_selection_change, app, self, &mut ());
    }

    /// Destroys `id` with the components attached below it through their
    /// parent component (a menu's items, an action list's actions), deepest
    /// first.  Child controls go with `App::destroy` itself (DESIGN-03).
    fn destroy_with_parented(app: &mut App, id: ComponentId) {
        let mut parented = inherit::parented_components(app, id);
        parented.reverse();
        for sub in parented {
            if app.exists(sub) {
                app.destroy(sub);
            }
        }
        if app.exists(id) {
            app.destroy(id);
        }
    }

    /// What to select once the tab sheets among `ids` are gone: the page
    /// after the first deleted one (else the one before), shown; the page
    /// control when no page is left; `None` when no tab sheet is deleted.
    fn selection_after_page_delete(app: &mut App, ids: &[ComponentId]) -> Option<ComponentId> {
        let page = ids
            .iter()
            .copied()
            .find(|i| app.get::<TabSheet>(*i).is_some())?;
        let pc = app
            .control(page)?
            .ctl()
            .parent()
            .filter(|p| app.get::<PageControl>(*p).is_some())?;
        let pages = app.get::<PageControl>(pc)?.pages(app);
        let at = pages.iter().position(|p| *p == page)?;
        let left: Vec<ComponentId> = pages.iter().copied().filter(|p| !ids.contains(p)).collect();
        let next = pages[at + 1..]
            .iter()
            .copied()
            .find(|p| left.contains(p))
            .or_else(|| pages[..at].iter().rev().copied().find(|p| left.contains(p)));
        if let Some(n) = next {
            app.with_taken_as::<PageControl, _>(pc, |app, p| {
                p.select_page(app, Some(n));
            });
        }
        Some(next.unwrap_or(pc))
    }

    pub fn bring_to_front(&mut self, app: &mut App) {
        self.reorder(app, true);
    }
    pub fn send_to_back(&mut self, app: &mut App) {
        self.reorder(app, false);
    }
    fn reorder(&mut self, app: &mut App, front: bool) {
        if self.refuse_in_drag() {
            return;
        }
        let ids = self.selected_controls(app);
        if ids.is_empty() {
            return;
        }
        self.checkpoint(app);
        for id in ids {
            let Some(parent) = app.control(id).and_then(|c| c.ctl().parent()) else {
                continue;
            };
            if let Some(pc) = app.control_mut(parent) {
                let kids = &mut pc.ctl_mut().children;
                kids.retain(|k| *k != id);
                if front {
                    kids.push(id);
                } else {
                    kids.insert(0, id);
                }
                pc.ctl_mut().mark_dirty(Dirty::ZORDER | Dirty::PAINT);
            }
        }
        // Keep the overlay on top of the root.
        let me = self.me();
        if let Some(parent) = self.ctl.parent()
            && let Some(pc) = app.control_mut(parent)
        {
            let kids = &mut pc.ctl_mut().children;
            kids.retain(|k| *k != me);
            kids.push(me);
        }
        self.after_change(app);
    }

    /// The children of `parent` in this order (tool buttons: their order on
    /// the bar).
    fn set_children(app: &mut App, parent: ComponentId, kids: Vec<ComponentId>) {
        if let Some(pc) = app.control_mut(parent) {
            pc.ctl_mut().children = kids;
            pc.ctl_mut()
                .mark_dirty(Dirty::ZORDER | Dirty::LAYOUT | Dirty::PAINT);
        }
        app.sync();
    }

    /// Moves the dragged tool button `id` to the place on `bar` under the
    /// mouse (`p`, root coordinates): the others make room as it passes.
    fn drag_tool_button(
        &mut self,
        app: &mut App,
        bar: ComponentId,
        id: ComponentId,
        p: Point,
        start: Point,
    ) {
        if (p.x - start.x).abs() < 4 && self.designer.toolbar_drag.is_none() {
            return;
        }
        let kids = app
            .control(bar)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default();
        if self.designer.toolbar_drag.is_none() {
            self.designer.toolbar_drag = Some((bar, kids.clone()));
        }
        if let Some(Drag::Move { moved, .. }) = &mut self.designer.drag {
            *moved = true;
        }
        let x = p.x - bounds_in_root(app, self.root(), bar).left;
        // Its place: after every other button whose middle is left of the mouse.
        let others: Vec<ComponentId> = kids.iter().copied().filter(|k| *k != id).collect();
        let at = others
            .iter()
            .filter(|k| {
                app.control(**k)
                    .is_some_and(|c| (c.ctl().bounds().left + c.ctl().bounds().right) / 2 < x)
            })
            .count();
        let mut order = others;
        order.insert(at, id);
        if order != kids {
            Self::set_children(app, bar, order);
            self.ctl.invalidate();
            self.repaint_design(app);
        }
    }

    /// Aligns the selection relative to the primary selected control.
    pub fn align(&mut self, app: &mut App, cmd: AlignCommand) {
        if self.refuse_locked() || self.refuse_in_drag() {
            return;
        }
        let ids = self.selected_controls(app);
        let group_cmd = matches!(
            cmd,
            AlignCommand::CenterHorizontallyInWindow | AlignCommand::CenterVerticallyInWindow
        );
        if ids.is_empty()
            || (ids.len() < 2 && !group_cmd)
            || (ids.len() < 3
                && matches!(
                    cmd,
                    AlignCommand::SpaceEquallyHorizontally | AlignCommand::SpaceEquallyVertically
                ))
        {
            return;
        }
        match cmd {
            AlignCommand::CenterHorizontallyInWindow | AlignCommand::CenterVerticallyInWindow => {
                let Some(parent) = app.control(ids[0]).and_then(|c| c.ctl().parent()) else {
                    return;
                };
                let client = app
                    .control(parent)
                    .map(|c| c.client_rect())
                    .unwrap_or_default();
                let group = ids
                    .iter()
                    .filter_map(|id| app.control(*id).map(|c| c.ctl().bounds()))
                    .reduce(|a, b| a.union(&b))
                    .unwrap_or_default();
                let (dx, dy) = if cmd == AlignCommand::CenterHorizontallyInWindow {
                    ((client.width() - group.width()) / 2 - group.left, 0)
                } else {
                    (0, (client.height() - group.height()) / 2 - group.top)
                };
                self.checkpoint(app);
                for id in &ids {
                    if let Some(c) = app.control_mut(*id) {
                        let b = c.ctl().bounds();
                        c.ctl_mut().set_position(b.left + dx, b.top + dy);
                    }
                }
                self.after_change(app);
                return;
            }
            AlignCommand::SpaceEquallyHorizontally | AlignCommand::SpaceEquallyVertically => {
                let horizontal = cmd == AlignCommand::SpaceEquallyHorizontally;
                let mut v: Vec<(ComponentId, Rect)> = ids
                    .iter()
                    .filter_map(|id| app.control(*id).map(|c| (*id, c.ctl().bounds())))
                    .collect();
                v.sort_by_key(|(_, b)| if horizontal { b.left } else { b.top });
                let (first, last) = (v[0].1, v[v.len() - 1].1);
                let total: i32 = v
                    .iter()
                    .map(|(_, b)| if horizontal { b.width() } else { b.height() })
                    .sum();
                let span = if horizontal {
                    last.right - first.left
                } else {
                    last.bottom - first.top
                };
                let gap = (span - total) as f64 / (v.len() - 1) as f64;
                self.checkpoint(app);
                let mut at = if horizontal { first.left } else { first.top } as f64;
                for (id, b) in &v {
                    if let Some(c) = app.control_mut(*id) {
                        if horizontal {
                            c.ctl_mut().set_position(at.round() as i32, b.top);
                            at += b.width() as f64 + gap;
                        } else {
                            c.ctl_mut().set_position(b.left, at.round() as i32);
                            at += b.height() as f64 + gap;
                        }
                    }
                }
                self.after_change(app);
                return;
            }
            _ => {}
        }
        let sizes: Vec<Rect> = ids
            .iter()
            .filter_map(|id| app.control(*id).map(|c| c.ctl().bounds()))
            .collect();
        let (min_w, max_w) = (
            sizes.iter().map(|b| b.width()).min().unwrap_or(0),
            sizes.iter().map(|b| b.width()).max().unwrap_or(0),
        );
        let (min_h, max_h) = (
            sizes.iter().map(|b| b.height()).min().unwrap_or(0),
            sizes.iter().map(|b| b.height()).max().unwrap_or(0),
        );
        if matches!(
            cmd,
            AlignCommand::ShrinkWidthToSmallest
                | AlignCommand::GrowWidthToLargest
                | AlignCommand::ShrinkHeightToSmallest
                | AlignCommand::GrowHeightToLargest
        ) {
            self.checkpoint(app);
            for id in &ids {
                if let Some(c) = app.control_mut(*id) {
                    let b = c.ctl().bounds();
                    let (w, h) = match cmd {
                        AlignCommand::ShrinkWidthToSmallest => (min_w, b.height()),
                        AlignCommand::GrowWidthToLargest => (max_w, b.height()),
                        AlignCommand::ShrinkHeightToSmallest => (b.width(), min_h),
                        _ => (b.width(), max_h),
                    };
                    c.ctl_mut().set_size(w, h);
                }
            }
            self.after_change(app);
            return;
        }
        let anchor = app.control(ids[0]).unwrap().ctl().bounds();
        self.checkpoint(app);
        for id in ids.iter().skip(1) {
            let Some(c) = app.control_mut(*id) else {
                continue;
            };
            let b = c.ctl().bounds();
            let r = match cmd {
                AlignCommand::Lefts => Rect::bounds(anchor.left, b.top, b.width(), b.height()),
                AlignCommand::Tops => Rect::bounds(b.left, anchor.top, b.width(), b.height()),
                AlignCommand::Rights => {
                    Rect::bounds(anchor.right - b.width(), b.top, b.width(), b.height())
                }
                AlignCommand::Bottoms => {
                    Rect::bounds(b.left, anchor.bottom - b.height(), b.width(), b.height())
                }
                AlignCommand::HorizontalCenters => Rect::bounds(
                    i32::midpoint(anchor.left, anchor.right) - b.width() / 2,
                    b.top,
                    b.width(),
                    b.height(),
                ),
                AlignCommand::VerticalCenters => Rect::bounds(
                    b.left,
                    i32::midpoint(anchor.top, anchor.bottom) - b.height() / 2,
                    b.width(),
                    b.height(),
                ),
                AlignCommand::SameWidth => Rect::bounds(b.left, b.top, anchor.width(), b.height()),
                AlignCommand::SameHeight => Rect::bounds(b.left, b.top, b.width(), anchor.height()),
                _ => b,
            };
            c.ctl_mut().set_bounds_rect(r);
        }
        self.after_change(app);
    }

    /// Sets a property (dotted path allowed) from its text representation,
    /// through the object inspector conversions.
    pub fn set_property(
        &mut self,
        app: &mut App,
        id: ComponentId,
        path: &str,
        text: &str,
    ) -> Result<(), String> {
        self.set_properties(app, id, &[(path.to_string(), text.to_string())])
    }

    /// Sets property `path` of every component in `ids` (multi-selection
    /// editing) as one undo step.
    pub fn set_property_all(
        &mut self,
        app: &mut App,
        ids: &[ComponentId],
        path: &str,
        text: &str,
    ) -> Result<(), String> {
        if ids.len() == 1 {
            return self.set_property(app, ids[0], path, text);
        }
        if path.eq_ignore_ascii_case("Name") && ids.len() > 1 {
            return Err("Select one component to rename it.".into());
        }
        self.checkpoint(app);
        let before = self.designer.undo.last().cloned();
        for (i, id) in ids.iter().enumerate() {
            if let Err(e) = inspector::apply(app, self.root(), *id, path, text) {
                self.drop_checkpoint();
                if i > 0
                    && let Some(t) = before
                {
                    let _ = self.restore(app, &t);
                }
                return Err(e);
            }
            if let Some(c) = app.control_mut(*id) {
                c.ctl_mut().mark_dirty(Dirty::ALL);
            }
        }
        if ids.contains(&self.root()) {
            self.track_root(app);
        }
        self.after_change(app);
        Ok(())
    }

    /// Sets several properties as one undo step.  Nothing changes if one of
    /// them fails.
    pub fn set_properties(
        &mut self,
        app: &mut App,
        id: ComponentId,
        props: &[(String, String)],
    ) -> Result<(), String> {
        if props.iter().any(|(p, t)| {
            p.eq_ignore_ascii_case("Name") && app.get_dyn(id).is_some_and(|c| c.name() != t.trim())
        }) && let Some(e) = inherit::refuse_rename(app, id)
        {
            return Err(e);
        }
        self.checkpoint(app);
        let before = self.designer.undo.last().cloned();
        for (i, (path, text)) in props.iter().enumerate() {
            if let Err(e) = inspector::apply(app, self.root(), id, path, text) {
                self.drop_checkpoint();
                // Roll back the properties already applied (a failed one
                // changes nothing).
                if i > 0
                    && let Some(text) = before
                {
                    let _ = self.restore(app, &text);
                }
                return Err(e);
            }
        }
        if id == self.root() {
            // A new Left or Top is where the program's window goes.
            let edited = |n: &str| props.iter().any(|(p, _)| p.eq_ignore_ascii_case(n));
            if let (Some(old), Some(b)) =
                (form_position(id), app.control(id).map(|c| c.ctl().bounds()))
            {
                let p = Point::new(
                    if edited("Left") { b.left } else { old.x },
                    if edited("Top") { b.top } else { old.y },
                );
                FORM_POSITIONS.with_borrow_mut(|m| m.insert(id, p));
            }
            self.pin_root(app);
        }
        if let Some(c) = app.control_mut(id) {
            c.ctl_mut().mark_dirty(Dirty::ALL);
        }
        self.after_change(app);
        Ok(())
    }

    /// Renames a component (keeps names unique).
    pub fn rename(&mut self, app: &mut App, id: ComponentId, name: &str) -> Result<(), String> {
        if let Some(e) = inherit::refuse_rename(app, id) {
            return Err(e);
        }
        inspector::check_component_name(app, self.root(), id, name)?;
        self.checkpoint(app);
        if let Some(c) = app.get_dyn_mut(id) {
            c.base_mut().set_name(name);
        }
        self.after_change(app);
        Ok(())
    }

    /// Toggles anchor `side` of control `id` (anchored to the parent).
    pub fn toggle_anchor(
        &mut self,
        app: &mut App,
        id: ComponentId,
        side: AnchorKind,
    ) -> Result<(), String> {
        let anchors = app.control(id).ok_or("not a control")?.ctl().anchors();
        let new = if anchors.contains(side) {
            anchors.without(side)
        } else {
            anchors.with(side)
        };
        let set = format!("[{}]", new.idents().join(", "));
        let n = side_name(side);
        self.set_properties(
            app,
            id,
            &[
                ("Anchors".to_string(), set),
                (format!("AnchorSide{n}.Control"), String::new()),
            ],
        )
    }

    /// Glues side `side` of `id` to `reference` of control `target` (a
    /// sibling, or the parent), keeping the control where it is by setting
    /// the matching `BorderSpacing`.
    pub fn glue_anchor(
        &mut self,
        app: &mut App,
        id: ComponentId,
        side: AnchorKind,
        target: ComponentId,
        reference: AnchorSideReference,
    ) -> Result<(), String> {
        let c = app.control(id).ok_or("not a control")?;
        let parent = c.ctl().parent().ok_or("no parent")?;
        let b = c.ctl().bounds();
        let anchors = c.ctl().anchors().with(side);
        let n = side_name(side);
        let set = format!("[{}]", anchors.idents().join(", "));
        if target == parent {
            return self.set_properties(
                app,
                id,
                &[
                    ("Anchors".to_string(), set),
                    (format!("AnchorSide{n}.Control"), String::new()),
                ],
            );
        }
        // Refuse a circle (A glued to B glued back to A), as Lazarus does.
        let horizontal = matches!(side, AnchorKind::Left | AnchorKind::Right);
        let axis: [AnchorKind; 2] = if horizontal {
            [AnchorKind::Left, AnchorKind::Right]
        } else {
            [AnchorKind::Top, AnchorKind::Bottom]
        };
        let mut todo = vec![target];
        let mut seen = Vec::new();
        while let Some(t) = todo.pop() {
            if t == id {
                return Err("This would create a circular anchor dependency.".into());
            }
            if seen.contains(&t) {
                continue;
            }
            seen.push(t);
            if let Some(tc) = app.control(t) {
                for k in axis {
                    if tc.ctl().anchors().contains(k)
                        && let Some(next) = tc.ctl().anchor_side(k).control.filter(|n| *n != parent)
                    {
                        todo.push(next);
                    }
                }
            }
        }
        let tr = app.control(target).ok_or("no such control")?.ctl().bounds();
        let tname = app
            .get_dyn(target)
            .map(|t| t.name().to_string())
            .unwrap_or_default();
        let edge = |r: Rect, horizontal: bool| match (reference, horizontal) {
            (AnchorSideReference::Top, true) => r.left,
            (AnchorSideReference::Bottom, true) => r.right,
            (AnchorSideReference::Center, true) => i32::midpoint(r.left, r.right),
            (AnchorSideReference::Top, false) => r.top,
            (AnchorSideReference::Bottom, false) => r.bottom,
            (AnchorSideReference::Center, false) => i32::midpoint(r.top, r.bottom),
        };
        let spacing = match side {
            AnchorKind::Left => b.left - edge(tr, true),
            AnchorKind::Right => edge(tr, true) - b.right,
            AnchorKind::Top => b.top - edge(tr, false),
            AnchorKind::Bottom => edge(tr, false) - b.bottom,
        };
        let mut props = vec![
            ("Anchors".to_string(), set),
            (format!("AnchorSide{n}.Control"), tname),
            (format!("AnchorSide{n}.Side"), reference.ident().to_string()),
        ];
        if reference != AnchorSideReference::Center {
            props.push((format!("BorderSpacing.{n}"), spacing.max(0).to_string()));
        }
        self.set_properties(app, id, &props)
    }

    /// The selected components as `.rfm` text (for the clipboard).
    /// Components inside another selected component come with it.
    pub fn copy_selection(&self, app: &App) -> Option<String> {
        let root = self.root();
        let sel: Vec<ComponentId> = self
            .designer
            .selection
            .iter()
            .copied()
            .filter(|i| *i != root)
            .collect();
        let top: Vec<ComponentId> = sel
            .iter()
            .copied()
            .filter(|id| {
                // The parent control, or (menu items, actions) the parent component.
                let parent_of = |x: ComponentId| {
                    app.control(x)
                        .and_then(|c| c.ctl().parent())
                        .or_else(|| app.get_dyn(x).and_then(|c| c.parent_component()))
                };
                let mut cur = parent_of(*id);
                while let Some(p) = cur {
                    if sel.contains(&p) {
                        return false;
                    }
                    cur = parent_of(p);
                }
                true
            })
            .collect();
        if top.is_empty() {
            return None;
        }
        Some(
            top.iter()
                .map(|id| ccl::rfm::write_component(app, root, *id))
                .collect::<Vec<_>>()
                .join(""),
        )
    }

    /// Pastes `.rfm` component text into the selected container (or the
    /// form), renaming components to keep names unique and nudging the
    /// pasted controls so they do not hide the originals.  Selects them.
    pub fn paste(&mut self, app: &mut App, text: &str) -> Result<Vec<ComponentId>, String> {
        if self.refuse_in_drag() {
            return Err("Finish or cancel (Esc) the drag first.".into());
        }
        let root = self.root();
        let container = match self.designer.selected() {
            Some(s) if s != root && app.control(s).is_some_and(|c| c.accepts_children()) => s,
            _ => root,
        };
        // DESIGN-20: text copied from an indented place (a text editor) is moved to column 0.
        let base_indent = text
            .lines()
            .filter(|l| l.trim_start().starts_with("object "))
            .map(|l| l.len() - l.trim_start().len())
            .min()
            .unwrap_or(0);
        let normalized: String = text
            .lines()
            .map(|l| {
                let lead = l.len() - l.trim_start().len();
                format!("{}\n", l.get(lead.min(base_indent)..).unwrap_or(l))
            })
            .collect();
        let text = normalized.as_str();
        // Rename every pasted object (first pass: old name -> new name).
        let mut taken: Vec<String> = Vec::new();
        let mut renames: Vec<(String, String)> = Vec::new();
        for line in text.lines() {
            if let Some((old, class)) = line
                .trim_start()
                .strip_prefix("object ")
                .and_then(|r| r.split_once(':'))
            {
                let name = self.unique_name_except(app, class.trim(), &taken);
                taken.push(name.clone());
                renames.push((old.trim().to_string(), name));
            }
        }
        if is_data_module(app, root) {
            let visual = text
                .lines()
                .filter_map(|l| {
                    l.trim_start()
                        .strip_prefix("object ")
                        .and_then(|r| r.split_once(':'))
                        .map(|(_, c)| c.trim().to_string())
                })
                .find(|c| {
                    app.classes
                        .construct(c)
                        .is_some_and(|comp| comp.as_control().is_some())
                });
            if let Some(class) = visual {
                return Err(format!(
                    "{class} is a visual control: a data module holds non-visual components only. Paste it on a form."
                ));
            }
        }
        let renamed = |old: &str| {
            renames
                .iter()
                .find(|(o, _)| o.eq_ignore_ascii_case(old))
                .map(|(_, n)| n.clone())
        };
        let mut renamed_top: Vec<String> = Vec::new();
        let mut lines: Vec<String> = Vec::new();
        let mut next = renames.iter();
        for line in text.lines() {
            let trimmed = line.trim_start();
            let indent = line.len() - trimmed.len();
            if let Some(rest) = trimmed.strip_prefix("object ")
                && let (Some((_, class)), Some((_, name))) = (rest.split_once(':'), next.next())
            {
                if indent == 0 {
                    renamed_top.push(name.clone());
                }
                lines.push(format!(
                    "{}object {}: {}",
                    " ".repeat(indent),
                    name,
                    class.trim()
                ));
                continue;
            }
            // References between pasted components follow the renames
            // (`AnchorSideLeft.Control = Button1`, `FocusControl = Edit1`).
            if let Some((key, value)) = trimmed.split_once(" = ")
                && let Some(n) =
                    renamed(value.trim()).filter(|_| ccl::component::is_valid_ident(value.trim()))
            {
                lines.push(format!("{}{key} = {n}", " ".repeat(indent)));
                continue;
            }
            // The pasted top-level controls move one grid step.
            let nudged = (indent == 2)
                .then(|| {
                    ["Left = ", "Top = "].into_iter().find_map(|key| {
                        trimmed
                            .strip_prefix(key)
                            .and_then(|v| v.trim().parse::<i32>().ok())
                            .map(|v| (key, v))
                    })
                })
                .flatten();
            match nudged {
                Some((key, v)) => {
                    let step = if key == "Top = " {
                        self.designer.grid.cy
                    } else {
                        self.designer.grid.cx
                    };
                    lines.push(format!("  {key}{}", v + step.max(8)))
                }
                None => lines.push(line.to_string()),
            }
        }
        if taken.is_empty() {
            return Err("nothing to paste".into());
        }
        let snapshot = self.snapshot(app);
        let mut doc: Vec<String> = snapshot.lines().map(|l| l.to_string()).collect();
        // Where the container's block ends.
        let (insert_at, depth) = if container == root {
            (doc.len().saturating_sub(1), 1)
        } else {
            let cname = app
                .get_dyn(container)
                .map(|c| c.name().to_string())
                .unwrap_or_default();
            let start = doc
                .iter()
                .position(|l| l.trim_start().starts_with(&format!("object {cname}:")))
                .ok_or("container not found")?;
            let indent = doc[start].len() - doc[start].trim_start().len();
            let end = doc
                .iter()
                .enumerate()
                .skip(start + 1)
                .find(|(_, l)| l.len() - l.trim_start().len() == indent && l.trim() == "end")
                .map(|(i, _)| i)
                .ok_or("container not closed")?;
            (end, indent / 2 + 1)
        };
        let pad = "  ".repeat(depth);
        let block: Vec<String> = lines.iter().map(|l| format!("{pad}{l}")).collect();
        doc.splice(insert_at..insert_at, block);
        let new_text = doc.join("\n") + "\n";
        self.checkpoint(app);
        let before = self.designer.undo.last().cloned();
        if let Err(e) = self.restore(app, &new_text) {
            self.drop_checkpoint();
            if let Some(t) = before {
                let _ = self.restore(app, &t);
            }
            return Err(e.to_string());
        }
        let ids: Vec<ComponentId> = renamed_top
            .iter()
            .filter_map(|n| app.find_component(root, n))
            .collect();
        self.designer.selection = if ids.is_empty() {
            vec![root]
        } else {
            ids.clone()
        };
        self.after_change(app);
        ccl::fire!(self.on_selection_change, app, self, &mut ());
        Ok(ids)
    }

    /// Sets a property to a value directly (for collections edited in a
    /// dialog), as one undo step.
    pub fn set_property_value(
        &mut self,
        app: &mut App,
        id: ComponentId,
        path: &str,
        value: Value,
    ) -> Result<(), String> {
        self.checkpoint(app);
        let r = app
            .get_dyn_mut(id)
            .ok_or_else(|| "component vanished".to_string())
            .and_then(|c| c.set_path(path, value).map_err(|e| e.to_string()));
        match r {
            Ok(()) => {
                if let Some(c) = app.control_mut(id) {
                    c.ctl_mut().mark_dirty(Dirty::ALL);
                }
                self.after_change(app);
                Ok(())
            }
            Err(e) => {
                self.drop_checkpoint();
                Err(e)
            }
        }
    }

    /// The client size of the designed form.
    fn root_client_size(&self, app: &App) -> Option<(i32, i32)> {
        let c = app.control(self.root())?;
        Some((c.client_width(), c.client_height()))
    }

    /// Preview as: sizes the form to `device`'s screen (an edit that can be undone) and shows the guides of its
    /// system bars; `None` gives the form its desktop size back.  Opens the form's `StyleName` to Material styles.
    pub fn set_device(
        &mut self,
        app: &mut App,
        device: Option<&'static device::Device>,
    ) -> Result<(), String> {
        if device == self.designer.device {
            return Ok(());
        }
        if self.designer.device.is_none() {
            self.designer.desktop_size = self.root_client_size(app);
        }
        let size = match device {
            Some(d) => Some((d.width, d.height)),
            None => self.designer.desktop_size.take(),
        };
        self.designer.device = device;
        if let Some((w, h)) = size {
            self.checkpoint(app);
            let root = self.root();
            let r = app
                .get_dyn_mut(root)
                .ok_or_else(|| "the form vanished".to_string())
                .and_then(|c| {
                    c.set_path("ClientWidth", Value::Int(i64::from(w)))
                        .map_err(|e| e.to_string())?;
                    c.set_path("ClientHeight", Value::Int(i64::from(h)))
                        .map_err(|e| e.to_string())
                });
            if let Err(e) = r {
                self.drop_checkpoint();
                return Err(e);
            }
            self.after_change(app);
        }
        self.ctl.invalidate();
        Ok(())
    }

    /// Whether the form is shown in a dark Material style.
    pub fn is_dark_preview(&self, app: &App) -> bool {
        app.control(self.root())
            .is_some_and(|c| c.ctl().style_name().to_ascii_lowercase().contains("dark"))
    }

    /// Light or Dark for the design surface: the form's `StyleName` becomes `Material Light` or `Material Dark`
    /// (undoable).  The templates clear the form's style at run time, so the program follows the device's setting.
    pub fn set_dark_preview(&mut self, app: &mut App, dark: bool) -> Result<(), String> {
        ccl::material::register_styles();
        let style = device::material_style(dark);
        let root = self.root();
        if app
            .control(root)
            .is_some_and(|c| c.ctl().style_name() == style)
        {
            return Ok(());
        }
        self.set_property_value(app, root, "StyleName", Value::Str(style.to_string()))?;
        for id in app.descendants(root) {
            app.invalidate(id);
        }
        Ok(())
    }

    /// What the file of the form holds when it looks like `snapshot`: an inherited form saves what
    /// differs from its ancestor (DESIGN-17: never a full copy when that cannot be worked out,
    /// `None`).
    pub fn file_text(&self, app: &App, snapshot: &str) -> Option<String> {
        if inherit::is_inherited_form(self.root()) {
            inherit::delta(app, self.root(), snapshot)
        } else {
            Some(snapshot.to_string())
        }
    }

    /// Saves the root as `.rfm` text to `path`.
    pub fn save_to_file(&mut self, app: &mut App, path: &str) -> std::io::Result<()> {
        if self.designer.broken {
            return Err(std::io::Error::other(
                "the form in the designer is incomplete after a failed reload; it was not saved",
            ));
        }
        let text = self.snapshot(app);
        let out = self.file_text(app, &text).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "could not work out what this form changes of its ancestor; the file was not written",
            )
        })?;
        fsutil::write_atomic(std::path::Path::new(path), out.as_bytes())?;
        self.designer.saved = Some(text);
        self.designer.file_name = Some(path.to_string());
        self.designer.modified = false;
        // What could not be loaded is gone from the file now.
        self.designer.load_warnings.clear();
        Ok(())
    }

    /// Whether the file loaded with something that was dropped: saving the
    /// form removes it from the file.  (An unregistered method is normal in
    /// the designer, and what is kept as it is survives a save: a property
    /// the class lacks, a value it did not take, a reference that does not
    /// resolve.)
    pub fn lossy_load(&self) -> bool {
        !self.lossy_load_warnings().is_empty()
    }

    /// How many items `lossy_load` counts.
    pub fn lossy_load_items(&self) -> usize {
        self.lossy_load_warnings().len()
    }

    /// The load warnings that mean something was dropped.
    pub fn lossy_load_warnings(&self) -> Vec<&str> {
        self.designer
            .load_warnings
            .iter()
            .map(String::as_str)
            .filter(|w| {
                !(w.contains("(kept as it is)")
                    || w.contains("is not registered")
                    || w.contains("PixelsPerInch"))
            })
            .collect()
    }

    /// Loads `.rfm` text from `path` into the root.
    pub fn load_from_file(
        &mut self,
        app: &mut App,
        path: &str,
    ) -> Result<ccl::rfm::LoadReport, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        // An inherited form is its ancestor with its differences applied.
        let (text, ancestor) = inherit::prepare(app, std::path::Path::new(path), &text)?;
        let r = self.restore(app, &text).map_err(|e| e.to_string())?;
        self.designer.broken = false;
        inherit::set_ancestor(self.root(), ancestor);
        self.designer.undo.clear();
        self.designer.checkpoint_taken = None;
        self.designer.redo.clear();
        self.designer.renames = Default::default();
        self.designer.saved = Some(self.snapshot(app));
        self.designer.file_name = Some(path.to_string());
        self.designer.modified = false;
        self.designer.load_warnings = r.warnings.clone();
        Ok(r)
    }

    /// `Run`: instantiates the designed form as a real top-level form from
    /// its current `.rfm` text and shows it.
    pub fn preview(&mut self, app: &mut App) -> Option<ComponentId> {
        // DESIGN-14: one preview form at a time.
        self.close_preview(app);
        let text = self.snapshot(app);
        let report = ccl::rfm::load(app, &text).ok()?;
        let id = report.root?;
        // Datasets closed, non-visual parts inert, a window that can be closed.
        preview::prepare(app, id);
        for owned in app.registry.owned_by(id) {
            if let Some(c) = app.get_dyn_mut(owned) {
                match c.class_name() {
                    "Timer" => {
                        let _ = c.set_prop("Enabled", Value::Bool(false));
                    }
                    "TrayIcon" => {
                        let _ = c.set_prop("Visible", Value::Bool(false));
                    }
                    _ => {}
                }
            }
        }
        if let Some(c) = app.get_dyn_mut(id) {
            let _ = c.set_prop("BorderStyle", Value::Ident("bsSizeable".into()));
            let _ = c.set_prop("WindowState", Value::Ident("wsNormal".into()));
            let _ = c.set_prop("FormStyle", Value::Ident("fsNormal".into()));
            if let Some(f) = c.as_form_mut() {
                f.form_mut().on_close.add(move |app, _, _| {
                    app.defer_until_back(id, move |app| {
                        if app.exists(id) {
                            app.destroy(id);
                        }
                    });
                });
            }
        }
        self.preview_form = Some(id);
        // Give it a unique name so FindComponent on the IDE is unaffected.
        if let Some(c) = app.get_dyn_mut(id) {
            let n = format!("{}_preview", c.name());
            c.base_mut().set_name(n);
        }
        app.show_form(id);
        Some(id)
    }

    /// Destroys the form `preview` made, if it is still there.
    pub fn close_preview(&mut self, app: &mut App) {
        if let Some(old) = self.preview_form.take()
            && app.exists(old)
        {
            app.destroy(old);
        }
    }

    // ---- mouse ------------------------------------------------------------

    /// Whether a mouse drag is going on: commands wait for it (DESIGN-01).
    fn refuse_in_drag(&mut self) -> bool {
        let busy = self.designer.drag.is_some();
        if busy {
            self.designer.last_error = Some("Finish or cancel (Esc) the drag first.".into());
        }
        busy
    }

    /// Whether the controls are locked (saying so for the status bar).
    fn refuse_locked(&mut self) -> bool {
        if self.designer.locked {
            self.designer.last_error =
                Some("The controls are locked (Edit > Lock Controls).".into());
        }
        self.designer.locked
    }

    fn begin_drag_move(&mut self, app: &mut App, p: Point) {
        if self.designer.locked {
            return;
        }
        let orig: Vec<(ComponentId, Rect)> = self
            .selected_controls(app)
            .into_iter()
            .map(|id| (id, app.control(id).unwrap().ctl().bounds()))
            .collect();
        if !orig.is_empty() {
            let ids: Vec<ComponentId> = orig.iter().map(|o| o.0).collect();
            self.designer.snap = self.selection_snap(app, &ids);
            self.designer.drag = Some(Drag::Move {
                start: p,
                orig,
                moved: false,
            });
        }
    }

    // ---- layout guides ------------------------------------------------------

    /// The visible part (root coordinates) of `parent`'s client area:
    /// inside its borders and every ancestor's (a scrolled or nested
    /// container shows only part of its children).
    fn visible_client(app: &App, root: ComponentId, parent: ComponentId) -> Rect {
        let mut clip = client_in_root(app, root, root);
        let mut cur = Some(parent);
        while let Some(id) = cur {
            if id == root {
                break;
            }
            let Some(c) = app.control(id) else { break };
            let b = bounds_in_root(app, root, id);
            let i = c.client_insets();
            clip = clip.intersect(&Rect::new(
                b.left + i.left,
                b.top + i.top,
                b.right - i.right,
                b.bottom - i.bottom,
            ));
            cur = c.ctl().parent();
        }
        clip
    }

    /// What controls moving inside `parent` line up with: its other
    /// visible children (`exclude` left out) and its client area.
    fn guide_context(
        &self,
        app: &App,
        parent: ComponentId,
        exclude: &[ComponentId],
    ) -> guides::SnapContext {
        let root = self.root();
        let me = self.me();
        let opts = &self.designer.guide_options;
        let targets = app
            .control(parent)
            .map(|p| p.ctl().children().to_vec())
            .unwrap_or_default()
            .into_iter()
            .filter(|k| {
                *k != me
                    && !exclude.contains(k)
                    && app.control(*k).is_some_and(|c| c.ctl().visible())
            })
            .map(|k| {
                let r = bounds_in_root(app, root, k);
                match opts
                    .baselines
                    .then(|| guides::baseline_of(app, k))
                    .flatten()
                {
                    Some(b) => guides::Target::with_baseline(r, r.top + b),
                    None => guides::Target::new(r),
                }
            })
            .collect();
        guides::SnapContext::new(
            client_in_root(app, root, parent),
            Self::visible_client(app, root, parent),
            targets,
            opts,
        )
    }

    /// The snap state of moving `ids` (controls, the first the primary:
    /// its container's children are what they line up with; the group's
    /// bounds are what snaps), or of a non-visual component's box.
    fn selection_snap(&self, app: &App, ids: &[ComponentId]) -> Option<SnapState> {
        let root = self.root();
        let primary = *ids.first()?;
        if app.control(primary).is_none() {
            // Non-visual boxes line up with each other.
            let boxes: Vec<guides::Target> = app
                .registry
                .owned_by(root)
                .into_iter()
                .filter(|id| !ids.contains(id))
                .filter_map(|id| {
                    app.get_dyn(id).filter(|c| {
                        c.as_control().is_none()
                            && c.parent_component().is_none()
                            && !bindings::is_binding_class(c.class_name())
                    })
                })
                .map(|c| {
                    let p = c.base().design_position();
                    guides::Target::new(Rect::bounds(p.x, p.y, NON_VISUAL_BOX, NON_VISUAL_BOX))
                })
                .collect();
            let form = client_in_root(app, root, root);
            let p = app.get_dyn(primary)?.base().design_position();
            let ctx = guides::SnapContext::new(form, form, boxes, &self.designer.guide_options);
            return Some(SnapState {
                parent: None,
                ctx,
                group: Rect::bounds(p.x, p.y, NON_VISUAL_BOX, NON_VISUAL_BOX),
                baseline: None,
            });
        }
        let parent = app.control(primary)?.ctl().parent()?;
        let group = ids
            .iter()
            .filter(|id| app.control(**id).is_some())
            .map(|id| bounds_in_root(app, root, *id))
            .reduce(|a, b| a.union(&b))?;
        let pr = bounds_in_root(app, root, primary);
        let baseline = self
            .designer
            .guide_options
            .baselines
            .then(|| guides::baseline_of(app, primary))
            .flatten()
            .map(|b| pr.top + b - group.top);
        Some(SnapState {
            parent: Some(parent),
            ctx: self.guide_context(app, parent, ids),
            group,
            baseline,
        })
    }

    /// Where the readout goes for the mouse at `p`: below and right of it.
    fn readout_at(p: Point) -> Point {
        Point::new(p.x + 14, p.y + 18)
    }

    /// The delta of a move by `(dx, dy)` (root coordinates) after the
    /// guides and the grid: the group's edges, centers and baseline snap
    /// to the lines near them; an axis that snaps to nothing moves by grid
    /// steps.  `free` (Alt) neither snaps nor keeps to the grid.  Records
    /// the guides of where it lands and the readout by `cursor`.
    fn guided_move(&mut self, dx: i32, dy: i32, free: bool, cursor: Point) -> (i32, i32) {
        let Designer {
            snap,
            guides,
            readout,
            guide_options,
            use_guides,
            snap_to_grid,
            grid,
            ..
        } = &mut self.designer;
        let grid_delta = |v: i32, step: i32| {
            if *snap_to_grid && !free && step > 0 {
                ((v as f64 / step as f64).round() as i32) * step
            } else {
                v
            }
        };
        guides.clear();
        let Some(st) = snap.as_ref() else {
            *readout = None;
            return (grid_delta(dx, grid.cx), grid_delta(dy, grid.cy));
        };
        let raw = st.group.offset(dx, dy);
        let (sx, sy) = if *use_guides && !free {
            st.ctx.snap(&guides::Moving::moved(raw, st.baseline))
        } else {
            (None, None)
        };
        let dx = sx.map_or_else(|| grid_delta(dx, grid.cx), |c| dx + c);
        let dy = sy.map_or_else(|| grid_delta(dy, grid.cy), |c| dy + c);
        let r = st.group.offset(dx, dy);
        st.ctx.annotate(
            &guides::Moving::moved(r, st.baseline),
            *use_guides,
            guide_options.show_distances,
            guides,
        );
        let pr = st.ctx.parent();
        *readout = guide_options.show_distances.then(|| {
            (
                Self::readout_at(cursor),
                format!("{}, {}", r.left - pr.left, r.top - pr.top),
            )
        });
        (dx, dy)
    }

    /// `orig` (root coordinates) resized by `(dx, dy)` with `handle`,
    /// after the guides and the grid: each moving edge snaps to the lines
    /// near it (edges, spacing, padding, a sibling's size), or moves by
    /// grid steps.  Records the guides and the size readout.
    fn guided_resize(
        &mut self,
        handle: HandleKind,
        orig: Rect,
        dx: i32,
        dy: i32,
        free: bool,
        cursor: Point,
    ) -> Rect {
        let (l, t, r, b) = (
            handle.moves_left(),
            handle.moves_top(),
            handle.moves_right(),
            handle.moves_bottom(),
        );
        let Designer {
            snap,
            guides,
            readout,
            guide_options,
            use_guides,
            snap_to_grid,
            grid,
            ..
        } = &mut self.designer;
        let grid_delta = |v: i32, step: i32| {
            if *snap_to_grid && !free && step > 0 {
                ((v as f64 / step as f64).round() as i32) * step
            } else {
                v
            }
        };
        let edges = |dx: i32, dy: i32| {
            let mut n = orig;
            if l {
                n.left = (orig.left + dx).min(orig.right - 1);
            }
            if r {
                n.right = (orig.right + dx).max(orig.left + 1);
            }
            if t {
                n.top = (orig.top + dy).min(orig.bottom - 1);
            }
            if b {
                n.bottom = (orig.bottom + dy).max(orig.top + 1);
            }
            n
        };
        guides.clear();
        let raw = edges(dx, dy);
        let (sx, sy) = match snap.as_ref() {
            Some(st) if *use_guides && !free => {
                st.ctx.snap(&guides::Moving::resized(raw, l, t, r, b))
            }
            _ => (None, None),
        };
        let dx = sx.map_or_else(|| grid_delta(dx, grid.cx), |c| dx + c);
        let dy = sy.map_or_else(|| grid_delta(dy, grid.cy), |c| dy + c);
        let n = edges(dx, dy);
        if let Some(st) = snap.as_ref() {
            st.ctx.annotate(
                &guides::Moving::resized(n, l, t, r, b),
                *use_guides,
                guide_options.show_distances,
                guides,
            );
        }
        *readout = guide_options.show_distances.then(|| {
            (
                Self::readout_at(cursor),
                format!("{} x {}", n.width(), n.height()),
            )
        });
        n
    }

    /// The snap state for placing a control of `class` at `p` (root
    /// coordinates): the container it would go in, kept while the mouse
    /// stays over that container.  `None` for non-visual components and
    /// the classes that only live in one container.
    fn place_snap(&mut self, app: &App, class: &str, p: Point) -> Option<ComponentId> {
        let lc = class.to_ascii_lowercase();
        if lc == "tabsheet" || lc == "toolbutton" {
            self.designer.snap = None;
            return None;
        }
        let parent = self.drop_parent(app, &lc, true, p).ok().flatten()?;
        if self.designer.snap.as_ref().and_then(|s| s.parent) != Some(parent) {
            let ctx = self.guide_context(app, parent, &[]);
            self.designer.snap = Some(SnapState {
                parent: Some(parent),
                ctx,
                group: Rect::default(),
                baseline: None,
            });
        }
        Some(parent)
    }

    /// The default size of `class` (zero for a non-visual component).
    fn default_size(&mut self, app: &App, class: &str) -> Option<Size> {
        if self.preview_size.as_ref().map(|(c, _)| c.as_str()) != Some(class) {
            let comp = app.classes.construct(class)?;
            let cell = cells(app.metrics());
            let size = comp.as_control().map(|c| {
                let (w, h) = (c.ctl().width(), c.ctl().height());
                cell.map_or(Size::new(w, h), |c| {
                    Size::new(round_cells(w, c.cx), round_cells(h, c.cy))
                })
            });
            self.preview_size = Some((class.to_string(), size.unwrap_or(Size::new(0, 0))));
        }
        self.preview_size.as_ref().map(|(_, s)| *s)
    }

    /// Where a control of `class` dropped (or clicked) at `p` lands, at
    /// its default size, after the guides and the grid; its container.
    /// Records the guides of the placement.
    fn guided_drop(
        &mut self,
        app: &App,
        class: &str,
        p: Point,
        free: bool,
    ) -> Option<(Rect, ComponentId)> {
        let size = self
            .default_size(app, class)
            .filter(|s| s.cx > 0 || s.cy > 0)?;
        let parent = self.place_snap(app, class, p)?;
        let pr = client_in_root(app, self.root(), parent);
        let g = self.designer.snap_point(p);
        let Designer {
            snap,
            guides,
            readout,
            guide_options,
            use_guides,
            snap_to_grid,
            ..
        } = &mut self.designer;
        let st = snap.as_ref()?;
        let raw = Rect::bounds(p.x, p.y, size.cx.max(1), size.cy.max(1));
        let (sx, sy) = if *use_guides && !free {
            st.ctx.snap(&guides::Moving::moved(raw, None))
        } else {
            (None, None)
        };
        let grid_on = *snap_to_grid && !free;
        let x = sx
            .map_or(if grid_on { g.x } else { p.x }, |c| p.x + c)
            .max(pr.left);
        let y = sy
            .map_or(if grid_on { g.y } else { p.y }, |c| p.y + c)
            .max(pr.top);
        let r = Rect::bounds(x, y, raw.width(), raw.height());
        guides.clear();
        st.ctx.annotate(
            &guides::Moving::moved(r, None),
            *use_guides,
            guide_options.show_distances,
            guides,
        );
        *readout = guide_options.show_distances.then(|| {
            (
                Self::readout_at(p),
                format!("{}, {}", r.left - pr.left, r.top - pr.top),
            )
        });
        Some((r, parent))
    }

    /// The rectangle a placing drag from `start` to `current` draws: the
    /// start corner on the grid, the corner at the mouse snapped to the
    /// guides (or the grid).  Records the guides and the size readout.
    fn guided_place_rect(
        &mut self,
        app: &App,
        class: &str,
        start: Point,
        current: Point,
        free: bool,
    ) -> Rect {
        let grid_rect = self.place_rect(start, current);
        if self.place_snap(app, class, start).is_none() {
            self.designer.guides.clear();
            self.designer.readout = None;
            return grid_rect;
        }
        let a = self.designer.snap_point(start);
        let c = if free {
            current
        } else {
            self.designer.snap_point(current)
        };
        let (right, down) = (current.x >= a.x, current.y >= a.y);
        let raw = Rect::new(
            a.x.min(current.x),
            a.y.min(current.y),
            a.x.max(current.x).max(a.x.min(current.x) + 1),
            a.y.max(current.y).max(a.y.min(current.y) + 1),
        );
        let Designer {
            snap,
            guides,
            readout,
            guide_options,
            use_guides,
            ..
        } = &mut self.designer;
        let Some(st) = snap.as_ref() else {
            return grid_rect;
        };
        let m = guides::Moving::resized(raw, !right, !down, right, down);
        let (sx, sy) = if *use_guides && !free {
            st.ctx.snap(&m)
        } else {
            (None, None)
        };
        let mut n = raw;
        let gx = |v: i32| sx.map_or(c.x, |d| v + d);
        let gy = |v: i32| sy.map_or(c.y, |d| v + d);
        if right {
            n.right = gx(raw.right).max(n.left + 1);
        } else {
            n.left = gx(raw.left).min(n.right - 1);
        }
        if down {
            n.bottom = gy(raw.bottom).max(n.top + 1);
        } else {
            n.top = gy(raw.top).min(n.bottom - 1);
        }
        guides.clear();
        st.ctx.annotate(
            &guides::Moving::resized(n, !right, !down, right, down),
            *use_guides,
            guide_options.show_distances,
            guides,
        );
        *readout = guide_options.show_distances.then(|| {
            (
                Self::readout_at(current),
                format!("{} x {}", n.width(), n.height()),
            )
        });
        n
    }

    /// Shows the guides of the selection where it is (after a keyboard
    /// nudge): what it is lined up with and the distances, until the key
    /// is let go.
    fn show_nudge_guides(&mut self, app: &App, resized: bool) {
        let ids = self.selected_controls(app);
        let nvs: Vec<ComponentId> = self
            .designer
            .selection
            .iter()
            .copied()
            .filter(|id| *id != self.root() && app.control(*id).is_none())
            .collect();
        let st = if ids.is_empty() {
            self.selection_snap(app, &nvs[..nvs.len().min(1)])
        } else {
            self.selection_snap(app, &ids)
        };
        let Some(st) = st else { return };
        let d = &mut self.designer;
        d.guides.clear();
        let m = if resized {
            guides::Moving::resized(st.group, false, false, true, true)
        } else {
            guides::Moving::moved(st.group, st.baseline)
        };
        st.ctx.annotate(
            &m,
            d.use_guides,
            d.guide_options.show_distances,
            &mut d.guides,
        );
        let pr = st.ctx.parent();
        let g = st.group;
        let text = if resized {
            format!("{} x {}", g.width(), g.height())
        } else {
            format!("{}, {}", g.left - pr.left, g.top - pr.top)
        };
        d.readout = d
            .guide_options
            .show_distances
            .then(|| (Point::new(g.left, g.bottom + 6), text));
        d.snap = Some(st);
        d.nudge_guides = true;
        self.ctl.invalidate();
    }

    fn apply_drag(&mut self, app: &mut App, p: Point, shift: ShiftState) {
        let Some(mut drag) = self.designer.drag.take() else {
            return;
        };
        self.designer.last_drag = Some((p, shift));
        let free = shift.contains(ShiftKey::Alt);
        match &mut drag {
            Drag::Move { start, orig, moved } => {
                // A tool button changes places along its bar instead.
                if let [(id, _)] = orig.as_slice()
                    && let Some(bar) = app
                        .control(*id)
                        .and_then(|c| c.ctl().parent())
                        .filter(|b| app.get::<ToolBar>(*b).is_some())
                {
                    let (id, start) = (*id, *start);
                    self.designer.drag = Some(drag);
                    self.drag_tool_button(app, bar, id, p, start);
                    return;
                }
                // (A click on a cell screen is not a move: the guides must not nudge the control.)
                let click = !*moved && p == *start && cells(app.metrics()).is_some();
                let (dx, dy) = if click {
                    (0, 0)
                } else {
                    self.guided_move(p.x - start.x, p.y - start.y, free, p)
                };
                let mut changed = false;
                for (id, r) in orig.iter() {
                    if let Some(c) = app.control_mut(*id) {
                        let target = r.offset(dx, dy);
                        if c.ctl().bounds() != target {
                            c.ctl_mut().set_bounds_rect(target);
                            changed = true;
                        }
                    }
                }
                *moved |= changed || dx != 0 || dy != 0;
            }
            Drag::Resize {
                handle,
                start,
                target,
                orig,
                changed,
            } => {
                let (dx, dy) = (p.x - start.x, p.y - start.y);
                let r = if *target == self.root() {
                    // The form: by grid steps from its far edges.
                    let dx = if free {
                        dx
                    } else {
                        self.designer.snap(dx, self.designer.grid.cx)
                    };
                    let dy = if free {
                        dy
                    } else {
                        self.designer.snap(dy, self.designer.grid.cy)
                    };
                    let mut r = *orig;
                    if handle.moves_right() {
                        r.right = (orig.right + dx).max(orig.left + 1);
                    }
                    if handle.moves_bottom() {
                        r.bottom = (orig.bottom + dy).max(orig.top + 1);
                    }
                    let d = &mut self.designer;
                    d.guides.clear();
                    d.readout = d.guide_options.show_distances.then(|| {
                        (
                            Self::readout_at(p),
                            format!("{} x {}", r.width(), r.height()),
                        )
                    });
                    r
                } else {
                    // In root coordinates (the guides'), back to the parent's.
                    let root_orig = self.designer.snap.as_ref().map_or(*orig, |s| s.group);
                    let n = self.guided_resize(*handle, root_orig, dx, dy, free, p);
                    n.offset(orig.left - root_orig.left, orig.top - root_orig.top)
                };
                if let Some(c) = app.control_mut(*target)
                    && c.ctl().bounds() != r
                {
                    c.ctl_mut().set_bounds_rect(r);
                    *changed = true;
                }
                if *target == self.root() {
                    self.designer.drag = Some(drag);
                    app.sync();
                    self.track_root(app);
                    self.repaint_design(app);
                    self.ctl.invalidate();
                    return;
                }
            }
            Drag::Rubber { current, .. } => {
                *current = p;
            }
            Drag::Place {
                class,
                start,
                current,
            } => {
                *current = p;
                if Self::drawn(*start, p) {
                    let class = class.clone();
                    self.guided_place_rect(app, &class, *start, p, free);
                } else {
                    let class = class.clone();
                    let _ = self.guided_drop(app, &class, *start, free);
                }
            }
            Drag::NonVisual {
                id,
                start,
                orig,
                moved,
            } => {
                let (dx, dy) = (p.x - start.x, p.y - start.y);
                let np = if self.designer.snap.is_some() {
                    let (dx, dy) = self.guided_move(dx, dy, free, p);
                    Point::new(orig.x + dx, orig.y + dy)
                } else if free {
                    Point::new(orig.x + dx, orig.y + dy)
                } else {
                    self.designer
                        .snap_point(Point::new(orig.x + dx, orig.y + dy))
                };
                let np = Point::new(np.x.max(0), np.y.max(0));
                if let Some(c) = app.get_dyn_mut(*id)
                    && c.base().design_position() != np
                {
                    c.base_mut().set_design_position(np);
                    *moved = true;
                    self.designer.drag = Some(drag);
                    self.repaint_design(app);
                    self.ctl.invalidate();
                    return;
                }
            }
            Drag::Anchor { current, .. } => {
                *current = p;
            }
        }
        self.designer.drag = Some(drag);
        self.ctl.invalidate();
    }

    /// Whether a placing drag went far enough to draw the bounds.
    fn drawn(start: Point, current: Point) -> bool {
        (current.x - start.x).abs() > 3 || (current.y - start.y).abs() > 3
    }

    /// The grid-snapped rectangle a placing drag drew.
    fn place_rect(&self, start: Point, current: Point) -> Rect {
        let a = self
            .designer
            .snap_point(Point::new(start.x.min(current.x), start.y.min(current.y)));
        let b = self
            .designer
            .snap_point(Point::new(start.x.max(current.x), start.y.max(current.y)));
        Rect::new(a.x, a.y, b.x.max(a.x + 1), b.y.max(a.y + 1))
    }

    fn end_drag(&mut self, app: &mut App) {
        let Some(drag) = self.designer.drag.take() else {
            return;
        };
        let free = self
            .designer
            .last_drag
            .take()
            .is_some_and(|(_, s)| s.contains(ShiftKey::Alt));
        if !matches!(drag, Drag::Place { .. }) {
            self.designer.clear_guides();
        }
        match drag {
            Drag::Place {
                class,
                start,
                current,
            } => {
                // Where the guides showed it would go.
                let visual = self
                    .default_size(app, &class)
                    .is_some_and(|s| s.cx > 0 || s.cy > 0);
                let drawn = Self::drawn(start, current);
                let mut band = None;
                let id = if !visual {
                    self.add_component(app, &class, start)
                } else if drawn {
                    let r = self.guided_place_rect(app, &class, start, current, free);
                    band = Some(r);
                    let parent = self.designer.snap.as_ref().and_then(|s| s.parent);
                    self.add_component_at(
                        app,
                        &class,
                        if parent.is_some() {
                            r.top_left()
                        } else {
                            start
                        },
                        parent.is_none(),
                        parent,
                    )
                } else {
                    match self.guided_drop(app, &class, start, free) {
                        Some((r, parent)) => {
                            self.add_component_at(app, &class, r.top_left(), false, Some(parent))
                        }
                        None => self.add_component(app, &class, start),
                    }
                };
                self.designer.clear_guides();
                let Some(id) = id else {
                    self.ctl.invalidate();
                    return;
                };
                if let Some(band) = band {
                    // The drawn rectangle, in the new control's parent.
                    let root = self.root();
                    let parent = app
                        .control(id)
                        .and_then(|c| c.ctl().parent())
                        .unwrap_or(root);
                    let pr = client_in_root(app, root, parent);
                    if let Some(c) = app.control_mut(id) {
                        c.ctl_mut().set_bounds(
                            band.left - pr.left,
                            band.top - pr.top,
                            band.right - band.left,
                            band.bottom - band.top,
                        );
                    }
                    self.after_change(app);
                }
                self.ctl.invalidate();
            }
            Drag::Move { moved, orig, .. } => {
                if let Some((bar, before)) = self.designer.toolbar_drag.take() {
                    // One undo step: the order before the drag.
                    let after = app
                        .control(bar)
                        .map(|c| c.ctl().children().to_vec())
                        .unwrap_or_default();
                    if after != before {
                        Self::set_children(app, bar, before);
                        self.checkpoint(app);
                        Self::set_children(app, bar, after);
                        self.after_change(app);
                    }
                } else if moved {
                    // The checkpoint must describe the state before the move.
                    // (DESIGN-01: a control may be gone by now.)
                    let after: Vec<(ComponentId, Rect)> = orig
                        .iter()
                        .filter_map(|(id, _)| app.control(*id).map(|c| (*id, c.ctl().bounds())))
                        .collect();
                    if after.is_empty() {
                        self.ctl.invalidate();
                        return;
                    }
                    for (id, r) in &orig {
                        if let Some(c) = app.control_mut(*id) {
                            c.ctl_mut().set_bounds_rect(*r);
                        }
                    }
                    self.checkpoint(app);
                    // A control moved in a grid panel takes the cell it was dropped in.
                    editors2::gridpanel::moved(app, &after);
                    for (id, r) in after {
                        if let Some(c) = app.control_mut(id) {
                            c.ctl_mut().set_bounds_rect(r);
                        }
                    }
                    self.after_change(app);
                }
            }
            Drag::Resize {
                target,
                orig,
                changed,
                ..
            } => {
                if changed {
                    let after = app.control(target).map_or(orig, |c| c.ctl().bounds());
                    if let Some(c) = app.control_mut(target) {
                        c.ctl_mut().set_bounds_rect(orig);
                    }
                    app.sync();
                    self.checkpoint(app);
                    if let Some(c) = app.control_mut(target) {
                        c.ctl_mut().set_bounds_rect(after);
                    }
                    self.after_change(app);
                }
            }
            Drag::Rubber { start, current } => {
                let band = rubber_band(start, current, cells(app.metrics()));
                let root = self.root();
                let me = self.me();
                // Controls of the container where the band started.
                let container = {
                    let mut c = self.hit_control(app, start);
                    while c != root && !app.control(c).is_some_and(|x| x.accepts_children()) {
                        c = app
                            .control(c)
                            .and_then(|x| x.ctl().parent())
                            .unwrap_or(root);
                    }
                    c
                };
                let mut hits: Vec<ComponentId> = app
                    .control(container)
                    .map(|c| c.ctl().children().to_vec())
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|id| {
                        *id != me && app.get_dyn(*id).is_some_and(|c| c.owner() == Some(root))
                    })
                    .filter(|id| !bounds_in_root(app, root, *id).intersect(&band).is_empty())
                    .collect();
                if container == root {
                    let boxes = non_visual_boxes(app, root, cells(app.metrics()));
                    hits.extend(
                        boxes
                            .into_iter()
                            .filter(|(_, r)| !r.intersect(&band).is_empty())
                            .map(|(id, _)| id),
                    );
                }
                if !hits.is_empty() {
                    self.select(app, hits);
                }
            }
            Drag::NonVisual {
                id, orig, moved, ..
            } => {
                if moved {
                    let after = app.get_dyn(id).map_or(orig, |c| c.base().design_position());
                    if let Some(c) = app.get_dyn_mut(id) {
                        c.base_mut().set_design_position(orig);
                    }
                    self.checkpoint(app);
                    if let Some(c) = app.get_dyn_mut(id) {
                        c.base_mut().set_design_position(after);
                    }
                    self.after_change(app);
                }
            }
            Drag::Anchor {
                target,
                side,
                start,
                current,
            } => {
                let dist = (current.x - start.x).abs() + (current.y - start.y).abs();
                if dist < 4 {
                    let _ = self.toggle_anchor(app, target, side);
                } else if let Some((t, _)) = self.anchor_drop_target(app, target, current) {
                    let root = self.root();
                    let parent = app.control(target).and_then(|c| c.ctl().parent());
                    let reference = if Some(t) == parent {
                        AnchorSideReference::Top
                    } else {
                        // The edge of the target nearest to where the pin was dropped.
                        let tr = bounds_in_root(app, root, t);
                        let horizontal = matches!(side, AnchorKind::Left | AnchorKind::Right);
                        let (a, m, b, v) = if horizontal {
                            (
                                tr.left,
                                i32::midpoint(tr.left, tr.right),
                                tr.right,
                                current.x,
                            )
                        } else {
                            (
                                tr.top,
                                i32::midpoint(tr.top, tr.bottom),
                                tr.bottom,
                                current.y,
                            )
                        };
                        let mut best = (AnchorSideReference::Top, (v - a).abs());
                        if (v - m).abs() < best.1 {
                            best = (AnchorSideReference::Center, (v - m).abs());
                        }
                        if (v - b).abs() < best.1 {
                            best = (AnchorSideReference::Bottom, (v - b).abs());
                        }
                        best.0
                    };
                    if let Err(e) = self.glue_anchor(app, target, side, t, reference) {
                        self.designer.last_error = Some(e);
                    }
                } else {
                    self.designer.last_error =
                        Some("Drop the anchor on a sibling control or on the parent.".into());
                }
            }
        }
        self.ctl.invalidate();
    }

    /// The cursor for the mouse at `p` (handles, pins).
    fn cursor_at(&self, app: &App, p: Point) -> Cursor {
        if let Some(Drag::Resize { handle, .. }) = &self.designer.drag {
            return handle.cursor();
        }
        if self.designer.pending_class.is_some() {
            return Cursor::Cross;
        }
        if self.pin_at(app, p).is_some() {
            return Cursor::HandPoint;
        }
        match self.handle_at(app, p) {
            Some((h, _)) => h.cursor(),
            None => Cursor::Default,
        }
    }

    /// Selects the nearest sibling of the selected control in the direction
    /// of an arrow key (`dx`, `dy` in -1..=1), as Lazarus `NudgeSelection`.
    pub fn select_neighbour(&mut self, app: &mut App, dx: i32, dy: i32) {
        let root = self.root();
        let me = self.me();
        let Some(sel) = self.designer.selected() else {
            return;
        };
        if sel == root {
            let first =
                app.control(root).and_then(|c| {
                    c.ctl().children().iter().copied().find(|k| {
                        *k != me && app.get_dyn(*k).is_some_and(|x| x.owner() == Some(root))
                    })
                });
            if let Some(f) = first {
                self.select_one(app, f);
            }
            return;
        }
        let Some(parent) = app.control(sel).and_then(|c| c.ctl().parent()) else {
            return;
        };
        let from = app
            .control(sel)
            .map(|c| c.ctl().bounds())
            .unwrap_or_default();
        let (fx, fy) = (
            i32::midpoint(from.left, from.right),
            i32::midpoint(from.top, from.bottom),
        );
        let mut best: Option<(i64, ComponentId)> = None;
        for k in app
            .control(parent)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default()
        {
            if k == sel || k == me || !app.get_dyn(k).is_some_and(|x| x.owner() == Some(root)) {
                continue;
            }
            let b = app.control(k).map(|c| c.ctl().bounds()).unwrap_or_default();
            let (x, y) = (
                i32::midpoint(b.left, b.right) - fx,
                i32::midpoint(b.top, b.bottom) - fy,
            );
            let (along, across) = if dx != 0 {
                (x * dx, y.abs())
            } else {
                (y * dy, x.abs())
            };
            if along <= 0 {
                continue;
            }
            let score = along as i64 + 2 * across as i64;
            if best.is_none_or(|(s, _)| score < s) {
                best = Some((score, k));
            }
        }
        if let Some((_, k)) = best {
            self.select_one(app, k);
        }
    }

    /// Adds a tab sheet to page control `pc` and shows it.
    pub fn add_page(&mut self, app: &mut App, pc: ComponentId) -> ComponentId {
        let root = self.root();
        self.checkpoint(app);
        let mut sheet = TabSheet::default();
        let name = self.unique_name(app, "TabSheet");
        sheet.ctl.base.name = name.clone();
        sheet.set_caption(name);
        sheet.ctl.base.state.include(ComponentStateFlag::Designing);
        let sid = app.insert_boxed(Box::new(sheet), Some(root));
        app.set_parent(sid, Some(pc));
        app.with_taken_as::<PageControl, _>(pc, |app, p| {
            p.select_page(app, Some(sid));
        });
        sid
    }

    /// Runs a component verb (the ones that need no dialog).
    pub fn execute_verb(
        &mut self,
        app: &mut App,
        id: ComponentId,
        verb: &Verb,
    ) -> Result<(), String> {
        if self.refuse_in_drag() {
            return Err("Finish or cancel (Esc) the drag first.".into());
        }
        match verb {
            Verb::AddPage | Verb::DeletePage | Verb::NextPage | Verb::PreviousPage => {
                let pc =
                    Self::ancestor_of::<PageControl>(app, id).ok_or("not on a page control")?;
                match verb {
                    Verb::AddPage => {
                        let sid = self.add_page(app, pc);
                        self.designer.selection = vec![sid];
                    }
                    Verb::DeletePage => {
                        // The selected page (or the one holding the selection), else the shown one.
                        let mut cur = Some(id);
                        let mut sel_page = None;
                        while let Some(c) = cur {
                            if app.get::<TabSheet>(c).is_some() {
                                sel_page = Some(c);
                                break;
                            }
                            cur = app
                                .control(c)
                                .and_then(|x| x.ctl().parent())
                                .filter(|p| *p != pc);
                        }
                        let page = sel_page
                            .filter(|p| {
                                app.control(*p)
                                    .is_some_and(|c| c.ctl().parent() == Some(pc))
                            })
                            .or_else(|| app.get::<PageControl>(pc).and_then(|p| p.active_page()))
                            .ok_or("no page")?;
                        if let Some(e) = inherit::refuse_delete(app, &[page]) {
                            self.designer.last_error = Some(e.clone());
                            return Err(e);
                        }
                        let after = Self::selection_after_page_delete(app, &[page]);
                        self.checkpoint(app);
                        Self::destroy_with_parented(app, page);
                        self.designer.selection = vec![after.unwrap_or(pc)];
                    }
                    _ => {
                        let forward = *verb == Verb::NextPage;
                        app.with_taken_as::<PageControl, _>(pc, |app, p| {
                            p.select_next_page(app, forward)
                        });
                        let page = app.get::<PageControl>(pc).and_then(|p| p.active_page());
                        self.designer.selection = vec![page.unwrap_or(pc)];
                    }
                }
            }
            Verb::NewButton | Verb::NewSeparator => {
                let tb = Self::ancestor_of::<ToolBar>(app, id).ok_or("not on a tool bar")?;
                let root = self.root();
                self.checkpoint(app);
                let mut b = ccl::comctrls::ToolButton::default();
                let name = self.unique_name(app, "ToolButton");
                b.ctl.base.name = name;
                if *verb == Verb::NewSeparator {
                    b.style = ccl::comctrls::ToolButtonStyle::Separator;
                }
                b.ctl.base.state.include(ComponentStateFlag::Designing);
                let bid = app.insert_boxed(Box::new(b), Some(root));
                app.set_parent(bid, Some(tb));
                self.designer.selection = vec![bid];
            }
            Verb::Ext(v) => return editors2::execute(self, app, id, v),
            Verb::ToolbarEditor
            | Verb::EditStrings(_)
            | Verb::TestDialog
            | Verb::MenuDesigner
            | Verb::ImageListEditor
            | Verb::ActionListEditor
            | Verb::FieldsEditor
            | Verb::ColumnsEditor
            | Verb::Data(_)
            | Verb::Design(_) => return Err("this verb opens a dialog".into()),
        }
        self.after_change(app);
        ccl::fire!(self.on_selection_change, app, self, &mut ());
        Ok(())
    }

    /// Adds a menu item under `parent` (a menu or an item), after `after`
    /// (a sibling) or at the end; a separator when `separator`.
    pub fn add_menu_item(
        &mut self,
        app: &mut App,
        parent: ComponentId,
        after: Option<ComponentId>,
        separator: bool,
    ) -> ComponentId {
        let root = self.root();
        self.checkpoint(app);
        let name = self.unique_name(app, "MenuItem");
        let caption = if separator {
            "-".to_string()
        } else {
            name.clone()
        };
        let id = app.create_menu_item(Some(root), parent, &caption).id();
        if let Some(c) = app.get_dyn_mut(id) {
            c.base_mut().set_name(&name);
            c.base_mut().state.include(ComponentStateFlag::Designing);
        }
        if let Some(a) = after.and_then(|a| app.menu_item_index(a)) {
            app.set_menu_item_index(id, a + 1);
        }
        self.after_change(app);
        id
    }

    /// A new item (`separator`: a separator line) in the menu or item
    /// `parent`, at `index` among its items.
    pub fn insert_menu_item(
        &mut self,
        app: &mut App,
        parent: ComponentId,
        index: usize,
        separator: bool,
    ) -> ComponentId {
        let id = self.add_menu_item(app, parent, None, separator);
        let n = app.menu_items(parent).len();
        app.set_menu_item_index(id, index.min(n.saturating_sub(1)));
        self.after_change(app);
        id
    }

    /// Puts a menu item into the menu or item `parent` at `index` (its
    /// place counted without it), as one undo step.
    pub fn place_menu_item(
        &mut self,
        app: &mut App,
        item: ComponentId,
        parent: ComponentId,
        index: usize,
    ) {
        let old = app
            .get::<ccl::menus::MenuItem>(item)
            .and_then(|m| m.parent());
        if old == Some(parent) && app.menu_item_index(item) == Some(index) {
            return;
        }
        self.checkpoint(app);
        if old != Some(parent) {
            app.with_taken(item, |app, c| c.set_parent_component(app, Some(parent)));
        }
        let n = app.menu_items(parent).len();
        app.set_menu_item_index(item, index.min(n.saturating_sub(1)));
        self.after_change(app);
    }

    /// Moves a menu item up (`-1`) or down (`1`) among its siblings.
    pub fn move_menu_item(&mut self, app: &mut App, item: ComponentId, delta: i32) {
        let Some(i) = app.menu_item_index(item) else {
            return;
        };
        let n = app
            .get::<ccl::menus::MenuItem>(item)
            .and_then(|m| m.parent())
            .map_or(0, |p| app.menu_items(p).len());
        let j = i as i32 + delta;
        if j < 0 || j >= n as i32 {
            return;
        }
        self.checkpoint(app);
        app.set_menu_item_index(item, j as usize);
        self.after_change(app);
    }

    /// Deletes one component (and what it contains) as an undo step.
    pub fn delete_component(&mut self, app: &mut App, id: ComponentId) {
        if id == self.root() || self.refuse_in_drag() {
            return;
        }
        self.designer.last_error = inherit::refuse_delete(app, &[id]);
        if self.designer.last_error.is_some() {
            return;
        }
        self.checkpoint(app);
        let bound = bindings::bindings_of_targets(app, self.root(), &[id]);
        // Menu items take their sub-items with them, at every level.
        Self::destroy_with_parented(app, id);
        for b in bound {
            if app.exists(b) {
                app.destroy(b);
            }
        }
        self.designer.selection.retain(|s| app.exists(*s));
        if self.designer.selection.is_empty() {
            self.designer.selection = vec![self.root()];
        }
        self.after_change(app);
    }

    /// The designed children of `parent` in tab order.
    pub fn tab_order(&self, app: &App, parent: ComponentId) -> Vec<ComponentId> {
        let root = self.root();
        let mut kids: Vec<ComponentId> = app
            .control(parent)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default()
            .into_iter()
            .filter(|k| *k != self.me() && app.get_dyn(*k).is_some_and(|x| x.owner() == Some(root)))
            .collect();
        kids.sort_by_key(|k| app.control(*k).map_or(i32::MAX, |c| c.ctl().tab_order()));
        kids
    }

    /// Sets the tab order of `ordered` (children of one parent) as one undo
    /// step.
    pub fn set_tab_order(&mut self, app: &mut App, ordered: &[ComponentId]) {
        self.checkpoint(app);
        for (i, id) in ordered.iter().enumerate() {
            if let Some(c) = app.get_dyn_mut(*id) {
                let _ = c.set_prop("TabOrder", Value::Int(i as i64));
            }
        }
        self.after_change(app);
    }

    /// `ordered` sorted by position: top to bottom, then left to right
    /// (Lazarus "Sort by position").
    pub fn sort_by_position(app: &App, ordered: &mut [ComponentId]) {
        ordered.sort_by_key(|k| {
            app.control(*k)
                .map_or((i32::MAX, i32::MAX), |c| (c.ctl().top(), c.ctl().left()))
        });
    }

    /// Selects the next (or previous) sibling of the selected control.
    fn select_sibling(&mut self, app: &mut App, forward: bool) {
        let root = self.root();
        let Some(sel) = self.designer.selected() else {
            return;
        };
        let parent = if sel == root {
            root
        } else {
            app.control(sel)
                .and_then(|c| c.ctl().parent())
                .unwrap_or(root)
        };
        let me = self.me();
        let sibs: Vec<ComponentId> = app
            .control(parent)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default()
            .into_iter()
            .filter(|s| *s != me && app.get_dyn(*s).is_some_and(|x| x.owner() == Some(root)))
            .collect();
        if sibs.is_empty() {
            return;
        }
        let i = sibs.iter().position(|s| *s == sel);
        let n = sibs.len();
        let next = match i {
            None => 0,
            Some(i) if forward => (i + 1) % n,
            Some(i) => (i + n - 1) % n,
        };
        self.select_one(app, sibs[next]);
    }
}

impl Control for DesignSurface {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Overlay
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        true
    }
    fn wants_key(&self, _key: VirtualKey, _shift: ShiftState) -> bool {
        true
    }
    fn overlay_marks(&self, app: &App) -> Vec<OverlayMark> {
        // Marks are separate windows that could spill out of the form;
        // keep them inside it (plus the form's own edge handles).
        let Some(c) = app.control(self.root()) else {
            return Vec::new();
        };
        let hs = self.handle_size;
        // The size readout of a form being resized is by the mouse, outside the form.
        let more = if matches!(self.designer.drag, Some(Drag::Resize { target, .. }) if target == self.root())
        {
            READOUT_ROOM
        } else {
            0
        };
        let clip = Rect::bounds(
            -hs,
            -hs,
            c.ctl().width() + 2 * hs + more,
            c.ctl().height() + 2 * hs + more,
        );
        let inner = Rect::bounds(0, 0, c.ctl().width(), c.ctl().height());
        let root_selected = self.designer.selection == [self.root()];
        self.marks(app, true)
            .into_iter()
            .filter_map(|m| {
                let r = m.rect.intersect(if root_selected { &clip } else { &inner });
                (!r.is_empty()).then_some(OverlayMark { rect: r, ..m })
            })
            .collect()
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_down, app, self, args);
        let p = Point::new(args.x, args.y);
        self.designer.last_error = None;
        self.designer.nudge_run = None;
        // What a keyboard nudge showed goes; a drag shows its own.
        if !self.designer.guides.is_empty() || self.designer.readout.is_some() {
            self.ctl.invalidate();
        }
        self.designer.clear_guides();
        self.designer.last_drag = Some((p, args.shift));
        // A click on the form closes an open menu of its menu bar.
        if let Some(host) = self.ctl.parent().filter(|h| {
            app.get::<DesignHost>(*h)
                .is_some_and(|h| h.drop.is_some() || h.bar_edit.is_some())
        }) {
            DesignHost::close_menu(app, host);
        }
        if args.button != MouseButton::Left {
            // Right click selects without starting a drag.
            let id = self
                .hit_non_visual(app, p)
                .unwrap_or_else(|| self.hit_control(app, p));
            if !self.designer.is_selected(id) {
                self.select_one(app, id);
            }
            return;
        }
        if let Some(class) = self.designer.pending_class.clone() {
            self.designer.drag = Some(Drag::Place {
                class,
                start: p,
                current: p,
            });
            // Where it would land, lined up, from the moment the button
            // goes down.
            self.apply_drag(app, p, args.shift);
            return;
        }
        if let Some((target, side)) = self.pin_at(app, p) {
            self.designer.drag = Some(Drag::Anchor {
                target,
                side,
                start: p,
                current: p,
            });
            return;
        }
        if let Some((handle, target)) = self.handle_at(app, p).filter(|_| !self.designer.locked) {
            let orig = app.control(target).unwrap().ctl().bounds();
            if target != self.root() {
                self.designer.snap = self.selection_snap(app, &[target]);
            }
            self.designer.drag = Some(Drag::Resize {
                handle,
                start: p,
                target,
                orig,
                changed: false,
            });
            return;
        }
        if let Some(nv) = self.hit_non_visual(app, p) {
            if args.shift.contains(ShiftKey::Shift) {
                let mut sel = self.designer.selection.clone();
                sel.retain(|s| *s != self.root());
                if let Some(i) = sel.iter().position(|s| *s == nv) {
                    sel.remove(i);
                } else {
                    sel.push(nv);
                }
                self.select(app, sel);
                return;
            }
            self.select_one(app, nv);
            let orig = app
                .get_dyn(nv)
                .map(|c| c.base().design_position())
                .unwrap_or_default();
            if !self.designer.locked {
                self.designer.snap = self.selection_snap(app, &[nv]);
            }
            // (A cell screen lines them up itself: no moving.)
            if cells(app.metrics()).is_none() {
                self.designer.drag = Some(Drag::NonVisual {
                    id: nv,
                    start: p,
                    orig,
                    moved: false,
                });
            }
            return;
        }
        let hit = self.hit_control(app, p);
        // A click on the tab strip of a page control turns the page.
        // (Tabs may be on any side: ccl's own hit test, in control
        // coordinates.)
        let local = {
            let r = bounds_in_root(app, self.root(), hit);
            Point::new(p.x - r.left, p.y - r.top)
        };
        let tab_page = app.get::<PageControl>(hit).and_then(|pc| {
            let i = usize::try_from(pc.index_of_tab_at(app, local.x, local.y)).ok()?;
            pc.tab_rects(app, app.metrics())
                .get(i)
                .map(|(page, _)| *page)
        });
        if let Some(page) = tab_page {
            app.with_taken_as::<PageControl, _>(hit, |app, pc| {
                pc.select_page(app, Some(page));
            });
            app.sync();
            self.select_one(app, page);
            return;
        }
        // A click on a tab of a tab control selects that tab (TabIndex).
        let tab_index = app
            .get::<TabControl>(hit)
            .map(|tc| (tc.index_of_tab_at(app, local.x, local.y), tc.tab_index()));
        if let Some((i, current)) = tab_index
            && i >= 0
        {
            if i != current {
                let _ = self.set_property_value(app, hit, "TabIndex", Value::Int(i64::from(i)));
                app.sync();
            }
            self.select_one(app, hit);
            return;
        }
        // A click on a page button, route map or category header of the
        // newer containers turns the page (or folds the category).
        if editors2::containers::design_click(self, app, hit, p) {
            return;
        }
        if hit == self.root() {
            self.select_one(app, self.root());
            self.designer.drag = Some(Drag::Rubber {
                start: p,
                current: p,
            });
            return;
        }
        if args.shift.contains(ShiftKey::Shift) {
            let mut sel = self.designer.selection.clone();
            if let Some(i) = sel.iter().position(|s| *s == hit) {
                sel.remove(i);
            } else {
                sel.retain(|s| *s != self.root());
                sel.push(hit);
            }
            self.select(app, sel);
        } else if !self.designer.is_selected(hit) {
            self.select_one(app, hit);
        }
        // Ctrl+drag inside a container draws a rubber band in it.
        if args.shift.contains(ShiftKey::Ctrl)
            && app.control(hit).is_some_and(|c| c.accepts_children())
        {
            self.designer.drag = Some(Drag::Rubber {
                start: p,
                current: p,
            });
            return;
        }
        self.begin_drag_move(app, p);
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        ccl::fire!(self.ctl.on_mouse_move, app, self, args);
        let p = Point::new(args.x, args.y);
        if self.designer.drag.is_some() {
            self.apply_drag(app, p, args.shift);
        }
        self.update_hover(app, p);
        let cursor = self.cursor_at(app, p);
        if self.ctl.cursor() != cursor {
            self.ctl.set_cursor(cursor);
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_up, app, self, args);
        if args.button == MouseButton::Left && self.designer.drag.is_some() {
            self.apply_drag(app, Point::new(args.x, args.y), args.shift);
            self.end_drag(app);
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        ccl::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.hover.take().is_some() {
            self.ctl.invalidate();
        }
        if self.ctl.cursor() != Cursor::Default && self.designer.drag.is_none() {
            self.ctl.set_cursor(Cursor::Default);
        }
    }
    fn dbl_click(&mut self, app: &mut App) {
        ccl::fire!(self.ctl.on_dbl_click, app, self, &mut ());
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        ccl::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        // Alt pressed during a drag: free of the guides and the grid now.
        if key == VK_ALT && self.designer.drag.is_some() {
            if let Some((p, _)) = self.designer.last_drag {
                self.apply_drag(app, p, args.shift.with(ShiftKey::Alt));
            }
            args.key = None;
            return;
        }
        // DESIGN-01: no command runs in the middle of a drag (Escape cancels it).
        if self.designer.drag.is_some() && key != VirtualKey::ESCAPE {
            args.key = None;
            return;
        }
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let shift = args.shift.contains(ShiftKey::Shift);
        // Delphi / Lazarus: an arrow selects the neighbor, Ctrl+arrow moves
        // a pixel, Ctrl+Shift+arrow a grid step, Shift+arrow resizes.
        let dir = match key {
            VirtualKey::LEFT => Some((-1, 0)),
            VirtualKey::RIGHT => Some((1, 0)),
            VirtualKey::UP => Some((0, -1)),
            VirtualKey::DOWN => Some((0, 1)),
            _ => None,
        };
        if let Some((dx, dy)) = dir {
            let grid = Size::new(self.designer.grid.cx.max(1), self.designer.grid.cy.max(1));
            // (The least step is a cell on a cell screen, a pixel elsewhere.)
            let unit = cells(app.metrics()).unwrap_or(Size::new(1, 1));
            match (ctrl, shift) {
                (true, true) => self.move_selection_run(app, dx * grid.cx, dy * grid.cy, true),
                (true, false) => self.move_selection_run(app, dx * unit.cx, dy * unit.cy, true),
                (false, true) => self.resize_selection_run(app, dx * unit.cx, dy * unit.cy, true),
                (false, false) => self.select_neighbour(app, dx, dy),
            }
            // A nudge shows what the selection lines up with until the key
            // is let go.
            if (ctrl || shift) && !self.designer.locked && self.designer.drag.is_none() {
                self.show_nudge_guides(app, !ctrl);
            }
            args.key = None;
            return;
        }
        let handled = match key {
            VirtualKey::TAB => {
                self.select_sibling(app, !shift);
                true
            }
            VirtualKey::DELETE => {
                self.designer.last_error = None;
                self.delete_selection(app);
                if let Some(mut why) = self.designer.last_error.clone() {
                    ccl::fire!(self.on_refused, app, self, &mut why);
                }
                true
            }
            VirtualKey::ESCAPE => {
                self.designer.pending_class = None;
                if let Some(drag) = self.designer.drag.take() {
                    // Back where the drag started: nothing of it was
                    // recorded for undo or marked as a modification.
                    match drag {
                        Drag::Move { orig, .. } => {
                            for (id, r) in orig {
                                if let Some(c) = app.control_mut(id) {
                                    c.ctl_mut().set_bounds_rect(r);
                                }
                            }
                        }
                        Drag::Resize { target, orig, .. } => {
                            if let Some(c) = app.control_mut(target) {
                                c.ctl_mut().set_bounds_rect(orig);
                            }
                        }
                        Drag::NonVisual { id, orig, .. } => {
                            if let Some(c) = app.get_dyn_mut(id) {
                                c.base_mut().set_design_position(orig);
                            }
                        }
                        _ => {}
                    }
                    self.designer.clear_guides();
                    self.designer.last_drag = None;
                    app.sync();
                    self.track_root(app);
                    self.repaint_design(app);
                    self.ctl.invalidate();
                }
                // Escape selects the parent, as in Delphi.
                if let Some(sel) = self.designer.selected()
                    && sel != self.root()
                {
                    let parent = app
                        .control(sel)
                        .and_then(|c| c.ctl().parent())
                        .unwrap_or_else(|| self.root());
                    self.select_one(app, parent);
                }
                true
            }
            VirtualKey(0x5A) if ctrl && shift => {
                self.redo(app);
                true
            }
            VirtualKey(0x5A) if ctrl => {
                self.undo(app);
                true
            }
            VirtualKey(0x59) if ctrl => {
                self.redo(app);
                true
            }
            VirtualKey(0x41) if ctrl => {
                self.select_all(app);
                true
            }
            _ => false,
        };
        if handled {
            args.key = None;
        }
    }
    fn key_up(&mut self, app: &mut App, args: &mut KeyArgs) {
        ccl::fire!(self.ctl.on_key_up, app, self, args);
        self.designer.nudge_run = None;
        let Some(key) = args.key else { return };
        if key == VK_ALT && self.designer.drag.is_some() {
            // Alt let go: the guides and the grid again.
            if let Some((p, _)) = self.designer.last_drag {
                self.apply_drag(app, p, args.shift.without(ShiftKey::Alt));
            }
        } else if self.designer.nudge_guides && self.designer.drag.is_none() {
            self.designer.clear_guides();
            self.ctl.invalidate();
        }
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, _info: &PaintInfo) {
        // Transparent: only the marks.  (Native widgetsets show the marks
        // as separate windows and never paint the surface.)
        let full = c.character_cell().is_none();
        let font = guides::label_font();
        let marks = {
            let c: &dyn Canvas = &*c;
            self.marks_measured(app, full, cells(c), cells(c).is_some(), &|text| {
                let (w, h) = (c.text_width(text, &font), c.text_height(&font));
                Size::new(
                    w + 2 * guides::LABEL_PADDING.0,
                    h.max(1) + 2 * guides::LABEL_PADDING.1,
                )
            })
        };
        self.paint_cell_extras(app, c);
        for m in marks {
            m.paint(c);
        }
    }
}

impl DesignSurface {
    /// On a cell screen: the selected controls tinted, and the non-visual components as named boxes in a row below
    /// the form's frame.
    fn paint_cell_extras(&self, app: &App, c: &mut dyn Canvas) {
        if cells(c).is_none() {
            return;
        }
        let root = self.root();
        for id in self.designer.selection.iter().filter(|i| **i != root) {
            if app
                .control(*id)
                .is_some_and(|f| f.ctl().children().is_empty())
            {
                let tint = if self.designer.selected() == Some(*id) {
                    ccl::styles::tokens::current().accent
                } else {
                    ccl::styles::tokens::current().text_muted
                };
                let (r, cell) = (bounds_in_root(app, root, *id), cells(c).unwrap_or_default());
                // A control of a few rows is tinted all over, a larger one along its edge.
                if r.height() <= 3 * cell.cy && r.width() <= 24 * cell.cx {
                    c.tint_cells(r, tint);
                } else {
                    c.tint_cells(Rect::new(r.left, r.top, r.right, r.top + cell.cy), tint);
                    c.tint_cells(
                        Rect::new(r.left, r.bottom - cell.cy, r.right, r.bottom),
                        tint,
                    );
                    c.tint_cells(Rect::new(r.left, r.top, r.left + cell.cx, r.bottom), tint);
                    c.tint_cells(Rect::new(r.right - cell.cx, r.top, r.right, r.bottom), tint);
                }
            }
        }
        let font = Font::default();
        for (id, r) in non_visual_boxes(app, root, cells(c)) {
            let Some(comp) = app.get_dyn(id) else {
                continue;
            };
            let (back, text) = if self.designer.is_selected(id) {
                (Color::HIGHLIGHT, Color::HIGHLIGHT_TEXT)
            } else {
                (Color::BTN_FACE, Color::BTN_TEXT)
            };
            c.fill_rect(r, back);
            c.text_rect(
                r,
                comp.name(),
                &font,
                text,
                Alignment::Center,
                TextLayout::Center,
            );
        }
    }
}

/// Finds the design surface attached to `root`, if any.
pub fn surface_for(app: &App, root: ComponentId) -> Option<Handle<DesignSurface>> {
    app.registry
        .all_of::<DesignSurface>()
        .into_iter()
        .find(|h| {
            app.get::<DesignSurface>(*h)
                .is_some_and(|s| s.designer.root == root)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// DESIGN-06: the undo steps are bounded by size, and a no-op edit adds none.
    #[test]
    fn undo_history_is_bounded_by_size() {
        let mut d = Designer::new(ComponentId::placeholder());
        // Five steps of a bit over a quarter of the cap: the cap is passed, one step at a time.
        for i in 0..5u8 {
            d.push_checkpoint(String::from((b'a' + i) as char).repeat(UNDO_BYTES / 4 + 1));
        }
        assert!(d.undo.len() < 5, "the oldest steps went");
        let total: usize = d.undo.iter().map(String::len).sum();
        assert!(total <= UNDO_BYTES, "{total}");
        assert!(d.can_undo());
        // The same state again is not a new step; aborting it keeps the real one.
        let n = d.undo.len();
        let last = d.undo.last().cloned().unwrap();
        d.push_checkpoint(last.clone());
        assert_eq!(d.undo.len(), n);
        assert_eq!(d.abort_checkpoint(), Some(last));
        assert_eq!(d.undo.len(), n);
    }

    /// A failed edit leaves undo and redo as they were.
    #[test]
    fn a_failed_edit_keeps_redo() {
        let mut d = Designer::new(ComponentId::placeholder());
        // Edit A: "a0" -> "a1".
        d.push_checkpoint("a0".into());
        // Undo it (what `DesignSurface::undo` does to the stacks).
        let back = d.undo.pop().unwrap();
        d.checkpoint_taken = None;
        d.redo.push("a1".into());
        assert_eq!(back, "a0");
        // An edit that fails.
        d.push_checkpoint("a0".into());
        assert!(!d.can_redo());
        assert_eq!(d.abort_checkpoint().as_deref(), Some("a0"));
        assert!(!d.can_undo());
        assert_eq!(d.redo, ["a1"]);
        // A full undo stack gets its oldest step back too.
        d.undo = (0..100).map(|i| i.to_string()).collect();
        d.push_checkpoint("x".into());
        assert_eq!((d.undo.len(), d.undo[0].as_str()), (100, "1"));
        assert_eq!(d.abort_checkpoint().as_deref(), Some("x"));
        assert_eq!(
            (d.undo.len(), d.undo[0].as_str(), d.undo[99].as_str()),
            (100, "0", "99")
        );
        assert_eq!(d.redo, ["a1"]);
    }
}
