//! Tab strips without pages: `TabBar` (JVCL's `TJvTabBar`: closable,
//! movable document tabs with a modified marker and scroll buttons) and
//! `TabSet` (VCL's sheet tabs, Excel style, under a grid or a view).
//! Both run on [`TabRow`].

use crate::app::App;
use crate::collection::{Collection, CollectionItem};
use crate::comctrls::{
    TabIndexChangingArgs, TabMovedArgs, down_fill, down_frame, hot_fill, tab_fill,
};
use crate::component::{Component, ComponentId};
use crate::containers::{draw_side_chevron, text_color};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, PenStyle, TextMetrics, fit_text};
use crate::imglist::ImageList;
use crate::messages::*;
use crate::ownerdraw::{DrawItemArgs, OwnerDrawState, PaintEvent};
use crate::strings::Strings;
use crate::types::*;

crate::ccl_enum! {
    /// `Orientation` of a [`TabBar`] / `TabPosition` of a [`TabSet`]: tabs
    /// on a line above the content (`toTop`) or hanging below it (`toBottom`).
    #[derive(Default)]
    pub enum TabBarOrientation {
        #[default]
        Top => "toTop",
        Bottom => "toBottom",
    }
}

/// `OnTabClosing` / `OnTabClosed` (and `OnTabSelected`): tab `index`;
/// `allow` false keeps it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabBarArgs {
    pub index: i32,
    pub allow: bool,
}

/// What a tab row shows for one tab.
#[derive(Clone, Debug, Default)]
pub struct TabInfo {
    pub caption: String,
    pub image_index: i32,
    pub modified: bool,
    pub enabled: bool,
    pub visible: bool,
}

/// What a click or drag on a [`TabRow`] asks of its control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabAction {
    Select(usize),
    Close(usize),
    Move(usize, usize),
}

/// The engine of a page-free tab strip: geometry, hit testing, scrolling,
/// dragging and painting.  The control keeps the tabs and fires events.
#[derive(Clone, Debug)]
pub struct TabRow {
    pub tab_index: i32,
    pub orientation: TabBarOrientation,
    pub close_button: bool,
    pub allow_tab_moving: bool,
    pub images: Option<ComponentId>,
    /// The first tab shown (scrolled past the others).
    pub first: usize,
    hot: Option<usize>,
    hot_close: bool,
    drag: Option<usize>,
    /// The hot tab's color fading in and out (the control calls
    /// [`crate::visuals::animate`] with it).
    pub(crate) fade: crate::visuals::HoverFade,
}

impl Default for TabRow {
    fn default() -> Self {
        TabRow {
            tab_index: -1,
            orientation: TabBarOrientation::Top,
            close_button: true,
            allow_tab_moving: true,
            images: None,
            first: 0,
            hot: None,
            hot_close: false,
            drag: None,
            fade: crate::visuals::HoverFade::new(),
        }
    }
}

/// Where a row's parts are: per tab its rectangle (`None`: hidden or
/// scrolled away), and the scroll buttons when the tabs overflow.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabRowLayout {
    pub tabs: Vec<Option<Rect>>,
    pub scroll: Option<(Rect, Rect)>,
}

