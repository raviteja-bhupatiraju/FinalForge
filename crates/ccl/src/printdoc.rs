//! `PrintDocument` (N10, feature `print-document`; WinForms'
//! `PrintDocument`) and the print helpers.
//!
//! A `PrintDocument` on a form prints pages the program draws, page by
//! page, in its events:
//!
//! * `OnBeginPrint` (`PrintEventArgs`: set `cancel` to stop),
//! * `OnQueryPageSettings` (`QueryPageSettingsArgs`: change the paper,
//!   orientation or margins of the next page),
//! * `OnPrintPage` (a paint-time event: `canvas`, `PrintPageArgs` with
//!   `page_bounds`, `margin_bounds`, `margins`; set `has_more_pages` for
//!   another page),
//! * `OnEndPrint`.
//!
//! Without an `OnPrintPage` handler it prints its `Source` control: a
//! `StringGrid` or `ListView` as a table that continues over pages (the
//! header rows repeat), a `Memo` or `RichEdit` as wrapped text, anything
//! else (a `Chart`) as it is painted, scaled to the page width.
//! `HeaderText` and `FooterText` go on every page: `left|center|right`
//! parts with `[Title]`, `[Page]`, `[Pages]`, `[Date]` and `[Time]`.
//!
//! Its `PrintDialog`, `PageSetupDialog` and `PrintPreview` properties wire
//! it to those components: [`PrintDocument::print`] asks the print dialog
//! (page range, printer, copies, PDF file) when it has one,
//! [`PrintDocument::page_setup`] runs the page setup dialog and takes its
//! margins, [`PrintDocument::preview`] fills the `PrintPreview` control
//! (feature `print-preview`) or shows the preview window.  Pages are
//! measured in points (1/72 inch), as everything in [`crate::printers`];
//! the imperative `printer()` API is unchanged.
//!
//! The helpers work without a component: [`print_control`],
//! [`preview_control`] and [`control_pages`] (pages of a grid, list view,
//! memo, rich edit or chart), [`text_pages`], [`table_pages`] and
//! [`add_header_footer`].

use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentBase, ComponentId, Operation};
use crate::event::Event;
use crate::graphics::{Canvas, PointF};
use crate::ownerdraw::PaintEvent;
use crate::printers::{
    Page, PageItem, PaperSize, PrinterCanvas, PrinterOrientation, printer, text_width_pt,
};
use crate::types::*;

/// Page margins in points (72 = one inch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Margins {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Default for Margins {
    fn default() -> Self {
        Margins {
            left: 72,
            top: 72,
            right: 72,
            bottom: 72,
        }
    }
}

impl Margins {
    pub fn all(v: i32) -> Margins {
        Margins {
            left: v,
            top: v,
            right: v,
            bottom: v,
        }
    }
}

/// A page's paper, orientation and margins (`PageSettings`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageSettings {
    pub paper: PaperSize,
    pub orientation: PrinterOrientation,
    pub margins: Margins,
}

impl Default for PageSettings {
    fn default() -> Self {
        PageSettings {
            paper: PaperSize::A4,
            orientation: PrinterOrientation::Portrait,
            margins: Margins::default(),
        }
    }
}

impl PageSettings {
    /// The printer's paper and orientation with `margins`.
    pub fn from_printer(margins: Margins) -> PageSettings {
        let (paper, orientation) = printer(|p| (p.paper, p.orientation));
        PageSettings {
            paper,
            orientation,
            margins,
        }
    }
    /// Width and height in points.
    pub fn size(&self) -> (i32, i32) {
        let (w, h) = self.paper.points();
        if self.orientation == PrinterOrientation::Landscape {
            (h, w)
        } else {
            (w, h)
        }
    }
    /// The whole page.
    pub fn page_bounds(&self) -> Rect {
        let (w, h) = self.size();
        Rect::new(0, 0, w, h)
    }
    /// The page within the margins.
    pub fn margin_bounds(&self) -> Rect {
        let (w, h) = self.size();
        let m = self.margins;
        Rect::new(
            m.left,
            m.top,
            (w - m.right).max(m.left + 1),
            (h - m.bottom).max(m.top + 1),
        )
    }
}

/// `OnBeginPrint` / `OnEndPrint` (`PrintEventArgs`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrintEventArgs {
    /// Set in `OnBeginPrint` to print nothing.
    pub cancel: bool,
    /// `OnEndPrint`: the pages made.
    pub page_count: usize,
    /// Whether the pages go to the preview (not to a printer or file).
    pub preview: bool,
}

/// `OnQueryPageSettings`: the settings of page `page` (1-based), to
/// change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QueryPageSettingsArgs {
    pub page: usize,
    pub settings: PageSettings,
    pub cancel: bool,
}

