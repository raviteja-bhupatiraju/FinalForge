//! Material 3 surfaces the Skia widgetset runs above the forms: the snackbar, the modal bottom sheet, the date and
//! time pickers and the color picker.  Everything paints through the `Canvas` trait (tested without a window) and
//! the pure parts (calendar, dial) live in `platform.rs`.

use std::collections::VecDeque;
use std::time::Instant;

use super::platform::{self, SafeArea};
use super::ui::{
    Motion, Overlay, SCRIM_ALPHA, Transform, draw_shadow, font, mix, pal, round, shade,
    shadow_image,
};
use crate::graphics::{Canvas, Image};
use crate::types::{Alignment, Color, Point, Rect, Size, TextLayout, VirtualKey};

// ---------------------------------------------------------------------------
// Snackbar
// ---------------------------------------------------------------------------

/// A short message at the bottom of the window with an optional action ("Undo").
pub struct Snack {
    text: String,
    action: Option<String>,
    on_action: Option<Box<dyn FnOnce()>>,
    born: Instant,
    duration_ms: u64,
    closing: Option<Instant>,
    action_rect: Rect,
    rect: Rect,
}

const SNACK_IN_MS: u128 = 150;
const SNACK_OUT_MS: u128 = 90;

impl Snack {
    pub fn new(text: &str, action: Option<&str>, on_action: Option<Box<dyn FnOnce()>>) -> Snack {
        Snack {
            text: text.to_string(),
            action: action.map(str::to_string),
            on_action,
            born: Instant::now(),
            duration_ms: platform::snackbar_duration_ms(action.is_some()),
            closing: None,
            action_rect: Rect::default(),
            rect: Rect::default(),
        }
    }
    /// 0..1 how far it is shown: slides and fades in, fades out.
    fn level(&self) -> f32 {
        if let Some(t) = self.closing {
            return 1.0 - (t.elapsed().as_millis() as f32 / SNACK_OUT_MS as f32).min(1.0);
        }
        platform::ease_out(self.born.elapsed().as_millis() as f32 / SNACK_IN_MS as f32)
    }
    /// It slides in or fades out now (frames are needed); a snackbar that only waits needs none.
    pub fn animating(&self) -> bool {
        self.closing.is_some() || self.born.elapsed().as_millis() < SNACK_IN_MS + 20
    }
    /// It is gone (timed out and faded, or dismissed).
    fn done(&self) -> bool {
        self.closing
            .is_some_and(|t| t.elapsed().as_millis() >= SNACK_OUT_MS)
    }
    fn expire(&mut self) {
        if self.closing.is_none() && self.born.elapsed().as_millis() as u64 >= self.duration_ms {
            self.closing = Some(Instant::now());
        }
    }
    /// The window rectangle it was last drawn in (to repaint under it).
    pub fn rect(&self) -> Rect {
        self.rect
    }
    pub fn dismiss(&mut self) {
        if self.closing.is_none() {
            self.closing = Some(Instant::now());
        }
    }
    /// A tap at `p`: whether the snackbar took it; the action runs when it was on the action.
    pub fn tap(&mut self, p: Point) -> bool {
        if self.closing.is_some() || !self.rect.contains(p) {
            return false;
        }
        if self.action.is_some() && self.action_rect.inflate(8, 8).contains(p) {
            if let Some(f) = self.on_action.take() {
                f();
            }
            self.dismiss();
        }
        true
    }
}

// Clearance above the bottom edge for a navigation bar the app draws (dp); see `set_snackbar_clearance`.
thread_local! {
    static CLEARANCE: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
}

/// Tells the snackbars how tall the app's own bottom bar (the Material navigation bar) is, so they float above it.
pub fn set_snackbar_clearance(dp: i32) {
    CLEARANCE.with(|c| c.set(dp.max(0)));
}

/// Drops finished snackbars, starts the timeout of the front one, and says whether one is still showing.
pub fn snack_tick(q: &mut VecDeque<Snack>) -> bool {
    if let Some(front) = q.front_mut() {
        front.expire();
    }
    while q.front().is_some_and(Snack::done) {
        q.pop_front();
    }
    !q.is_empty()
}

