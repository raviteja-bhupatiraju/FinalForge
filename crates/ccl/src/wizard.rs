//! `Wizard` and `WizardPage` (JVCL's `TJvWizard`): pages walked through
//! with Back / Next / Finish / Cancel / Help buttons, a header with the
//! page's title and subtitle, and an optional route map listing the pages
//! down the left side.  A page with `Enabled = False` is skipped.

use crate::app::App;
use crate::buttonpanel::ButtonPanel;
use crate::cardpanel::{deck_child_hook, deck_component_hooks, deck_container};
use crate::comctrls::down_frame;
use crate::component::{Component, ComponentId};
use crate::containers::{header_fill, text_color};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, PenStyle, fit_text};
use crate::imglist::ImageList;
use crate::messages::*;
use crate::stdctrls::Button;
use crate::types::*;

/// `OnActivePageChanging`: the wizard is about to go from `current` to
/// `new_page`; `allow` false stays.
#[derive(Clone, Debug, PartialEq)]
pub struct WizardChangingArgs {
    pub current: Option<ComponentId>,
    pub new_page: Option<ComponentId>,
    pub allow: bool,
}

/// `OnFinishButtonClick` / `OnCancelButtonClick`: `allow` false keeps the
/// wizard open (no `ModalResult`).
#[derive(Clone, Debug, PartialEq)]
pub struct WizardButtonArgs {
    pub allow: bool,
}

/// `WizardPage`: one step of a [`Wizard`].  `Caption` is the header
/// title, `Subtitle` the line under it.
#[derive(Debug)]
pub struct WizardPage {
    pub ctl: ControlBase,
    subtitle: String,
    pub(crate) image_index: i32,
    /// `OnEnterPage`: the page became the active one.
    pub on_enter_page: Event<()>,
    /// `OnExitPage`: the wizard moves away from it.
    pub on_exit_page: Event<()>,
}

impl Default for WizardPage {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(300, 200);
        ctl.align = Align::Client;
        WizardPage {
            ctl,
            subtitle: String::new(),
            image_index: -1,
            on_enter_page: Event::new(),
            on_exit_page: Event::new(),
        }
    }
}

impl WizardPage {
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    crate::property! {
        /// `Subtitle`: the line under the title in the header.
        subtitle, set_subtitle: String => Dirty::PAINT;
        /// `ImageIndex`: the header image (in the wizard's `Images`).
        image_index, set_image_index: i32 => Dirty::PAINT;
    }
}

crate::impl_component!(WizardPage, class = "WizardPage", control = ctl);
impl Component for WizardPage {}

impl Control for WizardPage {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Panel
    }
    fn aligned_while_hidden(&self) -> bool {
        true
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        c.fill_rect(
            Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
            info.color,
        );
    }
}

crate::published! {
    impl WizardPage {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        Subtitle: Str (subtitle, set_subtitle);
        ImageIndex: Int (image_index, set_image_index);
        OnEnterPage: Event (on_enter_page);
        OnExitPage: Event (on_exit_page);
    }
}

fn is_wizard_page(app: &App, id: ComponentId) -> Option<bool> {
    app.get::<WizardPage>(id).map(|p| p.ctl.enabled())
}

/// The wizard's buttons, in their slot order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WizardButton {
    Back,
    Next,
    Finish,
    Cancel,
    Help,
}

const BUTTONS: [(WizardButton, &str); 5] = [
    (WizardButton::Help, "&Help"),
    (WizardButton::Back, "< &Back"),
    (WizardButton::Next, "&Next >"),
    (WizardButton::Finish, "&Finish"),
    (WizardButton::Cancel, "Cancel"),
];

deck_container! {
    /// `Wizard`: [`WizardPage`]s with a button bar, a header and an
    /// optional route map.  Next and Back skip disabled pages; Finish and
    /// Cancel close a modal form (`mrOk`, `mrCancel`) unless their event
    /// says not to.
    Wizard, "Wizard", is_wizard_page, 480, 340, {
        pub(crate) bar: Option<ComponentId> = None,
        pub(crate) buttons: [Option<ComponentId>; 5] = [None; 5],
        pub(crate) images: Option<ComponentId> = None,
        pub(crate) header_height: i32 = 58,
        pub(crate) show_header: bool = true,
        pub(crate) show_route_map: bool = false,
        pub(crate) route_map_width: i32 = 140,
        pub(crate) show_help: bool = false,
        pub on_changing: Event<WizardChangingArgs> = Event::new(),
        pub on_finish: Event<WizardButtonArgs> = Event::new(),
        pub on_cancel: Event<WizardButtonArgs> = Event::new(),
        pub on_help: Event<()> = Event::new(),
    }
}