/// `OnPrintPage` (`PrintPageEventArgs`): draw page `page` on the canvas
/// (points; origin at the page's corner, or at the margins with
/// `OriginAtMargins`), set `has_more_pages` for another.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrintPageArgs {
    /// 1-based.
    pub page: usize,
    /// The whole page.
    pub page_bounds: Rect,
    /// The page within the margins (where to draw).
    pub margin_bounds: Rect,
    pub margins: Margins,
    pub settings: PageSettings,
    pub has_more_pages: bool,
    /// Stops printing (the pages so far are dropped).
    pub cancel: bool,
}

/// The most pages one document makes (a handler that never clears
/// `has_more_pages` stops here).
pub const MAX_PAGES: usize = 10_000;

/// A page drawn, with its size in points.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrintedPage {
    pub page: Page,
    pub width: i32,
    pub height: i32,
}

/// `PrintDocument`.
#[derive(Debug)]
pub struct PrintDocument {
    pub(crate) base: ComponentBase,
    document_name: String,
    margins: Margins,
    origin_at_margins: bool,
    header_text: String,
    footer_text: String,
    source: Option<ComponentId>,
    print_dialog: Option<ComponentId>,
    page_setup_dialog: Option<ComponentId>,
    print_preview: Option<ComponentId>,
    /// The pages of the last print or preview.
    pages: Vec<PrintedPage>,
    pub on_begin_print: Event<PrintEventArgs>,
    pub on_query_page_settings: Event<QueryPageSettingsArgs>,
    /// `OnPrintPage`: a paint-time event (handlers get `&App`, the canvas
    /// and the arguments).
    pub on_print_page: PaintEvent<PrintPageArgs>,
    pub on_end_print: Event<PrintEventArgs>,
}

impl Default for PrintDocument {
    fn default() -> Self {
        PrintDocument {
            base: ComponentBase::default(),
            document_name: String::new(),
            margins: Margins::default(),
            origin_at_margins: false,
            header_text: String::new(),
            footer_text: String::new(),
            source: None,
            print_dialog: None,
            page_setup_dialog: None,
            print_preview: None,
            pages: Vec::new(),
            on_begin_print: Event::new(),
            on_query_page_settings: Event::new(),
            on_print_page: PaintEvent::new(),
            on_end_print: Event::new(),
        }
    }
}

impl PrintDocument {
    /// `DocumentName`: the print job's title (and `[Title]`).
    pub fn document_name(&self) -> &str {
        &self.document_name
    }
    pub fn set_document_name(&mut self, v: impl Into<String>) {
        self.document_name = v.into();
    }
    /// The margins (`DefaultPageSettings.Margins`), points.
    pub fn margins(&self) -> Margins {
        self.margins
    }
    pub fn set_margins(&mut self, m: Margins) {
        self.margins = m;
    }
    /// `OriginAtMargins`: the canvas origin is the margins' corner.
    pub fn origin_at_margins(&self) -> bool {
        self.origin_at_margins
    }
    pub fn set_origin_at_margins(&mut self, v: bool) {
        self.origin_at_margins = v;
    }
    /// `HeaderText` / `FooterText`: `left|center|right`, with `[Title]`,
    /// `[Page]`, `[Pages]`, `[Date]`, `[Time]`.
    pub fn header_text(&self) -> &str {
        &self.header_text
    }
    pub fn set_header_text(&mut self, v: impl Into<String>) {
        self.header_text = v.into();
    }
    pub fn footer_text(&self) -> &str {
        &self.footer_text
    }
    pub fn set_footer_text(&mut self, v: impl Into<String>) {
        self.footer_text = v.into();
    }
    /// `Source`: the control printed when there is no `OnPrintPage`.
    pub fn source(&self) -> Option<ComponentId> {
        self.source
    }
    pub fn set_source(&mut self, v: Option<ComponentId>) {
        self.source = v;
    }
    /// `PrintDialog`: asked before printing.
    pub fn print_dialog(&self) -> Option<ComponentId> {
        self.print_dialog
    }
    pub fn set_print_dialog(&mut self, v: Option<ComponentId>) {
        self.print_dialog = v;
    }
    /// `PageSetupDialog`: run by [`page_setup`](Self::page_setup).
    pub fn page_setup_dialog(&self) -> Option<ComponentId> {
        self.page_setup_dialog
    }
    pub fn set_page_setup_dialog(&mut self, v: Option<ComponentId>) {
        self.page_setup_dialog = v;
    }
    /// `PrintPreview`: the control [`preview`](Self::preview) fills.
    pub fn print_preview(&self) -> Option<ComponentId> {
        self.print_preview
    }
    pub fn set_print_preview(&mut self, v: Option<ComponentId>) {
        self.print_preview = v;
    }
    /// The pages of the last print or preview.
    pub fn pages(&self) -> &[PrintedPage] {
        &self.pages
    }

