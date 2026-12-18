//! Stacks of pages without tabs, one page shown at a time: `CardPanel` /
//! `Card` (VCL), `Notebook` / `Page` (LCL).  One engine ([`Deck`]) drives
//! them, and [`crate::pagelist::PageList`] and the wizard too.
//!
//! The pages are ordinary child controls (`Align = alClient`), streamed as
//! children; the container hides all but the active one.  Either container
//! takes either page class.

use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::*;
use crate::graphics::{Canvas, PenStyle};
use crate::types::*;

/// `OnCardChange` (`OnPageChanged`, `OnChange`): the shown page changed
/// from `prev_card` to `next_card`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardChangeArgs {
    pub prev_card: Option<ComponentId>,
    pub next_card: Option<ComponentId>,
}

/// Whether `id` is a page of a deck, and if so whether it takes part in
/// `NextCard`/`PreviousCard` (`CardVisible`).
pub type PageTest = fn(&App, ComponentId) -> Option<bool>;

/// A [`Card`] or [`Page`].
pub fn is_deck_page(app: &App, id: ComponentId) -> Option<bool> {
    if let Some(c) = app.get::<Card>(id) {
        return Some(c.card_visible);
    }
    app.get::<Page>(id).map(|p| p.card_visible)
}

/// The engine of a page stack: which page is active, kept by id and by
/// index (`PageIndex` streams as a number; the pages may not exist yet).
#[derive(Debug)]
pub struct Deck {
    pub(crate) active: Option<ComponentId>,
    pub(crate) index: i32,
    /// The active page was set without the application at hand; applied
    /// on the next idle cycle.
    pub(crate) pending: bool,
    /// `Transition` / `TransitionDuration`: how a change of page shows.
    pub(crate) transition: crate::transition::TransitionProps,
}

impl Default for Deck {
    fn default() -> Self {
        Deck {
            active: None,
            index: -1,
            pending: true,
            transition: Default::default(),
        }
    }
}

