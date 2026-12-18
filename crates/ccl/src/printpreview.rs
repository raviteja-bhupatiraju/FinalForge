//! `PrintPreview` (`TJvPreviewControl`, FastReport's `TfrPreview`): a
//! control showing printed pages (from the `Printer` or given), one or
//! several at a time, zoomed to fit or by percent.  Built on the
//! `printers` module's public API (`Page`, `draw_page`).

use crate::app::App;
use crate::component::Component;
use crate::controls::{Control, ControlBase, Dirty, PaintInfo};
use crate::event::Event;
use crate::graphics::Canvas;
use crate::messages::*;
use crate::printers::{Page, draw_page, printer};
use crate::types::*;

crate::ccl_enum! {
    /// `ZoomMode`.
    #[derive(Default)]
    pub enum PreviewZoomMode {
        /// Whole pages fit (`Columns` x `Rows` of them).
        #[default]
        FitPage => "zmFitPage",
        /// The pages fill the width.
        FitWidth => "zmFitWidth",
        /// `Zoom` percent.
        Custom => "zmCustom",
    }
}

/// `PrintPreview`.
#[derive(Debug)]
pub struct PrintPreview {
    pub(crate) ctl: ControlBase,
    pages: Vec<Page>,
    /// Page size in points.
    page_width: i32,
    page_height: i32,
    page_index: usize,
    columns: i32,
    rows: i32,
    zoom_mode: PreviewZoomMode,
    zoom: i32,
    /// Pixels between and around pages.
    gap: i32,
    pub on_page_change: Event<()>,
    pub on_zoom_change: Event<()>,
}

impl Default for PrintPreview {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(300, 400);
        ctl.color = Color::Rgb(128, 128, 128);
        PrintPreview {
            ctl,
            pages: Vec::new(),
            page_width: 595,
            page_height: 842,
            page_index: 0,
            columns: 1,
            rows: 1,
            zoom_mode: PreviewZoomMode::FitPage,
            zoom: 100,
            gap: 12,
            on_page_change: Event::new(),
            on_zoom_change: Event::new(),
        }
    }
}