    /// Makes the pages: `OnBeginPrint`, per page `OnQueryPageSettings`
    /// and `OnPrintPage` (or the `Source` control), `OnEndPrint`, then the
    /// header and footer.  `None` when canceled.
    pub fn render(&mut self, app: &mut App, preview: bool) -> Option<Vec<PrintedPage>> {
        let mut begin = PrintEventArgs {
            preview,
            ..Default::default()
        };
        crate::fire!(self.on_begin_print, app, self, &mut begin);
        if begin.cancel {
            return None;
        }
        let base = PageSettings::from_printer(self.margins);
        let mut out: Vec<PrintedPage> = Vec::new();
        // A cancel still ends the job with OnEndPrint (CTRLS-17).
        let mut cancelled = false;
        if !self.on_print_page.is_assigned()
            && let Some(src) = self.source
        {
            let (w, h) = base.size();
            let layout = PrintLayout {
                settings: base,
                font: PrintLayout::default_font(),
            };
            out = control_pages(app, src, &layout)
                .into_iter()
                .map(|page| PrintedPage {
                    page,
                    width: w,
                    height: h,
                })
                .collect();
        } else if self.on_print_page.is_assigned() {
            for page in 1..=MAX_PAGES {
                let mut q = QueryPageSettingsArgs {
                    page,
                    settings: base,
                    cancel: false,
                };
                crate::fire!(self.on_query_page_settings, app, self, &mut q);
                if q.cancel {
                    cancelled = true;
                    break;
                }
                let s = q.settings;
                let (w, h) = s.size();
                let mut canvas = PrinterCanvas::new();
                let mut args = PrintPageArgs {
                    page,
                    page_bounds: s.page_bounds(),
                    margin_bounds: s.margin_bounds(),
                    margins: s.margins,
                    settings: s,
                    has_more_pages: false,
                    cancel: false,
                };
                if self.origin_at_margins {
                    canvas.set_origin(Point::new(s.margins.left, s.margins.top));
                    args.margin_bounds = args.margin_bounds.offset(-s.margins.left, -s.margins.top);
                    args.page_bounds = args.page_bounds.offset(-s.margins.left, -s.margins.top);
                }
                let handlers = self.on_print_page.clone();
                handlers.fire(app, &*self, &mut canvas, &mut args);
                if args.cancel {
                    cancelled = true;
                    break;
                }
                out.push(PrintedPage {
                    page: canvas.take_page(),
                    width: w,
                    height: h,
                });
                if !args.has_more_pages {
                    break;
                }
            }
        }
        let mut end = PrintEventArgs {
            preview,
            page_count: out.len(),
            cancel: cancelled,
        };
        crate::fire!(self.on_end_print, app, self, &mut end);
        if cancelled {
            return None;
        }
        if !self.header_text.is_empty() || !self.footer_text.is_empty() {
            let layout = PrintLayout {
                settings: PageSettings {
                    margins: self.margins,
                    ..base
                },
                font: PrintLayout::default_font(),
            };
            let (n, title) = (out.len(), self.title());
            for (i, p) in out.iter_mut().enumerate() {
                draw_header_footer(
                    &mut p.page,
                    (p.width, p.height),
                    &layout,
                    &self.header_text,
                    &self.footer_text,
                    &title,
                    (i + 1, n),
                );
            }
        }
        self.pages = out.clone();
        Some(out)
    }

    fn title(&self) -> String {
        if self.document_name.is_empty() {
            self.base.name().to_string()
        } else {
            self.document_name.clone()
        }
    }

    /// `Print`: makes the pages, asks the `PrintDialog` (when set; its page
    /// range then applies) and prints them (or writes the PDF chosen
    /// there).  Whether anything was printed.
    pub fn print(&mut self, app: &mut App) -> Result<bool, String> {
        let Some(pages) = self.render(app, false) else {
            return Ok(false);
        };
        let pages = match self.print_dialog {
            Some(d) => {
                let n = pages.len().max(1) as u32;
                let chosen = app
                    .with_taken_as::<crate::extdlgs::PrintDialog, _>(d, |app, dlg| {
                        dlg.min_page = 1;
                        dlg.max_page = n;
                        if dlg.to_page < 1 || dlg.to_page > n {
                            dlg.to_page = n;
                        }
                        dlg.from_page = dlg.from_page.clamp(1, n);
                        dlg.execute(app)
                            .then_some((dlg.print_range, dlg.from_page, dlg.to_page))
                    })
                    .flatten();
                let Some((range, from, to)) = chosen else {
                    return Ok(false);
                };
                if range == crate::extdlgs::PrintRange::PageNums {
                    pages
                        .into_iter()
                        .enumerate()
                        .filter(|(i, _)| (*i as u32 + 1) >= from && (*i as u32 + 1) <= to)
                        .map(|(_, p)| p)
                        .collect()
                } else {
                    pages
                }
            }
            None => pages,
        };
        send_to_printer(&pages, &self.title())?;
        Ok(true)
    }

