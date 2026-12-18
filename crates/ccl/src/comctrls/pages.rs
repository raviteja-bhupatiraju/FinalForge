//! `TabSheet`, `PageControl` and `TabControl`, and the tab strip they
//! share ([`TabStrip`]: tab position, rows, styles, owner draw).

use super::*;
use crate::ownerdraw::{DrawItemArgs, OwnerDrawState, PaintEvent};

// ---------------------------------------------------------------------------
// The tab strip
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `TabPosition`: the side of the control the tabs are on.
    #[derive(Default)]
    pub enum TabPosition {
        #[default]
        Top => "tpTop",
        Bottom => "tpBottom",
        Left => "tpLeft",
        Right => "tpRight",
    }
}

crate::ccl_enum! {
    /// `Style` of a page or tab control: tabs, or buttons over a frameless
    /// page.
    #[derive(Default)]
    pub enum TabStyle {
        #[default]
        Tabs => "tsTabs",
        Buttons => "tsButtons",
        FlatButtons => "tsFlatButtons",
    }
}

/// The look of a tab strip: `Classic` is the toolkit's bordered tabs; the
/// others are the IDE's flat one (design tokens, [`crate::styles::tokens`]):
/// the active tab merges with its page and carries a 2 px indicator bar of
/// the accent color, the others are flat with a subtle hover, the strip has
/// one hairline.  `Editor` strips use the density's `tab_height`, `Panel`
/// strips (Structure, Projects, Messages...) its slightly smaller
/// `panel_tab_height`; both share the look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TabLook {
    #[default]
    Classic,
    Editor,
    Panel,
}

impl TabLook {
    /// The tab height this look has in the current density (`None`: the control's own).
    pub fn height(self) -> Option<i32> {
        let m = crate::styles::tokens::current().metrics;
        match self {
            TabLook::Classic => None,
            TabLook::Editor => Some(m.tab_height),
            TabLook::Panel => Some(m.panel_tab_height),
        }
    }
}

/// `OnGetImageIndex`: the image of tab `tab_index`, asked while painting;
/// the handler changes `image_index` (-1: none).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabImageArgs {
    pub tab_index: i32,
    pub image_index: i32,
}

/// `OnTabMoved`: a tab was dragged from `from_index` to `to_index`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabMovedArgs {
    pub from_index: i32,
    pub to_index: i32,
}

/// `OnTabDblClick`: a tab was double-clicked (not its close box, not the strip's empty space).
#[derive(Clone, Debug, PartialEq)]
pub struct TabClickArgs {
    pub page: ComponentId,
}

/// What a tab dragged out of its strip is doing (`AllowTabDocking`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabDragPhase {
    /// The mouse moved far enough with the button down: a drag starts
    /// (setting `allow` false refuses it; the press stays a click).
    Begin,
    /// The mouse moved during the drag.
    Move,
    /// The button went up: the owner docks the page where `pos` says (or
    /// nowhere).
    Drop,
    /// Escape: nothing moves.
    Cancel,
}

/// `OnTabDrag` (with `AllowTabDocking`): a tab dragged out of the strip,
/// to be docked elsewhere (another strip, another place in this one).
/// `pos` is the mouse in the form's client coordinates.  The control moves
/// nothing itself: the owner finds the target under `pos`, shows it with
/// [`PageControl::set_drop_hint`] and moves the page on `Drop`.
#[derive(Clone, Debug, PartialEq)]
pub struct TabDragArgs {
    pub phase: TabDragPhase,
    pub page: ComponentId,
    pub pos: Point,
    pub allow: bool,
}

/// Where a dragged tab would land in a strip ([`PageControl::set_drop_hint`]):
/// before the tab of page `before`, or after the last tab (`None`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabDropHint {
    pub before: Option<ComponentId>,
}

/// How far (pixels) the mouse moves with the button down before a tab
/// drag starts: less is a click.  (One cell on character widgetsets.)
const DRAG_START: i32 = 5;

/// The tab strip of a [`PageControl`] or [`TabControl`]: where the tabs
/// go and how they look.  The tab height stays on the control (`TabHeight`).
#[derive(Clone, Debug, PartialEq)]
pub struct TabStrip {
    pub position: TabPosition,
    /// `MultiLine`: wrap the tabs into more rows (columns) instead of
    /// cutting them off.
    pub multi_line: bool,
    pub style: TabStyle,
    /// `ShowTabs`: false hides the strip (the pages are switched in code).
    pub show_tabs: bool,
    /// `TabWidth`: every tab this wide; 0 fits each caption.
    pub tab_width: i32,
    /// `HotTrack`: light the tab under the mouse.
    pub hot_track: bool,
    /// `OwnerDraw`: `OnDrawTab` draws the tab contents.
    pub owner_draw: bool,
    /// `TabListButton`: a drop-down button at the end of a single row of
    /// tabs (on top or below) that lists every tab, always; without it the
    /// button shows only while the tabs overflow (with the scroll buttons).
    pub tab_list_button: bool,
    /// A button at the very end of a single row of tabs (a tool window's Maximize/Restore):
    /// `Some(true)` shows it as Restore.  `OnExtraClick` handles the press.
    pub extra_button: Option<bool>,
    /// The flat IDE look (see [`TabLook`]); not published (the IDE sets it).
    pub look: TabLook,
    /// The first tab shown while a single row overflows (the ones before
    /// it are scrolled away).
    first: usize,
    /// Rows (columns for side tabs) the tabs took when last measured, and
    /// the width of a side strip: the client insets follow them.
    rows: i32,
    side_width: i32,
    /// Measured on a character canvas (set by the control): a row of tabs there never wraps, it scrolls, so a
    /// strip stays one row high however narrow the terminal is.
    cells: bool,
}

impl Default for TabStrip {
    fn default() -> Self {
        TabStrip {
            position: TabPosition::Top,
            multi_line: false,
            style: TabStyle::Tabs,
            show_tabs: true,
            tab_width: 0,
            hot_track: false,
            owner_draw: false,
            tab_list_button: false,
            extra_button: None,
            look: TabLook::Classic,
            first: 0,
            rows: 1,
            side_width: 80,
            cells: false,
        }
    }
}

/// The buttons at the end of a single row of tabs: scroll left and right
/// (while the tabs overflow) and the tab list (control coordinates).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StripButtons {
    pub scroll: Option<(Rect, Rect)>,
    pub list: Option<Rect>,
    /// The extra button (`TabStrip::extra_button`), at the very end.
    pub extra: Option<Rect>,
}

impl StripButtons {
    /// Where the tabs end (the left of the first button).
    fn left(&self, w: i32) -> i32 {
        self.scroll
            .map(|s| s.0.left)
            .or(self.list.map(|l| l.left))
            .or(self.extra.map(|e| e.left))
            .unwrap_or(w)
    }
}

/// A button of [`StripButtons`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StripButton {
    Previous,
    Next,
    List,
    Extra,
}

