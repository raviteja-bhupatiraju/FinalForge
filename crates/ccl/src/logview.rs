//! `LogView` (feature `log-view`): a log viewer control, the UI side of a
//! .NET trace listener.  A virtual, custom-drawn list of records (time,
//! level, source, message) with a level filter (`MinLevel` plus per-level
//! visibility), a text filter, search with highlight (`find_next` /
//! `find_prev`, F3 / Shift+F3), multi-selection, copy (Ctrl+C), a ring
//! buffer (`MaxRecords`) and follow-tail scrolling.
//!
//! Records arrive with [`LogView::add`] on the UI thread, or from any
//! thread through a [`LogSink`] (`Clone + Send + Sync`): sent records are
//! batched and delivered on the UI thread at most once per message cycle.
//! With feature `log-view-log` a sink is also a `log` crate logger
//! ([`init_logger`]).

use std::collections::{BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::app::{App, AppSender};
use crate::component::{ClassRegistry, Component, ComponentId};
use crate::controls::*;
use crate::datetime::DateTime;
use crate::event::Event;
use crate::graphics::Canvas;
use crate::messages::*;
use crate::types::*;

crate::ccl_enum! {
    /// The severity of a record (`MinLevel`).
    #[derive(Default, PartialOrd, Ord)]
    pub enum LogLevel {
        #[default]
        Trace => "llTrace",
        Debug => "llDebug",
        Info => "llInfo",
        Warning => "llWarning",
        Error => "llError",
        Critical => "llCritical",
    }
}

impl LogLevel {
    /// Every level, lowest first.
    pub const ALL: [LogLevel; 6] = [
        LogLevel::Trace,
        LogLevel::Debug,
        LogLevel::Info,
        LogLevel::Warning,
        LogLevel::Error,
        LogLevel::Critical,
    ];
    /// The name shown in the level column (`Info`).
    pub fn label(self) -> &'static str {
        match self {
            LogLevel::Trace => "Trace",
            LogLevel::Debug => "Debug",
            LogLevel::Info => "Info",
            LogLevel::Warning => "Warning",
            LogLevel::Error => "Error",
            LogLevel::Critical => "Critical",
        }
    }
    fn index(self) -> usize {
        self as usize
    }
    /// The color of the level's mark and text.
    pub fn color(self) -> Color {
        match self {
            LogLevel::Trace => Color::Rgb(128, 128, 128),
            LogLevel::Debug => crate::graphics::themed_color(
                Color::Rgb(96, 96, 160),
                Color::Rgb(150, 150, 220),
                Color::Rgb(150, 150, 220),
                0.0,
            ),
            LogLevel::Info => Color::Rgb(0, 120, 215),
            LogLevel::Warning => Color::Rgb(200, 130, 0),
            LogLevel::Error => crate::graphics::themed_color(
                Color::Rgb(200, 0, 0),
                Color::Rgb(255, 110, 110),
                Color::Rgb(255, 110, 110),
                0.0,
            ),
            LogLevel::Critical => crate::graphics::themed_color(
                Color::Rgb(150, 0, 90),
                Color::Rgb(235, 110, 190),
                Color::Rgb(235, 110, 190),
                0.0,
            ),
        }
    }
}

/// One record of a [`LogView`].
#[derive(Clone, Debug, PartialEq)]
pub struct LogRecord {
    /// Grows by one per record added (stable while the record exists).
    pub seq: u64,
    pub time: DateTime,
    pub level: LogLevel,
    /// The logger, module or component that wrote it (may be empty).
    pub source: String,
    pub message: String,
}

/// `OnFilterRecord`: clear `accept` to hide the record (asked when it is
/// added and when the filter changes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogFilterArgs {
    pub level: LogLevel,
    pub source: String,
    pub message: String,
    pub accept: bool,
}

/// `OnRecordDblClick`: the record under the mouse.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogRecordArgs {
    /// The record's row in the filtered view.
    pub row: i32,
    pub seq: u64,
    pub level: LogLevel,
    pub source: String,
    pub message: String,
}

const SCROLL_BAR: i32 = 17;
const LEVEL_WIDTH: i32 = 70;

/// `LogView`: see the module documentation.
#[derive(Debug)]
pub struct LogView {
    pub ctl: ControlBase,
    records: VecDeque<LogRecord>,
    next_seq: u64,
    /// The visible records' sequence numbers, in order.
    view: Vec<u64>,
    max_records: i32,
    min_level: LogLevel,
    hidden: [bool; 6],
    filter: String,
    search_text: String,
    match_case: bool,
    follow_tail: bool,
    show_time: bool,
    show_level: bool,
    show_source: bool,
    time_format: String,
    source_width: i32,
    row_height: i32,
    /// First visible row.
    top: i32,
    /// The focused row (-1: none) and the anchor of a Shift selection.
    item_index: i32,
    anchor: i32,
    selected: BTreeSet<u64>,
    pub on_filter_record: Event<LogFilterArgs>,
    pub on_record_dbl_click: Event<LogRecordArgs>,
    pub on_selection_change: Event<()>,
    /// `OnRecordsAdded`: records were added (once per batch from a sink).
    pub on_records_added: Event<()>,
}