    /// `PrintPreview`: makes the pages and shows them in the `PrintPreview`
    /// control when one is set (feature `print-preview`), else in the
    /// preview window, whose Print and Save as PDF buttons print them.
    pub fn preview(&mut self, app: &mut App) -> Result<crate::printers::PreviewChoice, String> {
        let Some(pages) = self.render(app, true) else {
            return Ok(crate::printers::PreviewChoice::Close);
        };
        #[cfg(feature = "print-preview")]
        if let Some(pv) = self.print_preview
            && let Some(c) = app.get_mut::<crate::printpreview::PrintPreview>(pv)
        {
            let (w, h) = pages.first().map_or((595, 842), |p| (p.width, p.height));
            c.set_pages(pages.into_iter().map(|p| p.page).collect(), w, h);
            return Ok(crate::printers::PreviewChoice::Close);
        }
        preview_pages(app, &pages, &self.title())
    }

    /// `PageSetupDialog.Execute`: runs the `PageSetupDialog` (when set)
    /// with the document's margins and takes the ones chosen (the paper
    /// and orientation go to the printer).  Whether OK was pressed.
    pub fn page_setup(&mut self, app: &mut App) -> bool {
        let Some(d) = self.page_setup_dialog else {
            return false;
        };
        let m = self.margins;
        let r = app.with_taken_as::<crate::extdlgs::PageSetupDialog, _>(d, |app, dlg| {
            dlg.margin_left = m.left;
            dlg.margin_top = m.top;
            dlg.margin_right = m.right;
            dlg.margin_bottom = m.bottom;
            dlg.execute(app).then_some(Margins {
                left: dlg.margin_left,
                top: dlg.margin_top,
                right: dlg.margin_right,
                bottom: dlg.margin_bottom,
            })
        });
        match r.flatten() {
            Some(m) => {
                self.margins = m;
                true
            }
            None => false,
        }
    }
}

crate::impl_component!(PrintDocument, class = "PrintDocument", base = base);

impl Component for PrintDocument {
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove {
            for r in [
                &mut self.source,
                &mut self.print_dialog,
                &mut self.page_setup_dialog,
                &mut self.print_preview,
            ] {
                if *r == Some(component) {
                    *r = None;
                }
            }
        }
    }
}

