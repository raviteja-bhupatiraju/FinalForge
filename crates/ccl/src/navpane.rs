//! `NavigationPane` (JVCL's `TJvNavigationPane` / `TJvOutlookBar`): the
//! Outlook-style side bar.  A header names the page shown; under the page
//! a button per page (large ones up to `MaximizedCount`, the rest as small
//! buttons in one row) switches pages; the chevron in the header collapses
//! the pane to a narrow strip.

use crate::app::App;
use crate::cardpanel::{deck_child_hook, deck_component_hooks, deck_container, deck_page};
use crate::comctrls::down_frame;
use crate::component::{Component, ComponentId};
use crate::containers::{draw_side_chevron, header_fill, header_hot, text_color};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, fit_text};
use crate::imglist::ImageList;
use crate::messages::*;
use crate::types::*;

deck_page! {
    /// `NavPanePage`: one page of a [`NavigationPane`]; its `Caption` and
    /// `ImageIndex` label its button.
    NavPanePage, "NavPanePage"
}

fn is_nav_page(app: &App, id: ComponentId) -> Option<bool> {
    app.get::<NavPanePage>(id).map(|p| p.card_visible)
}

/// What the mouse is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NavHit {
    Chevron,
    Button(usize),
}

deck_container! {
    /// `NavigationPane`: pages ([`NavPanePage`]) with a button each; one
    /// page shown under a header.
    NavigationPane, "NavigationPane", is_nav_page, 180, 300, {
        pub(crate) images: Option<ComponentId> = None,
        pub(crate) collapsed: bool = false,
        pub(crate) expanded_width: i32 = 180,
        pub(crate) collapsed_width: i32 = 32,
        pub(crate) maximized_count: i32 = -1,
        pub(crate) button_height: i32 = 28,
        pub(crate) header_height: i32 = 26,
        /// The pages, as last counted (the buttons' space follows it).
        pub(crate) page_total: i32 = 0,
        pub(crate) hot: Option<NavHit> = None,
        /// The hot part's color fading (-1: the chevron, else a button).
        pub(crate) fade: crate::visuals::HoverFade = crate::visuals::HoverFade::new(),
        pub on_collapse: Event<()> = Event::new(),
        pub on_expand: Event<()> = Event::new(),
    }
}