impl TabStrip {
    /// Whether the tabs wrap into more rows: `MultiLine`, except on a character canvas.
    fn wraps(&self) -> bool {
        self.multi_line && !self.cells
    }
    fn vertical(&self) -> bool {
        matches!(self.position, TabPosition::Left | TabPosition::Right)
    }
    /// A single row of tabs on top or below: it scrolls when they overflow.
    fn scrolls(&self) -> bool {
        self.show_tabs && !self.wraps() && !self.vertical()
    }
    /// The room a tab takes along the row.
    fn advance(&self, nat: i32) -> i32 {
        self.tab_extent(nat) + if self.style == TabStyle::Tabs { 0 } else { 2 }
    }
    /// The length of a row of `widths`.  Not inlined: the scrolling code
    /// calls it from several places, and each inlined copy of this sum is
    /// vectorized.
    #[inline(never)]
    fn run(&self, widths: &[i32]) -> i32 {
        widths.iter().map(|n| self.advance(*n)).sum()
    }
    /// The length of a row of `widths` up to the end of its last tab
    /// (without the gap after it), as [`TabStrip::layout`] places them.
    fn span(&self, run: i32, n: usize) -> i32 {
        if n == 0 || self.style == TabStyle::Tabs {
            run
        } else {
            run - 2
        }
    }
    /// The width of a strip button for tabs `tab_height` high.
    fn button_width(tab_height: i32) -> i32 {
        (tab_height * 3 / 4).max(14)
    }
    /// The room of the buttons that always show (the tab list and the extra button).
    fn fixed_buttons_width(&self, tab_height: i32) -> i32 {
        let bw = Self::button_width(tab_height);
        (if self.tab_list_button { bw + 1 } else { 0 })
            + (if self.extra_button.is_some() { bw } else { 0 })
    }
    /// Whether a single row of `widths` is wider than `w` (less the tab
    /// list button, when it shows).
    pub fn overflows(&self, w: i32, tab_height: i32, widths: &[i32]) -> bool {
        let list = self.fixed_buttons_width(tab_height);
        self.scrolls() && 4 + self.span(self.run(widths), widths.len()) > w - list
    }
    /// The strip's buttons in a `w` x `h` control.
    pub fn buttons(&self, w: i32, h: i32, tab_height: i32, widths: &[i32]) -> StripButtons {
        if !self.scrolls() {
            return StripButtons::default();
        }
        let over = self.overflows(w, tab_height, widths);
        if !over && !self.tab_list_button && self.extra_button.is_none() {
            return StripButtons::default();
        }
        let bw = Self::button_width(tab_height);
        let (top, bottom) = match self.position {
            TabPosition::Bottom => (h - tab_height + 1, h - 1),
            _ => (1, tab_height - 1),
        };
        let end = w - 1;
        let extra = self
            .extra_button
            .map(|_| Rect::new(end - bw, top, end, bottom));
        let right = if extra.is_some() { end - bw } else { end };
        let list =
            (over || self.tab_list_button).then(|| Rect::new(right - bw, top, right, bottom));
        let scroll = over.then(|| {
            (
                Rect::new(right - 3 * bw, top, right - 2 * bw, bottom),
                Rect::new(right - 2 * bw, top, right - bw, bottom),
            )
        });
        StripButtons {
            scroll,
            list,
            extra,
        }
    }
    /// `widths` made narrower so a single row fits a `w` wide control
    /// (`ShrinkTabs`): the tabs shorter than a fair share keep their width,
    /// the longer ones share what is left, none under `floor`.  Unchanged
    /// when they fit already, or cannot fit even at `floor` (then it scrolls).
    pub fn shrunk(&self, w: i32, tab_height: i32, widths: &[i32], floor: i32) -> Vec<i32> {
        let list = self.fixed_buttons_width(tab_height);
        let room = w - 4 - list;
        let gap = if self.style == TabStyle::Tabs { 0 } else { 2 };
        // Whether the tabs fit with none wider than `cap`.
        let fits = |cap: i32| widths.iter().map(|x| (*x).min(cap) + gap).sum::<i32>() - gap <= room;
        let widest = widths.iter().copied().max().unwrap_or(floor);
        if widths.is_empty() || fits(widest) || !fits(floor) {
            return widths.to_vec();
        }
        // The largest share every tab may take (water-filling): fitting
        // only gets easier as the cap drops, so a binary search finds it.
        let (mut lo, mut hi) = (floor, widest); // `lo` fits, `hi` does not
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if fits(mid) { lo = mid } else { hi = mid }
        }
        widths.iter().map(|x| (*x).min(lo)).collect()
    }
    /// The room for tabs before the buttons.
    fn room(&self, w: i32, h: i32, tab_height: i32, widths: &[i32]) -> i32 {
        self.buttons(w, h, tab_height, widths).left(w) - 4
    }
    /// The first tab shown: [`TabStrip::first`] moved back while the tabs
    /// before it fit too (no empty room after the last tab).
    #[inline(never)]
    fn first_shown(&self, w: i32, h: i32, tab_height: i32, widths: &[i32]) -> usize {
        if !self.overflows(w, tab_height, widths) || widths.is_empty() {
            return 0;
        }
        let room = self.room(w, h, tab_height, widths);
        let mut f = self.first.min(widths.len() - 1);
        // A running sum: one pass back, not a sum per step.
        let mut run = self.run(&widths[f..]);
        while f > 0 {
            let more = run + self.advance(widths[f - 1]);
            if self.span(more, widths.len() - f + 1) > room {
                break;
            }
            run = more;
            f -= 1;
        }
        f
    }
    /// Whether the last tab is shown whole when the row starts at tab `f`
    /// (nothing more to scroll to).
    fn shows_last_from(&self, f: usize, room: i32, widths: &[i32]) -> bool {
        widths
            .get(f..)
            .is_none_or(|v| self.span(self.run(v), v.len()) <= room)
    }
    fn shows_last(&self, w: i32, h: i32, tab_height: i32, widths: &[i32]) -> bool {
        let f = self.first_shown(w, h, tab_height, widths);
        self.shows_last_from(f, self.room(w, h, tab_height, widths), widths)
    }
    /// The first tab shown, as scrolled (0 when the row fits).
    pub fn first_tab(&self, w: i32, h: i32, tab_height: i32, widths: &[i32]) -> usize {
        self.first_shown(w, h, tab_height, widths)
    }
    /// Scrolls the row by `delta` tabs; whether it moved.
    pub fn scroll_by(
        &mut self,
        delta: i32,
        w: i32,
        h: i32,
        tab_height: i32,
        widths: &[i32],
    ) -> bool {
        let f = self.first_shown(w, h, tab_height, widths);
        let next = if delta < 0 {
            f.saturating_sub(delta.unsigned_abs() as usize)
        } else if self.shows_last(w, h, tab_height, widths) {
            f
        } else {
            (f + delta as usize).min(widths.len().saturating_sub(1))
        };
        self.first = next;
        next != f
    }
    /// Scrolls tab `i` into view; whether the row moved.
    pub fn scroll_into_view(
        &mut self,
        i: usize,
        w: i32,
        h: i32,
        tab_height: i32,
        widths: &[i32],
    ) -> bool {
        let f = self.first_shown(w, h, tab_height, widths);
        if !self.overflows(w, tab_height, widths) || i >= widths.len() {
            self.first = f;
            return false;
        }
        let room = self.room(w, h, tab_height, widths);
        // Runs once per scroll (not per paint): the shared `run` keeps
        // this small.
        let mut next = f.min(i);
        while next < i && self.span(self.run(&widths[next..=i]), i + 1 - next) > room {
            next += 1;
        }
        self.first = next;
        next != f
    }
    /// Scrolls the row as scroll button `b` does; whether it moved (the
    /// list button is the control's).
    fn press(&mut self, b: StripButton, w: i32, h: i32, tab_height: i32, widths: &[i32]) -> bool {
        let delta = match b {
            StripButton::Previous => -1,
            StripButton::Next => 1,
            StripButton::List | StripButton::Extra => return false,
        };
        self.scroll_by(delta, w, h, tab_height, widths)
    }
    /// The button at `p`, if any.
    pub fn button_at(
        &self,
        w: i32,
        h: i32,
        tab_height: i32,
        widths: &[i32],
        p: Point,
    ) -> Option<StripButton> {
        let b = self.buttons(w, h, tab_height, widths);
        if let Some((prev, next)) = b.scroll {
            if prev.contains(p) {
                return Some(StripButton::Previous);
            }
            if next.contains(p) {
                return Some(StripButton::Next);
            }
        }
        if b.extra.is_some_and(|r| r.contains(p)) {
            return Some(StripButton::Extra);
        }
        b.list.filter(|r| r.contains(p)).map(|_| StripButton::List)
    }
    /// Paints the buttons (after the tabs, over what was cut off).
    #[allow(clippy::too_many_arguments)]
    fn paint_buttons(
        &self,
        c: &mut dyn Canvas,
        w: i32,
        h: i32,
        tab_height: i32,
        widths: &[i32],
        parent_color: Color,
        enabled: bool,
    ) {
        let b = self.buttons(w, h, tab_height, widths);
        if b.list.is_none() && b.extra.is_none() {
            return;
        }
        let color = |on: bool| {
            if on && enabled {
                Color::BTN_TEXT
            } else {
                Color::GRAY_TEXT
            }
        };
        let left = b.left(w);
        let band = match self.position {
            TabPosition::Bottom => Rect::new(left, h - tab_height + 1, w, h),
            _ => Rect::new(left, 0, w, tab_height - 1),
        };
        c.fill_rect(band, parent_color);
        if let Some((prev, next)) = b.scroll {
            let f = self.first_shown(w, h, tab_height, widths);
            crate::containers::draw_side_chevron(c, prev, true, color(f > 0));
            crate::containers::draw_side_chevron(
                c,
                next,
                false,
                color(!self.shows_last_from(f, left - 4, widths)),
            );
        }
        if let Some(list) = b.list {
            crate::containers::draw_chevron(c, list, true, color(true));
        }
        if let (Some(r), Some(restore)) = (b.extra, self.extra_button) {
            let glyph = Rect::new(r.left + 2, r.top + 2, r.right - 2, r.bottom - 2);
            #[cfg(feature = "icons")]
            {
                let icon = if restore {
                    &crate::icons::lucide::MINIMIZE_2
                } else {
                    &crate::icons::lucide::MAXIMIZE_2
                };
                crate::icons::draw(c, glyph, icon, color(true), enabled);
            }
            #[cfg(not(feature = "icons"))]
            {
                // A little box (Restore: a smaller one inside it).
                let (cx, cy, k) = (
                    (glyph.left + glyph.right) / 2,
                    (glyph.top + glyph.bottom) / 2,
                    if restore { 3 } else { 4 },
                );
                let col = color(true);
                for edge in [
                    Rect::new(cx - k, cy - k, cx + k, cy - k + 1),
                    Rect::new(cx - k, cy + k - 1, cx + k, cy + k),
                    Rect::new(cx - k, cy - k, cx - k + 1, cy + k),
                    Rect::new(cx + k - 1, cy - k, cx + k, cy + k),
                ] {
                    c.fill_rect(edge, col);
                }
            }
        }
    }
    /// The rows (columns) the tabs take.
    pub fn rows(&self) -> i32 {
        self.rows
    }
    fn tab_extent(&self, natural: i32) -> i32 {
        if self.tab_width > 0 {
            self.tab_width
        } else {
            natural
        }
    }
    /// The thickness of the strip across its side.
    pub fn thickness(&self, tab_height: i32) -> i32 {
        if !self.show_tabs {
            return 0;
        }
        self.rows.max(1)
            * if self.vertical() {
                self.side_width
            } else {
                tab_height
            }
    }
    /// The space around the pages: the strip plus a frame.
    pub fn insets(&self, tab_height: i32) -> Rect {
        let t = self.thickness(tab_height);
        match self.position {
            TabPosition::Top => Rect::new(2, t + 2, 2, 2),
            TabPosition::Bottom => Rect::new(2, 2, 2, t + 2),
            TabPosition::Left => Rect::new(t + 2, 2, 2, 2),
            TabPosition::Right => Rect::new(2, 2, t + 2, 2),
        }
    }
    /// The frame around the pages, in control coordinates.
    pub fn page_rect(&self, w: i32, h: i32, tab_height: i32) -> Rect {
        let t = self.thickness(tab_height);
        let t1 = (t - 1).max(0);
        match self.position {
            TabPosition::Top => Rect::new(0, t1, w, h),
            TabPosition::Bottom => Rect::new(0, 0, w, h - t1),
            TabPosition::Left => Rect::new(t1, 0, w, h),
            TabPosition::Right => Rect::new(0, 0, w - t1, h),
        }
    }
    /// Records how many rows `widths` (natural tab widths) take in a
    /// `w` x `h` control; whether the strip's size changed.
    pub fn measure(&mut self, w: i32, h: i32, tab_height: i32, widths: &[i32]) -> bool {
        let side = if self.tab_width > 0 {
            self.tab_width
        } else {
            widths.iter().copied().max().unwrap_or(60).max(24)
        };
        let rows = self
            .lines(w, h, tab_height, side, widths)
            .iter()
            .max()
            .map_or(1, |r| r + 1);
        let changed = rows != self.rows || (self.vertical() && side != self.side_width);
        self.rows = rows;
        self.side_width = side;
        changed
    }
    /// The row of each tab.
    fn lines(&self, w: i32, h: i32, tab_height: i32, side: i32, widths: &[i32]) -> Vec<i32> {
        let avail = if self.vertical() { h - 4 } else { w - 4 };
        let (mut pos, mut row) = (0, 0);
        widths
            .iter()
            .map(|nat| {
                let gap = if self.style == TabStyle::Tabs || self.vertical() {
                    0
                } else {
                    2
                };
                let len = if self.vertical() {
                    tab_height
                } else {
                    self.tab_extent(*nat) + gap
                };
                if self.wraps() && pos > 0 && pos + len > avail {
                    pos = 0;
                    row += 1;
                }
                pos += len;
                let _ = side;
                row
            })
            .collect()
    }
    /// The tab rectangles for `widths` (natural tab widths) in a `w` x `h`
    /// control, in control coordinates; the `active` tab stands out.
    pub fn layout(
        &self,
        w: i32,
        h: i32,
        tab_height: i32,
        widths: &[i32],
        active: Option<usize>,
    ) -> Vec<Rect> {
        if !self.show_tabs {
            return vec![Rect::default(); widths.len()];
        }
        let side = self.side_width;
        let rows = self.lines(w, h, tab_height, side, widths);
        let tabs_style = self.style == TabStyle::Tabs;
        let (mut pos, mut last_row) = (2, 0);
        let mut out = Vec::with_capacity(widths.len());
        // A single row that overflows shows the tabs from the one scrolled
        // to, up to the buttons; the others get empty rectangles.
        let scroll = self.overflows(w, tab_height, widths).then(|| {
            (
                self.first_shown(w, h, tab_height, widths),
                self.buttons(w, h, tab_height, widths).left(w) - 2,
            )
        });
        let mut cut = false;
        for (i, (nat, row)) in widths.iter().zip(&rows).enumerate() {
            if let Some((first, limit)) = scroll {
                cut = cut || (i > first && pos + self.tab_extent(*nat) > limit);
                if i < first || cut {
                    out.push(Rect::default());
                    continue;
                }
            }
            if *row != last_row {
                pos = 2;
                last_row = *row;
            }
            // Tabs not active sit back from the page by two pixels.
            let back = if tabs_style && Some(i) != active && !self.modern() {
                2
            } else {
                0
            };
            // Buttons stand apart: the gap goes between them, after each.
            let gap = if tabs_style { 0 } else { 2 };
            let r = match self.position {
                TabPosition::Top => {
                    let len = self.tab_extent(*nat);
                    let y = row * tab_height;
                    Rect::new(pos, y + back, pos + len, y + tab_height - gap)
                }
                TabPosition::Bottom => {
                    let len = self.tab_extent(*nat);
                    let y = h - (row + 1) * tab_height;
                    Rect::new(pos, y + gap, pos + len, y + tab_height - back)
                }
                TabPosition::Left => {
                    let x = row * side;
                    Rect::new(x + back, pos, x + side - gap, pos + tab_height - gap)
                }
                TabPosition::Right => {
                    let x = w - (row + 1) * side;
                    Rect::new(x + gap, pos, x + side - back, pos + tab_height - gap)
                }
            };
            pos += if self.vertical() {
                tab_height
            } else {
                self.tab_extent(*nat) + gap
            };
            out.push(r);
        }
        out
    }
    /// Draws the frame of the pages (for `tsTabs`) and the background of
    /// the strip.
    fn paint_frame(
        &self,
        c: &mut dyn Canvas,
        w: i32,
        h: i32,
        tab_height: i32,
        parent_color: Color,
        color: Color,
    ) {
        c.fill_rect(Rect::new(0, 0, w, h), parent_color);
        let page = self.page_rect(w, h, tab_height);
        c.fill_rect(page, color);
        if self.modern() {
            // One hairline between the strip and the pages.
            let line = crate::styles::tokens::current().border;
            let y = if self.position == TabPosition::Bottom {
                page.bottom - 1
            } else {
                page.top
            };
            c.line(Point::new(0, y), Point::new(w, y), line, PenStyle::Solid);
            return;
        }
        if self.style == TabStyle::Tabs {
            c.frame_rect(
                page,
                crate::visuals::border_color(Color::System(SystemColor::BtnShadow)),
            );
        }
    }
    /// Draws one tab's body (not its contents).
    /// Whether the flat IDE look applies (tabs on top or below).
    fn modern(&self) -> bool {
        (self.look != TabLook::Classic || crate::visuals::ml::on())
            && self.style == TabStyle::Tabs
            && matches!(self.position, TabPosition::Top | TabPosition::Bottom)
    }
    /// The flat tab: the active one is the page's color (and covers the hairline), a hot one a subtle tint.
    fn paint_tab_flat(&self, c: &mut dyn Canvas, r: Rect, active: bool, hot: bool, color: Color) {
        let t = crate::styles::tokens::current();
        if active {
            let body = if self.position == TabPosition::Bottom {
                Rect::new(r.left, r.top - 1, r.right, r.bottom)
            } else {
                Rect::new(r.left, r.top, r.right, r.bottom + 1)
            };
            c.fill_rect(body, color);
        } else if hot {
            c.fill_rect(r, t.hover);
        }
        if t.high_contrast && active {
            c.frame_rect(r, t.text);
        }
    }
    fn paint_tab(&self, c: &mut dyn Canvas, r: Rect, active: bool, hot: bool, color: Color) {
        let coarse = c.character_cell().is_some();
        if self.modern() && !coarse {
            return self.paint_tab_flat(c, r, active, hot, color);
        }
        let hot = hot && self.hot_track;
        match self.style {
            TabStyle::Tabs => {
                let fill = if active {
                    color
                } else if hot {
                    hot_fill()
                } else {
                    tab_fill()
                };
                // The active tab covers the page frame next to it.
                let body = if !active {
                    r
                } else {
                    match self.position {
                        TabPosition::Top => Rect::new(r.left, r.top, r.right, r.bottom + 1),
                        TabPosition::Bottom => Rect::new(r.left, r.top - 1, r.right, r.bottom),
                        TabPosition::Left => Rect::new(r.left, r.top, r.right + 1, r.bottom),
                        TabPosition::Right => Rect::new(r.left - 1, r.top, r.right, r.bottom),
                    }
                };
                c.fill_rect(body, fill);
                if coarse {
                    c.frame_rect(r, Color::BTN_TEXT);
                    return;
                }
                let shadow = crate::visuals::border_color(Color::System(SystemColor::BtnShadow));
                let (l, t, rr, b) = (r.left, r.top, r.right - 1, r.bottom - 1);
                let mut seg = |a: (i32, i32), z: (i32, i32)| {
                    c.line(
                        Point::new(a.0, a.1),
                        Point::new(z.0, z.1),
                        shadow,
                        PenStyle::Solid,
                    )
                };
                // Three sides; the one towards the page stays open.
                if self.position != TabPosition::Right {
                    seg((l, b), (l, t));
                }
                if self.position != TabPosition::Bottom {
                    seg((l, t), (rr, t));
                }
                if self.position != TabPosition::Left {
                    seg((rr, t), (rr, b));
                }
                if self.position != TabPosition::Top {
                    seg((l, b), (rr, b));
                }
                if active {
                    let (a, z) = match self.position {
                        TabPosition::Top => ((l + 1, t + 1), (rr - 1, t + 1)),
                        TabPosition::Bottom => ((l + 1, b - 1), (rr - 1, b - 1)),
                        TabPosition::Left => ((l + 1, t + 1), (l + 1, b - 1)),
                        TabPosition::Right => ((rr - 1, t + 1), (rr - 1, b - 1)),
                    };
                    c.line(
                        Point::new(a.0, a.1),
                        Point::new(z.0, z.1),
                        down_frame(),
                        PenStyle::Solid,
                    );
                }
            }
            TabStyle::Buttons => {
                c.fill_rect(
                    r,
                    if active {
                        down_fill()
                    } else if hot {
                        hot_fill()
                    } else {
                        color
                    },
                );
                if coarse {
                    c.frame_rect(r, Color::BTN_TEXT);
                } else {
                    c.frame_3d(r, !active, 1);
                }
            }
            TabStyle::FlatButtons => {
                if active || hot {
                    c.fill_rect(r, if active { down_fill() } else { hot_fill() });
                    c.frame_rect(r, if active { down_frame() } else { hot_frame() });
                }
            }
        }
    }
}