impl Default for LogView {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(400, 200);
        ctl.tab_stop = true;
        ctl.border_style = BorderStyle::Single;
        ctl.set_color(Color::WINDOW);
        LogView {
            ctl,
            records: VecDeque::new(),
            next_seq: 1,
            view: Vec::new(),
            max_records: 10_000,
            min_level: LogLevel::Trace,
            hidden: [false; 6],
            filter: String::new(),
            search_text: String::new(),
            match_case: false,
            follow_tail: true,
            show_time: true,
            show_level: true,
            show_source: true,
            time_format: "hh:nn:ss.zzz".into(),
            source_width: 100,
            row_height: 16,
            top: 0,
            item_index: -1,
            anchor: -1,
            selected: BTreeSet::new(),
            on_filter_record: Event::new(),
            on_record_dbl_click: Event::new(),
            on_selection_change: Event::new(),
            on_records_added: Event::new(),
        }
    }
}

fn contains(hay: &str, needle: &str, match_case: bool) -> bool {
    if needle.is_empty() {
        return true;
    }
    if match_case {
        hay.contains(needle)
    } else if hay.is_ascii() && needle.is_ascii() {
        // The usual case, without lower-casing copies (filters and the
        // search highlight test every record or painted row).
        hay.as_bytes()
            .windows(needle.len())
            .any(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
    } else {
        hay.to_lowercase().contains(&needle.to_lowercase())
    }
}

impl LogView {
    crate::property! {
        /// `ShowTime`: the time column.
        show_time, set_show_time: bool => Dirty::PAINT;
        /// `ShowLevel`: the level column.
        show_level, set_show_level: bool => Dirty::PAINT;
        /// `ShowSource`: the source column.
        show_source, set_show_source: bool => Dirty::PAINT;
        /// `TimeFormat`: how times show (`FormatDateTime`, default
        /// `hh:nn:ss.zzz`).
        time_format, set_time_format: String => Dirty::PAINT;
        /// `SourceWidth`: the source column's width in pixels.
        source_width, set_source_width: i32 => Dirty::PAINT;
        /// `FollowTail`: when the last record is in view, new records
        /// scroll it along.
        follow_tail, set_follow_tail: bool;
    }

    // ---- records ----------------------------------------------------------

    /// How many records are kept (all levels, filtered or not).
    pub fn record_count(&self) -> usize {
        self.records.len()
    }
    /// The record with sequence number `seq`, if it is still kept.
    pub fn record(&self, seq: u64) -> Option<&LogRecord> {
        let first = self.records.front()?.seq;
        self.records.get(seq.checked_sub(first)? as usize)
    }
    /// Every kept record, oldest first.
    pub fn records(&self) -> impl Iterator<Item = &LogRecord> {
        self.records.iter()
    }
    /// How many rows the filtered view has.
    pub fn row_count(&self) -> i32 {
        self.view.len() as i32
    }
    /// The record shown at `row` of the filtered view.
    pub fn row_record(&self, row: i32) -> Option<&LogRecord> {
        let seq = *self.view.get(usize::try_from(row).ok()?)?;
        self.record(seq)
    }

    /// `Add`: appends a record stamped now.
    pub fn add(
        &mut self,
        app: &mut App,
        level: LogLevel,
        source: impl Into<String>,
        message: impl Into<String>,
    ) -> u64 {
        let seq = self.push(app, DateTime::now(), level, source.into(), message.into());
        self.added(app, true);
        seq
    }

    fn push(
        &mut self,
        app: &mut App,
        time: DateTime,
        level: LogLevel,
        source: String,
        message: String,
    ) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.records.push_back(LogRecord {
            seq,
            time,
            level,
            source,
            message,
        });
        let at_bottom = self.at_bottom();
        if self.accepts(app, seq) {
            self.view.push(seq);
            if self.follow_tail && at_bottom {
                self.top = self.max_top();
            }
        }
        seq
    }

    /// After records were pushed: trims to `MaxRecords` once per batch
    /// (a batch into a full log drops its prefix of the view at once).
    fn added(&mut self, app: &mut App, fire: bool) {
        self.trim();
        self.top = self.top.clamp(0, self.max_top());
        self.ctl.mark_dirty(Dirty::PAINT);
        self.ctl.invalidate();
        if fire && self.on_records_added.is_assigned() {
            crate::fire!(self.on_records_added, app, self, &mut ());
        }
    }

    /// Drops the oldest records above `MaxRecords`.
    fn trim(&mut self) {
        let max = self.max_records.max(1) as usize;
        if self.records.len() <= max {
            return;
        }
        while self.records.len() > max {
            let r = self.records.pop_front().expect("non-empty");
            self.selected.remove(&r.seq);
        }
        // The view is sorted by sequence: its dropped records are a prefix,
        // removed at once (not one shift of the whole view per record).
        let first = self.records.front().map_or(u64::MAX, |r| r.seq);
        let k = self.view.partition_point(|s| *s < first);
        self.view.drain(..k);
        let dropped = k as i32;
        if dropped > 0 {
            self.top = (self.top - dropped).max(0);
            if self.item_index >= 0 {
                self.item_index = (self.item_index - dropped).max(-1);
            }
            if self.anchor >= 0 {
                self.anchor = (self.anchor - dropped).max(-1);
            }
        }
    }

    /// `Clear`: removes every record.
    pub fn clear(&mut self) {
        self.records.clear();
        self.view.clear();
        self.selected.clear();
        self.top = 0;
        self.item_index = -1;
        self.anchor = -1;
        self.ctl.invalidate();
    }

    /// `MaxRecords`: how many records are kept (the oldest go first).
    pub fn max_records(&self) -> i32 {
        self.max_records
    }
    pub fn set_max_records(&mut self, n: i32) {
        self.max_records = n.max(1);
        self.trim();
        self.top = self.top.clamp(0, self.max_top());
        self.ctl.invalidate();
    }

    /// A sender of records from any thread (see [`LogSink`]).
    pub fn sink(&self, app: &App) -> LogSink {
        LogSink::new(app, self.ctl.base.id())
    }

    // ---- filtering --------------------------------------------------------

    fn accepts(&mut self, app: &mut App, seq: u64) -> bool {
        let Some(r) = self.record(seq) else {
            return false;
        };
        if r.level < self.min_level || self.hidden[r.level.index()] {
            return false;
        }
        if !self.filter.is_empty()
            && !contains(&r.message, &self.filter, false)
            && !contains(&r.source, &self.filter, false)
        {
            return false;
        }
        if self.on_filter_record.is_assigned() {
            let mut a = LogFilterArgs {
                level: r.level,
                source: r.source.clone(),
                message: r.message.clone(),
                accept: true,
            };
            crate::fire!(self.on_filter_record, app, self, &mut a);
            return a.accept;
        }
        true
    }

    /// Builds the filtered view again (`OnFilterRecord` is asked for
    /// every record); keeps the focused record when it stays visible.
    pub fn refilter(&mut self, app: &mut App) {
        let focused = self
            .view
            .get(self.item_index.max(0) as usize)
            .copied()
            .filter(|_| self.item_index >= 0);
        let follow = self.at_bottom();
        let seqs: Vec<u64> = self.records.iter().map(|r| r.seq).collect();
        let mut view = Vec::with_capacity(seqs.len());
        for s in seqs {
            if self.accepts(app, s) {
                view.push(s);
            }
        }
        self.view = view;
        self.selected.retain(|s| self.view.binary_search(s).is_ok());
        self.item_index = focused
            .and_then(|s| self.view.binary_search(&s).ok())
            .map_or(-1, |i| i as i32);
        self.anchor = self.item_index;
        self.top = if self.follow_tail && follow {
            self.max_top()
        } else {
            self.top.clamp(0, self.max_top())
        };
        self.ctl.invalidate();
    }

    /// `MinLevel`: records below it are hidden.
    pub fn min_level(&self) -> LogLevel {
        self.min_level
    }
    /// Sets `MinLevel` (refilter on the next [`refilter`](Self::refilter)
    /// or idle cycle; [`set_min_level_now`](Self::set_min_level_now)
    /// refilters at once).
    pub fn set_min_level(&mut self, l: LogLevel) {
        self.min_level = l;
        self.filter_now_without_events();
    }
    pub fn set_min_level_now(&mut self, app: &mut App, l: LogLevel) {
        self.min_level = l;
        self.refilter(app);
    }
    /// Whether records of `level` are shown (besides `MinLevel`).
    pub fn level_visible(&self, level: LogLevel) -> bool {
        !self.hidden[level.index()]
    }
    pub fn set_level_visible(&mut self, app: &mut App, level: LogLevel, visible: bool) {
        self.hidden[level.index()] = !visible;
        self.refilter(app);
    }
    /// `Filter`: only records whose message or source contain it (any
    /// case) show.
    pub fn filter(&self) -> &str {
        &self.filter
    }
    pub fn set_filter(&mut self, text: impl Into<String>) {
        self.filter = text.into();
        self.filter_now_without_events();
    }
    pub fn set_filter_now(&mut self, app: &mut App, text: impl Into<String>) {
        self.filter = text.into();
        self.refilter(app);
    }
    /// A refilter without `&mut App` (from `.rfm` loading or a property
    /// setter): `OnFilterRecord` is not asked.
    fn filter_now_without_events(&mut self) {
        let (min, hidden, filter) = (self.min_level, self.hidden, self.filter.clone());
        let follow = self.at_bottom();
        let focused = self
            .view
            .get(self.item_index.max(0) as usize)
            .copied()
            .filter(|_| self.item_index >= 0);
        self.view = self
            .records
            .iter()
            .filter(|r| {
                r.level >= min
                    && !hidden[r.level.index()]
                    && (filter.is_empty()
                        || contains(&r.message, &filter, false)
                        || contains(&r.source, &filter, false))
            })
            .map(|r| r.seq)
            .collect();
        self.selected.retain(|s| self.view.binary_search(s).is_ok());
        // The focused record keeps the focus if it is still shown.
        self.item_index = focused
            .and_then(|s| self.view.binary_search(&s).ok())
            .map_or(-1, |i| i as i32);
        self.anchor = self.item_index;
        self.top = if self.follow_tail && follow {
            self.max_top()
        } else {
            self.top.clamp(0, self.max_top())
        };
        self.ctl.invalidate();
    }

    // ---- search -----------------------------------------------------------

    /// `SearchText`: rows containing it are highlighted; `find_next` /
    /// `find_prev` move to them.
    pub fn search_text(&self) -> &str {
        &self.search_text
    }
    pub fn set_search_text(&mut self, t: impl Into<String>) {
        self.search_text = t.into();
        self.ctl.invalidate();
    }
    crate::property! {
        /// `MatchCase`: the search is case-sensitive.
        match_case, set_match_case: bool => Dirty::PAINT;
    }
    /// Whether row `row` matches `SearchText` (never when it is empty).
    pub fn row_matches(&self, row: i32) -> bool {
        !self.search_text.is_empty()
            && self.row_record(row).is_some_and(|r| {
                contains(&r.message, &self.search_text, self.match_case)
                    || contains(&r.source, &self.search_text, self.match_case)
            })
    }
    /// The next row after the focused one that matches `SearchText`
    /// (wrapping), selected and scrolled into view; `None` without a match.
    pub fn find_next(&mut self, app: &mut App) -> Option<i32> {
        self.find(app, true)
    }
    /// As [`find_next`](Self::find_next), backwards.
    pub fn find_prev(&mut self, app: &mut App) -> Option<i32> {
        self.find(app, false)
    }
    fn find(&mut self, app: &mut App, forward: bool) -> Option<i32> {
        let n = self.row_count();
        if n == 0 || self.search_text.is_empty() {
            return None;
        }
        let start = self.item_index;
        for k in 1..=n {
            let row = if forward {
                (start + k).rem_euclid(n)
            } else {
                (start - k).rem_euclid(n)
            };
            if self.row_matches(row) {
                self.select_row(app, row, false, false);
                return Some(row);
            }
        }
        None
    }

    // ---- selection --------------------------------------------------------

    /// `ItemIndex`: the focused row; -1 for none.
    pub fn item_index(&self) -> i32 {
        self.item_index
    }
    /// Focuses and selects `row` alone (no events).
    pub fn set_item_index(&mut self, row: i32) {
        let row = row.clamp(-1, self.row_count() - 1);
        self.item_index = row;
        self.anchor = row;
        self.selected.clear();
        if let Some(s) = self.view.get(row.max(0) as usize).filter(|_| row >= 0) {
            self.selected.insert(*s);
        }
        self.ctl.invalidate();
    }
    /// Whether `row` is selected.
    pub fn is_selected(&self, row: i32) -> bool {
        usize::try_from(row)
            .ok()
            .and_then(|r| self.view.get(r))
            .is_some_and(|s| self.selected.contains(s))
    }
    /// The selected rows, in order.
    pub fn selected_rows(&self) -> Vec<i32> {
        (0..self.row_count())
            .filter(|r| self.is_selected(*r))
            .collect()
    }
    /// `SelectAll`.
    pub fn select_all(&mut self) {
        self.selected = self.view.iter().copied().collect();
        self.ctl.invalidate();
    }
    /// Selects `row`: alone, or toggled (`toggle`, Ctrl), or the range from
    /// the anchor (`extend`, Shift); scrolls it into view and fires
    /// `OnSelectionChange`.
    pub fn select_row(&mut self, app: &mut App, row: i32, extend: bool, toggle: bool) {
        if self.row_count() == 0 {
            return;
        }
        let row = row.clamp(0, self.row_count() - 1);
        let seq = self.view[row as usize];
        if extend && self.anchor >= 0 {
            let (a, b) = (self.anchor.min(row), self.anchor.max(row));
            self.selected = self.view[a as usize..=b as usize].iter().copied().collect();
        } else if toggle {
            if !self.selected.remove(&seq) {
                self.selected.insert(seq);
            }
            self.anchor = row;
        } else {
            self.selected.clear();
            self.selected.insert(seq);
            self.anchor = row;
        }
        self.item_index = row;
        self.make_visible(row);
        self.ctl.invalidate();
        crate::fire!(self.on_selection_change, app, self, &mut ());
    }

    /// A record as one line of text: time, level, source and message
    /// separated by tabs (the columns shown).
    pub fn record_text(&self, r: &LogRecord) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.show_time {
            parts.push(crate::datetime::format(&self.time_format, r.time));
        }
        if self.show_level {
            parts.push(r.level.label().to_string());
        }
        if self.show_source {
            parts.push(r.source.clone());
        }
        parts.push(r.message.clone());
        parts.join("\t")
    }
    /// The selected records as text, a line each (what Ctrl+C copies).
    pub fn selected_text(&self) -> String {
        self.selected_rows()
            .into_iter()
            .filter_map(|r| self.row_record(r))
            .map(|r| self.record_text(r))
            .collect::<Vec<_>>()
            .join("\n")
    }
    /// `CopyToClipboard`: the selected records; `false` with none.
    pub fn copy_to_clipboard(&self, app: &mut App) -> bool {
        let t = self.selected_text();
        if t.is_empty() {
            return false;
        }
        app.set_clipboard_text(&t);
        true
    }
    /// Every visible record as text (`SaveToFile` material).
    pub fn text(&self) -> String {
        (0..self.row_count())
            .filter_map(|r| self.row_record(r))
            .map(|r| self.record_text(r))
            .collect::<Vec<_>>()
            .join("\n")
    }

    // ---- scrolling --------------------------------------------------------

    /// `RowHeight`: the height of a row in pixels.
    pub fn row_height(&self) -> i32 {
        self.row_height
    }
    pub fn set_row_height(&mut self, h: i32) {
        self.row_height = h.max(1);
        self.top = self.top.clamp(0, self.max_top());
        self.ctl.invalidate();
    }
    /// `TopRow`: the first row in view.
    pub fn top_row(&self) -> i32 {
        self.top
    }
    pub fn set_top_row(&mut self, row: i32) {
        self.top = row.clamp(0, self.max_top());
        self.ctl.invalidate();
    }
    fn border(&self) -> i32 {
        i32::from(self.ctl.border_style() == BorderStyle::Single)
    }
    fn view_height(&self) -> i32 {
        (self.ctl.height() - 2 * self.border()).max(0)
    }
    /// How many whole rows fit.
    pub fn visible_rows(&self) -> i32 {
        (self.view_height() / self.row_height.max(1)).max(1)
    }
    fn max_top(&self) -> i32 {
        (self.row_count() - self.visible_rows()).max(0)
    }
    /// Whether the last row is in view (follow tail keeps it so).
    pub fn at_bottom(&self) -> bool {
        self.top >= self.max_top()
    }
    /// Scrolls `row` into view.
    pub fn make_visible(&mut self, row: i32) {
        if row < self.top {
            self.top = row.max(0);
        } else if row >= self.top + self.visible_rows() {
            self.top = (row - self.visible_rows() + 1).clamp(0, self.max_top());
        }
    }
    /// The row at client point `y`; -1 below the last.
    pub fn row_at_pos(&self, y: i32) -> i32 {
        let y = y - self.border();
        if y < 0 {
            return -1;
        }
        let r = self.top + y / self.row_height.max(1);
        if r < self.row_count() { r } else { -1 }
    }
    fn has_bar(&self) -> bool {
        self.row_count() > self.visible_rows()
    }
}