impl NavigationPane {
    crate::property! {
        /// `Images`: the page buttons' images (`ImageIndex` of each page).
        images, set_images: Option<ComponentId> => Dirty::PAINT | Dirty::LAYOUT;
        /// `CollapsedWidth`: the width of the collapsed pane.
        collapsed_width, set_collapsed_width: i32 => Dirty::PAINT;
    }
    /// `ActivePage`.
    pub fn active_page(&self) -> Option<ComponentId> {
        self.deck.active
    }
    /// `MaximizedCount`: how many pages get a large button (-1: all).
    pub fn maximized_count(&self) -> i32 {
        self.maximized_count
    }
    pub fn set_maximized_count(&mut self, v: i32) {
        if v != self.maximized_count {
            self.maximized_count = v;
            self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
        }
    }
    /// `ButtonHeight`: the height of a large page button.
    pub fn button_height(&self) -> i32 {
        self.button_height
    }
    pub fn set_button_height(&mut self, v: i32) {
        if v != self.button_height {
            self.button_height = v.max(8);
            self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
        }
    }
    /// `HeaderHeight`.
    pub fn header_height(&self) -> i32 {
        self.header_height
    }
    pub fn set_header_height(&mut self, v: i32) {
        if v != self.header_height {
            self.header_height = v.max(0);
            self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
        }
    }
    /// `Collapsed`.
    pub fn collapsed(&self) -> bool {
        self.collapsed
    }
    /// `Collapsed` without events: the pane shrinks to `CollapsedWidth`.
    pub fn set_collapsed(&mut self, v: bool) {
        if v == self.collapsed {
            return;
        }
        // While streaming, `ExpandedWidth` follows.
        if v && !self.ctl.base.is_loading() {
            self.expanded_width = self.ctl.width();
        }
        self.collapsed = v;
        let w = if v {
            self.collapsed_width
        } else {
            self.expanded_width
        };
        self.ctl.set_width(w);
        self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
    }
    /// `ExpandedWidth`: the width when not collapsed.
    pub fn expanded_width(&self) -> i32 {
        if self.collapsed {
            self.expanded_width
        } else {
            self.ctl.width()
        }
    }
    pub fn set_expanded_width(&mut self, v: i32) {
        self.expanded_width = v;
        if !self.collapsed {
            self.ctl.set_width(v);
        }
    }
    /// Collapses or expands the pane, firing `OnCollapse` / `OnExpand`.
    pub fn toggle_collapsed(&mut self, app: &mut App) {
        self.set_collapsed(!self.collapsed);
        if self.collapsed {
            crate::fire!(self.on_collapse, app, self, &mut ());
        } else {
            crate::fire!(self.on_expand, app, self, &mut ());
        }
    }
    fn deck_changed(&mut self, app: &mut App) {
        let n = self.pages(app).len() as i32;
        if n != self.page_total {
            self.page_total = n;
            self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
        }
    }
    /// How many large buttons, and whether there is a row of small ones.
    fn button_counts(&self) -> (i32, bool) {
        let n = self.page_total;
        let large = if self.maximized_count < 0 {
            n
        } else {
            self.maximized_count.min(n)
        };
        (large, large < n)
    }
    fn buttons_height(&self) -> i32 {
        let (large, small) = self.button_counts();
        (large + i32::from(small)) * self.button_height
    }
    /// The rectangles of the page buttons (control coordinates), in page
    /// order.
    pub(crate) fn button_rects(&self) -> Vec<Rect> {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let (large, small) = self.button_counts();
        let top = h - self.buttons_height();
        let mut out: Vec<Rect> = (0..large)
            .map(|i| {
                Rect::new(
                    0,
                    top + i * self.button_height,
                    w,
                    top + (i + 1) * self.button_height,
                )
            })
            .collect();
        if small {
            let rest = self.page_total - large;
            let y = top + large * self.button_height;
            let bw = self.button_height.min(w / rest.max(1));
            for i in 0..rest {
                // Small buttons line up from the right.
                let x = w - (rest - i) * bw;
                out.push(Rect::new(x, y, x + bw, y + self.button_height));
            }
        }
        out
    }
    pub(crate) fn chevron_rect(&self) -> Rect {
        let w = self.ctl.width();
        Rect::new(w - self.header_height, 0, w, self.header_height)
    }
    fn hit(&self, p: Point) -> Option<NavHit> {
        if self.chevron_rect().contains(p) {
            return Some(NavHit::Chevron);
        }
        self.button_rects()
            .iter()
            .position(|r| r.contains(p))
            .map(NavHit::Button)
    }
    /// The hover fade follows the hot part.
    fn fade_to(&mut self, hot: Option<NavHit>) {
        let key = hot.map(|h| match h {
            NavHit::Chevron => -1,
            NavHit::Button(i) => i as i32,
        });
        if self.fade.set_hot(key) {
            crate::visuals::animate(self.ctl.base.id(), &self.fade);
        }
    }
    fn to_control(&self, x: i32, y: i32) -> Point {
        let o = self.client_origin();
        Point::new(x + o.x, y + o.y)
    }
}

impl Component for NavigationPane {
    deck_component_hooks!();
}

