//! `Gantt`: tasks on a timeline (a project plan, a release schedule):
//! a bar per task from its start to its finish with its progress,
//! milestones as diamonds, dependency arrows from a task's finish to the
//! next one's start, a task column, a two-row date header by zoom (days,
//! weeks, months), weekends shaded, a line at today.  Tasks are selected
//! with a click or the arrow keys, moved by dragging their bar and
//! resized by dragging either end (days snap), `OnTaskChange` may refuse.
//!
//! ```text
//! object Gantt1: Gantt
//!   Zoom = gzWeek
//!   Tasks = <
//!     item
//!       Name = 'design'
//!       Caption = 'Design'
//!       Start = '2026-10-05'
//!       Finish = '2026-10-16'
//!       Progress = 100
//!     end
//!     item
//!       Name = 'build'
//!       Caption = 'Build'
//!       Start = '2026-10-19'
//!       Finish = '2026-11-06'
//!       Progress = 40
//!       DependsOn = 'design'
//!     end>
//! end
//! ```
//!
//! Dates stream as `yyyy-mm-dd`; `Finish` is the task's last day (a task
//! from Monday to Friday covers five days).  A milestone sits at its
//! `Start`.

use crate::app::App;
use crate::collection::{Collection, CollectionItem};
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::datetime::{Date, MONTH_NAMES};
use crate::event::Event;
use crate::graphics::{Canvas, FillRule, PenStyle, PointF, TextMetrics, round_rect_path};
use crate::messages::*;
use crate::types::*;

use super::{data_color, grid_color, muted_text_color};

crate::ccl_enum! {
    /// `GanttZoom`: how much time a pixel shows.
    #[derive(Default)]
    pub enum GanttZoom {
        Day => "gzDay",
        #[default]
        Week => "gzWeek",
        Month => "gzMonth",
    }
}

impl GanttZoom {
    /// Pixels per day.
    pub fn day_width(self) -> f64 {
        match self {
            GanttZoom::Day => 32.0,
            GanttZoom::Week => 14.0,
            GanttZoom::Month => 4.0,
        }
    }
    fn finer(self) -> GanttZoom {
        match self {
            GanttZoom::Month => GanttZoom::Week,
            _ => GanttZoom::Day,
        }
    }
    fn coarser(self) -> GanttZoom {
        match self {
            GanttZoom::Day => GanttZoom::Week,
            _ => GanttZoom::Month,
        }
    }
}

/// A task of a [`Gantt`].
#[derive(Clone, Debug, PartialEq)]
pub struct GanttTask {
    /// What other tasks' `DependsOn` names it by.
    pub name: String,
    /// What is shown (the name when empty).
    pub caption: String,
    pub start: Date,
    /// The last day (inclusive).
    pub finish: Date,
    /// Done, 0 to 100.
    pub progress: i32,
    /// `clDefault`: the group's data color.
    pub color: Color,
    pub milestone: bool,
    /// Tasks of a group share a color.
    pub group: String,
    /// The tasks this one follows: names (or indexes) separated by commas.
    pub depends_on: String,
    pub hint: String,
}

impl Default for GanttTask {
    fn default() -> Self {
        let d = Date::today();
        GanttTask {
            name: String::new(),
            caption: String::new(),
            start: d,
            finish: d.add_days(4),
            progress: 0,
            color: Color::DEFAULT,
            milestone: false,
            group: String::new(),
            depends_on: String::new(),
            hint: String::new(),
        }
    }
}

impl GanttTask {
    pub fn new(caption: impl Into<String>, start: Date, finish: Date) -> Self {
        GanttTask {
            caption: caption.into(),
            start,
            finish: finish.max(start),
            ..Default::default()
        }
    }
    /// The caption, else the name.
    pub fn title(&self) -> &str {
        if self.caption.is_empty() {
            &self.name
        } else {
            &self.caption
        }
    }
    /// Days covered (a milestone: 0).
    pub fn duration(&self) -> i64 {
        if self.milestone {
            0
        } else {
            self.finish.days() - self.start.days() + 1
        }
    }
}

impl CollectionItem for GanttTask {
    fn display_name(&self) -> String {
        let t = self.title();
        if t.is_empty() {
            "Task".into()
        } else {
            t.to_string()
        }
    }
}

/// `yyyy-mm-dd` (or anything [`crate::datetime::parse`] reads).
pub fn parse_date(s: &str) -> Option<Date> {
    let t = s.trim();
    let parts: Vec<&str> = t.split(['-', '/']).collect();
    if parts.len() == 3 && parts[0].len() == 4 {
        return Date::new(
            parts[0].parse().ok()?,
            parts[1].parse().ok()?,
            parts[2].parse().ok()?,
        );
    }
    crate::datetime::parse(t, true).map(|d| d.date)
}

crate::published! {
    impl GanttTask {
        Name: Str (name);
        Caption: Str (caption);
        Start: Str { get(s) s.start.to_string(); set(s, v) { if let Some(d) = parse_date(&v) { s.start = d; } }; }
        Finish: Str { get(s) s.finish.to_string(); set(s, v) { if let Some(d) = parse_date(&v) { s.finish = d; } }; }
        Progress: Int { get(s) s.progress; set(s, v) { let v: i64 = v; s.progress = v.clamp(0, 100) as i32; }; }
        Color: Color (color);
        Milestone: Bool (milestone);
        Group: Str (group);
        DependsOn: Str (depends_on);
        Hint: Str (hint);
    }
}

/// `OnTaskClick`, `OnSelectTask`: the task (-1: none).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GanttTaskArgs {
    pub index: i32,
}

/// `OnTaskChange`: a drag (or Ctrl+arrow) moved or resized task `index`
/// to `start`..`finish`; clear `allow` to keep it as it was.
#[derive(Clone, Debug, PartialEq)]
pub struct GanttTaskChangeArgs {
    pub index: i32,
    pub start: Date,
    pub finish: Date,
    pub allow: bool,
}

/// What part of a task a point is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GanttPart {
    /// The bar (dragging moves the task), or a milestone's diamond.
    Body,
    /// Its start edge (dragging changes `Start`).
    StartEdge,
    /// Its finish edge (dragging changes `Finish`).
    FinishEdge,
    /// The row, beside the bar.
    Row,
    /// The task column.
    Name,
}

/// A drag under way.
#[derive(Clone, Debug, PartialEq)]
enum Drag {
    Task {
        index: usize,
        part: GanttPart,
        x0: i32,
        start: Date,
        finish: Date,
        moved: bool,
    },
    /// Panning the timeline (dragging empty space).
    Pan { x0: i32, y0: i32, sx: i32, sy: i32 },
}

/// The places of a gantt's parts for a size.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GanttLayout {
    /// The task column (header included).
    pub names: Rect,
    /// The timeline's date header.
    pub header: Rect,
    /// The rows' area right of the task column.
    pub body: Rect,
    pub row_height: i32,
    /// On a character grid a row is a cell high and bars fill it.
    pub cell_rows: bool,
}