impl PrintPreview {
    /// Shows `pages` of `width` x `height` points.
    pub fn set_pages(&mut self, pages: Vec<Page>, width: i32, height: i32) {
        self.pages = pages;
        self.page_width = width.max(1);
        self.page_height = height.max(1);
        self.page_index = self.page_index.min(self.pages.len().saturating_sub(1));
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    /// Shows the printer's document (after drawing, before `end_doc`).
    pub fn load_from_printer(&mut self) {
        let (pages, w, h) = printer(|p| (p.pages(), p.page_width(), p.page_height()));
        self.set_pages(pages, w, h);
    }
    pub fn pages(&self) -> &[Page] {
        &self.pages
    }
    /// `PageCount`.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }
    /// `PageIndex` (`TopPage`): the first page shown, 0-based.
    pub fn page_index(&self) -> usize {
        self.page_index
    }
    pub fn set_page_index(&mut self, app: &mut App, i: usize) {
        let i = i.min(self.pages.len().saturating_sub(1));
        if i != self.page_index {
            self.page_index = i;
            self.ctl.invalidate();
            crate::fire!(self.on_page_change, app, self, &mut ());
        }
    }
    /// How many pages show at once.
    pub fn pages_per_view(&self) -> usize {
        (self.columns.max(1) * self.rows.max(1)) as usize
    }
    pub fn first_page(&mut self, app: &mut App) {
        self.set_page_index(app, 0);
    }
    pub fn prior_page(&mut self, app: &mut App) {
        let n = self.pages_per_view();
        self.set_page_index(app, self.page_index.saturating_sub(n));
    }
    pub fn next_page(&mut self, app: &mut App) {
        let n = self.pages_per_view();
        if self.page_index + n < self.pages.len() {
            self.set_page_index(app, self.page_index + n);
        }
    }
    pub fn last_page(&mut self, app: &mut App) {
        let n = self.pages_per_view();
        let last = self.pages.len().saturating_sub(1);
        self.set_page_index(app, last - last % n);
    }
    pub fn columns(&self) -> i32 {
        self.columns
    }
    /// `Columns` / `Rows`: the grid of pages shown.
    pub fn set_columns(&mut self, v: i32) {
        self.columns = v.clamp(1, 16);
        self.ctl.invalidate();
    }
    pub fn rows(&self) -> i32 {
        self.rows
    }
    pub fn set_rows(&mut self, v: i32) {
        self.rows = v.clamp(1, 16);
        self.ctl.invalidate();
    }
    pub fn zoom_mode(&self) -> PreviewZoomMode {
        self.zoom_mode
    }
    pub fn set_zoom_mode(&mut self, v: PreviewZoomMode) {
        self.zoom_mode = v;
        self.ctl.invalidate();
    }
    /// `Zoom`: percent (with `zmCustom`; the others compute it).
    pub fn zoom(&self) -> i32 {
        self.zoom
    }
    pub fn set_zoom(&mut self, percent: i32) {
        self.zoom = percent.clamp(5, 1000);
        self.zoom_mode = PreviewZoomMode::Custom;
        self.ctl.invalidate();
    }
    /// The scale (pixels per point) the pages are drawn at.
    pub fn scale(&self) -> f64 {
        let (cols, rows) = (self.columns.max(1) as f64, self.rows.max(1) as f64);
        let (w, h) = (
            (self.ctl.width() - self.gap) as f64,
            (self.ctl.height() - self.gap) as f64,
        );
        let fit_w = (w / cols - self.gap as f64) / self.page_width as f64;
        let fit_h = (h / rows - self.gap as f64) / self.page_height as f64;
        match self.zoom_mode {
            PreviewZoomMode::FitPage => fit_w.min(fit_h),
            PreviewZoomMode::FitWidth => fit_w,
            PreviewZoomMode::Custom => self.zoom as f64 / 100.0 * 96.0 / 72.0,
        }
        .max(0.01)
    }
    /// The rectangle of slot `k` (0-based within the view).
    pub fn page_rect(&self, k: usize) -> Rect {
        let s = self.scale();
        let (pw, ph) = (
            (self.page_width as f64 * s).round() as i32,
            (self.page_height as f64 * s).round() as i32,
        );
        let cols = self.columns.max(1) as usize;
        let (col, row) = ((k % cols) as i32, (k / cols) as i32);
        let total_w = cols as i32 * (pw + self.gap) - self.gap;
        let left = ((self.ctl.width() - total_w) / 2).max(self.gap);
        Rect::bounds(
            left + col * (pw + self.gap),
            self.gap + row * (ph + self.gap),
            pw,
            ph,
        )
    }
}

crate::impl_component!(PrintPreview, class = "PrintPreview", control = ctl);
impl Component for PrintPreview {}

impl Control for PrintPreview {
    fn accepts_children(&self) -> bool {
        false
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if args.handled {
            return;
        }
        if args.shift.contains(ShiftKey::Ctrl) {
            let z = (self.zoom_percent() as f64 * if args.delta > 0 { 1.25 } else { 0.8 }).round()
                as i32;
            self.set_zoom(z);
            crate::fire!(self.on_zoom_change, app, self, &mut ());
        } else if args.delta > 0 {
            self.prior_page(app);
        } else {
            self.next_page(app);
        }
        args.handled = true;
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::bounds(0, 0, w, h), info.color);
        if c.character_cell().is_some() {
            let t = format!(
                "Page {} of {}",
                (self.page_index + 1).min(self.pages.len().max(1)),
                self.pages.len().max(1)
            );
            c.text_out(Point::new(1, 0), &t, &info.font, Color::WHITE);
            return;
        }
        let s = self.scale();
        for k in 0..self.pages_per_view() {
            let r = self.page_rect(k);
            let Some(page) = self.pages.get(self.page_index + k) else {
                if self.pages.is_empty() && k == 0 {
                    c.fill_rect(r, Color::WHITE);
                }
                continue;
            };
            c.fill_rect(r.offset(4, 4), Color::Rgb(70, 70, 70));
            c.fill_rect(r, Color::WHITE);
            let old = c.set_clip(Some(r));
            draw_page(page, c, Point::new(r.left, r.top), s);
            c.set_clip(old);
        }
    }
}

impl PrintPreview {
    /// The zoom in percent as shown now (whatever the mode).
    pub fn zoom_percent(&self) -> i32 {
        (self.scale() * 72.0 / 96.0 * 100.0).round() as i32
    }
}

crate::published! {
    impl PrintPreview {
        @base ctl;
        ZoomMode: Ident { get(s) s.zoom_mode; set(s, v) s.set_zoom_mode(v); }
        Zoom: Int { get(s) s.zoom; set(s, v) { s.zoom = i32::clamp(v, 5, 1000); s.ctl.invalidate(); }; }
        Columns: Int { get(s) s.columns; set(s, v) s.set_columns(v); }
        Rows: Int { get(s) s.rows; set(s, v) s.set_rows(v); }
        OnPageChange: Event (on_page_change);
        OnZoomChange: Event (on_zoom_change);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<PrintPreview>();
}
