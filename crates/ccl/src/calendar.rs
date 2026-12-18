//! `MonthCalendar` and `DateTimePicker` (Lazarus' `TCalendar`/
//! `TMonthCalendar` and `TDateTimePicker`), drawn by CCL so they look and
//! work alike on every widgetset.  Dates are stored in `.rfm` files as
//! `yyyy-mm-dd` (and times as `hh:nn:ss`).

use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::{Control, ControlBase, Dirty, PaintInfo};
#[cfg_attr(feature = "i18n", allow(unused_imports))]
use crate::datetime::{self, DAY_NAMES, Date, DateTime, MONTH_NAMES, Time};
use crate::event::Event;
use crate::graphics::{Canvas, PenStyle, TextMetrics};
use crate::messages::*;
use crate::types::*;

crate::ccl_enum! {
    /// `FirstDayOfWeek`.
    #[derive(Default)]
    pub enum FirstDayOfWeek {
        #[default]
        Monday => "dowMonday",
        Sunday => "dowSunday",
    }
}

fn date_text(d: Date) -> String {
    d.to_string()
}

/// The date under the days ("Today: ..."): ISO, or with feature `i18n` the
/// locale's short date.
fn shown_date(d: Date) -> String {
    #[cfg(feature = "i18n")]
    {
        crate::i18n::format_settings().format_date(d)
    }
    #[cfg(not(feature = "i18n"))]
    {
        date_text(d)
    }
}

/// `FirstDayOfWeek` of a new calendar: Monday, or with feature `i18n` the
/// locale's.
fn default_first_day() -> FirstDayOfWeek {
    #[cfg(feature = "i18n")]
    if crate::i18n::format_settings().first_day_of_week == 0 {
        return FirstDayOfWeek::Sunday;
    }
    FirstDayOfWeek::Monday
}

fn parse_date(s: &str) -> Option<Date> {
    datetime::parse(s, false).map(|d| d.date)
}

// ---------------------------------------------------------------------------
// MonthCalendar
// ---------------------------------------------------------------------------

/// `MonthCalendar`: a month of days to pick one from.
#[derive(Debug)]
pub struct MonthCalendar {
    pub(crate) ctl: ControlBase,
    date: Date,
    /// The month shown (its first day).
    shown: Date,
    min_date: Option<Date>,
    max_date: Option<Date>,
    first_day: FirstDayOfWeek,
    show_today: bool,
    show_week_numbers: bool,
    /// `OnChange`: another date was chosen.
    pub on_change: Event<()>,
    /// `OnDayDblClick`: a day was double-clicked (or Enter pressed).
    pub on_day_dbl_click: Event<()>,
    /// Set by a click or Enter: the drop-down of a picker closes.
    pub(crate) picked: bool,
}

impl Default for MonthCalendar {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(224, 168);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        let today = Date::today();
        MonthCalendar {
            ctl,
            date: today,
            shown: Date { day: 1, ..today },
            min_date: None,
            max_date: None,
            first_day: default_first_day(),
            show_today: true,
            show_week_numbers: false,
            on_change: Event::new(),
            on_day_dbl_click: Event::new(),
            picked: false,
        }
    }
}