/// `Gantt`.
#[derive(Debug)]
pub struct Gantt {
    pub ctl: ControlBase,
    tasks: Collection<GanttTask>,
    pub(crate) zoom: GanttZoom,
    pub(crate) row_height: i32,
    pub(crate) task_column_width: i32,
    pub(crate) show_today: bool,
    pub(crate) show_weekends: bool,
    pub(crate) show_dependencies: bool,
    pub(crate) read_only: bool,
    today: Option<Date>,
    selected: Option<usize>,
    /// Scroll offsets in pixels.
    scroll_x: i32,
    scroll_y: i32,
    drag: Option<Drag>,
    hot: Option<(usize, GanttPart)>,
    pub on_task_change: Event<GanttTaskChangeArgs>,
    pub on_task_click: Event<GanttTaskArgs>,
    pub on_select_task: Event<GanttTaskArgs>,
    pub on_zoom_change: Event<()>,
}

impl Default for Gantt {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(560, 240);
        ctl.tab_stop = true;
        Gantt {
            ctl,
            tasks: Collection::new(),
            zoom: GanttZoom::Week,
            row_height: 30,
            task_column_width: 150,
            show_today: true,
            show_weekends: true,
            show_dependencies: true,
            read_only: false,
            today: None,
            selected: None,
            scroll_x: 0,
            scroll_y: 0,
            drag: None,
            hot: None,
            on_task_change: Event::new(),
            on_task_click: Event::new(),
            on_select_task: Event::new(),
            on_zoom_change: Event::new(),
        }
    }
}

/// Within this many pixels of a bar's end, a drag resizes.
const EDGE: i32 = 5;
/// The drawn scroll bars' thickness.
const BAR: i32 = 6;

/// The designer's sample: a small project around `today`.
fn sample(today: Date) -> Vec<GanttTask> {
    let monday = today.add_days(-(((today.weekday() + 6) % 7) as i64));
    let t = |name: &str, cap: &str, s: i64, f: i64, p: i32, g: &str, dep: &str| GanttTask {
        name: name.into(),
        caption: cap.into(),
        start: monday.add_days(s),
        finish: monday.add_days(f),
        progress: p,
        group: g.into(),
        depends_on: dep.into(),
        ..Default::default()
    };
    let mut v = vec![
        t("research", "Research", -10, -6, 100, "Plan", ""),
        t("design", "Design", -5, 2, 70, "Plan", "research"),
        t("build", "Build", 3, 14, 20, "Build", "design"),
        t("test", "Test", 12, 18, 0, "Build", "build"),
        t("docs", "Docs", 7, 17, 10, "Ship", "design"),
    ];
    let mut m = t("release", "Release", 21, 21, 0, "Ship", "test, docs");
    m.milestone = true;
    v.push(m);
    v
}

