//! `TrayIcon`: an icon in the notification area (the system tray), with a
//! hint, a context menu (`PopupMenu`, shown on a right click) and balloon
//! notifications.

use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId};
use crate::event::Event;
use crate::graphics::Image;
use crate::types::*;

crate::ccl_enum! {
    /// The icon of a balloon notification.
    pub enum BalloonFlags {
        None => "bfNone",
        Info => "bfInfo",
        Warning => "bfWarning",
        Error => "bfError",
    }
}

/// What the widgetset shows for a tray icon.
#[derive(Clone, Debug, PartialEq)]
pub struct TrayIconState {
    /// `None`: the program's icon.
    pub icon: Option<Image>,
    pub hint: String,
}

/// What happened to a tray icon (from the widgetset).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    Click,
    DblClick,
    /// A right click (or the menu key) at a screen position: the context
    /// menu.
    Menu(Point),
    /// The user clicked the balloon.
    BalloonClick,
}

/// `TrayIcon`.
#[derive(Debug)]
pub struct TrayIcon {
    pub(crate) base: ComponentBase,
    pub(crate) visible: bool,
    pub(crate) hint: String,
    pub(crate) icon: Option<Image>,
    pub(crate) popup_menu: Option<ComponentId>,
    pub(crate) balloon_title: String,
    pub(crate) balloon_hint: String,
    pub(crate) balloon_flags: BalloonFlags,
    /// Milliseconds.
    pub(crate) balloon_timeout: i32,
    /// `Icons`: an image list to animate through.
    pub(crate) icons: Option<ComponentId>,
    pub(crate) animate: bool,
    /// Milliseconds per frame.
    pub(crate) animate_interval: i32,
    frame: i32,
    frame_due: Option<std::time::Instant>,
    /// The form hidden by `MinimizeToTray`, shown again by `Restore`.
    minimized_form: Option<ComponentId>,
    /// What the widgetset shows now (`None`: no icon).
    shown: Option<TrayIconState>,
    pub on_click: Event<()>,
    pub on_dbl_click: Event<()>,
    pub on_balloon_click: Event<()>,
}

impl Default for TrayIcon {
    fn default() -> Self {
        TrayIcon {
            base: ComponentBase::default(),
            visible: false,
            hint: String::new(),
            icon: None,
            popup_menu: None,
            balloon_title: String::new(),
            balloon_hint: String::new(),
            balloon_flags: BalloonFlags::None,
            balloon_timeout: 10000,
            icons: None,
            animate: false,
            animate_interval: 1000,
            frame: 0,
            frame_due: None,
            minimized_form: None,
            shown: None,
            on_click: Event::new(),
            on_dbl_click: Event::new(),
            on_balloon_click: Event::new(),
        }
    }
}

crate::impl_component!(TrayIcon, class = "TrayIcon", base = base);

impl TrayIcon {
    pub fn visible(&self) -> bool {
        self.visible
    }
    /// `Visible`: shows or removes the icon (at the next idle).
    pub fn set_visible(&mut self, v: bool) {
        self.visible = v;
    }
    pub fn hint(&self) -> &str {
        &self.hint
    }
    pub fn set_hint(&mut self, s: impl Into<String>) {
        self.hint = s.into();
    }
    pub fn icon(&self) -> Option<&Image> {
        self.icon.as_ref()
    }
    /// `Icon` (`None`: the program's icon).
    pub fn set_icon(&mut self, img: Option<Image>) {
        self.icon = img;
    }
    crate::property! {
        /// `PopupMenu`: shown on a right click.
        popup_menu, set_popup_menu: Option<ComponentId>;
        /// `BalloonFlags`: the balloon's icon.
        balloon_flags, set_balloon_flags: BalloonFlags;
        /// `BalloonTimeout` in milliseconds (the system may shorten it).
        balloon_timeout, set_balloon_timeout: i32;
        /// `Icons`: the image list `Animate` cycles through.
        icons, set_icons: Option<ComponentId>;
        /// `AnimateInterval`: milliseconds per frame.
        animate_interval, set_animate_interval: i32;
    }
    /// `Animate`: the icon cycles through `Icons`.
    pub fn animate(&self) -> bool {
        self.animate
    }
    pub fn set_animate(&mut self, v: bool) {
        self.animate = v;
        self.frame_due = None;
    }
    /// `Show`.
    pub fn show(&mut self, app: &mut App) {
        self.visible = true;
        self.update(app);
    }
    /// `Hide`.
    pub fn hide(&mut self, app: &mut App) {
        self.visible = false;
        self.update(app);
    }
    /// `MinimizeToTray`: hides `form` (the main form by default) and shows
    /// the icon; [`TrayIcon::restore`] (or a click when `OnClick` is not
    /// assigned) brings it back.
    pub fn minimize_to_tray(&mut self, app: &mut App, form: Option<ComponentId>) {
        let Some(form) = form.or_else(|| app.main_form()) else {
            return;
        };
        app.hide_form(form);
        self.minimized_form = Some(form);
        self.show(app);
    }
    /// Shows the form `MinimizeToTray` hid.
    pub fn restore(&mut self, app: &mut App) {
        if let Some(f) = self.minimized_form.take().filter(|f| app.exists(*f)) {
            app.show_form(f);
        }
    }
    pub fn balloon_title(&self) -> &str {
        &self.balloon_title
    }
    pub fn set_balloon_title(&mut self, s: impl Into<String>) {
        self.balloon_title = s.into();
    }
    pub fn balloon_hint(&self) -> &str {
        &self.balloon_hint
    }
    pub fn set_balloon_hint(&mut self, s: impl Into<String>) {
        self.balloon_hint = s.into();
    }