impl Wizard {
    crate::property! {
        /// `Images`: the header images (`ImageIndex` of each page).
        images, set_images: Option<ComponentId> => Dirty::PAINT;
    }
    /// `ActivePage`.
    pub fn active_page(&self) -> Option<ComponentId> {
        self.deck.active
    }
    /// `ShowHeader` / `HeaderHeight` / `ShowRouteMap` / `RouteMapWidth`
    /// change the client area.
    fn relayout(&mut self) {
        self.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
    }
    pub fn show_header(&self) -> bool {
        self.show_header
    }
    pub fn set_show_header(&mut self, v: bool) {
        self.show_header = v;
        self.relayout();
    }
    pub fn header_height(&self) -> i32 {
        self.header_height
    }
    pub fn set_header_height(&mut self, v: i32) {
        self.header_height = v.max(0);
        self.relayout();
    }
    pub fn show_route_map(&self) -> bool {
        self.show_route_map
    }
    pub fn set_show_route_map(&mut self, v: bool) {
        self.show_route_map = v;
        self.relayout();
    }
    pub fn route_map_width(&self) -> i32 {
        self.route_map_width
    }
    pub fn set_route_map_width(&mut self, v: i32) {
        self.route_map_width = v.max(0);
        self.relayout();
    }
    pub fn show_help(&self) -> bool {
        self.show_help
    }
    /// `ShowHelp`: a Help button on the left of the bar.
    pub fn set_show_help(&mut self, v: bool) {
        self.show_help = v;
        self.deck.pending = true;
    }
    /// The inner button `b`.
    pub fn button(&self, b: WizardButton) -> Option<ComponentId> {
        BUTTONS
            .iter()
            .position(|x| x.0 == b)
            .and_then(|i| self.buttons[i])
    }
    /// The page Next goes to (`None` on the last enabled page).
    pub fn next_page(&self, app: &App) -> Option<ComponentId> {
        self.deck
            .neighbour(&self.ctl, app, is_wizard_page, true, false)
    }
    /// The page Back goes to.
    pub fn previous_page(&self, app: &App) -> Option<ComponentId> {
        self.deck
            .neighbour(&self.ctl, app, is_wizard_page, false, false)
    }
    /// Goes to `page` with `OnActivePageChanging` (which may refuse), the
    /// pages' `OnExitPage` / `OnEnterPage` and `OnActivePageChanged`.
    pub fn go_to(&mut self, app: &mut App, page: Option<ComponentId>) -> bool {
        let current = self.deck.active;
        if page == current || page.is_none() {
            return false;
        }
        let mut a = WizardChangingArgs {
            current,
            new_page: page,
            allow: true,
        };
        crate::fire!(self.on_changing, app, self, &mut a);
        if !a.allow {
            return false;
        }
        if let Some(c) = current {
            app.with_taken_as::<WizardPage, _>(c, |app, p| {
                crate::fire!(p.on_exit_page, app, p, &mut ())
            });
        }
        let moved = self.select(app, page);
        if moved && let Some(p) = self.deck.active {
            app.with_taken_as::<WizardPage, _>(p, |app, p| {
                crate::fire!(p.on_enter_page, app, p, &mut ())
            });
        }
        moved
    }
    /// The Next button.
    pub fn next(&mut self, app: &mut App) -> bool {
        let p = self.next_page(app);
        self.go_to(app, p)
    }
    /// The Back button.
    pub fn back(&mut self, app: &mut App) -> bool {
        let p = self.previous_page(app);
        self.go_to(app, p)
    }
    fn close_with(&mut self, app: &mut App, result: ModalResult) {
        if let Some(form) = self.ctl.parent().and_then(|p| app.nearest_form(p))
            && let Some(f) = app.form_mut(form)
        {
            f.form_mut().set_modal_result(result);
        }
    }
    /// The Finish button: `OnFinishButtonClick`, then `mrOk`.
    pub fn finish(&mut self, app: &mut App) -> bool {
        let mut a = WizardButtonArgs { allow: true };
        crate::fire!(self.on_finish, app, self, &mut a);
        if a.allow {
            self.close_with(app, ModalResult::Ok);
        }
        a.allow
    }
    /// The Cancel button: `OnCancelButtonClick`, then `mrCancel`.
    pub fn cancel(&mut self, app: &mut App) -> bool {
        let mut a = WizardButtonArgs { allow: true };
        crate::fire!(self.on_cancel, app, self, &mut a);
        if a.allow {
            self.close_with(app, ModalResult::Cancel);
        }
        a.allow
    }
    fn press(&mut self, app: &mut App, b: WizardButton) {
        match b {
            WizardButton::Back => {
                self.back(app);
            }
            WizardButton::Next => {
                self.next(app);
            }
            WizardButton::Finish => {
                self.finish(app);
            }
            WizardButton::Cancel => {
                self.cancel(app);
            }
            WizardButton::Help => crate::fire!(self.on_help, app, self, &mut ()),
        }
    }
    /// Makes the button bar (an inner `ButtonPanel`, not streamed).
    fn ensure_bar(&mut self, app: &mut App) {
        let me = self.ctl.base.id();
        if self.bar.is_some_and(|b| app.exists(b)) {
            return;
        }
        let bar = app.insert_boxed(Box::new(ButtonPanel::bare()), Some(me));
        app.set_parent(bar, Some(me));
        for (i, (b, caption)) in BUTTONS.iter().enumerate() {
            let id = app.create_control::<Button>(Some(me), bar).id();
            let b = *b;
            if let Some(btn) = app.get_mut::<Button>(id) {
                btn.set_caption(*caption);
                btn.ctl.set_size(75, 25);
                btn.cancel = b == WizardButton::Cancel;
                btn.on_click.set(move |app, sender, _| {
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<Wizard, _>(me, |app, w| w.press(app, b));
                    });
                });
            }
            self.buttons[i] = Some(id);
        }
        if let Some(p) = app.get_mut::<ButtonPanel>(bar) {
            p.left = self.buttons[0].into_iter().collect();
            p.right = self.buttons[1..].iter().flatten().copied().collect();
        }
        self.bar = Some(bar);
    }
    /// Enables the buttons for the active page.
    fn deck_changed(&mut self, app: &mut App) {
        self.loop_ = false;
        self.ensure_bar(app);
        let (back, next) = (
            self.previous_page(app).is_some(),
            self.next_page(app).is_some(),
        );
        let has_page = self.deck.active.is_some();
        for (i, (b, _)) in BUTTONS.iter().enumerate() {
            let Some(btn) = self.buttons[i].and_then(|id| app.get_mut::<Button>(id)) else {
                continue;
            };
            let (enabled, visible) = match b {
                WizardButton::Back => (back, true),
                WizardButton::Next => (next, true),
                WizardButton::Finish => (has_page && !next, true),
                WizardButton::Cancel => (true, true),
                WizardButton::Help => (true, self.show_help),
            };
            btn.ctl.set_enabled(enabled);
            btn.ctl.set_visible(visible);
            // Enter clicks Next, and Finish on the last page.
            btn.default =
                (*b == WizardButton::Next && next) || (*b == WizardButton::Finish && !next);
        }
        self.ctl.invalidate();
    }
    fn route_rects(
        &self,
        app: &App,
        m: &dyn crate::graphics::TextMetrics,
    ) -> Vec<(ComponentId, Rect)> {
        let top = if self.show_header {
            self.header_height
        } else {
            0
        } + 8;
        let row = m.character_cell().map_or(22, |c| c.cy);
        self.pages(app)
            .into_iter()
            .enumerate()
            .map(|(i, p)| {
                (
                    p,
                    Rect::new(
                        4,
                        top + i as i32 * row,
                        self.route_map_width - 4,
                        top + (i as i32 + 1) * row,
                    ),
                )
            })
            .collect()
    }
}

