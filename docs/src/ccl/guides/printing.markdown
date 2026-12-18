# Printing

CCL prints through the `Printer` (`ccl::printers::printer()`: draw on its
canvas page by page) or, more conveniently, through a **PrintDocument**.

## PrintDocument

Drop a **PrintDocument** (Dialogs and Printing page of the palette) on a form. It needs
CCL's `print-document` feature, which Final Forge turns on for you.

- With no event handler, it prints its **Source** control: a `StringGrid`
  or `ListView` as a table that continues over pages (the header row
  repeats), a `Memo` or `RichEdit` as wrapped text, a `Chart` (or any other
  control) as it is drawn, scaled to the page.
- To draw pages yourself, handle **OnPrintPage**: draw on the canvas inside
  `args.margin_bounds` (points, 1/72 inch) and set `args.has_more_pages`
  while there is more. **OnBeginPrint**, **OnQueryPageSettings** (paper,
  orientation, margins per page) and **OnEndPrint** are there too.
- **HeaderText** and **FooterText** go on every page: `left|center|right`
  with `[Title]`, `[Page]`, `[Pages]`, `[Date]` and `[Time]`, for example
  `|Page [Page] of [Pages]|`.
- Link a **PrintDialog** (page range, printer, copies, or a PDF file), a
  **PageSetupDialog** (margins) and a **PrintPreview** control in the
  Object Inspector.

```rust
fn print_button_click(&mut self, _sender: &Button) {
    let doc = self.controls().PrintDocument1;
    if let Err(e) = ccl::printdoc::print(self, doc) {
        self.status(&format!("Not printed: {e}"));
    }
}
```

`ccl::printdoc::preview` shows the pages in the linked `PrintPreview`, or
in a preview window with Print and Save as PDF buttons;
`ccl::printdoc::page_setup` runs the page setup dialog.

## Printing a control in one line

Without a component, `ccl::printdoc::print_control(app, grid, &options)`
and `preview_control` print a grid, list view, memo, rich edit or chart with
a header and footer (`PrintOptions`: title, header, footer, margins,
orientation, font).
