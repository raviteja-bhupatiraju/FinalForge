//! `DateEdit` and `TimeEdit` (Lazarus `editbtn.pas`, JVCL `TJvDateEdit` /
//! `TJvTimeEdit`) and `CalendarDialog`: drawn edits ([`EditBox`]) whose
//! button drops a `MonthCalendar` down (a date) or steps the field under
//! the caret (a time).  An empty edit is the null date / time.

use crate::app::App;
use crate::calendar::MonthCalendar;
use crate::component::{Component, ComponentBase, ComponentId};
use crate::controls::{Control, ControlBase, EditCommand, PaintInfo};
use crate::datetime::{self, Date, DateTime, Time};
use crate::event::Event;
use crate::graphics::{Canvas, TextMetrics};
use crate::lineedit::{BoxGlyph, EditBox, LineChange};
use crate::messages::*;
use crate::types::*;

/// `OnAcceptDate`: the date picked in the drop-down; clear `accept` to
/// keep the old one, or change `date`.
#[derive(Clone, Debug, PartialEq)]
pub struct AcceptDateArgs {
    pub date: Date,
    pub accept: bool,
}

/// `OnAcceptTime`.
#[derive(Clone, Debug, PartialEq)]
pub struct AcceptTimeArgs {
    pub time: Time,
    pub accept: bool,
}

fn date_or_empty(s: &str) -> Option<Date> {
    let s = s.trim();
    if s.is_empty() {
        None
    } else {
        datetime::parse(s, false).map(|d| d.date)
    }
}

/// The shared parts of the drawn edits here: the box, focus, typing.
macro_rules! box_edit_control {
    ($ty:ident) => {
        impl $ty {
            fn typed(&mut self, app: &mut App) {
                self.ctl.invalidate();
                crate::fire!(self.on_change, app, self, &mut ());
            }
            /// `ReadOnly`.
            pub fn read_only(&self) -> bool {
                self.b.ed.read_only
            }
            pub fn set_read_only(&mut self, v: bool) {
                self.b.ed.read_only = v;
            }
            /// `TextHint`: shown while the edit is empty.
            pub fn text_hint(&self) -> &str {
                &self.b.text_hint
            }
            pub fn set_text_hint(&mut self, s: impl Into<String>) {
                self.b.text_hint = s.into();
                self.ctl.invalidate();
            }
            /// `Text`: what the edit shows.
            pub fn text(&self) -> String {
                self.b.ed.text()
            }
            fn box_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
                match self.b.ed.command(app, cmd) {
                    LineChange::Ignored => false,
                    LineChange::Moved => {
                        self.ctl.invalidate();
                        true
                    }
                    LineChange::Changed => {
                        self.typed(app);
                        true
                    }
                }
            }
            fn click_text(&mut self, app: &mut App, args: &MouseArgs) {
                let font = self.ctl.font.clone();
                self.b.click_text(
                    app.metrics(),
                    &font,
                    args.x,
                    args.shift.contains(ShiftKey::Shift),
                );
                self.ctl.invalidate();
            }
        }
    };
}

// ---------------------------------------------------------------------------
// DateEdit
// ---------------------------------------------------------------------------

/// `DateEdit`: a date typed or picked from a drop-down calendar.
#[derive(Debug)]
pub struct DateEdit {
    pub(crate) ctl: ControlBase,
    pub(crate) b: EditBox,
    date: Option<Date>,
    /// The last text `commit` could not read as a date (reported by the validation hook, CTRLS-09).
    bad_text: Option<String>,
    pub(crate) date_format: String,
    min_date: Option<Date>,
    max_date: Option<Date>,
    pub(crate) default_today: bool,
    pub(crate) direct_input: bool,
    dropped: Option<ComponentId>,
    /// `OnAcceptDate`: a date was picked in the drop-down.
    pub on_accept_date: Event<AcceptDateArgs>,
    pub on_change: Event<()>,
    pub on_editing_done: Event<()>,
}

impl Default for DateEdit {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(103, 23);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        DateEdit {
            ctl,
            b: EditBox::new(&[BoxGlyph::Calendar]),
            date: None,
            date_format: String::new(),
            min_date: None,
            max_date: None,
            default_today: false,
            bad_text: None,
            direct_input: true,
            dropped: None,
            on_accept_date: Event::new(),
            on_change: Event::new(),
            on_editing_done: Event::new(),
        }
    }
}