/// The tab list button's menu: the tab captions (checked: the active one)
/// at `pos` in `owner`'s client space.  The control's own parts are plain
/// function pointers, so both controls share one copy of the menu code.
struct TabMenu {
    owner: ComponentId,
    pos: Point,
    items: Vec<(String, bool)>,
    /// The owner's field keeping the menu (made once, then reused).
    slot: fn(&mut App, ComponentId) -> Option<&mut Option<ComponentId>>,
    /// Selects tab `i` of the owner.
    pick: fn(&mut App, ComponentId, usize),
}

impl TabMenu {
    /// Shows the menu once the owner is back in the application (it is
    /// taken out while it handles the mouse).
    fn show(self, app: &mut App) {
        app.defer_until_back(self.owner, move |app| self.popup(app));
    }
    fn popup(self, app: &mut App) {
        let TabMenu {
            owner,
            pos,
            items,
            slot,
            pick,
        } = self;
        let old = slot(app, owner).and_then(|m| *m);
        let menu = match old.filter(|m| app.exists(*m)) {
            Some(m) => {
                for item in app.menu_items(m) {
                    app.destroy(item);
                }
                m
            }
            None => app.create::<crate::menus::PopupMenu>(Some(owner)).id(),
        };
        if let Some(s) = slot(app, owner) {
            *s = Some(menu);
        }
        let mut ids = Vec::with_capacity(items.len());
        for (caption, active) in items {
            let item = app.create_menu_item(Some(owner), menu, &caption.replace('&', "&&"));
            if let Some(mi) = app.get_mut::<crate::menus::MenuItem>(item) {
                mi.set_checked(active);
            }
            ids.push(item.id());
        }
        let Some(form) = app.parent_form(owner) else {
            return;
        };
        let at = app.client_to_form(owner, pos);
        if let Some(i) = app
            .popup(menu, form, at, Some(owner))
            .and_then(|chosen| ids.iter().position(|m| *m == chosen))
        {
            pick(app, owner, i);
        }
    }
}

/// Draws a tab's caption in `r` with its `&` letter underlined (a caption
/// cut to fit loses the underline).
fn draw_tab_caption(
    c: &mut dyn Canvas,
    r: Rect,
    caption: &str,
    font: &Font,
    color: Color,
    halign: Alignment,
) {
    let (text, at) = crate::menus::split_accel(caption);
    let shown = fit_text(c, &text, r.width().max(0), font);
    c.text_rect(r, &shown, font, color, halign, TextLayout::Center);
    let Some(at) = at.filter(|_| shown == text && c.character_cell().is_none()) else {
        return;
    };
    let (tw, th) = (c.text_width(&shown, font), c.text_height(font));
    let left = match halign {
        Alignment::Center => r.left + (r.width() - tw) / 2,
        Alignment::RightJustify => r.right - tw,
        Alignment::LeftJustify => r.left,
    };
    let y = r.top + (r.height() - th) / 2 + th - 2;
    let end = at + text[at..].chars().next().map_or(0, char::len_utf8);
    let x = left + c.text_width(&text[..at], font);
    let w = c.text_width(&text[at..end], font);
    c.line(
        Point::new(x, y),
        Point::new(x + w, y),
        color,
        PenStyle::Solid,
    );
}

/// The tab under `p` (control coordinates).
fn tab_at(rects: &[Rect], p: Point) -> Option<usize> {
    rects.iter().position(|r| r.contains(p))
}

/// Moves item `from` of `v` to `to`.
/// The accent of drop hints.
fn drop_accent() -> Color {
    crate::styles::tokens::current().accent
}

/// A dragged tab's landing place in a strip: a frame around the control and
/// a bar where the tab goes among `tabs` (before `hint.before`, else after
/// the last).
fn paint_drop_hint(
    c: &mut dyn Canvas,
    w: i32,
    h: i32,
    tabs: &[(ComponentId, Rect)],
    hint: TabDropHint,
    vertical: bool,
    coarse: bool,
) {
    let t = if coarse { 1 } else { 3 };
    for r in [
        Rect::new(0, 0, w, t),
        Rect::new(0, h - t, w, h),
        Rect::new(0, 0, t, h),
        Rect::new(w - t, 0, w, h),
    ] {
        c.fill_rect(r, drop_accent());
    }
    let shown: Vec<Rect> = tabs.iter().map(|t| t.1).filter(|r| r.width() > 0).collect();
    let at = hint
        .before
        .and_then(|b| tabs.iter().find(|t| t.0 == b).map(|t| t.1))
        .filter(|r| r.width() > 0);
    let bar = match (at, shown.last()) {
        (Some(r), _) if vertical => Rect::new(r.left, r.top - 1, r.right, r.top + t - 1),
        (Some(r), _) => Rect::new(r.left - 1, r.top, r.left + t - 1, r.bottom),
        (None, Some(r)) if vertical => Rect::new(r.left, r.bottom - t + 1, r.right, r.bottom + 1),
        (None, Some(r)) => Rect::new(r.right - t + 1, r.top, r.right + 1, r.bottom),
        (None, None) => return,
    };
    c.fill_rect(bar, drop_accent());
}

fn move_item<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from < v.len() && to < v.len() && from != to {
        let x = v.remove(from);
        v.insert(to, x);
    }
}

// ---------------------------------------------------------------------------
// PageControl / TabSheet
// ---------------------------------------------------------------------------

/// `OnChanging`: set `allow` to false to keep the current page.
#[derive(Clone, Debug, PartialEq)]
pub struct TabChangingArgs {
    pub new_page: Option<ComponentId>,
    pub allow: bool,
}

/// `OnCloseTab`: the close box of `page` was clicked.  Leave `allow` true to
/// destroy the page.
#[derive(Clone, Debug, PartialEq)]
pub struct TabCloseArgs {
    pub page: ComponentId,
    pub allow: bool,
}

/// `OnTabList`: the tab list button was pressed; `pos` is under it (client
/// coordinates).  Set `handled` to show a list of your own instead of the
/// page control's menu of its tabs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabListArgs {
    pub pos: Point,
    pub handled: bool,
}

/// `TabSheet`: one page of a [`PageControl`].  It fills the page area
/// (`Align = alClient`); the page control shows only the active sheet.
#[derive(Debug)]
pub struct TabSheet {
    pub ctl: ControlBase,
    pub(crate) image_index: i32,
    /// `IconName`: a bundled icon on the tab (feature `icons`).
    pub(crate) icon: crate::picture::IconRef,
    tab_visible: bool,
    /// `TabItalic`: the caption is drawn in italics (a preview tab).
    tab_italic: bool,
    /// The tab changed; the page control repaints on the next idle cycle.
    repaint_pending: bool,
    /// `OnShow`: the sheet became the visible page.
    pub on_show: Event<()>,
    /// `OnHide`: another page replaced it.
    pub on_hide: Event<()>,
}

impl Default for TabSheet {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(200, 150);
        ctl.align = Align::Client;
        TabSheet {
            ctl,
            image_index: -1,
            icon: crate::picture::IconRef::default(),
            tab_visible: true,
            tab_italic: false,
            repaint_pending: false,
            on_show: Event::new(),
            on_hide: Event::new(),
        }
    }
}

impl TabSheet {
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    /// `TabVisible`: whether the page has a tab in the page control's strip.
    pub fn tab_visible(&self) -> bool {
        self.tab_visible
    }
    /// `TabVisible`: whether the page has a tab in the page control's strip.
    pub fn set_tab_visible(&mut self, v: bool) {
        if v != self.tab_visible {
            self.tab_visible = v;
            self.repaint_pending = true;
            self.ctl.mark_dirty(Dirty::PAINT);
        }
    }
    /// `TabItalic`: whether the tab's caption is drawn in italics (a preview tab).
    pub fn tab_italic(&self) -> bool {
        self.tab_italic
    }
    /// `TabItalic`.
    pub fn set_tab_italic(&mut self, v: bool) {
        if v != self.tab_italic {
            self.tab_italic = v;
            self.repaint_pending = true;
            self.ctl.mark_dirty(Dirty::PAINT);
        }
    }
    /// `ImageIndex`: the image of the tab in the page control's `Images`; -1 for none.
    pub fn image_index(&self) -> i32 {
        self.image_index
    }
    /// `IconName`.
    pub fn icon_name(&self) -> &str {
        self.icon.spec()
    }
    /// `IconName :=` (`save`, `heart|clRed`): a bundled icon on the tab
    /// when `ImageIndex` is -1.
    pub fn set_icon_name(&mut self, v: &str) {
        self.icon.set(v, crate::picture::IconRef::SIZE);
        self.repaint_pending = true;
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    /// `ImageIndex`: the image of the tab in the page control's `Images`; -1 for none.
    pub fn set_image_index(&mut self, v: i32) {
        if v != self.image_index {
            self.image_index = v;
            self.repaint_pending = true;
            self.ctl.mark_dirty(Dirty::PAINT);
        }
    }
    /// `PageIndex`: the sheet's place among its page control's pages.
    pub fn page_index(&self, app: &App) -> i32 {
        let me = self.ctl.base.id();
        self.ctl
            .parent()
            .and_then(|p| app.get::<PageControl>(p))
            .and_then(|pc| pc.pages(app).iter().position(|p| *p == me))
            .map_or(-1, |i| i as i32)
    }
    /// `PageIndex := i`: moves the sheet `id` to page `i` of its page control.
    pub fn set_page_index(app: &mut App, id: ComponentId, i: usize) {
        let Some(pc) = app.control(id).and_then(|c| c.ctl().parent()) else {
            return;
        };
        app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.move_page(app, id, i));
    }
    fn repaint_parent(&self, app: &mut App) {
        if let Some(p) = self.ctl.parent() {
            if let Some(pc) = app.get_mut::<PageControl>(p) {
                pc.pending = true;
                pc.ctl.invalidate();
            } else if let Some(c) = app.control_mut(p) {
                c.ctl_mut().invalidate();
            }
        }
    }
}

crate::impl_component!(TabSheet, class = "TabSheet", control = ctl);

impl Component for TabSheet {
    fn wants_idle(&self) -> bool {
        self.repaint_pending
    }
    fn idle(&mut self, app: &mut App) {
        self.repaint_pending = false;
        self.repaint_parent(app);
    }
}

impl Control for TabSheet {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Panel
    }
    fn aligned_while_hidden(&self) -> bool {
        true
    }
    fn text_changed(&mut self, app: &mut App) {
        self.repaint_parent(app);
    }
    fn visible_changed(&mut self, app: &mut App) {
        if self.ctl.base.is_loading() {
            return;
        }
        if self.ctl.visible() {
            crate::fire!(self.on_show, app, self, &mut ());
        } else {
            crate::fire!(self.on_hide, app, self, &mut ());
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        c.fill_rect(
            Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
            info.color,
        );
    }
}

crate::published! {
    impl TabSheet {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        ImageIndex: Int (image_index, set_image_index);
        IconName: Str { get(s) s.icon_name().to_string(); set(s, v) s.set_icon_name(&v); }
        TabVisible: Bool { get(s) s.tab_visible; set(s, v) s.set_tab_visible(v); }
        OnShow: Event (on_show);
        OnHide: Event (on_hide);
    }
}

