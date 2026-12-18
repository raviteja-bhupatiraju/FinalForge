# Charts

The **Charts** package adds `Chart` and `ChartToolset` to the Tool Palette
(page **Charts**). It is one of the packages Final Forge installs by
default (**Component > Reset Packages** installs it again if you removed
it), and it is aimed first at **scientific** work: log-log plots, error
bars, fits, histograms, stacked panes that share an x axis, a secondary
axis, measuring with cursors. Business charts (bars, areas, pies) and the
building blocks of finance charts use the same parts.

A program that has a `Chart` on a form depends on the package: Final Forge
adds `ccl-charts = { path = ".../packages/charts" }` to the project's
`Cargo.toml` when you save the form, and the code says
`ccl_charts::chart::Chart`.

Forms saved before the chart moved out of the CCL core load unchanged:
the class and property names are the same (`Chart`, `Series`, `LeftAxis`,
`Values`...).

## The parts

A chart has **panes** (plot areas stacked top to bottom), each with up to
four **axes** (left, right, bottom, top), and **series** drawn on them.
**Annotations** (lines, bands, arrows, shapes, text), a **legend**, a title
and a **toolset** with the mouse tools complete it.

| Series kind | Shows | Notes |
|---|---|---|
| `skLine` | a line | `LineStyle`, `LineWidth`, `Step` (pre, mid, post), `Smooth` (monotone cubic or Catmull-Rom), markers |
| `skPoint` | markers (a scatter plot) | `Marker`, `MarkerSize`; `Sizes` make a bubble chart, `ColorValues` color by value (`ColorMap`) |
| `skArea` | an area to a baseline | `Stacked`, `Percent` (100 %), `Baseline` |
| `skBar` | bars | `Stacked`, `Percent`, `Horizontal`, `BarWidth`; several bar series stand side by side |
| `skErrorBar` | whiskers | `XError`, `YError` (`0.5` or `lower,upper`), `CapSize`; points and lines show their errors too |
| `skBand` | the area between `Values` and `Values2` | an uncertainty envelope, a confidence band |
| `skHistogram` | the histogram of the values | `BinRule` (fixed, Sturges, Scott, Freedman-Diaconis, fixed width), `Bins`, `BinWidth`, `HistMode` (count, density, cumulative) |
| `skPie` | a pie | `Donut` above 0 makes a donut |
| `skConstantLine` | a reference line | at the first value; `Vertical` for an x |

Each series' `Values` are lines `label=value` (a text label, the x is the
position), `x=value` (a number before the `=` is the x) or just `value`;
add `;clRed` for a point's own color. `Values2`, `XError`, `YError`,
`Sizes` and `ColorValues` hold the other columns. A form stores up to
20 000 points per series; more belong in code or in a dataset.

## Axes

`LeftAxis`, `BottomAxis`, `RightAxis` and `TopAxis` are the main pane's
axes (a pane of `Panes` has its own four). A series says which it is
measured on with `Pane`, `XAxis` (`xaBottom`, `xaTop`) and `YAxis`
(`yaLeft`, `yaRight`); a right or top axis shows as soon as a series uses
it.

An axis is linear, `Logarithmic` (whole decades, minor ticks at 2 to 9),
`DateTime` (calendar ticks from seconds to years, the format follows the
step) or `Category` (the labels of the data). It has `Title` and `Units`
(`Voltage (V)`), `Inverted`, a fixed `Range` (`UseMin`, `UseMax`), `Padding`,
`MinorTicks`, `MinorGrid` and a `NumberFormat`: `nfAuto`, `nfFixed`,
`nfScientific` (`1.2e-3`), `nfEngineering` (`12e-3`), `nfSI` (`1.2m`,
`15k`) or `nfPercent`. `MarksFormat` (`%.2f`, `#,##0.00`) still works and
wins when set.

## Panes