impl Deck {
    /// The pages among `ctl`'s children, in order.
    pub fn pages(ctl: &ControlBase, app: &App, test: PageTest) -> Vec<ComponentId> {
        ctl.children()
            .iter()
            .copied()
            .filter(|c| test(app, *c).is_some())
            .collect()
    }
    pub fn active(&self) -> Option<ComponentId> {
        self.active
    }
    pub fn index(&self) -> i32 {
        self.index
    }
    pub fn set_active(&mut self, page: Option<ComponentId>) {
        if page != self.active {
            self.active = page;
            self.pending = true;
        }
    }
    pub fn set_index(&mut self, i: i32) {
        if i != self.index || self.active.is_none() {
            self.index = i;
            self.active = None;
            self.pending = true;
        }
    }
    /// Repairs the active page (a removed one, an index out of range) and
    /// shows it, hiding the others.
    pub fn apply(&mut self, ctl: &mut ControlBase, app: &mut App, test: PageTest) {
        self.pending = false;
        let pages = Self::pages(ctl, app, test);
        match self.active.and_then(|a| pages.iter().position(|p| *p == a)) {
            Some(i) => self.index = i as i32,
            None if self.index >= 0 && (self.index as usize) < pages.len() => {
                self.active = Some(pages[self.index as usize])
            }
            None => {
                self.active = pages.first().copied();
                self.index = if self.active.is_some() { 0 } else { -1 };
            }
        }
        if self.transition.kind != crate::transition::Transition::None {
            // The page on screen now, before the switch reaches the widgetset.
            let old = pages
                .iter()
                .copied()
                .find(|p| app.control(*p).is_some_and(|c| c.ctl().visible()));
            if old.is_some() && self.active.is_some() {
                crate::transition::switch_pages(app, ctl, self.transition, old, self.active);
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
        ctl.invalidate();
    }
    /// The page after (or before) the active one that takes part
    /// (`CardVisible`), wrapping around when `wrap`.
    pub fn neighbour(
        &self,
        ctl: &ControlBase,
        app: &App,
        test: PageTest,
        forward: bool,
        wrap: bool,
    ) -> Option<ComponentId> {
        let pages = Self::pages(ctl, app, test);
        let n = pages.len() as i32;
        let cur = self
            .active
            .and_then(|a| pages.iter().position(|p| *p == a))
            .map_or(if forward { -1 } else { n }, |i| i as i32);
        let step = if forward { 1 } else { -1 };
        let mut i = cur;
        for _ in 0..n {
            i += step;
            if i < 0 || i >= n {
                if !wrap {
                    return None;
                }
                i = (i + n) % n;
            }
            if i == cur {
                return None;
            }
            if test(app, pages[i as usize]) == Some(true) {
                return Some(pages[i as usize]);
            }
        }
        None
    }
}

// ---------------------------------------------------------------------------
// Pages
// ---------------------------------------------------------------------------

macro_rules! deck_page {
    ($(#[$m:meta])* $ty:ident, $cls:literal) => {
        $(#[$m])*
        #[derive(Debug)]
        pub struct $ty {
            pub ctl: ControlBase,
            pub(crate) card_visible: bool,
            pub(crate) image_index: i32,
            /// `IconName`: a bundled icon where a container shows one.
            pub(crate) icon: crate::picture::IconRef,
        }

        impl Default for $ty {
            fn default() -> Self {
                let mut ctl = ControlBase::with_size(200, 150);
                ctl.align = Align::Client;
                $ty { ctl, card_visible: true, image_index: -1, icon: crate::picture::IconRef::default() }
            }
        }

        impl $ty {
            pub fn caption(&self) -> &str {
                self.ctl.caption()
            }
            pub fn set_caption(&mut self, s: impl Into<String>) {
                self.ctl.set_caption(s);
            }
            crate::property! {
                /// `CardVisible`: whether `NextCard` / `PreviousCard` stop at it.
                card_visible, set_card_visible: bool => Dirty::PAINT;
                /// `ImageIndex`: its image where a container shows one.
                image_index, set_image_index: i32 => Dirty::PAINT;
            }
            /// `IconName`.
            pub fn icon_name(&self) -> &str {
                self.icon.spec()
            }
            /// `IconName :=` (`save`, `heart|clRed`): a bundled icon where
            /// a container shows one and `ImageIndex` is -1.
            pub fn set_icon_name(&mut self, v: &str) {
                self.icon.set(v, crate::picture::IconRef::SIZE);
                self.ctl.mark_dirty(Dirty::PAINT);
            }
        }

        crate::impl_component!($ty, class = $cls, control = ctl);
        impl Component for $ty {}

        impl Control for $ty {
            fn native_kind(&self) -> NativeKind {
                NativeKind::Panel
            }
            fn aligned_while_hidden(&self) -> bool {
                true
            }
            fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
                c.fill_rect(Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()), info.color);
            }
        }

        crate::published! {
            impl $ty {
                @base ctl;
                Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
                CardVisible: Bool (card_visible, set_card_visible);
                ImageIndex: Int (image_index, set_image_index);
                IconName: Str { get(s) s.icon_name().to_string(); set(s, v) s.set_icon_name(&v); }
            }
        }
    };
}

#[allow(unused_imports)]
pub(crate) use deck_page;

deck_page! {
    /// `Card`: one page of a [`CardPanel`].
    Card, "Card"
}
deck_page! {
    /// `Page`: one page of a [`Notebook`].
    Page, "Page"
}

// ---------------------------------------------------------------------------
// Containers
// ---------------------------------------------------------------------------

/// Generates a page-stack container: the struct with `ctl`, `deck`,
/// `loop_` and `on_change`, its methods and its `Component` / `Control`
/// implementations.  The type also implements `fn deck_changed(&mut self,
/// app: &mut App)` (called after the active page or the pages changed).
macro_rules! deck_container {
    ($(#[$m:meta])* $ty:ident, $cls:literal, $test:path, $w:expr, $h:expr $(, { $($(#[$fm:meta])* $fv:vis $f:ident : $ft:ty = $fi:expr),* $(,)? })?) => {
        $(#[$m])*
        #[derive(Debug)]
        pub struct $ty {
            pub ctl: ControlBase,
            pub(crate) deck: $crate::cardpanel::Deck,
            pub(crate) loop_: bool,
            pub on_change: $crate::event::Event<$crate::cardpanel::CardChangeArgs>,
            $($($(#[$fm])* $fv $f: $ft,)*)?
        }

        impl Default for $ty {
            fn default() -> Self {
                $ty { ctl: ControlBase::with_size($w, $h), deck: Default::default(), loop_: true, on_change: $crate::event::Event::new(), $($($f: $fi,)*)? }
            }
        }

        impl $ty {
            /// The pages, in order.
            pub fn pages(&self, app: &App) -> Vec<ComponentId> {
                $crate::cardpanel::Deck::pages(&self.ctl, app, $test)
            }
            pub fn page_count(&self, app: &App) -> usize {
                self.pages(app).len()
            }
            /// The page shown (`ActiveCard`, `ActivePage`).
            pub fn active(&self) -> Option<ComponentId> {
                self.deck.active
            }
            /// Its index among the pages (`ActiveCardIndex`, `PageIndex`).
            pub fn active_index(&self) -> i32 {
                self.deck.index
            }
            /// Sets the page shown without events; applied on the next idle
            /// cycle (use `select` when the application is at hand).
            pub fn set_active(&mut self, page: Option<ComponentId>) {
                self.deck.set_active(page);
            }
            /// Sets the index of the page shown without events (applied on
            /// the next idle cycle).
            pub fn set_active_index(&mut self, i: i32) {
                self.deck.set_index(i);
            }
            /// `Loop`: `NextCard` after the last page goes to the first.
            pub fn loop_(&self) -> bool {
                self.loop_
            }
            pub fn set_loop(&mut self, v: bool) {
                self.loop_ = v;
            }
            /// `Transition`: how a change of page shows (`ttNone`: at once).
            pub fn transition(&self) -> $crate::transition::Transition {
                self.deck.transition.kind
            }
            pub fn set_transition(&mut self, v: $crate::transition::Transition) {
                self.deck.transition.kind = v;
            }
            /// `TransitionDuration`: milliseconds (0: the default, 200).
            pub fn transition_duration(&self) -> i32 {
                self.deck.transition.duration
            }
            pub fn set_transition_duration(&mut self, v: i32) {
                self.deck.transition.duration = v;
            }
            /// Shows `page`, firing the change event; whether it changed.
            pub fn select(&mut self, app: &mut App, page: Option<ComponentId>) -> bool {
                let prev = self.deck.active;
                self.deck.active = page;
                self.deck.apply(&mut self.ctl, app, $test);
                let next = self.deck.active;
                if next == prev {
                    return false;
                }
                let mut a = $crate::cardpanel::CardChangeArgs { prev_card: prev, next_card: next };
                $crate::fire!(self.on_change, app, self, &mut a);
                self.deck_changed(app);
                true
            }
            /// Shows the page at `index`.
            pub fn select_index(&mut self, app: &mut App, index: usize) -> bool {
                let page = self.pages(app).get(index).copied();
                page.is_some() && self.select(app, page)
            }
            /// `NextCard`: the next page with `CardVisible`, wrapping when `Loop`.
            pub fn next_card(&mut self, app: &mut App) -> bool {
                let n = self.deck.neighbour(&self.ctl, app, $test, true, self.loop_);
                n.is_some() && self.select(app, n)
            }
            /// `PreviousCard`.
            pub fn previous_card(&mut self, app: &mut App) -> bool {
                let n = self.deck.neighbour(&self.ctl, app, $test, false, self.loop_);
                n.is_some() && self.select(app, n)
            }
            fn apply_deck(&mut self, app: &mut App) {
                self.deck.apply(&mut self.ctl, app, $test);
                self.deck_changed(app);
            }
        }

        $crate::impl_component!($ty, class = $cls, control = ctl);

    };
}
#[allow(unused_imports)]
pub(crate) use deck_container;

/// The height of the Material tab strip of a deck (`Notebook`, a `PageList` no tree drives): 48 dp on touch.
pub(crate) fn deck_strip_height() -> i32 {
    crate::visuals::ml::row_h()
}

/// Paints the Material tab strip of a deck: the pages' captions in fixed tabs, the active one in the primary
/// color over a 3 dp indicator, a hairline along the content.
pub(crate) fn paint_deck_strip(
    app: &App,
    ctl: &ControlBase,
    deck: &Deck,
    test: PageTest,
    c: &mut dyn Canvas,
    info: &PaintInfo,
) {
    use crate::visuals::ml;
    if c.character_cell().is_some() {
        return;
    }
    let (w, h) = (ctl.width(), deck_strip_height());
    let back = ml::surface();
    c.fill_rect(Rect::new(0, 0, w, h), back);
    c.line(
        Point::new(0, h - 1),
        Point::new(w, h - 1),
        ml::outline_variant(),
        PenStyle::Solid,
    );
    let pages = Deck::pages(ctl, app, test);
    if pages.is_empty() {
        return;
    }
    let n = pages.len() as i32;
    for (i, p) in pages.iter().enumerate() {
        let r = Rect::new(w * i as i32 / n, 0, w * (i as i32 + 1) / n, h);
        let active = deck.active == Some(*p);
        let color = if !info.enabled {
            ml::disabled(ml::on_surface(), back)
        } else if active {
            ml::primary()
        } else {
            ml::on_variant()
        };
        let caption = app
            .control(*p)
            .map(|c| c.ctl().caption().to_string())
            .unwrap_or_default();
        let text = crate::graphics::fit_text(c, &caption, (r.width() - 24).max(0), &info.font);
        c.text_rect(
            r,
            &text,
            &info.font,
            color,
            Alignment::Center,
            TextLayout::Center,
        );
        if active {
            ml::fill_rr(
                c,
                Rect::new(r.left + 4, h - 4, r.right - 4, h - 1),
                2,
                ml::primary(),
            );
        }
    }
}

/// The page whose tab is at `x` in a strip of `n` fixed tabs `w` wide.
pub(crate) fn deck_strip_hit(x: i32, w: i32, n: usize) -> Option<usize> {
    (n > 0 && w > 0 && x >= 0 && x < w).then(|| (x as i64 * n as i64 / w as i64) as usize)
}

/// The `Control` hooks of a deck with the Material tab strip (inside `impl Control`); `$on` says when it shows.
macro_rules! deck_strip_hooks {
    ($test:path, $on:expr) => {
        fn client_insets(&self) -> $crate::types::Rect {
            let on: fn(&Self) -> bool = $on;
            let b = match self.ctl.border_style() {
                $crate::types::BorderStyle::None => 0,
                $crate::types::BorderStyle::Single => 1,
            };
            $crate::types::Rect::new(
                b,
                b + if on(self) && $crate::visuals::ml::on() {
                    $crate::cardpanel::deck_strip_height()
                } else {
                    0
                },
                b,
                b,
            )
        }
        // (The pages' coordinates start under the strip.)
        fn client_origin(&self) -> $crate::types::Point {
            let i = self.client_insets();
            $crate::types::Point::new(i.left, i.top)
        }
        fn paint_with_app(
            &self,
            app: &$crate::app::App,
            c: &mut dyn $crate::graphics::Canvas,
            info: &$crate::controls::PaintInfo,
        ) {
            self.paint(c, info);
            let on: fn(&Self) -> bool = $on;
            if on(self) && $crate::visuals::ml::on() {
                $crate::cardpanel::paint_deck_strip(app, &self.ctl, &self.deck, $test, c, info);
            }
        }
        fn mouse_down(
            &mut self,
            app: &mut $crate::app::App,
            args: &mut $crate::messages::MouseArgs,
        ) {
            $crate::fire!(self.ctl.on_mouse_down, app, self, args);
            let on: fn(&Self) -> bool = $on;
            // (`args` are in client coordinates: the strip is above them.)
            let o = self.client_origin();
            let (x, y) = (args.x + o.x, args.y + o.y);
            if on(self)
                && $crate::visuals::ml::on()
                && args.button == $crate::types::MouseButton::Left
                && y >= 0
                && y < $crate::cardpanel::deck_strip_height()
            {
                let n = self.pages(app).len();
                if let Some(i) = $crate::cardpanel::deck_strip_hit(x, self.ctl.width(), n) {
                    self.select_index(app, i);
                }
            }
        }
    };
}
#[allow(unused_imports)]
pub(crate) use deck_strip_hooks;

/// The `Component` hooks of a page stack (inside `impl Component`).
macro_rules! deck_component_hooks {
    () => {
        fn loaded(&mut self, app: &mut App) {
            self.apply_deck(app);
        }
        fn wants_idle(&self) -> bool {
            self.deck.pending
        }
        fn idle(&mut self, app: &mut App) {
            self.apply_deck(app);
        }
    };
}
#[allow(unused_imports)]
pub(crate) use deck_component_hooks;

/// The `Control` hook of a page stack (inside `impl Control`): a new page
/// stays hidden behind the active one.
macro_rules! deck_child_hook {
    ($test:path) => {
        fn child_list_changed(&mut self, app: &mut App, child: ComponentId, inserted: bool) {
            // While streaming the pages come one by one: `loaded` applies
            // `PageIndex` once they are all there.
            if ($test(app, child).is_none() && inserted) || self.ctl.base.is_loading() {
                return;
            }
            if inserted
                && self.deck.active.is_some()
                && let Some(c) = app.control_mut(child)
            {
                c.ctl_mut().set_visible(false);
            }
            if !inserted && self.deck.active == Some(child) {
                self.deck.active = None;
            }
            self.apply_deck(app);
        }
    };
}
#[allow(unused_imports)]
pub(crate) use deck_child_hook;

deck_container! {
    /// `CardPanel`: a stack of [`Card`]s without tabs (VCL).  `NextCard` /
    /// `PreviousCard` step through them, wrapping when `Loop`.
    CardPanel, "CardPanel", is_deck_page, 300, 200
}

impl Component for CardPanel {
    deck_component_hooks!();
}

impl Control for CardPanel {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Panel
    }
    deck_child_hook!(is_deck_page);
}

impl CardPanel {
    /// `ActiveCard`.
    pub fn active_card(&self) -> Option<ComponentId> {
        self.deck.active
    }
    /// `ActiveCardIndex`.
    pub fn active_card_index(&self) -> i32 {
        self.deck.index
    }
    fn deck_changed(&mut self, _app: &mut App) {}
}

crate::published! {
    impl CardPanel {
        @base ctl;
        ActiveCard: Ref { get(s) s.deck.active; set(s, v) s.set_active(v); }
        #[nostore] ActiveCardIndex: Int { get(s) s.deck.index; set(s, v) s.set_active_index(v); }
        Loop: Bool (loop_, set_loop);
        BorderStyle: Ident { get(s) s.ctl.border_style(); set(s, v) s.ctl.set_border_style(v); }
        Transition: Ident { get(s) s.deck.transition.kind; set(s, v) s.deck.transition.kind = v; }
        TransitionDuration: Int { get(s) s.deck.transition.duration; set(s, v) s.deck.transition.duration = v; }
        OnCardChange: Event (on_change);
    }
}

deck_container! {
    /// `Notebook`: a stack of [`Page`]s without tabs (LCL); `PageIndex`
    /// picks the one shown.
    Notebook, "Notebook", is_deck_page, 300, 200
}

impl Component for Notebook {
    deck_component_hooks!();
}

impl Control for Notebook {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Panel
    }
    deck_child_hook!(is_deck_page);
    deck_strip_hooks!(is_deck_page, |_| true);
}

impl Notebook {
    /// `PageIndex`.
    pub fn page_index(&self) -> i32 {
        self.deck.index
    }
    /// `PageIndex` (applied on the next idle cycle; `select_index` fires
    /// `OnPageChanged` at once).
    pub fn set_page_index(&mut self, i: i32) {
        self.deck.set_index(i);
    }
    /// `Page[Index]`.
    pub fn page(&self, app: &App, index: usize) -> Option<ComponentId> {
        self.pages(app).get(index).copied()
    }
    fn deck_changed(&mut self, _app: &mut App) {}
}

crate::published! {
    impl Notebook {
        @base ctl;
        PageIndex: Int { get(s) s.deck.index; set(s, v) s.set_page_index(v); }
        Transition: Ident { get(s) s.deck.transition.kind; set(s, v) s.deck.transition.kind = v; }
        TransitionDuration: Int { get(s) s.deck.transition.duration; set(s, v) s.deck.transition.duration = v; }
        OnPageChanged: Event (on_change);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<CardPanel>();
    classes.register::<Card>();
    classes.register::<Notebook>();
    classes.register::<Page>();
    crate::event::register_args_type::<CardChangeArgs>("ccl::cardpanel::CardChangeArgs");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::Form;

    #[test]
    fn cards_switch_and_loop() {
        let mut app = App::headless();
        let f = app.create_form::<Form>();
        let cp = app.create_control::<CardPanel>(Some(f.id()), f.id());
        let cards: Vec<ComponentId> = (0..3)
            .map(|_| app.create_control::<Card>(Some(f.id()), cp.id()).id())
            .collect();
        app.show_form(f);
        assert_eq!(
            app.get::<CardPanel>(cp).unwrap().active_card(),
            Some(cards[0])
        );
        assert!(!app.control(cards[1]).unwrap().ctl().visible());
        app.get_mut::<Card>(cards[1])
            .unwrap()
            .set_card_visible(false);
        app.with_taken_as::<CardPanel, _>(cp, |app, c| assert!(c.next_card(app)));
        assert_eq!(
            app.get::<CardPanel>(cp).unwrap().active_card_index(),
            2,
            "skips a card that is not CardVisible"
        );
        app.with_taken_as::<CardPanel, _>(cp, |app, c| assert!(c.next_card(app)));
        assert_eq!(
            app.get::<CardPanel>(cp).unwrap().active_card(),
            Some(cards[0]),
            "Loop wraps"
        );
        app.get_mut::<CardPanel>(cp).unwrap().set_loop(false);
        app.with_taken_as::<CardPanel, _>(cp, |app, c| assert!(!c.previous_card(app)));
    }
}
