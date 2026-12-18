//! Printing (Delphi's `Printers` unit): `printer()` is the `Printer`,
//! `begin_doc`, draw on `canvas()` (any [`Canvas`] drawing works: text,
//! lines, rectangles, polygons, images), `new_page`, `end_doc`.  Pages are
//! measured in points (1/72 inch) and text in Helvetica's (Arial's)
//! widths, so a page looks the same printed, as PDF and in the preview.
//!
//! Where the pages go: the chosen printer (GDI on Windows, `lp` elsewhere),
//! or a PDF file (`set_output_file`, "Save as PDF" in the print dialog).
//! [`print_preview`] shows them first.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use crate::graphics::{Canvas, FillRule, Image, ImageFilter, PenStyle, PointF, TextMetrics};
use crate::types::*;

crate::ccl_enum! {
    /// `Orientation`.
    pub enum PrinterOrientation {
        Portrait => "poPortrait",
        Landscape => "poLandscape",
    }
}

crate::ccl_enum! {
    /// The paper.
    pub enum PaperSize {
        A4 => "psA4",
        Letter => "psLetter",
        Legal => "psLegal",
        A5 => "psA5",
        A3 => "psA3",
    }
}

impl PaperSize {
    /// Width and height in points, portrait.
    pub fn points(self) -> (i32, i32) {
        match self {
            PaperSize::A4 => (595, 842),
            PaperSize::Letter => (612, 792),
            PaperSize::Legal => (612, 1008),
            PaperSize::A5 => (420, 595),
            PaperSize::A3 => (842, 1191),
        }
    }
}

// ---- metrics ----------------------------------------------------------------

/// Helvetica's widths (1/1000 em) for 32..=126.
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
/// Helvetica-Bold's.
const HELVETICA_BOLD: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667,
    611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556,
    278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
];

fn monospace(f: &Font) -> bool {
    let n = f.name.to_ascii_lowercase();
    ["courier", "consolas", "mono", "fixed", "cascadia", "menlo"]
        .iter()
        .any(|m| n.contains(m))
}

fn size_of(f: &Font) -> f64 {
    if f.size > 0 { f.size as f64 } else { 10.0 }
}

/// The width of `text` in points, in the printed font.
pub fn text_width_pt(text: &str, f: &Font) -> f64 {
    let size = size_of(f);
    if monospace(f) {
        return text.chars().count() as f64 * 0.6 * size;
    }
    let table = if f.style.contains(FontStyle::Bold) {
        &HELVETICA_BOLD
    } else {
        &HELVETICA
    };
    text.chars()
        .map(|c| {
            table
                .get((c as u32).wrapping_sub(32) as usize)
                .copied()
                .unwrap_or(556) as f64
        })
        .sum::<f64>()
        * size
        / 1000.0
}

// ---- pages ------------------------------------------------------------------

/// What is drawn on a page.
#[derive(Clone, Debug, PartialEq)]
pub enum PageItem {
    Fill(Rect, Color),
    Frame(Rect, Color),
    Line(Point, Point, Color, PenStyle),
    Text(Point, String, Font, Color),
    Polygon(Vec<Point>, Color),
    Image(Point, Image),
    Clip(Option<Rect>),
    /// A filled path (pen widths, curves, rounded corners), in points.
    Path(Vec<Vec<PointF>>, Color, FillRule),
    /// An image scaled into a rectangle (`StretchDraw`, opacity applied).
    Picture(Rect, Image),
    /// Text rotated by tenths of a degree about its top-left corner.
    RotatedText(Point, String, Font, Color, i32),
}

/// A printed page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub items: Vec<PageItem>,
}

/// The printer's canvas: records the page.
#[derive(Debug, Default)]
pub struct PrinterCanvas {
    page: Page,
    origin: Point,
    clip: Option<Rect>,
}

impl PrinterCanvas {
    /// A canvas recording a new page.
    pub fn new() -> PrinterCanvas {
        PrinterCanvas::default()
    }
    /// The page drawn so far.
    pub fn page(&self) -> &Page {
        &self.page
    }
    /// Takes the page drawn (the canvas starts a new one, origin and clip
    /// reset).
    pub fn take_page(&mut self) -> Page {
        std::mem::take(self).page
    }
}

impl TextMetrics for PrinterCanvas {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        Size::new(
            text_width_pt(text, font).ceil() as i32,
            (size_of(font) * 1.15).ceil() as i32,
        )
    }
}

impl Canvas for PrinterCanvas {
    fn frame_thickness(&self) -> Size {
        Size::new(1, 1)
    }
    fn fill_rect(&mut self, r: Rect, color: Color) {
        self.page.items.push(PageItem::Fill(
            r.offset(self.origin.x, self.origin.y),
            color,
        ));
    }
    fn frame_rect(&mut self, r: Rect, color: Color) {
        self.page.items.push(PageItem::Frame(
            r.offset(self.origin.x, self.origin.y),
            color,
        ));
    }
    fn line(&mut self, from: Point, to: Point, color: Color, style: PenStyle) {
        let o = self.origin;
        self.page.items.push(PageItem::Line(
            Point::new(from.x + o.x, from.y + o.y),
            Point::new(to.x + o.x, to.y + o.y),
            color,
            style,
        ));
    }
    fn text_out(&mut self, pos: Point, text: &str, font: &Font, color: Color) {
        self.page.items.push(PageItem::Text(
            Point::new(pos.x + self.origin.x, pos.y + self.origin.y),
            text.to_string(),
            font.clone(),
            color,
        ));
    }
    fn fill_polygon(&mut self, pts: &[Point], color: Color) {
        let o = self.origin;
        self.page.items.push(PageItem::Polygon(
            pts.iter()
                .map(|p| Point::new(p.x + o.x, p.y + o.y))
                .collect(),
            color,
        ));
    }
    fn draw_image(&mut self, pos: Point, img: &Image) {
        // An icon prints from its vector source, at four times the size.
        if let Some(v) = crate::graphics::vector_image(img, img.width * 4, img.height * 4) {
            let dest = Rect::bounds(
                pos.x + self.origin.x,
                pos.y + self.origin.y,
                img.width,
                img.height,
            );
            self.page.items.push(PageItem::Picture(dest, (*v).clone()));
            return;
        }
        self.page.items.push(PageItem::Image(
            Point::new(pos.x + self.origin.x, pos.y + self.origin.y),
            img.clone(),
        ));
    }
    fn fill_path(&mut self, path: &[Vec<PointF>], color: Color, rule: FillRule) {
        let (ox, oy) = (self.origin.x as f64, self.origin.y as f64);
        let moved = path
            .iter()
            .map(|p| p.iter().map(|(x, y)| (x + ox, y + oy)).collect())
            .collect();
        self.page.items.push(PageItem::Path(moved, color, rule));
    }
    fn draw_image_ex(
        &mut self,
        dest: Rect,
        img: &Image,
        src: Rect,
        opacity: u8,
        _filter: ImageFilter,
    ) {
        // The image keeps its resolution; the printer scales it.
        let mut part = if src == Rect::new(0, 0, img.width, img.height) {
            img.clone()
        } else {
            img.sub_image(src)
        };
        if opacity < 255 {
            part.multiply_alpha(opacity);
        }
        self.page.items.push(PageItem::Picture(
            dest.offset(self.origin.x, self.origin.y),
            part,
        ));
    }
    fn text_out_rotated(&mut self, pos: Point, text: &str, font: &Font, color: Color, angle: i32) {
        self.page.items.push(PageItem::RotatedText(
            pos.offset(self.origin.x, self.origin.y),
            text.to_string(),
            font.clone(),
            color,
            angle,
        ));
    }
    fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect> {
        let o = self.origin;
        let r = r.map(|r| r.offset(o.x, o.y));
        self.page.items.push(PageItem::Clip(r));
        std::mem::replace(&mut self.clip, r).map(|c| c.offset(-o.x, -o.y))
    }
    fn set_origin(&mut self, origin: Point) -> Point {
        std::mem::replace(&mut self.origin, origin)
    }
    fn origin(&self) -> Point {
        self.origin
    }
}