`Panes` adds plot areas below the main one. `Weight` is a pane's share
of the height (`MainWeight` the main pane's), `ShareX` makes its x axis
follow the main pane's range and zoom, so a residual plot sits under a
fit and zooms with it. Plots align on the left and right whatever the
width of their labels.

## Annotations

`Annotations` hold `akHLine`, `akVLine`, `akHSpan`, `akVSpan` (bands),
`akLine`, `akArrow`, `akRect`, `akEllipse` and `akText`. `Anchor` says what
the coordinates are: `anData` (axis values; they move with the zoom),
`anFraction` (0 to 1 of the plot area) or `anPixel`.

## Look

`Theme` is `ctAuto` (light or dark from the control's color; high contrast
uses the system colors), `ctLight` or `ctDark`. `Palette` is `cpDefault`,
`cpColorBlind` (Okabe-Ito), `cpMonochrome` (grays with line patterns and
marker shapes told apart, for print) or `cpViridis`. `LegendPosition`
puts the legend at a side or inside a corner; a click on an entry hides
its series with the toolset's `ctLegendToggle`.

Lines and shapes are drawn as antialiased paths and rules are crisp, at
any scale; text is the platform's.

## Tools

Put a `ChartToolset` on the form and set the chart's `Toolset`. A tool is
a kind, a mouse button and the keys that must be down:

| Tool | What it does |
|---|---|
| `ctZoomDrag` | drag a rectangle to zoom in; drag left to show everything; start on an axis' labels to zoom that axis alone |
| `ctZoomWheel` | the wheel zooms around the mouse (over an axis: that axis) |
| `ctPanDrag`, `ctPanWheel` | drag or Shift+wheel moves the view (from an axis: that axis) |
| `ctDataPointHint` | a tooltip with the point's formatted values, error bars included |
| `ctCrosshair` | dotted lines through the mouse |
| `ctDataCursor` | clicks place cursor A and B; the readout shows both and the difference and slope |
| `ctSelect` | a rubber band selects points (`OnSelectionChanged`) |
| `ctLegendToggle` | a click on a legend entry shows or hides its series |
| `ctReset` | a double click shows everything |

`ChartToolset.scientific()` in code adds a good set of them. The keyboard
works without a toolset when the chart has focus: Left and Right move the
cursor point by point (Shift: ten at a time), Up and Down change series,
`+` and `-` zoom, Home shows everything, Backspace goes back one zoom,
Page Up and Page Down pan, Enter raises `OnPointClick`, Ctrl+C copies the
image and Escape clears the cursors. Screen readers hear the title, the
series with their sizes and ranges, and the point the cursor is on.

## Big and live data

Series keep their data in columns of `f64`. Lines of sorted data are
reduced to what shows: per pixel column the first, minimum, maximum and
last point, so spikes survive and a million points pan smoothly (over
300 000 visible points the work is spread over the CPU cores). A series'
`Decimation` can be `dmLttb` (largest-triangle-three-buckets: the shape
with fewer points) or `dmNone`; the reduced lines are kept until the view
or the data change. Dense
scatter plots draw one marker per pixel cell. Set data from code:

```rust
let s = chart.add_series(SeriesKind::Point, "measured");
let s = chart.series_mut().get_mut(s).unwrap();
s.set_xy(&x, &y);
s.data.set_yerr(&errors.iter().map(|e| (*e, *e)).collect::<Vec<_>>());
```

A live series is a ring buffer: set `RingSize`, call `append_point` as
samples arrive, and `LiveWindow` keeps the x axis on the newest span.

```rust
chart.series_mut().get_mut(0).unwrap().ring_size = 5000;
chart.series_mut().get_mut(0).unwrap().apply_ring();
chart.set_live_window(30.0);
// in a timer:
chart.append_point(0, t, value);
```

## From a dataset

Set the chart's `DataSource` to a `DataSource` and fill each series'
`XField`, `YField` (and `Y2Field`, `XErrorField`, `YErrorField`,
`LabelField`, `SizeField`, `ColorField`). The chart rereads the data when
the dataset changes.

## Export

```rust
chart.save_png("figure.png", 300)?;          // any DPI
chart.save_svg(&app, "figure.svg")?;          // vector, text as text
chart.save_pdf("figure.pdf")?;               // through the print layer
chart.copy_image_to_clipboard(&mut app);     // PNG, SVG and the data as text
```

`chart.add_linear_fit(series)` and `add_power_fit(series)` add a fitted
line whose title is its equation and R squared.

Printing a chart with the print preview or `printdoc` paints it onto the
page as it is on the screen.

## The Chart Editor

Double-click a chart: the editor has the series (add a line, bar, area,
pie, scatter, band or histogram series with sample data, reorder, delete),
the primary and secondary axes, the panes, the annotations and the
chart's own properties, with a live preview. On an empty chart the
designer shows two sample curves.

## Not in this package

Treemap, sunburst, Sankey and 3D charts do not fit a plot of axes and
are not included. Heat maps, contour plots, box and violin plots, polar
and radar charts, candlestick and OHLC charts with indicators, waterfall
and funnel charts, regression lines with their equation, FFT helpers and
vector fields are planned next; the pane and axis machinery is meant for
them.