impl Gantt {
    crate::property! {
        /// `RowHeight`.
        row_height, set_row_height: i32 => Dirty::PAINT;
        /// `TaskColumnWidth`: the task names' column (0 hides it).
        task_column_width, set_task_column_width: i32 => Dirty::PAINT;
        /// `ShowToday`: a line at today's date.
        show_today, set_show_today: bool => Dirty::PAINT;
        /// `ShowWeekends`: Saturdays and Sundays shaded (day and week zoom).
        show_weekends, set_show_weekends: bool => Dirty::PAINT;
        /// `ShowDependencies`: arrows from a task to those that follow it.
        show_dependencies, set_show_dependencies: bool => Dirty::PAINT;
        /// `ReadOnly`: tasks cannot be dragged.
        read_only, set_read_only: bool;
    }
    pub fn tasks(&self) -> &Collection<GanttTask> {
        &self.tasks
    }
    pub fn tasks_mut(&mut self) -> &mut Collection<GanttTask> {
        self.ctl.invalidate();
        &mut self.tasks
    }
    /// Adds a task; its index.
    pub fn add_task(&mut self, task: GanttTask) -> usize {
        self.tasks_mut().push(task)
    }
    /// `Zoom`.
    pub fn zoom(&self) -> GanttZoom {
        self.zoom
    }
    /// Sets the zoom, keeping the date in the middle of the view there.
    pub fn set_zoom(&mut self, z: GanttZoom) {
        if z == self.zoom {
            return;
        }
        let view_w = self.view_width_for(self.ctl.width());
        let mid = (self.scroll_x as f64 + view_w as f64 / 2.0) / self.zoom.day_width();
        let old_origin = self.origin().days();
        self.zoom = z;
        let shift = (old_origin - self.origin().days()) as f64;
        self.scroll_x = ((mid + shift) * z.day_width() - view_w as f64 / 2.0).round() as i32;
        self.clamp_scroll();
        self.ctl.invalidate();
    }
    /// `Today`: the date the today line marks (the system's when `None`).
    pub fn today(&self) -> Date {
        self.today.unwrap_or_else(Date::today)
    }
    pub fn set_today(&mut self, d: Option<Date>) {
        self.today = d;
        self.ctl.invalidate();
    }
    /// `ItemIndex`: the selected task.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }
    /// Selects a task from code (no event); scrolls it into view.
    pub fn set_selected(&mut self, i: Option<usize>) {
        self.selected = i.filter(|i| *i < self.tasks.len());
        if let Some(i) = self.selected {
            self.make_visible(i);
        }
        self.ctl.invalidate();
    }
    /// The scroll offsets (pixels).
    pub fn scroll_pos(&self) -> (i32, i32) {
        (self.scroll_x, self.scroll_y)
    }
    pub fn set_scroll_pos(&mut self, x: i32, y: i32) {
        self.scroll_x = x;
        self.scroll_y = y;
        self.clamp_scroll();
        self.ctl.invalidate();
    }
    fn shows_sample(&self) -> bool {
        self.tasks.is_empty() && self.ctl.base.is_designing()
    }
    /// The tasks drawn: the data, or the designer's sample; with a drag's
    /// preview applied.
    pub(crate) fn view(&self) -> Vec<GanttTask> {
        let mut v: Vec<GanttTask> = if self.shows_sample() {
            sample(self.today())
        } else {
            self.tasks.iter().cloned().collect()
        };
        if let Some(Drag::Task {
            index,
            start,
            finish,
            ..
        }) = &self.drag
            && let Some(t) = v.get_mut(*index)
        {
            t.start = *start;
            t.finish = *finish;
        }
        v
    }
    /// The first day of the timeline: before the earliest task (or
    /// today), on a week's Monday or a month's first day.
    pub fn origin(&self) -> Date {
        let tasks = self.view_raw();
        let first = tasks
            .iter()
            .map(|t| t.start)
            .min()
            .unwrap_or_else(|| self.today())
            .min(self.today());
        match self.zoom {
            GanttZoom::Day => first.add_days(-2),
            GanttZoom::Week => {
                let d = first.add_days(-7);
                d.add_days(-(((d.weekday() + 6) % 7) as i64))
            }
            GanttZoom::Month => {
                let d = first.add_months(-1);
                Date { day: 1, ..d }
            }
        }
    }
    /// The day after the timeline's last.
    fn end(&self) -> Date {
        let tasks = self.view_raw();
        let last = tasks
            .iter()
            .map(|t| if t.milestone { t.start } else { t.finish })
            .max()
            .unwrap_or_else(|| self.today())
            .max(self.today());
        match self.zoom {
            GanttZoom::Day => last.add_days(4),
            GanttZoom::Week => last.add_days(10),
            GanttZoom::Month => Date {
                day: 1,
                ..last.add_months(2)
            },
        }
    }
    /// The tasks without a drag preview (the timeline's extent does not
    /// follow a drag).
    fn view_raw(&self) -> Vec<GanttTask> {
        if self.shows_sample() {
            sample(self.today())
        } else {
            self.tasks.iter().cloned().collect()
        }
    }
    /// The timeline's width in pixels.
    pub fn content_width(&self) -> i32 {
        ((self.end().days() - self.origin().days()) as f64 * self.zoom.day_width()).ceil() as i32
    }
    fn content_height(&self) -> i32 {
        self.view_raw().len() as i32 * self.row_height.max(8)
    }
    fn header_height(m: &dyn TextMetrics, font: &Font) -> i32 {
        if let Some(cell) = m.character_cell().filter(|_| m.whole_cells()) {
            return 2 * cell.cy;
        }
        2 * (m.text_height(font) + 8)
    }
    fn view_width_for(&self, w: i32) -> i32 {
        (w - self.task_column_width.max(0) - 1).max(0)
    }
    /// The parts' places at client size `w` x `h`.
    pub fn layout_with(&self, m: &dyn TextMetrics, font: &Font, w: i32, h: i32) -> GanttLayout {
        let hh = Self::header_height(m, font);
        let tw = self.task_column_width.max(0).min(w);
        let left = if tw > 0 { tw + 1 } else { 0 };
        let cell = m.character_cell().filter(|_| m.whole_cells());
        let row_height = match cell {
            Some(c) => {
                let rows = ((self.row_height.max(8) + c.cy / 2) / c.cy).max(1);
                // A terminal with room to spare gives a few tasks more cells each (up to three).
                let tasks = self.view_raw().len() as i32;
                let room = if tasks > 0 {
                    (h - hh) / c.cy / tasks
                } else {
                    0
                };
                rows.max(room.min(3)) * c.cy
            }
            None => self.row_height.max(8),
        };
        GanttLayout {
            names: Rect::new(0, 0, tw, h),
            header: Rect::new(left, 0, w, hh),
            body: Rect::new(left, hh, w, h),
            row_height,
            cell_rows: cell.is_some(),
        }
    }
    pub fn layout(&self, app: &App) -> GanttLayout {
        let font = app.effective_font(self.ctl.base.id());
        self.layout_with(app.metrics(), &font, self.ctl.width(), self.ctl.height())
    }
    fn body_height(&self) -> i32 {
        // The header's height without metrics: a fair guess for clamping.
        (self.ctl.height() - 2 * (16 + 8)).max(0)
    }
    fn clamp_scroll(&mut self) {
        let max_x = (self.content_width() - self.view_width_for(self.ctl.width())).max(0);
        let max_y = (self.content_height() - self.body_height()).max(0);
        self.scroll_x = self.scroll_x.clamp(0, max_x);
        self.scroll_y = self.scroll_y.clamp(0, max_y);
    }
    /// The x of the start of `d` in client coordinates for `layout`.
    pub fn date_x(&self, l: &GanttLayout, d: Date) -> f64 {
        l.body.left as f64 + (d.days() - self.origin().days()) as f64 * self.zoom.day_width()
            - self.scroll_x as f64
    }
    /// The date at client x.
    pub fn date_at(&self, l: &GanttLayout, x: i32) -> Date {
        let days =
            ((x - l.body.left + self.scroll_x) as f64 / self.zoom.day_width()).floor() as i64;
        self.origin().add_days(days)
    }
    /// The rectangle of row `i` (both columns).
    pub fn row_rect(&self, l: &GanttLayout, i: usize) -> Rect {
        let top = l.body.top + i as i32 * l.row_height - self.scroll_y;
        Rect::new(0, top, l.body.right, top + l.row_height)
    }
    /// The bar of task `t` in row `i` (a milestone: its diamond's box).
    pub fn bar_rect(&self, l: &GanttLayout, i: usize, t: &GanttTask) -> Rect {
        let row = self.row_rect(l, i);
        let bh = if l.cell_rows {
            l.row_height
        } else {
            (l.row_height - 12).clamp(6, 22)
        };
        let top = row.top + (l.row_height - bh) / 2;
        if t.milestone {
            let x = self.date_x(l, t.start).round() as i32;
            let s = bh + 2;
            return Rect::bounds(x - s / 2, top - 1, s, s);
        }
        let x0 = self.date_x(l, t.start).round() as i32;
        let x1 = self.date_x(l, t.finish.add_days(1)).round() as i32;
        Rect::new(x0, top, x1.max(x0 + 3), top + bh)
    }
    /// The task and part at a client point.
    pub fn hit_test(&self, app: &App, x: i32, y: i32) -> Option<(usize, GanttPart)> {
        let l = self.layout(app);
        let p = Point::new(x, y);
        if y < l.body.top {
            return None;
        }
        let tasks = self.view();
        let i = ((y - l.body.top + self.scroll_y) / l.row_height) as usize;
        let t = tasks.get(i)?;
        if x < l.names.right {
            return Some((i, GanttPart::Name));
        }
        if x < l.body.left {
            return None;
        }
        let b = self.bar_rect(&l, i, t);
        if t.milestone {
            return Some((
                i,
                if b.inflate(2, 2).contains(p) {
                    GanttPart::Body
                } else {
                    GanttPart::Row
                },
            ));
        }
        let near = b.inflate(EDGE, 0);
        if y >= b.top - 2 && y < b.bottom + 2 && near.contains(Point::new(x, b.top)) {
            // The ends: a narrow bar keeps a middle to move it by.
            let edge = EDGE.min(b.width() / 3).max(2);
            if x < b.left + edge {
                return Some((i, GanttPart::StartEdge));
            }
            if x >= b.right - edge {
                return Some((i, GanttPart::FinishEdge));
            }
            return Some((i, GanttPart::Body));
        }
        Some((i, GanttPart::Row))
    }
    /// The task at a client point.
    pub fn task_at(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        self.hit_test(app, x, y).map(|h| h.0)
    }
    /// Scrolls task `i` into view (its row, and its bar's start).
    pub fn make_visible(&mut self, i: usize) {
        let rh = self.row_height.max(8);
        let top = i as i32 * rh;
        let bh = self.body_height();
        if top < self.scroll_y {
            self.scroll_y = top;
        } else if top + rh > self.scroll_y + bh {
            self.scroll_y = top + rh - bh;
        }
        if let Some(t) = self.tasks.get(i) {
            let vw = self.view_width_for(self.ctl.width());
            let x0 =
                ((t.start.days() - self.origin().days()) as f64 * self.zoom.day_width()) as i32;
            let x1 = ((t.finish.days() + 1 - self.origin().days()) as f64 * self.zoom.day_width())
                as i32;
            if x0 < self.scroll_x + 8 {
                self.scroll_x = x0 - 24;
            } else if x1.min(x0 + vw - 48) > self.scroll_x + vw - 8 {
                self.scroll_x = x1.min(x0 + vw - 48) - vw + 24;
            }
        }
        self.clamp_scroll();
    }
    /// The indexes task `i` depends on.
    pub fn predecessors(&self, i: usize) -> Vec<usize> {
        deps(&self.view_raw(), i)
    }
    /// Selects task `i` as a click does: `OnSelectTask` when it changed.
    pub fn select_task(&mut self, app: &mut App, i: usize) {
        if i >= self.tasks.len() || self.selected == Some(i) {
            return;
        }
        self.selected = Some(i);
        self.make_visible(i);
        self.ctl.invalidate();
        let mut a = GanttTaskArgs { index: i as i32 };
        crate::fire!(self.on_select_task, app, self, &mut a);
    }
    /// Moves or resizes task `i` to `start`..`finish` after `OnTaskChange`
    /// allows it; whether it changed.
    pub fn change_task(&mut self, app: &mut App, i: usize, start: Date, finish: Date) -> bool {
        let Some(t) = self.tasks.get(i) else {
            return false;
        };
        let finish = if t.milestone {
            start
        } else {
            finish.max(start)
        };
        if t.start == start && t.finish == finish {
            return false;
        }
        let mut a = GanttTaskChangeArgs {
            index: i as i32,
            start,
            finish,
            allow: true,
        };
        crate::fire!(self.on_task_change, app, self, &mut a);
        if !a.allow {
            self.ctl.invalidate();
            return false;
        }
        if let Some(t) = self.tasks.get_mut(i) {
            t.start = a.start;
            t.finish = if t.milestone {
                a.start
            } else {
                a.finish.max(a.start)
            };
        }
        self.ctl.invalidate();
        true
    }
    /// The hint line for task `i`: caption, dates, progress.
    pub fn task_text(&self, i: usize) -> String {
        let tasks = self.view();
        let Some(t) = tasks.get(i) else {
            return String::new();
        };
        if t.milestone {
            return format!("{}: milestone, {}", t.title(), date_label(t.start));
        }
        format!(
            "{}: {} – {}, {} days, {}% done",
            t.title(),
            date_label(t.start),
            date_label(t.finish),
            t.duration(),
            t.progress
        )
    }
    fn set_hot(&mut self, app: &mut App, hot: Option<(usize, GanttPart)>) {
        if hot == self.hot {
            return;
        }
        let task_changed = hot.map(|h| h.0) != self.hot.map(|h| h.0);
        self.hot = hot;
        self.ctl.invalidate();
        let cursor = match hot {
            Some((_, GanttPart::StartEdge | GanttPart::FinishEdge)) if !self.read_only => {
                Cursor::SizeWE
            }
            Some((_, GanttPart::Body)) if !self.read_only => Cursor::SizeAll,
            _ => Cursor::Default,
        };
        if self.ctl.cursor() != cursor {
            self.ctl.set_cursor(cursor);
        }
        if task_changed {
            let t = hot.map(|h| self.task_text(h.0)).unwrap_or_default();
            app.set_hint(&t);
        }
    }
    /// Where the today pill goes: centered on today in the header's date
    /// row (`None`: today not in view or not shown).
    fn today_pill(
        &self,
        c: &dyn TextMetrics,
        l: &GanttLayout,
        font: &Font,
        w: i32,
    ) -> Option<Rect> {
        let today = self.today();
        if !self.show_today || today < self.origin() {
            return None;
        }
        let x = (self.date_x(l, today) + self.zoom.day_width() / 2.0).round() as i32;
        if x < l.body.left || x >= w {
            return None;
        }
        let (tw, th) = (c.text_width("Today", font), c.text_height(font) + 4);
        let half = l.header.top + l.header.height() / 2;
        let top = half + (l.header.bottom - half - th) / 2;
        Some(Rect::bounds(
            (x - tw / 2 - 8).clamp(l.body.left, (w - tw - 16).max(l.body.left)),
            top,
            tw + 16,
            th,
        ))
    }
    fn zoom_by(&mut self, app: &mut App, finer: bool) {
        let z = if finer {
            self.zoom.finer()
        } else {
            self.zoom.coarser()
        };
        if z != self.zoom {
            self.set_zoom(z);
            crate::fire!(self.on_zoom_change, app, self, &mut ());
        }
    }
}