/// `PageControl`: a tab strip over a stack of [`TabSheet`]s.
#[derive(Debug)]
pub struct PageControl {
    pub ctl: ControlBase,
    active: Option<ComponentId>,
    /// The active page or the tabs changed without the application at
    /// hand (streaming, the object inspector); applied from the idle cycle.
    pending: bool,
    pub(crate) images: Option<ComponentId>,
    pub tab_height: i32,
    pub(crate) show_close_buttons: bool,
    pub(crate) strip: TabStrip,
    /// `AllowTabMoving`: drag a tab to move its page.
    pub(crate) allow_tab_moving: bool,
    /// With no page chosen and no page with a tab, nothing shows (instead of the first page).
    pub blank_without_tabs: bool,
    hot: Option<ComponentId>,
    hot_close: bool,
    /// The hint shown over the extra button, and the control's own while the mouse is elsewhere.
    extra_hint: String,
    extra_over: Option<String>,
    /// The last left press was on the strip's empty part (for `OnStripDblClick`).
    strip_press: bool,
    /// The page whose tab the left button went down on (for dragging).
    drag: Option<ComponentId>,
    /// `AllowTabDocking`: a tab dragged out of the strip fires `OnTabDrag`
    /// (instead of moving the tabs around as `AllowTabMoving` does).
    pub(crate) allow_tab_docking: bool,
    /// `ShrinkTabs`: a single row of tabs that would overflow gets narrower
    /// tabs (their captions cut to fit) before it scrolls.
    pub(crate) shrink_tabs: bool,
    /// `ActiveAccent`: the active tab carries a bar of the accent color along its outer edge (the
    /// editor group that has the focus, when there are several).
    pub(crate) active_accent: bool,
    /// The press a docking drag may start from: the page and the point
    /// (control coordinates).
    press: Option<(ComponentId, Point)>,
    /// The tab the last left press landed on (not its close box): a double click acts on it.
    last_tab_press: Option<ComponentId>,
    /// The page being dragged out (`OnTabDrag` began).
    docking: Option<ComponentId>,
    /// The cursor before the drag.
    drag_cursor: Option<Cursor>,
    /// A tab dragged over this strip would land here (drawn).
    drop_hint: Option<TabDropHint>,
    /// The menu the tab list button shows (made when first needed).
    /// The pages the tab list menu lists, in its order.
    tab_list_pages: Vec<ComponentId>,
    tab_list_menu: Option<ComponentId>,
    /// `Transition` / `TransitionDuration`: how a change of page shows.
    pub(crate) transition: crate::transition::TransitionProps,
    pub on_change: Event<()>,
    pub on_changing: Event<TabChangingArgs>,
    pub on_close_tab: Event<TabCloseArgs>,
    /// `OnTabList`: the tab list button was pressed.
    pub on_tab_list: Event<TabListArgs>,
    pub on_tab_moved: Event<TabMovedArgs>,
    /// `OnTabDrag` (with `AllowTabDocking`): a tab dragged out to dock it.
    pub on_tab_drag: Event<TabDragArgs>,
    /// `OnTabDblClick`: a tab was double-clicked.
    pub on_tab_dbl_click: Event<TabClickArgs>,
    /// `OnStripDblClick`: the strip's empty part (beside the tabs) was double-clicked.
    pub on_strip_dbl_click: Event<()>,
    /// `OnExtraClick`: the extra button (`ExtraButton`) was pressed.
    pub on_extra_click: Event<()>,
    /// `OnDrawTab` (with `OwnerDraw`): draws a tab's contents.
    pub on_draw_tab: PaintEvent<DrawItemArgs>,
    /// `OnGetImageIndex`: the image of a tab, asked while painting.
    pub on_get_image_index: PaintEvent<TabImageArgs>,
}

impl Default for PageControl {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(289, 193);
        ctl.tab_stop = true;
        PageControl {
            ctl,
            active: None,
            pending: false,
            images: None,
            tab_height: 24,
            show_close_buttons: false,
            strip: TabStrip::default(),
            allow_tab_moving: false,
            blank_without_tabs: false,
            hot: None,
            hot_close: false,
            extra_hint: String::new(),
            extra_over: None,
            strip_press: false,
            drag: None,
            allow_tab_docking: false,
            shrink_tabs: false,
            active_accent: false,
            press: None,
            last_tab_press: None,
            docking: None,
            drag_cursor: None,
            drop_hint: None,
            tab_list_pages: Vec::new(),
            tab_list_menu: None,
            transition: Default::default(),
            on_change: Event::new(),
            on_changing: Event::new(),
            on_close_tab: Event::new(),
            on_tab_list: Event::new(),
            on_tab_moved: Event::new(),
            on_tab_drag: Event::new(),
            on_tab_dbl_click: Event::new(),
            on_strip_dbl_click: Event::new(),
            on_extra_click: Event::new(),
            on_draw_tab: PaintEvent::new(),
            on_get_image_index: PaintEvent::new(),
        }
    }
}