crate::impl_component!(LogView, class = "LogView", control = ctl);

impl Component for LogView {}

impl Control for LogView {
    fn native_kind(&self) -> NativeKind {
        NativeKind::ScrollBox
    }
    fn accepts_children(&self) -> bool {
        false
    }
    fn client_insets(&self) -> Rect {
        let b = self.border();
        Rect::new(b, b, b + if self.has_bar() { SCROLL_BAR } else { 0 }, b)
    }
    fn scroll_bars(&self) -> (Option<ScrollBarInfo>, Option<ScrollBarInfo>) {
        let rh = self.row_height.max(1);
        (
            None,
            self.has_bar().then_some(ScrollBarInfo {
                range: self.row_count().saturating_mul(rh),
                page: self.visible_rows().saturating_mul(rh),
                position: self.top.saturating_mul(rh),
            }),
        )
    }
    fn scroll(&mut self, _app: &mut App, args: ScrollArgs) {
        if args.horizontal {
            return;
        }
        let page = self.visible_rows();
        let top = match args.code {
            ScrollCode::LineUp => self.top - 1,
            ScrollCode::LineDown => self.top + 1,
            ScrollCode::PageUp => self.top - page,
            ScrollCode::PageDown => self.top + page,
            ScrollCode::Track(p) => p / self.row_height.max(1),
            ScrollCode::Top => 0,
            ScrollCode::Bottom => i32::MAX / 2,
        };
        self.set_top_row(top);
    }
    fn resize(&mut self, app: &mut App) {
        self.top = self.top.clamp(0, self.max_top());
        if !self.ctl.base.is_loading() {
            crate::fire!(self.ctl.on_resize, app, self, &mut ());
        }
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
                | VirtualKey::HOME
                | VirtualKey::END
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        let row = self.row_at_pos(args.y);
        if row >= 0 {
            self.select_row(
                app,
                row,
                args.shift.contains(ShiftKey::Shift),
                args.shift.contains(ShiftKey::Ctrl),
            );
        }
    }
    fn dbl_click(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        if let Some(r) = self.row_record(self.item_index) {
            let mut a = LogRecordArgs {
                row: self.item_index,
                seq: r.seq,
                level: r.level,
                source: r.source.clone(),
                message: r.message.clone(),
            };
            crate::fire!(self.on_record_dbl_click, app, self, &mut a);
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            self.set_top_row(self.top - args.delta.signum() * 3);
            args.handled = true;
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let shift = args.shift.contains(ShiftKey::Shift);
        if ctrl && key == VirtualKey::from_char('c') {
            self.copy_to_clipboard(app);
            args.key = None;
            return;
        }
        if ctrl && key == VirtualKey::from_char('a') {
            self.select_all();
            args.key = None;
            crate::fire!(self.on_selection_change, app, self, &mut ());
            return;
        }
        if key == VirtualKey(0x72) {
            if shift {
                self.find_prev(app)
            } else {
                self.find_next(app)
            };
            args.key = None;
            return;
        }
        let cur = self.item_index;
        let page = self.visible_rows();
        let row = match key {
            VirtualKey::UP => cur - 1,
            VirtualKey::DOWN => cur + 1,
            VirtualKey::PRIOR => cur - page,
            VirtualKey::NEXT => cur + page,
            VirtualKey::HOME => 0,
            VirtualKey::END => self.row_count() - 1,
            _ => return,
        };
        args.key = None;
        self.select_row(app, row, shift, false);
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        let b = self.border();
        let bar = if self.has_bar() { SCROLL_BAR } else { 0 };
        let cell = c.character_cell();
        // On a character grid the frame takes a whole cell on each side.
        let (bx, by) = match cell {
            Some(cs) if b > 0 => (cs.cx, cs.cy),
            _ => (b, b),
        };
        let view = Rect::new(bx, by, w - bx - bar, h - by);
        let old_clip = c.set_clip(Some(view));
        let rh = match cell {
            Some(cs) => cs.cy.max(1),
            None => self.row_height.max(1),
        };
        let text_color = if info.font.color == Color::DEFAULT {
            Color::WINDOW_TEXT
        } else {
            info.font.color
        };
        let gap = c.text_width(" ", &info.font).max(1);
        let time_w = if self.show_time {
            c.text_width(
                &crate::datetime::format(&self.time_format, DateTime::now()),
                &info.font,
            ) + gap
        } else {
            0
        };
        let level_w = if self.show_level {
            if cell.is_some() {
                c.text_width("Warning ", &info.font)
            } else {
                LEVEL_WIDTH
            }
        } else {
            0
        };
        let source_w = if self.show_source {
            self.source_width.max(0)
        } else {
            0
        };
        let designing = self.ctl.base.is_designing() && self.records.is_empty();
        let samples: Vec<LogRecord> = if designing {
            let t = DateTime::now();
            [
                (LogLevel::Info, "app", "Application started"),
                (LogLevel::Debug, "db", "Connected to the database"),
                (LogLevel::Warning, "net", "Retrying the request (1 of 3)"),
                (LogLevel::Error, "net", "The server did not answer"),
            ]
            .iter()
            .enumerate()
            .map(|(i, (l, s, m))| LogRecord {
                seq: i as u64 + 1,
                time: t,
                level: *l,
                source: s.to_string(),
                message: m.to_string(),
            })
            .collect()
        } else {
            Vec::new()
        };
        let rows = if designing {
            samples.len() as i32
        } else {
            (self.row_count() - self.top).clamp(0, self.visible_rows() + 1)
        };
        for k in 0..rows {
            let row = self.top + k;
            let rec = if designing {
                &samples[k as usize]
            } else {
                match self.row_record(row) {
                    Some(r) => r,
                    None => break,
                }
            };
            let y = by + k * rh;
            let r = Rect::new(view.left, y, view.right, y + rh);
            let selected = !designing && self.is_selected(row);
            let fg = if selected {
                let look = crate::visuals::row_look();
                if look.is_chrome() {
                    look.paint(c, r, info.focused);
                } else {
                    c.fill_rect(
                        r,
                        if info.focused {
                            Color::HIGHLIGHT
                        } else {
                            crate::comctrls::down_fill()
                        },
                    );
                }
                look.text(info.focused, text_color)
            } else {
                if !designing && self.row_matches(row) {
                    c.fill_rect(
                        r,
                        crate::graphics::themed_color(
                            Color::Rgb(255, 242, 157),
                            Color::WINDOW,
                            Color::Rgb(255, 200, 0),
                            0.35,
                        ),
                    );
                }
                text_color
            };
            let mut x = view.left + if cell.is_some() { 0 } else { 2 };
            if self.show_time {
                c.text_rect(
                    Rect::new(x, y, x + time_w, y + rh),
                    &crate::datetime::format(&self.time_format, rec.time),
                    &info.font,
                    fg,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
                x += time_w;
            }
            if self.show_level {
                let lc = if selected && info.focused {
                    fg
                } else {
                    rec.level.color()
                };
                if cell.is_none() {
                    let m = (rh - 8).max(2) / 2;
                    c.fill_rect(Rect::new(x, y + m, x + 8, y + rh - m), rec.level.color());
                    c.text_rect(
                        Rect::new(x + 12, y, x + level_w, y + rh),
                        rec.level.label(),
                        &info.font,
                        lc,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                } else {
                    c.text_rect(
                        Rect::new(x, y, x + level_w, y + rh),
                        rec.level.label(),
                        &info.font,
                        lc,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                }
                x += level_w;
            }
            if self.show_source {
                c.text_rect(
                    Rect::new(x, y, x + source_w - gap, y + rh),
                    &rec.source,
                    &info.font,
                    fg,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
                x += source_w;
            }
            c.text_rect(
                Rect::new(x, y, view.right, y + rh),
                &rec.message,
                &info.font,
                fg,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            if !designing && info.focused && row == self.item_index {
                c.frame_rect(r, Color::GRAY);
            }
        }
        c.set_clip(old_clip);
        if b > 0 {
            c.frame_rect(Rect::new(0, 0, w, h), Color::System(SystemColor::BtnShadow));
        }
    }
}

crate::published! {
    impl LogView {
        @base ctl;
        MaxRecords: Int (max_records, set_max_records);
        MinLevel: Ident { get(s) s.min_level; set(s, v) s.set_min_level(v); }
        Filter: Str { get(s) s.filter.clone(); set(s, v) s.set_filter(v); }
        SearchText: Str { get(s) s.search_text.clone(); set(s, v) s.set_search_text(v); }
        MatchCase: Bool (match_case, set_match_case);
        FollowTail: Bool (follow_tail, set_follow_tail);
        ShowTime: Bool (show_time, set_show_time);
        ShowLevel: Bool (show_level, set_show_level);
        ShowSource: Bool (show_source, set_show_source);
        TimeFormat: Str (time_format, set_time_format);
        SourceWidth: Int (source_width, set_source_width);
        RowHeight: Int (row_height, set_row_height);
        BorderStyle: Ident { get(s) s.ctl.border_style(); set(s, v) s.ctl.set_border_style(v); }
        OnFilterRecord: Event (on_filter_record);
        OnRecordDblClick: Event (on_record_dbl_click);
        OnSelectionChange: Event (on_selection_change);
        OnRecordsAdded: Event (on_records_added);
    }
}

// ---------------------------------------------------------------------------
// LogSink
// ---------------------------------------------------------------------------

struct Pending {
    time: DateTime,
    level: LogLevel,
    source: String,
    message: String,
}

struct SinkInner {
    pending: Mutex<VecDeque<Pending>>,
    scheduled: AtomicBool,
    sender: AppSender,
    target: ComponentId,
}

/// Records from any thread to a [`LogView`]: `Clone + Send + Sync`.
/// Records are stamped when sent and delivered on the UI thread in
/// batches, at most once per message cycle.  Records sent after the view
/// is destroyed are dropped.
#[derive(Clone)]
pub struct LogSink {
    inner: Arc<SinkInner>,
}

impl std::fmt::Debug for LogSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "LogSink({:?})", self.inner.target)
    }
}

/// At most this many records wait for the UI thread (the oldest go).
const MAX_PENDING: usize = 100_000;

impl LogSink {
    /// A sink delivering to the `LogView` `view` of `app`.
    pub fn new(app: &App, view: ComponentId) -> LogSink {
        LogSink {
            inner: Arc::new(SinkInner {
                pending: Mutex::new(VecDeque::new()),
                scheduled: AtomicBool::new(false),
                sender: app.sender(),
                target: view,
            }),
        }
    }
    /// The view records go to.
    pub fn target(&self) -> ComponentId {
        self.inner.target
    }
    /// Sends a record, stamped now.
    pub fn send(&self, level: LogLevel, source: impl Into<String>, message: impl Into<String>) {
        {
            let mut p = self.inner.pending.lock().unwrap_or_else(|e| e.into_inner());
            if p.len() >= MAX_PENDING {
                p.pop_front();
            }
            p.push_back(Pending {
                time: DateTime::now(),
                level,
                source: source.into(),
                message: message.into(),
            });
        }
        self.schedule();
    }
    fn schedule(&self) {
        if !self.inner.scheduled.swap(true, Ordering::AcqRel) {
            let inner = self.inner.clone();
            self.inner.sender.queue(move |app| deliver(app, &inner));
        }
    }
    pub fn trace(&self, source: &str, message: impl Into<String>) {
        self.send(LogLevel::Trace, source, message)
    }
    pub fn debug(&self, source: &str, message: impl Into<String>) {
        self.send(LogLevel::Debug, source, message)
    }
    pub fn info(&self, source: &str, message: impl Into<String>) {
        self.send(LogLevel::Info, source, message)
    }
    pub fn warning(&self, source: &str, message: impl Into<String>) {
        self.send(LogLevel::Warning, source, message)
    }
    pub fn error(&self, source: &str, message: impl Into<String>) {
        self.send(LogLevel::Error, source, message)
    }
}

fn deliver(app: &mut App, inner: &Arc<SinkInner>) {
    inner.scheduled.store(false, Ordering::Release);
    let batch = std::mem::take(&mut *inner.pending.lock().unwrap_or_else(|e| e.into_inner()));
    if batch.is_empty() {
        return;
    }
    let target = inner.target;
    let mut batch = Some(batch);
    let done = app.with_taken_as::<LogView, _>(target, |app, v| {
        for p in batch.take().unwrap_or_default() {
            v.push(app, p.time, p.level, p.source, p.message);
        }
        v.added(app, true);
    });
    if done.is_none()
        && app.exists(target)
        && let Some(mut b) = batch
    {
        // The view is busy in one of its own handlers: try again next cycle.
        let mut p = inner.pending.lock().unwrap_or_else(|e| e.into_inner());
        b.append(&mut p);
        *p = b;
        drop(p);
        LogSink {
            inner: inner.clone(),
        }
        .schedule();
    }
}

// ---------------------------------------------------------------------------
// `log` crate adapter
// ---------------------------------------------------------------------------

#[cfg(feature = "log-view-log")]
impl From<log::Level> for LogLevel {
    fn from(l: log::Level) -> Self {
        match l {
            log::Level::Trace => LogLevel::Trace,
            log::Level::Debug => LogLevel::Debug,
            log::Level::Info => LogLevel::Info,
            log::Level::Warn => LogLevel::Warning,
            log::Level::Error => LogLevel::Error,
        }
    }
}

/// The `log` crate the adapter is built with (for programs and tests
/// without their own dependency on it).
#[cfg(feature = "log-view-log")]
#[doc(hidden)]
pub use log;

/// A `log::Log` that sends every record up to `max_level` to a
/// [`LogSink`] (the source column is the record's target).
#[cfg(feature = "log-view-log")]
#[derive(Debug)]
pub struct LogViewLogger {
    sink: LogSink,
    max_level: log::LevelFilter,
}

#[cfg(feature = "log-view-log")]
impl LogViewLogger {
    pub fn new(sink: LogSink, max_level: log::LevelFilter) -> Self {
        LogViewLogger { sink, max_level }
    }
}

#[cfg(feature = "log-view-log")]
impl log::Log for LogViewLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= self.max_level
    }
    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            self.sink.send(
                record.level().into(),
                record.target(),
                record.args().to_string(),
            );
        }
    }
    fn flush(&self) {}
}

/// Installs the `log` crate's global logger: records up to `max_level`
/// show in the `LogView` `view`.  Fails when a logger is already set.
#[cfg(feature = "log-view-log")]
pub fn init_logger(
    app: &App,
    view: ComponentId,
    max_level: log::LevelFilter,
) -> Result<(), log::SetLoggerError> {
    log::set_boxed_logger(Box::new(LogViewLogger::new(
        LogSink::new(app, view),
        max_level,
    )))?;
    log::set_max_level(max_level);
    Ok(())
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<LogView>();
    crate::event::register_args_type::<LogFilterArgs>("ccl::logview::LogFilterArgs");
    crate::event::register_args_type::<LogRecordArgs>("ccl::logview::LogRecordArgs");
}