/// The indexes `tasks[i]` depends on.
/// Where a dependency arrow from bar `a` to bar `b` leaves `a`: out of
/// its end, down (or up) from its edge, so that the label right of it
/// stays clear.
fn arrow_x(a: Rect, b: Rect) -> f64 {
    let bx = b.left as f64 - 0.5;
    let mut ax = (a.right as f64 - 6.0)
        .max((a.left + a.right) as f64 / 2.0)
        .round();
    // A follower starting right at the end: leave further in, so that the
    // arrow is an L, not a hook.
    if bx - 8.0 < ax && bx - 8.0 >= a.left as f64 + 3.0 {
        ax = (bx - 8.0).floor();
    }
    ax + 0.5
}

/// Where the arrows into bar `i` (`b`) start running along its row: a
/// label left of the bar goes left of that.
fn arrows_in_from(gantt: &Gantt, l: &GanttLayout, tasks: &[GanttTask], i: usize, b: Rect) -> i32 {
    if !gantt.show_dependencies {
        return b.left;
    }
    deps(tasks, i)
        .into_iter()
        .map(|p| {
            let ax = arrow_x(gantt.bar_rect(l, p, &tasks[p]), b);
            // Straight down, then along the row; else round the back,
            // from 10 pixels before the bar.
            if b.left as f64 - 8.5 >= ax {
                ax.floor() as i32
            } else {
                b.left - 11
            }
        })
        .fold(b.left, i32::min)
}

fn deps(tasks: &[GanttTask], i: usize) -> Vec<usize> {
    let Some(t) = tasks.get(i) else {
        return Vec::new();
    };
    t.depends_on
        .split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter_map(|s| {
            tasks
                .iter()
                .position(|o| o.name.eq_ignore_ascii_case(s))
                .or_else(|| s.parse::<usize>().ok().filter(|k| *k < tasks.len()))
        })
        .filter(|k| *k != i)
        .collect()
}

fn date_label(d: Date) -> String {
    format!(
        "{} {} {}",
        &MONTH_NAMES[(d.month - 1) as usize][..3],
        d.day,
        d.year
    )
}

crate::impl_component!(Gantt, class = "Gantt", control = ctl);
impl Component for Gantt {}