impl MonthCalendar {
    crate::property! {
        /// `FirstDayOfWeek`.
        first_day, set_first_day: FirstDayOfWeek => Dirty::PAINT;
        /// `ShowToday`: today framed, and named under the days.
        show_today, set_show_today: bool => Dirty::PAINT;
        /// `ShowWeekNumbers`: ISO week numbers at the left.
        show_week_numbers, set_show_week_numbers: bool => Dirty::PAINT;
    }
    /// `Date`: the chosen day.
    pub fn date(&self) -> Date {
        self.date
    }
    /// `Date := d` (within `MinDate..MaxDate`); its month is shown.
    pub fn set_date(&mut self, d: Date) {
        let d = self.clamp(d);
        self.date = d;
        self.shown = Date { day: 1, ..d };
        self.ctl.invalidate();
    }
    pub fn min_date(&self) -> Option<Date> {
        self.min_date
    }
    pub fn set_min_date(&mut self, d: Option<Date>) {
        self.min_date = d;
        self.date = self.clamp(self.date);
        self.ctl.invalidate();
    }
    pub fn max_date(&self) -> Option<Date> {
        self.max_date
    }
    pub fn set_max_date(&mut self, d: Option<Date>) {
        self.max_date = d;
        self.date = self.clamp(self.date);
        self.ctl.invalidate();
    }
    fn clamp(&self, d: Date) -> Date {
        let d = self.min_date.map_or(d, |m| d.max(m));
        self.max_date.map_or(d, |m| d.min(m))
    }
    /// The month shown.
    pub fn shown_month(&self) -> (i32, u32) {
        (self.shown.year, self.shown.month)
    }
    fn pick(&mut self, app: &mut App, d: Date) {
        let d = self.clamp(d);
        let changed = d != self.date;
        self.date = d;
        if (d.year, d.month) != (self.shown.year, self.shown.month) {
            self.shown = Date { day: 1, ..d };
        }
        self.ctl.invalidate();
        if changed {
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    /// The layout: header height, weekday row, the cell size, the left
    /// margin (week numbers).
    /// `cell`: the size of a character cell on a text screen (the rows are then whole cells), else `None`.
    fn layout(&self, cell: Option<Size>) -> (i32, i32, i32, i32, i32) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let material = crate::visuals::ml::on() && cell.is_none();
        let (head, names) = match cell {
            Some(c) => (c.cy, c.cy),
            None if material => (48, 32),
            None => (24, 18),
        };
        let foot = if self.show_today {
            Self::foot(cell, material)
        } else {
            0
        };
        let cols = if self.show_week_numbers { 8 } else { 7 };
        let cw = match cell {
            Some(c) => (w / cols / c.cx * c.cx).max(2 * c.cx),
            None => (w / cols).max(1),
        };
        let ch = match cell {
            Some(c) => c.cy,
            None => ((h - head - names - foot) / 6).max(1),
        };
        let left = if self.show_week_numbers { cw } else { 0 };
        (head, names, cw, ch, left)
    }
    /// The height of the "Today" line.
    fn foot(cell: Option<Size>, material: bool) -> i32 {
        match cell {
            Some(c) => c.cy,
            None if material => 32,
            None => 18,
        }
    }
    /// The first day drawn (the grid starts on `FirstDayOfWeek`).
    fn grid_start(&self) -> Date {
        let first = self.shown;
        let wd = first.weekday() as i64; // 0 Sunday
        let back = match self.first_day {
            FirstDayOfWeek::Sunday => wd,
            FirstDayOfWeek::Monday => (wd + 6) % 7,
        };
        first.add_days(-back)
    }
    fn day_at(&self, cell: Option<Size>, x: i32, y: i32) -> Option<Date> {
        let (head, names, cw, ch, left) = self.layout(cell);
        if y < head + names || x < left {
            return None;
        }
        let (col, row) = ((x - left) / cw, (y - head - names) / ch);
        (col < 7 && row < 6).then(|| self.grid_start().add_days((row * 7 + col) as i64))
    }
}

crate::impl_component!(MonthCalendar, class = "MonthCalendar", control = ctl);
impl Component for MonthCalendar {}

impl Control for MonthCalendar {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::RETURN
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        let cell = app.metrics().character_cell();
        let (head, ..) = self.layout(cell);
        if args.y < head {
            // The arrows: a month back or on.
            let w = self.ctl.width();
            let step = if args.x < w / 4 {
                -1
            } else if args.x > w * 3 / 4 {
                1
            } else {
                0
            };
            if step != 0 {
                self.shown = self.shown.add_months(step);
                self.ctl.invalidate();
            }
            return;
        }
        if self.show_today
            && args.y
                >= self.ctl.height() - Self::foot(cell, crate::visuals::ml::on() && cell.is_none())
        {
            self.pick(app, Date::today());
            self.picked = true;
            return;
        }
        if let Some(d) = self.day_at(cell, args.x, args.y) {
            self.pick(app, d);
            self.picked = true;
        }
    }
    fn dbl_click(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        crate::fire!(self.on_day_dbl_click, app, self, &mut ());
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            self.shown = self.shown.add_months(if args.delta > 0 { -1 } else { 1 });
            self.ctl.invalidate();
            args.handled = true;
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let d = self.date;
        let to = match key {
            VirtualKey::LEFT => d.add_days(-1),
            VirtualKey::RIGHT => d.add_days(1),
            VirtualKey::UP => d.add_days(-7),
            VirtualKey::DOWN => d.add_days(7),
            VirtualKey::PRIOR if args.shift.contains(ShiftKey::Ctrl) => d.add_months(-12),
            VirtualKey::NEXT if args.shift.contains(ShiftKey::Ctrl) => d.add_months(12),
            VirtualKey::PRIOR => d.add_months(-1),
            VirtualKey::NEXT => d.add_months(1),
            VirtualKey::HOME => Date { day: 1, ..d },
            VirtualKey::END => Date {
                day: datetime::days_in_month(d.year, d.month),
                ..d
            },
            VirtualKey::RETURN => {
                self.picked = true;
                crate::fire!(self.on_day_dbl_click, app, self, &mut ());
                args.key = None;
                return;
            }
            _ => return,
        };
        self.pick(app, to);
        args.key = None;
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let cell_size = c.character_cell();
        let cell = cell_size.is_some();
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let r = Rect::bounds(0, 0, w, h);
        c.fill_rect(r, info.color);
        let (head, names, cw, ch, left) = self.layout(cell_size);
        let font = &info.font;
        let bold = font.clone().with_style(FontStyle::Bold);
        // The header: ‹ Month Year ›.
        #[cfg(not(feature = "i18n"))]
        let title = format!(
            "{} {}",
            MONTH_NAMES[self.shown.month as usize - 1],
            self.shown.year
        );
        #[cfg(feature = "i18n")]
        let title = format!(
            "{} {}",
            crate::i18n::format_settings().month_name(self.shown.month, false),
            self.shown.year
        );
        let hr = Rect::bounds(0, 0, w, head);
        let material = crate::visuals::ml::on() && !cell;
        if material {
            use crate::visuals::ml;
            c.text_rect(
                hr,
                &title,
                &ml::font(16.0, true),
                Color::WINDOW_TEXT,
                Alignment::Center,
                TextLayout::Center,
            );
            ml::chevron_h(c, 24, head / 2, 10, true, 2, ml::on_variant());
            ml::chevron_h(c, w - 24, head / 2, 10, false, 2, ml::on_variant());
        } else if !cell {
            c.fill_rect(
                hr,
                crate::graphics::themed_color(
                    Color::Rgb(240, 243, 248),
                    Color::WINDOW,
                    Color::WINDOW_TEXT,
                    0.07,
                ),
            );
        }
        if !material {
            c.text_rect(
                hr,
                &title,
                &bold,
                Color::WINDOW_TEXT,
                Alignment::Center,
                TextLayout::Center,
            );
        }
        if !material {
            c.text_rect(
                Rect::new(4, 0, w / 4, head),
                "<",
                &bold,
                crate::graphics::themed_color(
                    Color::Rgb(0, 102, 204),
                    Color::System(SystemColor::HotLight),
                    Color::WINDOW_TEXT,
                    0.0,
                ),
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            c.text_rect(
                Rect::new(w * 3 / 4, 0, w - 4, head),
                ">",
                &bold,
                crate::graphics::themed_color(
                    Color::Rgb(0, 102, 204),
                    Color::System(SystemColor::HotLight),
                    Color::WINDOW_TEXT,
                    0.0,
                ),
                Alignment::RightJustify,
                TextLayout::Center,
            );
        }
        let wk_font = crate::visuals::ml::font(12.0, true);
        // The weekday names.
        let order: Vec<usize> = match self.first_day {
            FirstDayOfWeek::Monday => vec![1, 2, 3, 4, 5, 6, 0],
            FirstDayOfWeek::Sunday => vec![0, 1, 2, 3, 4, 5, 6],
        };
        for (i, d) in order.iter().enumerate() {
            let cr = Rect::bounds(left + i as i32 * cw, head, cw, names);
            #[cfg(not(feature = "i18n"))]
            let n = if cell {
                &DAY_NAMES[*d][..1]
            } else {
                &DAY_NAMES[*d][..2]
            };
            #[cfg(feature = "i18n")]
            let n: &str = &{
                let fs = crate::i18n::format_settings();
                let name = fs.day_name(*d as u32, true);
                // Two letters (one in a text cell), whole characters.
                name.chars()
                    .take(if cell { 1 } else { 2 })
                    .collect::<String>()
            };
            c.text_rect(
                cr,
                n,
                if material { &wk_font } else { font },
                Color::GRAY_TEXT,
                Alignment::Center,
                TextLayout::Center,
            );
        }
        // The days.
        let start = self.grid_start();
        let today = Date::today();
        for row in 0..6 {
            let y = head + names + row * ch;
            if self.show_week_numbers {
                let wk = start.add_days(row as i64 * 7 + 3).iso_week();
                c.text_rect(
                    Rect::bounds(0, y, cw, ch),
                    &wk.to_string(),
                    font,
                    Color::GRAY_TEXT,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
            for col in 0..7 {
                let d = start.add_days((row * 7 + col) as i64);
                let cr = Rect::bounds(left + col * cw, y, cw, ch);
                let other = d.month != self.shown.month;
                let out =
                    self.min_date.is_some_and(|m| d < m) || self.max_date.is_some_and(|m| d > m);
                let mut fg = if other || out || !info.enabled {
                    Color::GRAY_TEXT
                } else {
                    Color::WINDOW_TEXT
                };
                if material {
                    // Material date picker: a round primary fill for the picked day, a primary ring for today.
                    use crate::visuals::ml;
                    let dia = (cr.width().min(cr.height()) - 4).min(40);
                    let circle = Rect::bounds(
                        cr.left + (cr.width() - dia) / 2,
                        cr.top + (cr.height() - dia) / 2,
                        dia,
                        dia,
                    );
                    if d == self.date {
                        ml::fill_circle(
                            c,
                            circle,
                            if info.enabled {
                                ml::primary()
                            } else {
                                ml::disabled(ml::on_surface(), info.color)
                            },
                        );
                        fg = ml::on_primary();
                    } else if self.show_today && d == today {
                        ml::ring_circle(c, circle, 1, ml::primary());
                        fg = ml::primary();
                    }
                    c.text_rect(
                        cr,
                        &d.day.to_string(),
                        font,
                        fg,
                        Alignment::Center,
                        TextLayout::Center,
                    );
                    continue;
                }
                if d == self.date {
                    c.fill_rect(
                        cr.inflate(-1, 0),
                        if info.focused || cell {
                            Color::HIGHLIGHT
                        } else {
                            crate::comctrls::down_fill()
                        },
                    );
                    if info.focused || cell {
                        fg = Color::HIGHLIGHT_TEXT;
                    }
                }
                if self.show_today && d == today && !cell {
                    c.frame_rect(
                        cr.inflate(-1, 0),
                        crate::graphics::themed_color(
                            Color::Rgb(0, 102, 204),
                            Color::System(SystemColor::HotLight),
                            Color::WINDOW_TEXT,
                            0.0,
                        ),
                    );
                }
                c.text_rect(
                    cr,
                    &d.day.to_string(),
                    if d == today { &bold } else { font },
                    fg,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
        }
        if self.show_today {
            let fr = Rect::new(0, h - Self::foot(cell_size, material), w, h);
            #[cfg(not(feature = "i18n"))]
            let today_text = format!("Today: {}", shown_date(today));
            #[cfg(feature = "i18n")]
            let today_text = format!("{}: {}", crate::bstr!("Today"), shown_date(today));
            c.text_rect(
                fr,
                &today_text,
                font,
                Color::WINDOW_TEXT,
                Alignment::Center,
                TextLayout::Center,
            );
        }
        if material {
            crate::visuals::ml::ring_rr(c, r, 12, 1, crate::visuals::ml::outline_variant());
        } else if !cell {
            c.frame_rect(
                r,
                crate::graphics::themed_color(
                    Color::Rgb(200, 200, 200),
                    Color::WINDOW,
                    Color::WINDOW_TEXT,
                    0.25,
                ),
            );
        }
    }
}

crate::published! {
    impl MonthCalendar {
        @base ctl;
        Date: Str { get(s) date_text(s.date); set(s, v) if let Some(d) = parse_date(&v) { s.set_date(d) }; }
        MinDate: Str { get(s) s.min_date.map(date_text).unwrap_or_default(); set(s, v) s.set_min_date(parse_date(&v)); }
        MaxDate: Str { get(s) s.max_date.map(date_text).unwrap_or_default(); set(s, v) s.set_max_date(parse_date(&v)); }
        FirstDayOfWeek: Ident (first_day, set_first_day);
        ShowToday: Bool (show_today, set_show_today);
        ShowWeekNumbers: Bool (show_week_numbers, set_show_week_numbers);
        OnChange: Event (on_change);
        OnDayDblClick: Event (on_day_dbl_click);
    }
}

// ---------------------------------------------------------------------------
// DateTimePicker
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `Kind`: what the picker edits.
    #[derive(Default)]
    pub enum DateTimeKind {
        #[default]
        Date => "dtkDate",
        Time => "dtkTime",
        DateTime => "dtkDateTime",
    }
}

crate::ccl_enum! {
    /// `DateFormat`: the short or the long form of the date.
    #[derive(Default)]
    pub enum DateFormatKind {
        #[default]
        Short => "dfShort",
        Long => "dfLong",
    }
}

/// An editable part of the picker's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Year,
    Month,
    Day,
    Hour,
    Minute,
    Second,
    AmPm,
    /// Shown, not edited (separators, the day's name).
    Fixed,
}

/// The Material date picker of the Skia widgetset on a touch host: `Some(choice)` (`None` inside: canceled) when
/// it took over, `None` when the classic drop-down calendar is to be used (a pointer host, another widgetset).
pub(crate) fn touch_date_pick(
    app: &mut App,
    start: Date,
    min: Option<Date>,
    max: Option<Date>,
) -> Option<Option<Date>> {
    #[cfg(feature = "skia")]
    let picked = {
        if !crate::visuals::ml::on() || !crate::visuals::ml::touch() {
            return None;
        }
        let t = |d: Date| (d.year, d.month, d.day);
        let picked = crate::widgetsets::skia::date_picker(app, t(start), min.map(t), max.map(t));
        Some(picked.and_then(|(y, m, d)| Date::new(y, m, d)))
    };
    #[cfg(not(feature = "skia"))]
    let picked = {
        let _ = (app, start, min, max);
        None
    };
    picked
}

/// `DateTimePicker`: a date (or time) in an edit box, field by field,
/// with a calendar to drop down.
#[derive(Debug)]
pub struct DateTimePicker {
    pub(crate) ctl: ControlBase,
    value: DateTime,
    kind: DateTimeKind,
    date_format: DateFormatKind,
    format: String,
    min_date: Option<Date>,
    max_date: Option<Date>,
    show_checkbox: bool,
    checked: bool,
    /// The field the keys change.
    field: usize,
    /// Digits typed into the field so far.
    typed: String,
    /// The calendar shown under the picker, while dropped down.
    dropped: Option<ComponentId>,
    /// `OnChange`: the date or time changed.
    pub on_change: Event<()>,
    /// `OnDropDown` / `OnCloseUp`: the calendar opens / closes.
    pub on_drop_down: Event<()>,
    pub on_close_up: Event<()>,
}

impl Default for DateTimePicker {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(130, 23);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        let now = DateTime::now();
        DateTimePicker {
            ctl,
            value: DateTime::new(
                now.date,
                Time {
                    millisecond: 0,
                    ..now.time
                },
            ),
            kind: DateTimeKind::Date,
            date_format: DateFormatKind::Short,
            format: String::new(),
            min_date: None,
            max_date: None,
            show_checkbox: false,
            checked: true,
            field: 0,
            typed: String::new(),
            dropped: None,
            on_change: Event::new(),
            on_drop_down: Event::new(),
            on_close_up: Event::new(),
        }
    }
}

const DROP: i32 = 18;

/// The width of the drop-down button: 40 dp in the Material look.
fn drop_w() -> i32 {
    if crate::visuals::ml::on() { 40 } else { DROP }
}
const CHECK: i32 = 18;

impl DateTimePicker {
    crate::property! {
        /// `ShowCheckBox`: a box in front: unchecked, the value is "none".
        show_checkbox, set_show_checkbox: bool => Dirty::PAINT;
        /// `Checked`: with `ShowCheckBox`, whether there is a value.
        checked, set_checked: bool => Dirty::PAINT;
    }
    pub fn date(&self) -> Date {
        self.value.date
    }
    pub fn set_date(&mut self, d: Date) {
        let d = self.min_date.map_or(d, |m| d.max(m));
        self.value.date = self.max_date.map_or(d, |m| d.min(m));
        self.ctl.invalidate();
    }
    pub fn time(&self) -> Time {
        self.value.time
    }
    pub fn set_time(&mut self, t: Time) {
        self.value.time = t;
        self.ctl.invalidate();
    }
    /// `DateTime`.
    pub fn date_time(&self) -> DateTime {
        self.value
    }
    pub fn set_date_time(&mut self, v: DateTime) {
        self.set_date(v.date);
        self.set_time(v.time);
    }
    pub fn kind(&self) -> DateTimeKind {
        self.kind
    }
    pub fn set_kind(&mut self, k: DateTimeKind) {
        self.kind = k;
        self.field = 0;
        self.ctl.invalidate();
    }
    pub fn date_format(&self) -> DateFormatKind {
        self.date_format
    }
    pub fn set_date_format(&mut self, f: DateFormatKind) {
        self.date_format = f;
        self.ctl.invalidate();
    }
    /// `Format`: a `FormatDateTime` pattern (empty: by `Kind` and
    /// `DateFormat`).
    pub fn format(&self) -> &str {
        &self.format
    }
    pub fn set_format(&mut self, f: impl Into<String>) {
        self.format = f.into();
        self.field = 0;
        self.ctl.invalidate();
    }
    pub fn set_min_date(&mut self, d: Option<Date>) {
        self.min_date = d;
        let v = self.value.date;
        self.set_date(v);
    }
    pub fn set_max_date(&mut self, d: Option<Date>) {
        self.max_date = d;
        let v = self.value.date;
        self.set_date(v);
    }
    /// The pattern used now.
    fn pattern(&self) -> String {
        if !self.format.is_empty() {
            return self.format.clone();
        }
        let date = match self.date_format {
            DateFormatKind::Short => "yyyy-mm-dd",
            DateFormatKind::Long => "dddd, d mmmm yyyy",
        };
        match self.kind {
            DateTimeKind::Date => date.into(),
            DateTimeKind::Time => "hh:nn:ss".into(),
            DateTimeKind::DateTime => format!("{date} hh:nn"),
        }
    }
    /// The text as fields.
    fn fields(&self) -> Vec<(Field, String)> {
        let pattern = self.pattern();
        let has_ampm = {
            let l = pattern.to_ascii_lowercase();
            l.contains("am/pm") || l.contains("ampm")
        };
        let pat: Vec<char> = pattern.chars().collect();
        let mut out: Vec<(Field, String)> = Vec::new();
        let mut i = 0;
        let mut after_hour = false;
        while i < pat.len() {
            let c = pat[i].to_ascii_lowercase();
            if pat[i] == '\'' || pat[i] == '"' {
                let q = pat[i];
                let end = pat[i + 1..]
                    .iter()
                    .position(|x| *x == q)
                    .map_or(pat.len(), |p| i + 1 + p);
                out.push((Field::Fixed, pat[i + 1..end].iter().collect()));
                i = end + 1;
                continue;
            }
            let at = |w: &str| {
                pat[i..]
                    .iter()
                    .zip(w.chars())
                    .filter(|(a, b)| a.eq_ignore_ascii_case(b))
                    .count()
                    == w.len()
            };
            if at("ampm") || at("am/pm") {
                let n = if at("ampm") { 4 } else { 5 };
                let tok: String = pat[i..i + n].iter().collect();
                out.push((Field::AmPm, datetime::format(&tok, self.value)));
                i += n;
                continue;
            }
            let n = pat[i..]
                .iter()
                .take_while(|x| x.to_ascii_lowercase() == c)
                .count();
            let tok: String = pat[i..i + n].iter().collect();
            let field = match c {
                'y' => Field::Year,
                'm' if after_hour && n <= 2 => Field::Minute,
                'm' => Field::Month,
                'd' if n <= 2 => Field::Day,
                'h' => Field::Hour,
                'n' => Field::Minute,
                's' => Field::Second,
                _ => Field::Fixed,
            };
            if c.is_ascii_alphabetic() {
                after_hour = c == 'h';
            }
            let text = if field == Field::Minute && c == 'm' {
                datetime::format(&"n".repeat(n), self.value)
            } else if field == Field::Hour && has_ampm {
                // The token alone has no am/pm, so it would format 24-hour.
                let h = (self.value.time.hour + 11) % 12 + 1;
                if n >= 2 {
                    format!("{h:02}")
                } else {
                    h.to_string()
                }
            } else {
                datetime::format(&tok, self.value)
            };
            match out.last_mut() {
                Some((Field::Fixed, s)) if field == Field::Fixed => s.push_str(&text),
                _ => out.push((field, text)),
            }
            i += n;
        }
        // A number being typed shows as typed.
        if !self.typed.is_empty() {
            let count = out.iter().filter(|(f, _)| *f != Field::Fixed).count();
            let at = self.field.min(count.saturating_sub(1));
            if let Some((_, t)) = out.iter_mut().filter(|(f, _)| *f != Field::Fixed).nth(at) {
                *t = self.typed.clone();
            }
        }
        out
    }
    fn editable(&self) -> Vec<usize> {
        self.fields()
            .iter()
            .enumerate()
            .filter(|(_, (f, _))| *f != Field::Fixed)
            .map(|(i, _)| i)
            .collect()
    }
    /// The text shown.
    pub fn text(&self) -> String {
        self.fields().into_iter().map(|(_, s)| s).collect()
    }
    fn current(&self) -> Option<Field> {
        let e = self.editable();
        e.get(self.field.min(e.len().saturating_sub(1)))
            .and_then(|i| self.fields().get(*i).map(|f| f.0))
    }
    /// Steps the current field by `n`.
    fn step(&mut self, app: &mut App, n: i64) {
        let Some(f) = self.current() else { return };
        let mut v = self.value;
        match f {
            Field::Year => {
                v.date = Date::new(
                    v.date.year + n as i32,
                    v.date.month,
                    v.date.day.min(datetime::days_in_month(
                        v.date.year + n as i32,
                        v.date.month,
                    )),
                )
                .unwrap_or(v.date)
            }
            Field::Month => v.date = v.date.add_months(n as i32),
            Field::Day => {
                let dim = datetime::days_in_month(v.date.year, v.date.month) as i64;
                v.date.day = ((v.date.day as i64 - 1 + n).rem_euclid(dim) + 1) as u32;
            }
            Field::Hour => v.time.hour = (v.time.hour as i64 + n).rem_euclid(24) as u32,
            Field::Minute => v.time.minute = (v.time.minute as i64 + n).rem_euclid(60) as u32,
            Field::Second => v.time.second = (v.time.second as i64 + n).rem_euclid(60) as u32,
            Field::AmPm => v.time.hour = (v.time.hour + 12) % 24,
            Field::Fixed => {}
        }
        self.change(app, v);
    }
    fn change(&mut self, app: &mut App, v: DateTime) {
        let old = self.value;
        self.set_date_time(v);
        if self.value != old {
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    /// Whether the pattern shows the hour as 1-12 (with am/pm).
    fn twelve_hour(&self) -> bool {
        let l = self.pattern().to_ascii_lowercase();
        l.contains("am/pm") || l.contains("ampm")
    }
    /// The number `n` (`len` digits typed) put into field `f`.
    fn apply_number(&mut self, app: &mut App, f: Field, n: u32, len: usize) {
        let mut v = self.value;
        match f {
            Field::Year if len == 4 => {
                v.date = Date::new(
                    n as i32,
                    v.date.month,
                    v.date
                        .day
                        .min(datetime::days_in_month(n as i32, v.date.month)),
                )
                .unwrap_or(v.date)
            }
            Field::Month if (1..=12).contains(&n) => {
                v.date = Date::new(
                    v.date.year,
                    n,
                    v.date.day.min(datetime::days_in_month(v.date.year, n)),
                )
                .unwrap_or(v.date)
            }
            Field::Day if n >= 1 && n <= datetime::days_in_month(v.date.year, v.date.month) => {
                v.date.day = n
            }
            // 12-hour: the typed 1-12 keeps the am/pm already shown.
            Field::Hour if self.twelve_hour() => {
                if (1..=12).contains(&n) {
                    let pm = v.time.hour >= 12;
                    v.time.hour = n % 12 + if pm { 12 } else { 0 };
                }
            }
            Field::Hour if n < 24 => v.time.hour = n,
            Field::Minute if n < 60 => v.time.minute = n,
            Field::Second if n < 60 => v.time.second = n,
            _ => {}
        }
        self.change(app, v);
    }
    /// Applies a number typed so far and not yet complete (leaving the
    /// field), and forgets it.
    fn flush_typed(&mut self, app: &mut App) {
        if self.typed.is_empty() {
            return;
        }
        let typed = std::mem::take(&mut self.typed);
        if let Some(f) = self.current() {
            self.apply_number(app, f, typed.parse().unwrap_or(0), typed.len());
        }
        self.ctl.invalidate();
    }
    /// A digit typed into the current field.  The value changes when the
    /// entry is complete (all its digits, or no further digit could make
    /// it valid), so `MinDate`/`MaxDate` never see a half-typed number and
    /// `OnChange` fires once.
    fn digit(&mut self, app: &mut App, ch: char) {
        let Some(f) = self.current() else { return };
        self.typed.push(ch);
        let n: u32 = self.typed.parse().unwrap_or(0);
        let width = if f == Field::Year { 4 } else { 2 };
        let max = match f {
            Field::Month => 12,
            Field::Day => datetime::days_in_month(self.value.date.year, self.value.date.month),
            Field::Hour if self.twelve_hour() => 12,
            Field::Hour => 23,
            Field::Minute | Field::Second => 59,
            _ => u32::MAX,
        };
        let complete = self.typed.len() >= width || n.saturating_mul(10) > max;
        if complete {
            let len = self.typed.len();
            self.typed.clear();
            self.apply_number(app, f, n, len);
            self.field = (self.field + 1).min(self.editable().len().saturating_sub(1));
        }
        self.ctl.invalidate();
    }
    fn has_drop(&self) -> bool {
        self.kind != DateTimeKind::Time
    }
    /// Where the text starts (after the check box).
    fn text_left(&self) -> i32 {
        if self.show_checkbox { CHECK + 4 } else { 4 }
    }
    /// Opens (or closes) the calendar under the picker.
    pub fn drop_down(&mut self, app: &mut App) {
        if let Some(cal) = self.dropped.take() {
            app.destroy(cal);
            crate::fire!(self.on_close_up, app, self, &mut ());
            return;
        }
        let me = self.ctl.base.id();
        if let Some(picked) = touch_date_pick(app, self.value.date, self.min_date, self.max_date) {
            if let Some(d) = picked {
                self.set_date(d);
                crate::fire!(self.on_change, app, self, &mut ());
            }
            return;
        }
        let Some(form) = self.ctl.parent().and_then(|p| app.parent_form(p)) else {
            return;
        };
        // The picker's place in the form's client area.
        let mut p = Point::new(self.ctl.bounds().left, self.ctl.bounds().bottom);
        let mut parent = self.ctl.parent();
        while let Some(pid) = parent.filter(|p| *p != form) {
            let Some(pc) = app.control(pid) else { break };
            let o = pc.client_origin();
            p = Point::new(p.x + pc.ctl().left() + o.x, p.y + pc.ctl().top() + o.y);
            parent = pc.ctl().parent();
        }
        let cal = app.create::<MonthCalendar>(Some(form));
        {
            let c = &mut app[cal];
            c.ctl.set_bounds(p.x, p.y + 1, 224, 168);
            c.min_date = self.min_date;
            c.max_date = self.max_date;
            c.set_date(self.value.date);
        }
        app.set_parent(cal.id(), Some(form));
        let picker = me;
        app[cal].on_change.set(move |app, sender, _| {
            let Some(d) = sender
                .as_any()
                .downcast_ref::<MonthCalendar>()
                .map(|c| c.date)
            else {
                return;
            };
            if let Some(p) = app.get_mut::<DateTimePicker>(picker) {
                p.set_date(d);
            }
        });
        let done = move |app: &mut App, cal_id: ComponentId| {
            app.defer_until_back(cal_id, move |app| {
                let fire = app.get_mut::<DateTimePicker>(picker).map(|p| {
                    p.dropped = None;
                    p.ctl.invalidate();
                });
                app.destroy(cal_id);
                if fire.is_some() {
                    app.with_taken_as::<DateTimePicker, _>(picker, |app, p| {
                        crate::fire!(p.on_change, app, p, &mut ());
                        crate::fire!(p.on_close_up, app, p, &mut ());
                    });
                    app.set_focus(picker);
                }
            });
        };
        app[cal].ctl.on_mouse_up.set(move |app, sender, _| {
            if sender
                .as_any()
                .downcast_ref::<MonthCalendar>()
                .is_some_and(|c| c.picked)
            {
                done(app, sender.base().id());
            }
        });
        app[cal]
            .on_day_dbl_click
            .set(move |app, sender, _| done(app, sender.base().id()));
        app[cal].ctl.on_key_down.set(move |app, sender, a| {
            if a.key == Some(VirtualKey::ESCAPE) {
                a.key = None;
                let id = sender.base().id();
                app.defer_until_back(id, move |app| {
                    if let Some(p) = app.get_mut::<DateTimePicker>(picker) {
                        p.dropped = None;
                    }
                    app.destroy(id);
                    app.set_focus(picker);
                });
            }
        });
        app[cal].ctl.on_exit.set(move |app, sender, _| {
            let id = sender.base().id();
            app.defer_until_back(id, move |app| {
                if app
                    .get::<DateTimePicker>(picker)
                    .is_some_and(|p| p.dropped == Some(id))
                {
                    if let Some(p) = app.get_mut::<DateTimePicker>(picker) {
                        p.dropped = None;
                    }
                    app.destroy(id);
                }
            });
        });
        self.dropped = Some(cal.id());
        crate::fire!(self.on_drop_down, app, self, &mut ());
        app.set_focus(cal.id());
    }
}

crate::impl_component!(DateTimePicker, class = "DateTimePicker", control = ctl);
impl Component for DateTimePicker {}

impl Control for DateTimePicker {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::HOME
                | VirtualKey::END
        )
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        Some(Size::new(
            self.ctl.width(),
            m.text_height(&self.ctl.font) + 8,
        ))
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let n = self.editable().len();
        self.flush_typed(app);
        match key {
            VirtualKey::LEFT => self.field = self.field.saturating_sub(1),
            VirtualKey::RIGHT => self.field = (self.field + 1).min(n.saturating_sub(1)),
            VirtualKey::HOME => self.field = 0,
            VirtualKey::END => self.field = n.saturating_sub(1),
            VirtualKey::UP => self.step(app, 1),
            VirtualKey::DOWN if args.shift.contains(ShiftKey::Alt) && self.has_drop() => {
                self.drop_down(app)
            }
            VirtualKey::DOWN => self.step(app, -1),
            VirtualKey(0x73) if self.has_drop() => self.drop_down(app), // F4
            VirtualKey::SPACE if self.show_checkbox => {
                self.checked = !self.checked;
                crate::fire!(self.on_change, app, self, &mut ());
            }
            _ => return,
        }
        self.ctl.invalidate();
        args.key = None;
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if ch.is_ascii_digit() {
            self.digit(app, ch);
            args.ch = None;
        } else if self.current() == Some(Field::AmPm)
            && matches!(ch.to_ascii_lowercase(), 'a' | 'p')
        {
            let want_pm = ch.eq_ignore_ascii_case(&'p');
            if (self.value.time.hour >= 12) != want_pm {
                self.step(app, 1);
            }
            args.ch = None;
        } else if !ch.is_control() {
            // A separator moves to the next field.
            self.flush_typed(app);
            self.field = (self.field + 1).min(self.editable().len().saturating_sub(1));
            self.ctl.invalidate();
            args.ch = None;
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        app.set_focus(self.ctl.base.id());
        self.flush_typed(app);
        let w = self.ctl.width();
        if self.has_drop() && args.x >= w - drop_w() {
            self.drop_down(app);
            return;
        }
        if self.show_checkbox && args.x < CHECK + 2 {
            self.checked = !self.checked;
            self.ctl.invalidate();
            crate::fire!(self.on_change, app, self, &mut ());
            return;
        }
        // The field under the mouse.
        let font = self.ctl.font.clone();
        let m = app.metrics();
        let mut x = self.text_left();
        let fields = self.fields();
        let editable = self.editable();
        for (i, (_, text)) in fields.iter().enumerate() {
            let w = m.text_width(text, &font);
            if args.x < x + w {
                if let Some(e) = editable.iter().position(|j| *j >= i) {
                    self.field = e;
                }
                break;
            }
            x += w;
        }
        self.typed.clear();
        self.ctl.invalidate();
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled && self.ctl.focused {
            self.step(app, if args.delta > 0 { 1 } else { -1 });
            args.handled = true;
        }
    }
    fn do_exit(&mut self, app: &mut App) {
        self.flush_typed(app);
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
        self.ctl.invalidate();
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let cell = c.character_cell().is_some();
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let area = crate::maskedit::paint_edit_box(c, w, h, info);
        let enabled = info.enabled && (!self.show_checkbox || self.checked);
        let fg = if enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        if self.show_checkbox {
            let b = Rect::bounds(
                if crate::visuals::ml::on() { 12 } else { 3 },
                (h - 13) / 2,
                13,
                13,
            );
            if cell {
                c.text_out(
                    Point::new(0, area.top),
                    if self.checked { "[x]" } else { "[ ]" },
                    &info.font,
                    Color::WINDOW_TEXT,
                );
            } else if crate::visuals::ml::on() {
                crate::graphics::paint_check_box(c, b, u8::from(self.checked), info.enabled);
            } else {
                c.fill_rect(b, Color::WINDOW);
                c.frame_rect(
                    b,
                    crate::graphics::themed_color(
                        Color::Rgb(51, 51, 51),
                        Color::WINDOW,
                        Color::WINDOW_TEXT,
                        0.6,
                    ),
                );
                if self.checked {
                    c.line(
                        Point::new(b.left + 3, b.top + 6),
                        Point::new(b.left + 5, b.top + 9),
                        Color::WINDOW_TEXT,
                        PenStyle::Solid,
                    );
                    c.line(
                        Point::new(b.left + 5, b.top + 9),
                        Point::new(b.left + 10, b.top + 3),
                        Color::WINDOW_TEXT,
                        PenStyle::Solid,
                    );
                }
            }
        }
        let th = c.text_height(&info.font);
        let y = area.top + (area.height() - th) / 2;
        let mut x = self.text_left();
        let editable = self.editable();
        let current = editable
            .get(self.field.min(editable.len().saturating_sub(1)))
            .copied();
        for (i, (_, text)) in self.fields().iter().enumerate() {
            let tw = c.text_width(text, &info.font);
            if info.focused && Some(i) == current {
                c.fill_rect(Rect::new(x, y, x + tw, y + th), Color::HIGHLIGHT);
                c.text_out(Point::new(x, y), text, &info.font, Color::HIGHLIGHT_TEXT);
            } else {
                c.text_out(Point::new(x, y), text, &info.font, fg);
            }
            x += tw;
        }
        if self.has_drop() {
            let b = Rect::new(w - drop_w(), 1, w - 1, h - 1);
            if cell {
                c.text_out(
                    Point::new(w - c.character_cell().map_or(1, |cc| cc.cx), area.top),
                    "▾",
                    &info.font,
                    Color::WINDOW_TEXT,
                );
            } else if crate::visuals::ml::on() {
                crate::visuals::ml::chevron(
                    c,
                    b.left + b.width() / 2,
                    b.top + b.height() / 2,
                    10,
                    self.dropped.is_some(),
                    2,
                    if enabled {
                        crate::visuals::ml::on_variant()
                    } else {
                        crate::visuals::ml::disabled(crate::visuals::ml::on_surface(), info.color)
                    },
                );
            } else {
                c.fill_rect(b, Color::BTN_FACE);
                let (cx, cy) = (b.left + b.width() / 2, b.top + b.height() / 2);
                for k in 0..4 {
                    c.line(
                        Point::new(cx - 3 + k, cy - 1 + k),
                        Point::new(cx + 4 - k, cy - 1 + k),
                        Color::BTN_TEXT,
                        PenStyle::Solid,
                    );
                }
            }
        }
    }
}

crate::published! {
    impl DateTimePicker {
        @base ctl;
        Date: Str { get(s) date_text(s.value.date); set(s, v) if let Some(d) = parse_date(&v) { s.set_date(d) }; }
        Time: Str { get(s) format!("{:02}:{:02}:{:02}", s.value.time.hour, s.value.time.minute, s.value.time.second); set(s, v) if let Some(t) = datetime::parse(&v, false) { s.set_time(t.time) }; }
        Kind: Ident { get(s) s.kind; set(s, v) s.set_kind(v); }
        DateFormat: Ident { get(s) s.date_format; set(s, v) s.set_date_format(v); }
        Format: Str { get(s) s.format.clone(); set(s, v) s.set_format(v); }
        MinDate: Str { get(s) s.min_date.map(date_text).unwrap_or_default(); set(s, v) s.set_min_date(parse_date(&v)); }
        MaxDate: Str { get(s) s.max_date.map(date_text).unwrap_or_default(); set(s, v) s.set_max_date(parse_date(&v)); }
        ShowCheckBox: Bool (show_checkbox, set_show_checkbox);
        Checked: Bool (checked, set_checked);
        OnChange: Event (on_change);
        OnDropDown: Event (on_drop_down);
        OnCloseUp: Event (on_close_up);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calendar_picks_days_and_months() {
        let mut app = App::headless();
        let cal = app.create::<MonthCalendar>(None);
        app[cal].set_date(Date::new(2026, 10, 21).unwrap());
        let start = app[cal].grid_start();
        assert_eq!(
            start,
            Date::new(2026, 9, 28).unwrap(),
            "the grid starts on the Monday before the 1st"
        );
        app.with_taken_as::<MonthCalendar, _>(cal, |app, c| {
            c.key_down(
                app,
                &mut KeyArgs {
                    key: Some(VirtualKey::NEXT),
                    shift: ShiftState::empty(),
                },
            )
        });
        assert_eq!(app[cal].date(), Date::new(2026, 11, 21).unwrap());
        assert_eq!(app[cal].shown_month(), (2026, 11));
        app[cal].set_max_date(Date::new(2026, 11, 25));
        app.with_taken_as::<MonthCalendar, _>(cal, |app, c| {
            c.key_down(
                app,
                &mut KeyArgs {
                    key: Some(VirtualKey::DOWN),
                    shift: ShiftState::empty(),
                },
            )
        });
        assert_eq!(
            app[cal].date(),
            Date::new(2026, 11, 25).unwrap(),
            "not past MaxDate"
        );
    }

    #[test]
    fn the_picker_edits_field_by_field() {
        let mut app = App::headless();
        let p = app.create::<DateTimePicker>(None);
        app[p].set_date(Date::new(2026, 1, 31).unwrap());
        assert_eq!(app[p].text(), "2026-01-31");
        let key = |app: &mut App, k: VirtualKey| {
            app.with_taken_as::<DateTimePicker, _>(p, |app, d| {
                d.key_down(
                    app,
                    &mut KeyArgs {
                        key: Some(k),
                        shift: ShiftState::empty(),
                    },
                )
            })
        };
        key(&mut app, VirtualKey::RIGHT);
        key(&mut app, VirtualKey::UP);
        assert_eq!(
            app[p].text(),
            "2026-02-28",
            "a month on, the day kept in the month"
        );
        key(&mut app, VirtualKey::RIGHT);
        for ch in "15".chars() {
            app.with_taken_as::<DateTimePicker, _>(p, |app, d| {
                d.key_press(app, &mut KeyPressArgs { ch: Some(ch) })
            });
        }
        assert_eq!(app[p].text(), "2026-02-15", "typed into the day field");
        app[p].set_kind(DateTimeKind::Time);
        app[p].set_time(Time::new(9, 5, 0).unwrap());
        assert_eq!(app[p].text(), "09:05:00");
        app[p].set_format("h:mm ampm");
        assert_eq!(app[p].text(), "9:05 AM");
        // CTRLS-13: 12-hour entry keeps PM; MinDate does not eat the day.
        app[p].set_kind(DateTimeKind::Time);
        app[p].set_format("hh:nn ampm");
        app[p].set_time(Time::new(14, 5, 0).unwrap());
        app[p].field = 0;
        for ch in "03".chars() {
            app.with_taken_as::<DateTimePicker, _>(p, |app, d| {
                d.key_press(app, &mut KeyPressArgs { ch: Some(ch) })
            });
        }
        assert_eq!(app[p].value.time.hour, 15, "03 in a 12-hour field at PM");
        app[p].set_kind(DateTimeKind::Date);
        app[p].set_format("yyyy-mm-dd");
        app[p].set_date_time(DateTime::new(
            Date::new(2026, 6, 15).unwrap(),
            Time::default(),
        ));
        app[p].set_min_date(Some(Date::new(2026, 6, 1).unwrap()));
        app[p].field = 1;
        for ch in "12".chars() {
            app.with_taken_as::<DateTimePicker, _>(p, |app, d| {
                d.key_press(app, &mut KeyPressArgs { ch: Some(ch) })
            });
        }
        assert_eq!(app[p].text(), "2026-12-15", "a typed month keeps the day");
    }
}