/// Draws `page` on any canvas, `scale` canvas pixels per point (the
/// preview).
pub fn draw_page(page: &Page, c: &mut dyn Canvas, at: Point, scale: f64) {
    let p = |q: Point| {
        Point::new(
            at.x + (q.x as f64 * scale).round() as i32,
            at.y + (q.y as f64 * scale).round() as i32,
        )
    };
    let r = |q: Rect| {
        Rect::new(
            at.x + (q.left as f64 * scale).round() as i32,
            at.y + (q.top as f64 * scale).round() as i32,
            at.x + (q.right as f64 * scale).round() as i32,
            at.y + (q.bottom as f64 * scale).round() as i32,
        )
    };
    // The caller's clip (the page's slot in a preview) stays: the page's
    // own clips are inside it.
    let outer = c.set_clip(None);
    c.set_clip(outer);
    for it in &page.items {
        match it {
            PageItem::Fill(q, col) => c.fill_rect(r(*q), *col),
            PageItem::Frame(q, col) => c.frame_rect(r(*q), *col),
            PageItem::Line(a, b, col, s) => c.line(p(*a), p(*b), *col, *s),
            PageItem::Text(q, t, f, col) => {
                let mut f = f.clone();
                f.size = ((size_of(&f) * scale * 72.0 / 96.0).round() as i32).max(1);
                c.text_out(p(*q), t, &f, *col);
            }
            PageItem::Polygon(pts, col) => {
                c.fill_polygon(&pts.iter().map(|q| p(*q)).collect::<Vec<_>>(), *col)
            }
            // Scaled by the canvas, clipped: no bitmap of the zoomed size.
            PageItem::Image(q, img) => c.draw_image_ex(
                r(Rect::bounds(q.x, q.y, img.width, img.height)),
                img,
                Rect::new(0, 0, img.width, img.height),
                255,
                ImageFilter::Bilinear,
            ),
            PageItem::Clip(q) => {
                c.set_clip(
                    q.map(r)
                        .map(|x| outer.map_or(x, |o| x.intersect(&o)))
                        .or(outer),
                );
            }
            PageItem::Path(path, col, rule) => {
                let scaled: Vec<Vec<PointF>> = path
                    .iter()
                    .map(|poly| {
                        poly.iter()
                            .map(|(x, y)| (at.x as f64 + x * scale, at.y as f64 + y * scale))
                            .collect()
                    })
                    .collect();
                c.fill_path(&scaled, *col, *rule);
            }
            PageItem::Picture(q, img) => c.draw_image_ex(
                r(*q),
                img,
                Rect::new(0, 0, img.width, img.height),
                255,
                ImageFilter::Bilinear,
            ),
            PageItem::RotatedText(q, t, f, col, angle) => {
                let mut f = f.clone();
                f.size = ((size_of(&f) * scale * 72.0 / 96.0).round() as i32).max(1);
                c.text_out_rotated(p(*q), t, &f, *col, *angle);
            }
        }
    }
    c.set_clip(outer);
}

// ---- the Printer --------------------------------------------------------------

/// `TPrinter`.
#[derive(Debug)]
pub struct Printer {
    printers: Vec<String>,
    index: i32,
    pub orientation: PrinterOrientation,
    pub paper: PaperSize,
    pub copies: u32,
    pub title: String,
    /// Where the next document goes instead of the printer: a PDF file.
    output_file: Option<PathBuf>,
    pages: Vec<Page>,
    canvas: PrinterCanvas,
    printing: bool,
    aborted: bool,
}

impl Default for Printer {
    fn default() -> Self {
        let printers = system_printers();
        let index = default_printer()
            .and_then(|d| printers.iter().position(|p| *p == d))
            .map_or(if printers.is_empty() { -1 } else { 0 }, |i| i as i32);
        Printer {
            printers,
            index,
            orientation: PrinterOrientation::Portrait,
            paper: PaperSize::A4,
            copies: 1,
            title: String::new(),
            output_file: None,
            pages: Vec::new(),
            canvas: PrinterCanvas::default(),
            printing: false,
            aborted: false,
        }
    }
}

thread_local! {
    static PRINTER: RefCell<Printer> = RefCell::new(Printer::default());
}

/// `Printer`: runs `f` with the program's printer.
pub fn printer<R>(f: impl FnOnce(&mut Printer) -> R) -> R {
    PRINTER.with(|p| f(&mut p.borrow_mut()))
}

impl Printer {
    /// `Printers`: the printers installed.
    pub fn printers(&self) -> &[String] {
        &self.printers
    }
    /// Looks for printers again.
    pub fn refresh(&mut self) {
        let current = self.printer_name();
        self.printers = system_printers();
        self.index = current
            .and_then(|c| self.printers.iter().position(|p| *p == c))
            .map_or(if self.printers.is_empty() { -1 } else { 0 }, |i| i as i32);
    }
    /// `PrinterIndex` (-1: none).
    pub fn printer_index(&self) -> i32 {
        self.index
    }
    pub fn set_printer_index(&mut self, i: i32) {
        self.index = if i >= 0 && (i as usize) < self.printers.len() {
            i
        } else {
            -1
        };
    }
    pub fn printer_name(&self) -> Option<String> {
        usize::try_from(self.index)
            .ok()
            .and_then(|i| self.printers.get(i).cloned())
    }
    /// The next document goes to this PDF file (`None`: to the printer).
    pub fn set_output_file(&mut self, path: Option<PathBuf>) {
        self.output_file = path;
    }
    pub fn output_file(&self) -> Option<&Path> {
        self.output_file.as_deref()
    }
    /// `PageWidth`, `PageHeight`: in points.
    pub fn page_width(&self) -> i32 {
        let (w, h) = self.paper.points();
        if self.orientation == PrinterOrientation::Landscape {
            h
        } else {
            w
        }
    }
    pub fn page_height(&self) -> i32 {
        let (w, h) = self.paper.points();
        if self.orientation == PrinterOrientation::Landscape {
            w
        } else {
            h
        }
    }
    /// `Printing`.
    pub fn printing(&self) -> bool {
        self.printing
    }
    /// `PageNumber` (1-based) while printing.
    pub fn page_number(&self) -> usize {
        self.pages.len() + 1
    }
    /// `BeginDoc`.
    pub fn begin_doc(&mut self) {
        self.pages.clear();
        self.canvas = PrinterCanvas::default();
        self.printing = true;
        self.aborted = false;
    }
    /// `Canvas`: the page being drawn.
    pub fn canvas(&mut self) -> &mut PrinterCanvas {
        &mut self.canvas
    }
    /// `NewPage`.
    pub fn new_page(&mut self) {
        let page = std::mem::take(&mut self.canvas).page;
        self.pages.push(page);
    }
    /// Adds a finished page (drawn elsewhere, e.g. by a `PrintDocument`)
    /// after the pages so far; the current canvas stays as it is.
    pub fn add_page(&mut self, page: Page) {
        if !self.canvas.page.items.is_empty() {
            self.new_page();
        }
        self.pages.push(page);
    }
    /// `Abort`: the document is dropped.
    pub fn abort(&mut self) {
        self.aborted = true;
        self.printing = false;
        self.pages.clear();
    }
    /// The pages drawn so far (and the current one).
    pub fn pages(&self) -> Vec<Page> {
        let mut p = self.pages.clone();
        if !self.canvas.page.items.is_empty() || p.is_empty() {
            p.push(self.canvas.page.clone());
        }
        p
    }
    /// `EndDoc`: the pages go to the file or the printer.
    pub fn end_doc(&mut self) -> Result<(), String> {
        if !self.printing {
            return Err("no document was begun".into());
        }
        self.printing = false;
        // The pages move out (no copy of their images).
        let mut pages = std::mem::take(&mut self.pages);
        let canvas = std::mem::take(&mut self.canvas);
        if !canvas.page.items.is_empty() || pages.is_empty() {
            pages.push(canvas.page);
        }
        if self.aborted {
            return Ok(());
        }
        let (w, h) = (self.page_width(), self.page_height());
        let title = if self.title.is_empty() {
            "Document".to_string()
        } else {
            self.title.clone()
        };
        if let Some(f) = self.output_file.take() {
            return std::fs::write(&f, pdf(&pages, w, h, &title))
                .map_err(|e| format!("{}: {e}", f.display()));
        }
        let name = self
            .printer_name()
            .ok_or("no printer is installed (print to a PDF file instead)")?;
        let job = Job {
            title: &title,
            copies: self.copies.max(1),
            paper: self.paper,
            orientation: self.orientation,
        };
        print_pages(&name, &pages, w, h, &job)
    }
}

/// How a document is printed: what the printer's job gets.
#[derive(Clone, Copy, Debug)]
pub struct Job<'a> {
    pub title: &'a str,
    pub copies: u32,
    pub paper: PaperSize,
    pub orientation: PrinterOrientation,
}

