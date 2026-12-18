# Layout managers for CCL: design proposal

Status: design; phase 0 implemented 2026-10-28 (see Decisions). Author lane: layout managers.
Prototype: `~/code/layout-proto` (standalone flex engine, 12 tests passing; see section 10).
Source references are to `~/code/RustStudio` as of 2026-10-27.

Contents: 1 Current system, 2 Proposed model, 3 Device independence, 4 Android/iOS fit,
5 Designer support, 6 Migration and compatibility, 7 Testing, 8 Phased plan and open
decisions, 9 Comparison with other systems, 10 Prototype findings.

## Decisions (2026-10-28)

The open decisions of section 8 were settled with the recommendations given there:

| # | Decision |
|---|---|
| D1 | Unit base per form: `DesignDensity` `dd96` (desktop, default) or `dd160` (mobile). |
| D2 | `Layout` lives on every container, through `ControlExt` (no new classes). |
| D3 | `Align`/`Anchors` stay the model for `lyNone`, unchanged. |
| D4 | Overlay and Dock are part of phase 1 (not phase 0). |
| D5 | Constraint layout is postponed until after Grid. |
| D6 | Attached properties are strategy-named (`Flex.Grow`, `Grid.Row`). |
| D7 | Live logical RTL mirror inside strategies; `lyNone` keeps the one-shot flip. |
| D8 | Responsive at window level and container level. |
| D10 | `measure` is opt-in per class (default: current size). |
| D11 | Accessibility order = child order by default (`aoChild`). |

D9 and D12 keep their recommendations.

### Phase 0 status and size budget

Phase 0 (no behavior change) landed 2026-10-28:

- Golden tests of the legacy engine: `tests/suite/layout_golden.rs` with `tests/data/layout_golden/*.txt`
  (13 scenarios: every `Align` value, hidden/spacing/constraints, nested bevels, all anchor combinations,
  `AnchorSide`, `ChildSizing` modes, FlowPanel, GridPanel, StackPanel, UniformGrid, Viewbox, CardPanel; each at
  five sizes, plus the `.rfm` stream of the form). They were generated before any engine change and must pass
  before and after every later one; regenerate only on purpose with `UPDATE_GOLDEN=1`.
- Protocol: `src/layout/protocol.rs` (`Avail`, `Desired`, `Insets`, `LayoutStrategy`, `MeasureCx`, `ArrangeCx`,
  the `Layout` enum with only `lyNone`), default `Control::measure`/`Control::arranged`, `Dirty::MEASURE`.
- Engine: `src/layout/engine.rs` (feature `layout-core`): a container with a strategy is arranged by it; a pass
  is dropped when its signature (client rect, child bounds/margins/constraints, RTL) is unchanged, so the echo of
  its own `set_bounds` does not loop; `App::invalidate_measure` coalesces. `stats()` counts passes.
- Services: `src/layout/services.rs` (`Density`, `WindowInsets` + provider hook, `Configuration`,
  `App::update_configuration` firing `OnConfigurationChanged` only on a real change). Nothing calls
  `update_configuration` yet (phase 4).
- Properties in `ControlExt` (streamed only when non-default): `Layout`, `DesignDensity`, `OnConfigurationChanged`.
  They appear in the inspector of every control like the other extension properties (a filter by container
  class is a phase 1 inspector task).

Cargo features: `layout-core` (default on), and `layout-stack`, `layout-flex`, `layout-dock`, `layout-overlay`,
`layout-grid`, `layout-constraint`, `layout-responsive` (declared, empty, each implies `layout-core`);
`layout-all` enables them all.

**Size budget.** Measured on dn1 with `examples/size-baseline` (`lean` = the smallest real program, `full` =
every class registered), profile `release-fast`, CCL without features, bytes:

| Build | lean | full |
|---|---|---|
| before phase 0 | 2,037,592 | 5,169,600 |
| phase 0, `layout-core` off | 2,039,328 (+1.7 KB) | 5,179,160 (+9.5 KB) |
| phase 0, `layout-core` on | 2,047,568 (+10.0 KB, +0.49%) | 5,187,656 (+18.1 KB, +0.35%) |

Budget: `layout-core` stays under +12 KB on `lean` and +24 KB on `full`; a strategy feature should stay under
+8 KB (Stack, Dock, Overlay), +16 KB (Flex), +24 KB (Grid); re-measure with the same programs and profile
after every layout phase and record the numbers here. Rules that keep it: no generic code in default `Control`
methods (use non-generic helpers such as `default_measure`), do not link the extension-slot installer from
the engine, no strategy code outside its feature.

---

## 1. The current system

### 1.1 How it works today

**Entry point.** `layout::align_controls(app, parent)` (`src/layout.rs`) is a free function over
the registry, run from `App::sync_pass` (`src/app.rs` ~2700). It runs for every parent in
`pending_layout` plus every control whose `dirty` has `Dirty::LAYOUT`.

**Triggers** (all funnel into `request_align(parent)` or `Dirty::LAYOUT`):
- a control's bounds change (sync pass: `Dirty::BOUNDS` requests the parent's align, and, if
  the parent is `AutoSize`, marks it `Dirty::CONTENT`);
- a control's visibility changes; a child is added/removed (`set_parent`, destroy);
- a container is resized (`sized` sets `LAYOUT` on itself, so its children re-align);
- setters of layout properties (`mark_dirty(Dirty::LAYOUT)`), `FlipChildren`/`apply_bidi`,
  i18n locale switches.
The sync pass loops up to 32 rounds until no layout request and no dirty control remains.

**What one `align_controls` does, in order:**
1. If the container class overrides `Control::layout_children(client, children)`, that
   decides everything (FlowPanel, GridPanel, StackPanel, UniformGrid, and a few others) and
   the function returns.
2. Else if `ChildSizing.Layout != None` and `ControlsPerLine > 0`, the `ChildSizing` grid
   (`grid_layout`): equal-ish cells from the children's *current sizes*, with
   `Enlarge*/Shrink*` = `Anchor | SameSize | Homogenous | Scale`, `HorizontalSpacing`,
   `VerticalSpacing`, `LeftRightSpacing`, `TopBottomSpacing`.
3. Else Lazarus order: `alTop`, `alBottom`, `alLeft`, `alRight` (each group sorted by current
   position, so *design position decides order*; bottom/right sort from the far edge), then
   `alClient` takes what is left. `BorderSpacing` (Left/Top/Right/Bottom/Around) is the
   child's margin; `Constraints` clamp via `SizeConstraints::apply` (0 = unconstrained).
   Hidden controls are skipped, except pages of a deck (`aligned_while_hidden`).
4. Then `alNone/alCustom` controls with `Anchors`: two passes. Plain anchors keep their
   design distance to the parent edge using `base_bounds = (rect, client size)` recorded at
   the last layout (so anchors are *incremental deltas*, not constraints). `AnchorSide*`
   (control + `asrTop/asrBottom/asrCenter`) glue to siblings; a single glue keeps the size
   unless the opposite anchor is parent-relative (then it stretches).

**Auto-size.** `layout::auto_size` applies `Control::preferred_size(metrics)` for leaf
controls (captions, buttons) and, for containers without one, the *union of the children's
current bounds* plus spacing/insets. There is no measure pass: containers do not ask
children "how big would you like to be at width W". Labels' wrapped height-for-width is not
visible to layout.

**Per-child layout data today.** Three mechanisms:
- **Fields on the child**: `Align`, `Anchors`, `AnchorSide*`, `BorderSpacing`, `Constraints`,
  `Left/Top/Width/Height` (design position doubles as layout data for alTop/alLeft order).
- **Fields on the container**: `ChildSizing`.
- **A name-keyed collection on the container**: `FlowPanel.ControlCollection` and
  `GridPanel.ControlCollection` hold `ControlItem{Control, Column, Row, ColumnSpan, RowSpan,
  WrapAfter}` (`src/panels.rs`). Items bind child names to ids on `loaded`, on child-list
  changes and on idle (`pending`), then `mark_dirty(LAYOUT)`. Cell alignment inside a grid
  cell is inferred from the child's `Align`/`Anchors` (`CellAlign`). There is no real
  attached-property mechanism; this is the Delphi `TControlCollection` pattern.

**Existing strategy-like containers** (all `layout_children`, all use each child's *current*
size as its preferred size; margins = child `BorderSpacing`):