/// Draws the front snackbar over everything.
pub fn paint_snacks(
    q: &mut VecDeque<Snack>,
    c: &mut dyn Canvas,
    extent: Size,
    safe: SafeArea,
    _now: Instant,
) {
    let Some(s) = q.front_mut() else { return };
    let p = pal();
    let body = font(14.0, false);
    let label = font(14.0, true);
    let action_w = s
        .action
        .as_ref()
        .map_or(0, |a| c.text_width(a, &label) + 24);
    let probe = platform::snackbar_rect(extent, safe, 48, CLEARANCE.with(|c| c.get()));
    let text_w = (probe.width() - 32 - action_w).max(40);
    let lines = super::ui::wrap(c, &s.text, &body, text_w);
    let lh = c.text_height(&body).max(20);
    let h = if lines.len() > 1 {
        (lines.len() as i32 * lh + 28).max(68)
    } else {
        48
    };
    let level = s.level();
    let slide = ((1.0 - level) * 16.0) as i32;
    let mut r = platform::snackbar_rect(extent, safe, h, CLEARANCE.with(|c| c.get()));
    r = r.offset(0, slide);
    s.rect = r;
    // The shadow image is cheap here (small), the alpha follows the level.
    let img: Image = shadow_image(r.width(), r.height(), 4, 6, 0.30 * level);
    draw_shadow(c, r, &img, 6, 2);
    round(
        c,
        r,
        4,
        mix(mix(p.inverse, p.on_inverse, 1.0 - level), p.inverse, level),
    );
    let mut y = r.top + (r.height() - lines.len() as i32 * lh) / 2;
    for l in &lines {
        c.text_rect(
            Rect::new(r.left + 16, y, r.left + 16 + text_w, y + lh),
            l,
            &body,
            p.on_inverse,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        y += lh;
    }
    if let Some(a) = &s.action {
        let ar = Rect::new(
            r.right - action_w - 8,
            r.top + (r.height() - 40) / 2,
            r.right - 8,
            r.top + (r.height() - 40) / 2 + 40,
        );
        s.action_rect = ar;
        c.text_rect(
            ar,
            a,
            &label,
            mix(p.primary, p.on_inverse, 0.55),
            Alignment::Center,
            TextLayout::Center,
        );
    }
}

// ---------------------------------------------------------------------------
// Modal bottom sheet
// ---------------------------------------------------------------------------

/// A modal bottom sheet listing choices; `None` when dismissed (back, a tap outside, a swipe down).
pub struct BottomSheet {
    title: String,
    items: Vec<String>,
    motion: Motion,
    sheet: Rect,
    rows: Vec<Rect>,
    down: Option<(Point, bool)>,
    drag: i32,
    hot: Option<usize>,
    result: Option<Option<usize>>,
    safe: SafeArea,
}

impl BottomSheet {
    pub fn new(title: &str, items: &[&str], safe: SafeArea) -> BottomSheet {
        BottomSheet {
            title: title.to_string(),
            items: items.iter().map(|s| s.to_string()).collect(),
            motion: Motion::new(250, 150),
            sheet: Rect::default(),
            rows: Vec::new(),
            down: None,
            drag: 0,
            hot: None,
            result: None,
            safe,
        }
    }
    pub fn chosen(&self) -> Option<usize> {
        self.result.flatten()
    }
    fn row_at(&self, p: Point) -> Option<usize> {
        self.rows.iter().position(|r| r.contains(p))
    }
}

impl Overlay for BottomSheet {
    fn paint_scrim(&mut self, c: &mut dyn Canvas, extent: Size) {
        let fade = (1.0 - self.drag as f32 / extent.cy.max(1) as f32).clamp(0.0, 1.0);
        shade(
            c,
            Rect::new(0, 0, extent.cx, extent.cy),
            (SCRIM_ALPHA as f32 * self.motion.level() * fade) as u8,
        );
    }
    fn paint(&mut self, c: &mut dyn Canvas, extent: Size) {
        let p = pal();
        let row_h = 56;
        let title_h = if self.title.is_empty() { 0 } else { 56 };
        let w = extent.cx.min(640);
        let max_rows =
            ((extent.cy * 9 / 10 - 40 - title_h - self.safe.bottom) / row_h).max(1) as usize;
        let shown = self.items.len().min(max_rows);
        let h = 24 + title_h + shown as i32 * row_h + 8 + self.safe.bottom;
        let target_top = extent.cy - h;
        let top = target_top + ((h as f32) * (1.0 - self.motion.level())) as i32 + self.drag.max(0);
        let sheet = Rect::new((extent.cx - w) / 2, top, (extent.cx - w) / 2 + w, top + h);
        self.sheet = sheet;
        // Rounded top corners: a taller rounded rectangle, its bottom corners below the screen.
        let img = shadow_image(sheet.width(), sheet.height() + 28, 28, 12, 0.22);
        draw_shadow(
            c,
            Rect::new(sheet.left, sheet.top, sheet.right, sheet.bottom + 28),
            &img,
            12,
            -2,
        );
        round(
            c,
            Rect::new(sheet.left, sheet.top, sheet.right, sheet.bottom + 28),
            28,
            p.surface,
        );
        // The drag handle.
        round(
            c,
            Rect::bounds(sheet.left + (sheet.width() - 32) / 2, sheet.top + 12, 32, 4),
            2,
            mix(p.surface, p.variant, 0.6),
        );
        let mut y = sheet.top + 24;
        if title_h > 0 {
            c.text_rect(
                Rect::new(sheet.left + 24, y, sheet.right - 24, y + title_h),
                &self.title,
                &font(16.0, true),
                p.on_surface,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            y += title_h;
        }
        self.rows.clear();
        for (i, item) in self.items.iter().take(shown).enumerate() {
            let r = Rect::new(sheet.left, y, sheet.right, y + row_h);
            if self.hot == Some(i) {
                c.fill_rect(r, mix(p.surface, p.on_surface, 0.10));
            }
            c.text_rect(
                Rect::new(r.left + 24, r.top, r.right - 24, r.bottom),
                item,
                &font(16.0, false),
                p.on_surface,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            self.rows.push(r);
            y += row_h;
        }
    }
    fn pointer_down(&mut self, p: Point) {
        self.down = Some((p, self.sheet.contains(p)));
        self.hot = self.row_at(p);
    }
    fn pointer_move(&mut self, p: Point) {
        if let Some((start, inside)) = self.down {
            if inside && (p.y - start.y).abs() > 8 {
                self.drag = (p.y - start.y).max(0);
                self.hot = None;
            }
        } else {
            self.hot = self.row_at(p);
        }
    }
    fn pointer_up(&mut self, p: Point) {
        let Some((start, inside)) = self.down.take() else {
            return;
        };
        self.hot = None;
        // A tap outside the sheet or a long enough swipe down dismisses it; a tap on a row picks it.
        if !inside || self.drag > 72 {
            self.result = Some(None);
        } else if self.drag == 0
            && (p.y - start.y).abs() <= 8
            && let Some(i) = self.row_at(p)
        {
            self.result = Some(Some(i));
        }
        self.drag = 0;
    }
    fn key(&mut self, key: VirtualKey) {
        if key == VirtualKey::ESCAPE {
            self.result = Some(None);
        }
    }
    fn finished(&self) -> bool {
        self.result.is_some()
    }
    fn motion(&self) -> Option<&Motion> {
        Some(&self.motion)
    }
    fn motion_mut(&mut self) -> Option<&mut Motion> {
        Some(&mut self.motion)
    }
}

// ---------------------------------------------------------------------------
// Pieces shared by the dialogs
// ---------------------------------------------------------------------------

pub(super) fn dialog_frame(c: &mut dyn Canvas, card: Rect, shadow: &mut Option<Image>) {
    let p = pal();
    if shadow
        .as_ref()
        .is_none_or(|s| s.width != card.width() + 32 || s.height != card.height() + 32)
    {
        *shadow = Some(shadow_image(
            card.width(),
            card.height(),
            platform::DIALOG_RADIUS,
            16,
            0.28,
        ));
    }
    if let Some(sh) = shadow {
        draw_shadow(c, card, sh, 16, 6);
    }
    round(c, card, platform::DIALOG_RADIUS, p.surface);
}

pub(super) fn dialog_transform(motion: &Motion, card: Rect) -> Option<Transform> {
    let l = motion.level();
    (l < 1.0).then(|| {
        let (_, scale, alpha) = platform::dialog_enter((l * 1000.0) as u64, 1000);
        Transform {
            anchor: Point::new(card.left + card.width() / 2, card.top + card.height() / 2),
            scale,
            alpha: (alpha * 255.0) as u8,
        }
    })
}

/// A text button; `layer` is the hover/press state layer.
pub(super) fn text_button(c: &mut dyn Canvas, r: Rect, caption: &str, hot: bool, down: bool) {
    let p = pal();
    if hot || down {
        round(
            c,
            r,
            20,
            mix(p.surface, p.primary, if down { 0.12 } else { 0.08 }),
        );
    }
    c.text_rect(
        r,
        caption,
        &font(14.0, true),
        p.primary,
        Alignment::Center,
        TextLayout::Center,
    );
}

fn circle(c: &mut dyn Canvas, r: Rect, color: Color) {
    let old = c.set_antialias(true);
    c.fill_ellipse(r, color);
    c.set_antialias(old);
}

pub(super) fn button_widths(c: &dyn Canvas, captions: &[&str]) -> Vec<i32> {
    captions
        .iter()
        .map(|t| (c.text_width(t, &font(14.0, true)) + 24).max(64))
        .collect()
}

// ---------------------------------------------------------------------------
// Date picker
// ---------------------------------------------------------------------------

type Date = (i32, u32, u32);

/// The date picker dialog: a month grid, with the year chooser behind the month's name.
pub struct DatePicker {
    pub date: Date,
    shown: (i32, u32),
    min: Option<Date>,
    max: Option<Date>,
    today: Date,
    years: bool,
    year_page: i32,
    result: Option<Option<Date>>,
    motion: Motion,
    card: Rect,
    shadow: Option<Image>,
    days: Vec<(Rect, u32)>,
    year_cells: Vec<(Rect, i32)>,
    prev: Rect,
    next: Rect,
    title: Rect,
    ok: Rect,
    cancel: Rect,
    hot: Option<Point>,
    pressed: Option<Point>,
}

impl DatePicker {
    pub fn new(initial: Date, min: Option<Date>, max: Option<Date>, today: Date) -> DatePicker {
        let date = platform::clamp_date(initial, min, max);
        DatePicker {
            date,
            shown: (date.0, date.1),
            min,
            max,
            today,
            years: false,
            year_page: date.0 - date.0.rem_euclid(12),
            result: None,
            motion: Motion::new(200, 120),
            card: Rect::default(),
            shadow: None,
            days: Vec::new(),
            year_cells: Vec::new(),
            prev: Rect::default(),
            next: Rect::default(),
            title: Rect::default(),
            ok: Rect::default(),
            cancel: Rect::default(),
            hot: None,
            pressed: None,
        }
    }
    /// The chosen date, when OK was pressed.
    pub fn chosen(&self) -> Option<Date> {
        self.result.flatten()
    }
    fn allowed(&self, d: Date) -> bool {
        self.min.is_none_or(|m| d >= m) && self.max.is_none_or(|m| d <= m)
    }
    fn headline(&self) -> String {
        const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        let (y, m, d) = self.date;
        format!(
            "{}, {} {}",
            DAYS[platform::weekday(y, m, d) as usize],
            &platform::MONTHS[(m - 1) as usize][..3],
            d
        )
    }
    /// One page forward (`step` 1) or back (-1): a month, or twelve years in the year chooser.
    fn turn(&mut self, step: i32) {
        if self.years {
            self.year_page += 12 * step;
        } else {
            self.shown = platform::add_months(self.shown.0, self.shown.1, step);
        }
    }
    fn tap(&mut self, p: Point) {
        if self.cancel.contains(p) {
            self.result = Some(None);
        } else if self.ok.contains(p) {
            self.result = Some(Some(self.date));
        } else if self.title.contains(p) {
            self.years = !self.years;
            self.year_page = self.shown.0 - self.shown.0.rem_euclid(12);
        } else if self.years {
            if self.prev.contains(p) {
                self.year_page -= 12;
            } else if self.next.contains(p) {
                self.year_page += 12;
            } else if let Some((_, y)) =
                self.year_cells.iter().find(|(r, _)| r.contains(p)).copied()
            {
                self.shown.0 = y;
                self.date = platform::clamp_date((y, self.date.1, self.date.2), self.min, self.max);
                self.shown = (self.date.0, self.shown.1);
                self.years = false;
            }
        } else if self.prev.contains(p) {
            self.shown = platform::add_months(self.shown.0, self.shown.1, -1);
        } else if self.next.contains(p) {
            self.shown = platform::add_months(self.shown.0, self.shown.1, 1);
        } else if let Some((_, d)) = self.days.iter().find(|(r, _)| r.contains(p)).copied() {
            let cand = (self.shown.0, self.shown.1, d);
            if self.allowed(cand) {
                self.date = cand;
            }
        }
    }
}

impl Overlay for DatePicker {
    fn paint_scrim(&mut self, c: &mut dyn Canvas, extent: Size) {
        shade(
            c,
            Rect::new(0, 0, extent.cx, extent.cy),
            (SCRIM_ALPHA as f32 * self.motion.level()) as u8,
        );
    }
    fn paint(&mut self, c: &mut dyn Canvas, extent: Size) {
        let p = pal();
        let (y0, m0) = self.shown;
        let grid = platform::month_grid(y0, m0, 0);
        let rows = if self.years { 4 } else { grid.len() as i32 };
        let tall = 20 + 100 + 1 + 56 + if self.years { 0 } else { 40 } + rows * 48 + 8 + 56 + 8;
        // A phone held sideways has no room for the tall card: the headline goes to the left of the calendar (as in
        // Material 3's landscape date picker) and the rows are closer.
        let compact = tall + 16 > extent.cy;
        const SIDE: i32 = 208;
        let row_h = if self.years { 40 } else { 34 };
        let h = if compact {
            8 + 44 + if self.years { 0 } else { 28 } + rows * row_h + 4 + 44 + 8
        } else {
            tall
        };
        let w = (if compact { 600 } else { 328 }).min(extent.cx - 24);
        let mut card = platform::dialog_card(Size::new(w + 48, extent.cy), h);
        card = Rect::bounds((extent.cx - w) / 2, card.top, w, card.height());
        self.card = card;
        dialog_frame(c, card, &mut self.shadow);
        // The calendar's area: the whole card, or what is right of the headline.
        let (gx, gw) = if compact {
            (card.left + SIDE, card.width() - SIDE)
        } else {
            (card.left, card.width())
        };
        let mut y;
        if compact {
            let x = card.left + 24;
            c.text_rect(
                Rect::new(x, card.top + 24, gx - 16, card.top + 44),
                "Select date",
                &font(12.0, true),
                p.variant,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            c.text_rect(
                Rect::new(x, card.top + 52, gx - 8, card.top + 108),
                &self.headline(),
                &font(28.0, false),
                p.on_surface,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            c.line(
                Point::new(gx, card.top + 16),
                Point::new(gx, card.bottom - 16),
                p.outline,
                crate::graphics::PenStyle::Solid,
            );
            y = card.top + 8;
        } else {
            let x = card.left + 24;
            y = card.top + 20;
            c.text_rect(
                Rect::new(x, y, card.right - 24, y + 20),
                "Select date",
                &font(12.0, true),
                p.variant,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            y += 24;
            c.text_rect(
                Rect::new(x, y, card.right - 24, y + 48),
                &self.headline(),
                &font(30.0, false),
                p.on_surface,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            y += 56;
            c.line(
                Point::new(card.left, y),
                Point::new(card.right, y),
                p.outline,
                crate::graphics::PenStyle::Solid,
            );
            y += 1;
        }
        // The month row: the name (a button to the years) and the chevrons.
        let name = if self.years {
            format!("{} - {}", self.year_page, self.year_page + 11)
        } else {
            format!("{} {}", platform::MONTHS[(m0 - 1) as usize], y0)
        };
        if compact {
            self.title = Rect::new(gx + 12, y, card.right - 100, y + 44);
            self.prev = Rect::bounds(card.right - 96, y, 44, 44);
            self.next = Rect::bounds(card.right - 52, y, 44, 44);
        } else {
            self.title = Rect::new(card.left + 12, y + 8, card.right - 112, y + 48);
            self.prev = Rect::bounds(card.right - 104, y + 4, 48, 48);
            self.next = Rect::bounds(card.right - 56, y + 4, 48, 48);
        }
        c.text_rect(
            Rect::new(
                self.title.left + 12,
                self.title.top,
                self.title.right,
                self.title.bottom,
            ),
            &format!(
                "{name} {}",
                if self.years { "\u{25B4}" } else { "\u{25BE}" }
            ),
            &font(14.0, true),
            p.on_surface,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        c.text_rect(
            self.prev,
            "\u{2039}",
            &font(24.0, false),
            p.on_surface,
            Alignment::Center,
            TextLayout::Center,
        );
        c.text_rect(
            self.next,
            "\u{203A}",
            &font(24.0, false),
            p.on_surface,
            Alignment::Center,
            TextLayout::Center,
        );
        y += if compact { 44 } else { 56 };
        self.days.clear();
        self.year_cells.clear();
        let cell_w = (gw - 24) / 7;
        if self.years {
            let cw = (gw - 48) / 3;
            let (rh, chip_h) = if compact { (40, 32) } else { (48, 36) };
            for i in 0..12 {
                let yr = self.year_page + i;
                let r = Rect::bounds(gx + 24 + (i % 3) * cw, y + (i / 3) * rh, cw, rh);
                let cr = Rect::bounds(
                    r.left + (cw - 72) / 2,
                    r.top + (rh - chip_h) / 2,
                    72,
                    chip_h,
                );
                let selected = yr == self.shown.0;
                if selected {
                    round(c, cr, chip_h / 2, p.primary);
                }
                c.text_rect(
                    cr,
                    &yr.to_string(),
                    &font(14.0, false),
                    if selected { p.on_primary } else { p.on_surface },
                    Alignment::Center,
                    TextLayout::Center,
                );
                self.year_cells.push((r, yr));
            }
        } else {
            const WD: [&str; 7] = ["S", "M", "T", "W", "T", "F", "S"];
            let (wd_h, rh, disc_d) = if compact { (28, 34, 32) } else { (40, 48, 40) };
            for (i, d) in WD.iter().enumerate() {
                c.text_rect(
                    Rect::bounds(gx + 12 + i as i32 * cell_w, y, cell_w, wd_h),
                    d,
                    &font(14.0, false),
                    p.on_surface,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
            y += wd_h;
            for row in &grid {
                for (i, cell) in row.iter().enumerate() {
                    let Some(d) = cell else { continue };
                    let r = Rect::bounds(gx + 12 + i as i32 * cell_w, y, cell_w, rh);
                    let disc = Rect::bounds(
                        r.left + (cell_w - disc_d) / 2,
                        r.top + (rh - disc_d) / 2,
                        disc_d,
                        disc_d,
                    );
                    let cand = (y0, m0, *d);
                    let selected = cand == self.date;
                    let ok = self.allowed(cand);
                    if selected {
                        circle(c, disc, p.primary);
                    } else if cand == self.today {
                        circle(c, disc, p.primary);
                        circle(c, disc.inflate(-1, -1), p.surface);
                    }
                    let fg = if selected {
                        p.on_primary
                    } else if ok {
                        p.on_surface
                    } else {
                        mix(p.surface, p.on_surface, 0.38)
                    };
                    c.text_rect(
                        disc,
                        &d.to_string(),
                        &font(14.0, false),
                        fg,
                        Alignment::Center,
                        TextLayout::Center,
                    );
                    self.days.push((r, *d));
                }
                y += rh;
            }
        }
        y = card.bottom - 8 - if compact { 44 } else { 48 };
        let widths = button_widths(c, &["Cancel", "OK"]);
        let (rects, _) = platform::button_row(gx, card.right, y, &widths);
        self.cancel = rects[0];
        self.ok = rects[1];
        let hot_at = |r: Rect| self.hot.is_some_and(|h| r.contains(h));
        let down_at = |r: Rect| self.pressed.is_some_and(|h| r.contains(h));
        text_button(
            c,
            self.cancel,
            "Cancel",
            hot_at(self.cancel),
            down_at(self.cancel),
        );
        text_button(c, self.ok, "OK", hot_at(self.ok), down_at(self.ok));
    }
    fn pointer_down(&mut self, p: Point) {
        self.pressed = Some(p);
        self.hot = Some(p);
    }
    fn pointer_move(&mut self, p: Point) {
        self.hot = Some(p);
    }
    fn pointer_up(&mut self, p: Point) {
        let start = self.pressed.take();
        if !self.card.contains(p) && start.is_some_and(|s| !self.card.contains(s)) {
            self.result = Some(None);
            return;
        }
        if let Some(s) = start {
            let (dx, dy) = (p.x - s.x, p.y - s.y);
            if dx.abs() < 16 && dy.abs() < 16 {
                self.tap(p);
            } else if self.card.contains(s) && dx.abs().max(dy.abs()) >= 48 {
                // A swipe turns the page: the month, or the twelve years of the year chooser (left or up: later).
                let step = if dx.abs() >= dy.abs() {
                    -dx.signum()
                } else {
                    -dy.signum()
                };
                self.turn(step);
            }
        }
    }
    fn key(&mut self, key: VirtualKey) {
        match key {
            VirtualKey::ESCAPE => self.result = Some(None),
            VirtualKey::RETURN => self.result = Some(Some(self.date)),
            VirtualKey::LEFT | VirtualKey::RIGHT | VirtualKey::UP | VirtualKey::DOWN => {
                let step = match key {
                    VirtualKey::LEFT => -1,
                    VirtualKey::RIGHT => 1,
                    VirtualKey::UP => -7,
                    _ => 7,
                };
                let (y, m, d) = self.date;
                let n = d as i32 + step;
                let dim = platform::days_in_month(y, m) as i32;
                let (ny, nm, nd) = if n < 1 {
                    let (py, pm) = platform::add_months(y, m, -1);
                    (py, pm, (platform::days_in_month(py, pm) as i32 + n) as u32)
                } else if n > dim {
                    let (ny, nm) = platform::add_months(y, m, 1);
                    (ny, nm, (n - dim) as u32)
                } else {
                    (y, m, n as u32)
                };
                self.date = platform::clamp_date((ny, nm, nd), self.min, self.max);
                self.shown = (self.date.0, self.date.1);
            }
            _ => {}
        }
    }
    fn finished(&self) -> bool {
        self.result.is_some()
    }
    fn motion(&self) -> Option<&Motion> {
        Some(&self.motion)
    }
    fn motion_mut(&mut self) -> Option<&mut Motion> {
        Some(&mut self.motion)
    }
    fn transform(&self) -> Option<Transform> {
        dialog_transform(&self.motion, self.card)
    }
}

// ---------------------------------------------------------------------------
// Time picker
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DialMode {
    Hour,
    Minute,
}

/// The time picker dialog: the time as two boxes (and AM/PM) over a clock dial.
pub struct TimePicker {
    pub hour: u32,
    pub minute: u32,
    pub is24: bool,
    mode: DialMode,
    result: Option<Option<(u32, u32)>>,
    motion: Motion,
    card: Rect,
    shadow: Option<Image>,
    dial: (Point, i32),
    hour_box: Rect,
    minute_box: Rect,
    am: Rect,
    pm: Rect,
    ok: Rect,
    cancel: Rect,
    dragging: bool,
    pressed: Option<Point>,
}

impl TimePicker {
    pub fn new(hour: u32, minute: u32, is24: bool) -> TimePicker {
        TimePicker {
            hour: hour % 24,
            minute: minute % 60,
            is24,
            mode: DialMode::Hour,
            result: None,
            motion: Motion::new(200, 120),
            card: Rect::default(),
            shadow: None,
            dial: (Point::new(0, 0), 100),
            hour_box: Rect::default(),
            minute_box: Rect::default(),
            am: Rect::default(),
            pm: Rect::default(),
            ok: Rect::default(),
            cancel: Rect::default(),
            dragging: false,
            pressed: None,
        }
    }
    pub fn chosen(&self) -> Option<(u32, u32)> {
        self.result.flatten()
    }
    fn set_from_dial(&mut self, p: Point) {
        let (center, radius) = self.dial;
        let (dx, dy) = ((p.x - center.x) as f32, (p.y - center.y) as f32);
        match self.mode {
            DialMode::Minute => self.minute = platform::dial_value(dx, dy, 60),
            DialMode::Hour => {
                let step = platform::dial_value(dx, dy, 12);
                if self.is24 {
                    let inner = (dx * dx + dy * dy).sqrt() < radius as f32 * 0.62;
                    self.hour = if inner {
                        if step == 0 { 0 } else { 12 + step }
                    } else if step == 0 {
                        12
                    } else {
                        step
                    };
                } else {
                    let pm = self.hour >= 12;
                    self.hour = step + if pm { 12 } else { 0 };
                }
            }
        }
    }
    fn hour_label(&self) -> String {
        if self.is24 {
            format!("{:02}", self.hour)
        } else {
            let h = self.hour % 12;
            format!("{:02}", if h == 0 { 12 } else { h })
        }
    }
}

impl Overlay for TimePicker {
    fn paint_scrim(&mut self, c: &mut dyn Canvas, extent: Size) {
        shade(
            c,
            Rect::new(0, 0, extent.cx, extent.cy),
            (SCRIM_ALPHA as f32 * self.motion.level()) as u8,
        );
    }
    fn paint(&mut self, c: &mut dyn Canvas, extent: Size) {
        let p = pal();
        let tall = 24 + 20 + 12 + 80 + 24 + 256 + 24 + 48 + 8;
        // A phone held sideways has no room for the tall card: the time boxes go to the left of a smaller dial.
        let compact = tall + 16 > extent.cy;
        const SIDE: i32 = 300;
        let k = if compact { 0.78f32 } else { 1.0 };
        let dial_d = (256.0 * k) as i32;
        let h = if compact {
            16 + dial_d + 8 + 48 + 8
        } else {
            tall
        };
        let w = (if compact { 580 } else { 328 }).min(extent.cx - 24);
        let mut card = platform::dialog_card(Size::new(w + 48, extent.cy), h);
        card = Rect::bounds((extent.cx - w) / 2, card.top, w, card.height());
        self.card = card;
        dialog_frame(c, card, &mut self.shadow);
        let (box_w, box_h, gap, digits) = if compact {
            (80, 72, 16, 44.0)
        } else {
            (96, 80, 24, 52.0)
        };
        let ampm_w = 52;
        let (mut y, x0);
        if compact {
            c.text_rect(
                Rect::new(
                    card.left + 24,
                    card.top + 24,
                    card.left + SIDE - 8,
                    card.top + 44,
                ),
                "Select time",
                &font(12.0, true),
                p.variant,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            y = card.top + 72;
            x0 = card.left + 24;
        } else {
            y = card.top + 24;
            c.text_rect(
                Rect::new(card.left + 24, y, card.right - 24, y + 20),
                "Select time",
                &font(12.0, true),
                p.variant,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            y += 32;
            let total = box_w * 2 + gap + if self.is24 { 0 } else { 12 + ampm_w };
            x0 = card.left + (card.width() - total) / 2;
        }
        // The two boxes.
        self.hour_box = Rect::bounds(x0, y, box_w, box_h);
        self.minute_box = Rect::bounds(x0 + box_w + gap, y, box_w, box_h);
        let sel = mix(p.surface, p.primary, 0.22);
        let idle = mix(p.surface, p.on_surface, 0.08);
        round(
            c,
            self.hour_box,
            8,
            if self.mode == DialMode::Hour {
                sel
            } else {
                idle
            },
        );
        round(
            c,
            self.minute_box,
            8,
            if self.mode == DialMode::Minute {
                sel
            } else {
                idle
            },
        );
        c.text_rect(
            self.hour_box,
            &self.hour_label(),
            &font(digits, false),
            if self.mode == DialMode::Hour {
                p.primary
            } else {
                p.on_surface
            },
            Alignment::Center,
            TextLayout::Center,
        );
        c.text_rect(
            self.minute_box,
            &format!("{:02}", self.minute),
            &font(digits, false),
            if self.mode == DialMode::Minute {
                p.primary
            } else {
                p.on_surface
            },
            Alignment::Center,
            TextLayout::Center,
        );
        c.text_rect(
            Rect::bounds(x0 + box_w, y, gap, box_h),
            ":",
            &font(digits, false),
            p.on_surface,
            Alignment::Center,
            TextLayout::Center,
        );
        if !self.is24 {
            self.am = Rect::bounds(self.minute_box.right + 12, y, ampm_w, box_h / 2);
            self.pm = Rect::bounds(self.minute_box.right + 12, y + box_h / 2, ampm_w, box_h / 2);
            for (r, label, on) in [
                (self.am, "AM", self.hour < 12),
                (self.pm, "PM", self.hour >= 12),
            ] {
                if on {
                    round(c, r, 4, mix(p.surface, p.primary, 0.22));
                }
                c.text_rect(
                    r,
                    label,
                    &font(14.0, true),
                    if on { p.primary } else { p.variant },
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
            crate::visuals::stroke_round(
                c,
                Rect::new(self.am.left, self.am.top, self.pm.right, self.pm.bottom),
                4,
                p.outline,
            );
        }
        y += box_h + 24;
        // The dial.
        let center = if compact {
            Point::new(
                card.left + SIDE + (card.width() - SIDE) / 2,
                card.top + 16 + dial_d / 2,
            )
        } else {
            Point::new(card.left + card.width() / 2, y + 128)
        };
        let ring = 100.0 * k;
        let inner = 64.0 * k;
        self.dial = (center, ring as i32);
        circle(
            c,
            Rect::bounds(center.x - dial_d / 2, center.y - dial_d / 2, dial_d, dial_d),
            mix(p.surface, p.on_surface, 0.10),
        );
        let (value, count) = if self.mode == DialMode::Hour {
            (self.hour, 12)
        } else {
            (self.minute, 60)
        };
        let inner_ring =
            self.mode == DialMode::Hour && self.is24 && (self.hour == 0 || self.hour > 12);
        let angle = match self.mode {
            DialMode::Hour => (value % 12) as f32 * 30.0,
            DialMode::Minute => value as f32 * 6.0,
        };
        let r_sel = if inner_ring { inner } else { ring };
        let (sx, sy) = (
            center.x as f32 + r_sel * angle.to_radians().sin(),
            center.y as f32 - r_sel * angle.to_radians().cos(),
        );
        // Hand, then the selection circle.
        let hand_end = Point::new(sx.round() as i32, sy.round() as i32);
        let old = c.set_antialias(true);
        c.polyline_f(
            &[(center.x as f64, center.y as f64), (sx as f64, sy as f64)],
            p.primary,
            crate::graphics::PenStyle::Solid,
        );
        c.set_antialias(old);
        circle(c, Rect::bounds(center.x - 4, center.y - 4, 8, 8), p.primary);
        let knob = (48.0 * k) as i32;
        circle(
            c,
            Rect::bounds(hand_end.x - knob / 2, hand_end.y - knob / 2, knob, knob),
            p.primary,
        );
        let _ = count;
        let label_font = font(if compact { 14.0 } else { 16.0 }, false);
        let place = |ring_r: f32, i: u32| {
            let a = (i as f32 * 30.0).to_radians();
            (
                center.x as f32 + ring_r * a.sin(),
                center.y as f32 - ring_r * a.cos(),
            )
        };
        match self.mode {
            DialMode::Hour => {
                for i in 0..12u32 {
                    let (lx, ly) = place(ring, i);
                    let text = if i == 0 { 12 } else { i };
                    let on = if self.is24 {
                        !inner_ring && self.hour == text
                    } else {
                        self.hour % 12 == i
                    };
                    c.text_rect(
                        Rect::bounds(lx as i32 - 20, ly as i32 - 12, 40, 24),
                        &text.to_string(),
                        &label_font,
                        if on { p.on_primary } else { p.on_surface },
                        Alignment::Center,
                        TextLayout::Center,
                    );
                    if self.is24 {
                        let (ix, iy) = place(inner, i);
                        let t = if i == 0 { 0 } else { 12 + i };
                        let on_in = inner_ring && self.hour == t;
                        c.text_rect(
                            Rect::bounds(ix as i32 - 20, iy as i32 - 12, 40, 24),
                            &format!("{t:02}"),
                            &font(if compact { 12.0 } else { 14.0 }, false),
                            if on_in { p.on_primary } else { p.on_surface },
                            Alignment::Center,
                            TextLayout::Center,
                        );
                    }
                }
            }
            DialMode::Minute => {
                for i in 0..12u32 {
                    let (lx, ly) = place(ring, i);
                    let m = i * 5;
                    let on = self.minute == m;
                    c.text_rect(
                        Rect::bounds(lx as i32 - 20, ly as i32 - 12, 40, 24),
                        &format!("{m:02}"),
                        &label_font,
                        if on { p.on_primary } else { p.on_surface },
                        Alignment::Center,
                        TextLayout::Center,
                    );
                }
            }
        }
        let by = card.bottom - 8 - 48;
        let widths = button_widths(c, &["Cancel", "OK"]);
        let (rects, _) = platform::button_row(
            if compact { card.left + SIDE } else { card.left },
            card.right,
            by,
            &widths,
        );
        self.cancel = rects[0];
        self.ok = rects[1];
        text_button(
            c,
            self.cancel,
            "Cancel",
            false,
            self.pressed.is_some_and(|q| self.cancel.contains(q)),
        );
        text_button(
            c,
            self.ok,
            "OK",
            false,
            self.pressed.is_some_and(|q| self.ok.contains(q)),
        );
    }
    fn pointer_down(&mut self, p: Point) {
        self.pressed = Some(p);
        let (center, radius) = self.dial;
        let near = ((p.x - center.x).pow(2) + (p.y - center.y).pow(2)) as f32
            <= ((radius + 28) as f32).powi(2);
        if near {
            self.dragging = true;
            self.set_from_dial(p);
        }
    }
    fn pointer_move(&mut self, p: Point) {
        if self.dragging {
            self.set_from_dial(p);
        }
    }
    fn pointer_up(&mut self, p: Point) {
        let start = self.pressed.take();
        if self.dragging {
            self.dragging = false;
            self.set_from_dial(p);
            if self.mode == DialMode::Hour {
                self.mode = DialMode::Minute;
            }
            return;
        }
        // A tap outside the card (down and up) cancels, like the Cancel button.
        if (!self.card.contains(p) && start.is_some_and(|s| !self.card.contains(s)))
            || self.cancel.contains(p)
        {
            self.result = Some(None);
        } else if self.ok.contains(p) {
            self.result = Some(Some((self.hour, self.minute)));
        } else if self.hour_box.contains(p) {
            self.mode = DialMode::Hour;
        } else if self.minute_box.contains(p) {
            self.mode = DialMode::Minute;
        } else if !self.is24 && self.am.contains(p) && self.hour >= 12 {
            self.hour -= 12;
        } else if !self.is24 && self.pm.contains(p) && self.hour < 12 {
            self.hour += 12;
        }
    }
    fn key(&mut self, key: VirtualKey) {
        match key {
            VirtualKey::ESCAPE => self.result = Some(None),
            VirtualKey::RETURN => self.result = Some(Some((self.hour, self.minute))),
            VirtualKey::UP | VirtualKey::RIGHT => {
                if self.mode == DialMode::Hour {
                    self.hour = (self.hour + 1) % 24
                } else {
                    self.minute = (self.minute + 1) % 60
                }
            }
            VirtualKey::DOWN | VirtualKey::LEFT => {
                if self.mode == DialMode::Hour {
                    self.hour = (self.hour + 23) % 24
                } else {
                    self.minute = (self.minute + 59) % 60
                }
            }
            VirtualKey::TAB => {
                self.mode = if self.mode == DialMode::Hour {
                    DialMode::Minute
                } else {
                    DialMode::Hour
                }
            }
            _ => {}
        }
    }
    fn finished(&self) -> bool {
        self.result.is_some()
    }
    fn motion(&self) -> Option<&Motion> {
        Some(&self.motion)
    }
    fn motion_mut(&mut self) -> Option<&mut Motion> {
        Some(&mut self.motion)
    }
    fn transform(&self) -> Option<Transform> {
        dialog_transform(&self.motion, self.card)
    }
}

// ---------------------------------------------------------------------------
// Color picker
// ---------------------------------------------------------------------------

/// Material colors: 16 hues in three shades each.
pub const PALETTE: [[u32; 3]; 16] = [
    [0xE57373, 0xF44336, 0xD32F2F],
    [0xF06292, 0xE91E63, 0xC2185B],
    [0xBA68C8, 0x9C27B0, 0x7B1FA2],
    [0x9575CD, 0x673AB7, 0x512DA8],
    [0x7986CB, 0x3F51B5, 0x303F9F],
    [0x64B5F6, 0x2196F3, 0x1976D2],
    [0x4FC3F7, 0x03A9F4, 0x0288D1],
    [0x4DD0E1, 0x00BCD4, 0x0097A7],
    [0x4DB6AC, 0x009688, 0x00796B],
    [0x81C784, 0x4CAF50, 0x388E3C],
    [0xAED581, 0x8BC34A, 0x689F38],
    [0xFFF176, 0xFFEB3B, 0xFBC02D],
    [0xFFB74D, 0xFF9800, 0xF57C00],
    [0xFF8A65, 0xFF5722, 0xE64A19],
    [0x8D6E63, 0x795548, 0x5D4037],
    [0xBDBDBD, 0x9E9E9E, 0x616161],
];

/// The color dialog: a grid of Material swatches.
pub struct ColorPicker {
    pub color: Color,
    result: Option<Option<Color>>,
    motion: Motion,
    card: Rect,
    shadow: Option<Image>,
    cells: Vec<(Rect, u32)>,
    ok: Rect,
    cancel: Rect,
    pressed: Option<Point>,
}

impl ColorPicker {
    pub fn new(initial: Color) -> ColorPicker {
        ColorPicker {
            color: initial,
            result: None,
            motion: Motion::new(200, 120),
            card: Rect::default(),
            shadow: None,
            cells: Vec::new(),
            ok: Rect::default(),
            cancel: Rect::default(),
            pressed: None,
        }
    }
    pub fn chosen(&self) -> Option<Color> {
        self.result.flatten()
    }
    fn rgb(&self) -> u32 {
        let (r, g, b) = self.color.to_rgb_default();
        (r as u32) << 16 | (g as u32) << 8 | b as u32
    }
}

impl Overlay for ColorPicker {
    fn paint_scrim(&mut self, c: &mut dyn Canvas, extent: Size) {
        shade(
            c,
            Rect::new(0, 0, extent.cx, extent.cy),
            (SCRIM_ALPHA as f32 * self.motion.level()) as u8,
        );
    }
    fn paint(&mut self, c: &mut dyn Canvas, extent: Size) {
        let p = pal();
        let w = 328.min(extent.cx - 24);
        let cell = ((w - 48) / 6).min(48);
        let rows = 8;
        let h = 24 + 28 + 16 + rows * cell + 16 + 48 + 8;
        let mut card = platform::dialog_card(Size::new(w + 48, extent.cy), h);
        card = Rect::bounds((extent.cx - w) / 2, card.top, w, card.height());
        self.card = card;
        dialog_frame(c, card, &mut self.shadow);
        let mut y = card.top + 24;
        c.text_rect(
            Rect::new(card.left + 24, y, card.right - 24, y + 28),
            "Select color",
            &font(24.0, false),
            p.on_surface,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        y += 28 + 16;
        self.cells.clear();
        let cur = self.rgb();
        let x0 = card.left + (card.width() - cell * 6) / 2;
        for i in 0..48usize {
            let rgb = PALETTE[i / 3][i % 3];
            let r = Rect::bounds(
                x0 + (i % 6) as i32 * cell,
                y + (i / 6) as i32 * cell,
                cell,
                cell,
            );
            let sw = r.inflate(-4, -4);
            circle(
                c,
                sw,
                Color::Rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8),
            );
            if rgb == cur {
                circle(c, sw.inflate(2, 2), p.on_surface);
                circle(
                    c,
                    sw.inflate(-1, -1),
                    Color::Rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8),
                );
                c.text_rect(
                    sw,
                    "\u{2713}",
                    &font(18.0, true),
                    Color::WHITE,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
            self.cells.push((r, rgb));
        }
        let by = card.bottom - 8 - 48;
        let widths = button_widths(c, &["Cancel", "OK"]);
        let (rects, _) = platform::button_row(card.left, card.right, by, &widths);
        self.cancel = rects[0];
        self.ok = rects[1];
        text_button(
            c,
            self.cancel,
            "Cancel",
            false,
            self.pressed.is_some_and(|q| self.cancel.contains(q)),
        );
        text_button(
            c,
            self.ok,
            "OK",
            false,
            self.pressed.is_some_and(|q| self.ok.contains(q)),
        );
    }
    fn pointer_down(&mut self, p: Point) {
        self.pressed = Some(p);
    }
    fn pointer_move(&mut self, _p: Point) {}
    fn pointer_up(&mut self, p: Point) {
        let start = self.pressed.take();
        // A tap outside the card (down and up) cancels, like the Cancel button.
        if (!self.card.contains(p) && start.is_some_and(|s| !self.card.contains(s)))
            || self.cancel.contains(p)
        {
            self.result = Some(None);
        } else if self.ok.contains(p) {
            self.result = Some(Some(self.color));
        } else if let Some((_, rgb)) = self.cells.iter().find(|(r, _)| r.contains(p)).copied() {
            self.color = Color::Rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
        }
    }
    fn key(&mut self, key: VirtualKey) {
        match key {
            VirtualKey::ESCAPE => self.result = Some(None),
            VirtualKey::RETURN => self.result = Some(Some(self.color)),
            _ => {}
        }
    }
    fn finished(&self) -> bool {
        self.result.is_some()
    }
    fn motion(&self) -> Option<&Motion> {
        Some(&self.motion)
    }
    fn motion_mut(&mut self) -> Option<&mut Motion> {
        Some(&mut self.motion)
    }
    fn transform(&self) -> Option<Transform> {
        dialog_transform(&self.motion, self.card)
    }
}