impl PaperSize {
    /// The paper's name for `lp -o media=`.
    pub fn media_name(self) -> &'static str {
        match self {
            PaperSize::A4 => "A4",
            PaperSize::Letter => "Letter",
            PaperSize::Legal => "Legal",
            PaperSize::A5 => "A5",
            PaperSize::A3 => "A3",
        }
    }
}

#[cfg(not(windows))]
#[path = "printers/command.rs"]
mod command;

/// The installed printers.
pub fn system_printers() -> Vec<String> {
    #[cfg(windows)]
    {
        win::printers()
    }
    #[cfg(not(windows))]
    {
        let out = command::output(std::process::Command::new("lpstat").arg("-a"));
        out.ok()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .filter_map(|l| l.split_whitespace().next().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The default printer.
pub fn default_printer() -> Option<String> {
    #[cfg(windows)]
    {
        win::default_printer()
    }
    #[cfg(not(windows))]
    {
        let o = command::output(std::process::Command::new("lpstat").arg("-d")).ok()?;
        String::from_utf8_lossy(&o.stdout)
            .split(':')
            .nth(1)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }
}

#[cfg(windows)]
fn print_pages(name: &str, pages: &[Page], w: i32, h: i32, job: &Job) -> Result<(), String> {
    // The driver makes the copies when it takes them; else one job each.
    let by_driver = win::print(name, pages, w, h, job)?;
    for _ in 1..if by_driver { 1 } else { job.copies } {
        win::print(name, pages, w, h, &Job { copies: 1, ..*job })?;
    }
    Ok(())
}

#[cfg(not(windows))]
fn print_pages(name: &str, pages: &[Page], w: i32, h: i32, job: &Job) -> Result<(), String> {
    use std::io::Write;
    if name.starts_with('-') {
        return Err("invalid printer name".to_string());
    }
    // A new file (never one already there, nor what a link there points
    // to), removed however printing ends.
    // Text the base fonts cannot show (Cyrillic, Greek, CJK ...) is printed as a picture of the
    // text; where the platform cannot draw it, it prints as `?` and that is said once per job.
    let (data, lost) = pdf_build(pages, w, h, job.title, &crate::bitmap::native_text_mask);
    if !lost.is_empty() {
        let shown: String = lost.iter().take(12).collect();
        eprintln!(
            "ccl: the document has characters this printer path cannot print ({shown}); they print as '?'. \
             Print to a PDF file with a font that has them instead."
        );
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let tmp = std::env::temp_dir();
    let _ = std::fs::create_dir_all(&tmp);
    let (f, mut file) = (0..100u32)
        .find_map(|n| {
            let f = tmp.join(format!(
                "ccl-print-{}-{stamp:08x}-{n}.pdf",
                std::process::id()
            ));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&f)
            {
                Ok(file) => Some(Ok((f, file))),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(e) => Some(Err(e.to_string())),
            }
        })
        .unwrap_or_else(|| Err("no temporary file for printing".to_string()))?;
    let st = file
        .write_all(&data)
        .map_err(|e| e.to_string())
        .and_then(|_| {
            drop(file);
            let media = format!("media={}", job.paper.media_name());
            let mut cmd = std::process::Command::new("lp");
            cmd.args([
                "-d",
                name,
                "-n",
                &job.copies.to_string(),
                "-t",
                job.title,
                "-o",
                &media,
            ]);
            if job.orientation == PrinterOrientation::Landscape {
                cmd.args(["-o", "landscape"]);
            }
            cmd.arg("--").arg(&f);
            match command::output_with(&mut cmd, std::time::Duration::from_secs(30)) {
                Ok(out) => Ok(out.status),
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
                    Err("lp: the print server did not answer".to_string())
                }
                Err(e) => Err(format!("lp: {e}")),
            }
        });
    let _ = std::fs::remove_file(&f);
    let st = st?;
    if st.success() {
        Ok(())
    } else {
        Err(format!("lp failed ({st})"))
    }
}

// ---- PDF ------------------------------------------------------------------------

fn pdf_color(c: Color) -> (f64, f64, f64) {
    let (r, g, b) = if c == Color::DEFAULT {
        (0, 0, 0)
    } else {
        c.to_rgb_default()
    };
    (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0)
}

/// Whether the PDF's base fonts (WinAnsi) show `c`; control characters print as a space.
fn pdf_can_show(c: char) -> bool {
    let n = c as u32;
    n < 0x80
        || (0xA0..256).contains(&n)
        || matches!(
            c,
            '€' | '‚'
                | 'ƒ'
                | '„'
                | '…'
                | '†'
                | '‡'
                | 'ˆ'
                | '‰'
                | 'Š'
                | '‹'
                | 'Œ'
                | 'Ž'
                | '™'
                | 'š'
                | '›'
                | 'œ'
                | 'ž'
                | 'Ÿ'
                | '˜'
                | '‘'
                | '’'
                | '“'
                | '”'
                | '•'
                | '–'
                | '—'
        )
        || c.is_control()
}

/// The characters of `text` that the PDF's base fonts cannot show (they print as `?`).
fn pdf_lost_chars(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().filter(|c| !pdf_can_show(*c))
}

/// The characters of the pages' texts that the PDF's base fonts cannot show (they print as `?`
/// unless the text is drawn as a picture, see [`pdf_build`]), sorted (XPLAT-25).
pub fn pdf_unsupported_chars(pages: &[Page]) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    for item in pages.iter().flat_map(|p| &p.items) {
        if let PageItem::Text(_, t, ..) | PageItem::RotatedText(_, t, ..) = item {
            out.extend(pdf_lost_chars(t));
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Draws text as coverage for [`pdf_build`] (text, font, angle in tenths of a degree).
type TextRaster<'a> = &'a dyn Fn(&str, &Font, i32) -> Option<crate::bitmap::TextMask>;

/// How much larger than printed the picture of a text is drawn (sharper paper).
const RASTER_SCALE: i32 = 4;

/// A text the base fonts cannot show, as a picture: the mask and the page units one of its pixels
/// covers. `None` when `text` is fine, or when nothing can draw it.
fn raster_text(
    raster: TextRaster,
    text: &str,
    f: &Font,
    angle: i32,
) -> Option<(crate::bitmap::TextMask, f64)> {
    pdf_lost_chars(text).next()?;
    let mut big = f.clone();
    big.size = (size_of(f) as i32).max(1) * RASTER_SCALE;
    let m = raster(text, &big, angle)?;
    let n = m.width.max(0) as usize * m.height.max(0) as usize;
    (n > 0 && m.coverage.len() == n).then_some((m, 72.0 / (96.0 * f64::from(RASTER_SCALE))))
}

/// A text drawn as a picture: the colored, soft-masked image of its coverage.
struct TextPicture {
    id: usize,
    mask: crate::bitmap::TextMask,
    rgb: [u8; 3],
}

/// The page's `Do` operator for `pic` with its top left at the page position `at` (`unit` page units
/// per pixel), `origin` being where the text's own top left lies in the picture.
fn picture_op(pic: &TextPicture, n: usize, at: (f64, f64), unit: f64, hf: f64) -> String {
    let m = &pic.mask;
    let (w, h) = (f64::from(m.width) * unit, f64::from(m.height) * unit);
    let x = at.0 - f64::from(m.origin.x) * unit;
    let y_top = at.1 - f64::from(m.origin.y) * unit;
    format!(
        "q {w:.3} 0 0 {h:.3} {x:.3} {:.3} cm /Tm{n} Do Q\n",
        hf - y_top - h
    )
}

/// `text` in WinAnsi bytes, escaped for a PDF string.
fn pdf_text(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let b: u8 = match c {
            '(' | ')' | '\\' => {
                out.push('\\');
                c as u8
            }
            '€' => 0x80,
            '‚' => 0x82,
            'ƒ' => 0x83,
            '„' => 0x84,
            '…' => 0x85,
            '†' => 0x86,
            '‡' => 0x87,
            'ˆ' => 0x88,
            '‰' => 0x89,
            'Š' => 0x8A,
            '‹' => 0x8B,
            'Œ' => 0x8C,
            'Ž' => 0x8E,
            '™' => 0x99,
            'š' => 0x9A,
            '›' => 0x9B,
            'œ' => 0x9C,
            'ž' => 0x9E,
            'Ÿ' => 0x9F,
            '˜' => 0x98,
            '‘' => 0x91,
            '’' => 0x92,
            '“' => 0x93,
            '”' => 0x94,
            '•' => 0x95,
            '–' => 0x96,
            '—' => 0x97,
            c if c.is_control() => b' ',
            c if (c as u32) < 256 => c as u8,
            _ => b'?',
        };
        if !(32..127).contains(&b) {
            out.push_str(&format!("\\{:03o}", b));
        } else {
            out.push(b as char);
        }
    }
    out
}

/// The pages as a PDF document (`w` × `h` points each).
pub fn pdf(pages: &[Page], w: i32, h: i32, title: &str) -> Vec<u8> {
    pdf_build(pages, w, h, title, &crate::bitmap::native_text_mask).0
}

/// [`pdf`] with the way to draw text that the base fonts cannot show: such texts become pictures
/// (XPLAT-25). Also the characters that could not be drawn at all and print as `?`.
pub fn pdf_build(
    pages: &[Page],
    w: i32,
    h: i32,
    title: &str,
    raster: TextRaster,
) -> (Vec<u8>, Vec<char>) {
    let mut lost: Vec<char> = Vec::new();
    let mut objects: Vec<Vec<u8>> = Vec::new();
    // 1 catalog, 2 pages, 3..=7 fonts; then per page: page, content, images.
    let fonts = [
        "Helvetica",
        "Helvetica-Bold",
        "Helvetica-Oblique",
        "Helvetica-BoldOblique",
        "Courier",
    ];
    let mut page_ids = Vec::new();
    let mut body: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut next = 3 + fonts.len();
    for page in pages {
        let page_id = next;
        let content_id = next + 1;
        next += 2;
        let mut images: Vec<(usize, &Image)> = Vec::new();
        let mut pictures: Vec<TextPicture> = Vec::new();
        let mut s = String::new();
        let hf = h as f64;
        for it in &page.items {
            match it {
                PageItem::Fill(r, c) => {
                    let (cr, cg, cb) = pdf_color(*c);
                    s.push_str(&format!(
                        "{cr:.3} {cg:.3} {cb:.3} rg {} {} {} {} re f\n",
                        r.left,
                        hf - r.bottom as f64,
                        r.width(),
                        r.height()
                    ));
                }
                PageItem::Frame(r, c) => {
                    let (cr, cg, cb) = pdf_color(*c);
                    s.push_str(&format!(
                        "{cr:.3} {cg:.3} {cb:.3} RG 1 w {} {} {} {} re S\n",
                        r.left as f64 + 0.5,
                        hf - r.bottom as f64 + 0.5,
                        r.width() - 1,
                        r.height() - 1
                    ));
                }
                PageItem::Line(a, b, c, style) => {
                    let (cr, cg, cb) = pdf_color(*c);
                    let dash = match style {
                        PenStyle::Dash => "[4 2] 0 d",
                        PenStyle::Dot => "[1 1] 0 d",
                        PenStyle::Clear => continue,
                        PenStyle::Solid => "[] 0 d",
                    };
                    s.push_str(&format!(
                        "{cr:.3} {cg:.3} {cb:.3} RG 1 w {dash} {} {} m {} {} l S\n",
                        a.x,
                        hf - a.y as f64,
                        b.x,
                        hf - b.y as f64
                    ));
                }
                PageItem::Text(p, t, f, c) => {
                    let (cr, cg, cb) = pdf_color(*c);
                    let size = size_of(f);
                    if let Some((mask, unit)) = raster_text(raster, t, f, 0) {
                        let pic = TextPicture {
                            id: next,
                            mask,
                            rgb: [cr, cg, cb].map(|v| (v * 255.0).round() as u8),
                        };
                        next += 2;
                        s.push_str(&picture_op(
                            &pic,
                            pictures.len(),
                            (p.x as f64, p.y as f64),
                            unit,
                            hf,
                        ));
                        if f.style.contains(FontStyle::Underline) {
                            let tw = f64::from(pic.mask.width - pic.mask.origin.x) * unit;
                            s.push_str(&format!(
                                "{cr:.3} {cg:.3} {cb:.3} RG 0.6 w {} {:.2} m {:.2} {:.2} l S\n",
                                p.x,
                                hf - p.y as f64 - size * 0.92,
                                p.x as f64 + tw,
                                hf - p.y as f64 - size * 0.92
                            ));
                        }
                        pictures.push(pic);
                        continue;
                    }
                    lost.extend(pdf_lost_chars(t));
                    let font = if monospace(f) {
                        5
                    } else {
                        1 + usize::from(f.style.contains(FontStyle::Bold))
                            + 2 * usize::from(f.style.contains(FontStyle::Italic))
                    };
                    // `p` is the top left; the baseline is about 0.8 em down.
                    s.push_str(&format!("BT {cr:.3} {cg:.3} {cb:.3} rg /F{font} {size:.1} Tf {} {:.2} Td ({}) Tj ET\n", p.x, hf - p.y as f64 - size * 0.8, pdf_text(t)));
                    if f.style.contains(FontStyle::Underline) {
                        let tw = text_width_pt(t, f);
                        s.push_str(&format!(
                            "{cr:.3} {cg:.3} {cb:.3} RG 0.6 w {} {:.2} m {:.2} {:.2} l S\n",
                            p.x,
                            hf - p.y as f64 - size * 0.92,
                            p.x as f64 + tw,
                            hf - p.y as f64 - size * 0.92
                        ));
                    }
                }
                PageItem::Polygon(pts, c) if pts.len() > 2 => {
                    let (cr, cg, cb) = pdf_color(*c);
                    s.push_str(&format!(
                        "{cr:.3} {cg:.3} {cb:.3} rg {} {} m ",
                        pts[0].x,
                        hf - pts[0].y as f64
                    ));
                    for q in &pts[1..] {
                        s.push_str(&format!("{} {} l ", q.x, hf - q.y as f64));
                    }
                    s.push_str("h f\n");
                }
                PageItem::Polygon(..) => {}
                PageItem::Image(p, img) => {
                    let n = images.len();
                    images.push((next, img));
                    next += 1;
                    s.push_str(&format!(
                        "q {} 0 0 {} {} {} cm /Im{n} Do Q\n",
                        img.width,
                        img.height,
                        p.x,
                        hf - p.y as f64 - img.height as f64
                    ));
                }
                PageItem::Picture(r, img) => {
                    let n = images.len();
                    images.push((next, img));
                    next += 1;
                    s.push_str(&format!(
                        "q {} 0 0 {} {} {} cm /Im{n} Do Q\n",
                        r.width(),
                        r.height(),
                        r.left,
                        hf - r.bottom as f64
                    ));
                }
                // Nothing to fill: no color and fill operators without a path.
                PageItem::Path(path, _, _) if path.iter().all(|p| p.len() <= 2) => {}
                PageItem::Path(path, c, rule) => {
                    let (cr, cg, cb) = pdf_color(*c);
                    s.push_str(&format!("{cr:.3} {cg:.3} {cb:.3} rg "));
                    for poly in path.iter().filter(|p| p.len() > 2) {
                        s.push_str(&format!("{:.2} {:.2} m ", poly[0].0, hf - poly[0].1));
                        for q in &poly[1..] {
                            s.push_str(&format!("{:.2} {:.2} l ", q.0, hf - q.1));
                        }
                        s.push_str("h ");
                    }
                    s.push_str(if *rule == FillRule::EvenOdd {
                        "f*\n"
                    } else {
                        "f\n"
                    });
                }
                PageItem::RotatedText(p, t, f, c, angle) => {
                    let (cr, cg, cb) = pdf_color(*c);
                    let size = size_of(f);
                    if let Some((mask, unit)) = raster_text(raster, t, f, *angle) {
                        let pic = TextPicture {
                            id: next,
                            mask,
                            rgb: [cr, cg, cb].map(|v| (v * 255.0).round() as u8),
                        };
                        next += 2;
                        s.push_str(&picture_op(
                            &pic,
                            pictures.len(),
                            (p.x as f64, p.y as f64),
                            unit,
                            hf,
                        ));
                        pictures.push(pic);
                        continue;
                    }
                    lost.extend(pdf_lost_chars(t));
                    let font = if monospace(f) {
                        5
                    } else {
                        1 + usize::from(f.style.contains(FontStyle::Bold))
                            + 2 * usize::from(f.style.contains(FontStyle::Italic))
                    };
                    let a = (*angle as f64 / 10.0).to_radians();
                    let (sin, cos) = (a.sin(), a.cos());
                    // The baseline is 0.8 em below the top left, turned with the text.
                    let (x, y) = (
                        p.x as f64 + 0.8 * size * sin,
                        hf - p.y as f64 - 0.8 * size * cos,
                    );
                    s.push_str(&format!("BT {cr:.3} {cg:.3} {cb:.3} rg /F{font} {size:.1} Tf {cos:.4} {sin:.4} {:.4} {cos:.4} {x:.2} {y:.2} Tm ({}) Tj ET\n", -sin, pdf_text(t)));
                }
                PageItem::Clip(Some(r)) => s.push_str(&format!(
                    "Q q {} {} {} {} re W n\n",
                    r.left,
                    hf - r.bottom as f64,
                    r.width(),
                    r.height()
                )),
                PageItem::Clip(None) => s.push_str("Q q\n"),
            }
        }
        let content = format!("q\n{s}Q\n");
        let xobjects: String = images
            .iter()
            .enumerate()
            .map(|(n, (id, _))| format!("/Im{n} {id} 0 R "))
            .chain(
                pictures
                    .iter()
                    .enumerate()
                    .map(|(n, pic)| format!("/Tm{n} {} 0 R ", pic.id)),
            )
            .collect();
        let font_res: String = (1..=fonts.len())
            .map(|i| format!("/F{i} {} 0 R ", 2 + i))
            .collect();
        body.push((page_id, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Resources << /Font << {font_res}>> /XObject << {xobjects}>> >> /Contents {content_id} 0 R >>").into_bytes()));
        let mut c = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
        c.extend(content.as_bytes());
        c.extend(b"\nendstream");
        body.push((content_id, c));
        for pic in pictures {
            // The color (one palette entry; every pixel of the 1-bit image uses it) with the coverage as soft mask.
            let m = &pic.mask;
            let zeros = vec![0u8; (m.width as usize).div_ceil(8) * m.height as usize];
            let mut o = format!(
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace [/Indexed /DeviceRGB 0 <{:02X}{:02X}{:02X}>] /BitsPerComponent 1 /SMask {} 0 R /Length {} >>\nstream\n",
                m.width, m.height, pic.rgb[0], pic.rgb[1], pic.rgb[2], pic.id + 1, zeros.len()
            )
            .into_bytes();
            o.extend(zeros);
            o.extend(b"\nendstream");
            body.push((pic.id, o));
            let mut a = format!(
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8 /Length {} >>\nstream\n",
                m.width, m.height, m.coverage.len()
            )
            .into_bytes();
            a.extend(&m.coverage);
            a.extend(b"\nendstream");
            body.push((pic.id + 1, a));
        }
        for (id, img) in images {
            let mut rgb =
                Vec::with_capacity(img.width.max(0) as usize * img.height.max(0) as usize * 3);
            for y in 0..img.height {
                for x in 0..img.width {
                    let px = img.pixel(x, y);
                    // Transparent pixels on white paper.
                    let a = (px >> 24) as f64 / 255.0;
                    let mix = |v: u32| ((v & 0xFF) as f64 * a + 255.0 * (1.0 - a)).round() as u8;
                    rgb.extend([mix(px >> 16), mix(px >> 8), mix(px)]);
                }
            }
            let mut o = format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length {} >>\nstream\n", img.width, img.height, rgb.len()).into_bytes();
            o.extend(rgb);
            o.extend(b"\nendstream");
            body.push((id, o));
        }
        page_ids.push(page_id);
    }
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    let kids: String = page_ids.iter().map(|i| format!("{i} 0 R ")).collect();
    objects.push(
        format!(
            "<< /Type /Pages /Kids [{kids}] /Count {} >>",
            page_ids.len()
        )
        .into_bytes(),
    );
    for f in fonts {
        objects.push(
            format!("<< /Type /Font /Subtype /Type1 /BaseFont /{f} /Encoding /WinAnsiEncoding >>")
                .into_bytes(),
        );
    }
    body.sort_by_key(|(id, _)| *id);
    for (_, b) in body {
        objects.push(b);
    }
    // The title belongs in the Info dictionary (UTF-16BE when not ASCII).
    let title_str = if title.is_ascii() {
        format!("({})", pdf_text(title))
    } else {
        let hex: String = std::iter::once(0xFEFFu16)
            .chain(title.encode_utf16())
            .map(|u| format!("{u:04X}"))
            .collect();
        format!("<{hex}>")
    };
    let info_id = objects.len() + 1;
    objects.push(format!("<< /Title {title_str} /Producer (CCL) >>").into_bytes());
    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for o in offsets {
        out.extend(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info {info_id} 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    lost.sort_unstable();
    lost.dedup();
    (out, lost)
}

// ---- the preview ------------------------------------------------------------------

/// What the preview's buttons asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewChoice {
    Print,
    SaveAs(PathBuf),
    Close,
}

/// `PrintPreview`: the pages in a window, page by page; Print, Save as
/// PDF or Close.
pub fn print_preview(
    app: &mut crate::app::App,
    pages: &[Page],
    width: i32,
    height: i32,
    title: &str,
) -> PreviewChoice {
    use crate::extctrls::{PaintBox, Panel};
    use crate::forms::Form;
    use crate::stdctrls::{Button, Label};
    use std::rc::Rc;
    let pages: Rc<Vec<Page>> = Rc::new(if pages.is_empty() {
        vec![Page::default()]
    } else {
        pages.to_vec()
    });
    let current = Rc::new(std::cell::Cell::new(0usize));
    let f = app.create_form::<Form>();
    let fid = f.id();
    {
        let form = &mut app[f];
        #[cfg(not(feature = "i18n"))]
        form.form.set_caption(format!("Print Preview - {title}"));
        #[cfg(feature = "i18n")]
        form.form
            .set_caption(format!("{} - {title}", crate::bstr!("Print Preview")));
        form.form.ctl.set_size(720, 820);
        form.form.set_position(Position::MainFormCenter);
    }
    let bar = app.create_control::<Panel>(Some(fid), fid);
    {
        let p = &mut app[bar];
        p.ctl.set_align(Align::Top);
        p.ctl.set_height(38);
        p.bevel_outer = BevelKind::None;
    }
    let label = app.create_control::<Label>(Some(fid), bar.id());
    app[label].ctl.set_position(330, 12);
    let paint = app.create_control::<PaintBox>(Some(fid), fid);
    app[paint].ctl.set_align(Align::Client);
    app[paint].ctl.set_color(Color::Rgb(128, 128, 128));
    {
        let (pages, current) = (pages.clone(), current.clone());
        app[paint].on_paint = Some(Rc::new(
            move |c: &mut dyn Canvas, info: &crate::controls::PaintInfo| {
                let area = info.client;
                let scale = ((area.width() - 40) as f64 / width as f64)
                    .min((area.height() - 40) as f64 / height as f64)
                    .max(0.05);
                let (pw, ph) = (
                    (width as f64 * scale) as i32,
                    (height as f64 * scale) as i32,
                );
                let at = Point::new((area.width() - pw) / 2, (area.height() - ph) / 2);
                c.fill_rect(
                    Rect::bounds(at.x + 4, at.y + 4, pw, ph),
                    Color::Rgb(70, 70, 70),
                );
                c.fill_rect(Rect::bounds(at.x, at.y, pw, ph), Color::WHITE);
                let old = c.set_clip(Some(Rect::bounds(at.x, at.y, pw, ph)));
                if let Some(p) = pages.get(current.get()) {
                    draw_page(p, c, at, scale);
                }
                c.set_clip(old);
            },
        ));
    }
    let show = {
        let (pages, current) = (pages.clone(), current.clone());
        move |app: &mut crate::app::App| {
            #[cfg(not(feature = "i18n"))]
            app[label].set_caption(format!("Page {} of {}", current.get() + 1, pages.len()));
            #[cfg(feature = "i18n")]
            app[label].set_caption(format!(
                "{} {} {} {}",
                crate::bstr!("Page"),
                current.get() + 1,
                crate::bstr!("of"),
                pages.len()
            ));
            if let Some(c) = app.control_mut(paint.id()) {
                c.ctl_mut().invalidate();
            }
        }
    };
    show(app);
    let choice = Rc::new(std::cell::RefCell::new(PreviewChoice::Close));
    let buttons: [(&str, i32, u8); 5] = [
        ("&Print...", 8, 0),
        ("Save as P&DF...", 96, 1),
        ("<", 204, 2),
        (">", 242, 3),
        ("&Close", 620, 4),
    ];
    for (caption, x, what) in buttons {
        let b = app.create_control::<Button>(Some(fid), bar.id());
        app[b].set_caption(crate::bstr!(caption));
        app[b]
            .ctl
            .set_bounds(x, 6, if caption.len() <= 1 { 34 } else { 84 }, 26);
        let (pages, current, show, choice) =
            (pages.clone(), current.clone(), show.clone(), choice.clone());
        app[b].ctl.on_click.set(move |app, _, _| match what {
            0 => {
                *choice.borrow_mut() = PreviewChoice::Print;
                if let Some(f) = app.form_mut(fid) {
                    f.set_modal_result(ModalResult::Ok);
                }
            }
            1 => {
                let dlg = app.create::<crate::dialogs::SaveDialog>(None);
                app[dlg].dlg.filter = "PDF documents (*.pdf)|*.pdf".into();
                app[dlg].dlg.default_ext = "pdf".into();
                let chosen = app
                    .with_taken_as::<crate::dialogs::SaveDialog, _>(dlg, |app, d| {
                        d.execute(app).then(|| d.dlg.file_name.clone())
                    })
                    .flatten();
                app.destroy(dlg);
                if let Some(file) = chosen {
                    *choice.borrow_mut() = PreviewChoice::SaveAs(PathBuf::from(file));
                    if let Some(f) = app.form_mut(fid) {
                        f.set_modal_result(ModalResult::Ok);
                    }
                }
            }
            2 => {
                current.set(current.get().saturating_sub(1));
                show(app);
            }
            3 => {
                current.set((current.get() + 1).min(pages.len() - 1));
                show(app);
            }
            _ => {
                if let Some(f) = app.form_mut(fid) {
                    f.set_modal_result(ModalResult::Cancel);
                }
            }
        });
    }
    app.sync();
    app.show_modal(fid);
    app.destroy(fid);
    choice.replace(PreviewChoice::Close)
}

/// Shows the printer's document (after `begin_doc` and drawing, before
/// `end_doc`) in the preview, then prints it, saves it as PDF or drops
/// it, as the user chose there.
pub fn preview_and_print(app: &mut crate::app::App) -> Result<PreviewChoice, String> {
    let (pages, w, h, title) =
        printer(|p| (p.pages(), p.page_width(), p.page_height(), p.title.clone()));
    let choice = print_preview(app, &pages, w, h, &title);
    match &choice {
        PreviewChoice::Print => printer(|p| p.end_doc())?,
        PreviewChoice::SaveAs(f) => printer(|p| {
            p.set_output_file(Some(f.clone()));
            p.end_doc()
        })?,
        PreviewChoice::Close => printer(|p| p.abort()),
    }
    Ok(choice)
}

// ---- Windows: GDI printing -----------------------------------------------------

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;

    type Hdc = *mut c_void;

    #[repr(C)]
    struct DocInfo {
        size: i32,
        name: *const u16,
        output: *const u16,
        datatype: *const u16,
        flags: u32,
    }

    #[repr(C)]
    struct PrinterInfo4 {
        name: *const u16,
        server: *const u16,
        attributes: u32,
    }

    #[repr(C)]
    struct PointW {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct BitmapInfoHeader {
        size: u32,
        width: i32,
        height: i32,
        planes: u16,
        bit_count: u16,
        compression: u32,
        size_image: u32,
        x_ppm: i32,
        y_ppm: i32,
        clr_used: u32,
        clr_important: u32,
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateDCW(
            driver: *const u16,
            device: *const u16,
            port: *const u16,
            mode: *const c_void,
        ) -> Hdc;
        fn DeleteDC(hdc: Hdc) -> i32;
        fn StartDocW(hdc: Hdc, di: *const DocInfo) -> i32;
        fn EndDoc(hdc: Hdc) -> i32;
        fn StartPage(hdc: Hdc) -> i32;
        fn EndPage(hdc: Hdc) -> i32;
        fn GetDeviceCaps(hdc: Hdc, index: i32) -> i32;
        fn CreateSolidBrush(color: u32) -> *mut c_void;
        fn CreatePen(style: i32, width: i32, color: u32) -> *mut c_void;
        fn SelectObject(hdc: Hdc, obj: *mut c_void) -> *mut c_void;
        fn DeleteObject(obj: *mut c_void) -> i32;
        fn GetStockObject(i: i32) -> *mut c_void;
        fn Rectangle(hdc: Hdc, l: i32, t: i32, r: i32, b: i32) -> i32;
        fn MoveToEx(hdc: Hdc, x: i32, y: i32, old: *mut PointW) -> i32;
        fn LineTo(hdc: Hdc, x: i32, y: i32) -> i32;
        fn Polygon(hdc: Hdc, pts: *const PointW, n: i32) -> i32;
        fn CreateFontW(
            h: i32,
            w: i32,
            esc: i32,
            orient: i32,
            weight: i32,
            italic: u32,
            underline: u32,
            strike: u32,
            charset: u32,
            out: u32,
            clip: u32,
            quality: u32,
            pitch: u32,
            face: *const u16,
        ) -> *mut c_void;
        fn TextOutW(hdc: Hdc, x: i32, y: i32, s: *const u16, n: i32) -> i32;
        fn SetBkMode(hdc: Hdc, mode: i32) -> i32;
        fn SetTextColor(hdc: Hdc, c: u32) -> u32;
        fn IntersectClipRect(hdc: Hdc, l: i32, t: i32, r: i32, b: i32) -> i32;
        fn SelectClipRgn(hdc: Hdc, rgn: *mut c_void) -> i32;
        fn PolyPolygon(hdc: Hdc, pts: *const PointW, counts: *const i32, n: i32) -> i32;
        fn SetPolyFillMode(hdc: Hdc, mode: i32) -> i32;
        fn StretchDIBits(
            hdc: Hdc,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            sx: i32,
            sy: i32,
            sw: i32,
            sh: i32,
            bits: *const c_void,
            info: *const BitmapInfoHeader,
            usage: u32,
            rop: u32,
        ) -> i32;
    }
    #[link(name = "winspool")]
    unsafe extern "system" {
        fn EnumPrintersW(
            flags: u32,
            name: *const u16,
            level: u32,
            buf: *mut u8,
            size: u32,
            needed: *mut u32,
            returned: *mut u32,
        ) -> i32;
        fn GetDefaultPrinterW(buf: *mut u16, size: *mut u32) -> i32;
        fn OpenPrinterW(
            name: *const u16,
            printer: *mut *mut c_void,
            defaults: *const c_void,
        ) -> i32;
        fn ClosePrinter(printer: *mut c_void) -> i32;
        fn DocumentPropertiesW(
            hwnd: *mut c_void,
            printer: *mut c_void,
            name: *const u16,
            out: *mut u8,
            input: *const u8,
            mode: u32,
        ) -> i32;
    }

    /// The printer's `DEVMODE` with the job's paper, orientation and
    /// copies (`None` when the driver will not say), and whether it took
    /// the copies.
    fn job_devmode(name: &[u16], job: &Job) -> Option<(Vec<u64>, bool)> {
        const DM_OUT_BUFFER: u32 = 2;
        const DM_IN_BUFFER: u32 = 8;
        const DM_ORIENTATION: u32 = 0x1;
        const DM_PAPERSIZE: u32 = 0x2;
        const DM_COPIES: u32 = 0x100;
        // Offsets in DEVMODEW: dmFields 72, dmOrientation 76, dmPaperSize
        // 78, dmCopies 86.
        unsafe {
            let mut h: *mut c_void = std::ptr::null_mut();
            if OpenPrinterW(name.as_ptr(), &mut h, std::ptr::null()) == 0 {
                return None;
            }
            let size = DocumentPropertiesW(
                std::ptr::null_mut(),
                h,
                name.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null(),
                0,
            );
            let mut buf = vec![0u64; (size.max(0) as usize).div_ceil(8)];
            let bytes = buf.as_mut_ptr().cast::<u8>();
            let ok = size > 90
                && DocumentPropertiesW(
                    std::ptr::null_mut(),
                    h,
                    name.as_ptr(),
                    bytes,
                    std::ptr::null(),
                    DM_OUT_BUFFER,
                ) >= 0;
            let mut copies = false;
            if ok {
                let fields = bytes.add(72).cast::<u32>();
                copies = fields.read_unaligned() & DM_COPIES != 0;
                fields.write_unaligned(
                    fields.read_unaligned()
                        | DM_ORIENTATION
                        | DM_PAPERSIZE
                        | if copies { DM_COPIES } else { 0 },
                );
                bytes.add(76).cast::<i16>().write_unaligned(
                    if job.orientation == PrinterOrientation::Landscape {
                        2
                    } else {
                        1
                    },
                );
                let paper: i16 = match job.paper {
                    PaperSize::Letter => 1,
                    PaperSize::Legal => 5,
                    PaperSize::A3 => 8,
                    PaperSize::A4 => 9,
                    PaperSize::A5 => 11,
                };
                bytes.add(78).cast::<i16>().write_unaligned(paper);
                if copies {
                    bytes
                        .add(86)
                        .cast::<i16>()
                        .write_unaligned(job.copies.min(i16::MAX as u32) as i16);
                }
                DocumentPropertiesW(
                    std::ptr::null_mut(),
                    h,
                    name.as_ptr(),
                    bytes,
                    bytes,
                    DM_IN_BUFFER | DM_OUT_BUFFER,
                );
            }
            ClosePrinter(h);
            ok.then_some((buf, copies))
        }
    }

    /// `img` (alpha on white paper) stretched into device rectangle
    /// `x, y, w, h`.
    unsafe fn stretch_image(hdc: Hdc, img: &Image, x: i32, y: i32, w: i32, h: i32) {
        if img.width <= 0 || img.height <= 0 || w <= 0 || h <= 0 {
            return;
        }
        let px: Vec<u32> = img
            .pixels
            .iter()
            .map(|v| {
                let a = v >> 24;
                let mix = |c: u32| ((c & 0xFF) * a + 255 * (255 - a)) / 255;
                mix(v >> 16) << 16 | mix(v >> 8) << 8 | mix(*v)
            })
            .collect();
        let info = BitmapInfoHeader {
            size: 40,
            width: img.width,
            height: -img.height,
            planes: 1,
            bit_count: 32,
            compression: 0,
            size_image: 0,
            x_ppm: 0,
            y_ppm: 0,
            clr_used: 0,
            clr_important: 0,
        };
        unsafe {
            StretchDIBits(
                hdc,
                x,
                y,
                w,
                h,
                0,
                0,
                img.width,
                img.height,
                px.as_ptr().cast(),
                &info,
                0,
                0x00CC_0020,
            );
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn from_wide(p: *const u16) -> String {
        if p.is_null() {
            return String::new();
        }
        let mut n = 0;
        unsafe {
            while *p.add(n) != 0 {
                n += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
        }
    }

    pub fn printers() -> Vec<String> {
        const LOCAL: u32 = 2;
        const CONNECTIONS: u32 = 4;
        let (mut needed, mut count) = (0u32, 0u32);
        unsafe {
            EnumPrintersW(
                LOCAL | CONNECTIONS,
                std::ptr::null(),
                4,
                std::ptr::null_mut(),
                0,
                &mut needed,
                &mut count,
            );
            if needed == 0 {
                return Vec::new();
            }
            // `u64`s: the buffer is read as `PrinterInfo4`s, which hold
            // pointers and must be aligned for them.
            let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
            if EnumPrintersW(
                LOCAL | CONNECTIONS,
                std::ptr::null(),
                4,
                buf.as_mut_ptr().cast::<u8>(),
                needed,
                &mut needed,
                &mut count,
            ) == 0
            {
                return Vec::new();
            }
            let infos =
                std::slice::from_raw_parts(buf.as_ptr() as *const PrinterInfo4, count as usize);
            infos.iter().map(|i| from_wide(i.name)).collect()
        }
    }

    pub fn default_printer() -> Option<String> {
        let mut size = 0u32;
        unsafe {
            GetDefaultPrinterW(std::ptr::null_mut(), &mut size);
            if size == 0 {
                return None;
            }
            let mut buf = vec![0u16; size as usize];
            (GetDefaultPrinterW(buf.as_mut_ptr(), &mut size) != 0).then(|| from_wide(buf.as_ptr()))
        }
    }

    fn rgb(c: Color) -> u32 {
        let (r, g, b) = if c == Color::DEFAULT {
            (0, 0, 0)
        } else {
            c.to_rgb_default()
        };
        r as u32 | (g as u32) << 8 | (b as u32) << 16
    }

    /// Prints `pages`; returns whether the driver makes the copies.
    pub fn print(name: &str, pages: &[Page], _w: i32, _h: i32, job: &Job) -> Result<bool, String> {
        const LOGPIXELSX: i32 = 88;
        const LOGPIXELSY: i32 = 90;
        const PHYSICALOFFSETX: i32 = 112;
        const PHYSICALOFFSETY: i32 = 113;
        const NULL_PEN: i32 = 8;
        const NULL_BRUSH: i32 = 5;
        let (wname, wtitle) = (wide(name), wide(job.title));
        let mode = job_devmode(&wname, job);
        let by_driver = mode.as_ref().is_some_and(|m| m.1);
        unsafe {
            let hdc = CreateDCW(
                wide("WINSPOOL").as_ptr(),
                wname.as_ptr(),
                std::ptr::null(),
                mode.as_ref()
                    .map_or(std::ptr::null(), |m| m.0.as_ptr().cast()),
            );
            if hdc.is_null() {
                return Err(format!("could not open the printer {name}"));
            }
            let di = DocInfo {
                size: std::mem::size_of::<DocInfo>() as i32,
                name: wtitle.as_ptr(),
                output: std::ptr::null(),
                datatype: std::ptr::null(),
                flags: 0,
            };
            if StartDocW(hdc, &di) <= 0 {
                DeleteDC(hdc);
                return Err(format!("{name} did not start the document"));
            }
            let (dx, dy) = (
                GetDeviceCaps(hdc, LOGPIXELSX) as f64 / 72.0,
                GetDeviceCaps(hdc, LOGPIXELSY) as f64 / 72.0,
            );
            // Points from the paper's corner; the device starts at the
            // printable area.
            let (ox, oy) = (
                GetDeviceCaps(hdc, PHYSICALOFFSETX),
                GetDeviceCaps(hdc, PHYSICALOFFSETY),
            );
            let px = |x: i32| (x as f64 * dx).round() as i32 - ox;
            let py = |y: i32| (y as f64 * dy).round() as i32 - oy;
            SetBkMode(hdc, 1);
            for page in pages {
                StartPage(hdc);
                for it in &page.items {
                    match it {
                        PageItem::Fill(r, c) => {
                            let b = CreateSolidBrush(rgb(*c));
                            let ob = SelectObject(hdc, b);
                            let op = SelectObject(hdc, GetStockObject(NULL_PEN));
                            Rectangle(
                                hdc,
                                px(r.left),
                                py(r.top),
                                px(r.right) + 1,
                                py(r.bottom) + 1,
                            );
                            SelectObject(hdc, op);
                            SelectObject(hdc, ob);
                            DeleteObject(b);
                        }
                        PageItem::Frame(r, c) => {
                            let p = CreatePen(0, dx.round() as i32, rgb(*c));
                            let op = SelectObject(hdc, p);
                            let ob = SelectObject(hdc, GetStockObject(NULL_BRUSH));
                            Rectangle(hdc, px(r.left), py(r.top), px(r.right), py(r.bottom));
                            SelectObject(hdc, ob);
                            SelectObject(hdc, op);
                            DeleteObject(p);
                        }
                        PageItem::Line(a, b, c, style) => {
                            let s = match style {
                                PenStyle::Solid => 0,
                                PenStyle::Dash => 1,
                                PenStyle::Dot => 2,
                                PenStyle::Clear => continue,
                            };
                            let p =
                                CreatePen(s, if s == 0 { dx.round() as i32 } else { 1 }, rgb(*c));
                            let op = SelectObject(hdc, p);
                            MoveToEx(hdc, px(a.x), py(a.y), std::ptr::null_mut());
                            LineTo(hdc, px(b.x), py(b.y));
                            SelectObject(hdc, op);
                            DeleteObject(p);
                        }
                        PageItem::Text(p, t, f, c) => {
                            let face = wide(if monospace(f) { "Courier New" } else { "Arial" });
                            let h = -(size_of(f) * dy).round() as i32;
                            let font = CreateFontW(
                                h,
                                0,
                                0,
                                0,
                                if f.style.contains(FontStyle::Bold) {
                                    700
                                } else {
                                    400
                                },
                                f.style.contains(FontStyle::Italic) as u32,
                                f.style.contains(FontStyle::Underline) as u32,
                                f.style.contains(FontStyle::StrikeOut) as u32,
                                1,
                                0,
                                0,
                                5,
                                0,
                                face.as_ptr(),
                            );
                            let of = SelectObject(hdc, font);
                            SetTextColor(hdc, rgb(*c));
                            let w: Vec<u16> = t.encode_utf16().collect();
                            TextOutW(hdc, px(p.x), py(p.y), w.as_ptr(), w.len() as i32);
                            SelectObject(hdc, of);
                            DeleteObject(font);
                        }
                        PageItem::Polygon(pts, c) => {
                            let b = CreateSolidBrush(rgb(*c));
                            let ob = SelectObject(hdc, b);
                            let op = SelectObject(hdc, GetStockObject(NULL_PEN));
                            let pw: Vec<PointW> = pts
                                .iter()
                                .map(|q| PointW {
                                    x: px(q.x),
                                    y: py(q.y),
                                })
                                .collect();
                            Polygon(hdc, pw.as_ptr(), pw.len() as i32);
                            SelectObject(hdc, op);
                            SelectObject(hdc, ob);
                            DeleteObject(b);
                        }
                        PageItem::Image(p, img) => {
                            stretch_image(
                                hdc,
                                img,
                                px(p.x),
                                py(p.y),
                                px(p.x + img.width) - px(p.x),
                                py(p.y + img.height) - py(p.y),
                            );
                        }
                        PageItem::Picture(r, img) => {
                            stretch_image(
                                hdc,
                                img,
                                px(r.left),
                                py(r.top),
                                px(r.right) - px(r.left),
                                py(r.bottom) - py(r.top),
                            );
                        }
                        PageItem::Path(path, c, rule) => {
                            let b = CreateSolidBrush(rgb(*c));
                            let ob = SelectObject(hdc, b);
                            let op = SelectObject(hdc, GetStockObject(NULL_PEN));
                            let fx = |v: f64| (v * dx).round() as i32 - ox;
                            let fy = |v: f64| (v * dy).round() as i32 - oy;
                            let polys: Vec<&Vec<PointF>> =
                                path.iter().filter(|p| p.len() > 2).collect();
                            let pw: Vec<PointW> = polys
                                .iter()
                                .flat_map(|p| {
                                    p.iter().map(|q| PointW {
                                        x: fx(q.0),
                                        y: fy(q.1),
                                    })
                                })
                                .collect();
                            let counts: Vec<i32> = polys.iter().map(|p| p.len() as i32).collect();
                            SetPolyFillMode(hdc, if *rule == FillRule::NonZero { 2 } else { 1 });
                            PolyPolygon(hdc, pw.as_ptr(), counts.as_ptr(), counts.len() as i32);
                            SelectObject(hdc, op);
                            SelectObject(hdc, ob);
                            DeleteObject(b);
                        }
                        PageItem::RotatedText(p, t, f, c, angle) => {
                            let face = wide(if monospace(f) { "Courier New" } else { "Arial" });
                            let h = -(size_of(f) * dy).round() as i32;
                            let font = CreateFontW(
                                h,
                                0,
                                *angle,
                                *angle,
                                if f.style.contains(FontStyle::Bold) {
                                    700
                                } else {
                                    400
                                },
                                f.style.contains(FontStyle::Italic) as u32,
                                f.style.contains(FontStyle::Underline) as u32,
                                f.style.contains(FontStyle::StrikeOut) as u32,
                                1,
                                0,
                                0,
                                5,
                                0,
                                face.as_ptr(),
                            );
                            let of = SelectObject(hdc, font);
                            SetTextColor(hdc, rgb(*c));
                            let w: Vec<u16> = t.encode_utf16().collect();
                            TextOutW(hdc, px(p.x), py(p.y), w.as_ptr(), w.len() as i32);
                            SelectObject(hdc, of);
                            DeleteObject(font);
                        }
                        PageItem::Clip(r) => {
                            SelectClipRgn(hdc, std::ptr::null_mut());
                            if let Some(r) = r {
                                IntersectClipRect(
                                    hdc,
                                    px(r.left),
                                    py(r.top),
                                    px(r.right),
                                    py(r.bottom),
                                );
                            }
                        }
                    }
                }
                EndPage(hdc);
            }
            EndDoc(hdc);
            DeleteDC(hdc);
        }
        Ok(by_driver)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_page(t: &str) -> Vec<Page> {
        vec![Page {
            items: vec![PageItem::Text(
                Point::new(10, 20),
                t.to_string(),
                Font::default(),
                Color::DEFAULT,
            )],
        }]
    }

    fn fake_mask(_t: &str, _f: &Font, _angle: i32) -> Option<crate::bitmap::TextMask> {
        Some(crate::bitmap::TextMask {
            width: 4,
            height: 3,
            coverage: vec![255; 12],
            origin: Point::new(1, 1),
        })
    }

    // Ticket XPLAT-25.
    #[test]
    fn pdf_text_outside_winansi_becomes_a_picture() {
        let pages = text_page("Привет");
        let (data, lost) = pdf_build(&pages, 600, 800, "t", &fake_mask);
        let text = String::from_utf8_lossy(&data);
        assert!(lost.is_empty());
        assert!(text.contains("/SMask") && text.contains("/Tm0 Do"));
        assert!(!text.contains("(??????) Tj"));
        // Without a way to draw it, it is reported and prints as `?`.
        let (data, lost) = pdf_build(&pages, 600, 800, "t", &|_, _, _| None);
        assert!(!lost.is_empty());
        assert!(String::from_utf8_lossy(&data).contains("(??????) Tj"));
    }

    // Ticket XPLAT-25.
    #[test]
    fn pdf_latin_text_keeps_the_compact_path() {
        let pages = text_page("Hello");
        let (a, lost) = pdf_build(&pages, 600, 800, "t", &fake_mask);
        let (b, _) = pdf_build(&pages, 600, 800, "t", &|_, _, _| None);
        assert!(lost.is_empty());
        assert_eq!(a, b);
        assert!(String::from_utf8_lossy(&a).contains("(Hello) Tj"));
    }

    #[test]
    fn pdf_maps_the_rest_of_winansi() {
        // CTRLS-16
        assert_eq!(pdf_text("Š…™"), "\\212\\205\\231");
    }

    #[test]
    fn a_document_becomes_a_pdf() {
        let mut p = Printer::default();
        p.begin_doc();
        let f = Font {
            name: "Arial".into(),
            size: 12,
            ..Font::default()
        };
        let w = p.canvas().text_width("Hello", &f);
        assert_eq!(
            w, 28,
            "Helvetica's widths: H e l l o = 722+556+222+222+556 = 2278/1000 * 12"
        );
        p.canvas()
            .text_out(Point::new(72, 72), "Hello (PDF) €", &f, Color::BLACK);
        p.canvas()
            .fill_rect(Rect::new(72, 100, 200, 120), Color::RED);
        p.new_page();
        p.canvas().fill_polygon(
            &[Point::new(10, 10), Point::new(100, 10), Point::new(50, 80)],
            Color::BLUE,
        );
        let dir = std::env::temp_dir().join(format!("ccl-print-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("doc.pdf");
        p.set_output_file(Some(file.clone()));
        p.end_doc().unwrap();
        let bytes = std::fs::read(&file).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            text.starts_with("%PDF-1.4")
                && text.contains("/Count 2")
                && text.contains("(Hello \\(PDF\\) \\200) Tj")
                && text.contains("1.000 0.000 0.000 rg"),
            "{text}"
        );
        assert!(text.trim_end().ends_with("%%EOF"));
        assert!(text.contains("/Info "), "CTRLS-16: the title is in /Info");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Ticket XPLAT-25.
    #[test]
    fn pdf_characters_the_base_fonts_cannot_show_are_reported() {
        let mut p = Printer::default();
        p.begin_doc();
        let f = Font {
            name: "Arial".into(),
            size: 12,
            ..Font::default()
        };
        p.canvas()
            .text_out(Point::new(72, 72), "Hello \u{e9}", &f, Color::BLACK);
        p.canvas()
            .text_out(Point::new(72, 100), "\u{41f}\u{440}", &f, Color::BLACK);
        let page = std::mem::take(&mut p.canvas().page);
        assert_eq!(pdf_unsupported_chars(&[page]), vec!['\u{41f}', '\u{440}']);
        assert_eq!(pdf_text("a\u{1}b"), "a b");
    }
}
