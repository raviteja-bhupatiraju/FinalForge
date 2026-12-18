# Dashboard components

The **Dashboard** page of the component palette has the pieces of a
product dashboard: KPI cards, sparklines, radial and linear gauges, a
heat map and a Gantt chart. They are drawn by CCL with smooth edges, so
they are sharp at any DPI; they follow the style (light, dark, high
contrast); they take the keyboard focus (Tab) with the focus ring;
screen readers read their values; and they stream in `.rfm` files like
any control. In the designer they show sample data until you give them
your own, so a form looks alive while you lay it out.

The **Dashboard** page of the Component Gallery (**File > New > Sample:
Component Gallery**) combines all of them.

![The Component Gallery's Dashboard tab in Preview Form: KPI cards with sparklines, a radial gauge with linear gauges, a heat map, a row of sparklines and the Gantt chart](../images/dashboard-light.png)

Each component is a Cargo feature of its own (`sparkline`, `gauge`,
`kpi-card`, `heatmap`, `gantt`; `dashboard` is all of them), turned on
by Final Forge when a form uses the component.

## Colors

The components share one set of data colors: eight hues (blue, orange,
aqua, yellow, magenta, green, violet, red) in an order whose neighbors
stay distinct for color-blind readers, with lighter steps on dark
styles. Good and bad changes are green and red, but never by color
alone: a KPI card's change has an up or down arrow, a gauge's band has a
caption that screen readers announce. In high contrast the components
use the system colors only.

## KpiCard

A card with a title, a big value, the change since the last period
(an arrow and a signed figure, green when it is good), an optional
history sparkline and an icon.

| Property | What it does |
|---|---|
| `Title` | The caption at the top. |
| `Value`, `ValueFormat` | The figure and its format: a `FormatFloat` pattern (`$#,##0`, `0.0%`, `0 ms`) or `compact` (`48.2K`, `1.3M`). |
| `ValueText` | Shown instead of the formatted value (`Healthy`, `n/a`). |
| `Delta`, `DeltaFormat` | The change, a fraction by default (`0.084` shows `+8.4%`). |
| `HigherIsBetter` | Whether a rise is good (revenue) or bad (errors, response time). |
| `DeltaCaption` | After the change: `vs last month`. |
| `Values`, `SparkKind`, `SparkColor` | The history as a sparkline under the figures (`820, 860, 845, ...`). |
| `IconName`, `IconColor` | A bundled icon on an accent-tinted tile ([Icons](icons.markdown)). |

The whole card is a button: `OnClick` fires on a click, Space or Enter.

## Sparkline

A small, wordless chart for a table cell or a card: a line, an area,
bars or win/loss bars.

| Property | What it does |
|---|---|
| `Kind` | `skLine`, `skArea`, `skBar`, `skWinLoss` (up and down bars of one height). |
| `Values` | The numbers: `3, 5, 2, 8` (also `set_values(&[f64])` in code). |
| `ShowFirstMarker`, `ShowLastMarker`, `ShowMinMarker`, `ShowMaxMarker` | Dots on those points. |
| `ShowReferenceLine`, `ReferenceValue` | A target line. |
| `AutoRange`, `Min`, `Max` | The vertical range. |
| `LineColor`, `FillColor`, `NegativeColor`, `LineWidth` | Its look (`clDefault`: the first data color). |

Hovering, or the Left and Right keys, shows the value of a point.

**Binding.** `Values` is a text property, so a `Binding` can fill it from
a view model. A `ListBinding` fills it from a dataset or a list: its
`DisplayPath` names the field (`Sales`), and each row becomes a point.

## RadialGauge and LinearGauge

A value in a range, with colored bands:

| Property | What it does |
|---|---|
| `Min`, `Max`, `Value` | The range and the value (`Value` animates: see below). |
| `Bands` | Ranges with a kind (`gbGood`, `gbWarning`, `gbCritical`, `gbNeutral`, or `gbCustom` with a `Color`) and a `Caption`. Double-click to edit. |
| `Title`, `Units`, `ValueFormat` | The caption and how the value reads (`72 %`, `3,600 rpm`). |
| `ShowTicks`, `TickCount`, `ShowTickLabels`, `ShowValue` | The scale. |
| `Style` | Radial: `rgsArc` (a progress ring) or `rgsNeedle`. Linear: `lgsBar` or `lgsPointer`. |
| `StartAngle`, `SweepAngle` | Radial: where the dial opens (degrees, clockwise from three o'clock; 135 and 270 open it at the bottom). |
| `Orientation` | Linear: `goHorizontal` or `goVertical`. |
| `ReadOnly` | Off: the gauge is a slider (arrows, Page Up/Down, Home/End, click and drag), and `OnChange` fires. |

A new `Value` glides to its place over `AnimationMs` (400 ms), unless
the user asked Windows for less motion (**Settings > Accessibility >
Visual effects > Animation effects**): then it jumps.

## HeatMap

A grid of values colored by a scale, with row and column labels and a
legend.

| Property | What it does |
|---|---|
| `RowLabels`, `ColumnLabels` | The labels. |
| `Values` | A line per row: `12 31 58 47` (a `-` is a missing cell). |
| `ColorScale` | `hcsSequential` (light to dark: more is darker; on a dark style, brighter) or `hcsDiverging` (blue, gray at `Midpoint`, red). |
| `AutoRange`, `Min`, `Max` | The scale's range. |
| `ShowValues`, `ValueFormat` | Values in the cells, black or white, whichever reads. |
| `Legend` | `hlRight`, `hlBottom` or `hlNone`. |
| `CellGap`, `CellRadius` | The cells' look. |

Hover a cell for its row, column and value; the arrow keys move the
selection, Space or Enter "clicks" it (`OnCellClick`, `OnSelectCell`).
A `ListBinding` fills it: number columns become the values, the first
text column the row labels.

## Gantt

Tasks on a timeline: bars from start to finish with their progress,
milestones, dependency arrows, today's line and a zoom from days to
months.

| Property | What it does |
|---|---|
| `Tasks` | The tasks (double-click to edit): `Name`, `Caption`, `Start` and `Finish` (`yyyy-mm-dd`; the finish is the last day), `Progress` (0-100), `Milestone`, `Group` (tasks of a group share a color), `DependsOn` (names or indexes, comma separated), `Color`, `Hint`. |
| `Zoom` | `gzDay`, `gzWeek` or `gzMonth`. |
| `RowHeight`, `TaskColumnWidth` | The layout (0 hides the task column). |
| `ShowToday`, `ShowWeekends`, `ShowDependencies` | What is drawn. |
| `Today` | The date of the today line (empty: the system's). |
| `ReadOnly` | No dragging. |

Drag a bar to move a task, drag its ends to change its start or finish:
dates snap to days, and `OnTaskChange` can adjust or refuse the change
(`args.allow = false`). The wheel scrolls (Shift for dates), Ctrl+wheel
or + and - zoom; Up and Down select a task, Ctrl+Left and Ctrl+Right move
it a day.

```rust
use ccl::dashboard::gantt::{parse_date, Gantt, GanttTask};

let d = |s| parse_date(s).unwrap();
let freeze = d("2026-12-18");
let g = app.get_mut::<Gantt>(plan).unwrap();
g.add_task(GanttTask::new("Beta", d("2026-11-02"), d("2026-11-13")));
// Nothing moves into the freeze.
g.on_task_change.set(move |_app, _sender, args| args.allow = args.finish < freeze);
```

## FlameGraph

A flame graph (or, with `Icicle`, an icicle chart) of nested time bars for
profiles and traces: a frame's width is its share of the whole, its callees
sit on the next level. Hover shows the name, total and self value; a click
selects a frame (`OnFrameClick`), a double-click zooms into it
(`OnFrameDblClick`, `ZoomOnDoubleClick`), Ctrl+click zooms always, Escape,
Backspace or a right-click zoom out (`OnZoomChange`). `SearchText`
highlights the frames whose names contain it. The arrow keys walk the
frames, Enter zooms in. The data is code, a tree of `FlameFrame`s:

```rust
use ccl::dashboard::flamegraph::{FlameFrame, FlameGraph};

let g = app.get_mut::<FlameGraph>(profile).unwrap();
g.set_root(Some(
    FlameFrame::new("main", 2.0)
        .child(FlameFrame::new("parse", 5.0).child(FlameFrame::new("lex", 14.0)))
        .child(FlameFrame::new("paint", 9.0).color_key(3).tag(42)),
));
g.set_search_text("pa");
```

## Screen readers

| Component | Role | Read as |
|---|---|---|
| KpiCard | Button | `Revenue: $1,284,500, up 8.4% vs last month` |
| Sparkline | Chart | `12 values, lowest 820, highest 1,284, last 1,284` |
| RadialGauge, LinearGauge | Progress bar (slider when not read-only) | `CPU: 72 % (Busy)` |
| HeatMap | Table | the selected cell (`Thu · 12p: 66`), each cell as an item |
| Gantt | List | the selected task with its dates and progress, each task as an item |