impl Control for Gantt {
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
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
        )
    }
    fn resize(&mut self, app: &mut App) {
        self.clamp_scroll();
        if !self.ctl.base.is_loading() {
            crate::fire!(self.ctl.on_resize, app, self, &mut ());
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        let hit = self
            .hit_test(app, args.x, args.y)
            .filter(|_| !self.shows_sample());
        if let Some((i, part)) = hit {
            self.select_task(app, i);
            if matches!(
                part,
                GanttPart::Body | GanttPart::StartEdge | GanttPart::FinishEdge
            ) && !self.read_only
            {
                let Some(t) = self.tasks.get(i) else { return };
                self.drag = Some(Drag::Task {
                    index: i,
                    part,
                    x0: args.x,
                    start: t.start,
                    finish: t.finish,
                    moved: false,
                });
                return;
            }
        }
        let l = self.layout(app);
        if args.x >= l.body.left && args.y >= l.body.top {
            self.drag = Some(Drag::Pan {
                x0: args.x,
                y0: args.y,
                sx: self.scroll_x,
                sy: self.scroll_y,
            });
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        match self.drag.clone() {
            Some(Drag::Task {
                index,
                part,
                x0,
                moved,
                ..
            }) => {
                let Some(t) = self.tasks.get(index) else {
                    return;
                };
                let days = ((args.x - x0) as f64 / self.zoom.day_width()).round() as i64;
                let (s, f) = (t.start, t.finish);
                let (start, finish) = match part {
                    GanttPart::StartEdge => (s.add_days(days).min(f), f),
                    GanttPart::FinishEdge => (s, f.add_days(days).max(s)),
                    _ => (
                        s.add_days(days),
                        if t.milestone {
                            s.add_days(days)
                        } else {
                            f.add_days(days)
                        },
                    ),
                };
                let moved = moved || (args.x - x0).abs() >= 3;
                self.drag = Some(Drag::Task {
                    index,
                    part,
                    x0,
                    start,
                    finish,
                    moved,
                });
                self.ctl.invalidate();
            }
            Some(Drag::Pan { x0, y0, sx, sy }) => {
                self.set_scroll_pos(sx - (args.x - x0), sy - (args.y - y0));
            }
            None => {
                let hot = self
                    .hit_test(app, args.x, args.y)
                    .filter(|_| !self.shows_sample());
                self.set_hot(app, hot);
            }
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        match self.drag.take() {
            Some(Drag::Task {
                index,
                start,
                finish,
                moved,
                ..
            }) => {
                self.ctl.invalidate();
                if moved && self.change_task(app, index, start, finish) {
                    return;
                }
                if !moved {
                    let mut a = GanttTaskArgs {
                        index: index as i32,
                    };
                    crate::fire!(self.on_task_click, app, self, &mut a);
                }
            }
            Some(Drag::Pan { .. }) | None => {}
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.drag.is_none() {
            self.set_hot(app, None);
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if args.handled {
            return;
        }
        args.handled = true;
        if args.shift.contains(ShiftKey::Ctrl) {
            self.zoom_by(app, args.delta > 0);
        } else if args.shift.contains(ShiftKey::Shift) {
            self.set_scroll_pos(
                self.scroll_x - args.delta.signum() * 3 * self.zoom.day_width().max(8.0) as i32,
                self.scroll_y,
            );
        } else {
            self.set_scroll_pos(
                self.scroll_x,
                self.scroll_y - args.delta.signum() * self.row_height.max(8) * 2,
            );
        }
    }
    fn mouse_wheel_horz(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            args.handled = true;
            self.set_scroll_pos(
                self.scroll_x + args.delta.signum() * 3 * self.zoom.day_width().max(8.0) as i32,
                self.scroll_y,
            );
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let shift = args.shift.contains(ShiftKey::Shift);
        let n = self.tasks.len();
        // Zoom: + and - (main keys and keypad).
        if matches!(key, VirtualKey::OEM_PLUS | VirtualKey(0x6B))
            || matches!(key, VirtualKey::OEM_MINUS | VirtualKey(0x6D))
        {
            args.key = None;
            self.zoom_by(app, matches!(key, VirtualKey::OEM_PLUS | VirtualKey(0x6B)));
            return;
        }
        let step = (7.0 * self.zoom.day_width()).max(28.0) as i32;
        match key {
            VirtualKey::UP
            | VirtualKey::DOWN
            | VirtualKey::HOME
            | VirtualKey::END
            | VirtualKey::PRIOR
            | VirtualKey::NEXT
                if n > 0 =>
            {
                let page = (self.body_height() / self.row_height.max(8)).max(1) as usize;
                let cur = self.selected;
                let to = match (key, cur) {
                    (_, None) => 0,
                    (VirtualKey::UP, Some(c)) => c.saturating_sub(1),
                    (VirtualKey::DOWN, Some(c)) => (c + 1).min(n - 1),
                    (VirtualKey::PRIOR, Some(c)) => c.saturating_sub(page),
                    (VirtualKey::NEXT, Some(c)) => (c + page).min(n - 1),
                    (VirtualKey::HOME, _) => 0,
                    _ => n - 1,
                };
                args.key = None;
                self.select_task(app, to);
            }
            VirtualKey::LEFT | VirtualKey::RIGHT => {
                args.key = None;
                let d: i64 = if key == VirtualKey::LEFT { -1 } else { 1 };
                match self.selected.filter(|_| ctrl && !self.read_only) {
                    // Ctrl+arrow moves the task a day, Ctrl+Shift+arrow
                    // moves its finish.
                    Some(i) => {
                        let Some(t) = self.tasks.get(i).cloned() else {
                            return;
                        };
                        if shift {
                            self.change_task(app, i, t.start, t.finish.add_days(d))
                        } else {
                            self.change_task(app, i, t.start.add_days(d), t.finish.add_days(d))
                        };
                    }
                    None => self.set_scroll_pos(self.scroll_x + d as i32 * step, self.scroll_y),
                }
            }
            VirtualKey::SPACE | VirtualKey::RETURN => {
                if let Some(i) = self.selected {
                    args.key = None;
                    let mut a = GanttTaskArgs { index: i as i32 };
                    crate::fire!(self.on_task_click, app, self, &mut a);
                }
            }
            _ => {}
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        let tasks = self.view();
        let text = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        if c.character_cell().is_some() {
            let mut y = 0;
            for (i, t) in tasks.iter().enumerate() {
                let mark = if self.selected == Some(i) { ">" } else { " " };
                let line = if t.milestone {
                    format!("{mark}{} <> {}", t.title(), t.start)
                } else {
                    format!(
                        "{mark}{} [{} .. {}] {}%",
                        t.title(),
                        t.start,
                        t.finish,
                        t.progress
                    )
                };
                c.text_out(Point::new(0, y), &line, &info.font, text);
                y += c.text_height(&info.font);
            }
            return;
        }
        let hc = crate::visuals::hc();
        let l = self.layout_with(c, &info.font, w, h);
        let muted = if info.enabled {
            muted_text_color()
        } else {
            Color::GRAY_TEXT
        };
        let grid = if hc { Color::GRAY_TEXT } else { grid_color() };
        let mut small = info.font.clone();
        if small.size > 1 {
            small.size -= 1;
        }
        let dw = self.zoom.day_width();
        let origin = self.origin();
        let today = self.today();
        let header_back = if hc {
            Color::WINDOW
        } else {
            crate::graphics::themed_color(
                Color::Rgb(0xF7, 0xF7, 0xF6),
                info.color,
                Color::WINDOW_TEXT,
                0.04,
            )
        };
        let accent = if hc { Color::HIGHLIGHT } else { Color::ACCENT };
        let sel_back = if hc {
            Color::HIGHLIGHT
        } else {
            crate::visuals::mix(info.color, Color::ACCENT, 0.12)
        };

        // ---- the timeline: weekends, grid, header ----
        let saved = crate::graphics::save_state(c);
        crate::graphics::intersect_clip_rect(c, Rect::new(l.body.left, 0, w, h));
        let first_day = self.date_at(&l, l.body.left);
        let last_day = self.date_at(&l, w).add_days(1);
        if self.show_weekends && self.zoom != GanttZoom::Month && !hc {
            let shade = crate::graphics::themed_color(
                Color::Rgb(0xF3, 0xF3, 0xF2),
                info.color,
                Color::WINDOW_TEXT,
                0.035,
            );
            let mut d = first_day;
            while d <= last_day {
                if d.weekday() == 0 || d.weekday() == 6 {
                    let x0 = self.date_x(&l, d).round() as i32;
                    let x1 = self.date_x(&l, d.add_days(1)).round() as i32;
                    c.fill_rect(Rect::new(x0, l.body.top, x1, h), shade);
                }
                d = d.add_days(1);
            }
        }
        c.fill_rect(l.header, header_back);
        let half = l.header.top + l.header.height() / 2;
        // Units of the lower and upper header rows.
        let units = |upper: bool| -> Vec<(Date, Date, String)> {
            let mut out = Vec::new();
            match (self.zoom, upper) {
                (GanttZoom::Day, false) => {
                    let mut d = first_day;
                    while d <= last_day {
                        let wd = ["S", "M", "T", "W", "T", "F", "S"][d.weekday() as usize];
                        out.push((d, d.add_days(1), format!("{wd} {}", d.day)));
                        d = d.add_days(1);
                    }
                }
                (GanttZoom::Week, false) => {
                    let mut d = first_day.add_days(-(((first_day.weekday() + 6) % 7) as i64));
                    while d <= last_day {
                        out.push((
                            d,
                            d.add_days(7),
                            format!("{} {}", &MONTH_NAMES[(d.month - 1) as usize][..3], d.day),
                        ));
                        d = d.add_days(7);
                    }
                }
                (GanttZoom::Month, false) | (GanttZoom::Day | GanttZoom::Week, true) => {
                    let mut d = Date {
                        day: 1,
                        ..first_day
                    };
                    while d <= last_day {
                        let next = d.add_months(1);
                        let name = if self.zoom == GanttZoom::Month {
                            MONTH_NAMES[(d.month - 1) as usize][..3].to_string()
                        } else {
                            format!("{} {}", MONTH_NAMES[(d.month - 1) as usize], d.year)
                        };
                        out.push((d, next, name));
                        d = next;
                    }
                }
                (GanttZoom::Month, true) => {
                    let mut d = Date {
                        year: first_day.year,
                        month: 1,
                        day: 1,
                    };
                    while d <= last_day {
                        let next = Date {
                            year: d.year + 1,
                            month: 1,
                            day: 1,
                        };
                        out.push((d, next, d.year.to_string()));
                        d = next;
                    }
                }
            }
            out
        };
        let mut bold = info.font.clone();
        bold.style.include(FontStyle::Bold);
        for (d0, d1, label) in units(true) {
            let (x0, x1) = (
                self.date_x(&l, d0).round() as i32,
                self.date_x(&l, d1).round() as i32,
            );
            c.fill_rect(Rect::new(x0, l.header.top + 4, x0 + 1, half), grid);
            // The label stays in view while its unit is.
            let lx = x0.max(l.body.left) + 6;
            if lx + c.text_width(&label, &bold) < x1 - 2 || x0 >= l.body.left {
                c.text_rect(
                    Rect::new(lx, l.header.top, x1 - 2, half),
                    &label,
                    &bold,
                    text,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            }
        }
        let pill = self.today_pill(c, &l, &small, w);
        for (d0, d1, label) in units(false) {
            let (x0, x1) = (
                self.date_x(&l, d0).round() as i32,
                self.date_x(&l, d1).round() as i32,
            );
            // In high contrast the lines stay in the header (system colors
            // only: lines through the rows would shout).
            c.fill_rect(
                Rect::new(x0, half, x0 + 1, if hc { l.header.bottom } else { h }),
                grid,
            );
            let tw = c.text_width(&label, &info.font);
            let lr = Rect::new(
                (x0 + x1) / 2 - tw / 2 - 2,
                half,
                (x0 + x1) / 2 + tw / 2 + 2,
                l.header.bottom,
            );
            // Not a label cut off at either edge, not under the today pill.
            if tw + 4 <= x1 - x0
                && x0 >= l.body.left
                && lr.right <= w
                && pill.is_none_or(|p| lr.right <= p.left || lr.left >= p.right)
            {
                c.text_rect(
                    Rect::new(x0, half, x1, l.header.bottom),
                    &label,
                    &info.font,
                    muted,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
        }
        c.fill_rect(
            Rect::new(l.body.left, l.header.bottom - 1, w, l.header.bottom),
            grid,
        );
        crate::graphics::restore_state(c, saved);

        // ---- rows ----
        let saved = crate::graphics::save_state(c);
        crate::graphics::intersect_clip_rect(c, Rect::new(0, l.body.top, w, h));
        let groups: Vec<&str> = {
            let mut g: Vec<&str> = Vec::new();
            for t in &tasks {
                if !g.contains(&t.group.as_str()) {
                    g.push(t.group.as_str());
                }
            }
            g
        };
        let color_of = |t: &GanttTask| -> Color {
            if t.color != Color::DEFAULT && !hc {
                return t.color;
            }
            data_color(groups.iter().position(|g| *g == t.group).unwrap_or(0))
        };
        let shown = |i: usize| self.selected == Some(i) && !self.shows_sample();
        for (i, _) in tasks.iter().enumerate() {
            let r = self.row_rect(&l, i);
            if r.bottom < l.body.top || r.top > h {
                continue;
            }
            if shown(i) {
                // High contrast: the task column's cell only (a highlight
                // band would hide the highlighted bar).
                c.fill_rect(
                    Rect::new(0, r.top, if hc { l.names.right } else { w }, r.bottom),
                    sel_back,
                );
            }
            c.fill_rect(
                Rect::new(l.body.left, r.bottom - 1, w, r.bottom),
                if hc {
                    Color::WINDOW
                } else {
                    crate::visuals::mix(info.color, grid, 0.5)
                },
            );
        }
        // Arrows and bars stay right of the task column.
        crate::graphics::intersect_clip_rect(c, Rect::new(l.body.left, l.body.top, w, h));
        // The dependency arrows, under the bars.
        if self.show_dependencies {
            let line = if hc {
                Color::WINDOW_TEXT
            } else {
                crate::graphics::themed_color(
                    Color::Rgb(0x8A, 0x89, 0x85),
                    info.color,
                    Color::WINDOW_TEXT,
                    0.5,
                )
            };
            for (i, t) in tasks.iter().enumerate() {
                for p in deps(&tasks, i) {
                    let (a, b) = (self.bar_rect(&l, p, &tasks[p]), self.bar_rect(&l, i, t));
                    let related = self.selected == Some(i) || self.selected == Some(p);
                    let col = if related && !self.shows_sample() {
                        accent
                    } else {
                        line
                    };
                    let by = (b.top + b.bottom) as f64 / 2.0;
                    let bx = b.left as f64 - 0.5;
                    let ax = arrow_x(a, b);
                    let down = b.top >= a.bottom;
                    let ay = if down {
                        a.bottom as f64 + 0.5
                    } else {
                        a.top as f64 - 0.5
                    };
                    let mut pts: Vec<PointF> = vec![(ax, ay)];
                    if bx - 8.0 >= ax {
                        pts.push((ax, by));
                    } else {
                        // Round the back: to the gap beside the target row,
                        // left past its start, then in.
                        let gap_y = (self.row_rect(&l, i).top as f64)
                            + if down { 0.5 } else { l.row_height as f64 - 0.5 };
                        pts.push((ax, gap_y));
                        pts.push((bx - 10.0, gap_y));
                        pts.push((bx - 10.0, by));
                    }
                    pts.push((bx - 4.0, by));
                    c.polyline_f(&pts, col, PenStyle::Solid);
                    // The head.
                    let head = vec![(bx + 0.5, by), (bx - 5.0, by - 4.0), (bx - 5.0, by + 4.0)];
                    c.fill_path(&[head], col, FillRule::NonZero);
                }
            }
        }
        // The bars.  Their labels wait for the today line, to go over it.
        let surface = info.color;
        let mut labels: Vec<(Rect, Rect, String, Font, Color, Color)> = Vec::new();
        // A label right of bar `i` (`b`), else, when it would run off the
        // chart's right edge, left of it and of the arrows coming in; on a
        // patch of the row's color, so that an arrow or the today line
        // under it does not cross the text.
        let mut label_at = |c: &mut dyn Canvas,
                            i: usize,
                            b: Rect,
                            text: String,
                            font: &Font,
                            fore: Color,
                            back: Color| {
            let ts = c.text_extent(&text, font);
            // Left of the arrows when there is room, else of the bar only
            // (an arrow from far off passes under the label).
            let room = |x: i32| x >= l.body.left + 4;
            let x = if b.right + 6 + ts.cx <= w - 4 {
                b.right + 6
            } else {
                [
                    arrows_in_from(self, &l, &tasks, i, b).min(b.left - 2) - 6 - ts.cx,
                    b.left - 8 - ts.cx,
                ]
                .into_iter()
                .find(|x| room(*x))
                .unwrap_or(b.right + 6)
            };
            let ty = (b.top + b.bottom - ts.cy) / 2;
            labels.push((
                Rect::new(x - 3, ty, x + ts.cx + 2, ty + ts.cy),
                Rect::new(x, b.top - 4, x + ts.cx + 1, b.bottom + 4),
                text,
                font.clone(),
                fore,
                back,
            ));
        };
        for (i, t) in tasks.iter().enumerate() {
            let b = self.bar_rect(&l, i, t);
            if b.bottom < l.body.top || b.top > h {
                continue;
            }
            let col = color_of(t);
            let hot = self.hot.is_some_and(|x| x.0 == i) && info.enabled;
            let dragging = matches!(&self.drag, Some(Drag::Task { index, .. }) if *index == i);
            if t.milestone {
                let (cx, cy) = (
                    (b.left + b.right) as f64 / 2.0,
                    (b.top + b.bottom) as f64 / 2.0,
                );
                let s = b.width() as f64 / 2.0;
                let diamond = |s: f64| vec![(cx, cy - s), (cx + s, cy), (cx, cy + s), (cx - s, cy)];
                if hc {
                    c.fill_path(&[diamond(s)], Color::WINDOW_TEXT, FillRule::NonZero);
                    c.fill_path(
                        &[diamond(s - 1.5)],
                        if hot || shown(i) {
                            Color::HIGHLIGHT
                        } else {
                            Color::WINDOW
                        },
                        FillRule::NonZero,
                    );
                } else {
                    c.fill_path(
                        &[diamond(s)],
                        if info.enabled { col } else { Color::GRAY_TEXT },
                        FillRule::NonZero,
                    );
                }
                label_at(
                    c,
                    i,
                    b,
                    t.title().to_string(),
                    &info.font,
                    text,
                    if shown(i) && !hc {
                        sel_back
                    } else {
                        info.color
                    },
                );
                if shown(i) && crate::visuals::focus_visible(info) {
                    crate::visuals::draw_focus_ring(c, b.inflate(4, 4), 4);
                }
                continue;
            }
            let radius = (b.height() as f64 / 2.0).min(5.0);
            let path = |r: Rect, rad: f64| {
                round_rect_path(
                    r.left as f64,
                    r.top as f64,
                    r.right as f64,
                    r.bottom as f64,
                    rad,
                    rad,
                )
            };
            let done_w =
                (b.width() as f64 * t.progress.clamp(0, 100) as f64 / 100.0).round() as i32;
            if hc {
                c.fill_path(&[path(b, radius)], Color::WINDOW_TEXT, FillRule::NonZero);
                c.fill_path(
                    &[path(b.inflate(-1, -1), (radius - 1.0).max(0.0))],
                    Color::WINDOW,
                    FillRule::NonZero,
                );
                if done_w > 2 {
                    let s = crate::graphics::save_state(c);
                    crate::graphics::intersect_clip_rect(
                        c,
                        Rect::new(b.left, b.top, b.left + done_w, b.bottom),
                    );
                    c.fill_path(
                        &[path(b.inflate(-2, -2), (radius - 2.0).max(0.0))],
                        if hot || shown(i) {
                            Color::HIGHLIGHT
                        } else {
                            Color::WINDOW_TEXT
                        },
                        FillRule::NonZero,
                    );
                    crate::graphics::restore_state(c, s);
                }
            } else {
                let solid = if info.enabled {
                    col
                } else {
                    crate::graphics::blend_colors(col, surface, 0.55)
                };
                // The track: the color lightened (darkened on a dark style).
                let track = crate::graphics::blend_colors(
                    solid,
                    surface,
                    if crate::styles::is_dark() { 0.55 } else { 0.68 },
                );
                let track = if hot || dragging {
                    crate::graphics::blend_colors(track, solid, 0.25)
                } else {
                    track
                };
                c.fill_path(&[path(b, radius)], track, FillRule::NonZero);
                if done_w > 0 {
                    let s = crate::graphics::save_state(c);
                    crate::graphics::intersect_clip_rect(
                        c,
                        Rect::new(b.left, b.top, b.left + done_w, b.bottom),
                    );
                    c.fill_path(&[path(b, radius)], solid, FillRule::NonZero);
                    crate::graphics::restore_state(c, s);
                }
                if hot && !self.read_only {
                    // Grips at the ends: where a drag resizes.
                    let g = if crate::styles::is_dark() {
                        Color::WHITE
                    } else {
                        crate::graphics::blend_colors(solid, Color::BLACK, 0.35)
                    };
                    for x in [b.left + 3, b.right - 4] {
                        if b.width() > 14 {
                            c.fill_rect(Rect::new(x, b.top + 4, x + 1, b.bottom - 4), g);
                        }
                    }
                }
            }
            // The label: the caption when the task column is hidden, else
            // the progress; right of the bar.
            let label = if l.names.width() == 0 {
                t.title().to_string()
            } else if t.progress > 0 {
                format!("{}%", t.progress)
            } else {
                String::new()
            };
            if !label.is_empty() {
                label_at(
                    c,
                    i,
                    b,
                    label,
                    &small,
                    if l.names.width() == 0 { text } else { muted },
                    if shown(i) && !hc {
                        sel_back
                    } else {
                        info.color
                    },
                );
            }
            if shown(i) && crate::visuals::focus_visible(info) {
                crate::visuals::draw_focus_ring(c, b.inflate(3, 3), radius as i32 + 3);
            }
        }
        // Today.
        if self.show_today && today >= origin {
            let x = (self.date_x(&l, today) + dw / 2.0).round() as i32;
            if x >= l.body.left && x < w {
                c.fill_rect(Rect::new(x - 1, l.body.top, x + 1, h), accent);
            }
        }
        for (patch, r, label, font, fore, back) in &labels {
            c.fill_rect(*patch, *back);
            c.text_rect(
                *r,
                label,
                font,
                *fore,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
        crate::graphics::restore_state(c, saved);
        // The today pill in the header's date row.
        if let Some(pill) = pill {
            let p = round_rect_path(
                pill.left as f64,
                pill.top as f64,
                pill.right as f64,
                pill.bottom as f64,
                pill.height() as f64 / 2.0,
                pill.height() as f64 / 2.0,
            );
            c.fill_path(&[p], accent, FillRule::NonZero);
            let fore = if hc {
                Color::HIGHLIGHT_TEXT
            } else {
                Color::WHITE
            };
            c.text_rect(
                pill,
                "Today",
                &small,
                fore,
                Alignment::Center,
                TextLayout::Center,
            );
            let mid = (self.date_x(&l, today) + dw / 2.0).round() as i32;
            c.fill_rect(
                Rect::new(mid - 1, pill.bottom, mid + 1, l.header.bottom),
                accent,
            );
        }

        // ---- the task column ----
        if l.names.width() > 0 {
            c.fill_rect(Rect::new(0, 0, l.names.right, l.header.bottom), header_back);
            c.text_rect(
                Rect::new(10, 0, l.names.right - 4, l.header.bottom),
                "Task",
                &bold,
                text,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            c.fill_rect(
                Rect::new(0, l.header.bottom - 1, l.names.right, l.header.bottom),
                grid,
            );
            let saved = crate::graphics::save_state(c);
            crate::graphics::intersect_clip_rect(c, Rect::new(0, l.body.top, l.names.right, h));
            for (i, t) in tasks.iter().enumerate() {
                let r = self.row_rect(&l, i);
                if r.bottom < l.body.top || r.top > h {
                    continue;
                }
                let sel = shown(i);
                let fore = if sel && hc {
                    Color::HIGHLIGHT_TEXT
                } else {
                    text
                };
                // A dot of the task's color, then its title.
                let dot = 8;
                let (dx, dy) = (12, r.top + (r.height() - dot) / 2);
                let col = if hc { fore } else { color_of(t) };
                if t.milestone {
                    let (cx, cy, s) = (dx as f64 + 4.0, dy as f64 + 4.0, 4.5);
                    c.fill_path(
                        &[vec![(cx, cy - s), (cx + s, cy), (cx, cy + s), (cx - s, cy)]],
                        col,
                        FillRule::NonZero,
                    );
                } else {
                    c.fill_ellipse(Rect::bounds(dx, dy, dot, dot), col);
                }
                c.text_rect(
                    Rect::new(dx + dot + 8, r.top, l.names.right - 6, r.bottom),
                    t.title(),
                    &info.font,
                    fore,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
                c.fill_rect(
                    Rect::new(0, r.bottom - 1, l.names.right, r.bottom),
                    if hc {
                        Color::WINDOW
                    } else {
                        crate::visuals::mix(info.color, grid, 0.5)
                    },
                );
            }
            crate::graphics::restore_state(c, saved);
            c.fill_rect(Rect::new(l.names.right, 0, l.names.right + 1, h), grid);
        }

        // ---- scroll indicators ----
        let cw = self.content_width();
        let vw = l.body.width();
        let thumb = if hc {
            Color::WINDOW_TEXT
        } else {
            crate::graphics::scroll_thumb_color(false)
        };
        if cw > vw && vw > 0 {
            let len = (vw as i64 * vw as i64 / cw as i64).max(24) as i32;
            let pos = (self.scroll_x as i64 * (vw - len) as i64 / (cw - vw).max(1) as i64) as i32;
            let r = Rect::bounds(l.body.left + pos, h - BAR - 2, len, BAR - 2);
            c.fill_path(
                &[round_rect_path(
                    r.left as f64,
                    r.top as f64,
                    r.right as f64,
                    r.bottom as f64,
                    2.0,
                    2.0,
                )],
                thumb,
                FillRule::NonZero,
            );
        }
        let ch = self.content_height();
        let vh = l.body.height();
        if ch > vh && vh > 0 {
            let len = (vh as i64 * vh as i64 / ch as i64).max(24) as i32;
            let pos = (self.scroll_y as i64 * (vh - len) as i64 / (ch - vh).max(1) as i64) as i32;
            let r = Rect::bounds(w - BAR - 2, l.body.top + pos, BAR - 2, len);
            c.fill_path(
                &[round_rect_path(
                    r.left as f64,
                    r.top as f64,
                    r.right as f64,
                    r.bottom as f64,
                    2.0,
                    2.0,
                )],
                thumb,
                FillRule::NonZero,
            );
        }
        // Focus with nothing selected: the ring round the timeline.
        if self.selected.is_none() && crate::visuals::focus_visible(info) {
            crate::visuals::draw_focus_ring(c, Rect::new(0, 0, w, h), 0);
        }
    }
}

crate::published! {
    impl Gantt {
        @base ctl;
        Tasks: Collection (tasks);
        Zoom: Ident { get(s) s.zoom; set(s, v) s.set_zoom(v); }
        RowHeight: Int (row_height, set_row_height);
        TaskColumnWidth: Int (task_column_width, set_task_column_width);
        ShowToday: Bool (show_today, set_show_today);
        ShowWeekends: Bool (show_weekends, set_show_weekends);
        ShowDependencies: Bool (show_dependencies, set_show_dependencies);
        ReadOnly: Bool (read_only, set_read_only);
        Today: Str { get(s) s.today.map(|d| d.to_string()).unwrap_or_default(); set(s, v) s.set_today(parse_date(&v)); }
        #[nostore] ItemIndex: Int { get(s) s.selected.map_or(-1, |i| i as i64); set(s, v) { let v: i64 = v; s.set_selected(usize::try_from(v).ok()); }; }
        OnTaskChange: Event (on_task_change);
        OnTaskClick: Event (on_task_click);
        OnSelectTask: Event (on_select_task);
        OnZoomChange: Event (on_zoom_change);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<Gantt>();
    crate::event::register_args_type::<GanttTaskArgs>("ccl::dashboard::gantt::GanttTaskArgs");
    crate::event::register_args_type::<GanttTaskChangeArgs>(
        "ccl::dashboard::gantt::GanttTaskChangeArgs",
    );
    #[cfg(feature = "accessibility")]
    register_accessibility();
}

#[cfg(feature = "accessibility")]
fn register_accessibility() {
    use crate::access::tree::{
        AccessAction, AccessActions, AccessibleItem, set_class_accessible_action,
        set_class_accessible_items,
    };
    use crate::access::{AccessibleRole as R, set_class_accessible_info};
    set_class_accessible_info::<Gantt>(|g, _app, info| {
        info.role = R::List;
        let tasks = g.view_raw();
        if info.description.is_empty() && !tasks.is_empty() {
            let first = tasks.iter().map(|t| t.start).min().unwrap_or_default();
            let last = tasks.iter().map(|t| t.finish).max().unwrap_or_default();
            info.description = format!(
                "{} tasks, {} to {}",
                tasks.len(),
                date_label(first),
                date_label(last)
            );
        }
        if let Some(i) = g.selected {
            info.value = Some(g.task_text(i));
        }
        info.states.read_only = g.read_only;
    });
    set_class_accessible_items::<Gantt>(|g, app, out| {
        let l = g.layout(app);
        let tasks = g.view_raw();
        for (i, t) in tasks.iter().enumerate().take(500) {
            let r = g.row_rect(&l, i);
            let mut it = AccessibleItem::new(i as u32, R::ListItem, t.title().to_string())
                .with_bounds(r)
                .with_actions(AccessActions::CLICK | AccessActions::SCROLL_INTO_VIEW)
                .selected(g.selected == Some(i));
            it.value = Some(g.task_text(i));
            it.description = t.hint.clone();
            it.states.focused = g.selected == Some(i);
            out.push(it);
        }
    });
    set_class_accessible_action::<Gantt>(|g, app, item, a| {
        let i = item? as usize;
        match a {
            AccessAction::Click => {
                g.select_task(app, i);
                Some(true)
            }
            AccessAction::ScrollIntoView => {
                g.make_visible(i);
                g.ctl.invalidate();
                Some(true)
            }
            _ => Some(false),
        }
    });
}