| Class | File | What it does | Gaps |
|---|---|---|---|
| `FlowPanel` | `src/panels.rs` | 8 `FlowStyle`s, `AutoWrap`, `WrapAfter` per child | no gap, no alignment of items in a line, no grow, lines are not aligned/justified |
| `GridPanel` | `src/panels.rs` | `ColumnCollection/RowCollection` of `Absolute/Percent/Auto`, spans, `ExpandStyle` | no star-with-min/max, auto ignores spanning children, no gaps, cell alignment via Align/Anchors hack |
| `StackPanel` | `src/pairsplitter.rs` | horizontal/vertical, `Spacing`, cross-axis positioning incl. Fill | no grow along the stack, no wrap |
| `UniformGrid` | `src/uniformgrid.rs` | equal cells, `Rows/Columns/FirstColumn` | fine as is |
| `Viewbox` | `src/viewbox.rs` | scales children by rewriting bounds and font sizes (not a transform) | designer never scales; scaling is bounds rewriting on idle |
| Decks | `cardpanel.rs`, `pagelist.rs`, `wizard.rs`, `navpane.rs` | one page visible; pages are `alClient` children | `aligned_while_hidden` special case |
| `SplitView`, `NavigationPane`, `CategoryPanel(Group)`, `CaptionPanel`, `ButtonPanel`, `TabBar`, `ControlList` | various | hamburger pane (docked or overlay), Outlook bar, accordion, virtualized rows | these are the seeds of mobile navigation (section 4) |

**DPI** (`src/dpi.rs`, `docs/src/guides/dpi.markdown`): all geometry (bounds,
`BorderSpacing`, constraints, `.rfm`) is **logical pixels at 96 PPI**; fonts are points. The
widgetset maps logical to device pixels per window at the monitor's DPI (Win32 per-monitor
v2; GTK scale factor). `PixelsPerInch`/`Scaled` in a file rescales old designs to 96 on
load; `App::form_ppi`, `change_scale`, `scale_for_ppi`, `On(Before|After)MonitorDpiChanged`
exist. `Widgetset::text_scale_factor()`, `dark_mode()`, `high_contrast()`, `work_areas()`,
`monitors()` (with `work_area`, `pixels_per_inch`) exist. Layout never sees device pixels.

**RTL** (`src/i18n/bidi.rs`): `BiDiMode=bdRightToLeft` *physically mirrors* the tree once
(`flip_children`: alLeft<->alRight, akLeft<->akRight, positions from the other side,
`AnchorSide`s swapped) and remembers what it did so it can undo it. There are no logical
start/end edges.

**Accessibility** (`src/access/`): the UIA/AT-SPI tree is built from `ctl().children()`
order (child/z order); tab order is a separate property (`tab_order`). Nothing relates
either to the visual order, which for Flex/Grid will often differ from child order.

**Designer** (`ide/core/src/designer/mod.rs`, `editors2/gridpanel.rs`, `editors2/collection.rs`):
`drop_parent` picks the target container; after a drop in a grid panel,
`editors2::gridpanel::placed` writes a `ControlItem` for the cell under the pointer; the
GridPanel paints dotted cell lines at design time; collection editors edit
`ControlCollection`/`ColumnCollection`/`RowCollection`. Align/anchors are edited via the
property grid and the Layout category (`src/reflect.rs` ~650: Align, Anchors, AnchorSide*,
AutoSize, BorderSpacing, Constraints, ChildSizing). The gallery has a "Layout" group (Layout
Panels, Containers, Navigation, Command Panels pages in `ide/core/src/designer/gallery.rs`).

**Widgetsets.** Native backends (win32, gtk, qt) position real child windows from the
bounds the layout pass sets (`sync_control` with `Dirty::BOUNDS`); the text backend is
headless/character cells. Layout is therefore backend-independent already: it only produces
integer bounds. A custom-drawn winit+Skia backend fits this unchanged (and is cheaper: no
window moves).

### 1.2 What works well (keep)

- One integer, logical-pixel coordinate space; layout independent of backend.
- `layout_children` is already a strategy hook (per container class).
- Lazarus anchors/AnchorSide are rich and familiar to the target audience; `.rfm` files
  using them are the compatibility contract.
- `ExtSlot`/`ControlExt` (`src/ctlext.rs`, `src/reflect.rs` ~815) already lets a property
  group be added to *every* control at zero cost to programs that do not use it, stream
  as ordinary properties, show in the inspector, and be reached by `set_prop`. This is
  the natural vehicle for attached properties (2.4).

### 1.3 What does not work or is missing

1. No measure pass: containers cannot ask a child for its desired size given available
   space. Consequences: no height-for-width (wrapped labels), no content-driven sizing of
   containers except "union of current bounds", no flex/shrink semantics.
2. Layout class = container class. FlowPanel/GridPanel/StackPanel are `Panel` subclasses;
   you cannot give a `GroupBox`, `ScrollBox`, `Frame` or a `Form` a flow/grid layout, and a
   panel cannot switch layout at run time (needed for responsive).
3. No flex semantics (grow/shrink/basis, justify, align-content), no gap property in
   Flow/Stack, no `Order`.
4. No constraint/relative layout beyond AnchorSide (no chains, bias, guidelines, ratio,
   barriers, percent).
5. Sizing vocabulary is limited to Absolute/Percent/Auto; no `*` weights with min/max.
6. Per-child data is name-keyed in the parent and bound on idle, so it lags a frame, breaks
   on rename (needs fix-up), and is invisible in the child's own property grid.
7. No responsive rules, no size classes, no orientation/size-class events.
8. No insets/safe area; no IME inset; the only desktop analog is `work_area`.
9. No logical start/end (RTL is a one-shot physical mirror, so a strategy cannot be mirrored
   "live" and a responsive switch of layout would have to re-mirror).
10. DPI model assumes a 96-PPI baseline; there is no dp/sp, density bucket or touch-size
    concept (`text_scale_factor` exists but layout does not consume it).
11. Perf notes found while reading (not bugs, but they bound the design): `align_controls`
    uses `visible.contains` inside the filters (O(n^2) in children per pass); `sync_pass`
    scans the whole registry each round for dirty controls; a child's bounds change always
    re-requests its parent (no "size unchanged since last arrange" cut-off beyond
    `set_bounds` equality). Fine for hundreds of children, not for 10k.

---

## 2. The proposed model

### 2.1 Principles

1. **Additive.** `Layout = lyNone` (default) is exactly today's Align/Anchors/ChildSizing/
   absolute behavior. Nothing changes for a form that never mentions `Layout`.
2. **Strategy, not subclass.** A container gets a layout *strategy object*; the existing
   panel classes become thin wrappers that install a strategy and keep their property
   names.
3. **Measure then arrange**, both optional with defaults that reproduce today's behavior.
4. **Attached properties** for per-child data, streamed on the child, no name-keyed
   collections for new strategies.
5. **Logical (start/end) edges** inside strategies; RTL handled by the strategy, not by a
   tree flip, when the container has a strategy.
6. Same integer logical pixels everywhere; fractional only inside the solver (weights).

### 2.2 API sketch (Rust)

```rust
// src/layout/mod.rs  (today's src/layout.rs becomes layout/legacy.rs + re-exports)

/// What a parent tells a child: None = unconstrained on that axis.
#[derive(Clone, Copy, Default)]
pub struct Avail { pub w: Option<i32>, pub h: Option<i32> }

/// Measure result. `baseline` is distance from the top of the box to the first text baseline.
pub struct Desired { pub size: Size, pub baseline: Option<i32> }

/// New, default-implemented methods on `Control` (no existing control changes):
trait Control {
    /// Desired size within `avail` (min/max/aspect applied by the engine, not here).
    /// Default: `preferred_size(metrics)` if any, else the current size
    /// (so un-migrated controls behave exactly as today).
    fn measure(&self, app: &App, avail: Avail) -> Desired { /* default as above */ }
    /// Called after the engine set bounds: wrapped text re-flows, a container with a
    /// strategy arranges its children (the engine calls this, controls do not recurse).
    fn arranged(&mut self, app: &mut App, bounds: Rect) {}
}

pub trait LayoutStrategy: std::fmt::Debug {
    fn kind(&self) -> LayoutKind;                       // for streaming & the designer
    fn measure(&self, cx: &mut MeasureCx, avail: Avail) -> Desired;
    fn arrange(&self, cx: &mut ArrangeCx, content: Rect);   // set a rect per child
    /// Attached properties this strategy reads from children (for the inspector,
    /// the streaming namespace, and lint "child property ignored by parent layout").
    fn child_props(&self) -> &'static [ChildPropDef];
    fn designer(&self) -> Option<&dyn StrategyDesigner> { None }  // drop indicators, handles
}

pub struct ChildRef<'a> {
    pub id: ComponentId, pub visible: bool,
    pub margin: Insets, pub constraints: SizeConstraints,    // from BorderSpacing/Constraints
    pub data: &'a ChildLayoutData,                           // attached properties (2.4)
    pub index: usize,
}
impl MeasureCx { fn children(&self) -> &[ChildRef]; fn measure_child(&mut self, i: usize, a: Avail) -> Desired;
                 fn rtl(&self) -> bool; fn density(&self) -> Density; }
impl ArrangeCx { fn children(&self) -> &[ChildRef]; fn measure_child(..); fn place(&mut self, i: usize, r: Rect); fn rtl(&self) -> bool; }

// Container side (stored in a ControlExt slot: zero cost when unused):
impl ControlExt { fn layout(&self) -> &LayoutSpec; }       // LayoutSpec { kind, strategy: Option<Box<dyn LayoutStrategy>>, padding }
```