crate::published! {
    impl PrintDocument {
        @base base;
        DocumentName: Str { get(s) s.document_name.clone(); set(s, v) s.document_name = v; }
        MarginLeft: Int { get(s) s.margins.left; set(s, v) s.margins.left = v; }
        MarginTop: Int { get(s) s.margins.top; set(s, v) s.margins.top = v; }
        MarginRight: Int { get(s) s.margins.right; set(s, v) s.margins.right = v; }
        MarginBottom: Int { get(s) s.margins.bottom; set(s, v) s.margins.bottom = v; }
        OriginAtMargins: Bool { get(s) s.origin_at_margins; set(s, v) s.origin_at_margins = v; }
        HeaderText: Str { get(s) s.header_text.clone(); set(s, v) s.header_text = v; }
        FooterText: Str { get(s) s.footer_text.clone(); set(s, v) s.footer_text = v; }
        Source: Ref (source, set_source);
        PrintDialog: Ref (print_dialog, set_print_dialog);
        PageSetupDialog: Ref (page_setup_dialog, set_page_setup_dialog);
        PrintPreview: Ref (print_preview, set_print_preview);
        OnBeginPrint: Event (on_begin_print);
        OnQueryPageSettings: Event (on_query_page_settings);
        OnPrintPage: Event (on_print_page);
        OnEndPrint: Event (on_end_print);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<PrintDocument>();
    crate::event::register_args_type::<PrintEventArgs>("ccl::printdoc::PrintEventArgs");
    crate::event::register_args_type::<QueryPageSettingsArgs>(
        "ccl::printdoc::QueryPageSettingsArgs",
    );
    crate::event::register_paint_args_type::<PrintPageArgs>("ccl::printdoc::PrintPageArgs");
}

/// `print(app, PrintDocument1)`: [`PrintDocument::print`] of a document on
/// a form.
pub fn print(app: &mut App, doc: impl Into<ComponentId>) -> Result<bool, String> {
    app.with_taken_as::<PrintDocument, _>(doc, |app, d| d.print(app))
        .unwrap_or(Ok(false))
}

/// [`PrintDocument::preview`] of a document on a form.
pub fn preview(
    app: &mut App,
    doc: impl Into<ComponentId>,
) -> Result<crate::printers::PreviewChoice, String> {
    app.with_taken_as::<PrintDocument, _>(doc, |app, d| d.preview(app))
        .unwrap_or(Ok(crate::printers::PreviewChoice::Close))
}

/// [`PrintDocument::page_setup`] of a document on a form.
pub fn page_setup(app: &mut App, doc: impl Into<ComponentId>) -> bool {
    app.with_taken_as::<PrintDocument, _>(doc, |app, d| d.page_setup(app))
        .unwrap_or(false)
}

// ---- output -------------------------------------------------------------------------

/// Prints `pages` on the printer (or into the PDF file the print dialog
/// chose: `printer().output_file`).
pub fn send_to_printer(pages: &[PrintedPage], title: &str) -> Result<(), String> {
    printer(|p| {
        p.title = title.to_string();
        p.begin_doc();
        for pg in pages {
            p.add_page(pg.page.clone());
        }
        p.end_doc()
    })
}

/// Shows `pages` in the preview window; prints them or saves a PDF as the
/// user chooses there.
pub fn preview_pages(
    app: &mut App,
    pages: &[PrintedPage],
    title: &str,
) -> Result<crate::printers::PreviewChoice, String> {
    let (w, h) = pages.first().map_or_else(
        || printer(|p| (p.page_width(), p.page_height())),
        |p| (p.width, p.height),
    );
    let plain: Vec<Page> = pages.iter().map(|p| p.page.clone()).collect();
    let choice = crate::printers::print_preview(app, &plain, w, h, title);
    match &choice {
        crate::printers::PreviewChoice::Print => send_to_printer(pages, title)?,
        crate::printers::PreviewChoice::SaveAs(f) => {
            std::fs::write(f, crate::printers::pdf(&plain, w, h, title))
                .map_err(|e| format!("{}: {e}", f.display()))?
        }
        crate::printers::PreviewChoice::Close => {}
    }
    Ok(choice)
}

// ---- the print helpers ------------------------------------------------------------------

/// Where helper pages go: the page settings and the body font.
#[derive(Clone, Debug, PartialEq)]
pub struct PrintLayout {
    pub settings: PageSettings,
    pub font: Font,
}

impl Default for PrintLayout {
    fn default() -> Self {
        PrintLayout {
            settings: PageSettings::default(),
            font: PrintLayout::default_font(),
        }
    }
}

impl PrintLayout {
    /// Helvetica 9 points.
    pub fn default_font() -> Font {
        Font {
            name: "Helvetica".into(),
            size: 9,
            color: Color::BLACK,
            style: Default::default(),
        }
    }
    /// The printer's paper with `margins`.
    pub fn from_printer(margins: Margins) -> PrintLayout {
        PrintLayout {
            settings: PageSettings::from_printer(margins),
            font: PrintLayout::default_font(),
        }
    }
    fn body(&self) -> Rect {
        self.settings.margin_bounds()
    }
    fn line_height(&self, f: &Font) -> i32 {
        ((if f.size > 0 { f.size } else { 9 }) as f64 * 1.3).ceil() as i32
    }
}

/// Options of [`print_control`] and [`preview_control`].
#[derive(Clone, Debug, PartialEq)]
pub struct PrintOptions {
    /// The job's title and `[Title]`.
    pub title: String,
    /// `left|center|right` with `[Title]`, `[Page]`, `[Pages]`, `[Date]`,
    /// `[Time]` (empty: none).
    pub header: String,
    pub footer: String,
    pub margins: Margins,
    /// Changes the printer's orientation first.
    pub orientation: Option<PrinterOrientation>,
    pub font: Font,
    /// Ask the print dialog (page range, printer, copies) before printing.
    pub show_dialog: bool,
}

impl Default for PrintOptions {
    fn default() -> Self {
        PrintOptions {
            title: String::new(),
            header: "[Title]||[Date]".into(),
            footer: "|Page [Page] of [Pages]|".into(),
            margins: Margins::all(54),
            orientation: None,
            font: PrintLayout::default_font(),
            show_dialog: true,
        }
    }
}

/// Text shortened with `...` to fit `width` points.
fn fit(text: &str, f: &Font, width: f64) -> String {
    if text_width_pt(text, f) <= width {
        return text.to_string();
    }
    // Widths add up per character: one pass for the longest prefix that
    // fits with the ellipsis.
    let room = width - text_width_pt("...", f);
    let (mut used, mut end) = (0.0, 0);
    for (i, ch) in text.char_indices() {
        used += text_width_pt(ch.encode_utf8(&mut [0; 4]), f);
        if used > room {
            break;
        }
        end = i + ch.len_utf8();
    }
    format!("{}...", &text[..end])
}

/// One table: the header rows (repeated on every page), the body rows and
/// the column widths (any unit; scaled to the page width when wider) and
/// alignments.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub header: Vec<Vec<String>>,
    pub rows: Vec<Vec<String>>,
    pub widths: Vec<i32>,
    pub alignments: Vec<Alignment>,
}

