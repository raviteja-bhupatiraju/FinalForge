//! `Breadcrumb`: where the user is, as a trail of items
//! (`Home > Projects > CCL`) separated by chevrons.  Every item but the last (the current
//! place) is a link; when the trail does not fit, the middle items fold
//! into an "…" item that lists them in a menu.  `Path` reads and writes
//! the trail as one string (bindable by name like any property).

use std::cell::Cell;
use std::rc::Rc;

use crate::app::App;
use crate::collection::{Collection, CollectionItem};
use crate::component::{ClassRegistry, Component, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, FillRule, PointF, TextMetrics, fit_text, round_rect_path};
use crate::messages::*;
use crate::types::*;

/// One item of a [`Breadcrumb`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BreadcrumbItem {
    pub caption: String,
    pub hint: String,
    pub tag: i64,
}

impl CollectionItem for BreadcrumbItem {
    fn display_name(&self) -> String {
        self.caption.clone()
    }
}

crate::published! {
    impl BreadcrumbItem {
        Caption: Str (caption);
        Hint: Str (hint);
        Tag: Int (tag);
    }
}

/// `OnItemClick`: item `index` was clicked (or chosen from the "…" menu,
/// or with Enter).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BreadcrumbClickArgs {
    pub index: i32,
}

/// A part of the laid out trail (client coordinates).
#[derive(Clone, Debug, PartialEq)]
pub enum CrumbPart {
    /// Item `index`, and its caption as it fits.
    Item(usize, Rect, String),
    /// The "…" item standing for the hidden items.
    Overflow(Rect, Vec<usize>),
    /// A chevron between two parts.
    Separator(Rect),
}

impl CrumbPart {
    /// The rectangle a click hits (`None` for a separator).
    pub fn hit_rect(&self) -> Option<Rect> {
        match self {
            CrumbPart::Item(_, r, _) | CrumbPart::Overflow(r, _) => Some(*r),
            CrumbPart::Separator(_) => None,
        }
    }
}

/// Space left and right of an item's caption, and a chevron's width.
const PAD: i32 = 8;
const CHEVRON: i32 = 16;

/// `Breadcrumb`.  Left/Right, Home and End move the keyboard focus over
/// the items (and the "…"); Enter or Space clicks the focused one.
#[derive(Debug)]
pub struct Breadcrumb {
    pub ctl: ControlBase,
    items: Collection<BreadcrumbItem>,
    pub(crate) path_delimiter: String,
    pub(crate) auto_navigate: bool,
    /// The focused part (an index into the clickable parts), -1: the last.
    focus: i32,
    down: Option<usize>,
    fade: crate::visuals::HoverFade,
    menu: Option<ComponentId>,
    /// The item the "…" menu chose, for the breadcrumb to click.
    chosen: Rc<Cell<Option<usize>>>,
    pub on_item_click: Event<BreadcrumbClickArgs>,
    /// `OnChange`: the path changed by a click (`AutoNavigate`).
    pub on_change: Event<()>,
}

impl Default for Breadcrumb {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(360, 28);
        ctl.tab_stop = true;
        Breadcrumb {
            ctl,
            items: Collection::new(),
            path_delimiter: "/".into(),
            auto_navigate: false,
            focus: -1,
            down: None,
            fade: crate::visuals::HoverFade::new(),
            menu: None,
            chosen: Rc::new(Cell::new(None)),
            on_item_click: Event::new(),
            on_change: Event::new(),
        }
    }
}

/// The trail shown while designing a breadcrumb without items.
const SAMPLE: [&str; 4] = ["Home", "Documents", "Projects", "Report"];

