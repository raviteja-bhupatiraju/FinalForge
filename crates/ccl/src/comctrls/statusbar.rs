//! `StatusBar` and its panels.

use super::*;
use crate::ownerdraw::{DrawItemArgs, OwnerDrawState, PaintEvent};

// ---------------------------------------------------------------------------
// StatusBar
// ---------------------------------------------------------------------------

/// The problems counter's icon size and the gap between its two halves.
const LEAD_ICON: i32 = 12;
/// The room of a panel's icon (see [`StatusPanel::icon`]): the icon and its gap.
const ICON_ROOM: i32 = 16;

/// A panel's text on a character grid: its icon's symbol and a space replace the emoji it starts with.
fn cell_icon_text(p: &StatusPanel) -> String {
    match p.icon.and_then(super::cell_icons::glyph) {
        Some(g) => format!("{g} {}", icon_stripped(&p.text))
            .trim_end()
            .to_string(),
        None => p.text.clone(),
    }
}

/// A panel text without what it starts with besides letters and digits (the emoji an icon replaces).
fn icon_stripped(text: &str) -> &str {
    text.trim_start_matches(|c: char| !c.is_alphanumeric())
}
const LEAD_GAP: i32 = 8;

/// `2 errors, 1 warning`.
pub fn problems_summary(errors: usize, warnings: usize) -> String {
    let n = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    format!("{}, {}", n(errors, "error"), n(warnings, "warning"))
}

crate::ccl_enum! {
    pub enum StatusPanelBevel {
        None => "pbNone",
        Lowered => "pbLowered",
        Raised => "pbRaised",
    }
}

crate::ccl_enum! {
    /// `TStatusPanelStyle`: text, or drawn by `OnDrawPanel`.
    pub enum StatusPanelStyle {
        Text => "psText",
        OwnerDraw => "psOwnerDraw",
    }
}

/// `StatusPanel`.
#[derive(Clone, Debug)]
pub struct StatusPanel {
    pub text: String,
    /// The width in pixels; with `auto_size`, the preferred minimum width.
    pub width: i32,
    pub alignment: Alignment,
    pub bevel: StatusPanelBevel,
    pub style: StatusPanelStyle,
    /// `AutoSize`: the panel grows to fit its text (normally at least `width`,
    /// capped by `max_width` or the bar's `AutoSizeLimit`), and is a stub with no
    /// width at all while it has no text. If the bar cannot fit the minimum
    /// widths, auto-sized panels shrink further to keep later panels visible.
    pub auto_size: bool,
    /// `MaxWidth`: the most an auto-sized panel grows to; 0 leaves it to the
    /// bar's `AutoSizeLimit`.
    pub max_width: i32,
    /// `Elastic`: when the panels together are wider than the bar, this one
    /// gives back its width over `width` first (the IDE's message panel: its
    /// full text shows as a hint), before the other auto-sized panels do.
    pub elastic: bool,
    /// `FitRoom`: held to `max_width` like any auto-sized panel, unless its
    /// whole text fits in the room the other panels leave: then it grows to
    /// its text (the IDE's message panel, at wide windows).
    pub fit_room: bool,
    /// How little the panel matters when the bar is too narrow for all of them: 0 is never
    /// hidden; of the others the highest number is hidden first (a hidden panel is listed by the
    /// bar's overflow chip and keeps its text for screen readers).
    pub priority: u8,
    /// A status dot drawn before the text (a language server's state); the text stays for accessibility.
    pub dot: Option<Color>,
    /// A named icon (`bell`) drawn before the text on a pixel canvas, in place of the emoji or
    /// symbols the text starts with (a grid of character cells shows the text as it is).
    pub icon: Option<&'static str>,
    /// A stable name (`position`, `language`, `modified`, `message`, a feature's id...): panels are
    /// found by it instead of by their index.
    pub id: &'static str,
    /// The dot pulses (work in progress) unless animations are off; nothing runs while it is still.
    pub pulse: bool,
    /// A click does something: the panel highlights under the mouse and the cursor is a hand.
    pub clickable: bool,
    /// The full text (or what the panel stands for), shown as the hint and read by screen readers.
    pub tip: String,
}

impl Default for StatusPanel {
    fn default() -> Self {
        StatusPanel {
            text: String::new(),
            width: 50,
            alignment: Alignment::LeftJustify,
            bevel: StatusPanelBevel::Lowered,
            style: StatusPanelStyle::Text,
            auto_size: false,
            max_width: 0,
            elastic: false,
            fit_room: false,
            priority: 0,
            dot: None,
            icon: None,
            id: "",
            pulse: false,
            clickable: false,
            tip: String::new(),
        }
    }
}

/// `OnPanelClick`: the panel clicked.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelClickArgs {
    pub index: usize,
}

impl CollectionItem for StatusPanel {
    fn display_name(&self) -> String {
        if self.text.is_empty() {
            "StatusPanel".to_string()
        } else {
            self.text.clone()
        }
    }
}

crate::published! {
    impl StatusPanel {
        Text: Str (text);
        Width: Int (width);
        Alignment: Ident (alignment);
        Bevel: Ident (bevel);
        Style: Ident (style);
        AutoSize: Bool (auto_size);
        MaxWidth: Int (max_width);
        Elastic: Bool (elastic);
        FitRoom: Bool (fit_room);
    }
}

/// `StatusBar`.  The last panel takes the remaining width.  Auto-sized
/// panels grow to their text (measured when the bar paints, so hit testing
/// follows what was painted last), collapse while they have none, and shrink
/// in proportion, first down to their preferred widths, then below them when
/// necessary to keep later panels visible. An elastic panel (the message) is held to no limit but the room
/// the others leave.
#[derive(Debug)]
pub struct StatusBar {
    pub ctl: ControlBase,
    pub(crate) panels: Collection<StatusPanel>,
    pub(crate) simple_panel: bool,
    simple_text: String,
    pub(crate) size_grip: bool,
    /// `AutoSizeLimit`: the most of the bar's width one auto-sized panel
    /// takes, in percent (0: no limit).
    pub(crate) auto_size_limit: i32,
    /// Each panel's text and padding as the bar last measured them (paint).
    measured: std::cell::RefCell<Vec<i32>>,
    /// The hint on the bar is the full text of a truncated panel (ours to clear).
    panel_hint: bool,
    /// The problems counter at the left edge (`None`: not shown).
    problems: Option<(usize, usize)>,
    /// Its width as last measured.
    lead_w: std::cell::Cell<i32>,
    /// The width of the overflow chip (shown while panels are hidden).
    chip_w: std::cell::Cell<i32>,
    /// The panel under the mouse (`LEAD` for the counter).
    hot: Option<usize>,
    /// The whole bar's color while something is going on (debugging); text stays.
    tint: Option<Color>,
    /// When the pulse started (a dot's brightness follows the time since).
    epoch: std::time::Instant,
    next_frame: Option<std::time::Instant>,
    /// Where the last left press was (for `OnPanelClick`).
    press_at: Option<Point>,
    /// `OnDrawPanel`: draws a `psOwnerDraw` panel (`index`, `rect`).
    pub on_draw_panel: PaintEvent<DrawItemArgs>,
    /// `OnPanelClick`: a panel was clicked (after `OnClick`).
    pub on_panel_click: Event<PanelClickArgs>,
}