**Strategies** (value types with defaults; each is `Debug + Clone`, all properties
published):

```rust
Stack   { orientation, spacing, align: CrossAlign /*Start|Center|End|Fill|Baseline*/, wrap_content: bool }
Flex    { direction: Row|RowReverse|Column|ColumnReverse, wrap: No|Wrap|WrapReverse,
          gap: (main, cross), justify: Start|End|Center|SpaceBetween|SpaceAround|SpaceEvenly,
          align_items: Start|End|Center|Stretch|Baseline, align_content: .. }
Flow    { style: FlowStyle, auto_wrap, gap }                      // = FlowPanel semantics
Grid    { rows: Vec<Track>, cols: Vec<Track>, row_gap, col_gap, auto_flow }   // Track = Fixed|Auto|Star(w,min,max)
Uniform { rows, columns, first_column, gap }                      // = UniformGrid
Dock    { last_child_fill: bool, gap }                            // WPF DockPanel (children carry Dock.Edge)
Overlay { default_align }                                         // children stacked in Z, each aligned
Constraint { guidelines, barriers, chains in children }           // ConstraintLayout-like
Responsive { variants: Vec<Variant> }                             // 2.8
```

`Track` parsing for `.rfm`: `'auto,*,2*'`, `'120,*'`, `'*(min=80),3*'` (details 2.6).

### 2.3 Container property and `.rfm` form