impl Breadcrumb {
    crate::property! {
        /// `PathDelimiter`: what separates the items in `Path`.
        path_delimiter, set_path_delimiter: String;
        /// `AutoNavigate`: a click on an item trims the trail to it
        /// (`OnChange` follows).
        auto_navigate, set_auto_navigate: bool;
    }
    /// `Items`.
    pub fn items(&self) -> &Collection<BreadcrumbItem> {
        &self.items
    }
    pub fn items_mut(&mut self) -> &mut Collection<BreadcrumbItem> {
        self.ctl.invalidate();
        &mut self.items
    }
    /// Adds an item at the end; its index.
    pub fn add_item(&mut self, caption: impl Into<String>) -> usize {
        self.ctl.invalidate();
        self.items.push(BreadcrumbItem {
            caption: caption.into(),
            ..Default::default()
        })
    }
    /// `Path`: the captions joined by `PathDelimiter`.
    pub fn path(&self) -> String {
        self.items
            .iter()
            .map(|i| i.caption.as_str())
            .collect::<Vec<_>>()
            .join(&self.path_delimiter)
    }
    /// `Path`: the items become its parts (empty parts are left out).
    pub fn set_path(&mut self, path: &str) {
        if path == self.path() {
            return;
        }
        let parts: Vec<&str> = if self.path_delimiter.is_empty() {
            vec![path]
        } else {
            path.split(self.path_delimiter.as_str())
                .filter(|p| !p.is_empty())
                .collect()
        };
        self.items.clear();
        for p in parts {
            self.items.push(BreadcrumbItem {
                caption: p.to_string(),
                ..Default::default()
            });
        }
        self.focus = -1;
        self.ctl.invalidate();
    }
    fn captions(&self) -> Vec<String> {
        if self.items.is_empty() && self.ctl.base.is_designing() {
            return SAMPLE.iter().map(|s| s.to_string()).collect();
        }
        self.items.iter().map(|i| i.caption.clone()).collect()
    }
    /// The trail laid out for `font` measured with `m`.
    pub fn layout(&self, m: &dyn TextMetrics, font: &Font) -> Vec<CrumbPart> {
        let caps = self.captions();
        let n = caps.len();
        if n == 0 {
            return Vec::new();
        }
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let bold = font.clone().with_style(FontStyle::Bold);
        let width =
            |i: usize| m.text_width(&caps[i], if i == n - 1 { &bold } else { font }) + 2 * PAD;
        let widths: Vec<i32> = (0..n).map(width).collect();
        let dots = m.text_width("\u{2026}", font) + 2 * PAD;
        let total: i32 = widths.iter().sum::<i32>() + CHEVRON * (n as i32 - 1);
        // Which items show: all, or the first, "…" and as many of the last
        // as fit (at least the last).
        let mut shown: Vec<Option<usize>> = (0..n).map(Some).collect();
        if total > w && n > 1 {
            let mut tail = vec![n - 1];
            let mut used = widths[n - 1];
            let head = widths[0] + CHEVRON + dots + CHEVRON;
            for i in (1..n - 1).rev() {
                if head + used + widths[i] + CHEVRON > w {
                    break;
                }
                used += widths[i] + CHEVRON;
                tail.insert(0, i);
            }
            shown = if head + used <= w || n == 2 {
                vec![Some(0)]
            } else {
                Vec::new()
            };
            if tail[0] > 1 || shown.is_empty() {
                shown.push(None);
            }
            shown.extend(tail.into_iter().map(Some));
        }
        let hidden: Vec<usize> = (0..n).filter(|i| !shown.contains(&Some(*i))).collect();
        let mut out = Vec::new();
        let mut x = 0;
        for (k, s) in shown.iter().enumerate() {
            if k > 0 {
                out.push(CrumbPart::Separator(Rect::bounds(x, 0, CHEVRON, h)));
                x += CHEVRON;
            }
            match s {
                Some(i) => {
                    // The last part takes what is left (its caption cut).
                    let iw = if k == shown.len() - 1 {
                        widths[*i].min((w - x).max(2 * PAD))
                    } else {
                        widths[*i]
                    };
                    let f = if *i == n - 1 { &bold } else { font };
                    let text = fit_text(m, &caps[*i], (iw - 2 * PAD).max(0), f);
                    out.push(CrumbPart::Item(*i, Rect::bounds(x, 0, iw, h), text));
                    x += iw;
                }
                None => {
                    out.push(CrumbPart::Overflow(
                        Rect::bounds(x, 0, dots, h),
                        hidden.clone(),
                    ));
                    x += dots;
                }
            }
        }
        out
    }
    fn parts(&self, app: &App) -> Vec<CrumbPart> {
        self.layout(app.metrics(), &app.effective_font(self.ctl.base.id()))
    }
    /// The clickable parts (items and the "…"), in order.
    fn clickable(parts: &[CrumbPart]) -> Vec<&CrumbPart> {
        parts.iter().filter(|p| p.hit_rect().is_some()).collect()
    }
    /// The clickable part (its index among them) at `p`.
    pub fn part_at(&self, app: &App, p: Point) -> Option<usize> {
        let parts = self.parts(app);
        Self::clickable(&parts)
            .iter()
            .position(|x| x.hit_rect().is_some_and(|r| r.contains(p)))
    }
    /// The items hidden in the "…" (empty when everything fits).
    pub fn hidden_items(&self, app: &App) -> Vec<usize> {
        self.parts(app)
            .into_iter()
            .find_map(|p| {
                if let CrumbPart::Overflow(_, h) = p {
                    Some(h)
                } else {
                    None
                }
            })
            .unwrap_or_default()
    }
    /// The focused clickable part.
    pub fn focused_part(&self, count: usize) -> usize {
        if self.focus >= 0 {
            (self.focus as usize).min(count.saturating_sub(1))
        } else {
            count.saturating_sub(1)
        }
    }
    /// Clicks item `i`: `OnItemClick`; with `AutoNavigate` the trail is
    /// trimmed to it and `OnChange` fires.
    pub fn click_item(&mut self, app: &mut App, i: usize) {
        if i >= self.items.len() {
            return;
        }
        let mut a = BreadcrumbClickArgs { index: i as i32 };
        crate::fire!(self.on_item_click, app, self, &mut a);
        if self.auto_navigate && i + 1 < self.items.len() {
            while self.items.len() > i + 1 {
                self.items.delete(self.items.len() - 1);
            }
            self.focus = -1;
            self.ctl.invalidate();
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    /// Makes the "…" menu: a `PopupMenu` (owned by no form, so never
    /// streamed) with an item per hidden item, whose click clicks it.
    /// Rebuilt each time; `None` when nothing is hidden.
    pub fn build_overflow_menu(&mut self, app: &mut App) -> Option<ComponentId> {
        if let Some(m) = self.menu.take()
            && app.exists(m)
        {
            app.destroy(m);
        }
        let hidden = self.hidden_items(app);
        if hidden.is_empty() {
            return None;
        }
        let me = self.ctl.base.id();
        let menu = app.create::<crate::menus::PopupMenu>(None).id();
        for i in hidden {
            let caption = self
                .items
                .get(i)
                .map(|x| x.caption.replace('&', "&&"))
                .unwrap_or_default();
            let item = app.create_menu_item(Some(menu), menu, &caption).id();
            let chosen = self.chosen.clone();
            if let Some(m) = app.get_mut::<crate::menus::MenuItem>(item) {
                m.on_click.set(move |app, _, _| {
                    chosen.set(Some(i));
                    // Clicked from a menu shown by the breadcrumb itself:
                    // it is taken out and clicks the item when the menu
                    // closes; otherwise now.
                    app.with_taken_as::<Breadcrumb, _>(me, |app, b| b.take_chosen(app));
                });
            }
        }
        self.menu = Some(menu);
        Some(menu)
    }
    fn take_chosen(&mut self, app: &mut App) {
        if let Some(i) = self.chosen.take() {
            self.click_item(app, i);
        }
    }
    /// Shows the "…" menu under it.
    pub fn open_overflow(&mut self, app: &mut App) {
        let Some(r) = self.parts(app).into_iter().find_map(|p| {
            if let CrumbPart::Overflow(r, _) = p {
                Some(r)
            } else {
                None
            }
        }) else {
            return;
        };
        let Some(menu) = self.build_overflow_menu(app) else {
            return;
        };
        let me = self.ctl.base.id();
        let Some(form) = app
            .parent_form(me)
            .or_else(|| self.ctl.parent().and_then(|p| app.parent_form(p)))
        else {
            return;
        };
        let pos = match self.ctl.parent() {
            Some(p) => {
                let b = self.ctl.bounds();
                app.client_to_form(p, Point::new(b.left + r.left, b.top + r.bottom))
            }
            None => Point::new(r.left, r.bottom),
        };
        app.popup(menu, form, pos, Some(me));
        self.take_chosen(app);
    }
    /// Clicks clickable part `k` (an item, or the "…").
    fn click_part(&mut self, app: &mut App, k: usize) {
        let parts = self.parts(app);
        match Self::clickable(&parts).get(k) {
            Some(CrumbPart::Item(i, _, _)) => {
                let i = *i;
                self.click_item(app, i);
            }
            Some(CrumbPart::Overflow(..)) => self.open_overflow(app),
            _ => {}
        }
    }
}

crate::impl_component!(Breadcrumb, class = "Breadcrumb", control = ctl);

impl Component for Breadcrumb {
    fn before_destruction(&mut self, app: &mut App) {
        if let Some(m) = self.menu.take()
            && app.exists(m)
        {
            app.destroy(m);
        }
    }
}

/// Draws a chevron (`>`) centered in `r`.
fn chevron(c: &mut dyn Canvas, r: Rect, color: Color) {
    let (cx, cy) = (
        f64::from(r.left) + f64::from(r.width()) / 2.0,
        f64::from(r.top) + f64::from(r.height()) / 2.0,
    );
    let pts: [PointF; 3] = [(cx - 2.0, cy - 4.5), (cx + 2.5, cy), (cx - 2.0, cy + 4.5)];
    let pen = crate::graphics::Pen {
        color,
        width: 1,
        ..Default::default()
    };
    let old = c.set_antialias(true);
    c.fill_path(
        &crate::graphics::stroke_outline(&pts, false, &pen),
        color,
        FillRule::NonZero,
    );
    c.set_antialias(old);
}

impl Control for Breadcrumb {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT | VirtualKey::RIGHT | VirtualKey::HOME | VirtualKey::END
        )
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        Some(Size::new(
            self.ctl.width(),
            m.text_height(self.ctl.font()) + 12,
        ))
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left {
            self.down = self.part_at(app, Point::new(args.x, args.y));
            self.ctl.invalidate();
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        if let Some(k) = self.down.take() {
            self.ctl.invalidate();
            if self.part_at(app, Point::new(args.x, args.y)) == Some(k) {
                self.focus = k as i32;
                self.click_part(app, k);
            }
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let hot = self
            .part_at(app, Point::new(args.x, args.y))
            .map(|k| k as i32);
        crate::visuals::set_hover(&mut self.ctl, &mut self.fade, hot);
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.fade, None);
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let parts = self.parts(app);
        let n = Self::clickable(&parts).len();
        if n == 0 {
            return;
        }
        let f = self.focused_part(n) as i32;
        let to = match args.key {
            Some(VirtualKey::LEFT) => f - 1,
            Some(VirtualKey::RIGHT) => f + 1,
            Some(VirtualKey::HOME) => 0,
            Some(VirtualKey::END) => n as i32 - 1,
            Some(VirtualKey::SPACE) | Some(VirtualKey::RETURN) => {
                args.key = None;
                self.click_part(app, f as usize);
                return;
            }
            _ => return,
        };
        self.focus = to.clamp(0, n as i32 - 1);
        self.ctl.invalidate();
        args.key = None;
    }
    fn do_exit(&mut self, app: &mut App) {
        self.focus = -1;
        crate::fire!(self.ctl.on_exit, app, self, &mut ());
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let parts = self.layout(c, &info.font);
        let n = self.captions().len();
        let hc = crate::visuals::hc();
        let coarse = c.character_cell().is_some();
        let text = if hc || info.font.color == Color::DEFAULT {
            Color::WINDOW_TEXT
        } else {
            info.font.color
        };
        let link = if !info.enabled {
            Color::GRAY_TEXT
        } else if hc {
            Color::WINDOW_TEXT
        } else {
            crate::visuals::mix(text, info.color, 0.3)
        };
        let current = if info.enabled { text } else { Color::GRAY_TEXT };
        let sep = if !info.enabled {
            Color::GRAY_TEXT
        } else if hc {
            Color::WINDOW_TEXT
        } else {
            crate::visuals::mix(text, info.color, 0.55)
        };
        let bold = info.font.clone().with_style(FontStyle::Bold);
        let clickable_count = Self::clickable(&parts).len();
        let focus = crate::visuals::focus_visible(info).then(|| self.focused_part(clickable_count));
        let mut k = 0;
        for p in &parts {
            match p {
                CrumbPart::Separator(sr) => {
                    if coarse {
                        c.text_rect(
                            *sr,
                            "›",
                            &info.font,
                            sep,
                            Alignment::Center,
                            TextLayout::Center,
                        );
                    } else {
                        chevron(c, *sr, sep);
                    }
                }
                CrumbPart::Item(..) | CrumbPart::Overflow(..) => {
                    let hr = p.hit_rect().unwrap();
                    let is_current = matches!(p, CrumbPart::Item(i, _, _) if *i == n - 1);
                    let hot = if info.enabled {
                        self.fade.level(k as i32)
                    } else {
                        0.0
                    };
                    let pressed = self.down == Some(k);
                    let face = hr.inflate(0, -3);
                    if !coarse && (hot > 0.0 || pressed) {
                        if hc {
                            c.frame_rect(face, Color::HIGHLIGHT);
                            c.frame_rect(face.inflate(-1, -1), Color::HIGHLIGHT);
                        } else {
                            let toward = if crate::styles::is_dark() {
                                Color::WHITE
                            } else {
                                Color::BLACK
                            };
                            let fill = crate::visuals::mix(
                                info.color,
                                toward,
                                if pressed { 0.1 } else { 0.06 * hot },
                            );
                            let (l, t, rr, b) = (
                                f64::from(face.left),
                                f64::from(face.top),
                                f64::from(face.right),
                                f64::from(face.bottom),
                            );
                            let old = c.set_antialias(true);
                            c.fill_path(
                                &[round_rect_path(l, t, rr, b, 4.0, 4.0)],
                                fill,
                                FillRule::NonZero,
                            );
                            c.set_antialias(old);
                        }
                    }
                    match p {
                        CrumbPart::Item(_, _, caption) => {
                            let (f, col) = if is_current {
                                (&bold, current)
                            } else {
                                (&info.font, if hot >= 0.5 && !hc { text } else { link })
                            };
                            c.text_rect(hr, caption, f, col, Alignment::Center, TextLayout::Center);
                        }
                        _ => c.text_rect(
                            hr,
                            "\u{2026}",
                            &info.font,
                            link,
                            Alignment::Center,
                            TextLayout::Center,
                        ),
                    }
                    if focus == Some(k) && !coarse {
                        crate::visuals::draw_focus_ring(c, face, 4);
                    }
                    k += 1;
                }
            }
        }
    }
}

crate::published! {
    impl Breadcrumb {
        @base ctl;
        Items: Collection (items);
        #[meta(editor = "none")] Path: Str { get(s) s.path(); set(s, v) s.set_path(&v); }
        PathDelimiter: Str (path_delimiter, set_path_delimiter);
        AutoNavigate: Bool (auto_navigate, set_auto_navigate);
        OnItemClick: Event (on_item_click);
        OnChange: Event (on_change);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    crate::event::register_args_type::<BreadcrumbClickArgs>("ccl::breadcrumb::BreadcrumbClickArgs");
    classes.register::<Breadcrumb>();
}

/// A tool bar of links: the items (the last one the current place) and
/// the "…" (a menu button), each pressable.
#[cfg(feature = "accessibility")]
pub(crate) fn register_accessibility() {
    use crate::access::AccessibleRole as R;
    use crate::access::tree::{
        AccessAction, AccessActions, AccessibleItem, set_class_accessible_action,
        set_class_accessible_items,
    };
    crate::access::set_class_accessible_info::<Breadcrumb>(|b, _app, info| {
        info.role = R::ToolBar;
        if info.name.is_empty() {
            info.name = "Breadcrumb".into();
        }
        info.value = Some(b.path());
    });
    set_class_accessible_items::<Breadcrumb>(|b, app, out| {
        let parts = b.parts(app);
        let n = b.items.len();
        let count = Breadcrumb::clickable(&parts).len();
        for (k, p) in Breadcrumb::clickable(&parts).into_iter().enumerate() {
            let mut it = match p {
                CrumbPart::Item(i, r, _) => {
                    let mut it = AccessibleItem::new(
                        k as u32,
                        R::Link,
                        b.items
                            .get(*i)
                            .map(|x| x.caption.clone())
                            .unwrap_or_default(),
                    )
                    .with_bounds(*r)
                    .with_actions(AccessActions::CLICK);
                    if *i + 1 == n {
                        it.value = Some("current".into());
                        it = it.selected(true);
                    }
                    it.description = b.items.get(*i).map(|x| x.hint.clone()).unwrap_or_default();
                    it
                }
                CrumbPart::Overflow(r, hidden) => {
                    let mut it = AccessibleItem::new(k as u32, R::ButtonMenu, "More")
                        .with_bounds(*r)
                        .with_actions(AccessActions::CLICK);
                    it.description = format!("{} hidden items", hidden.len());
                    it
                }
                CrumbPart::Separator(_) => continue,
            };
            it.states.focused = b.ctl.focused && b.focused_part(count) == k;
            out.push(it);
        }
    });
    set_class_accessible_action::<Breadcrumb>(|b, app, item, a| {
        let k = item? as usize;
        if *a != AccessAction::Click {
            return Some(false);
        }
        b.click_part(app, k);
        Some(true)
    });
}