    /// What the widgetset should show (`None`: nothing).
    fn wanted(&self) -> Option<TrayIconState> {
        (self.visible && !self.base.is_designing()).then(|| TrayIconState {
            icon: self.icon.clone(),
            hint: self.hint.clone(),
        })
    }

    /// Steps `Animate` to the next image of `Icons`.
    fn animate_step(&mut self, app: &App) {
        if !self.animate || !self.visible {
            return;
        }
        let Some(il) = self
            .icons
            .and_then(|i| app.get::<crate::imglist::ImageList>(i))
        else {
            return;
        };
        let now = std::time::Instant::now();
        if self.frame_due.is_some_and(|d| now < d) || il.count() == 0 {
            return;
        }
        self.frame = (self.frame + 1) % il.count() as i32;
        self.icon = il.get(self.frame).cloned();
        self.frame_due =
            Some(now + std::time::Duration::from_millis(self.animate_interval.max(50) as u64));
    }

    /// Puts the icon in the notification area, changes it or removes it,
    /// as `Visible`, `Icon` and `Hint` say.
    fn update(&mut self, app: &mut App) {
        let wanted = self.wanted();
        if wanted == self.shown {
            return;
        }
        let id = self.base.id();
        app.fw.tray.get_or_insert(|app, id, ev| {
            app.with_taken_as::<TrayIcon, _>(id, |app, t| t.handle(app, ev));
        });
        // A widgetset without a tray shows nothing; it is not asked again
        // until something changes.
        app.with_ws(|app, ws| ws.tray_icon(app, id, wanted.as_ref()));
        self.shown = wanted;
    }

    /// `ShowBalloonHint`: `BalloonHint` under `BalloonTitle`, from the icon
    /// (shown first if it is not).
    pub fn show_balloon_hint(&mut self, app: &mut App) {
        self.update(app);
        let (id, title, text, flags, timeout) = (
            self.base.id(),
            self.balloon_title.clone(),
            self.balloon_hint.clone(),
            self.balloon_flags,
            self.balloon_timeout.max(0) as u32,
        );
        app.with_ws(|app, ws| ws.tray_balloon(app, id, &title, &text, flags, timeout));
    }

    /// An event from the widgetset.
    pub(crate) fn handle(&mut self, app: &mut App, ev: TrayEvent) {
        match ev {
            TrayEvent::Click if !self.on_click.is_assigned() && self.minimized_form.is_some() => {
                self.restore(app)
            }
            TrayEvent::Click => crate::fire!(self.on_click, app, self, &mut ()),
            TrayEvent::DblClick => crate::fire!(self.on_dbl_click, app, self, &mut ()),
            TrayEvent::BalloonClick => crate::fire!(self.on_balloon_click, app, self, &mut ()),
            TrayEvent::Menu(at) => {
                if let Some(menu) = self.popup_menu.filter(|m| app.exists(*m)) {
                    app.popup_at_screen(menu, at);
                }
            }
        }
    }
}

impl Component for TrayIcon {
    fn wants_idle(&self) -> bool {
        true
    }
    fn idle(&mut self, app: &mut App) {
        self.animate_step(app);
        self.update(app);
    }
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove {
            if self.icons == Some(component) {
                self.icons = None;
            }
            if self.popup_menu == Some(component) {
                self.popup_menu = None;
            }
        }
    }
    fn before_destruction(&mut self, app: &mut App) {
        if self.shown.take().is_some() {
            let id = self.base.id();
            app.with_ws(|app, ws| ws.tray_icon(app, id, None));
        }
    }
}

crate::published! {
    impl TrayIcon {
        @base base;
        Visible: Bool (visible, set_visible);
        Hint: Str { get(s) s.hint.clone(); set(s, v) s.set_hint(v); }
        Icon: Picture (icon, set_icon);
        PopupMenu: Ref (popup_menu, set_popup_menu);
        BalloonTitle: Str { get(s) s.balloon_title.clone(); set(s, v) s.set_balloon_title(v); }
        BalloonHint: Str { get(s) s.balloon_hint.clone(); set(s, v) s.set_balloon_hint(v); }
        BalloonFlags: Ident (balloon_flags, set_balloon_flags);
        BalloonTimeout: Int (balloon_timeout, set_balloon_timeout);
        Icons: Ref (icons, set_icons);
        Animate: Bool { get(s) s.animate; set(s, v) s.set_animate(v); }
        AnimateInterval: Int (animate_interval, set_animate_interval);
        OnClick: Event (on_click);
        OnDblClick: Event (on_dbl_click);
        OnBalloonClick: Event (on_balloon_click);
    }
}