/// The pages of a table: rows continue over pages, the header rows repeat,
/// columns are scaled to the body width when wider (in points, a pixel is
/// 3/4 point), cell text cut with `...`.
pub fn table_pages(table: &Table, layout: &PrintLayout) -> Vec<Page> {
    let body = layout.body();
    let f = &layout.font;
    let bold = f.clone().with_style(FontStyle::Bold);
    let row_h = layout.line_height(f) + 4;
    let total: f64 = table
        .widths
        .iter()
        .map(|w| *w as f64 * 0.75)
        .sum::<f64>()
        .max(1.0);
    let scale = (body.width() as f64 / total).min(1.0);
    let widths: Vec<i32> = table
        .widths
        .iter()
        .map(|w| (*w as f64 * 0.75 * scale).round().max(4.0) as i32)
        .collect();
    let mut pages = Vec::new();
    let mut c = PrinterCanvas::new();
    let mut y = body.top;
    let draw_row = |c: &mut PrinterCanvas, y: i32, cells: &[String], header: bool| {
        let mut x = body.left;
        for (i, w) in widths.iter().enumerate() {
            let r = Rect::bounds(x, y, *w, row_h);
            if header {
                c.fill_rect(r, Color::Rgb(230, 230, 230));
            }
            c.frame_rect(r, Color::Rgb(160, 160, 160));
            let text = cells.get(i).map_or("", |s| s.as_str());
            let font = if header { &bold } else { f };
            let t = fit(text, font, (*w - 6) as f64);
            let tw = text_width_pt(&t, font).ceil() as i32;
            let tx = match table.alignments.get(i) {
                Some(Alignment::RightJustify) if !header => x + w - 3 - tw,
                Some(Alignment::Center) => x + (w - tw) / 2,
                _ => x + 3,
            };
            c.text_out(Point::new(tx, y + 2), &t, font, Color::BLACK);
            x += w;
        }
    };
    let header_h = table.header.len() as i32 * row_h;
    let mut started = false;
    for row in &table.rows {
        if !started || y + row_h > body.bottom {
            if started {
                pages.push(c.take_page());
            }
            started = true;
            y = body.top;
            for h in &table.header {
                draw_row(&mut c, y, h, true);
                y += row_h;
            }
            // A page too short for one row still gets one.
            if y + row_h > body.bottom && y > body.top + header_h {
                y = body.top + header_h;
            }
        }
        draw_row(&mut c, y, row, false);
        y += row_h;
    }
    if !started {
        for h in &table.header {
            draw_row(&mut c, y, h, true);
            y += row_h;
        }
    }
    pages.push(c.take_page());
    pages
}

/// Breaks `text` into lines no wider than `width` points (words kept
/// whole; a word wider than the line is cut).
pub fn wrap_text(text: &str, f: &Font, width: f64) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let para = para.trim_end_matches('\r');
        if para.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut line = String::new();
        for word in para.split(' ') {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if text_width_pt(&candidate, f) <= width
                || line.is_empty() && text_width_pt(word, f) <= width
            {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            // A word wider than the line, cut into pieces.
            let mut piece = String::new();
            for ch in word.chars() {
                piece.push(ch);
                if text_width_pt(&piece, f) > width && piece.chars().count() > 1 {
                    let last = piece.pop().unwrap_or(' ');
                    out.push(std::mem::take(&mut piece));
                    piece.push(last);
                }
            }
            line = piece;
        }
        out.push(line);
    }
    out
}

/// The pages of text (a memo's lines, a rich edit's text), wrapped to the
/// body width.
pub fn text_pages(text: &str, layout: &PrintLayout) -> Vec<Page> {
    let body = layout.body();
    let f = &layout.font;
    let lh = layout.line_height(f);
    let mut pages = Vec::new();
    let mut c = PrinterCanvas::new();
    let mut y = body.top;
    for line in wrap_text(text, f, body.width() as f64) {
        if y + lh > body.bottom && y > body.top {
            pages.push(c.take_page());
            y = body.top;
        }
        if !line.is_empty() {
            c.text_out(Point::new(body.left, y), &line, f, Color::BLACK);
        }
        y += lh;
    }
    pages.push(c.take_page());
    pages
}

/// `page` scaled by `s` and moved by `(dx, dy)` (points).
pub fn transform_page(page: &Page, s: f64, dx: i32, dy: i32) -> Page {
    let p = |q: Point| {
        Point::new(
            dx + (q.x as f64 * s).round() as i32,
            dy + (q.y as f64 * s).round() as i32,
        )
    };
    let r = |q: Rect| {
        Rect::new(
            dx + (q.left as f64 * s).round() as i32,
            dy + (q.top as f64 * s).round() as i32,
            dx + (q.right as f64 * s).round() as i32,
            dy + (q.bottom as f64 * s).round() as i32,
        )
    };
    let font = |f: &Font| {
        let mut f = f.clone();
        f.size = ((if f.size > 0 { f.size } else { 10 }) as f64 * s)
            .round()
            .max(1.0) as i32;
        f
    };
    let items = page
        .items
        .iter()
        .map(|it| match it {
            PageItem::Fill(q, c) => PageItem::Fill(r(*q), *c),
            PageItem::Frame(q, c) => PageItem::Frame(r(*q), *c),
            PageItem::Line(a, b, c, st) => PageItem::Line(p(*a), p(*b), *c, *st),
            PageItem::Text(q, t, f, c) => PageItem::Text(p(*q), t.clone(), font(f), *c),
            PageItem::Polygon(pts, c) => PageItem::Polygon(pts.iter().map(|q| p(*q)).collect(), *c),
            PageItem::Image(q, img) => PageItem::Picture(
                r(Rect::bounds(q.x, q.y, img.width, img.height)),
                img.clone(),
            ),
            PageItem::Clip(q) => PageItem::Clip(q.map(r)),
            PageItem::Path(path, c, rule) => PageItem::Path(
                path.iter()
                    .map(|poly| {
                        poly.iter()
                            .map(|(x, y)| (dx as f64 + x * s, dy as f64 + y * s))
                            .collect::<Vec<PointF>>()
                    })
                    .collect(),
                *c,
                *rule,
            ),
            PageItem::Picture(q, img) => PageItem::Picture(r(*q), img.clone()),
            PageItem::RotatedText(q, t, f, c, a) => {
                PageItem::RotatedText(p(*q), t.clone(), font(f), *c, *a)
            }
        })
        .collect();
    Page { items }
}