impl Component for Wizard {
    fn after_construction(&mut self, app: &mut App) {
        self.ensure_bar(app);
    }
    deck_component_hooks!();
}

impl Control for Wizard {
    fn native_kind(&self) -> NativeKind {
        NativeKind::Panel
    }
    deck_child_hook!(is_wizard_page);
    fn client_insets(&self) -> Rect {
        let top = if self.show_header {
            self.header_height
        } else {
            0
        };
        let left = if self.show_route_map {
            self.route_map_width
        } else {
            0
        };
        Rect::new(left, top, 0, 0)
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left || !self.show_route_map {
            return;
        }
        // A click on an enabled page in the route map goes there.
        let o = self.client_origin();
        let p = Point::new(args.x + o.x, args.y + o.y);
        if let Some((page, _)) = self
            .route_rects(app, app.metrics())
            .into_iter()
            .find(|(_, r)| r.contains(p))
            && is_wizard_page(app, page) == Some(true)
        {
            self.go_to(app, Some(page));
        }
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        let tc = text_color(info.enabled);
        let pad = c.character_cell().map_or(12, |cc| cc.cx);
        let shadow = Color::System(SystemColor::BtnShadow);
        let page = self.deck.active.and_then(|a| app.get::<WizardPage>(a));
        if self.show_header {
            let hr = Rect::new(0, 0, w, self.header_height);
            c.fill_rect(hr, Color::WINDOW);
            c.line(
                Point::new(0, hr.bottom - 1),
                Point::new(w, hr.bottom - 1),
                shadow,
                PenStyle::Solid,
            );
            if let Some(p) = page {
                let mut right = w - pad;
                if let (Some(il), true) = (
                    self.images.and_then(|i| app.get::<ImageList>(i)),
                    p.image_index >= 0,
                ) {
                    right -= il.width + pad;
                    il.draw(
                        c,
                        Point::new(right + pad / 2, (self.header_height - il.height) / 2),
                        p.image_index,
                        info.enabled,
                    );
                }
                let line = c.text_height(&info.font);
                let bold = info.font.clone().with_style(FontStyle::Bold);
                let title_r = Rect::new(pad, 4, right, 4 + line + 2);
                c.text_rect(
                    title_r,
                    &fit_text(c, p.caption(), title_r.width().max(0), &bold),
                    &bold,
                    Color::WINDOW_TEXT,
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
                let sub_r = Rect::new(pad * 2, title_r.bottom + 2, right, self.header_height - 2);
                c.text_rect(
                    sub_r,
                    &fit_text(c, &p.subtitle, sub_r.width().max(0), &info.font),
                    &info.font,
                    Color::WINDOW_TEXT,
                    Alignment::LeftJustify,
                    TextLayout::Top,
                );
            }
        }
        if self.show_route_map {
            let top = if self.show_header {
                self.header_height
            } else {
                0
            };
            let rm = Rect::new(0, top, self.route_map_width, h);
            c.fill_rect(rm, header_fill());
            c.line(
                Point::new(rm.right - 1, rm.top),
                Point::new(rm.right - 1, rm.bottom),
                shadow,
                PenStyle::Solid,
            );
            for (p, r) in self.route_rects(app, c) {
                let Some(wp) = app.get::<WizardPage>(p) else {
                    continue;
                };
                let active = Some(p) == self.deck.active;
                let enabled = wp.ctl.enabled();
                if active {
                    c.fill_rect(Rect::new(r.left, r.top, r.left + 3, r.bottom), down_frame());
                }
                let font = if active {
                    info.font.clone().with_style(FontStyle::Bold)
                } else {
                    info.font.clone()
                };
                let tr = Rect::new(r.left + 8, r.top, r.right, r.bottom);
                c.text_rect(
                    tr,
                    &fit_text(c, wp.caption(), tr.width().max(0), &font),
                    &font,
                    text_color(enabled && info.enabled),
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            }
        }
        let _ = tc;
    }
}

crate::published! {
    impl Wizard {
        @base ctl;
        ActivePage: Ref { get(s) s.deck.active; set(s, v) s.set_active(v); }
        Images: Ref (images, set_images);
        ShowHeader: Bool (show_header, set_show_header);
        HeaderHeight: Int (header_height, set_header_height);
        ShowRouteMap: Bool (show_route_map, set_show_route_map);
        RouteMapWidth: Int (route_map_width, set_route_map_width);
        ShowHelp: Bool (show_help, set_show_help);
        OnActivePageChanging: Event (on_changing);
        OnActivePageChanged: Event (on_change);
        OnFinishButtonClick: Event (on_finish);
        OnCancelButtonClick: Event (on_cancel);
        OnHelpButtonClick: Event (on_help);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<Wizard>();
    classes.register::<WizardPage>();
    crate::event::register_args_type::<WizardChangingArgs>("ccl::wizard::WizardChangingArgs");
    crate::event::register_args_type::<WizardButtonArgs>("ccl::wizard::WizardButtonArgs");
}