impl Control for NavigationPane {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Panel
    }
    deck_child_hook!(is_nav_page);
    fn client_insets(&self) -> Rect {
        Rect::new(1, self.header_height, 1, self.buttons_height() + 1)
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        match self.hit(self.to_control(args.x, args.y)) {
            Some(NavHit::Chevron) => self.toggle_collapsed(app),
            Some(NavHit::Button(i)) => {
                self.select_index(app, i);
            }
            None => {}
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let hot = self.hit(self.to_control(args.x, args.y));
        if hot != self.hot {
            self.hot = hot;
            self.ctl.invalidate();
            self.fade_to(hot);
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.hot.take().is_some() {
            self.ctl.invalidate();
            self.fade_to(None);
        }
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let hc = crate::visuals::hc();
        let shadow = crate::visuals::border_color(Color::System(SystemColor::BtnShadow));
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        let tc = text_color(info.enabled);
        let bold = info.font.clone().with_style(FontStyle::Bold);
        // How hot a part is (never on a disabled pane).
        let level = |k: i32| {
            if info.enabled {
                self.fade.level(k)
            } else {
                0.0
            }
        };
        // The header: the active page's caption and the chevron.
        let header = Rect::new(0, 0, w, self.header_height);
        c.fill_rect(
            header,
            crate::visuals::mix(header_fill(), header_hot(), level(-1)),
        );
        let chev = self.chevron_rect();
        if hc && level(-1) >= 0.5 {
            c.frame_rect(chev, Color::HIGHLIGHT);
            c.frame_rect(chev.inflate(-1, -1), Color::HIGHLIGHT);
        }
        draw_side_chevron(c, chev, !self.collapsed, tc);
        let pad = c.character_cell().map_or(6, |cc| cc.cx);
        if !self.collapsed
            && let Some(p) = self.deck.active.and_then(|a| app.get::<NavPanePage>(a))
        {
            let r = Rect::new(pad, 0, chev.left, self.header_height);
            let text = fit_text(c, p.caption(), r.width().max(0), &bold);
            c.text_rect(
                r,
                &text,
                &bold,
                tc,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
        // The page buttons.
        let pages = self.pages(app);
        let il = self.images.and_then(|i| app.get::<ImageList>(i));
        let (large, _) = self.button_counts();
        for (i, (r, p)) in self.button_rects().into_iter().zip(&pages).enumerate() {
            let Some(page) = app.get::<NavPanePage>(*p) else {
                continue;
            };
            let active = Some(*p) == self.deck.active;
            let look = crate::visuals::item_colors(
                crate::visuals::ItemState {
                    selected: active,
                    hot: level(i as i32),
                    enabled: info.enabled,
                    down: false,
                },
                header_fill(),
            );
            let tc = look.text;
            c.fill_rect(r, look.fill);
            c.line(
                Point::new(r.left, r.top),
                Point::new(r.right, r.top),
                shadow,
                crate::graphics::PenStyle::Solid,
            );
            if active {
                // The bar marking the active page (on the highlight in
                // high contrast: the highlight text color).
                c.fill_rect(
                    Rect::new(r.left, r.top + 1, r.left + 3, r.bottom),
                    if hc { look.text } else { down_frame() },
                );
            } else if hc && let Some(f) = look.frame {
                c.frame_rect(Rect::new(r.left, r.top + 1, r.right, r.bottom), f);
                c.frame_rect(
                    Rect::new(r.left + 1, r.top + 2, r.right - 1, r.bottom - 1),
                    f,
                );
            }
            let mut x = r.left + pad;
            let has_icon = page.image_index < 0
                && !page.icon.is_empty()
                && page.icon.image().is_some()
                && c.character_cell().is_none();
            if let (Some(il), true) = (il, page.image_index >= 0) {
                let ix = if (i as i32) < large {
                    x
                } else {
                    r.left + (r.width() - il.width) / 2
                };
                il.draw(
                    c,
                    Point::new(ix, r.top + (r.height() - il.height) / 2),
                    page.image_index,
                    info.enabled,
                );
                x += il.width + 6;
            } else if has_icon {
                // A bundled icon, in the button's text color.
                let s = crate::picture::IconRef::SIZE;
                let ix = if (i as i32) < large && !self.collapsed {
                    x
                } else {
                    r.left + (r.width() - s) / 2
                };
                #[cfg(feature = "icons")]
                crate::icons::draw_spec(
                    c,
                    Rect::bounds(ix, r.top + (r.height() - s) / 2, s, s),
                    page.icon.spec(),
                    tc,
                    info.enabled,
                );
                x += s + 8;
            }
            if (i as i32) < large && !self.collapsed {
                let tr = Rect::new(x, r.top, r.right - pad, r.bottom);
                let text = fit_text(c, page.caption(), tr.width().max(0), &bold);
                c.text_rect(
                    tr,
                    &text,
                    &bold,
                    tc,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            } else if (il.is_none() || page.image_index < 0) && !has_icon {
                // No image: the caption's first letter.
                let letter: String = page.caption().chars().take(1).collect();
                c.text_rect(r, &letter, &bold, tc, Alignment::Center, TextLayout::Center);
            }
        }
        c.frame_rect(Rect::new(0, 0, w, h), shadow);
    }
}

crate::published! {
    impl NavigationPane {
        @base ctl;
        ActivePage: Ref { get(s) s.deck.active; set(s, v) s.set_active(v); }
        Images: Ref (images, set_images);
        MaximizedCount: Int (maximized_count, set_maximized_count);
        ButtonHeight: Int (button_height, set_button_height);
        HeaderHeight: Int (header_height, set_header_height);
        Collapsed: Bool (collapsed, set_collapsed);
        CollapsedWidth: Int (collapsed_width, set_collapsed_width);
        ExpandedWidth: Int { get(s) s.expanded_width(); set(s, v) s.set_expanded_width(v); }
        Transition: Ident { get(s) s.deck.transition.kind; set(s, v) s.deck.transition.kind = v; }
        TransitionDuration: Int { get(s) s.deck.transition.duration; set(s, v) s.deck.transition.duration = v; }
        OnChange: Event (on_change);
        OnCollapse: Event (on_collapse);
        OnExpand: Event (on_expand);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<NavigationPane>();
    classes.register::<NavPanePage>();
}