impl TabRow {
    fn image_list<'a>(&self, app: &'a App) -> Option<&'a ImageList> {
        app.get::<ImageList>(self.images?)
    }
    fn tab_width(&self, m: &dyn TextMetrics, font: &Font, t: &TabInfo, img: i32) -> i32 {
        let pad = m
            .character_cell()
            .map_or(if crate::visuals::ml::on() { 16 } else { 10 }, |c| c.cx);
        let mut w = m.text_width(&t.caption, font) + 2 * pad;
        if t.image_index >= 0 {
            w += img;
        }
        if t.modified {
            w += m.text_width("*", font);
        }
        if self.close_button {
            w += m.character_cell().map_or(16, |c| c.cx * 2);
        }
        w
    }
    /// The parts of a `w` x `h` row of `tabs`.
    pub fn layout(
        &self,
        m: &dyn TextMetrics,
        font: &Font,
        w: i32,
        h: i32,
        img: i32,
        tabs: &[TabInfo],
    ) -> TabRowLayout {
        let widths: Vec<i32> = tabs
            .iter()
            .map(|t| {
                if t.visible {
                    self.tab_width(m, font, t, img)
                } else {
                    0
                }
            })
            .collect();
        let total: i32 = widths.iter().sum::<i32>() + 4;
        let btn = m.character_cell().map_or(16, |c| c.cx * 2);
        let scroll = (total > w).then(|| {
            (
                Rect::new(w - 2 * btn, 0, w - btn, h),
                Rect::new(w - btn, 0, w, h),
            )
        });
        let right = if scroll.is_some() { w - 2 * btn } else { w };
        let first = if scroll.is_some() {
            self.first.min(tabs.len().saturating_sub(1))
        } else {
            0
        };
        // (The Material strip is flat: its tabs fill the row.)
        let inset = if crate::visuals::ml::on() && m.character_cell().is_none() {
            0
        } else {
            2
        };
        let (top, bottom) = match self.orientation {
            TabBarOrientation::Top => (inset, h),
            TabBarOrientation::Bottom => (0, h - inset),
        };
        let mut x = inset;
        let tabs = widths
            .iter()
            .enumerate()
            .map(|(i, tw)| {
                if i < first || *tw == 0 || x >= right {
                    return None;
                }
                let r = Rect::new(x, top, (x + tw).min(right), bottom);
                x += tw;
                Some(r)
            })
            .collect();
        TabRowLayout { tabs, scroll }
    }
    fn close_rect(tab: Rect, m: &dyn TextMetrics) -> Rect {
        let w = m.character_cell().map_or(14, |c| c.cx * 2);
        let h = tab.height().min(w);
        let top = tab.top + (tab.height() - h) / 2;
        Rect::new(tab.right - w - 3, top, tab.right - 3, top + h)
    }
    /// The tab at `p` and whether on its close box.
    fn hit(&self, l: &TabRowLayout, m: &dyn TextMetrics, p: Point) -> Option<(usize, bool)> {
        l.tabs.iter().enumerate().find_map(|(i, r)| {
            let r = (*r)?;
            r.contains(p)
                .then(|| (i, self.close_button && Self::close_rect(r, m).contains(p)))
        })
    }
    /// A left or middle button press at `p`: scrolls, or asks to select or
    /// close a tab.
    pub fn mouse_down(
        &mut self,
        l: &TabRowLayout,
        m: &dyn TextMetrics,
        p: Point,
        button: MouseButton,
        tabs: &[TabInfo],
    ) -> Option<TabAction> {
        if let Some((left, right)) = l.scroll {
            if left.contains(p) {
                self.first = self.first.saturating_sub(1);
                return None;
            }
            if right.contains(p) {
                self.first = (self.first + 1).min(tabs.len().saturating_sub(1));
                return None;
            }
        }
        let (i, close) = self.hit(l, m, p)?;
        if !tabs.get(i).is_some_and(|t| t.enabled) {
            return None;
        }
        match button {
            MouseButton::Middle if self.close_button => Some(TabAction::Close(i)),
            MouseButton::Left if close => Some(TabAction::Close(i)),
            MouseButton::Left => {
                if self.allow_tab_moving {
                    self.drag = Some(i);
                }
                Some(TabAction::Select(i))
            }
            _ => None,
        }
    }
    pub fn mouse_up(&mut self) {
        self.drag = None;
    }
    /// The mouse moved to `p`: hot tracking (true: repaint), and a move
    /// while dragging a tab.
    pub fn mouse_move(
        &mut self,
        l: &TabRowLayout,
        m: &dyn TextMetrics,
        p: Point,
    ) -> (bool, Option<TabAction>) {
        let hit = self.hit(l, m, p);
        let mut action = None;
        if let (Some(from), Some((to, _))) = (self.drag, hit)
            && from != to
        {
            action = Some(TabAction::Move(from, to));
            self.drag = Some(to);
        }
        let (hot, hot_close) = (hit.map(|h| h.0), hit.is_some_and(|h| h.1));
        let changed = hot != self.hot || hot_close != self.hot_close;
        self.hot = hot;
        self.hot_close = hot_close;
        self.fade.set_hot(hot.map(|h| h as i32));
        (changed, action)
    }
    pub fn mouse_leave(&mut self) -> bool {
        self.hot_close = false;
        self.fade.set_hot(None);
        self.hot.take().is_some()
    }
    /// Shows tab `i` (scrolls it into view).
    pub fn make_visible(&mut self, i: usize, l: &TabRowLayout) {
        if i < self.first || (l.scroll.is_some() && l.tabs.get(i).is_some_and(|r| r.is_none())) {
            self.first = i;
        }
    }
    /// The index after closing tab `closed` of `n` tabs.
    pub fn index_after_close(&self, closed: usize, n: usize) -> i32 {
        let cur = self.tab_index;
        if n <= 1 {
            -1
        } else if cur > closed as i32 || (cur == closed as i32 && closed + 1 == n) {
            cur - 1
        } else {
            cur
        }
    }
    /// Paints the row: background, the line along the content, the tabs.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &self,
        app: &App,
        sender: &dyn Component,
        c: &mut dyn Canvas,
        info: &PaintInfo,
        w: i32,
        h: i32,
        tabs: &[TabInfo],
        on_draw_tab: &PaintEvent<DrawItemArgs>,
    ) {
        let il = self.image_list(app);
        let img = il.map_or(0, |i| i.slot(c));
        let l = self.layout(c, &info.font, w, h, img, tabs);
        let coarse = c.character_cell().is_some();
        // The Material look: a flat strip, a hairline along the content, a primary indicator under the selected tab.
        let mat = crate::visuals::ml::on() && !coarse;
        let back = sender
            .as_control()
            .and_then(|s| s.ctl().parent())
            .map_or(info.color, |p| app.effective_color(p));
        c.fill_rect(Rect::new(0, 0, w, h), back);
        let hc = crate::visuals::hc();
        let shadow = if mat {
            crate::visuals::ml::outline_variant()
        } else {
            crate::visuals::border_color(Color::System(SystemColor::BtnShadow))
        };
        let line_y = if self.orientation == TabBarOrientation::Top {
            h - 1
        } else {
            0
        };
        c.line(
            Point::new(0, line_y),
            Point::new(w, line_y),
            shadow,
            PenStyle::Solid,
        );
        let pad = c
            .character_cell()
            .map_or(if mat { 16 } else { 10 }, |cc| cc.cx);
        for (i, r) in l.tabs.iter().enumerate() {
            let (Some(r), Some(t)) = (*r, tabs.get(i)) else {
                continue;
            };
            let active = i as i32 == self.tab_index;
            let enabled = t.enabled && info.enabled;
            // A disabled tab is never hot; the hot one fades in and out.
            let hot = enabled && Some(i) == self.hot;
            let level = if enabled {
                self.fade.level(i as i32)
            } else {
                0.0
            };
            let fill = if mat {
                crate::visuals::mix(back, crate::visuals::ml::on_surface(), 0.08 * level)
            } else if active || hc {
                info.color
            } else {
                crate::visuals::mix(tab_fill(), hot_fill(), level)
            };
            c.fill_rect(r, fill);
            if mat {
                // (No frame: the indicator is drawn with the text below.)
            } else if coarse {
                c.frame_rect(r, Color::BTN_TEXT);
            } else {
                let (l_, t_, r_, b_) = (r.left, r.top, r.right - 1, r.bottom - 1);
                let mut seg = |a: (i32, i32), z: (i32, i32)| {
                    c.line(
                        Point::new(a.0, a.1),
                        Point::new(z.0, z.1),
                        shadow,
                        PenStyle::Solid,
                    )
                };
                seg((l_, t_), (l_, b_));
                seg((r_, t_), (r_, b_));
                if self.orientation == TabBarOrientation::Top {
                    seg((l_, t_), (r_, t_));
                } else {
                    seg((l_, b_), (r_, b_));
                }
                if active {
                    // The active tab joins the content: no line between them,
                    // and an accent on the far side (two pixels in high
                    // contrast).
                    let (join, accent) = if self.orientation == TabBarOrientation::Top {
                        (b_ + 1, t_ + 1)
                    } else {
                        (t_ - 1, b_ - 1)
                    };
                    c.line(
                        Point::new(l_ + 1, join),
                        Point::new(r_, join),
                        info.color,
                        PenStyle::Solid,
                    );
                    c.line(
                        Point::new(l_ + 1, accent),
                        Point::new(r_, accent),
                        down_frame(),
                        PenStyle::Solid,
                    );
                    if hc {
                        let second = if self.orientation == TabBarOrientation::Top {
                            accent + 1
                        } else {
                            accent - 1
                        };
                        c.line(
                            Point::new(l_ + 1, second),
                            Point::new(r_, second),
                            down_frame(),
                            PenStyle::Solid,
                        );
                    }
                } else if hc && level >= 0.5 {
                    // High contrast hover: a highlight frame.
                    c.frame_rect(r, Color::HIGHLIGHT);
                    c.frame_rect(r.inflate(-1, -1), Color::HIGHLIGHT);
                }
            }
            let state = OwnerDrawState {
                selected: active,
                focused: active && crate::visuals::focus_visible(info),
                disabled: !enabled,
                hot,
                ..Default::default()
            };
            let mut a = DrawItemArgs {
                index: i as i32,
                rect: r,
                state,
                handled: false,
            };
            on_draw_tab.fire(app, sender, c, &mut a);
            if a.handled {
                continue;
            }
            let tc = if mat && enabled {
                if active {
                    crate::visuals::ml::primary()
                } else {
                    crate::visuals::ml::on_variant()
                }
            } else if mat {
                crate::visuals::ml::disabled(crate::visuals::ml::on_surface(), back)
            } else {
                text_color(enabled)
            };
            if mat && active {
                let t = 3;
                let bar = if self.orientation == TabBarOrientation::Top {
                    Rect::new(r.left + 4, r.bottom - t, r.right - 4, r.bottom)
                } else {
                    Rect::new(r.left + 4, r.top, r.right - 4, r.top + t)
                };
                crate::visuals::ml::fill_rr(c, bar, 2, crate::visuals::ml::primary());
            }
            let mut x = r.left + pad;
            if let (Some(il), true) = (il, t.image_index >= 0) {
                il.draw(
                    c,
                    Point::new(x, r.top + (r.height() - il.height) / 2),
                    t.image_index,
                    t.enabled,
                );
                x += il.slot(c);
            }
            let close = if self.close_button {
                Some(Self::close_rect(r, c))
            } else {
                None
            };
            let right = close.map_or(r.right - pad, |cr| cr.left - 2);
            let caption = if t.modified {
                format!("{}*", t.caption)
            } else {
                t.caption.clone()
            };
            let text = fit_text(c, &caption, (right - x).max(0), &info.font);
            c.text_rect(
                Rect::new(x, r.top, right, r.bottom),
                &text,
                &info.font,
                tc,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            // The keyboard focus on the active tab.
            if active && !coarse {
                crate::visuals::focus_ring(c, info, r, 0);
            }
            if let Some(cr) = close
                && (active || hot || coarse)
            {
                if hot && self.hot_close && !coarse {
                    c.fill_rect(cr, down_fill());
                }
                if coarse {
                    c.text_rect(
                        cr,
                        "x",
                        &info.font,
                        tc,
                        Alignment::Center,
                        TextLayout::Center,
                    );
                } else {
                    let (cx, cy) = (cr.left + cr.width() / 2, cr.top + cr.height() / 2);
                    c.line(
                        Point::new(cx - 3, cy - 3),
                        Point::new(cx + 4, cy + 4),
                        tc,
                        PenStyle::Solid,
                    );
                    c.line(
                        Point::new(cx - 3, cy + 3),
                        Point::new(cx + 4, cy - 4),
                        tc,
                        PenStyle::Solid,
                    );
                }
            }
        }
        if let Some((left, right)) = l.scroll {
            for (r, is_left) in [(left, true), (right, false)] {
                c.fill_rect(r, back);
                draw_side_chevron(c, r, is_left, text_color(info.enabled));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// TabBar
// ---------------------------------------------------------------------------

/// One tab of a [`TabBar`] (`TJvTabBarItem`).
#[derive(Clone, Debug, PartialEq)]
pub struct TabBarItem {
    pub caption: String,
    pub image_index: i32,
    pub modified: bool,
    pub enabled: bool,
    pub visible: bool,
    pub hint: String,
}

impl Default for TabBarItem {
    fn default() -> Self {
        TabBarItem {
            caption: String::new(),
            image_index: -1,
            modified: false,
            enabled: true,
            visible: true,
            hint: String::new(),
        }
    }
}

impl CollectionItem for TabBarItem {
    fn display_name(&self) -> String {
        self.caption.clone()
    }
}

crate::published! {
    impl TabBarItem {
        Caption: Str (caption);
        ImageIndex: Int (image_index);
        Modified: Bool (modified);
        Enabled: Bool (enabled);
        Visible: Bool (visible);
        Hint: Str (hint);
    }
}

/// `TabBar` (`TJvTabBar`): a strip of document tabs without pages, for an
/// editor or MDI window: close buttons, a modified marker (`*`), dragging
/// to reorder, scroll buttons when they do not fit; tabs on top or below.
#[derive(Debug)]
pub struct TabBar {
    pub ctl: ControlBase,
    tabs: Collection<TabBarItem>,
    pub(crate) row: TabRow,
    pub on_change: Event<()>,
    pub on_changing: Event<TabIndexChangingArgs>,
    pub on_tab_closing: Event<TabBarArgs>,
    pub on_tab_closed: Event<TabBarArgs>,
    pub on_tab_moved: Event<TabMovedArgs>,
    pub on_draw_tab: PaintEvent<DrawItemArgs>,
}

impl Default for TabBar {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(300, 23);
        ctl.align = Align::Top;
        TabBar {
            ctl,
            tabs: Collection::new(),
            row: TabRow::default(),
            on_change: Event::new(),
            on_changing: Event::new(),
            on_tab_closing: Event::new(),
            on_tab_closed: Event::new(),
            on_tab_moved: Event::new(),
            on_draw_tab: PaintEvent::new(),
        }
    }
}

impl TabBar {
    /// `Tabs`.
    pub fn tabs(&self) -> &Collection<TabBarItem> {
        &self.tabs
    }
    pub fn tabs_mut(&mut self) -> &mut Collection<TabBarItem> {
        self.ctl.invalidate();
        &mut self.tabs
    }
    /// `AddTab(Caption)`: the new tab's index.
    pub fn add_tab(&mut self, caption: impl Into<String>) -> usize {
        self.ctl.invalidate();
        self.tabs.push(TabBarItem {
            caption: caption.into(),
            ..Default::default()
        })
    }
    /// `TabIndex` (`SelectedTab`); -1 for none.
    pub fn tab_index(&self) -> i32 {
        self.row.tab_index
    }
    /// `TabIndex` without events.
    pub fn set_tab_index(&mut self, i: i32) {
        let i = i.clamp(-1, self.tabs.len() as i32 - 1);
        if i != self.row.tab_index {
            self.row.tab_index = i;
            self.ctl.invalidate();
        }
    }
    /// `Modified` of tab `i`.
    pub fn set_modified(&mut self, i: usize, v: bool) {
        if let Some(t) = self.tabs.get_mut(i)
            && t.modified != v
        {
            t.modified = v;
            self.ctl.invalidate();
        }
    }
    pub fn orientation(&self) -> TabBarOrientation {
        self.row.orientation
    }
    pub fn set_orientation(&mut self, v: TabBarOrientation) {
        self.row.orientation = v;
        self.ctl.invalidate();
    }
    /// `CloseButton`: a close box on the tabs.
    pub fn close_button(&self) -> bool {
        self.row.close_button
    }
    pub fn set_close_button(&mut self, v: bool) {
        self.row.close_button = v;
        self.ctl.invalidate();
    }
    /// `AllowTabMoving`: drag tabs to reorder them.
    pub fn allow_tab_moving(&self) -> bool {
        self.row.allow_tab_moving
    }
    pub fn set_allow_tab_moving(&mut self, v: bool) {
        self.row.allow_tab_moving = v;
    }
    /// `Images`.
    pub fn images(&self) -> Option<ComponentId> {
        self.row.images
    }
    pub fn set_images(&mut self, v: Option<ComponentId>) {
        self.row.images = v;
        self.ctl.invalidate();
    }
    fn infos(&self) -> Vec<TabInfo> {
        self.tabs
            .iter()
            .map(|t| TabInfo {
                caption: t.caption.clone(),
                image_index: t.image_index,
                modified: t.modified,
                enabled: t.enabled,
                visible: t.visible,
            })
            .collect()
    }
    pub(crate) fn layout(&self, app: &App) -> TabRowLayout {
        self.layout_with(app, app.metrics())
    }
    /// The layout measured with `m` (a widgetset painting a form has no `app.metrics()` to ask).
    pub(crate) fn layout_with(&self, app: &App, m: &dyn TextMetrics) -> TabRowLayout {
        let font = app.effective_font(self.ctl.base.id());
        let img = self.row.image_list(app).map_or(0, |i| i.slot(m));
        self.row.layout(
            m,
            &font,
            self.ctl.width(),
            self.ctl.height(),
            img,
            &self.infos(),
        )
    }
    /// `TabIndex := i` with `OnChanging` / `OnChange`.
    pub fn select_tab(&mut self, app: &mut App, i: i32) -> bool {
        let i = i.clamp(-1, self.tabs.len() as i32 - 1);
        if i == self.row.tab_index {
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
        self.row.tab_index = i;
        if i >= 0 {
            let l = self.layout(app);
            self.row.make_visible(i as usize, &l);
        }
        self.ctl.invalidate();
        crate::fire!(self.on_change, app, self, &mut ());
        true
    }
    /// Closes tab `i` as its close box does: `OnTabClosing` may veto, then
    /// the tab goes and `OnTabClosed` fires.
    pub fn close_tab(&mut self, app: &mut App, i: usize) -> bool {
        if i >= self.tabs.len() {
            return false;
        }
        let mut a = TabBarArgs {
            index: i as i32,
            allow: true,
        };
        crate::fire!(self.on_tab_closing, app, self, &mut a);
        if !a.allow {
            return false;
        }
        let was_active = self.row.tab_index == i as i32;
        let next = self.row.index_after_close(i, self.tabs.len());
        self.tabs.delete(i);
        self.row.tab_index = next;
        self.row.first = self.row.first.min(self.tabs.len().saturating_sub(1));
        self.ctl.invalidate();
        let mut a = TabBarArgs {
            index: i as i32,
            allow: true,
        };
        crate::fire!(self.on_tab_closed, app, self, &mut a);
        if was_active {
            crate::fire!(self.on_change, app, self, &mut ());
        }
        true
    }
    /// Moves tab `from` to `to` (the selection goes with it).
    pub fn move_tab(&mut self, app: &mut App, from: usize, to: usize) {
        let n = self.tabs.len();
        if from >= n || to >= n || from == to {
            return;
        }
        let item = self.tabs.delete(from).unwrap();
        self.tabs.insert(to, item);
        let t = self.row.tab_index;
        self.row.tab_index = if t == from as i32 {
            to as i32
        } else if from < to && t > from as i32 && t <= to as i32 {
            t - 1
        } else if to < from && t >= to as i32 && t < from as i32 {
            t + 1
        } else {
            t
        };
        self.ctl.invalidate();
        let mut a = TabMovedArgs {
            from_index: from as i32,
            to_index: to as i32,
        };
        crate::fire!(self.on_tab_moved, app, self, &mut a);
    }
    fn act(&mut self, app: &mut App, a: TabAction) {
        match a {
            TabAction::Select(i) => {
                self.select_tab(app, i as i32);
            }
            TabAction::Close(i) => {
                self.close_tab(app, i);
            }
            TabAction::Move(f, t) => self.move_tab(app, f, t),
        }
    }
}

crate::impl_component!(TabBar, class = "TabBar", control = ctl);
impl Component for TabBar {}

impl Control for TabBar {
    fn accepts_children(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        let l = self.layout(app);
        let infos = self.infos();
        let first = self.row.first;
        let action = self.row.mouse_down(
            &l,
            app.metrics(),
            Point::new(args.x, args.y),
            args.button,
            &infos,
        );
        if self.row.first != first {
            self.ctl.invalidate();
        }
        if let Some(a) = action {
            self.act(app, a);
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.row.mouse_up();
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let l = self.layout(app);
        let (repaint, action) = self
            .row
            .mouse_move(&l, app.metrics(), Point::new(args.x, args.y));
        if repaint {
            self.ctl.invalidate();
            crate::visuals::animate(self.ctl.base.id(), &self.row.fade);
        }
        if let Some(a) = action {
            self.act(app, a);
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.row.mouse_leave() {
            self.ctl.invalidate();
            crate::visuals::animate(self.ctl.base.id(), &self.row.fade);
        }
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.row.paint(
            app,
            self,
            c,
            info,
            self.ctl.width(),
            self.ctl.height(),
            &self.infos(),
            &self.on_draw_tab,
        );
    }
}

crate::published! {
    impl TabBar {
        @base ctl;
        Tabs: Collection (tabs);
        TabIndex: Int { get(s) s.row.tab_index; set(s, v) s.set_tab_index(v); }
        Orientation: Ident { get(s) s.row.orientation; set(s, v) s.set_orientation(v); }
        CloseButton: Bool { get(s) s.row.close_button; set(s, v) s.set_close_button(v); }
        AllowTabMoving: Bool { get(s) s.row.allow_tab_moving; set(s, v) s.set_allow_tab_moving(v); }
        Images: Ref { get(s) s.images(); set(s, v) s.set_images(v); }
        OnChange: Event (on_change);
        OnChanging: Event (on_changing);
        OnTabClosing: Event (on_tab_closing);
        OnTabClosed: Event (on_tab_closed);
        OnTabMoved: Event (on_tab_moved);
        OnDrawTab: Event (on_draw_tab);
    }
}

// ---------------------------------------------------------------------------
// TabSet
// ---------------------------------------------------------------------------

/// `TabSet`: VCL's sheet tabs: a list of captions (`Tabs`), the selected
/// one (`TabIndex`), by default hanging below the line (`TabPosition =
/// tpBottom` streams as `toBottom`).  No close boxes, no dragging.
#[derive(Debug)]
pub struct TabSet {
    pub ctl: ControlBase,
    tabs: Strings,
    pub(crate) row: TabRow,
    pub on_change: Event<TabIndexChangingArgs>,
    pub on_draw_tab: PaintEvent<DrawItemArgs>,
}

impl Default for TabSet {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(185, 21);
        ctl.align = Align::Bottom;
        let row = TabRow {
            orientation: TabBarOrientation::Bottom,
            close_button: false,
            allow_tab_moving: false,
            ..Default::default()
        };
        TabSet {
            ctl,
            tabs: Strings::new(),
            row,
            on_change: Event::new(),
            on_draw_tab: PaintEvent::new(),
        }
    }
}

impl TabSet {
    pub fn tabs(&self) -> &Strings {
        &self.tabs
    }
    pub fn set_tabs(&mut self, v: Vec<String>) {
        self.tabs.set_from_vec(v);
        if self.row.tab_index < 0 && !self.tabs.is_empty() {
            self.row.tab_index = 0;
        }
        self.row.tab_index = self.row.tab_index.min(self.tabs.len() as i32 - 1);
        self.ctl.invalidate();
    }
    pub fn tab_index(&self) -> i32 {
        self.row.tab_index
    }
    pub fn set_tab_index(&mut self, i: i32) {
        let i = i.clamp(-1, self.tabs.len() as i32 - 1);
        if i != self.row.tab_index {
            self.row.tab_index = i;
            self.ctl.invalidate();
        }
    }
    /// `TabPosition`: the tabs hang below the line (`toBottom`, the
    /// default) or stand on it.
    pub fn set_tab_position(&mut self, v: TabBarOrientation) {
        self.row.orientation = v;
        self.ctl.invalidate();
    }
    /// `TabIndex := i` with `OnChange` (which may refuse).
    pub fn select_tab(&mut self, app: &mut App, i: i32) -> bool {
        let i = i.clamp(-1, self.tabs.len() as i32 - 1);
        if i == self.row.tab_index {
            return true;
        }
        let mut a = TabIndexChangingArgs {
            new_index: i,
            allow: true,
        };
        crate::fire!(self.on_change, app, self, &mut a);
        if !a.allow {
            return false;
        }
        self.row.tab_index = i;
        self.ctl.invalidate();
        crate::fire!(self.ctl.on_click, app, self, &mut ());
        true
    }
    fn infos(&self) -> Vec<TabInfo> {
        self.tabs
            .iter()
            .map(|t| TabInfo {
                caption: t.to_string(),
                image_index: -1,
                modified: false,
                enabled: true,
                visible: true,
            })
            .collect()
    }
    pub(crate) fn layout(&self, app: &App) -> TabRowLayout {
        self.layout_with(app, app.metrics())
    }
    /// The layout measured with `m`.
    pub(crate) fn layout_with(&self, app: &App, m: &dyn TextMetrics) -> TabRowLayout {
        let font = app.effective_font(self.ctl.base.id());
        self.row.layout(
            m,
            &font,
            self.ctl.width(),
            self.ctl.height(),
            0,
            &self.infos(),
        )
    }
}

crate::impl_component!(TabSet, class = "TabSet", control = ctl);
impl Component for TabSet {}

impl Control for TabSet {
    fn accepts_children(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        let l = self.layout(app);
        let infos = self.infos();
        let first = self.row.first;
        if let Some(TabAction::Select(i)) = self.row.mouse_down(
            &l,
            app.metrics(),
            Point::new(args.x, args.y),
            args.button,
            &infos,
        ) {
            self.select_tab(app, i as i32);
        }
        if self.row.first != first {
            self.ctl.invalidate();
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let l = self.layout(app);
        if self
            .row
            .mouse_move(&l, app.metrics(), Point::new(args.x, args.y))
            .0
        {
            self.ctl.invalidate();
            crate::visuals::animate(self.ctl.base.id(), &self.row.fade);
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.row.mouse_leave() {
            self.ctl.invalidate();
            crate::visuals::animate(self.ctl.base.id(), &self.row.fade);
        }
    }
    // Clicks select through `OnChange`; `OnClick` follows a change.
    fn click(&mut self, _app: &mut App) {}
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.row.paint(
            app,
            self,
            c,
            info,
            self.ctl.width(),
            self.ctl.height(),
            &self.infos(),
            &self.on_draw_tab,
        );
    }
}

crate::published! {
    impl TabSet {
        @base ctl;
        Tabs: Strings { get(s) s.tabs.to_vec(); set(s, v) s.set_tabs(v); }
        TabIndex: Int { get(s) s.row.tab_index; set(s, v) s.set_tab_index(v); }
        TabPosition: Ident { get(s) s.row.orientation; set(s, v) s.set_tab_position(v); }
        OnChange: Event (on_change);
        OnDrawTab: Event (on_draw_tab);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<TabBar>();
    classes.register::<TabSet>();
    crate::event::register_args_type::<TabBarArgs>("ccl::tabbar::TabBarArgs");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::MonospaceMetrics;

    fn info(s: &str) -> TabInfo {
        TabInfo {
            caption: s.into(),
            image_index: -1,
            enabled: true,
            visible: true,
            ..Default::default()
        }
    }

    #[test]
    fn a_row_scrolls_when_the_tabs_do_not_fit() {
        let m = MonospaceMetrics {
            cell: Size::new(8, 16),
        };
        let row = TabRow {
            close_button: false,
            ..Default::default()
        };
        let tabs = [info("One"), info("Two"), info("Three")];
        let l = row.layout(&m, &Font::default(), 400, 20, 0, &tabs);
        assert!(l.scroll.is_none());
        assert_eq!(
            l.tabs[0],
            Some(Rect::new(2, 2, 42, 20)),
            "caption plus a cell each side"
        );
        let l = row.layout(&m, &Font::default(), 80, 20, 0, &tabs);
        assert!(l.scroll.is_some());
        assert!(l.tabs[2].is_none(), "past the scroll buttons");
    }

    #[test]
    fn closing_keeps_a_sensible_selection() {
        let row = TabRow {
            tab_index: 2,
            ..Default::default()
        };
        assert_eq!(
            row.index_after_close(2, 3),
            1,
            "the last tab closed: its left neighbor"
        );
        assert_eq!(row.index_after_close(0, 3), 1, "a tab before the selection");
        assert_eq!(row.index_after_close(0, 1), -1);
    }
}