/// A control as it paints (a chart, a picture), scaled to the body width
/// (at most its size in points) at the top of one page.
pub fn painted_pages(app: &App, id: ComponentId, layout: &PrintLayout) -> Vec<Page> {
    let Some(c) = app.control(id) else {
        return vec![Page::default()];
    };
    let Some(info) = app.paint_info(id) else {
        return vec![Page::default()];
    };
    let mut canvas = PrinterCanvas::new();
    let (w, h) = (c.ctl().width().max(1), c.ctl().height().max(1));
    canvas.set_clip(Some(Rect::bounds(0, 0, w, h)));
    c.paint_with_app(app, &mut canvas, &info);
    canvas.set_clip(None);
    let body = layout.body();
    let s = (body.width() as f64 / w as f64)
        .min(body.height() as f64 / h as f64)
        .min(0.75);
    vec![transform_page(canvas.page(), s, body.left, body.top)]
}

/// The pages of a control: a `StringGrid` or `ListView` as a table, a
/// `Memo` or `RichEdit` as text, a `DBGrid`'s... anything else as painted
/// ([`painted_pages`]).
pub fn control_pages(app: &App, id: ComponentId, layout: &PrintLayout) -> Vec<Page> {
    if let Some(g) = app.get::<crate::grids::StringGrid>(id) {
        let fixed = g.fixed_rows().min(g.row_count());
        let row = |r: usize| {
            (0..g.col_count())
                .map(|c| g.cell(c, r).to_string())
                .collect::<Vec<_>>()
        };
        let table = Table {
            header: (0..fixed).map(row).collect(),
            rows: (fixed..g.row_count()).map(row).collect(),
            widths: (0..g.col_count()).map(|c| g.col_width(c)).collect(),
            alignments: Vec::new(),
        };
        return table_pages(&table, layout);
    }
    if let Some(lv) = app.get::<crate::comctrls::ListView>(id) {
        let cols: Vec<_> = lv.columns().iter().cloned().collect();
        let table = if cols.is_empty() {
            Table {
                header: Vec::new(),
                rows: lv.items().iter().map(|i| vec![i.caption.clone()]).collect(),
                widths: vec![600],
                alignments: Vec::new(),
            }
        } else {
            Table {
                header: vec![cols.iter().map(|c| c.caption.clone()).collect()],
                rows: lv
                    .items()
                    .iter()
                    .map(|i| (0..cols.len()).map(|c| i.text(c).to_string()).collect())
                    .collect(),
                widths: cols.iter().map(|c| c.width.max(20)).collect(),
                alignments: cols.iter().map(|c| c.alignment).collect(),
            }
        };
        return table_pages(&table, layout);
    }
    if let Some(m) = app.get::<crate::stdctrls::Memo>(id) {
        return text_pages(&m.lines().to_vec().join("\n"), layout);
    }
    if let Some(r) = app.get::<crate::richedit::RichEdit>(id) {
        return text_pages(&r.lines().join("\n"), layout);
    }
    painted_pages(app, id, layout)
}

/// `[Title]`, `[Page]`, `[Pages]`, `[Date]`, `[Time]` filled in.
fn fill_fields(s: &str, title: &str, page: usize, pages: usize) -> String {
    let now = crate::datetime::DateTime::now();
    #[cfg(feature = "i18n")]
    let (date, time) = {
        let f = crate::i18n::format_settings();
        (f.format_date(now.date), f.format_time(now.time))
    };
    #[cfg(not(feature = "i18n"))]
    let (date, time) = (now.date.to_string(), crate::datetime::format("hh:nn", now));
    s.replace("[Title]", title)
        .replace("[Page]", &page.to_string())
        .replace("[Pages]", &pages.to_string())
        .replace("[Date]", &date)
        .replace("[Time]", &time)
}