impl Default for StatusBar {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(200, 23);
        ctl.align = Align::Bottom;
        StatusBar {
            ctl,
            panels: Collection::new(),
            simple_panel: false,
            simple_text: String::new(),
            size_grip: true,
            auto_size_limit: 40,
            measured: Default::default(),
            panel_hint: false,
            problems: None,
            lead_w: Default::default(),
            chip_w: std::cell::Cell::new(22),
            hot: None,
            tint: None,
            epoch: std::time::Instant::now(),
            next_frame: None,
            press_at: None,
            on_draw_panel: PaintEvent::new(),
            on_panel_click: Event::new(),
        }
    }
}

impl StatusBar {
    crate::property! {
        /// `SimplePanel`: show `SimpleText` across the whole bar instead of the panels.
        simple_panel, set_simple_panel: bool => Dirty::PAINT;
        /// `SizeGrip`: draw the resize grip in the bottom right corner.
        size_grip, set_size_grip: bool => Dirty::PAINT;
        /// `AutoSizeLimit`: the most of the bar one auto-sized panel takes, in percent (0: no limit).
        auto_size_limit, set_auto_size_limit: i32 => Dirty::PAINT;
    }
    /// `Panels`: the panels, left to right.
    pub fn panels(&self) -> &Collection<StatusPanel> {
        &self.panels
    }
    /// `Panels` for changing: adding, deleting or editing panels repaints the bar.
    pub fn panels_mut(&mut self) -> &mut Collection<StatusPanel> {
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        &mut self.panels
    }
    /// `SimpleText`: the text shown while `SimplePanel` is set (or without panels).
    pub fn simple_text(&self) -> &str {
        &self.simple_text
    }
    /// `SimpleText`: the text shown while `SimplePanel` is set (or without panels).
    pub fn set_simple_text(&mut self, s: impl Into<String>) {
        self.simple_text = s.into();
        self.ctl.invalidate();
    }
    pub fn panel_text(&self, index: usize) -> &str {
        self.panels.get(index).map_or("", |p| p.text.as_str())
    }
    pub fn set_panel_text(&mut self, index: usize, s: impl Into<String>) {
        if let Some(p) = self.panels.get_mut(index) {
            p.text = s.into();
            self.ctl.invalidate();
        }
    }
    /// Sets the colored status dot before panel `index`'s text (`None`: no dot).
    pub fn set_panel_dot(&mut self, index: usize, dot: Option<Color>) {
        if let Some(p) = self.panels.get_mut(index).filter(|p| p.dot != dot) {
            p.dot = dot;
            self.ctl.invalidate();
        }
    }
    /// Sets the icon drawn before panel `index`'s text (see [`StatusPanel::icon`]).
    pub fn set_panel_icon(&mut self, index: usize, icon: Option<&'static str>) {
        if let Some(p) = self.panels.get_mut(index).filter(|p| p.icon != icon) {
            p.icon = icon;
            self.ctl.invalidate();
        }
    }
    /// The index `OnPanelClick` reports for the problems counter.
    pub const LEAD: usize = usize::MAX;
    /// The index of the panel with stable id `id`.
    pub fn panel_by_id(&self, id: &str) -> Option<usize> {
        if id.is_empty() {
            return None;
        }
        self.panels.iter().position(|p| p.id == id)
    }
    /// Gives panel `index` a stable id.
    pub fn set_panel_id(&mut self, index: usize, id: &'static str) {
        if let Some(p) = self.panels.get_mut(index) {
            p.id = id;
        }
    }
    /// Marks panel `index` as one a click does something with (highlight, hand cursor).
    pub fn set_panel_clickable(&mut self, index: usize, on: bool) {
        if let Some(p) = self.panels.get_mut(index) {
            p.clickable = on;
        }
    }
    /// Sets the full text of panel `index` (hint and accessible name).
    pub fn set_panel_tip(&mut self, index: usize, tip: impl Into<String>) {
        if let Some(p) = self.panels.get_mut(index) {
            p.tip = tip.into();
        }
    }
    /// The full text of panel `index` (see [`set_panel_tip`](Self::set_panel_tip)).
    pub fn panel_tip(&self, index: usize) -> &str {
        self.panels.get(index).map_or("", |p| p.tip.as_str())
    }
    /// Makes the dot of panel `index` pulse (or not).
    pub fn set_panel_pulse(&mut self, index: usize, on: bool) {
        if let Some(p) = self.panels.get_mut(index).filter(|p| p.pulse != on) {
            p.pulse = on;
            self.ctl.invalidate();
        }
    }
    /// The problems counter: errors and warnings (`None` hides it).
    pub fn set_problems(&mut self, counts: Option<(usize, usize)>) {
        if self.problems != counts {
            self.problems = counts;
            self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        }
    }
    pub fn problems(&self) -> Option<(usize, usize)> {
        self.problems
    }
    /// The counter's text for screen readers and the hint: `2 errors, 1 warning`.
    pub fn problems_text(&self) -> String {
        let (e, w) = self.problems.unwrap_or((0, 0));
        problems_summary(e, w)
    }
    /// The whole bar's color (`None`: the neutral one).
    pub fn set_tint(&mut self, tint: Option<Color>) {
        if self.tint != tint {
            self.tint = tint;
            self.ctl.invalidate();
        }
    }
    pub fn tint(&self) -> Option<Color> {
        self.tint
    }
    /// Whether a dot pulses now (a timer-less idle tick runs only then).
    pub fn pulsing(&self) -> bool {
        self.ctl.visible()
            && crate::styles::tokens::current().motion.enabled()
            && self
                .panels
                .iter()
                .any(|p| p.pulse && p.dot.is_some() && !p.text.is_empty())
    }
    /// The width the problems counter takes.
    pub fn lead_width(&self) -> i32 {
        if self.problems.is_some() {
            self.lead_w.get()
        } else {
            0
        }
    }
    /// Appends a panel of `width` pixels and returns its index.
    pub fn add_panel(&mut self, width: i32) -> usize {
        self.panels.push(StatusPanel {
            width,
            ..Default::default()
        });
        self.ctl.invalidate();
        self.panels.len() - 1
    }
    /// Appends a panel that grows to fit its text, `min_width` pixels at
    /// least, and returns its index.
    pub fn add_auto_panel(&mut self, min_width: i32) -> usize {
        self.panels.push(StatusPanel {
            width: min_width,
            auto_size: true,
            ..Default::default()
        });
        self.ctl.invalidate();
        self.panels.len() - 1
    }
    /// Measures the panels' texts for auto-sizing (the bar's paint does it
    /// with the canvas; tests call it with their own metrics).
    pub fn measure_panels(&self, m: &dyn TextMetrics, font: &Font) {
        let pad = m.character_cell().map_or(4, |cc| cc.cx);
        let v = self
            .panels
            .iter()
            .map(|p| {
                if p.style == StatusPanelStyle::Text && !p.text.is_empty() {
                    let coarse = m.character_cell().is_some();
                    let icon = p.icon.is_some() && !coarse;
                    let text = if icon {
                        icon_stripped(&p.text)
                    } else {
                        &p.text
                    };
                    let cells = cell_icon_text(p);
                    m.text_width(if coarse { &cells } else { text }, font)
                        + 2 * pad
                        + if p.dot.is_some() { 12 } else { 0 }
                        + if icon { ICON_ROOM } else { 0 }
                } else {
                    0
                }
            })
            .collect();
        *self.measured.borrow_mut() = v;
        let lead = self.problems.map_or(0, |(e, w)| {
            let n = |n: usize| LEAD_ICON + 3 + m.text_width(&n.to_string(), font);
            n(e) + LEAD_GAP + n(w) + 2 * pad
        });
        self.lead_w.set(lead);
        self.chip_w
            .set(m.character_cell().map_or(22, |cc| 3 * cc.cx));
    }
    /// The index `OnPanelClick` reports for the overflow chip.
    pub const OVERFLOW: usize = usize::MAX - 1;
    /// Sets how little panel `index` matters (see [`StatusPanel::priority`]).
    pub fn set_panel_priority(&mut self, index: usize, priority: u8) {
        if let Some(p) = self.panels.get_mut(index) {
            p.priority = priority;
        }
    }
    /// The panels hidden now because the bar is too narrow, by index.
    pub fn hidden_panels(&self) -> Vec<usize> {
        if self.simple_panel {
            return Vec::new();
        }
        let w = (self.ctl.width() - self.lead_width().min(self.ctl.width())).max(0);
        self.hidden_for(w)
    }
    /// Where the overflow chip is while panels are hidden.
    pub fn overflow_rect(&self) -> Option<Rect> {
        if self.hidden_panels().is_empty() {
            return None;
        }
        let w = self.ctl.width();
        Some(Rect::new(
            (w - self.chip_w.get()).max(0),
            2,
            w,
            self.ctl.height(),
        ))
    }
    /// The text of the hidden panels, for the chip's hint and menu: `(index, text)`.
    pub fn hidden_items(&self) -> Vec<(usize, String)> {
        self.hidden_panels()
            .into_iter()
            .filter_map(|i| {
                let p = self.panels.get(i)?;
                let t = if p.text.is_empty() { &p.tip } else { &p.text };
                Some((i, t.clone()))
            })
            .collect()
    }
    fn overflow_at(&self, x: i32) -> bool {
        !self.simple_panel && self.overflow_rect().is_some_and(|r| x >= r.left)
    }
    /// Which panels do not fit in `w`: the least important ones (highest `priority`
    /// number, the rightmost of those), until the rest fit beside the overflow chip.
    fn hidden_for(&self, w: i32) -> Vec<usize> {
        let mut base = self.base_widths(w);
        // A long message gives room back before another panel goes (the items keep their places).
        for (b, p) in base.iter_mut().zip(&self.panels) {
            if p.auto_size && p.fit_room {
                *b = (*b).min(p.width.max(0));
            }
        }
        let pass = |avail: i32| -> Vec<usize> {
            let mut hid: Vec<usize> = Vec::new();
            loop {
                let total: i64 = base
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !hid.contains(i))
                    .map(|(_, x)| i64::from(*x))
                    .sum();
                if total <= i64::from(avail) {
                    break;
                }
                let next = self
                    .panels
                    .iter()
                    .enumerate()
                    .filter(|(i, p)| p.priority > 0 && base[*i] > 0 && !hid.contains(i))
                    .max_by_key(|(i, p)| (p.priority, *i))
                    .map(|(i, _)| i);
                match next {
                    Some(i) => hid.push(i),
                    None => break,
                }
            }
            hid
        };
        let first = pass(w);
        if first.is_empty() {
            return first;
        }
        let mut hid = pass(w - self.chip_w.get());
        hid.sort_unstable();
        hid
    }
    /// Each panel's width for a bar `w` wide, from what was measured last
    /// (the least widths before the first measure).  The last panel's is
    /// the rest of the bar and not listed here.
    fn panel_widths(&self, w: i32) -> Vec<i32> {
        let mut widths = self.base_widths(w);
        let natural = self.measured.borrow();
        let n = self.panels.len();
        for i in self.hidden_for(w) {
            widths[i] = 0;
        }
        self.shrink_widths(w, widths, &natural, n)
    }
    /// Each panel's width before the bar's room is looked at.
    fn base_widths(&self, w: i32) -> Vec<i32> {
        let natural = self.measured.borrow();
        let limit = if self.auto_size_limit > 0 {
            (w as i64 * self.auto_size_limit as i64 / 100) as i32
        } else {
            i32::MAX
        };
        self.panels
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let least = p.width.max(0);
                match natural.get(i).copied() {
                    // No text: an auto-sized panel is a stub until it has some
                    // (an empty panel held its least width and took the room
                    // the message needed).
                    Some(0) if p.auto_size && p.style == StatusPanelStyle::Text => 0,
                    Some(nat) if p.auto_size && nat > 0 => {
                        // An elastic panel is not held to the bar's limit: it takes the
                        // room the others leave (below), as the message panel should.
                        let cap = if p.max_width > 0 {
                            p.max_width
                        } else if p.elastic {
                            i32::MAX
                        } else {
                            limit
                        };
                        // +1: the separator line.
                        (nat + 1).clamp(least, cap.max(least))
                    }
                    _ => least,
                }
            })
            .collect()
    }
    /// Fits `widths` (what each panel wants) into `w`.
    fn shrink_widths(&self, w: i32, mut widths: Vec<i32>, natural: &[i32], n: usize) -> Vec<i32> {
        // A `fit_room` panel is held to its `max_width` (the compact width a
        // long message keeps, the others' texts staying whole) unless its
        // whole text fits in the room the others leave: then it grows to its text.
        for i in 0..n.saturating_sub(1) {
            let Some(p) = self.panels.get(i) else { break };
            let nat = natural.get(i).copied().unwrap_or(0);
            if !(p.auto_size && p.fit_room && p.max_width > 0 && nat > 0) || widths[i] > nat {
                continue;
            }
            let others: i64 = widths[..n - 1]
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, x)| i64::from(*x))
                .sum();
            let room = i64::from(w) - i64::from(widths[n - 1].clamp(0, w)) - others;
            if i64::from(nat) < room {
                widths[i] = nat + 1;
            }
        }
        if n > 1 {
            // Too wide for the bar: the auto-sized panels give back, in
            // proportion, what they have over their least widths.
            // (The last panel stretches to the right edge, but it wants at least
            // what its own text needs: the others make room for that.)
            let room = (w - widths[n - 1].clamp(0, w)).max(0);
            let total: i32 = widths[..n - 1].iter().sum();
            let spare: i32 = self
                .panels
                .iter()
                .zip(&widths)
                .take(n - 1)
                .filter(|(p, _)| p.auto_size)
                .map(|(p, t)| (t - p.width.max(0)).max(0))
                .sum();
            if total > room && spare > 0 {
                // The elastic panels first, then the other auto-sized ones.
                let mut excess = total - room;
                for elastic in [true, false] {
                    let spare: i32 = self
                        .panels
                        .iter()
                        .zip(&widths)
                        .take(n - 1)
                        .filter(|(p, _)| p.auto_size && p.elastic == elastic)
                        .map(|(p, t)| (t - p.width.max(0)).max(0))
                        .sum();
                    if excess <= 0 || spare <= 0 {
                        continue;
                    }
                    let take = excess.min(spare);
                    let keep = (1.0 - take as f64 / spare as f64).clamp(0.0, 1.0);
                    for (p, t) in self
                        .panels
                        .iter()
                        .zip(widths.iter_mut())
                        .take(n - 1)
                        .filter(|(p, _)| p.auto_size && p.elastic == elastic)
                    {
                        let least = p.width.max(0);
                        // (A collapsed panel is under its least width: nothing to give back.)
                        if *t > least {
                            *t = least + ((*t - least) as f64 * keep) as i32;
                        }
                    }
                    excess -= take;
                }
            }
        }
        // Minimum widths can themselves exceed the available space. Give back
        // elastic space first, then share the shortage across the other auto
        // panels (the last one is the rest of the bar, so its width is not
        // listed and shrinking it would change nothing).
        let others = n.saturating_sub(1);
        let room = i64::from((w - widths.last().copied().unwrap_or(0).clamp(0, w)).max(0));
        let mut excess = (widths
            .iter()
            .take(others)
            .map(|x| i64::from(*x))
            .sum::<i64>()
            - room)
            .max(0);
        for elastic in [true, false] {
            let mut capacity: i64 = self
                .panels
                .iter()
                .zip(&widths)
                .take(others)
                .filter(|(p, _)| p.auto_size && p.elastic == elastic)
                .map(|(_, width)| i64::from(*width))
                .sum();
            let mut take = excess.min(capacity);
            excess -= take;
            for (panel, width) in self.panels.iter().zip(&mut widths).take(others) {
                if panel.auto_size && panel.elastic == elastic && capacity > 0 {
                    let old = i64::from(*width);
                    let cut = take * old / capacity;
                    // cut is bounded by the original nonnegative i32 width.
                    *width -= i32::try_from(cut).unwrap_or(*width);
                    take -= cut;
                    capacity -= old;
                }
            }
        }
        widths
    }
    /// The full text of panel `index` when it is cut off (a hint shows it).
    pub fn truncated_text(&self, index: usize) -> Option<&str> {
        let nat = self.measured.borrow().get(index).copied()?;
        let r = *self.panel_rects().get(index)?;
        (nat > r.width()).then(|| self.panels.get(index).map_or("", |p| p.text.as_str()))
    }
    /// Shows the full text of the truncated panel under `x` as the bar's hint.
    fn update_panel_hint(&mut self, x: i32) {
        let text = if self.problems.is_some() && x < self.lead_width() {
            Some(self.problems_text())
        } else if self.overflow_at(x) {
            let items: Vec<String> = self.hidden_items().into_iter().map(|(_, t)| t).collect();
            Some(format!("Hidden for lack of room: {}", items.join("; ")))
        } else {
            self.panel_at(x).and_then(|i| {
                self.truncated_text(i)
                    .or(Some(self.panels.get(i).map_or("", |p| p.tip.as_str()))
                        .filter(|t| !t.is_empty()))
                    .map(str::to_string)
            })
        };
        match text {
            Some(t) if t != self.ctl.hint() => {
                self.ctl.set_hint(t);
                self.ctl.set_show_hint(true);
                self.panel_hint = true;
            }
            None if self.panel_hint => {
                self.ctl.set_hint("");
                self.panel_hint = false;
            }
            _ => {}
        }
    }
    /// `GetPanelAt`: the panel at `x` (control coordinates), if any.
    pub fn panel_at(&self, x: i32) -> Option<usize> {
        if self.simple_panel || x < self.lead_width() || self.overflow_at(x) {
            return None;
        }
        let hidden = self.hidden_panels();
        self.panel_rects()
            .iter()
            .enumerate()
            .position(|(i, r)| x >= r.left && x < r.right && !hidden.contains(&i))
    }
    /// The panel rectangles (control coordinates).
    pub fn panel_rects(&self) -> Vec<Rect> {
        let h = self.ctl.height();
        let w = self.ctl.width();
        let mut x = 0;
        let n = self.panels.len();
        let lead = self.lead_width().min(w);
        let widths = self.panel_widths(w - lead);
        x += lead;
        self.panels
            .iter()
            .enumerate()
            .map(|(i, _)| {
                let right = if i + 1 == n {
                    w
                } else {
                    (x + widths[i]).min(w)
                };
                let r = Rect::new(x, 2, right, h);
                x = right;
                r
            })
            .collect()
    }
}

