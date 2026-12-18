# CCL documentation

The table of contents of the CCL documentation, a help set of its own (built
into `docs/out/html/ccl`, compiled to `CCL.chm`). `## ` lines are groups,
`- [Title](file.markdown)` lines pages, in reading order. Paths are relative to
`docs/src`; a page outside `ccl/` (such as `../widgetset-porting.md`) is
published under `guides/`. The object model pages and the component reference
are added after these by the generator.

- [Welcome](ccl/index.markdown)

## Building forms

- [Layout and sizing](ccl/guides/layout.markdown)
- [Themes, styles and dark mode](ccl/guides/styles.markdown)
- [Modern look](ccl/guides/modern-look.markdown)
- [High DPI and scaling](ccl/guides/dpi.markdown)
- [Accessibility](ccl/guides/accessibility.markdown)
- [Localization](ccl/guides/localization.markdown)
- [Printing](ccl/guides/printing.markdown)
- [Icons](ccl/guides/icons.markdown)

## Data

- [Data access](ccl/guides/data-access.markdown)
- [Data binding, validation and commands](ccl/guides/binding-validation-commands.markdown)
- [Net: web APIs, schedules and mail](ccl/guides/net.markdown)

## Controls

- [Modern controls](ccl/guides/modern-controls.markdown)
- [Dashboard components](ccl/guides/dashboards.markdown)
- [Diagrams: GraphView](ccl/guides/graphview.markdown)
- [Charts](ccl/guides/charts.markdown)
- [Document views: Markdown and RTF](ccl/guides/document-views.markdown)
- [Animation, Lottie and video](ccl/guides/media.markdown)

## Platforms

- [Platforms and widgetsets](ccl/guides/platforms.markdown)
- [The Skia widgetset](ccl/guides/skia.markdown)
- [The terminal widgetset](ccl/guides/tui.markdown)
- [Android apps](ccl/guides/android.markdown)
- [Skia and Android from other languages](ccl/guides/skia-languages.markdown)
- [Material controls and the gallery](ccl/guides/material.markdown)
- [Writing a widgetset](../widgetset-porting.md)