box_edit_control!(DateEdit);

impl DateEdit {
    /// `Date`: `None` is the null date (an empty edit).
    pub fn date(&self) -> Option<Date> {
        self.date
    }
    /// `Date := d` (kept within `MinDate`/`MaxDate`; no `OnChange`).
    pub fn set_date(&mut self, d: Option<Date>) {
        self.date = d.map(|d| self.clamp(d));
        let t = self.format_date();
        self.b.ed.set_text(&t);
        self.ctl.invalidate();
    }
    fn clamp(&self, mut d: Date) -> Date {
        if let Some(m) = self.min_date {
            d = d.max(m);
        }
        if let Some(m) = self.max_date {
            d = d.min(m);
        }
        d
    }
    /// The date as shown (`DateFormat`, or `yyyy-mm-dd`).
    pub fn format_date(&self) -> String {
        match self.date {
            None => String::new(),
            #[cfg(not(feature = "i18n"))]
            Some(d) if self.date_format.is_empty() => d.to_string(),
            // With `i18n`, no `DateFormat` is the locale's short date.
            #[cfg(feature = "i18n")]
            Some(d) if self.date_format.is_empty() => crate::i18n::format_settings().format_date(d),
            Some(d) => datetime::format(&self.date_format, DateTime::new(d, Time::default())),
        }
    }
    /// `DateFormat`: a `FormatDateTime` pattern (`dd/mm/yyyy`).
    pub fn date_format(&self) -> &str {
        &self.date_format
    }
    pub fn set_date_format(&mut self, f: impl Into<String>) {
        self.date_format = f.into();
        self.set_date(self.date);
    }
    /// `MinDate`.
    pub fn min_date(&self) -> Option<Date> {
        self.min_date
    }
    pub fn set_min_date(&mut self, d: Option<Date>) {
        self.min_date = d;
        if !self.ctl.base.is_loading() {
            self.set_date(self.date);
        }
    }
    /// `MaxDate`.
    pub fn max_date(&self) -> Option<Date> {
        self.max_date
    }
    /// `DefaultToday`: an edit loaded without a date shows today's,
    /// and an empty edit drops down on today.
    pub fn default_today(&self) -> bool {
        self.default_today
    }
    /// `DefaultToday := v`. Set after the form is loaded (a Craw program
    /// sets its properties on the live component), an empty edit shows today
    /// at once, as one loaded with the flag does; a date already set wins.
    pub fn set_default_today(&mut self, v: bool) {
        self.default_today = v;
        if v && !self.ctl.base.is_loading()
            && self.date.is_none()
            && !self.ctl.base.is_designing()
            && self.ctl.data_source().is_none()
        {
            self.set_date(Some(Date::today()));
        }
    }
    pub fn set_max_date(&mut self, d: Option<Date>) {
        self.max_date = d;
        if !self.ctl.base.is_loading() {
            self.set_date(self.date);
        }
    }
    crate::property! {
        /// `DirectInput`: the date can be typed, not only picked.
        direct_input, set_direct_input: bool;
    }
    /// Whether the text reads as a date in `DateFormat`'s day order.
    fn parse_text(&self, s: &str) -> Option<Date> {
        if !self.date_format.is_empty()
            && let Some(d) = datetime::parse_with_format(s, &self.date_format)
        {
            return Some(d.date);
        }
        #[cfg(not(feature = "i18n"))]
        let day_first = self
            .date_format
            .trim_start()
            .to_ascii_lowercase()
            .starts_with('d');
        #[cfg(feature = "i18n")]
        let day_first = if self.date_format.is_empty() {
            crate::i18n::format_settings().day_first()
        } else {
            self.date_format
                .trim_start()
                .to_ascii_lowercase()
                .starts_with('d')
        };
        datetime::parse(s, day_first).map(|d| d.date)
    }
    /// Why the typed text is not acceptable (validation, feature `validation`): text that is not a
    /// date in `DateFormat`.  `None` when it is, or empty (no date).
    pub fn validation_error(&self) -> Option<String> {
        let text = self.b.ed.text();
        let t = text.trim();
        if t.is_empty() || text == self.format_date() {
            return None;
        }
        if self.parse_text(t).is_some() {
            return None;
        }
        Some(format!("'{t}' is not a valid date."))
    }
    /// The text the last `commit` could not read (and put the old date back over), once.
    pub fn take_unparsed_text(&mut self) -> Option<String> {
        self.bad_text.take()
    }
    /// Takes the typed text (leaving the edit): a date, or empty for the
    /// null date; anything else puts the old date back.
    pub fn commit(&mut self, app: &mut App) {
        let text = self.b.ed.text();
        self.bad_text = None;
        // Unchanged text never alters the date (CTRLS-09).
        if text == self.format_date() {
            return;
        }
        let new = if text.trim().is_empty() {
            None
        } else {
            let parsed = self.parse_text(&text);
            if parsed.is_none() {
                self.bad_text = Some(text.trim().to_string());
            }
            parsed.or(self.date)
        };
        let changed = new.map(|d| self.clamp(d)) != self.date;
        self.set_date(new);
        if changed {
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    /// A date picked in the drop-down: `OnAcceptDate`, then the date.
    pub fn accept_date(&mut self, app: &mut App, d: Date) {
        let mut args = AcceptDateArgs {
            date: d,
            accept: true,
        };
        crate::fire!(self.on_accept_date, app, self, &mut args);
        if args.accept && Some(self.clamp(args.date)) != self.date {
            self.set_date(Some(args.date));
            crate::fire!(self.on_change, app, self, &mut ());
            crate::fire!(self.on_editing_done, app, self, &mut ());
        }
    }
    /// Whether the calendar is down.
    pub fn dropped_down(&self) -> bool {
        self.dropped.is_some()
    }
    /// Drops the calendar down under the edit (or closes it).
    pub fn drop_down(&mut self, app: &mut App) {
        if let Some(cal) = self.dropped.take() {
            app.destroy(cal);
            return;
        }
        if self.read_only() {
            return;
        }
        let me = self.ctl.base.id();
        let start = self
            .parse_text(&self.b.ed.text())
            .or(self.date)
            .or(self.default_today.then(Date::today))
            .unwrap_or_else(Date::today);
        // A touch host picks in the Material date picker, a full-screen sheet, not in a small calendar.
        if let Some(picked) =
            crate::calendar::touch_date_pick(app, start, self.min_date, self.max_date)
        {
            if let Some(d) = picked {
                self.accept_date(app, d);
            }
            return;
        }
        let Some(form) = self.ctl.parent().and_then(|p| app.parent_form(p)) else {
            return;
        };
        let mut p = Point::new(self.ctl.bounds().left, self.ctl.bounds().bottom);
        let mut parent = self.ctl.parent();
        while let Some(pid) = parent.filter(|p| *p != form) {
            let Some(pc) = app.control(pid) else { break };
            let o = pc.client_origin();
            p = Point::new(p.x + pc.ctl().left() + o.x, p.y + pc.ctl().top() + o.y);
            parent = pc.ctl().parent();
        }
        // (On a grid of cells the calendar needs a row each for the month, the weekdays, six weeks and today.)
        let height = app.metrics().character_cell().map_or(168, |cc| cc.cy * 9);
        let cal = app.create::<MonthCalendar>(Some(form));
        {
            let c = &mut app[cal];
            c.ctl.set_bounds(p.x, p.y + 1, 224, height);
            c.set_min_date(self.min_date);
            c.set_max_date(self.max_date);
            c.set_date(start);
        }
        app.set_parent(cal.id(), Some(form));
        let done = move |app: &mut App, cal_id: ComponentId| {
            app.defer_until_back(cal_id, move |app| {
                let d = app.get::<MonthCalendar>(cal_id).map(|c| c.date());
                app.destroy(cal_id);
                app.with_taken_as::<DateEdit, _>(me, |app, e| {
                    e.dropped = None;
                    if let Some(d) = d {
                        e.accept_date(app, d);
                    }
                });
                app.set_focus(me);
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
        let close = move |app: &mut App, id: ComponentId| {
            app.defer_until_back(id, move |app| {
                if app
                    .get::<DateEdit>(me)
                    .is_some_and(|e| e.dropped == Some(id))
                {
                    if let Some(e) = app.get_mut::<DateEdit>(me) {
                        e.dropped = None;
                    }
                    app.destroy(id);
                }
            });
        };
        app[cal].ctl.on_key_down.set(move |app, sender, a| {
            if a.key == Some(VirtualKey::ESCAPE) {
                a.key = None;
                close(app, sender.base().id());
                app.set_focus(me);
            }
        });
        app[cal]
            .ctl
            .on_exit
            .set(move |app, sender, _| close(app, sender.base().id()));
        self.dropped = Some(cal.id());
        app.set_focus(cal.id());
    }
}

crate::impl_component!(DateEdit, class = "DateEdit", control = ctl);
impl Component for DateEdit {
    fn loaded(&mut self, _app: &mut App) {
        // `DefaultToday`: a running program shows today in an edit loaded
        // without a date (not the designer: the form file keeps no date).
        let today = self.default_today
            && self.date.is_none()
            && !self.ctl.base.is_designing()
            && self.ctl.data_source().is_none();
        self.set_date(if today {
            Some(Date::today())
        } else {
            self.date
        });
    }
}

impl Control for DateEdit {
    fn drop_down_state(&self) -> Option<bool> {
        Some(self.dropped_down())
    }
    fn data_value(&self) -> Option<String> {
        Some(self.date.map(|d| d.to_string()).unwrap_or_default())
    }
    fn set_data_value(&mut self, value: &str) {
        self.set_date(date_or_empty(value));
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::BACK
                | VirtualKey::DELETE
        ) || crate::stdctrls::is_text_editing_key(key, shift)
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        Some(Size::new(
            self.ctl.width(),
            m.text_height(&self.ctl.font) + 8,
        ))
    }
    fn do_exit(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
        if self.dropped.is_none() {
            self.commit(app);
            crate::fire!(self.on_editing_done, app, self, &mut ());
        }
        self.ctl.invalidate();
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let alt = args.shift.contains(ShiftKey::Alt);
        match key {
            VirtualKey(0x73) => self.drop_down(app),
            VirtualKey::DOWN if alt => self.drop_down(app),
            VirtualKey::RETURN => self.commit(app),
            _ if !self.direct_input
                && !matches!(
                    key,
                    VirtualKey::LEFT | VirtualKey::RIGHT | VirtualKey::HOME | VirtualKey::END
                ) =>
            {
                return;
            }
            _ => match self.b.ed.key(app, key, args.shift) {
                LineChange::Ignored => return,
                LineChange::Moved => self.ctl.invalidate(),
                LineChange::Changed => self.typed(app),
            },
        }
        args.key = None;
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if ch.is_control() {
            return;
        }
        args.ch = None;
        if self.direct_input
            && (ch.is_ascii_digit() || "-/. ".contains(ch) || ch.is_alphabetic())
            && self.b.ed.type_char(ch)
        {
            self.typed(app);
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        if self
            .b
            .button_at(self.ctl.width(), self.ctl.height(), args.x, args.y)
            .is_some()
        {
            self.drop_down(app);
        } else {
            app.set_focus(self.ctl.base.id());
            self.click_text(app, args);
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let font = self.ctl.font.clone();
        if self.b.drag_text(app.metrics(), &font, args.x) {
            self.ctl.invalidate();
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        self.b.dragging = false;
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        self.b.paint(c, self.ctl.width(), self.ctl.height(), info);
    }
    fn handles_edit_commands(&self) -> bool {
        true
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        self.b.ed.command_enabled(cmd)
    }
    fn edit_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
        self.box_command(app, cmd)
    }
}

fn opt_date(s: &str) -> Option<Date> {
    date_or_empty(s)
}

crate::published! {
    impl DateEdit {
        @base ctl;
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        Date: Str { get(s) s.date.map(|d| d.to_string()).unwrap_or_default(); set(s, v) s.set_date(opt_date(&v)); }
        DateFormat: Str { get(s) s.date_format.clone(); set(s, v) s.set_date_format(v); }
        MinDate: Str { get(s) s.min_date.map(|d| d.to_string()).unwrap_or_default(); set(s, v) s.set_min_date(opt_date(&v)); }
        MaxDate: Str { get(s) s.max_date.map(|d| d.to_string()).unwrap_or_default(); set(s, v) s.set_max_date(opt_date(&v)); }
        DefaultToday: Bool (default_today, set_default_today);
        DirectInput: Bool (direct_input, set_direct_input);
        ReadOnly: Bool { get(s) s.read_only(); set(s, v) s.set_read_only(v); }
        TextHint: Str { get(s) s.b.text_hint.clone(); set(s, v) s.set_text_hint(v); }
        OnAcceptDate: Event (on_accept_date);
        OnChange: Event (on_change);
        OnEditingDone: Event (on_editing_done);
    }
}

// ---------------------------------------------------------------------------
// TimeEdit
// ---------------------------------------------------------------------------

/// `TimeEdit`: a time of day, typed or stepped (the arrow keys and the
/// spin button step the hour, minute or second under the caret).
#[derive(Debug)]
pub struct TimeEdit {
    pub(crate) ctl: ControlBase,
    pub(crate) b: EditBox,
    time: Option<Time>,
    pub(crate) show_seconds: bool,
    pub(crate) direct_input: bool,
    /// `OnAcceptTime`: a step or a typed time is about to be taken.
    pub on_accept_time: Event<AcceptTimeArgs>,
    pub on_change: Event<()>,
    pub on_editing_done: Event<()>,
}

impl Default for TimeEdit {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(80, 23);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        TimeEdit {
            ctl,
            b: EditBox::new(&[BoxGlyph::UpDown]),
            time: None,
            show_seconds: false,
            direct_input: true,
            on_accept_time: Event::new(),
            on_change: Event::new(),
            on_editing_done: Event::new(),
        }
    }
}

box_edit_control!(TimeEdit);

fn parse_time(s: &str) -> Option<Time> {
    let n: Vec<u32> = s
        .trim()
        .split(':')
        .map(|p| p.trim().parse().ok())
        .collect::<Option<_>>()?;
    Time::new(
        *n.first()?,
        n.get(1).copied().unwrap_or(0),
        n.get(2).copied().unwrap_or(0),
    )
}

impl TimeEdit {
    /// `Time`: `None` is the null time (an empty edit).
    pub fn time(&self) -> Option<Time> {
        self.time
    }
    /// `Time := t` (no `OnChange`).
    pub fn set_time(&mut self, t: Option<Time>) {
        self.time = t;
        let s = self.format_time();
        let caret = self.b.ed.caret;
        self.b.ed.set_text(&s);
        self.b.ed.move_to(caret, false);
        self.ctl.invalidate();
    }
    /// The time as shown: `hh:nn` or `hh:nn:ss`.
    pub fn format_time(&self) -> String {
        match self.time {
            None => String::new(),
            Some(t) if self.show_seconds => {
                format!("{:02}:{:02}:{:02}", t.hour, t.minute, t.second)
            }
            Some(t) => format!("{:02}:{:02}", t.hour, t.minute),
        }
    }
    /// `ShowSeconds`.
    pub fn show_seconds(&self) -> bool {
        self.show_seconds
    }
    pub fn set_show_seconds(&mut self, v: bool) {
        self.show_seconds = v;
        self.set_time(self.time);
    }
    crate::property! {
        /// `DirectInput`: the time can be typed.
        direct_input, set_direct_input: bool;
    }
    fn take(&mut self, app: &mut App, t: Option<Time>) {
        let mut args = AcceptTimeArgs {
            time: t.unwrap_or_default(),
            accept: true,
        };
        if t.is_some() {
            crate::fire!(self.on_accept_time, app, self, &mut args);
        }
        let new = if args.accept {
            t.map(|_| args.time)
        } else {
            self.time
        };
        let changed = new != self.time;
        self.set_time(new);
        if changed {
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    /// Takes the typed text (leaving the edit, Enter).
    pub fn commit(&mut self, app: &mut App) {
        let text = self.b.ed.text();
        let t = if text.trim().is_empty() {
            None
        } else {
            parse_time(&text).or(self.time)
        };
        self.take(app, t);
    }
    /// Steps the field under the caret (hours, minutes, seconds) by one.
    pub fn step(&mut self, app: &mut App, up: bool) {
        if self.read_only() {
            return;
        }
        let t = parse_time(&self.b.ed.text())
            .or(self.time)
            .unwrap_or_default();
        let field = self
            .b
            .ed
            .text()
            .chars()
            .take(self.b.ed.caret)
            .filter(|c| *c == ':')
            .count();
        let d: i64 = if up { 1 } else { -1 };
        let secs =
            (t.hour * 3600 + t.minute * 60 + t.second) as i64 + d * [3600, 60, 1][field.min(2)];
        let secs = secs.rem_euclid(86_400) as u32;
        self.take(app, Time::new(secs / 3600, secs / 60 % 60, secs % 60));
    }
}

crate::impl_component!(TimeEdit, class = "TimeEdit", control = ctl);
impl Component for TimeEdit {
    fn loaded(&mut self, _app: &mut App) {
        self.set_time(self.time);
    }
}

impl Control for TimeEdit {
    fn data_value(&self) -> Option<String> {
        Some(self.format_time())
    }
    fn set_data_value(&mut self, value: &str) {
        self.set_time(parse_time(value));
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::BACK
                | VirtualKey::DELETE
                | VirtualKey::UP
                | VirtualKey::DOWN
        ) || crate::stdctrls::is_text_editing_key(key, shift)
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        Some(Size::new(
            self.ctl.width(),
            m.text_height(&self.ctl.font) + 8,
        ))
    }
    fn do_exit(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
        self.commit(app);
        crate::fire!(self.on_editing_done, app, self, &mut ());
        self.ctl.invalidate();
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        match key {
            VirtualKey::UP | VirtualKey::DOWN => self.step(app, key == VirtualKey::UP),
            VirtualKey::RETURN => self.commit(app),
            _ if !self.direct_input
                && !matches!(
                    key,
                    VirtualKey::LEFT | VirtualKey::RIGHT | VirtualKey::HOME | VirtualKey::END
                ) =>
            {
                return;
            }
            _ => match self.b.ed.key(app, key, args.shift) {
                LineChange::Ignored => return,
                LineChange::Moved => self.ctl.invalidate(),
                LineChange::Changed => self.typed(app),
            },
        }
        args.key = None;
    }
    fn key_press(&mut self, app: &mut App, args: &mut KeyPressArgs) {
        crate::fire!(self.ctl.on_key_press, app, self, args);
        let Some(ch) = args.ch else { return };
        if ch.is_control() {
            return;
        }
        args.ch = None;
        if self.direct_input && (ch.is_ascii_digit() || ch == ':') && self.b.ed.type_char(ch) {
            self.typed(app);
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        app.set_focus(self.ctl.base.id());
        match self
            .b
            .button_at(self.ctl.width(), self.ctl.height(), args.x, args.y)
        {
            Some((_, upper)) => self.step(app, upper),
            None => self.click_text(app, args),
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let font = self.ctl.font.clone();
        if self.b.drag_text(app.metrics(), &font, args.x) {
            self.ctl.invalidate();
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        self.b.dragging = false;
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        self.b.paint(c, self.ctl.width(), self.ctl.height(), info);
    }
    fn handles_edit_commands(&self) -> bool {
        true
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        self.b.ed.command_enabled(cmd)
    }
    fn edit_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
        self.box_command(app, cmd)
    }
}

crate::published! {
    impl TimeEdit {
        @base ctl;
        DataSource: Ref { get(s) s.ctl.data_source(); set(s, v) s.ctl.set_data_source(v); }
        DataField: Str { get(s) s.ctl.data_field().to_string(); set(s, v) s.ctl.set_data_field(v); }
        Time: Str { get(s) s.format_time(); set(s, v) s.set_time(parse_time(&v)); }
        ShowSeconds: Bool { get(s) s.show_seconds; set(s, v) s.set_show_seconds(v); }
        DirectInput: Bool (direct_input, set_direct_input);
        ReadOnly: Bool { get(s) s.read_only(); set(s, v) s.set_read_only(v); }
        TextHint: Str { get(s) s.b.text_hint.clone(); set(s, v) s.set_text_hint(v); }
        OnAcceptTime: Event (on_accept_time);
        OnChange: Event (on_change);
        OnEditingDone: Event (on_editing_done);
    }
}

// ---------------------------------------------------------------------------
// CalendarDialog
// ---------------------------------------------------------------------------

/// `CalendarDialog`: a modal month calendar with OK and Cancel.
#[derive(Debug)]
pub struct CalendarDialog {
    pub(crate) base: ComponentBase,
    pub date: Date,
    pub title: String,
    pub min_date: Option<Date>,
    pub max_date: Option<Date>,
    pub on_show: Event<()>,
    pub on_close: Event<()>,
}

impl Default for CalendarDialog {
    fn default() -> Self {
        CalendarDialog {
            base: ComponentBase::default(),
            date: Date::today(),
            title: "Select a date".into(),
            min_date: None,
            max_date: None,
            on_show: Event::new(),
            on_close: Event::new(),
        }
    }
}

impl CalendarDialog {
    /// Shows the dialog; `true` (and `date` the one picked) on OK.
    pub fn execute(&mut self, app: &mut App) -> bool {
        use crate::forms::Form;
        use crate::stdctrls::Button;
        crate::fire!(self.on_show, app, self, &mut ());
        let f = app.create::<Form>(None);
        let fid = f.id();
        {
            let fm = &mut app[f];
            fm.form.set_caption(self.title.as_str());
            fm.form.set_border_style(FormBorderStyle::Dialog);
            fm.form.set_position(Position::ScreenCenter);
            fm.form.ctl.set_size(240, 216);
        }
        let cal = app.create_control::<MonthCalendar>(Some(fid), fid);
        {
            let c = &mut app[cal];
            c.ctl.set_bounds(8, 8, 224, 168);
            c.set_min_date(self.min_date);
            c.set_max_date(self.max_date);
            c.set_date(self.date);
        }
        app[cal].on_day_dbl_click.set(move |app, _, _| {
            if let Some(fm) = app.form_mut(fid) {
                fm.form_mut().set_modal_result(ModalResult::Ok);
            }
        });
        for (i, (caption, result)) in [("OK", ModalResult::Ok), ("Cancel", ModalResult::Cancel)]
            .into_iter()
            .enumerate()
        {
            let b = app.create_control::<Button>(Some(fid), fid);
            let btn = &mut app[b];
            btn.set_caption(caption);
            btn.default = result == ModalResult::Ok;
            btn.cancel = result == ModalResult::Cancel;
            btn.modal_result = result;
            btn.ctl.set_bounds(74 + i as i32 * 83, 184, 75, 25);
        }
        app[f].form.active_control = Some(cal.id());
        let ok = app.show_modal(fid) == ModalResult::Ok;
        if ok && let Some(c) = app.get::<MonthCalendar>(cal) {
            self.date = c.date();
        }
        app.destroy(fid);
        crate::fire!(self.on_close, app, self, &mut ());
        ok
    }
}

crate::impl_component!(CalendarDialog, class = "CalendarDialog", base = base);
impl Component for CalendarDialog {}

crate::published! {
    impl CalendarDialog {
        @base base;
        Date: Str { get(s) s.date.to_string(); set(s, v) s.date = date_or_empty(&v).unwrap_or_else(Date::today); }
        Title: Str { get(s) s.title.clone(); set(s, v) s.title = v; }
        MinDate: Str { get(s) s.min_date.map(|d| d.to_string()).unwrap_or_default(); set(s, v) s.min_date = date_or_empty(&v); }
        MaxDate: Str { get(s) s.max_date.map(|d| d.to_string()).unwrap_or_default(); set(s, v) s.max_date = date_or_empty(&v); }
        OnShow: Event (on_show);
        OnClose: Event (on_close);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<DateEdit>();
    classes.register::<TimeEdit>();
    classes.register::<CalendarDialog>();
    crate::event::register_args_type::<AcceptDateArgs>("ccl::dateedit::AcceptDateArgs");
    crate::event::register_args_type::<AcceptTimeArgs>("ccl::dateedit::AcceptTimeArgs");
}