/// Setters of [`TabStrip`] fields on a control with a `strip` and a
/// `pending` flag: the strip is measured again on the next idle cycle.
macro_rules! strip_props {
    ($($(#[$m:meta])* $field:ident, $setter:ident: $t:ty;)*) => {
        $(
            $(#[$m])*
            pub fn $field(&self) -> $t {
                self.strip.$field
            }
            $(#[$m])*
            pub fn $setter(&mut self, v: $t) {
                if self.strip.$field != v {
                    self.strip.$field = v;
                    self.pending = true;
                    self.ctl.mark_dirty(Dirty::PAINT | Dirty::LAYOUT);
                }
            }
        )*
    };
}

impl PageControl {
    /// The tab height in effect: Material tabs are at least a row (48 dp on touch) high.
    fn th(&self) -> i32 {
        if self.strip.cells {
            // (On a character grid the tabs are whole rows, so a column of them has no gaps between its tabs.)
            let row = crate::types::CELL_SIZE.cy;
            ((self.tab_height + row / 2) / row).max(1) * row
        } else if crate::visuals::ml::on() && self.strip.style == TabStyle::Tabs {
            self.tab_height.max(crate::visuals::ml::row_h())
        } else {
            self.tab_height
        }
    }
    crate::property! {
        /// `Images`: the image list the tabs draw their `ImageIndex` from.
        images, set_images: Option<ComponentId> => Dirty::PAINT;
        /// `ShowCloseButtons`: draw a close box on the tabs (fires `OnCloseTab`).
        show_close_buttons, set_show_close_buttons: bool => Dirty::PAINT;
        /// `AllowTabMoving`: drag a tab to move its page (`OnTabMoved`).
        allow_tab_moving, set_allow_tab_moving: bool;
        /// `AllowTabDocking`: drag a tab out of the strip to dock its page
        /// elsewhere (`OnTabDrag`; the owner moves the page).
        allow_tab_docking, set_allow_tab_docking: bool;
        /// `ShrinkTabs`: tabs that would overflow the strip get narrower
        /// (captions cut to fit, no less than `MinTabWidth` wide) before
        /// the strip scrolls.
        shrink_tabs, set_shrink_tabs: bool => Dirty::LAYOUT | Dirty::PAINT;
        /// `ActiveAccent`: the active tab gets a bar of the accent color along its outer edge.
        active_accent, set_active_accent: bool => Dirty::PAINT;
    }
    strip_props! {
        /// `TabPosition`: the side the tabs are on.
        position, set_tab_position: TabPosition;
        /// `MultiLine`: more rows of tabs instead of cutting them off.
        multi_line, set_multi_line: bool;
        /// `Style`: tabs or buttons.
        style, set_style: TabStyle;
        /// `ShowTabs`: false hides the tab strip.
        show_tabs, set_show_tabs: bool;
        /// `TabWidth`: every tab this wide (0: fit the caption).
        tab_width, set_tab_width: i32;
        /// `HotTrack`: light the tab under the mouse.
        hot_track, set_hot_track: bool;
        /// `OwnerDraw`: `OnDrawTab` draws the tabs' contents.
        owner_draw, set_owner_draw: bool;
        /// `TabListButton`: a drop-down button listing every tab, always
        /// (without it, only while the tabs overflow).
        tab_list_button, set_tab_list_button: bool;
        /// `ExtraButton`: a button at the end of the row (`Some(true)`: drawn as Restore,
        /// `Some(false)` as Maximize); `OnExtraClick`.
        extra_button, set_extra_button: Option<bool>;
    }
    /// The hint shown while the mouse is over the extra button.
    pub fn set_extra_hint(&mut self, hint: impl Into<String>) {
        self.extra_hint = hint.into();
    }
    /// `TabPosition`.
    pub fn tab_position(&self) -> TabPosition {
        self.strip.position
    }
    /// `TabHeight`: the height of a tab.
    pub fn tab_height(&self) -> i32 {
        self.tab_height
    }
    /// `TabHeight`: the height of a tab.
    pub fn set_tab_height(&mut self, v: i32) {
        if v != self.tab_height {
            self.tab_height = v;
            self.pending = true;
            self.ctl.mark_dirty(Dirty::PAINT | Dirty::LAYOUT);
        }
    }
    /// The flat IDE look of the strip ([`TabLook`]) and the tab height the density gives it.
    pub fn set_tab_look(&mut self, look: TabLook) {
        self.strip.look = look;
        self.refresh_tab_look();
    }
    /// The strip's look.
    pub fn tab_look(&self) -> TabLook {
        self.strip.look
    }
    /// Takes the tab height of the look from the current density (call after a density change).
    pub fn refresh_tab_look(&mut self) {
        if let Some(h) = self.strip.look.height() {
            self.set_tab_height(h);
        }
        // Page changes cross-fade for the token's normal duration (none with animations off).
        if self.strip.look != TabLook::Classic {
            let ms = crate::styles::tokens::current().motion.normal as i32;
            self.transition.kind = if ms > 0 {
                crate::transition::Transition::Fade
            } else {
                crate::transition::Transition::None
            };
            self.transition.duration = ms;
        }
        self.pending = true;
        self.ctl.mark_dirty(Dirty::PAINT | Dirty::LAYOUT);
    }
    /// The rows (columns) of tabs, as last measured.
    pub fn row_count(&self) -> i32 {
        self.strip.rows
    }
    fn id(&self) -> ComponentId {
        self.ctl.base.id()
    }
    /// `Transition`: how a change of page shows (`ttNone`: at once).
    pub fn transition(&self) -> crate::transition::Transition {
        self.transition.kind
    }
    pub fn set_transition(&mut self, v: crate::transition::Transition) {
        self.transition.kind = v;
    }
    /// `TransitionDuration`: milliseconds (0: the default, 200).
    pub fn transition_duration(&self) -> i32 {
        self.transition.duration
    }
    pub fn set_transition_duration(&mut self, v: i32) {
        self.transition.duration = v;
    }
    /// The tab sheets, in page order.
    pub fn pages(&self, app: &App) -> Vec<ComponentId> {
        self.ctl
            .children()
            .iter()
            .copied()
            .filter(|c| app.get::<TabSheet>(*c).is_some())
            .collect()
    }
    pub fn page_count(&self, app: &App) -> usize {
        self.pages(app).len()
    }
    pub fn active_page(&self) -> Option<ComponentId> {
        self.active
    }
    pub fn active_page_index(&self, app: &App) -> Option<usize> {
        let a = self.active?;
        self.pages(app).iter().position(|p| *p == a)
    }
    /// Sets the active page without events; applied on the next idle cycle
    /// (use [`PageControl::select_page`] when the application is at hand).
    pub fn set_active_page(&mut self, page: Option<ComponentId>) {
        if self.active != page {
            self.active = page;
            self.pending = true;
            self.ctl.invalidate();
        }
    }
    /// `ActivePage := page` with `OnChanging` / `OnChange`.
    pub fn select_page(&mut self, app: &mut App, page: Option<ComponentId>) -> bool {
        if page == self.active {
            self.apply_visibility(app);
            return true;
        }
        let mut args = TabChangingArgs {
            new_page: page,
            allow: true,
        };
        crate::fire!(self.on_changing, app, self, &mut args);
        if !args.allow {
            return false;
        }
        self.active = page;
        self.apply_visibility(app);
        crate::fire!(self.on_change, app, self, &mut ());
        true
    }
    pub fn select_page_index(&mut self, app: &mut App, index: usize) -> bool {
        let page = self.pages(app).get(index).copied();
        page.is_some() && self.select_page(app, page)
    }
    /// The pages with a visible tab.
    pub(crate) fn tabbed_pages(&self, app: &App) -> Vec<ComponentId> {
        self.pages(app)
            .into_iter()
            .filter(|p| app.get::<TabSheet>(*p).is_some_and(|t| t.tab_visible))
            .collect()
    }
    /// The next (or previous) page with a visible tab, wrapping around.
    pub fn select_next_page(&mut self, app: &mut App, forward: bool) {
        let pages = self.tabbed_pages(app);
        if pages.is_empty() {
            return;
        }
        let cur = self.active.and_then(|a| pages.iter().position(|p| *p == a));
        let n = pages.len();
        let next = match cur {
            None => 0,
            Some(i) if forward => (i + 1) % n,
            Some(i) => (i + n - 1) % n,
        };
        self.select_page(app, Some(pages[next]));
    }
    /// Moves `page` before page `before` (`None`: after the last page).
    pub fn move_page_before(
        &mut self,
        app: &mut App,
        page: ComponentId,
        before: Option<ComponentId>,
    ) {
        if before == Some(page) {
            return;
        }
        let kids = &mut self.ctl.children;
        let Some(a) = kids.iter().position(|c| *c == page) else {
            return;
        };
        let p = kids.remove(a);
        let at = before
            .and_then(|b| kids.iter().position(|c| *c == b))
            .unwrap_or(kids.len());
        kids.insert(at, p);
        self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
        self.update_strip(app);
    }

    /// Where a tab dropped at `(x, y)` (client coordinates) goes: before
    /// the tab whose middle is past the point along the strip, or after the
    /// last (`None`).
    pub fn insert_position(&self, app: &App, x: i32, y: i32) -> Option<ComponentId> {
        let p = self.to_control(x, y);
        let vertical = self.strip.vertical();
        self.tab_rects(app, app.metrics())
            .into_iter()
            .filter(|(_, r)| r.width() > 0)
            .find(|(_, r)| {
                if vertical {
                    p.y < (r.top + r.bottom) / 2
                } else {
                    p.x < (r.left + r.right) / 2
                }
            })
            .map(|(id, _)| id)
    }

    /// Shows (or, with `None`, clears) where a dragged tab would land: a
    /// frame around the strip and a bar at the place in its tabs.
    pub fn set_drop_hint(&mut self, hint: Option<TabDropHint>) {
        if self.drop_hint != hint {
            self.drop_hint = hint;
            self.ctl.invalidate();
        }
    }

    pub fn drop_hint(&self) -> Option<TabDropHint> {
        self.drop_hint
    }

    /// The page being dragged out of the strip (`OnTabDrag`), if any.
    pub fn docking_page(&self) -> Option<ComponentId> {
        self.docking
    }

    /// A client point in the form's client coordinates (the control is
    /// taken out of the application while it handles the mouse: through
    /// its parent).
    fn to_form(&self, app: &App, p: Point) -> Point {
        let (b, o) = (self.ctl.bounds(), self.client_origin());
        let q = p.offset(b.left + o.x, b.top + o.y);
        match self.ctl.parent() {
            Some(parent) => app.client_to_form(parent, q),
            None => q,
        }
    }

    /// Ends a docking drag: `OnTabDrag` with `phase` (`Drop` or `Cancel`).
    fn end_docking(&mut self, app: &mut App, phase: TabDragPhase, pos: Point) {
        self.press = None;
        let Some(page) = self.docking.take() else {
            return;
        };
        if let Some(c) = self.drag_cursor.take() {
            self.ctl.set_cursor(c);
        }
        let mut a = TabDragArgs {
            phase,
            page,
            pos,
            allow: true,
        };
        crate::fire!(self.on_tab_drag, app, self, &mut a);
    }

    /// Moves `page` to page index `to` (`TabSheet.PageIndex`).
    pub fn move_page(&mut self, app: &mut App, page: ComponentId, to: usize) {
        let pages = self.pages(app);
        let (Some(from), Some(&target)) = (pages.iter().position(|p| *p == page), pages.get(to))
        else {
            return;
        };
        if from == to {
            return;
        }
        let kids = &mut self.ctl.children;
        let (Some(a), Some(b)) = (
            kids.iter().position(|c| *c == page),
            kids.iter().position(|c| *c == target),
        ) else {
            return;
        };
        move_item(kids, a, b);
        self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
        self.update_strip(app);
    }
    fn apply_visibility(&mut self, app: &mut App) {
        self.pending = false;
        let pages = self.pages(app);
        if self.active.is_some_and(|a| !pages.contains(&a)) {
            self.active = None;
        }
        if self.active.is_none() {
            let tabbed = pages
                .iter()
                .copied()
                .find(|p| app.get::<TabSheet>(*p).is_some_and(|t| t.tab_visible));
            self.active = if self.blank_without_tabs {
                tabbed
            } else {
                pages.first().copied()
            };
        }
        if self.transition.kind != crate::transition::Transition::None {
            // The page on screen now, before the switch reaches the widgetset.
            let old = pages
                .iter()
                .copied()
                .find(|p| app.control(*p).is_some_and(|c| c.ctl().visible()));
            if old.is_some() && self.active.is_some() {
                crate::transition::switch_pages(app, &self.ctl, self.transition, old, self.active);
            }
        }
        for p in pages {
            let show = Some(p) == self.active;
            if let Some(c) = app.control_mut(p)
                && c.ctl().visible() != show
            {
                c.ctl_mut().set_visible(show);
            }
        }
        self.update_strip(app);
        self.ctl.invalidate();
    }
    fn image_width(&self, app: &App, m: &dyn TextMetrics) -> i32 {
        image_list(app, self.images).map_or(0, |il| il.slot(m))
    }
    /// The natural widths of the visible tabs.
    fn tab_widths(&self, app: &App, m: &dyn TextMetrics) -> Vec<(ComponentId, i32)> {
        let font = app.effective_font(self.id());
        let pad = m.character_cell().map_or(10, |c| c.cx);
        let img = self.image_width(app, m);
        let close = if self.show_close_buttons {
            m.character_cell().map_or(18, |c| c.cx * 2)
        } else {
            0
        };
        let mut tabs: Vec<(ComponentId, i32)> = self
            .tabbed_pages(app)
            .into_iter()
            .filter_map(|p| {
                let t = app.get::<TabSheet>(p)?;
                let img = if t.image_index >= 0 || self.on_get_image_index.is_assigned() {
                    img
                } else if t.icon.image().is_some() && m.character_cell().is_none() {
                    crate::picture::IconRef::SIZE + 6
                } else {
                    0
                };
                Some((
                    p,
                    m.text_width(&crate::menus::strip_accel(t.caption()), &font)
                        + 2 * pad
                        + img
                        + close,
                ))
            })
            .collect();
        if self.shrink_tabs && self.strip.scrolls() {
            // Never narrower than a few letters (and the close box).
            // (A fixed pixel floor clipped the captions to a few letters at a larger font: eight wide
            // letters of the tab's own font, so a caption of ordinary length is never cut.)
            let floor = m
                .character_cell()
                .map_or_else(
                    || m.text_width("MMMMMMMM", &font) + 2 * pad + close,
                    |c| c.cx * 6,
                )
                .max(2 * pad + close + 12);
            let widths: Vec<i32> = tabs.iter().map(|t| t.1).collect();
            for (t, w) in
                tabs.iter_mut().zip(
                    self.strip
                        .shrunk(self.ctl.width(), self.th(), &widths, floor),
                )
            {
                t.1 = w;
            }
        }
        tabs
    }
    /// Measures the tab rows again; re-aligns the pages when the strip
    /// changed size.
    fn update_strip(&mut self, app: &App) {
        self.strip.cells = app.metrics().character_cell().is_some();
        let tabs = self.tab_widths(app, app.metrics());
        let widths: Vec<i32> = tabs.iter().map(|(_, w)| *w).collect();
        if self
            .strip
            .measure(self.ctl.width(), self.ctl.height(), self.th(), &widths)
        {
            self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
        }
        // The active tab is never scrolled away.
        if let Some(i) = self.active.and_then(|a| tabs.iter().position(|t| t.0 == a))
            && self.strip.scroll_into_view(
                i,
                self.ctl.width(),
                self.ctl.height(),
                self.th(),
                &widths,
            )
        {
            self.ctl.invalidate();
        }
    }
    fn strip_widths(&self, app: &App) -> Vec<i32> {
        self.tab_widths(app, app.metrics())
            .into_iter()
            .map(|(_, w)| w)
            .collect()
    }
    /// The tab list: every page with a visible tab, its caption, and
    /// whether it is the active one (what the tab list button shows).
    pub fn tab_list(&self, app: &App) -> Vec<(ComponentId, String, bool)> {
        self.tabbed_pages(app)
            .into_iter()
            .filter_map(|p| {
                Some((
                    p,
                    app.get::<TabSheet>(p)?.caption().to_string(),
                    Some(p) == self.active,
                ))
            })
            .collect()
    }
    /// The first tab shown (scrolled past the others while they overflow).
    pub fn first_visible_tab(&self, app: &App) -> usize {
        self.strip.first_tab(
            self.ctl.width(),
            self.ctl.height(),
            self.th(),
            &self.strip_widths(app),
        )
    }
    /// Scrolls the tabs by `delta` (as the scroll buttons do).
    pub fn scroll_tabs(&mut self, app: &App, delta: i32) -> bool {
        let widths = self.strip_widths(app);
        let moved = self.strip.scroll_by(
            delta,
            self.ctl.width(),
            self.ctl.height(),
            self.th(),
            &widths,
        );
        if moved {
            self.ctl.invalidate();
        }
        moved
    }
    /// The scroll and tab list buttons (control coordinates).
    pub fn strip_buttons(&self, app: &App) -> StripButtons {
        self.strip.buttons(
            self.ctl.width(),
            self.ctl.height(),
            self.th(),
            &self.strip_widths(app),
        )
    }
    /// The tab list button was pressed: `OnTabList`, else a menu of the
    /// tabs (checked: the active one) under the button.
    pub fn show_tab_list(&mut self, app: &mut App) {
        let Some(r) = self.strip_buttons(app).list else {
            return;
        };
        let o = self.client_origin();
        let mut a = TabListArgs {
            pos: Point::new(r.left - o.x, r.bottom - o.y),
            handled: false,
        };
        crate::fire!(self.on_tab_list, app, self, &mut a);
        if a.handled {
            return;
        }
        let (pages, items): (Vec<ComponentId>, Vec<(String, bool)>) = self
            .tabbed_pages(app)
            .into_iter()
            .filter_map(|p| {
                Some((
                    p,
                    (
                        crate::menus::strip_accel(app.get::<TabSheet>(p)?.caption()),
                        Some(p) == self.active,
                    ),
                ))
            })
            .unzip();
        self.tab_list_pages = pages;
        TabMenu {
            owner: self.id(),
            pos: a.pos,
            items,
            slot: Self::tab_list_menu,
            pick: Self::pick_tab,
        }
        .show(app);
    }
    fn tab_list_menu(app: &mut App, id: ComponentId) -> Option<&mut Option<ComponentId>> {
        app.get_mut::<PageControl>(id)
            .map(|pc| &mut pc.tab_list_menu)
    }
    /// The tab list menu's choice: the `i`th page listed (pages may have
    /// changed while the menu was up: a page gone or hidden is not picked).
    fn pick_tab(app: &mut App, id: ComponentId, i: usize) {
        app.with_taken_as::<PageControl, _>(id, |app, pc| {
            if let Some(&page) = pc.tab_list_pages.get(i)
                && pc.tabbed_pages(app).contains(&page)
            {
                pc.select_page(app, Some(page));
            }
        });
    }
    /// The tab rectangles of the pages whose tab is visible, in control
    /// coordinates.
    #[inline(never)]
    pub fn tab_rects(&self, app: &App, m: &dyn TextMetrics) -> Vec<(ComponentId, Rect)> {
        self.lay_out_tabs(app, m).0
    }
    /// The tab rectangles and the natural tab widths they come from (one
    /// measuring of the captions).
    fn lay_out_tabs(&self, app: &App, m: &dyn TextMetrics) -> (Vec<(ComponentId, Rect)>, Vec<i32>) {
        let tabs = self.tab_widths(app, m);
        let widths: Vec<i32> = tabs.iter().map(|t| t.1).collect();
        let active = self.active.and_then(|a| tabs.iter().position(|t| t.0 == a));
        let rects = self.strip.layout(
            self.ctl.width(),
            self.ctl.height(),
            self.th(),
            &widths,
            active,
        );
        (tabs.into_iter().map(|t| t.0).zip(rects).collect(), widths)
    }
    /// `IndexOfTabAt`: the index (among the visible tabs) of the tab at
    /// `(x, y)` in control coordinates; -1 for none.
    pub fn index_of_tab_at(&self, app: &App, x: i32, y: i32) -> i32 {
        let rects: Vec<Rect> = self
            .tab_rects(app, app.metrics())
            .into_iter()
            .map(|t| t.1)
            .collect();
        tab_at(&rects, Point::new(x, y)).map_or(-1, |i| i as i32)
    }
    fn close_rect(&self, tab: Rect, m: &dyn TextMetrics) -> Rect {
        let w = m.character_cell().map_or(16, |c| c.cx * 2);
        Rect::new(
            tab.right - w - 2,
            tab.top + 2,
            tab.right - 2,
            tab.bottom - 2,
        )
    }
    #[inline(never)]
    fn hit(&self, app: &App, p: Point) -> Option<(ComponentId, bool)> {
        self.hit_in(&self.tab_rects(app, app.metrics()), app.metrics(), p)
    }
    /// The tab of `tabs` at `p`, and whether `p` is on its close button.
    fn hit_in(
        &self,
        tabs: &[(ComponentId, Rect)],
        m: &dyn TextMetrics,
        p: Point,
    ) -> Option<(ComponentId, bool)> {
        let &(page, r) = tabs.iter().find(|(_, r)| r.contains(p))?;
        Some((
            page,
            self.show_close_buttons && self.close_rect(r, m).contains(p),
        ))
    }
    /// A mouse position (client coordinates) in control coordinates.
    fn to_control(&self, x: i32, y: i32) -> Point {
        let o = self.client_origin();
        Point::new(x + o.x, y + o.y)
    }

    /// Closes `page` as its close button does: `OnCloseTab` may veto.
    fn close_tab(&mut self, app: &mut App, page: ComponentId) {
        let mut a = TabCloseArgs { page, allow: true };
        crate::fire!(self.on_close_tab, app, self, &mut a);
        if !a.allow {
            return;
        }
        // Move to the previous tab first; a veto in OnChanging keeps the
        // page open.
        let tabs = self.tabbed_pages(app);
        let moved = match tabs.iter().position(|p| *p == page) {
            Some(i) if self.active == Some(page) && tabs.len() > 1 => {
                self.select_page(app, Some(tabs[(i + tabs.len() - 1) % tabs.len()]))
            }
            _ => true,
        };
        if moved {
            app.destroy(page);
            // The page control is taken out of the application here, so
            // `child_list_changed` does not run.
            if self.active == Some(page) {
                self.active = None;
            }
            self.apply_visibility(app);
        }
    }
}

crate::impl_component!(PageControl, class = "PageControl", control = ctl);

impl Component for PageControl {
    fn loaded(&mut self, app: &mut App) {
        self.apply_visibility(app);
    }
    fn wants_idle(&self) -> bool {
        self.pending
    }
    fn idle(&mut self, app: &mut App) {
        if self.pending {
            self.apply_visibility(app);
        }
    }
}

impl Control for PageControl {
    fn client_insets(&self) -> Rect {
        self.strip.insets(self.th())
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        if self.strip.vertical() {
            matches!(key, VirtualKey::UP | VirtualKey::DOWN)
        } else {
            matches!(key, VirtualKey::LEFT | VirtualKey::RIGHT)
        }
    }
    fn resize(&mut self, app: &mut App) {
        self.update_strip(app);
        if !self.ctl.base.is_loading() {
            crate::fire!(self.ctl.on_resize, app, self, &mut ());
        }
    }
    fn child_list_changed(&mut self, app: &mut App, child: ComponentId, inserted: bool) {
        if app.get::<TabSheet>(child).is_none() {
            return;
        }
        if inserted
            && self.active.is_some()
            && self.active != Some(child)
            && let Some(c) = app.control_mut(child)
        {
            c.ctl_mut().set_visible(false);
        }
        if !inserted && self.active == Some(child) {
            self.active = None;
        }
        self.apply_visibility(app);
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left && args.button != MouseButton::Middle {
            return;
        }
        // Mouse coordinates are client relative; tabs sit outside the client.
        let p = self.to_control(args.x, args.y);
        self.last_tab_press = None;
        let middle = args.button == MouseButton::Middle;
        let (tabs, widths) = self.lay_out_tabs(app, app.metrics());
        let (w, h) = (self.ctl.width(), self.ctl.height());
        if let Some(b) = self.strip.button_at(w, h, self.th(), &widths, p) {
            if middle {
                return;
            }
            if b == StripButton::List {
                self.show_tab_list(app);
            } else if b == StripButton::Extra {
                crate::fire!(self.on_extra_click, app, self, &mut ());
            } else if self.strip.press(b, w, h, self.th(), &widths) {
                self.ctl.invalidate();
            }
            return;
        }
        self.strip_press = false;
        if args.button == MouseButton::Left
            && let Some((page, false)) = self.hit_in(&tabs, app.metrics(), p)
        {
            self.last_tab_press = Some(page);
        } else if args.button == MouseButton::Left
            && self.hit_in(&tabs, app.metrics(), p).is_none()
            && self.strip.show_tabs
        {
            let t = self.strip.thickness(self.th());
            self.strip_press = match self.strip.position {
                TabPosition::Top => p.y < t,
                TabPosition::Bottom => p.y >= h - t,
                _ => false,
            };
        }
        match self.hit_in(&tabs, app.metrics(), p) {
            // A middle click closes a closable tab anywhere on it.
            Some((page, close)) if close || (middle && self.show_close_buttons) => {
                self.close_tab(app, page)
            }
            Some((page, false))
                if !middle && self.allow_tab_docking && self.select_page(app, Some(page)) =>
            {
                self.press = Some((page, p));
            }
            Some((page, false))
                if !middle && self.select_page(app, Some(page)) && self.allow_tab_moving =>
            {
                self.drag = Some(page);
            }
            _ => {}
        }
    }
    fn dbl_click(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        // A double click is not the start of a drag.
        self.press = None;
        self.drag = None;
        if let Some(page) = self.last_tab_press.take()
            && self.pages(app).contains(&page)
        {
            let mut a = TabClickArgs { page };
            crate::fire!(self.on_tab_dbl_click, app, self, &mut a);
        } else if std::mem::take(&mut self.strip_press) {
            crate::fire!(self.on_strip_dbl_click, app, self, &mut ());
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.drag = None;
        if self.docking.is_some() {
            let pos = self.to_form(app, Point::new(args.x, args.y));
            self.end_docking(app, TabDragPhase::Drop, pos);
        }
        self.press = None;
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let p = self.to_control(args.x, args.y);
        // A docking drag: it starts once the mouse moved far enough.
        if let Some((page, from)) = self.press {
            let pos = self.to_form(app, Point::new(args.x, args.y));
            let step = if app.metrics().character_cell().is_some() {
                1
            } else {
                DRAG_START
            };
            if self.docking.is_none()
                && ((p.x - from.x).abs() >= step || (p.y - from.y).abs() >= step)
            {
                let mut a = TabDragArgs {
                    phase: TabDragPhase::Begin,
                    page,
                    pos,
                    allow: true,
                };
                crate::fire!(self.on_tab_drag, app, self, &mut a);
                if !a.allow || !app.exists(page) {
                    self.press = None;
                } else {
                    self.docking = Some(page);
                    self.drag_cursor = Some(self.ctl.cursor());
                    self.ctl.set_cursor(Cursor::Drag);
                }
            } else if self.docking == Some(page) {
                let mut a = TabDragArgs {
                    phase: TabDragPhase::Move,
                    page,
                    pos,
                    allow: true,
                };
                crate::fire!(self.on_tab_drag, app, self, &mut a);
            }
            if self.docking.is_some() {
                return;
            }
        }
        let hit = self.hit(app, p);
        if let Some(dragged) = self.drag
            && let Some((over, _)) = hit
            && over != dragged
        {
            let tabs = self.tabbed_pages(app);
            let pages = self.pages(app);
            let from = pages.iter().position(|q| *q == dragged);
            let to = pages.iter().position(|q| *q == over);
            if let (Some(from), Some(to)) = (from, to) {
                self.move_page(app, dragged, to);
                let tab_of = |id| tabs.iter().position(|t| *t == id).map_or(-1, |i| i as i32);
                let mut a = TabMovedArgs {
                    from_index: tab_of(dragged),
                    to_index: tab_of(over),
                };
                let _ = (from, to);
                crate::fire!(self.on_tab_moved, app, self, &mut a);
            }
        }
        let (hot, hot_close) = (hit.map(|h| h.0), hit.is_some_and(|h| h.1));
        if hot != self.hot || hot_close != self.hot_close {
            self.hot = hot;
            self.hot_close = hot_close;
            self.ctl.invalidate();
        }
        if self.strip.extra_button.is_some() && !self.extra_hint.is_empty() {
            let (w, h) = (self.ctl.width(), self.ctl.height());
            let widths = self.lay_out_tabs(app, app.metrics()).1;
            let over =
                self.strip.button_at(w, h, self.th(), &widths, p) == Some(StripButton::Extra);
            if over && self.extra_over.is_none() {
                self.extra_over = Some(self.ctl.hint().to_string());
                let hint = self.extra_hint.clone();
                self.ctl.set_hint(hint);
            } else if !over && let Some(old) = self.extra_over.take() {
                self.ctl.set_hint(old);
            }
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if let Some(old) = self.extra_over.take() {
            self.ctl.set_hint(old);
        }
        if self.hot.is_some() {
            self.hot = None;
            self.hot_close = false;
            self.ctl.invalidate();
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        // Escape cancels a docking drag.
        if args.key == Some(VirtualKey::ESCAPE) && self.docking.is_some() {
            self.end_docking(app, TabDragPhase::Cancel, Point::new(-1, -1));
            args.key = None;
            return;
        }
        match args.key {
            Some(VirtualKey::LEFT) | Some(VirtualKey::UP) => {
                self.select_next_page(app, false);
                args.key = None;
            }
            Some(VirtualKey::RIGHT) | Some(VirtualKey::DOWN) => {
                self.select_next_page(app, true);
                args.key = None;
            }
            _ => {}
        }
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let parent_color = self
            .ctl
            .parent()
            .map_or(info.color, |p| app.effective_color(p));
        self.strip
            .paint_frame(c, w, h, self.th(), parent_color, info.color);
        if !self.strip.show_tabs {
            return;
        }
        let coarse = c.character_cell().is_some();
        let il = image_list(app, self.images);
        let text_color = if info.enabled {
            Color::BTN_TEXT
        } else {
            Color::GRAY_TEXT
        };
        let flat = self.strip.modern() && !coarse;
        let tok = flat.then(crate::styles::tokens::current);
        let pad = c.character_cell().map_or(10, |cc| cc.cx);
        let (tabs, widths) = self.lay_out_tabs(app, c);
        let halign = Alignment::LeftJustify;
        for (i, &(p, r)) in tabs.iter().enumerate() {
            let Some(t) = app.get::<TabSheet>(p) else {
                continue;
            };
            if r.width() <= 0 {
                continue;
            }
            let active = Some(p) == self.active;
            let hot = Some(p) == self.hot;
            self.strip.paint_tab(c, r, active, hot, info.color);
            if self.strip.owner_draw {
                let state = OwnerDrawState {
                    selected: active,
                    focused: active && crate::visuals::focus_visible(info),
                    disabled: !info.enabled,
                    hot,
                    ..Default::default()
                };
                let mut a = DrawItemArgs {
                    index: i as i32,
                    rect: r,
                    state,
                    handled: false,
                };
                self.on_draw_tab.fire(app, self, c, &mut a);
                if a.handled {
                    continue;
                }
            }
            let mut x = r.left + pad;
            let mut image = TabImageArgs {
                tab_index: i as i32,
                image_index: t.image_index,
            };
            self.on_get_image_index.fire(app, self, c, &mut image);
            if let (Some(il), true) = (il, image.image_index >= 0) {
                il.draw(
                    c,
                    Point::new(x, r.top + (r.height() - il.height) / 2),
                    image.image_index,
                    info.enabled,
                );
                x += il.slot(c);
            } else if image.image_index < 0
                && !coarse
                && let Some(img) = t.icon.image()
            {
                // A bundled icon (drawn sharp at the DPI, in the style's
                // colors).
                let p = Point::new(x, r.top + (r.height() - img.height) / 2);
                if info.enabled {
                    c.draw_image(p, img)
                } else {
                    c.draw_image(p, &img.grayed())
                }
                x += img.width + 6;
            }
            let close_w = if self.show_close_buttons {
                self.close_rect(r, c).width() + 2
            } else {
                0
            };
            // Flat tabs: the active one in full text color, the others muted (still >= 4.5:1).
            let text_color = match &tok {
                Some(_) if info.enabled && crate::visuals::ml::on() => {
                    if active {
                        crate::visuals::ml::primary()
                    } else {
                        crate::visuals::ml::on_variant()
                    }
                }
                Some(t) if info.enabled => {
                    if active {
                        t.text
                    } else {
                        t.text_muted
                    }
                }
                _ => text_color,
            };
            let text_r = Rect::new(x, r.top, r.right - pad.min(close_w.max(pad)), r.bottom);
            if t.tab_italic {
                draw_tab_caption(
                    c,
                    text_r,
                    t.caption(),
                    &info.font.clone().with_style(FontStyle::Italic),
                    text_color,
                    halign,
                );
            } else {
                draw_tab_caption(c, text_r, t.caption(), &info.font, text_color, halign);
            }
            if self.show_close_buttons {
                let cr = self.close_rect(r, c);
                if hot && self.hot_close && !coarse {
                    c.fill_rect(cr, down_fill());
                }
                if coarse {
                    c.text_rect(
                        cr,
                        "x",
                        &info.font,
                        text_color,
                        Alignment::Center,
                        TextLayout::Center,
                    );
                } else if active || hot {
                    draw_cross(c, cr, text_color);
                }
            }
        }
        if !coarse
            && let Some(&(_, r)) = tabs.iter().find(|(p, _)| Some(*p) == self.active)
            && r.width() > 0
        {
            crate::visuals::focus_ring(c, info, r, 0);
        }
        if (self.active_accent || flat)
            && let Some(&(_, r)) = tabs.iter().find(|(p, _)| Some(*p) == self.active)
            && r.width() > 0
        {
            let mat = flat && crate::visuals::ml::on();
            let t = if coarse {
                1
            } else if mat {
                3
            } else {
                2
            };
            // Flat tabs: the indicator on the edge the theme says (VS Code's `tab.activeBorderTop` / `tab.activeBorder`).
            let at_top = if mat {
                self.strip.position == TabPosition::Bottom
            } else {
                tok.as_ref()
                    .map_or(self.strip.position == TabPosition::Top, |t| {
                        t.tab_indicator_top == (self.strip.position == TabPosition::Top)
                    })
            };
            let bar = match self.strip.position {
                TabPosition::Top | TabPosition::Bottom if flat => {
                    if at_top {
                        Rect::new(r.left, r.top, r.right, r.top + t)
                    } else {
                        Rect::new(r.left, r.bottom - t, r.right, r.bottom)
                    }
                }
                TabPosition::Top => Rect::new(r.left, r.top, r.right, r.top + t),
                TabPosition::Bottom => Rect::new(r.left, r.bottom - t, r.right, r.bottom),
                TabPosition::Left => Rect::new(r.left, r.top, r.left + t, r.bottom),
                TabPosition::Right => Rect::new(r.right - t, r.top, r.right, r.bottom),
            };
            if mat {
                crate::visuals::ml::fill_rr(c, bar, 2, crate::visuals::ml::primary());
            } else {
                c.fill_rect(
                    bar,
                    tok.as_ref().map_or_else(drop_accent, |t| t.tab_indicator),
                );
            }
        }
        self.strip
            .paint_buttons(c, w, h, self.th(), &widths, parent_color, info.enabled);
        if let Some(hint) = self.drop_hint {
            paint_drop_hint(c, w, h, &tabs, hint, self.strip.vertical(), coarse);
        }
    }
}

crate::published! {
    impl PageControl {
        @base ctl;
        ActivePage: Ref { get(s) s.active; set(s, v) s.set_active_page(v); }
        Images: Ref (images, set_images);
        TabHeight: Int (tab_height, set_tab_height);
        TabWidth: Int { get(s) s.strip.tab_width; set(s, v) s.set_tab_width(v); }
        TabPosition: Ident { get(s) s.strip.position; set(s, v) s.set_tab_position(v); }
        MultiLine: Bool { get(s) s.strip.multi_line; set(s, v) s.set_multi_line(v); }
        Style: Ident { get(s) s.strip.style; set(s, v) s.set_style(v); }
        ShowTabs: Bool { get(s) s.strip.show_tabs; set(s, v) s.set_show_tabs(v); }
        HotTrack: Bool { get(s) s.strip.hot_track; set(s, v) s.set_hot_track(v); }
        OwnerDraw: Bool { get(s) s.strip.owner_draw; set(s, v) s.set_owner_draw(v); }
        ShowCloseButtons: Bool (show_close_buttons, set_show_close_buttons);
        AllowTabMoving: Bool (allow_tab_moving, set_allow_tab_moving);
        AllowTabDocking: Bool (allow_tab_docking, set_allow_tab_docking);
        ShrinkTabs: Bool (shrink_tabs, set_shrink_tabs);
        TabListButton: Bool { get(s) s.strip.tab_list_button; set(s, v) s.set_tab_list_button(v); }
        Transition: Ident { get(s) s.transition.kind; set(s, v) s.transition.kind = v; }
        TransitionDuration: Int { get(s) s.transition.duration; set(s, v) s.transition.duration = v; }
        OnChange: Event (on_change);
        OnChanging: Event (on_changing);
        OnCloseTab: Event (on_close_tab);
        OnTabList: Event (on_tab_list);
        OnTabMoved: Event (on_tab_moved);
        OnTabDrag: Event (on_tab_drag);
        OnTabDblClick: Event (on_tab_dbl_click);
        OnDrawTab: Event (on_draw_tab);
        OnGetImageIndex: Event (on_get_image_index);
    }
}

// ---------------------------------------------------------------------------
// TabControl
// ---------------------------------------------------------------------------

/// `OnChanging` of a [`TabControl`].
#[derive(Clone, Debug, PartialEq)]
pub struct TabIndexChangingArgs {
    pub new_index: i32,
    pub allow: bool,
}

/// `TabControl`: a tab strip over one client area (no pages: the
/// application shows what goes with `TabIndex`).
#[derive(Debug)]
pub struct TabControl {
    pub ctl: ControlBase,
    tabs: crate::strings::Strings,
    tab_index: i32,
    pub(crate) images: Option<ComponentId>,
    pub(crate) tab_height: i32,
    pub(crate) strip: TabStrip,
    pub(crate) allow_tab_moving: bool,
    pending: bool,
    hot: Option<usize>,
    drag: Option<usize>,
    tab_list_menu: Option<ComponentId>,
    pub on_change: Event<()>,
    pub on_changing: Event<TabIndexChangingArgs>,
    pub on_tab_moved: Event<TabMovedArgs>,
    pub on_draw_tab: PaintEvent<DrawItemArgs>,
    pub on_get_image_index: PaintEvent<TabImageArgs>,
}

impl Default for TabControl {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(289, 193);
        ctl.tab_stop = true;
        TabControl {
            ctl,
            tabs: crate::strings::Strings::new(),
            tab_index: -1,
            images: None,
            tab_height: 24,
            strip: TabStrip::default(),
            allow_tab_moving: false,
            pending: false,
            hot: None,
            drag: None,
            tab_list_menu: None,
            on_change: Event::new(),
            on_changing: Event::new(),
            on_tab_moved: Event::new(),
            on_draw_tab: PaintEvent::new(),
            on_get_image_index: PaintEvent::new(),
        }
    }
}

impl TabControl {
    /// The tab height in effect: Material tabs are at least a row (48 dp on touch) high.
    fn th(&self) -> i32 {
        if self.strip.cells {
            // (On a character grid the tabs are whole rows, so a column of them has no gaps between its tabs.)
            let row = crate::types::CELL_SIZE.cy;
            ((self.tab_height + row / 2) / row).max(1) * row
        } else if crate::visuals::ml::on() && self.strip.style == TabStyle::Tabs {
            self.tab_height.max(crate::visuals::ml::row_h())
        } else {
            self.tab_height
        }
    }
    crate::property! {
        /// `Images`: the image list of the tabs (tab `i` shows image `i`
        /// unless `OnGetImageIndex` says otherwise).
        images, set_images: Option<ComponentId> => Dirty::PAINT;
        /// `AllowTabMoving`: drag a tab to move it (`OnTabMoved`).
        allow_tab_moving, set_allow_tab_moving: bool;
    }
    strip_props! {
        /// `TabPosition`: the side the tabs are on.
        position, set_tab_position: TabPosition;
        /// `MultiLine`: more rows of tabs instead of cutting them off.
        multi_line, set_multi_line: bool;
        /// `Style`: tabs or buttons.
        style, set_style: TabStyle;
        /// `ShowTabs`: false hides the tab strip.
        show_tabs, set_show_tabs: bool;
        /// `TabWidth`: every tab this wide (0: fit the caption).
        tab_width, set_tab_width: i32;
        /// `HotTrack`: light the tab under the mouse.
        hot_track, set_hot_track: bool;
        /// `OwnerDraw`: `OnDrawTab` draws the tabs' contents.
        owner_draw, set_owner_draw: bool;
    }
    /// `TabHeight`: the height of a tab.
    pub fn tab_height(&self) -> i32 {
        self.tab_height
    }
    /// `TabHeight`: the height of a tab.
    pub fn set_tab_height(&mut self, v: i32) {
        if v != self.tab_height {
            self.tab_height = v;
            self.pending = true;
            self.ctl.mark_dirty(Dirty::PAINT | Dirty::LAYOUT);
        }
    }
    /// The rows (columns) of tabs, as last measured.
    pub fn row_count(&self) -> i32 {
        self.strip.rows
    }
    /// `Tabs`: the tab captions.
    pub fn tabs(&self) -> &crate::strings::Strings {
        &self.tabs
    }
    /// `Tabs`: replaces the tab captions; `TabIndex` stays within them.
    pub fn set_tabs(&mut self, v: Vec<String>) {
        self.tabs.set_from_vec(v);
        if self.tab_index < 0 && !self.tabs.is_empty() {
            self.tab_index = 0;
        }
        if self.tab_index >= self.tabs.len() as i32 {
            self.tab_index = self.tabs.len() as i32 - 1;
        }
        self.pending = true;
        self.ctl.invalidate();
    }
    /// `TabIndex`: the selected tab; -1 for none.
    pub fn tab_index(&self) -> i32 {
        self.tab_index
    }
    /// `TabIndex`: selects a tab without `OnChanging` / `OnChange`.
    pub fn set_tab_index(&mut self, i: i32) {
        let i = i.clamp(-1, self.tabs.len() as i32 - 1);
        if i != self.tab_index {
            self.tab_index = i;
            self.ctl.invalidate();
        }
    }
    /// `TabIndex := i` with `OnChanging` / `OnChange`.
    pub fn select_tab(&mut self, app: &mut App, i: i32) -> bool {
        let i = i.clamp(-1, self.tabs.len() as i32 - 1);
        if i == self.tab_index {
            return true;
        }
        let mut a = TabIndexChangingArgs {
            new_index: i,
            allow: true,
        };
        crate::fire!(self.on_changing, app, self, &mut a);
        if !a.allow {
            return false;
        }
        self.tab_index = i;
        self.update_strip(app);
        self.ctl.invalidate();
        crate::fire!(self.on_change, app, self, &mut ());
        true
    }
    fn widths(&self, m: &dyn TextMetrics, font: &Font, img: i32) -> Vec<i32> {
        let pad = m.character_cell().map_or(10, |c| c.cx);
        self.tabs
            .iter()
            .map(|t| m.text_width(&crate::menus::strip_accel(t), font) + 2 * pad + img)
            .collect()
    }
    fn image_width(&self, app: &App) -> i32 {
        image_list(app, self.images).map_or(0, |il| il.width + 4)
    }
    /// The tab rectangles, in control coordinates (no images counted).
    pub fn tab_rects(&self, m: &dyn TextMetrics, font: &Font) -> Vec<Rect> {
        self.rects(m, font, 0)
    }
    fn rects(&self, m: &dyn TextMetrics, font: &Font, img: i32) -> Vec<Rect> {
        self.layout_of(&self.widths(m, font, img))
    }
    /// The tab rectangles for natural tab widths `widths`.
    fn layout_of(&self, widths: &[i32]) -> Vec<Rect> {
        let active = usize::try_from(self.tab_index).ok();
        self.strip.layout(
            self.ctl.width(),
            self.ctl.height(),
            self.th(),
            widths,
            active,
        )
    }
    #[inline(never)]
    fn app_rects(&self, app: &App) -> Vec<Rect> {
        let font = app.effective_font(self.ctl.base.id());
        self.rects(app.metrics(), &font, self.image_width(app))
    }
    /// `IndexOfTabAt`: the tab at `(x, y)` in control coordinates; -1 for none.
    pub fn index_of_tab_at(&self, app: &App, x: i32, y: i32) -> i32 {
        tab_at(&self.app_rects(app), Point::new(x, y)).map_or(-1, |i| i as i32)
    }
    fn update_strip(&mut self, app: &App) {
        self.strip.cells = app.metrics().character_cell().is_some();
        self.pending = false;
        let widths = self.app_widths(app);
        if self
            .strip
            .measure(self.ctl.width(), self.ctl.height(), self.th(), &widths)
        {
            self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
        }
        if let Ok(i) = usize::try_from(self.tab_index)
            && self.strip.scroll_into_view(
                i,
                self.ctl.width(),
                self.ctl.height(),
                self.th(),
                &widths,
            )
        {
            self.ctl.invalidate();
        }
    }
    fn app_widths(&self, app: &App) -> Vec<i32> {
        let font = app.effective_font(self.ctl.base.id());
        self.widths(app.metrics(), &font, self.image_width(app))
    }
    /// Scrolls the tabs by `delta` (as the scroll buttons do).
    pub fn scroll_tabs(&mut self, app: &App, delta: i32) -> bool {
        let widths = self.app_widths(app);
        let moved = self.strip.scroll_by(
            delta,
            self.ctl.width(),
            self.ctl.height(),
            self.th(),
            &widths,
        );
        if moved {
            self.ctl.invalidate();
        }
        moved
    }
    /// The scroll and tab list buttons (control coordinates).
    pub fn strip_buttons(&self, app: &App) -> StripButtons {
        self.strip.buttons(
            self.ctl.width(),
            self.ctl.height(),
            self.th(),
            &self.app_widths(app),
        )
    }
    /// The tab list button: a menu of the tabs under it.
    fn show_tab_list(&mut self, app: &mut App) {
        let widths = self.app_widths(app);
        let Some(r) = self
            .strip
            .buttons(self.ctl.width(), self.ctl.height(), self.th(), &widths)
            .list
        else {
            return;
        };
        let o = self.client_origin();
        let pos = Point::new(r.left - o.x, r.bottom - o.y);
        let items = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| (crate::menus::strip_accel(t), i as i32 == self.tab_index))
            .collect();
        TabMenu {
            owner: self.ctl.base.id(),
            pos,
            items,
            slot: Self::tab_list_menu,
            pick: Self::pick_tab,
        }
        .show(app);
    }
    fn tab_list_menu(app: &mut App, id: ComponentId) -> Option<&mut Option<ComponentId>> {
        app.get_mut::<TabControl>(id).map(|t| &mut t.tab_list_menu)
    }
    fn pick_tab(app: &mut App, id: ComponentId, i: usize) {
        app.with_taken_as::<TabControl, _>(id, |app, t| t.select_tab(app, i as i32));
    }
    fn to_control(&self, x: i32, y: i32) -> Point {
        let o = self.client_origin();
        Point::new(x + o.x, y + o.y)
    }
}

crate::impl_component!(TabControl, class = "TabControl", control = ctl);

impl Component for TabControl {
    fn loaded(&mut self, app: &mut App) {
        self.update_strip(app);
    }
    fn wants_idle(&self) -> bool {
        self.pending
    }
    fn idle(&mut self, app: &mut App) {
        self.update_strip(app);
    }
}

impl Control for TabControl {
    fn client_insets(&self) -> Rect {
        self.strip.insets(self.th())
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        if self.strip.vertical() {
            matches!(key, VirtualKey::UP | VirtualKey::DOWN)
        } else {
            matches!(key, VirtualKey::LEFT | VirtualKey::RIGHT)
        }
    }
    fn resize(&mut self, app: &mut App) {
        self.update_strip(app);
        if !self.ctl.base.is_loading() {
            crate::fire!(self.ctl.on_resize, app, self, &mut ());
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        let p = self.to_control(args.x, args.y);
        let widths = self.app_widths(app);
        let (w, h) = (self.ctl.width(), self.ctl.height());
        if let Some(b) = self.strip.button_at(w, h, self.th(), &widths, p) {
            if b == StripButton::List {
                self.show_tab_list(app);
            } else if self.strip.press(b, w, h, self.th(), &widths) {
                self.ctl.invalidate();
            }
            return;
        }
        if let Some(i) = tab_at(&self.layout_of(&widths), p)
            && self.select_tab(app, i as i32)
            && self.allow_tab_moving
        {
            self.drag = Some(i);
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.drag = None;
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let p = self.to_control(args.x, args.y);
        let hot = tab_at(&self.app_rects(app), p);
        if let (Some(from), Some(to)) = (self.drag, hot)
            && from != to
        {
            let mut v = self.tabs.to_vec();
            move_item(&mut v, from, to);
            self.tabs.set_from_vec(v);
            self.tab_index = to as i32;
            self.drag = Some(to);
            self.pending = true;
            let mut a = TabMovedArgs {
                from_index: from as i32,
                to_index: to as i32,
            };
            crate::fire!(self.on_tab_moved, app, self, &mut a);
        }
        if hot != self.hot {
            self.hot = hot;
            self.ctl.invalidate();
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.hot.take().is_some() {
            self.ctl.invalidate();
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let n = self.tabs.len() as i32;
        if n == 0 {
            return;
        }
        let i = match args.key {
            Some(VirtualKey::LEFT) | Some(VirtualKey::UP) => (self.tab_index - 1 + n) % n,
            Some(VirtualKey::RIGHT) | Some(VirtualKey::DOWN) => (self.tab_index + 1) % n,
            _ => return,
        };
        self.select_tab(app, i);
        args.key = None;
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let parent_color = self
            .ctl
            .parent()
            .map_or(info.color, |p| app.effective_color(p));
        self.strip
            .paint_frame(c, w, h, self.th(), parent_color, info.color);
        if !self.strip.show_tabs {
            return;
        }
        let il = image_list(app, self.images);
        let text_color = if info.enabled {
            Color::BTN_TEXT
        } else {
            Color::GRAY_TEXT
        };
        let pad = c.character_cell().map_or(10, |cc| cc.cx);
        let img_w = il.map_or(0, |il| il.width + 4);
        let widths = self.widths(c, &info.font, img_w);
        for (i, r) in self.layout_of(&widths).into_iter().enumerate() {
            if r.width() <= 0 {
                continue;
            }
            let active = i as i32 == self.tab_index;
            let hot = Some(i) == self.hot;
            self.strip.paint_tab(c, r, active, hot, info.color);
            if self.strip.owner_draw {
                let state = OwnerDrawState {
                    selected: active,
                    focused: active && crate::visuals::focus_visible(info),
                    disabled: !info.enabled,
                    hot,
                    ..Default::default()
                };
                let mut a = DrawItemArgs {
                    index: i as i32,
                    rect: r,
                    state,
                    handled: false,
                };
                self.on_draw_tab.fire(app, self, c, &mut a);
                if a.handled {
                    continue;
                }
            }
            let caption = self.tabs.get(i).unwrap_or("");
            let material =
                self.strip.modern() && c.character_cell().is_none() && crate::visuals::ml::on();
            let text_color = if material && info.enabled {
                if active {
                    crate::visuals::ml::primary()
                } else {
                    crate::visuals::ml::on_variant()
                }
            } else {
                text_color
            };
            if material && active {
                let bar = if self.strip.position == TabPosition::Bottom {
                    Rect::new(r.left, r.top, r.right, r.top + 3)
                } else {
                    Rect::new(r.left, r.bottom - 3, r.right, r.bottom)
                };
                crate::visuals::ml::fill_rr(c, bar, 2, crate::visuals::ml::primary());
            }
            let mut image = TabImageArgs {
                tab_index: i as i32,
                image_index: if il.is_some() { i as i32 } else { -1 },
            };
            self.on_get_image_index.fire(app, self, c, &mut image);
            if let (Some(il), true) = (il, image.image_index >= 0) {
                let x = r.left + pad;
                il.draw(
                    c,
                    Point::new(x, r.top + (r.height() - il.height) / 2),
                    image.image_index,
                    info.enabled,
                );
                let text_r = Rect::new(x + il.width + 4, r.top, r.right - pad, r.bottom);
                draw_tab_caption(
                    c,
                    text_r,
                    caption,
                    &info.font,
                    text_color,
                    Alignment::LeftJustify,
                );
            } else {
                draw_tab_caption(c, r, caption, &info.font, text_color, Alignment::Center);
            }
            if active && c.character_cell().is_none() {
                crate::visuals::focus_ring(c, info, r, 0);
            }
        }
        self.strip
            .paint_buttons(c, w, h, self.th(), &widths, parent_color, info.enabled);
    }
}

crate::published! {
    impl TabControl {
        @base ctl;
        Tabs: Strings { get(s) s.tabs.to_vec(); set(s, v) s.set_tabs(v); }
        TabIndex: Int { get(s) s.tab_index; set(s, v) s.set_tab_index(v); }
        Images: Ref (images, set_images);
        TabHeight: Int (tab_height, set_tab_height);
        TabWidth: Int { get(s) s.strip.tab_width; set(s, v) s.set_tab_width(v); }
        TabPosition: Ident { get(s) s.strip.position; set(s, v) s.set_tab_position(v); }
        MultiLine: Bool { get(s) s.strip.multi_line; set(s, v) s.set_multi_line(v); }
        Style: Ident { get(s) s.strip.style; set(s, v) s.set_style(v); }
        ShowTabs: Bool { get(s) s.strip.show_tabs; set(s, v) s.set_show_tabs(v); }
        HotTrack: Bool { get(s) s.strip.hot_track; set(s, v) s.set_hot_track(v); }
        OwnerDraw: Bool { get(s) s.strip.owner_draw; set(s, v) s.set_owner_draw(v); }
        AllowTabMoving: Bool (allow_tab_moving, set_allow_tab_moving);
        OnChange: Event (on_change);
        OnChanging: Event (on_changing);
        OnTabMoved: Event (on_tab_moved);
        OnDrawTab: Event (on_draw_tab);
        OnGetImageIndex: Event (on_get_image_index);
    }
}

/// Registers the argument types of the page controls' events (called from
/// `cardpanel::register_classes`: `comctrls` belongs to no package).
pub(crate) fn register_tab_args() {
    crate::event::register_paint_args_type::<TabImageArgs>("ccl::comctrls::TabImageArgs");
    crate::event::register_args_type::<TabMovedArgs>("ccl::comctrls::TabMovedArgs");
    crate::event::register_args_type::<TabListArgs>("ccl::comctrls::TabListArgs");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_tabs_stack_down_the_side() {
        let mut s = TabStrip {
            position: TabPosition::Left,
            ..Default::default()
        };
        assert!(s.measure(200, 100, 20, &[50, 70, 40]));
        let r = s.layout(200, 100, 20, &[50, 70, 40], Some(1));
        assert_eq!(r[0], Rect::new(2, 2, 70, 22), "a tab not active sits back");
        assert_eq!(r[1], Rect::new(0, 22, 70, 42));
        assert_eq!(s.insets(20), Rect::new(72, 2, 2, 2));
        let s = TabStrip {
            position: TabPosition::Right,
            side_width: 70,
            ..Default::default()
        };
        assert_eq!(
            s.layout(200, 100, 20, &[50], None)[0],
            Rect::new(130, 2, 198, 22)
        );
    }

    #[test]
    fn a_single_row_scrolls_with_buttons_and_a_tab_list() {
        let widths = [40, 40, 40, 40, 40];
        let mut s = TabStrip::default();
        assert_eq!(
            s.buttons(400, 100, 20, &widths),
            StripButtons::default(),
            "it fits: no buttons"
        );
        s.tab_list_button = true;
        let b = s.buttons(400, 100, 20, &widths);
        assert!(
            b.scroll.is_none() && b.list.is_some(),
            "the list button on request"
        );
        s.tab_list_button = false;
        // 5 x 40 = 200 does not fit 150: scroll buttons and the list (15 each).
        assert!(s.overflows(150, 20, &widths));
        let b = s.buttons(150, 100, 20, &widths);
        let (prev, next) = b.scroll.unwrap();
        assert_eq!(
            (prev.width(), next.width(), b.list.unwrap().width()),
            (15, 15, 15)
        );
        let r = s.layout(150, 100, 20, &widths, Some(0));
        assert!(r[0].width() > 0 && r[1].width() > 0);
        assert_eq!(
            r[2],
            Rect::default(),
            "cut off before the buttons, not drawn under them"
        );
        assert!(s.scroll_by(1, 150, 100, 20, &widths));
        let r = s.layout(150, 100, 20, &widths, Some(0));
        assert_eq!(r[0], Rect::default(), "scrolled away");
        assert_eq!(r[1].left, 2);
        // Scrolling into view: the last tab.
        assert!(s.scroll_into_view(4, 150, 100, 20, &widths));
        let r = s.layout(150, 100, 20, &widths, Some(4));
        assert!(r[4].width() > 0 && r[4].right <= prev.left);
        assert!(
            !s.scroll_by(1, 150, 100, 20, &widths),
            "nothing after the last tab"
        );
        // Wider again: everything shows from the first tab.
        assert_eq!(s.first_tab(400, 100, 20, &widths), 0);
        assert_eq!(
            s.button_at(150, 100, 20, &widths, Point::new(prev.left + 2, 5)),
            Some(StripButton::Previous)
        );
    }

    #[test]
    fn shrinking_tabs_fit_a_narrow_strip_by_water_filling() {
        let s = TabStrip::default();
        // Fit already: unchanged.
        assert_eq!(s.shrunk(400, 24, &[80, 90, 70], 40), [80, 90, 70]);
        // 260 of tabs in 240 (236 after the margin): the longer ones share what the short one leaves.
        assert_eq!(s.shrunk(240, 24, &[100, 100, 60], 40), [88, 88, 60]);
        // Not even at the floor: left to scroll.
        assert_eq!(s.shrunk(100, 24, &[100, 100, 100], 40), [100, 100, 100]);
        // The tab list button takes its room (19).
        let s = TabStrip {
            tab_list_button: true,
            ..Default::default()
        };
        assert_eq!(s.shrunk(240, 24, &[100, 100, 60], 40), [78, 78, 60]);
    }

    #[test]
    fn the_tab_list_button_takes_room_from_the_tabs() {
        // 3 x 40 = 120 fits 130 alone, not beside the list button (16).
        let widths = [40, 40, 40];
        let mut s = TabStrip::default();
        assert!(!s.overflows(130, 20, &widths));
        s.tab_list_button = true;
        assert!(
            s.overflows(130, 20, &widths),
            "the button covers the last tab"
        );
        let b = s.buttons(130, 100, 20, &widths);
        let list = b.list.unwrap();
        assert!(b.scroll.is_some());
        let r = s.layout(130, 100, 20, &widths, Some(0));
        assert!(
            r.iter().all(|r| r.width() == 0 || r.right <= list.left),
            "no tab under the buttons: {r:?}"
        );
        // Buttons style: the gap after the last tab is not needed room.
        let s = TabStrip {
            style: TabStyle::Buttons,
            ..Default::default()
        };
        let w = 4 + s.run(&widths) - 2;
        assert!(
            !s.overflows(w, 20, &widths),
            "the last tab fits without its trailing gap"
        );
    }

    #[test]
    fn multi_line_wraps_into_rows() {
        let mut s = TabStrip {
            multi_line: true,
            ..Default::default()
        };
        s.measure(100, 100, 20, &[40, 40, 40, 40]);
        assert_eq!(s.rows(), 2);
        assert_eq!(s.insets(20), Rect::new(2, 42, 2, 2));
        let r = s.layout(100, 100, 20, &[40, 40, 40, 40], None);
        assert_eq!(r[2].top, 22, "the third tab starts the second row");
        let mut s = TabStrip {
            position: TabPosition::Bottom,
            ..Default::default()
        };
        s.measure(100, 100, 20, &[40, 40, 40]);
        assert_eq!(s.rows(), 1, "one row, cut off, without MultiLine");
        assert_eq!(
            s.layout(100, 100, 20, &[40], Some(0))[0],
            Rect::new(2, 80, 42, 100)
        );
    }
}