/// Draws a header (in the top margin) and a footer (in the bottom margin)
/// on one page, page `n` of `total`: `left|center|right` parts.
fn draw_header_footer(
    page: &mut Page,
    (w, h): (i32, i32),
    layout: &PrintLayout,
    header: &str,
    footer: &str,
    title: &str,
    (n, total): (usize, usize),
) {
    let m = layout.settings.margins;
    let f = &layout.font;
    let lh = layout.line_height(f);
    let mut c = PrinterCanvas::new();
    let line = |c: &mut PrinterCanvas, text: &str, y: i32| {
        let parts: Vec<String> = text
            .split('|')
            .map(|p| fill_fields(p, title, n, total))
            .collect();
        let (left, right) = (m.left, w - m.right);
        for (i, p) in parts.iter().enumerate().take(3) {
            if p.is_empty() {
                continue;
            }
            let tw = text_width_pt(p, f).ceil() as i32;
            let x = match (i, parts.len()) {
                (0, _) => left,
                (1, _) => (left + right - tw) / 2,
                _ => right - tw,
            };
            c.text_out(Point::new(x, y), p, f, Color::BLACK);
        }
    };
    if !header.is_empty() {
        let y = (m.top - lh - 8).max(4);
        line(&mut c, header, y);
        c.line(
            Point::new(m.left, y + lh + 2),
            Point::new(w - m.right, y + lh + 2),
            Color::Rgb(128, 128, 128),
            crate::graphics::PenStyle::Solid,
        );
    }
    if !footer.is_empty() {
        let y = (h - m.bottom + 8).min(h - lh - 4);
        line(&mut c, footer, y);
    }
    page.items.extend(c.take_page().items);
}

/// Adds a header and footer to every page (see [`PrintOptions::header`]).
pub fn add_header_footer(
    pages: &mut [Page],
    layout: &PrintLayout,
    header: &str,
    footer: &str,
    title: &str,
) {
    let (w, h) = layout.settings.size();
    let total = pages.len();
    for (i, p) in pages.iter_mut().enumerate() {
        draw_header_footer(p, (w, h), layout, header, footer, title, (i + 1, total));
    }
}

/// The finished pages of control `id` under `options` (header and footer
/// included).
pub fn print_control_pages(
    app: &mut App,
    id: ComponentId,
    options: &PrintOptions,
) -> Vec<PrintedPage> {
    if let Some(o) = options.orientation {
        printer(|p| p.orientation = o);
    }
    let layout = PrintLayout {
        settings: PageSettings::from_printer(options.margins),
        font: options.font.clone(),
    };
    let mut pages = control_pages(app, id, &layout);
    let footer = translated_footer(&options.footer);
    add_header_footer(
        &mut pages,
        &layout,
        &options.header,
        &footer,
        &options.title,
    );
    let (w, h) = layout.settings.size();
    pages
        .into_iter()
        .map(|page| PrintedPage {
            page,
            width: w,
            height: h,
        })
        .collect()
}

/// The default footer in the UI culture (`Seite 1 von 3`).
fn translated_footer(footer: &str) -> String {
    #[cfg(feature = "i18n")]
    if footer.contains("Page [Page] of [Pages]") {
        return footer.replace(
            "Page [Page] of [Pages]",
            &format!(
                "{} [Page] {} [Pages]",
                crate::bstr!("Page"),
                crate::bstr!("of")
            ),
        );
    }
    footer.to_string()
}

/// Prints control `id` (a grid, list view, memo, rich edit, chart): asks
/// the print dialog first (with `show_dialog`), then prints the pages (or
/// the range chosen) on the printer or into the PDF chosen.  Whether it
/// printed.
pub fn print_control(
    app: &mut App,
    id: ComponentId,
    options: &PrintOptions,
) -> Result<bool, String> {
    let pages = print_control_pages(app, id, options);
    let pages = if options.show_dialog {
        let d = app.create::<crate::extdlgs::PrintDialog>(None);
        let n = pages.len().max(1) as u32;
        let r = app
            .with_taken_as::<crate::extdlgs::PrintDialog, _>(d, |app, dlg| {
                dlg.max_page = n;
                dlg.to_page = n;
                dlg.options
                    .include(crate::extdlgs::PrintDialogOption::PageNums);
                dlg.execute(app)
                    .then_some((dlg.print_range, dlg.from_page, dlg.to_page))
            })
            .flatten();
        app.destroy(d);
        let Some((range, from, to)) = r else {
            return Ok(false);
        };
        if range == crate::extdlgs::PrintRange::PageNums {
            pages
                .into_iter()
                .enumerate()
                .filter(|(i, _)| (*i as u32 + 1) >= from && (*i as u32 + 1) <= to)
                .map(|(_, p)| p)
                .collect()
        } else {
            pages
        }
    } else {
        pages
    };
    send_to_printer(&pages, &options.title)?;
    Ok(true)
}

/// Shows control `id`'s pages in the preview window (Print and Save as PDF
/// there).
pub fn preview_control(
    app: &mut App,
    id: ComponentId,
    options: &PrintOptions,
) -> Result<crate::printers::PreviewChoice, String> {
    let pages = print_control_pages(app, id, options);
    preview_pages(app, &pages, &options.title)
}