crate::impl_component!(StatusBar, class = "StatusBar", control = ctl);

/// `text`, unless it cannot be read on `back` (a text color of one palette on a bar colored by another: pale text
/// on a light bar): then black or white, whichever the bar's brightness calls for.
fn readable_on(text: Color, back: Color) -> Color {
    let luma = |c: Color| {
        let (r, g, b) = crate::graphics::color_to_rgb(c);
        0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b)
    };
    let (lt, lb) = (luma(text), luma(back));
    if (lt - lb).abs() >= 90.0 {
        text
    } else if lb > 150.0 {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

impl Component for StatusBar {
    /// Only while a dot pulses: there is no timer or repaint when the bar is still.
    fn wants_idle(&self) -> bool {
        self.pulsing()
    }
    fn idle(&mut self, _app: &mut App) {
        let now = std::time::Instant::now();
        if self.next_frame.is_none_or(|d| now >= d) {
            self.next_frame = Some(now + std::time::Duration::from_millis(60));
            self.ctl.invalidate();
        }
    }
}

impl Control for StatusBar {
    fn accepts_children(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.press_at = (args.button == MouseButton::Left).then(|| Point::new(args.x, args.y));
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        if !self.simple_panel {
            self.update_panel_hint(args.x);
            let hot = if self.problems.is_some() && args.x < self.lead_width() {
                Some(Self::LEAD)
            } else if self.overflow_at(args.x) {
                Some(Self::OVERFLOW)
            } else {
                self.panel_at(args.x)
                    .filter(|i| self.panels.get(*i).is_some_and(|p| p.clickable))
            };
            if hot != self.hot {
                self.hot = hot;
                self.ctl.set_cursor(if hot.is_some() {
                    Cursor::HandPoint
                } else {
                    Cursor::Default
                });
                self.ctl.invalidate();
            }
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.hot.take().is_some() {
            self.ctl.set_cursor(Cursor::Default);
            self.ctl.invalidate();
        }
        if self.panel_hint {
            self.ctl.set_hint("");
            self.panel_hint = false;
        }
    }
    fn click(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_click, app, self, &mut ());
        let Some(p) = self.press_at.take() else {
            return;
        };
        let index = if self.problems.is_some() && p.x < self.lead_width() {
            Some(Self::LEAD)
        } else if self.overflow_at(p.x) {
            Some(Self::OVERFLOW)
        } else {
            self.panel_at(p.x)
        };
        if let Some(index) = index {
            let mut args = PanelClickArgs { index };
            crate::fire!(self.on_panel_click, app, self, &mut args);
        }
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.paint(c, info);
        if self.simple_panel || !self.on_draw_panel.is_assigned() {
            return;
        }
        for (i, (p, r)) in self.panels.iter().zip(self.panel_rects()).enumerate() {
            if p.style == StatusPanelStyle::OwnerDraw {
                let mut args = DrawItemArgs {
                    index: i as i32,
                    rect: r.inflate(-1, -1),
                    state: OwnerDrawState {
                        disabled: !info.enabled,
                        ..Default::default()
                    },
                    handled: false,
                };
                self.on_draw_panel.fire(app, self, c, &mut args);
            }
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        let tokens = crate::styles::tokens::current();
        let material = crate::visuals::ml::on() && c.character_cell().is_none();
        let back = self.tint.unwrap_or(if material {
            crate::visuals::ml::container()
        } else {
            info.color
        });
        c.fill_rect(r, back);
        let coarse = c.character_cell().is_some();
        let pad = c.character_cell().map_or(4, |cc| cc.cx);
        // On a tinted bar the text is black or white, whichever reads better.
        let color = if !info.enabled {
            Color::GRAY_TEXT
        } else if let Some(t) = self.tint {
            let (cr, cg, cb) = crate::graphics::color_to_rgb(t);
            if 0.299 * f64::from(cr) + 0.587 * f64::from(cg) + 0.114 * f64::from(cb) > 150.0 {
                Color::BLACK
            } else {
                Color::WHITE
            }
        } else {
            readable_on(Color::BTN_TEXT, back)
        };
        // Hairlines (the top edge, the separators) are the tokens' border.
        let hair = if self.tint.is_some() {
            crate::visuals::mix(color, back, 0.6)
        } else {
            tokens.border
        };
        if !coarse && !material {
            c.line(
                Point::new(0, 0),
                Point::new(r.right - 1, 0),
                hair,
                PenStyle::Solid,
            );
        }
        if self.simple_panel || self.panels.is_empty() {
            let text = fit_text(
                c,
                &self.simple_text,
                (r.width() - 2 * pad).max(0),
                &info.font,
            );
            c.text_rect(
                Rect::new(pad, 0, r.right - pad, r.bottom),
                &text,
                &info.font,
                color,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        } else {
            self.measure_panels(&*c, &info.font);
            let rects = self.panel_rects();
            if let Some((e, w)) = self.problems {
                let lw = self.lead_width();
                if self.hot == Some(Self::LEAD) && !coarse {
                    c.fill_rect(
                        Rect::new(0, 1, lw, r.bottom),
                        crate::visuals::mix(back, color, 0.12),
                    );
                }
                if coarse {
                    c.text_rect(
                        Rect::new(pad, 0, lw, r.bottom),
                        &format!("x{e} !{w}"),
                        &info.font,
                        color,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                } else {
                    let mut x = pad;
                    for (n, icon, tone) in [
                        (e, "circle-x", tokens.severity.error.icon),
                        (w, "triangle-alert", tokens.severity.warning.icon),
                    ] {
                        // None of that kind: dimmed, the count stays.
                        let (ic, tc) = if n == 0 || self.tint.is_some() {
                            (
                                crate::visuals::mix(
                                    if self.tint.is_some() { color } else { tone },
                                    back,
                                    if n == 0 { 0.55 } else { 0.0 },
                                ),
                                if n == 0 {
                                    crate::visuals::mix(color, back, 0.45)
                                } else {
                                    color
                                },
                            )
                        } else {
                            (tone, color)
                        };
                        crate::iconhook::draw_icon(
                            c,
                            icon,
                            Rect::bounds(x, (r.bottom - LEAD_ICON) / 2 + 1, LEAD_ICON, LEAD_ICON),
                            ic,
                        );
                        let text = n.to_string();
                        let tw = c.text_width(&text, &info.font);
                        x += LEAD_ICON + 3;
                        c.text_rect(
                            Rect::new(x, 0, x + tw, r.bottom),
                            &text,
                            &info.font,
                            tc,
                            Alignment::LeftJustify,
                            TextLayout::Center,
                        );
                        x += tw + LEAD_GAP;
                    }
                }
            }
            let hidden = self.hidden_panels();
            if let Some(oc) = self.overflow_rect() {
                if self.hot == Some(Self::OVERFLOW) && !coarse {
                    c.fill_rect(
                        Rect::new(oc.left, 1, oc.right, r.bottom),
                        crate::visuals::mix(back, color, 0.12),
                    );
                }
                c.text_rect(
                    oc,
                    if coarse { "..." } else { "\u{2026}" },
                    &info.font,
                    color,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
            for (i, (p, pr)) in self.panels.iter().zip(rects.iter()).enumerate() {
                // A collapsed (empty, auto-sized) or hidden panel has nothing to paint.
                if pr.width() == 0 || hidden.contains(&i) {
                    continue;
                }
                if i > 0 && p.bevel != StatusPanelBevel::None {
                    if coarse {
                        c.text_rect(
                            Rect::new(pr.left, 0, pr.left + pad, r.bottom),
                            "|",
                            &info.font,
                            Color::GRAY_TEXT,
                            Alignment::LeftJustify,
                            TextLayout::Center,
                        );
                    } else {
                        c.line(
                            Point::new(pr.left, 4),
                            Point::new(pr.left, r.bottom - 4),
                            hair,
                            PenStyle::Solid,
                        );
                    }
                }
                if self.hot == Some(i) && !coarse {
                    c.fill_rect(
                        Rect::new(pr.left + 1, 1, pr.right, r.bottom),
                        crate::visuals::mix(back, color, 0.12),
                    );
                }
                if p.style == StatusPanelStyle::OwnerDraw && self.on_draw_panel.is_assigned() {
                    continue;
                }
                let mut tr = Rect::new(pr.left + pad, 0, pr.right - pad, r.bottom);
                if i + 1 == self.panels.len() && !hidden.is_empty() {
                    tr.right -= self.chip_w.get();
                }
                if let Some(dot) = p.dot
                    && !coarse
                {
                    let d = 8;
                    // Working: the dot breathes (full color to half), unless animations are off.
                    let dot = if p.pulse && tokens.motion.enabled() {
                        let k = 0.5
                            + 0.5
                                * (self.epoch.elapsed().as_secs_f64() * std::f64::consts::TAU
                                    / 1.4)
                                    .sin();
                        crate::visuals::mix(back, dot, 0.4 + 0.6 * k)
                    } else {
                        dot
                    };
                    c.fill_ellipse(Rect::bounds(tr.left, (r.bottom - d) / 2, d, d), dot);
                    tr.left += 12;
                }
                let cells = cell_icon_text(p);
                let mut shown = if coarse {
                    cells.as_str()
                } else {
                    p.text.as_str()
                };
                if let Some(icon) = p.icon
                    && !coarse
                {
                    shown = icon_stripped(shown);
                    crate::iconhook::draw_icon(
                        c,
                        icon,
                        Rect::bounds(tr.left, (r.bottom - 14) / 2 + 1, 14, 14),
                        color,
                    );
                    tr.left += ICON_ROOM;
                }
                let text = fit_text(c, shown, tr.width().max(0), &info.font);
                c.text_rect(
                    tr,
                    &text,
                    &info.font,
                    color,
                    p.alignment,
                    TextLayout::Center,
                );
            }
        }
        if self.size_grip && !coarse {
            let (gx, gy) = (r.right - 3, r.bottom - 3);
            for (dx, dy) in [(0, 0), (4, 0), (8, 0), (0, 4), (4, 4), (0, 8)] {
                c.fill_rect(Rect::bounds(gx - 2 - dx, gy - 2 - dy, 2, 2), Color::GRAY);
            }
        }
    }
}

crate::published! {
    impl StatusBar {
        @base ctl;
        Panels: Collection (panels);
        SimplePanel: Bool (simple_panel, set_simple_panel);
        SimpleText: Str { get(s) s.simple_text.clone(); set(s, v) s.set_simple_text(v); }
        SizeGrip: Bool (size_grip, set_size_grip);
        AutoSizeLimit: Int (auto_size_limit, set_auto_size_limit);
        OnDrawPanel: Event (on_draw_panel);
        OnPanelClick: Event (on_panel_click);
    }
}

/// Registers the status bar's event argument types (the class itself is in
/// the standard list).
pub(crate) fn register_statusbar_args() {
    crate::event::register_args_type::<PanelClickArgs>("ccl::comctrls::PanelClickArgs");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_text_falls_back_to_black_or_white() {
        let (light, dark) = (Color::Rgb(240, 240, 240), Color::Rgb(30, 30, 30));
        // Readable already: kept.
        assert_eq!(readable_on(Color::Rgb(0, 0, 0), light), Color::Rgb(0, 0, 0));
        assert_eq!(
            readable_on(Color::Rgb(230, 230, 230), dark),
            Color::Rgb(230, 230, 230)
        );
        // Pale text on a light bar, dark text on a dark one.
        assert_eq!(readable_on(Color::Rgb(250, 250, 250), light), Color::BLACK);
        assert_eq!(readable_on(Color::Rgb(20, 20, 20), dark), Color::WHITE);
    }

    /// A pixel device: 8 x 16 pixel glyphs.
    struct Px;
    impl TextMetrics for Px {
        fn text_extent(&self, text: &str, _font: &Font) -> Size {
            Size::new(text.chars().count() as i32 * 8, 16)
        }
    }

    /// A bar `w` wide with the panels `(least width, auto, text)`, measured.
    fn bar(w: i32, panels: &[(i32, bool, &str)]) -> StatusBar {
        let mut b = StatusBar::default();
        b.ctl.set_bounds(0, 0, w, 23);
        for (width, auto, text) in panels {
            let i = if *auto {
                b.add_auto_panel(*width)
            } else {
                b.add_panel(*width)
            };
            b.set_panel_text(i, *text);
        }
        b.measure_panels(&Px, &Font::default());
        b
    }

    fn widths(b: &StatusBar) -> Vec<i32> {
        b.panel_rects().iter().map(Rect::width).collect()
    }

    #[test]
    fn an_auto_sized_panel_grows_to_its_text_within_its_least_width_and_cap() {
        // 31 characters: 248 + 2 x 4 padding + the separator.
        let text = "rust-analyzer: indexing (4/120)";
        let b = bar(1920, &[(110, true, text), (80, false, "")]);
        assert_eq!(widths(&b)[0], 257);
        // Short text: the least width.
        assert_eq!(
            widths(&bar(1920, &[(110, true, "ok"), (80, false, "")]))[0],
            110
        );
        // A fixed panel keeps its width whatever the text.
        assert_eq!(
            widths(&bar(1920, &[(110, false, text), (80, false, "")]))[0],
            110
        );
        // Capped by the bar's limit (40%: 768 of 1920), or by MaxWidth.
        let long = "x".repeat(200);
        assert_eq!(
            widths(&bar(1920, &[(110, true, &long), (80, false, "")]))[0],
            768
        );
        let mut b = bar(1920, &[(110, true, &long), (80, false, "")]);
        b.panels_mut().get_mut(0).unwrap().max_width = 300;
        assert_eq!(widths(&b)[0], 300);
        // No limit.
        let mut b = bar(1920, &[(110, true, &long), (80, false, "")]);
        b.set_auto_size_limit(0);
        assert_eq!(widths(&b)[0], 200 * 8 + 8 + 1);
    }

    #[test]
    fn the_last_panel_takes_the_rest_and_hit_testing_follows_the_painted_rectangles() {
        let b = bar(
            900,
            &[
                (110, true, "rust-analyzer: ready"),
                (80, true, "Ln 1, Col 1"),
                (60, false, "last"),
            ],
        );
        let rects = b.panel_rects();
        assert_eq!(rects.last().unwrap().right, 900);
        for (i, r) in rects.iter().enumerate() {
            assert_eq!(b.panel_at(r.left), Some(i), "left edge of {i}");
            assert_eq!(b.panel_at(r.right - 1), Some(i), "right edge of {i}");
        }
        // Rectangles follow one another without gaps or overlaps.
        assert!(rects.windows(2).all(|p| p[0].right == p[1].left));
        // Without auto-sized panels it is as it always was.
        let b = bar(
            500,
            &[
                (100, false, "a very long text indeed"),
                (100, false, "b"),
                (50, false, ""),
            ],
        );
        assert_eq!(
            (b.panel_at(50), b.panel_at(150), b.panel_at(250)),
            (Some(0), Some(1), Some(2))
        );
        assert_eq!(widths(&b)[..2], [100, 100]);
    }

    #[test]
    fn a_narrow_bar_shrinks_auto_sized_panels_in_proportion_down_to_their_least_widths() {
        // 249 and 329 wide wanted (no limit), 100 least, 80 for the last: 420 of room.
        let mut b = bar(
            500,
            &[
                (100, true, &"a".repeat(30)),
                (100, true, &"b".repeat(40)),
                (80, false, ""),
            ],
        );
        b.set_auto_size_limit(0);
        b.measure_panels(&Px, &Font::default());
        let w = widths(&b);
        assert!(w[0] < 249 && w[1] < 329, "{w:?}");
        assert!(w[0] >= 100 && w[1] >= 100, "{w:?}");
        assert!(w[0] + w[1] <= 420, "{w:?}");
        // What they keep over their least widths stays in proportion (149 : 229).
        let (a, c) = ((w[0] - 100) as f64, (w[1] - 100) as f64);
        assert!((a / c - 149.0 / 229.0).abs() < 0.05, "{w:?}");
        assert_eq!(b.panel_rects().last().unwrap().right, 500);
        // Narrower than the least widths: nothing paints outside the bar.
        b.ctl.set_bounds(0, 0, 150, 23);
        assert_eq!(widths(&b), [35, 35, 80]);
        assert!(
            b.panel_rects()
                .iter()
                .all(|r| r.left >= 0 && r.right <= 150 && r.left <= r.right)
        );
        // Wide enough: they are back to what they want.
        b.ctl.set_bounds(0, 0, 1000, 23);
        assert_eq!(widths(&b)[..2], [249, 329]);
    }

    #[test]
    fn a_truncated_panel_shows_its_full_text_as_the_hint() {
        let text = "rust-analyzer: indexing (4/120) core::fmt";
        let mut b = bar(300, &[(110, true, text), (80, false, "")]);
        // 300 x 40% = 120 wide: cut off.
        assert_eq!(b.truncated_text(0), Some(text));
        b.update_panel_hint(10);
        assert_eq!(b.ctl.hint(), text);
        assert!(b.ctl.show_hint());
        // Off the panel: the hint goes.
        b.update_panel_hint(299);
        assert_eq!(b.ctl.hint(), "");
        // Wide enough: nothing is cut off, nothing to show.
        b.ctl.set_bounds(0, 0, 1920, 23);
        assert_eq!(b.truncated_text(0), None);
        b.update_panel_hint(10);
        assert_eq!(b.ctl.hint(), "");
    }

    #[test]
    fn an_empty_auto_sized_panel_is_a_stub_and_grows_back_with_its_text() {
        // Two empty auto panels (110 and 80 least) and a fixed one with no text.
        let mut b = bar(
            1920,
            &[
                (110, true, ""),
                (80, true, ""),
                (60, false, ""),
                (200, true, "message"),
            ],
        );
        let w = widths(&b);
        assert_eq!(w[..2], [0, 0], "empty auto-sized panels collapse: {w:?}");
        assert_eq!(w[2], 60, "a fixed panel keeps its width");
        assert!(w[3] >= 1920 - 60, "the last panel takes the rest: {w:?}");
        // Nothing hits a collapsed panel, and the others are still found where they are painted.
        let rects = b.panel_rects();
        assert_eq!(b.panel_at(rects[2].left), Some(2));
        assert!(rects.windows(2).all(|p| p[0].right == p[1].left));
        // It gets some text: back to at least its least width.
        b.set_panel_text(1, "Debug: paused");
        b.measure_panels(&Px, &Font::default());
        // 13 characters: 104 + 8 padding + 1 for the separator.
        assert_eq!(widths(&b)[1], 113);
        // Owner-drawn panels are not stubs, whatever their text.
        let mut b = bar(1920, &[(70, true, ""), (80, false, "")]);
        b.panels_mut().get_mut(0).unwrap().style = StatusPanelStyle::OwnerDraw;
        b.measure_panels(&Px, &Font::default());
        assert_eq!(widths(&b)[0], 70);
    }

    #[test]
    fn an_elastic_panel_takes_the_room_the_others_leave_over_the_bars_limit() {
        // 100 characters: 808 wide wanted, over the 40% limit of a 1920 bar (768).
        let msg = "m".repeat(100);
        let mut b = bar(
            1920,
            &[
                (110, true, "Ln 1, Col 1"),
                (200, true, &msg),
                (80, false, ""),
            ],
        );
        assert_eq!(widths(&b)[1], 768, "an ordinary panel is held to the limit");
        b.panels_mut().get_mut(1).unwrap().elastic = true;
        b.measure_panels(&Px, &Font::default());
        assert_eq!(widths(&b)[1], 100 * 8 + 8 + 1, "an elastic panel is not");
        assert_eq!(b.truncated_text(1), None);
        // Short of room, it is the one to give way first.
        b.ctl.set_bounds(0, 0, 600, 23);
        let w = widths(&b);
        assert!(
            w[0] >= 110 && w[1] >= 200 && w[1] < 809 && w[0] + w[1] + w[2] == 600,
            "{w:?}"
        );
        assert_eq!(b.truncated_text(1), Some(msg.as_str()));
        b.ctl.set_bounds(0, 0, 150, 23);
        assert_eq!(widths(&b), [70, 0, 80]);
    }

    #[test]
    fn a_character_grid_shows_the_panel_icon_as_its_symbol() {
        let mut p = StatusPanel {
            text: "\u{1F514} 3".into(),
            ..Default::default()
        };
        assert_eq!(cell_icon_text(&p), "\u{1F514} 3");
        p.icon = Some("git-branch");
        assert_eq!(cell_icon_text(&p), "\u{2560} 3");
    }

    #[test]
    fn a_panel_icon_replaces_the_leading_symbol_and_takes_its_room() {
        assert_eq!(icon_stripped("\u{1F514} 3"), "3");
        assert_eq!(icon_stripped("\u{1F514}"), "");
        assert_eq!(icon_stripped("99+"), "99+");
        let mut b = bar(900, &[(10, true, "\u{1F514} 33"), (80, false, "last")]);
        assert_eq!(b.measured.borrow()[0], 4 * 8 + 2 * 4);
        b.set_panel_icon(0, Some("bell"));
        b.measure_panels(&Px, &Font::default());
        // The digits (2 x 8), the padding, and the icon with its gap: the emoji and the space go.
        assert_eq!(b.measured.borrow()[0], 2 * 8 + 2 * 4 + ICON_ROOM);
    }

    #[test]
    fn the_problems_counter_takes_the_left_edge_and_the_panels_follow_it() {
        let mut b = bar(900, &[(110, true, "Ln 1, Col 1"), (80, false, "last")]);
        assert_eq!(b.lead_width(), 0);
        assert_eq!(b.panel_rects()[0].left, 0);
        b.set_problems(Some((2, 13)));
        b.measure_panels(&Px, &Font::default());
        // Two icons (12) and gaps (3), the digits (8 each: 1 and 2), the gap between, the padding.
        let lead = (12 + 3 + 8) + 8 + (12 + 3 + 16) + 2 * 4;
        assert_eq!(b.lead_width(), lead);
        let rects = b.panel_rects();
        assert_eq!(rects[0].left, lead);
        assert!(rects.windows(2).all(|p| p[0].right == p[1].left));
        assert_eq!(rects.last().unwrap().right, 900);
        // The counter is not a panel; the panels are found where they are painted.
        assert_eq!(b.panel_at(lead - 1), None);
        assert_eq!(b.panel_at(lead), Some(0));
        // Hidden again: as it was.
        b.set_problems(None);
        assert_eq!((b.lead_width(), b.panel_rects()[0].left), (0, 0));
    }

    #[test]
    fn the_counter_reads_out_and_the_panels_have_stable_ids() {
        assert_eq!(problems_summary(0, 0), "0 errors, 0 warnings");
        assert_eq!(problems_summary(1, 1), "1 error, 1 warning");
        assert_eq!(problems_summary(2, 13), "2 errors, 13 warnings");
        let mut b = bar(900, &[(110, true, "a"), (80, false, "b")]);
        b.set_panel_id(1, "message");
        b.set_panel_id(0, "position");
        assert_eq!(
            (
                b.panel_by_id("position"),
                b.panel_by_id("message"),
                b.panel_by_id("nope"),
                b.panel_by_id("")
            ),
            (Some(0), Some(1), None, None)
        );
        b.set_problems(Some((1, 0)));
        assert_eq!(b.problems_text(), "1 error, 0 warnings");
    }

    #[test]
    fn a_tint_and_a_pulse_are_off_by_default_and_a_still_bar_asks_for_no_idle_tick() {
        let mut b = bar(900, &[(110, true, "rust-analyzer: ready"), (80, false, "")]);
        assert_eq!(b.tint(), None);
        assert!(!b.pulsing(), "nothing pulses: no idle work");
        b.set_panel_dot(0, Some(Color::Rgb(255, 160, 0)));
        assert!(!b.pulsing(), "a dot alone does not pulse");
        b.set_panel_pulse(0, true);
        assert_eq!(
            b.pulsing(),
            crate::styles::tokens::current().motion.enabled()
        );
        b.set_panel_pulse(0, false);
        assert!(!b.pulsing());
        b.set_tint(Some(Color::Rgb(0, 90, 200)));
        assert!(b.tint().is_some());
    }

    #[test]
    fn the_new_properties_stream_only_when_they_differ_from_their_defaults() {
        let p = StatusPanel::default();
        assert!(!p.auto_size && p.max_width == 0);
        assert_eq!(StatusBar::default().auto_size_limit, 40);
    }

    #[test]
    fn a_narrow_bar_hides_the_least_important_panels_and_lists_them() {
        let mut b = bar(
            420,
            &[
                (60, true, "Ln 12, Col 4"),
                (60, true, "Rust"),
                (60, true, "Tasks: 1"),
                (60, true, "Large file"),
                (60, true, "EditorConfig"),
            ],
        );
        for (i, pr) in [0u8, 0, 3, 5, 6].into_iter().enumerate() {
            b.set_panel_priority(i, pr);
        }
        // Wide enough: all shown, no chip.
        b.ctl.set_size(1000, 23);
        assert!(b.hidden_panels().is_empty() && b.overflow_rect().is_none());
        // Narrow: lowest value first (6, then 5), the high-value ones keep their whole text.
        b.ctl.set_size(300, 23);
        let hidden = b.hidden_panels();
        assert_eq!(hidden, vec![3, 4]);
        let rects = b.panel_rects();
        assert!(rects[0].width() >= 12 * 8 + 8 && rects[1].width() >= 4 * 8 + 8);
        assert_eq!(rects[4].right, 300);
        assert!(b.overflow_rect().is_some());
        let items = b.hidden_items();
        assert_eq!(items[0].1, "Large file");
        assert_eq!(items[1].1, "EditorConfig");
        assert_eq!(
            b.panel_at(rects[3].left + 1),
            None,
            "a hidden panel is not hit"
        );
        assert_eq!(b.panel_at(299), None, "the chip is not a panel");
        // Never-hide panels stay even when nothing else is left.
        b.ctl.set_size(60, 23);
        assert!(!b.hidden_panels().contains(&0) && !b.hidden_panels().contains(&1));
    }

    #[test]
    fn a_long_message_shrinks_before_the_items_beside_it_are_hidden() {
        let long = "x".repeat(60);
        let mut b = bar(
            460,
            &[
                (60, true, "Ln 1"),
                (200, true, long.as_str()),
                (60, true, "UTF-8"),
                (60, true, "LF"),
                (60, true, "end"),
            ],
        );
        {
            let m = b.panels_mut().get_mut(1).unwrap();
            m.max_width = 320;
            m.fit_room = true;
        }
        for (i, pr) in [0u8, 0, 8, 7, 0].into_iter().enumerate() {
            b.set_panel_priority(i, pr);
        }
        b.measure_panels(&Px, &Font::default());
        assert!(b.hidden_panels().is_empty(), "{:?}", b.hidden_panels());
    }
}