`Layout` is an enum property on any container control (Panel, GroupBox, ScrollBox, Frame,
Form, Card/Page): `lyNone` (default, today's behavior), `lyStack`, `lyFlex`, `lyFlow`,
`lyGrid`, `lyUniform`, `lyDock`, `lyOverlay`, `lyConstraint`, `lyResponsive`. The strategy's own
settings stream as dotted properties under `Layout.` (the format already streams dotted
sub-properties such as `BorderSpacing.Left`, `ChildSizing.*`, `AnchorSideLeft.Control`).
`Layout` must be written before `Layout.*`; the streamer emits in that order, the loader
keeps unknown dotted properties until the kind is known (same trick as `ExtSlot`).

```
object Toolbar1: Panel
  Align = alTop
  Height = 56
  Padding.Left = 16          // new: container padding (see 2.9)
  Layout = lyFlex
  Layout.Direction = fdRow
  Layout.Gap = 8
  Layout.AlignItems = faCenter
  Layout.Justify = fjStart
  object Title: Label
    Caption = 'Inbox'
    Flex.Grow = 1            // attached, namespace = strategy that reads it
  end
  object SearchBtn: Button
    Caption = 'Search'
  end
end
```

Naming: container properties live under `Layout.`; **child (attached) properties live
under the name of the strategy that reads them** (`Flex.Grow`, `Grid.Row`, `Dock.Edge`,
`Constraint.Left`, `Overlay.Align`, `Stack.Align`). This follows WPF's `Grid.Row`, avoids the
`Layout.Grow` vs `Layout.Direction` clash (parent vs child under the same prefix), and
lets one child carry data for several strategies at once, which `Responsive` needs
(a child can have both `Flex.Grow` and `Grid.Row`; only the active one is read).

If the user prefers the shorter `Layout.Grow` on children, it is a one-line alias in the
streamer; the recommendation stays strategy-named (open decision D6).

### 2.4 Per-child (attached) properties

**Storage**: a `ChildLayoutData` struct in a `ControlExt` slot of the *child* (same
mechanism as `AccessibleName`): zero cost for controls with none; installed on first set;
published as ordinary properties named `Flex.Grow` etc. via a new `@attached` entry in the
`published!` macro (or hand-written `Reflect` like `ControlItem` today). Setters
`mark_dirty(Dirty::LAYOUT)` on the **parent** (the existing child-bounds trigger already
does this; setters call `app.request_align(parent)`).

```rust
pub struct ChildLayoutData {
    pub flex:    Option<FlexChild>,      // grow: f32 = 0, shrink: f32 = 1, basis: Basis = Auto, align_self: Option<Align>, order: i32 = 0
    pub grid:    Option<GridChild>,      // row, column, row_span, col_span, h_align, v_align (None = Fill)
    pub dock:    Option<DockChild>,      // edge: Left|Top|Right|Bottom|Fill
    pub overlay: Option<OverlayChild>,   // h_align, v_align
    pub constraint: Option<ConstraintChild>,   // left/right/top/bottom/centerX/centerY/baseline: AnchorRef, bias, chain, ratio, percent
    pub stack:   Option<StackChild>,     // align_self
    pub min_size/max_size: handled by the existing Constraints (not duplicated)
}
```

Value syntax for references (strings are parsed once at load; invalid ones are reported
by `rfm_assist::lint`):

```
Grid.Row = 2
Grid.ColumnSpan = 2
Grid.Align = 'fill'                       // or 'start end' (h v)
Flex.Basis = '30%'                        // '120' (lpx) | '30%' | 'auto'
Constraint.Left   = 'Parent.Left+8'       // '<Name|Parent|guide:Name>.<Edge>[+-px]'
Constraint.Right  = 'Parent.Right-8'
Constraint.Top    = 'Title.Bottom+4'
Constraint.CenterX = 'Parent'
Constraint.WidthPercent = 50
Constraint.Ratio = '16:9'
```

**Migration of the name-keyed collections**: for `FlowPanel`/`GridPanel` the
`ControlCollection` stays as the *file format* (load unchanged) but is translated on load
into attached data (`Grid.Row/Column/...`, `Flow.WrapAfter`); saving writes the
`ControlCollection` form for those two classes (so existing files round-trip byte-for-byte
modulo the usual normalization) and the attached form for the new `Layout = lyGrid`.
Rename fix-ups disappear for the new form because the data lives on the child.

### 2.5 Measure/arrange protocol and incremental introduction

```
layout(root, available):
  measure(node, avail) -> desired      // bottom-up, memoized by (avail, version)
  arrange(node, rect)                  // top-down, sets bounds, calls arranged()
```

- **Pass over a subtree only when it has a strategy**; `lyNone` containers keep running
  `align_controls` verbatim. A strategy container is, to its own parent, just a control:
  its `measure` is the strategy's measure; its `arranged` runs the strategy's arrange. So
  strategy containers nest freely inside legacy containers and the reverse.
- **Default `measure`** of a control = `preferred_size()` or current size; so the Flex
  `Basis=Auto` of an un-migrated `Button` is its current width. Labels (and later Edit,
  Memo, CheckBox, ...) override `measure` to honor `Avail.w` (wrap, height-for-width). This
  can be done class by class, opt-in, no flag day.
- **Where it runs**: inside `sync_pass`, replacing `align_controls(parent)` for strategy
  containers by `layout::run(app, root_of_dirty_subtree)`. Start from the *topmost*
  dirty strategy ancestor whose desired size can change (a child whose measure result
  changed marks ancestors `MEASURE`-dirty up to the first ancestor whose size is fixed by
  its own parent: stop there). Two dirty bits, `Dirty::MEASURE` (desired size may have
  changed) and the existing `Dirty::LAYOUT` (children need arranging); `Dirty::BOUNDS` of a
  child no longer requests parent align if the bounds were set by the layout engine itself
  (`set_bounds_from_layout` suppresses the echo: avoids the current "child moved -> parent
  re-aligns" loop).
- **Caching**: each strategy container caches `(avail, children_version) -> Desired`.
  `children_version` is a counter bumped by child add/remove/visibility, attached-property
  setters, text/font/DPI/density changes of a child (these already set `Dirty::TEXT|FONT|
  CONTENT`). A resize that only changes the *arrange* rect reuses measures when they
  were unconstrained on that axis (the common case for fixed/auto items).
- **Complexity**: measure O(n) per container per distinct `avail`; arrange O(n); Flex wrap
  O(n); Grid O(n + r + c) (spanning auto tracks O(spans)); Constraint O(n + e) with a
  topological pass per axis (chains handled by a small linear solve; cycles detected and
  reported, falling back to design positions). Wrapping flex can re-measure each child
  once per distinct main size (prototype: 1000 wrapped children arrange in ~80 us, section 10).
- **Thrash control**: a flex row of labels that wrap needs measure(width)->height->parent
  height->grandparent width... The protocol bounds this: each container is measured with
  at most two `Avail` shapes per pass (unconstrained, then constrained on the cross axis
  once the main size is known); the sync pass's existing 32-round cap remains as the
  backstop, and a debug counter reports containers that need more than 3 rounds.
- **Scrolling containers**: `ScrollBox` with a strategy measures its child content with
  `Avail{ h: None }` (vertical scroll) and arranges into the virtual extent. Virtualized
  containers (`ControlList`, grids, tree) keep their own layout and expose `measure` as
  "intrinsic width = column widths, height = row count x row height" without
  instantiating rows. A `VirtualizingLayout` trait hook (`item_range_for(viewport)`) is
  reserved for a later `ItemsHost` and not designed here.
- **Min/max**: `Constraints` (min/max w/h, 0 = none) apply after measure, as today, plus
  aspect ratio for Constraint/Overlay. Margins = `BorderSpacing` (kept; it is already
  per-child and designer-editable); container **padding** is new: `Padding` exists in the
  Layout property category in `reflect.rs` already ("Margins", "Padding" are listed), the
  strategy reads it; `ChildSizing.*Spacing` map to padding/gap for `lyNone` unchanged.
- **Baseline alignment**: `Desired.baseline` (Label, Edit, Button, ComboBox report their
  text baseline); Stack/Flex `AlignItems = baseline` aligns the first baselines in a line.
- **Start/end and RTL**: strategies compute in logical coordinates (main-start/cross-start)
  and the engine mirrors horizontal results when `rtl`. For strategy containers
  `apply_bidi` does **not** flip the children (the engine mirrors live; changing
  `BiDiMode` just re-arranges). Legacy containers keep the current one-shot flip.
  Property names: `Layout.Direction` uses `Row` = inline direction (start->end); RowReverse
  flips it. Constraint uses `Start/End` aliases: `Constraint.Start = 'Parent.Start+8'`
  (`Left/Right` remain accepted and fixed to physical sides).
- **Text wrapping**: `Avail.w` flows into `Label.measure`, giving height-for-width; the
  engine re-measures a child only if its main/width changed since the last arrange.

### 2.6 Strategy semantics (what each means, how it maps)

**Stack** (new, simple, the 80% case). `Orientation`, `Spacing`, `Align`
(Start/Center/End/Fill/Baseline), children keep their measured size along the stack;
cross-axis fill. Re-expression of `StackPanel`: the class stays, `Orientation`, `Spacing`,
`HorizontalPositioning`, `VerticalPositioning` remain its published properties and map to
`Stack{..}`; its `layout_children` calls the same shared solver. A `Stack` with
`Flex.Grow` on a child is not supported (use Flex); keeps the mental model simple.

**Flex** (genuinely new). CSS flexbox subset as in the prototype: `Direction`, `Wrap`,
`Gap`, `Justify`, `AlignItems`, `AlignContent`; child `Grow`, `Shrink`, `Basis`, `AlignSelf`,
`Order`, margin = `BorderSpacing`, min/max = `Constraints`. Integer distribution with
cumulative rounding (sums exact, no drift). `FlowPanel` is a Flex with `Wrap`, but its
`FlowStyle` (8 combinations incl. bottom-up) and `WrapAfter` keep their class
(`Flow` strategy), because `WrapAfter` forced breaks and `FlowStyle` reversals are not
flexbox.

**Flow.** `FlowPanel` verbatim (existing `flow_with_breaks` kept as the solver) plus
`Gap` and per-line `AlignItems` as optional extras. Class name, `FlowStyle`, `AutoWrap`,
`ControlCollection` unchanged.

**Grid** (XAML-style). `Rows`/`Columns` as track lists; `.rfm`:

```
Layout = lyGrid
Layout.Columns = 'auto,*,2*'         // string form, parsed to Vec<Track>
Layout.Rows = '48,*,auto'
Layout.ColumnGap = 8
Layout.RowGap = 8
```
Track grammar: `N` (fixed lpx), `auto`, `*`, `N*` (weight), optional `(min=,max=)`. Sizing order
(WPF-compatible): fixed -> auto (children spanning only auto/fixed tracks) -> star share of the
rest, clamped by min/max with re-distribution; auto tracks spanned by a star track are
sized from the remaining need; spanning children enlarge spanned tracks proportionally.
`GridPanel` keeps `ColumnCollection/RowCollection` of `Absolute/Percent/Auto` and
`ControlCollection`; internally it converts to tracks (`Percent` -> star weights,
`Absolute` -> fixed, `Auto` -> auto) and uses the same solver, with the existing tests as
golden regression (`panels.rs` tests must pass unchanged). Improvement for free: its Auto
tracks use `measure` instead of current size.

**Uniform.** `UniformGrid` unchanged class; equal-cell solver is shared (it is already a
pure function `uniform_cells`).

**Dock.** `Dock.Edge = deTop|deBottom|deLeft|deRight|deFill`, order = child order (not
design position), `LastChildFill`. It is `Align` with explicit order and gaps; the
`Align` property itself stays and still means "legacy". No conversion at load.
Positioning rule is the same as `alTop...alClient` but in child order (WPF DockPanel);
the designer can convert a legacy panel to Dock by sorting children by design position.

**Overlay.** Children share the full content rect; each aligned by `Overlay.Align`
(start/center/end/fill, h and v), margins respected; z-order = child order. Replaces
today's "several `alClient` children" idiom and Material's FAB-over-list/snackbar-over-
content/scrim composition. Also the container used by `NavigationHost` (4.3).

**Constraint** (ConstraintLayout-like; evaluated per axis independently).
- Per-child edge attachments (`Left/Right/Top/Bottom/CenterX/CenterY/Baseline`) to
  `Parent`, a sibling, or a `Guideline`/`Barrier` declared in `Layout.Guidelines`
  (`Name: Orientation, Begin|End|Percent`), offsets in lpx.
- `Bias` (0..1) when both sides attached; `Chain` (spread, spread_inside, packed) via
  `Constraint.Chain` + `Constraint.Weight`; `Width = Wrap|Fixed|MatchConstraint` (MatchConstraint =
  fill between sides); `Ratio`, `Percent`; min/max via `Constraints`.
- Subsumes AnchorSide for strategy containers; legacy `Anchors/AnchorSide*` in `lyNone`
  containers stay as they are. A one-time designer refactoring "Convert anchors to
  constraints" maps `akLeft+akTop` -> `Left='Parent.Left+dx', Top='Parent.Top+dy'`,
  `AnchorSideLeft.Control=B asrBottom` -> `Left='B.Right+gap'`. Not automatic at load.
- Solver: build per-axis DAG of edge dependencies, topological order, chains resolved as
  one linear segment, cycles reported (lint + fall back to design position).

**Responsive** (2.8).

**What maps to existing, what is new**

| Concept | Existing | Plan |
|---|---|---|
| Stack | `StackPanel` | wrapper class over `Stack` solver (props unchanged) |
| Flow | `FlowPanel` | wrapper over `Flow` (props unchanged), optional `Gap` |
| Table/Grid | `GridPanel` | wrapper over `Grid` solver (props unchanged); `lyGrid` on any container is new with star tracks |
| Uniform | `UniformGrid` | wrapper; shared solver |
| ViewBox | `Viewbox` | unchanged (scaling is a different concern: kept); not a layout strategy |
| ChildSizing grid | `ChildSizing` | unchanged under `lyNone`; documented as legacy |
| Dock | Align | Align stays; `lyDock` is optional new |
| Flex, Constraint, Overlay, Responsive | none | new |
| Insets/SafeArea | none | new (3.4) |

### 2.7 Containers vs strategies, class names

Keep every existing class name and property. Add `Layout` (and `Padding`, and attached
properties) to **all containers** through `ControlExt`, so a `Panel`, `GroupBox`,
`ScrollBox`, `Frame` and `Form` can be Flex/Grid/etc. without a new class. No new
"FlexPanel" class is needed; the palette gets one convenience entry per strategy that
drops a `Panel` with `Layout` preset (`Row`, `Column`, `Grid 2x2`, `Overlay`, `Safe Area`)
so beginners do not have to find the property. (Optionally also register `FlexPanel`
`StackLayoutPanel` etc. as presets for Delphi-minded users; cost: one line each.)

### 2.8 Responsive/adaptive

**Window size classes** (Material 3 / Android window size classes, dp):
width `compact` < 600, `medium` 600-839, `expanded` >= 840 (reserve `large` >= 1200,
`xlarge` >= 1600); height `compact` < 480, `medium` 480-899, `expanded` >= 900. Evaluated on
the **form's client size in lpx at the density base** (so 3.1's decision matters); desktop
windows get the same classes (a docked IDE panel can use its own container size, see below).

**Two scopes**:
1. `Form.SizeClass` / `OnConfigurationChanged` (window-level).
2. `Responsive` container (container-level, like CSS container queries; the more useful
   one for desktop panes): evaluates against its *own* width/height.

```
object Shell: Panel
  Layout = lyResponsive
  Layout.Variants = <
    item
      Name = 'compact'
      MaxWidth = 599
      Layout = lyStack            // layout for this variant
      Layout.Orientation = soVertical
      Hidden = 'SideNav'          // children hidden in this variant (by name)
      Overrides = 'Title.Font.Size=18;Content.Flex.Grow=1'   // property overrides
    end
    item
      Name = 'expanded'
      MinWidth = 840
      Layout = lyFlex
      Layout.Direction = fdRow
      Overrides = 'SideNav.Width=280'
    end>
```
Rules: first matching variant wins (ordered, like CSS), `Default` variant is the last.
Selecting a variant = (a) install the variant's strategy, (b) set visibility of listed
children, (c) apply `Overrides` (a `Name.Prop=value` list, restoring design values when
leaving the variant: the snapshot is the VisualStateManager's "setters"), (d) fire
`OnVariantChanged(old,new)`. All through the normal property setters so undo/inspector
behave. A variant may also *re-parent* named children into a different slot container
(master-detail: one pane vs two); phase 4 only needs show/hide + overrides + layout swap,
re-parenting is stretch.

Hysteresis of 8 dp avoids flapping at breakpoint edges while dragging.

### 2.9 Padding and insets

`Padding` (Left/Top/Right/Bottom/Around, same shape as `BorderSpacing`) on containers,
default 0, used by every strategy (and by `lyNone` is ignored: `ChildSizing` spacing
remains). Safe-area padding (3.4) adds on top of it.

---

## 3. Device independence

### 3.1 Unit: dp, sp, and CCL's 96-PPI pixel

Facts: CCL logical pixel = 1/96 in (Windows DIP, WPF). Android `dp` = 1/160 in nominal;
iOS `pt` ~ 1/163 in. A Material "48 dp" touch target is ~9 mm; 48 CCL px is 12.7 mm
nominal. A standard Button is 23-34 px high today (~6-9 mm).

Options:
- **A. Keep the 96-PPI logical pixel everywhere, name it `dp` informally.** Zero
  compatibility cost. On a phone it means a "360 dp" screen is ~3.75 in wide, i.e. the
  app is rendered ~1.67x too large physically (or the device density is lied to the
  other way). Layout numbers differ from every Android guideline (48, 56, 360).
- **B. Per-platform base density**: logical unit = `1/base_ppi` in with
  `base_ppi = 96` on desktop/Windows/Linux and `160` on touch platforms (Android; iOS
  uses 160 as well, 1 pt ~ 1 lpx within 2%). A form designed with Material numbers works 1:1
  on phones, the desktop is untouched, `.rfm` files need a way to say which base they were
  designed for.
- **C. New explicit unit suffix** (`8dp`, `16sp`) in new properties only, converting to
  lpx at load with `dp = lpx * base_ppi/96`. Files get ugly and mixed units confuse the
  designer.

**Recommendation: B, with the base recorded per form.** Add `Form.DesignDensity`
(`dd96` default, omitted when 96; `dd160` for forms designed for mobile profiles).
Everything already routes through "logical -> device at `ppi`": `DEFAULT_PPI` in
`src/dpi.rs` becomes `Density::base_ppi()` per window (a one-line constant to a per-form
value), so existing desktop forms are bit-identical. A `dd160` form shown on a desktop keeps its lpx numbers and the
desktop base (96) applies, so it looks 1.67x larger physically than on a phone but has
identical pixel proportions; that is acceptable, and the Device Preview shows true physical
size when the user asks for "real size". This keeps 48 meaning 48 everywhere in the tree. The cost is one
more concept in docs; the alternative (A) permanently bakes "mobile looks wrong".
(Open decision D1.)

`sp` = lpx x font scale (`App::text_scale_factor()` already exists, per-widgetset;
Android `fontScale`, iOS Dynamic Type category). Fonts remain points in `.rfm` (they are
effectively sp); the new `Font.Scaled` default True means "multiplies by the font scale"
(already effectively what the IDE's UI-size setting does in `ide/core/src/a11y/scale.rs`; a
guide for apps documents it).

### 3.2 Density service

```rust
pub struct Density {
    pub scale: f32,            // device px per lpx for this window (2.625 on a 420-dpi phone)
    pub base_ppi: i32,         // 96 desktop, 160 touch (from DesignDensity / platform)
    pub bucket: DensityBucket, // Ldpi .75 | Mdpi 1 | Hdpi 1.5 | Xhdpi 2 | Xxhdpi 3 | Xxxhdpi 4
    pub font_scale: f32,       // text_scale_factor()
}
impl App { fn density(&self, form: ComponentId) -> Density; fn on_density_changed: Event<DensityArgs>; }
```
It wraps what `form_ppi`, `monitor_dpi_changed`, `text_scale_factor` and the screen
metrics already expose; no widgetset change for desktop. The Skia backend implements
`Widgetset::density(form)` (new defaulted method) from `ANativeWindow`/Android
`DisplayMetrics`/winit `scale_factor()`. Raster assets (`ImageList`) pick the nearest
bucket (`image@2x.png` convention); vector icons render at exact scale.

### 3.3 Touch target guidance and designer lint

- Minimum 48 lpx (at `dd160`; 44 pt on iOS profiles; 32 px recommended on pointer-only
  desktop profiles) for anything clickable, with at least 8 lpx between targets. A target
  may be satisfied by a larger hit area than the visual bounds: add
  `Control.HitSlop` (insets, default 0) used by hit-testing only (phase 5; reduces
  cheating the lint by padding visuals).
- `Check Form Accessibility` (`ide/shell/src/designer/ide/features/a11y.rs`) gets a rule
  "touch target too small" that is only active when the form's Device Preview profile is
  a touch profile (or the form has `DesignDensity=dd160`): for each focusable/clickable
  control compute `max(bounds, bounds+HitSlop)` and flag < 48 lpx either way, plus "targets
  closer than 8 lpx". Output the same way as existing messages with quick-fix "Set
  `Constraints.MinHeight=48`". Also: "fixed pixel position in a layout that has a
  responsive variant" (control positioned absolutely inside a `Responsive` container).

### 3.4 Configuration, orientation, window size events

`Form.OnConfigurationChanged(ConfigurationArgs)` with a `Configuration` snapshot:
`size: Size (lpx)`, `size_class_w/h`, `orientation (Portrait|Landscape)`, `density`,
`font_scale`, `dark_mode`, `high_contrast`, `locale/layout_direction`, `fold: Option<Hinge>`,
`input: Touch|Pointer|Both`, plus a `changed: ConfigFlags` bitmask (as Android's
`configChanges`). Fires once per sync round after the OS change, before layout, so layout
runs once with the new state. Desktop: fires on resize (flags: SIZE, maybe SIZE_CLASS),
DPI change (DENSITY, wired to `OnAfterMonitorDpiChanged`), dark mode and font scale (the
existing `OnSettingChange` in `appevents` already carries `dark_mode`). `Responsive`
containers and the designer's device preview subscribe to this.

### 3.5 Insets and safe areas

```rust
pub struct Insets { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }   // lpx, physical sides
pub struct WindowInsets {
    pub system_bars: Insets,    // status bar + navigation bar (Android), none on desktop
    pub display_cutout: Insets, // notch / camera hole / rounded-corner keep-out
    pub rounded_corners: Insets,// corner radius reservations (optional)
    pub system_gestures: Insets,// edge-swipe zones to keep draggable content away from
    pub ime: Insets,            // soft keyboard (bottom), animated progress 0..1
    pub taskbar_menu: Insets,   // desktop: work-area deltas in an undecorated/fullscreen window
}
impl App { fn window_insets(&self, form) -> WindowInsets; }   // widgetset: Widgetset::window_insets(form) -> Option<..>
event Form.OnInsetsChanged
```
Desktop providers return zeros except `taskbar_menu` when a form is maximized undecorated
(derives from `work_areas()`/`monitors()` which exist). Android/iOS provide real values.

**Application**: a container property `SafeArea` (set of `saTop, saBottom, saLeft, saRight,
saIme`, default none) plus a `SafeArea` palette preset (a `Panel` with `SafeArea=[all]`).
It pads that container's content by the *intersection* of the inset rects with the
container's on-screen bounds, so nested `SafeArea`s never double-pad and a container in
the middle of the screen pads nothing (no consume bookkeeping needed). `Padding` and
`SafeArea` add. Edge-to-edge drawing (backgrounds under the status bar) is the default:
the form draws the full surface, `SafeArea` containers keep content out of the bars.

**IME / scroll into view**: when `ime` insets grow and a control has focus: (1) find the
nearest scrolling ancestor (`ScrollBox`/form auto-scroll) and scroll the caret rect (or
control bounds) into the remaining viewport with a 16 lpx margin; (2) else, if the form
sets `ImeMode = imResize`, the root container's SafeArea[saIme] already shrinks content
(Android `adjustResize`); `imPan` (default for forms without scrollers) translates the root
by the minimum amount to expose the caret (Android `adjustPan`). Animated insets: layout
reacts to the final value and the Skia compositor translates by the animated delta (one
layout per change, smooth motion).

---

## 4. The Android/iOS fit

### 4.1 What a custom-drawn winit+Skia backend needs from layout

(Facts about the backend are from the lane brief: a hello-world APK spike exists; the long-
term idea is winit + Skia for Android/iOS and desktops. Nothing in the CCL tree was
inspected for it.)

- **Single window**: one root surface; forms other than the first are in-app overlays
  (dialogs = bottom sheets/centered cards over a scrim) unless the platform has windows
  (desktop). Layout needs a *window = root* concept already satisfied by the top `Form`;
  `Overlay` and a `Popup/Overlay host` (z-ordered layer above the form, for dialogs,
  snackbars, menus, bottom sheets) are the layout-side requirements.
- **Surface lifecycle**: pause/resume and surface re-creation. Layout is pure data over
  integer rects, so it survives surface loss; the backend must (a) retain the control tree,
  (b) on surface re-creation call `monitor_dpi_changed`/`OnConfigurationChanged` with the
  new size/insets, (c) not run animations while paused. No layout work.
- **Touch**: gestures are an input concern (tap, long-press, drag, fling, pinch). The layout
  system contributes `HitSlop`, 48-lpx guidance, and scroll containers that accept fling
  (`ScrollBox` with inertial scrolling = component concern).
- **No native widgets**: every control is CCL-drawn; the `measure` protocol replaces the
  OS's `WM_GETMINMAXINFO`/native metrics. Text metrics come from Skia (`TextMetrics`).
  This is the strongest argument for the measure pass: on native backends a Button's
  preferred size comes from the OS, in Skia it is computed, so `measure` must be the
  single path.
- **Performance**: Skia redraws everything; layout must not trigger full redraws for
  unchanged subtrees (dirty-rect on arrange only where bounds changed).

### 4.2 Classification of what mobile apps expect

| Item | Layout | Component | Backend |
|---|---|---|---|
| Insets, safe area, IME, size classes, density | service + padding | | provides values |
| Stack navigation / page back stack | | `NavigationHost` | back button/gesture (Android `BackHandler`, iOS swipe) |
| Bottom navigation bar | | `BottomNav` | |
| Drawer / side menu | overlay + scrim placement | `Drawer` (extends `SplitView` overlay mode) | edge-swipe gesture |
| App bar / toolbar with overflow | flex row + overflow measure | `AppBar` (+ overflow menu from `ToolBar`) | |
| FAB | Overlay child, anchored to corner | `FloatingActionButton` | |
| Bottom sheet | Overlay layer + drag | `BottomSheet` (modal and standard) | gesture |
| Snackbar / toast | Overlay layer, above IME/bottom nav | `SnackBar` (in-app; existing `toast` module is OS notifications) | |
| Pull to refresh | | `ScrollBox`/list feature (`OnRefresh`) | overscroll physics |
| Swipe lists (swipe to dismiss/reveal) | | `ControlList` feature (`SwipeActions`) | |
| Tabs | | `TabBar`/`PageControl` exist; add pager (swipe between pages) | |
| Back stack, deep links, app lifecycle events | | | |

### 4.3 What CCL already has to build on

`CardPanel`/`PageList`/`Wizard` share the `Deck` engine (page stack with show/hide, pages
`alClient`); `SplitView` has docked and overlay modes with animation; `NavigationPane`
(Outlook bar), `TabBar`, `CategoryPanel` accordions, `ControlList` (virtual item
template), `Skeleton`/`EmptyState`, `transition.rs` (page transitions: `begin_transition`
on the widgetset) and `motion.rs`. The mobile set is therefore mostly *composition and
styling* of existing parts plus the layout/insets plumbing.

### 4.4 Recommended minimal first set (after the layout core)

1. `NavigationHost` : a `Deck` with a **back stack** (`Push(page)`, `Pop()`, `Replace`,
   `OnBackRequested`), transitions via `transition.rs`, hardware back mapped to `Pop`,
   desktop: Esc/Alt-Left. Pages are `Overlay`/`alClient` children; each page is a
   `SafeArea` container by default.
2. `AppBar`: Flex row (`NavIcon`, title `Flex.Grow=1`, action buttons) with overflow: actions
   that do not fit (measure) move into an overflow menu; large/collapsing variant later.
3. `BottomNav`: 3-5 destinations, tied to a `NavigationHost` (selects root pages), badge.
4. `Drawer`: `SplitView` overlay + scrim + edge swipe; modal on compact, permanent on
   expanded (the canonical `Responsive` example: `NavigationSuite` = BottomNav on compact,
   rail on medium, permanent drawer on expanded).
5. `SnackBar` (+`SnackBarHost` overlay layer, aware of IME and BottomNav insets).
Later: `FloatingActionButton`, `BottomSheet`, pull-to-refresh, swipe actions, pager.

Everything above can be prototyped on desktop (resizable window + device preview) before
the Android backend exists; only gesture and surface-lifecycle bits are backend work.

---

## 5. Designer support

Principles: the same selection/drop/handle code, with per-strategy `StrategyDesigner`
hooks (so the designer code never matches on class names the way `editors2::gridpanel::
placed` does today).

```rust
trait StrategyDesigner {
    fn drop_slot(&self, cx: &DesignCx, pointer: Point) -> Option<DropSlot>;      // where a dragged control would land
    fn paint_overlay(&self, cx: &DesignCx, c: &mut dyn Canvas);                  // lines, handles, indicators
    fn handles(&self, cx: &DesignCx) -> Vec<DesignHandle>;                       // draggable (grid lines, spans, guidelines)
    fn on_drop(&self, cx: &mut DesignCx, id: ComponentId, slot: DropSlot);        // writes attached props
}
```

- **Flow/Stack/Flex**: insertion indicator (a 2 px accent bar between siblings along the
  main axis, a box around the line for wrap) from `drop_slot`; dropping reorders children
  (`SetChildIndex`) or sets `Flex.Order` only when asked; drag-to-reorder in place; a
  "grow" handle on the main-axis edge writes `Flex.Grow`/`Basis`.
- **Grid**: row/column guide lines with drag handles resizing tracks (writes the track
  list, `*` weights when dragging between two stars, fixed when dragging a fixed track),
  a ruler strip above/left showing track kinds (`auto`, `120`, `2*`) clickable to cycle
  kind, span handles on the selected child's right/bottom edge snapping to lines, drop
  highlights the target cell (extends today's dotted lines and `placed`).
- **Constraint**: edge handles on the selection ("pins") dragged to a sibling edge, a
  parent edge or a guideline with snapping (8 lpx grid + alignment guides to sibling
  edges/centers), live distance labels, chain creation by selecting 2+ and "Create chain",
  guideline/barrier tools. Visual state: solid arrows for resolved constraints, red for
  conflicts/cycles.
- **Layout inspector overlay** (toggle, Ctrl+Shift+L): draws for the selected container
  (and optionally the whole form) measured size, margin (orange), padding (green),
  gap (hatched), baselines (dashed), and the constraint source of each edge; tooltips show
  `desired 120x23, avail 300x?`, `grow=1 shrink=1 basis=auto`. Data comes straight from
  the layout cache (cheap).
- **Device Preview toolbar** (form designer): profile dropdown (Phone 360x800 @ 2.625x
  (dd160); Phone landscape 800x360; Small phone 320x568; Tablet 10" 1280x800 @ 1.6x;
  Desktop 1024x768 / 1366x768 / 1920x1080; Foldable open 673x841 / closed 360x720 with hinge;
  Custom), font scale (0.85, 1.0, 1.15, 1.3, 2.0), dark/light, RTL (re-arranges live,
  mirrored), show insets overlay (status bar, cutout, gesture bar, IME toggle button),
  "+30% text" pseudo-localization switch (i18n expansion), real-size toggle, a live resize
  handle on the preview frame, a **size-class badge** (`W: compact | H: medium`) and
  breakpoint markers on the ruler, and variant selector (force a `Responsive` variant).
  The form is not modified by preview: the designer sets a transient `Configuration`
  override on the design surface root.
- **Refactorings** (undoable, one checkpoint each): Convert to Flex (from absolute layout:
  cluster by rows/columns, infer direction, gap, grow on controls spanning to the edge),
  Convert to Grid (cluster edges into tracks), Convert Align/ChildSizing to Dock/Grid,
  Convert anchors to constraints, **Make responsive** (wizard: pick the compact/expanded
  variants; creates `Responsive` with variant 1 = current layout, variant 2 = Stack column
  with the same children, preview side by side), Wrap in Stack/Safe Area.
- **Templates**: the standard template set stays. Add Samples entry "Mobile app shell"
  later (phase 5): `NavigationHost` + `AppBar` + `BottomNav`/`Drawer` in a
  `Responsive` container with `SafeArea` pages and a `SnackBarHost`.
- **Property grid**: attached properties of the *parent's* strategy appear in the child's
  inspector under a category named after the strategy (`Flex`, `Grid`, ...); changing a
  container's `Layout` keeps the attached data (dormant) rather than deleting it, with
  a lint "child has Grid.* data but parent layout is Flex".
- **Accessibility lint additions** (`Check Form Accessibility`): touch target (3.3);
  "tab order differs from visual order" (compares `tab_order` with arranged geometry for
  Flex/Grid/Dock); "text clipped at font scale 1.3 / +30% text" (measure with scaled
  metrics vs. fixed bounds).

---

## 6. Migration and compatibility

- **Old `.rfm` unchanged**: `Layout` defaults to `lyNone`, which runs `align_controls`
  unmodified. No existing property changes meaning; new properties are optional and
  omitted when default (streamer skips defaults already). Old programs ignore nothing:
  an `.rfm` with `Layout` loaded by an older IDE keeps it as unknown properties
  (the loader already does this for unregistered `ExtSlot` properties).
- **Class names**: `FlowPanel`, `GridPanel`, `StackPanel`, `UniformGrid`, `Viewbox`, decks stay;
  property names unchanged; their `layout_children` bodies delegate to the shared solvers
  (the existing unit tests in `panels.rs`, `pairsplitter.rs`, `uniformgrid.rs` run
  unmodified as regression).
- **Round trip**: `FlowPanel`/`GridPanel` keep writing `ControlCollection`; only new
  `Layout = lyXxx` containers write attached properties.
- **`Align`/`Anchors` inside a strategy container**: ignored by the strategy (documented;
  lint "child has Align but parent has a Layout"). `Left/Top/Width/Height` are kept as the
  *design/fallback size* (Width/Height act as the `Basis=Auto` measured size for unmigrated
  controls), so converting back to `lyNone` restores a usable layout.
- **Per backend**: win32/gtk/qt keep receiving bounds through `sync_control`; one change:
  strategy containers set children bounds in the same sync round, so native windows move
  once. `Overlay`'s stacking uses z-order of native windows (children later in the list on
  top), already how siblings work. `text` (headless) backend: layout is pure, so it is the
  test backend (section 7); character-cell backends scale lpx to cells as today.
- **Accessibility order**: option `Layout.AccessOrder = aoChild | aoVisual` (default
  `aoChild`, i.e. unchanged). `aoVisual` sorts the container's children for the
  accessibility tree (and for Tab traversal when `tab_order` is not set explicitly) by
  arranged position, mirrored under RTL. The designer lint of section 5 recommends it for
  Flex/Grid/Dock containers whose `Order`/positions differ from child order.
- **i18n**: expansion handled by measure (Flex/Grid auto tracks grow with text; wrapped
  labels grow in height); the preview "+30% text" multiplies measured text widths
  (a `TextMetrics` decorator) so overflow is visible before translation.
- **IDE hooks**: `Check Form Accessibility` rules (touch target, tab/visual order, clipped
  text), `rfm_assist::lint` (unknown track grammar, constraint cycles, dangling
  references like `Constraint.Left='Foo.Right'` where `Foo` does not exist), MCP/IDE
  automation sees `Layout.*` as normal properties.

---

## 7. Testing strategy

1. **Headless layout harness** (new `ccl::layout::test_harness`, uses the text/headless
   widgetset or no widgetset): build a tree from `.rfm` text or a tiny DSL, fixed
   `TextMetrics` (8x16 cells), run `layout::run(root, Size)`, dump `Name  x y w h` lines.
   Golden files under `tests/layout/*.golden`, compared as plain text, one file per
   scenario and size (`flex_wrap_320.golden`, `grid_star_800x600.golden`, RTL variants),
   regenerated with an env var (`UPDATE_GOLDEN=1`). Legacy forms get goldens first (phase 0)
   to *prove* no behavior change before any engine code moves.
2. **Property-based tests** (as in the prototype, using a small LCG or `proptest`):
   children inside the parent when everything fits; sizes respect min/max; no overlap on
   the main axis where none is specified; idempotence (arrange twice = same); RTL mirror
   symmetry (`x_rtl = W - x - w`); sum of grown/shrunk sizes equals free space exactly;
   monotonicity (more available space never makes a non-wrapping row's items smaller);
   grid: star shares sum to the remainder, spans cover their tracks; constraints: solved
   rects satisfy every non-conflicting constraint.
3. **Perf benchmarks** (criterion-less `#[test]` with a time bound + a bench target):
   1k and 10k children Flex/Grid/Stack arrange; nested depth 20; resize sequence of 100
   frames with label wrapping; incremental change of one child's text (only its
   ancestors up to the first fixed-size one re-measure). Targets: 1k children arrange
   < 1 ms release; one text change in a 1k tree < 0.2 ms; no allocation in steady state
   beyond scratch vectors reused per container.
4. **Designer interaction tests**: the existing designer test style (drop at a point,
   assert resulting properties) for: drop into Flex before/after sibling, drop into Grid
   cell writes `Grid.Row/Column`, drag a grid line changes the track list and undo
   restores, constraint pin drag with snap, `Convert to Flex` golden before/after,
   device-preview profile switch changes size class and variant without dirtying the form.
5. **Compat suite**: every existing `.rfm` in the repo (samples, gallery, IDE forms) is
   loaded and laid out before/after the phase-0 change at several sizes and DPIs;
   goldens must be byte-identical.
6. **Backend conformance**: same goldens on text, win32 (bounds read back), gtk and later
   Skia: bounds must match (guards against a backend rounding rather than the engine).

---

## 8. Phased plan, effort, risks, open decisions

Effort in focused engineer-days (one person who knows the codebase), including tests; add
~30% for review/polish. "Files" lists what changes; nothing here is done in this lane.

**Phase 0: foundations without behavior change (6-8 d).**
Move `layout.rs` to `layout/legacy.rs` + `layout/mod.rs`; add `Avail/Desired/Insets`,
default `Control::measure`/`arranged`, `Dirty::MEASURE`; `ControlExt` layout slot
(`LayoutSpec`, `ChildLayoutData`); `Density` + `Insets` services with desktop providers
(`dpi.rs`, `utils.rs`, `screen.rs`, `widgetset.rs` defaulted methods);
`OnConfigurationChanged`; golden harness + legacy goldens (7). Files: `src/layout.rs`,
`src/controls.rs`, `src/ctlext.rs`, `src/dpi.rs`, `src/app.rs` (sync pass hook),
`src/widgetset.rs`, `src/reflect.rs` (attached property macro). Risk: low-medium;
the sync-pass ordering and `base_bounds` interplay. Mitigation: legacy goldens first.
Can be done before the Android backend: yes.

**Phase 1: Stack + Flex + Dock (+ Overlay) (6-8 d).** Shared solvers (prototype is the
starting point: flex ~300 lines incl. tests), `Layout` property on all containers, attached
props `Flex.*`, `Dock.*`, `Overlay.*`, `Stack.*`; `StackPanel` delegates; Label/Edit/Button
`measure`. Files: new `src/layout/{stack,flex,dock,overlay}.rs`, `src/pairsplitter.rs`
(StackPanel), `src/stdctrls/label.rs` (+ button/edit), `src/rfm.rs` (dotted attached
names; only if the dotted-name loader needs the namespace rule), `src/access/` (AccessOrder).
Risk: medium (measure of existing controls, label wrapping on the 5 backends). Pre-Android: yes.

**Phase 2: Grid with star sizing (5-7 d).** `lyGrid` + track grammar + gaps + spans;
`GridPanel` re-based on the solver; designer ruler/line handles basic. Files:
`src/layout/grid.rs`, `src/panels.rs`, `ide/core/src/designer/editors2/gridpanel.rs`.
Risk: spanning auto/star tracks (WPF semantics are subtle). Mitigation: port the WPF
algorithm order, property tests. Pre-Android: yes.

**Phase 3: Constraint layout (10-14 d).** Parser for refs, solver (per-axis DAG, chains,
bias, guidelines, barriers, ratio, percent), cycle diagnostics, lint, designer pins and
snapping (the largest designer chunk, listed in phase 6 too). Files:
`src/layout/constraint.rs`, `rfm_assist.rs`, designer. Risk: high (solver edge cases,
designer UX). Defer until Flex/Grid cover real forms; consider shipping chains/ratio
later. Pre-Android: yes.

**Phase 4: Responsive + device preview + configuration events (7-9 d).**
`Responsive` container (variants, overrides snapshot/restore, hysteresis), size classes,
`Form.SizeClass`, `OnConfigurationChanged` wired to resize/DPI/dark mode/font scale,
Device Preview toolbar, `Make responsive`. Files: `src/layout/responsive.rs`,
`src/forms.rs`, `src/appevents/`, `ide/core/src/designer/{mod.rs,preview.rs}`, new toolbar.
Risk: medium (override restore correctness, undo interplay). Pre-Android: yes (desktop
resize is the test bed).

**Phase 5: Mobile navigation components (10-15 d, plus backend gestures).**
`NavigationHost`, `AppBar`, `BottomNav`, `Drawer`, `SnackBar(Host)`, then FAB/BottomSheet/
pull-to-refresh; `SafeArea` + IME scroll-into-view (needs real insets from Android).
Files: new `src/nav/*.rs` or extend `splitview.rs`/`cardpanel.rs`/`toast`, gallery pages,
"Mobile app shell" sample. Risk: medium; gesture/animation quality depends on the Skia
backend. Pre-Android: components and layout yes (simulated insets in preview); gestures no.

**Phase 6: Designer editors (8-12 d, overlapping 2-4).** Strategy designer hooks, drop
indicators, grid handles, constraint pins, layout inspector overlay, refactorings
(Convert to Flex/Grid, Make responsive), touch-target lint. Files: `ide/core/src/designer/mod.rs`
(hook calls only), new `ide/core/src/designer/layout/*.rs`, `ide/shell/src/designer/ide/features/a11y.rs`.
Risk: medium (designer file `mod.rs` is already ~4k lines and shared by other lanes;
keep new code in new files).

Total core (0-4): ~34-46 d; with mobile components and designer: ~55-75 d. A useful
increment after **phase 1 only** (~14 d): Flex/Stack/Dock/Overlay plus measure, which is
what most "modern layout" requests need.

**Before the Android backend exists:** everything except real insets/IME values,
gestures, and surface lifecycle; use simulated insets and the preview frame.

**Open decisions for the user (with recommendation)**

| # | Decision | Recommendation |
|---|---|---|
| D1 | Unit baseline for mobile: keep 96-PPI px, or per-form base (96 desktop / 160 mobile)? | Per-form `DesignDensity` (B in 3.1). Desktop untouched; mobile numbers match Material (48, 56, 360). |
| D2 | Where does `Layout` live: on all containers via `ControlExt`, or only on dedicated panel classes? | On all containers via `ControlExt` (no new classes needed; zero cost when unused). |
| D3 | Keep `Align/Anchors` as the default and the long-term model for `lyNone`? | Yes, unchanged forever; recommend strategies for new forms and responsive ones. |
| D4 | Scope of phase 1: include Overlay and Dock? | Yes: both small, and Overlay is required by mobile (FAB, snackbar, scrim). |
| D5 | Constraint layout: build it, or stop at Flex+Grid+Overlay? | Postpone; decide after phase 2 on real forms. AnchorSide already covers a lot. |
| D6 | Attached property naming: strategy-named (`Flex.Grow`) or `Layout.Grow`? | Strategy-named (no clash with container `Layout.*`, WPF-familiar). Alias possible. |
| D7 | RTL for strategy containers: live logical mirror, or keep one-shot flip? | Live logical mirror inside strategies; keep flip for `lyNone`. |
| D8 | Responsive scope: window-level size classes only, or container-level too? | Both; container-level is cheap (same code) and more useful for desktop panes. |
| D9 | Mobile navigation: new `nav` module or extend existing (`SplitView`, `CardPanel`)? | Extend: `NavigationHost` over `Deck`, `Drawer` over `SplitView`; new files only for AppBar/BottomNav/SnackBar. |
| D10 | Measure for existing controls: opt-in per class, or all at once? | Opt-in, starting with Label, Button, CheckBox, Edit, ComboBox, Memo; default = current size. |
| D11 | Accessibility/tab order = visual order default? | Keep `aoChild` default (compatible); designer lint suggests `aoVisual`. |
| D12 | Who owns the per-form `Responsive` overrides syntax (string list vs nested collection)? | String list for v1 (compact, diffable); nested collection editor later if needed. |

---

## 9. Comparison with other systems

Legend: Y = yes, p = partial, - = no.

| Feature | Lazarus LCL (anchors, ChildSizing) | Delphi FMX layouts | WPF/XAML | Android ConstraintLayout / LinearLayout / Flexbox | CSS flex/grid | Flutter | SwiftUI | CCL today | CCL proposed |
|---|---|---|---|---|---|---|---|---|---|
| Two-pass measure/arrange | - | p (Align, `TLayout`) | Y | Y | Y (browser) | Y (constraints down, sizes up) | Y | - | Y |
| Dock edges + fill | Y (Align) | Y | Y (DockPanel) | - | via grid | - | - | Y | Y (kept + `Dock`) |
| Anchors to sibling edges | Y (AnchorSide) | p | - | Y (Constraint) | - | - | p (alignment guides) | Y | Y (kept, + Constraint) |
| Stack (H/V, spacing) | p (ChildSizing) | Y (`TFlowLayout`, `TGridLayout`) | Y | Y (LinearLayout) | Y | Y (Row/Column) | Y (HStack/VStack) | Y | Y |
| Grow/shrink/basis | - | - | - (Grid star) | Y (weight; Flexbox) | Y | Y (Expanded/Flexible) | p (layoutPriority) | - | Y (Flex) |
| Wrap | - | Y | Y (WrapPanel) | Y (Flexbox) | Y | Y (Wrap) | p (Layout protocol) | Y (FlowPanel) | Y |
| Grid with star/auto/fixed | - | p | Y | - (GridLayout) | Y | p (Table) | Y (Grid) | p (Percent/Abs/Auto) | Y |
| Spans | - | - | Y | Y | Y | p | Y | Y | Y |
| Gap property | Y (ChildSizing) | p | - (margins) | - | Y | Y (SizedBox) | Y | - | Y |
| Min/max, aspect ratio | Y (min/max) | Y | Y (min/max) | Y (ratio) | Y | Y | Y | Y (min/max) | Y + ratio |
| Baseline alignment | - | - | - | Y | Y | Y | Y | - | Y |
| Percent sizing | p | - | - | Y | Y | p | p | p | Y |
| Overlay / Z stack | p | Y | Y (Grid cell) | Y (FrameLayout) | Y | Y (Stack) | Y (ZStack) | - | Y |
| Responsive rules | - | p (`Align` + `Scale`) | Y (VisualState, AdaptiveTrigger) | Y (resource qualifiers, size classes) | Y (media/container queries) | Y (LayoutBuilder, MediaQuery) | Y (size classes) | - | Y (Responsive) |
| Insets / safe area | - | p | p | Y (WindowInsets) | Y (`env(safe-area)`) | Y (SafeArea) | Y | - | Y |
| dp/sp, density buckets | - | Y | DIP (96) | Y | CSS px, `rem` | Y (logical px) | Y (pt) | 96-PPI px | 96/160 base + sp |
| RTL logical start/end | p | Y | Y (FlowDirection) | Y (start/end) | Y (logical props) | Y (Directionality) | Y | p (flip) | Y |
| Virtualization hook | - | Y | Y | Y (RecyclerView) | - | Y | Y (Lazy stacks) | p (ControlList) | reserved |
| Designer-friendly (visual edit) | Y | Y | Y | Y (layout editor) | - | p (Flutter Inspector) | Y (previews) | Y | planned |

What to borrow: **names and semantics from CSS/Flutter for Flex** (`Grow/Shrink/Basis/
Justify/AlignItems`) because they are the most widely known; **WPF for Grid** (`Rows='auto,*,2*'`,
`Grid.Row`) and `Dock`; **ConstraintLayout** vocabulary (bias, chain, guideline, barrier,
ratio) for Constraint; **Material size classes** and **WindowInsets** naming for responsive and
insets; **VisualStateManager** idea (named states with setters) for `Responsive`; **Flutter's
"constraints down, sizes up"** as the mental model for measure/arrange (CCL's `Avail` is the
constraint, `Desired` the size). Keep **Lazarus anchors/Align** untouched for continuity with
the target (Delphi/Lazarus) audience.

---

## 10. Prototype findings (`~/code/layout-proto`)

A dependency-free crate (`src/lib.rs` ~315 lines: flex measure/arrange; `src/tests.rs` ~165
lines) validating the API shape. Built and tested on dn1 only
(`CARGO_TARGET_DIR=$HOME/code/targets/layout-proto cargo test --release`): **12 tests pass**.

- API shape worked: `Item { basis, grow, shrink, min, max, margin, align_self, order, measure }`
  with `measure: Fn(Avail) -> Size` (the proposed `Control::measure`) and
  `Flex { direction, wrap, gap, justify, align_items, align_content, padding, rtl }`;
  `arrange(size, items) -> Vec<Rect>`, `measure(avail_w, items) -> Size`.
- Integer distribution by cumulative rounding makes grow/shrink/space-evenly sums exact
  (tests: weighted grow 53/87, space-evenly 18/45/73).
- Max/min clamping with freeze-and-redistribute converges in <= n+1 iterations.
- Height-for-width works through `Avail.w` (a text item reports 40 px high at width 50).
- RTL as a post-arrange mirror (`x' = W - x - w`) is exact (tested including padding, gap,
  margins), supporting the "live logical mirror" decision D7.
- Property test (2000 random trees): idempotent, non-negative, max respected, inside parent
  when content fits and nothing is min-constrained, no main-axis overlap when it fits.
- Performance: 1000 wrapped, growing children arrange in about **80 microseconds** per call
  (release, 20 iterations in 1.65 ms): comfortably inside the "< 1 ms for 1k children" target
  even before caching.
- Effort confidence: the flex solver is ~1.5 days of work including tests; the dominant
  costs are integration (dirty/measure propagation, per-control `measure`, designer), not
  the algorithm. Known simplifications in the prototype: single `Align::Stretch` treats
  every item as cross-auto; baseline alignment, `Shrink` with `Basis` smaller than min
  content and nested containers are not modeled.
