//! `TCustomForm` / `Form`.
//!
//! A form is a top-level control.  The data lives in [`FormBase`], the
//! behavior in the default methods of [`FormControl`], so a user form that
//! embeds a [`Form`] (composition instead of subclassing) keeps everything.
//!
//! The application, not the form, implements `Show`, `ShowModal` and
//! `Close`, because those need the registry, the widgetset and the message
//! loop (`App::show_form`, `App::show_modal`, `App::close_form`).

use crate::app::App;
use crate::appevents::{DropFilesArgs, ShortCutArgs};
use crate::component::{Component, ComponentId};
use crate::controls::{Control, ControlBase, Dirty};
use crate::event::Event;
use crate::messages::*;
use crate::ownerdraw::{PaintArgs, PaintEvent};
use crate::types::*;

crate::ccl_enum! {
    /// `TBorderIcon`: a button in the title bar.
    pub enum BorderIcon {
        SystemMenu => "biSystemMenu",
        Minimize => "biMinimize",
        Maximize => "biMaximize",
        Help => "biHelp",
    }
}

/// `TBorderIcons`.
pub type BorderIcons = EnumSet<BorderIcon>;

crate::ccl_enum! {
    /// `TShowInTaskbar`: whether the form has a task bar button.
    pub enum ShowInTaskBar {
        Default => "stDefault",
        Always => "stAlways",
        Never => "stNever",
    }
}

crate::ccl_enum! {
    /// `TPopupMode`: which window a form stays above.
    pub enum PopupMode {
        None => "pmNone",
        Auto => "pmAuto",
        Explicit => "pmExplicit",
    }
}

crate::ccl_enum! {
    /// `TDefaultMonitor`: where a form opens.
    pub enum DefaultMonitor {
        Desktop => "dmDesktop",
        Primary => "dmPrimary",
        MainForm => "dmMainForm",
        ActiveForm => "dmActiveForm",
    }
}

crate::ccl_enum! {
    /// `TFormBackdrop`: the material behind a form (Windows 11's system
    /// backdrops, `DWMWA_SYSTEMBACKDROP_TYPE`).
    pub enum Backdrop {
        /// A plain, solid window.
        None => "bdNone",
        /// Whatever the system picks for the window (usually nothing).
        Auto => "bdAuto",
        /// Mica: the desktop wallpaper, blurred and tinted (main windows).
        Mica => "bdMica",
        /// Mica Alt: a stronger tint (tabbed windows, title bars).
        MicaAlt => "bdMicaAlt",
        /// Acrylic: what is behind the window, blurred (transient windows:
        /// popups, flyouts, tool windows).
        Acrylic => "bdAcrylic",
    }
}

crate::ccl_enum! {
    /// `TTitleBarTheme`: light or dark title bar and frame.
    pub enum TitleBarTheme {
        /// The application's style decides (dark with a dark style).
        Default => "tbDefault",
        /// The desktop's light/dark app setting, followed while it changes.
        System => "tbSystem",
        Light => "tbLight",
        Dark => "tbDark",
    }
}

crate::ccl_enum! {
    /// `TWindowCorners`: the rounding of a form's corners (Windows 11,
    /// `DWMWA_WINDOW_CORNER_PREFERENCE`).
    pub enum WindowCorners {
        /// The system's choice (round for most windows).
        Default => "wcDefault",
        Round => "wcRound",
        /// A smaller radius (menus and tool windows use it).
        RoundSmall => "wcRoundSmall",
        Square => "wcSquare",
    }
}

/// `OnMenuBarContext` arguments: a right click on the main menu bar (its empty part, or a title
/// where the system lets it through).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuBarContextArgs {
    /// Where, in the form's client coordinates (above the client area: `y` is negative).
    pub pos: Point,
}

/// `TCustomForm`'s fields.
#[derive(Debug)]
pub struct FormBase {
    pub ctl: ControlBase,
    pub(crate) border_style: FormBorderStyle,
    pub(crate) form_style: FormStyle,
    /// `WindowMenu`: the menu item an MDI form lists its children under.
    pub(crate) window_menu: Option<ComponentId>,
    /// `Icon` (`None`: the program's).
    pub(crate) icon: Option<crate::graphics::Image>,
    pub(crate) window_state: WindowState,
    /// The normal bounds while the form is maximized or minimized.
    pub(crate) restored_bounds: Option<Rect>,
    pub(crate) position: Position,
    pub(crate) modal_result: ModalResult,
    pub(crate) active_control: Option<ComponentId>,
    pub(crate) key_preview: bool,
    pub(crate) menu: Option<ComponentId>,
    pub(crate) menu_bar_visible: bool,
    pub(crate) active: bool,
    pub(crate) modal: bool,
    pub(crate) shown_once: bool,
    // ---- package F ----
    pub(crate) border_icons: BorderIcons,
    pub(crate) show_in_task_bar: ShowInTaskBar,
    pub(crate) alpha_blend: bool,
    pub(crate) alpha_blend_value: i32,
    pub(crate) transparent_color: bool,
    pub(crate) transparent_color_value: Color,
    pub(crate) popup_mode: PopupMode,
    pub(crate) popup_parent: Option<ComponentId>,
    pub(crate) default_monitor: DefaultMonitor,
    pub(crate) screen_snap: bool,
    pub(crate) snap_buffer: i32,
    pub(crate) allow_drop_files: bool,
    pub(crate) enter_as_tab: bool,
    pub(crate) auto_scroll: bool,
    /// The DPI of the form's monitor (`CurrentPPI`; 0: not reported yet;
    /// see [`crate::dpi`]).
    pub(crate) current_ppi: i32,
    // ---- modern window chrome ----
    pub(crate) backdrop: Backdrop,
    pub(crate) title_bar_theme: TitleBarTheme,
    pub(crate) corners: WindowCorners,
    pub(crate) caption_color: Color,
    pub(crate) border_color: Color,
    /// `Uses`: the data modules whose components this form refers to
    /// (`ShopData.CustomersSource`); Final Forge's File > Use Data Module.
    /// The program ignores it: the references name the modules.
    pub uses: Vec<String>,

    pub on_create: Event<()>,
    pub on_destroy: Event<()>,
    pub on_show: Event<()>,
    pub on_hide: Event<()>,
    pub on_activate: Event<()>,
    pub on_deactivate: Event<()>,
    pub on_close_query: Event<CloseQueryArgs>,
    pub on_close: Event<CloseArgs>,
    /// `OnShortCut`: a key before the controls see it (`handled` takes it).
    pub on_short_cut: Event<ShortCutArgs>,
    /// `OnDropFiles`: files dropped from the desktop (`AllowDropFiles`).
    pub on_drop_files: Event<DropFilesArgs>,
    /// `OnMenuBarContext`: a right click on the main menu bar (graphical widgetsets).
    pub on_menu_bar_context: Event<MenuBarContextArgs>,
    /// `OnWindowStateChange`: minimized, maximized or restored.
    pub on_window_state_change: Event<()>,
    /// `OnPaint`: draws on the form after its background.
    pub on_paint: PaintEvent<PaintArgs>,
}

impl Default for FormBase {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(320, 240);
        ctl.visible = false;
        ctl.color = Color::FORM;
        ctl.parent_color = false;
        ctl.parent_font = false;
        FormBase {
            ctl,
            border_style: FormBorderStyle::Sizeable,
            form_style: FormStyle::Normal,
            window_menu: None,
            icon: None,
            window_state: WindowState::Normal,
            restored_bounds: None,
            position: Position::Designed,
            modal_result: ModalResult::None,
            active_control: None,
            key_preview: false,
            menu: None,
            menu_bar_visible: true,
            active: false,
            modal: false,
            shown_once: false,
            border_icons: BorderIcons::of(&[
                BorderIcon::SystemMenu,
                BorderIcon::Minimize,
                BorderIcon::Maximize,
            ]),
            show_in_task_bar: ShowInTaskBar::Default,
            alpha_blend: false,
            alpha_blend_value: 255,
            transparent_color: false,
            transparent_color_value: Color::BLACK,
            popup_mode: PopupMode::None,
            popup_parent: None,
            default_monitor: DefaultMonitor::ActiveForm,
            screen_snap: false,
            snap_buffer: 10,
            allow_drop_files: false,
            enter_as_tab: false,
            auto_scroll: false,
            current_ppi: 0,
            backdrop: Backdrop::None,
            title_bar_theme: TitleBarTheme::Default,
            corners: WindowCorners::Default,
            caption_color: Color::DEFAULT,
            border_color: Color::DEFAULT,
            uses: Vec::new(),
            on_create: Event::new(),
            on_destroy: Event::new(),
            on_show: Event::new(),
            on_hide: Event::new(),
            on_activate: Event::new(),
            on_deactivate: Event::new(),
            on_close_query: Event::new(),
            on_close: Event::new(),
            on_short_cut: Event::new(),
            on_drop_files: Event::new(),
            on_menu_bar_context: Event::new(),
            on_window_state_change: Event::new(),
            on_paint: PaintEvent::new(),
        }
    }
}

/// Lets `crate::property!` setters mark the form dirty.
impl crate::controls::ControlAccess for FormBase {
    fn ctl(&self) -> &ControlBase {
        &self.ctl
    }
    fn ctl_mut(&mut self) -> &mut ControlBase {
        &mut self.ctl
    }
}

/// `TControl`'s properties on every form (`self.set_bounds(..)`).
impl std::ops::Deref for FormBase {
    type Target = ControlBase;
    fn deref(&self) -> &ControlBase {
        &self.ctl
    }
}

impl std::ops::DerefMut for FormBase {
    fn deref_mut(&mut self) -> &mut ControlBase {
        &mut self.ctl
    }
}

impl FormBase {
    pub fn modal_result(&self) -> ModalResult {
        self.modal_result
    }
    /// Setting a non-`None` result ends `ShowModal`.
    pub fn set_modal_result(&mut self, r: ModalResult) {
        self.modal_result = r;
    }
    pub fn active_control(&self) -> Option<ComponentId> {
        self.active_control
    }
    pub fn key_preview(&self) -> bool {
        self.key_preview
    }
    pub fn set_key_preview(&mut self, v: bool) {
        self.key_preview = v;
    }
    pub fn is_active(&self) -> bool {
        self.active
    }
    pub fn is_modal(&self) -> bool {
        self.modal
    }
    pub fn border_style(&self) -> FormBorderStyle {
        self.border_style
    }
    pub fn set_border_style(&mut self, b: FormBorderStyle) {
        self.border_style = b;
        self.ctl.mark_dirty(crate::controls::Dirty::CONTENT);
    }
    pub fn form_style(&self) -> FormStyle {
        self.form_style
    }
    pub fn set_form_style(&mut self, s: FormStyle) {
        self.form_style = s;
        self.ctl.mark_dirty(crate::controls::Dirty::CONTENT);
    }
    pub fn icon(&self) -> Option<&crate::graphics::Image> {
        self.icon.as_ref()
    }
    /// `Icon`: the window's icon (`None`: the program's).
    pub fn set_icon(&mut self, img: Option<crate::graphics::Image>) {
        self.icon = img;
        self.ctl.mark_dirty(crate::controls::Dirty::CONTENT);
    }
    pub fn window_menu(&self) -> Option<ComponentId> {
        self.window_menu
    }
    pub fn set_window_menu(&mut self, m: Option<ComponentId>) {
        self.window_menu = m;
    }
    pub fn window_state(&self) -> WindowState {
        self.window_state
    }
    pub fn set_window_state(&mut self, w: WindowState) {
        if w == WindowState::Normal {
            self.restored_bounds = None;
        } else if self.window_state == WindowState::Normal {
            self.restored_bounds = Some(self.ctl.bounds());
        }
        self.window_state = w;
        self.ctl.mark_dirty(crate::controls::Dirty::CONTENT);
    }
    /// `RestoredLeft/Top/Width/Height`: the bounds the form has when its
    /// window state is normal.  While it is maximized or minimized these
    /// are the bounds it had before (or that the widgetset reported); in
    /// the normal state they are simply the bounds.
    pub fn restored_bounds(&self) -> Rect {
        match self.restored_bounds {
            Some(r) if self.window_state != WindowState::Normal => r,
            _ => self.ctl.bounds(),
        }
    }
    pub fn position(&self) -> Position {
        self.position
    }
    pub fn set_position(&mut self, p: Position) {
        self.position = p;
    }
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    /// `Menu`: the main menu shown by this form.
    pub fn menu(&self) -> Option<ComponentId> {
        self.menu
    }
    pub fn set_menu(&mut self, m: Option<ComponentId>) {
        self.menu = m;
        self.ctl
            .mark_dirty(crate::controls::Dirty::CONTENT | crate::controls::Dirty::PAINT);
    }
    /// Whether the main menu bar is shown.  Hidden, the form keeps its menu
    /// (shortcuts of its items still run); the widgetsets attach or draw no bar.
    pub fn menu_bar_visible(&self) -> bool {
        self.menu_bar_visible
    }
    pub fn set_menu_bar_visible(&mut self, v: bool) {
        if self.menu_bar_visible != v {
            self.menu_bar_visible = v;
            self.ctl
                .mark_dirty(crate::controls::Dirty::CONTENT | crate::controls::Dirty::PAINT);
        }
    }
    /// The menu a widgetset puts on screen: the form's menu while the bar is visible.
    pub fn shown_menu(&self) -> Option<ComponentId> {
        self.menu.filter(|_| self.menu_bar_visible)
    }
    /// The height the bar takes above the client area: `bar` with a shown menu, else 0.
    pub fn menu_bar_height(&self, bar: i32) -> i32 {
        if self.shown_menu().is_some() { bar } else { 0 }
    }
    /// `ClientWidth` – forms have no border inset in CCL, so this equals the
    /// width; kept for `.rfm` compatibility.
    pub fn client_width(&self) -> i32 {
        self.ctl.width()
    }
    pub fn client_height(&self) -> i32 {
        self.ctl.height()
    }
    crate::property! {
        /// `BorderIcons`: the title bar buttons.
        border_icons, set_border_icons: BorderIcons => Dirty::CONTENT;
        /// `ShowInTaskBar`: whether the form has a task bar button.
        show_in_task_bar, set_show_in_task_bar: ShowInTaskBar => Dirty::CONTENT;
        /// `AlphaBlend`: the form is see-through by `AlphaBlendValue`.
        alpha_blend, set_alpha_blend: bool => Dirty::CONTENT;
        /// `AlphaBlendValue`: 0 (invisible) to 255 (opaque).
        alpha_blend_value, set_alpha_blend_value: i32 => Dirty::CONTENT;
        /// `TransparentColor`: pixels of `TransparentColorValue` are holes.
        transparent_color, set_transparent_color: bool => Dirty::CONTENT;
        transparent_color_value, set_transparent_color_value: Color => Dirty::CONTENT;
        /// `PopupMode`: which window the form stays above.
        popup_mode, set_popup_mode: PopupMode => Dirty::CONTENT;
        /// `PopupParent`: the form it stays above (`pmExplicit`).
        popup_parent, set_popup_parent: Option<ComponentId> => Dirty::CONTENT;
        /// `DefaultMonitor`: the monitor a centered form opens on.
        default_monitor, set_default_monitor: DefaultMonitor;
        /// `ScreenSnap`: moving the form near a screen edge snaps it there.
        screen_snap, set_screen_snap: bool;
        /// `SnapBuffer`: how near, in pixels.
        snap_buffer, set_snap_buffer: i32;
        /// `AllowDropFiles`: files dragged from the desktop can be dropped
        /// (`OnDropFiles`).
        allow_drop_files, set_allow_drop_files: bool => Dirty::CONTENT;
        /// `EnterAsTab` (JVCL): Enter moves to the next control.
        enter_as_tab, set_enter_as_tab: bool;
        /// `AutoScroll`: stored for `.lfm`/`.dfm` compatibility; a form
        /// scrolls its controls in a `ScrollBox` aligned `alClient`.
        auto_scroll, set_auto_scroll: bool;
    }

    pub fn backdrop(&self) -> Backdrop {
        self.backdrop
    }
    /// `Backdrop`: the material behind the form (Windows 11 22H2 and
    /// later; Mica also on 21H2).  The form's background and the controls
    /// whose color comes from it (`ParentColor`) let it show through;
    /// edits, lists and controls with a color of their own stay solid.
    /// Elsewhere, and in high contrast mode, the form stays solid.
    pub fn set_backdrop(&mut self, v: Backdrop) {
        self.set_chrome(|f| f.backdrop = v);
    }
    pub fn title_bar_theme(&self) -> TitleBarTheme {
        self.title_bar_theme
    }
    /// `TitleBarTheme`: a light or dark title bar, or the desktop's
    /// setting (`tbSystem`, followed live).
    pub fn set_title_bar_theme(&mut self, v: TitleBarTheme) {
        self.set_chrome(|f| f.title_bar_theme = v);
    }
    pub fn corners(&self) -> WindowCorners {
        self.corners
    }
    /// `Corners`: round, slightly round or square corners (Windows 11).
    pub fn set_corners(&mut self, v: WindowCorners) {
        self.set_chrome(|f| f.corners = v);
    }
    pub fn caption_color(&self) -> Color {
        self.caption_color
    }
    /// `CaptionColor`: the title bar's color (`clDefault`: the system's;
    /// `clAccent`: the desktop's accent, followed when it changes).  The
    /// caption text becomes black or white, whichever reads better.
    /// Windows 11.
    pub fn set_caption_color(&mut self, v: Color) {
        self.set_chrome(|f| f.caption_color = v);
    }
    pub fn border_color(&self) -> Color {
        self.border_color
    }
    /// `BorderColor`: the window border's color (`clDefault`: the
    /// system's, `clNone`: no border, `clAccent`).  Windows 11.
    pub fn set_border_color(&mut self, v: Color) {
        self.set_chrome(|f| f.border_color = v);
    }
    /// Whether any modern chrome property differs from its default.
    pub fn has_custom_chrome(&self) -> bool {
        self.backdrop != Backdrop::None
            || self.title_bar_theme != TitleBarTheme::Default
            || self.corners != WindowCorners::Default
            || self.caption_color != Color::DEFAULT
            || self.border_color != Color::DEFAULT
    }
    fn set_chrome(&mut self, f: impl FnOnce(&mut FormBase)) {
        f(self);
        if self.has_custom_chrome() {
            // The native side is linked and hooked in only by programs
            // that use it.
            #[cfg(windows)]
            crate::widgetsets::win32::chrome::install();
        }
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
    }
}

crate::published! {
    impl FormBase {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        ClientWidth: Int { get(s) s.client_width(); set(s, v) s.ctl.set_width(v); }
        ClientHeight: Int { get(s) s.client_height(); set(s, v) s.ctl.set_height(v); }
        BorderStyle: Ident { get(s) s.border_style; set(s, v) s.set_border_style(v); }
        FormStyle: Ident { get(s) s.form_style; set(s, v) s.set_form_style(v); }
        WindowMenu: Ref { get(s) s.window_menu; set(s, v) s.set_window_menu(v); }
        Icon: Picture { get(s) s.icon.clone(); set(s, v) s.set_icon(v); }
        WindowState: Ident { get(s) s.window_state; set(s, v) s.set_window_state(v); }
        Position: Ident (position, set_position);
        KeyPreview: Bool (key_preview, set_key_preview);
        Menu: Ref { get(s) s.menu; set(s, v) s.set_menu(v); }
        ActiveControl: Ref (active_control);
        OnCreate: Event (on_create);
        OnDestroy: Event (on_destroy);
        OnShow: Event (on_show);
        OnHide: Event (on_hide);
        OnActivate: Event (on_activate);
        OnDeactivate: Event (on_deactivate);
        OnCloseQuery: Event (on_close_query);
        OnClose: Event (on_close);
        BorderIcons: Set (border_icons, set_border_icons);
        ShowInTaskBar: Ident (show_in_task_bar, set_show_in_task_bar);
        AlphaBlend: Bool (alpha_blend, set_alpha_blend);
        AlphaBlendValue: Int (alpha_blend_value, set_alpha_blend_value);
        TransparentColor: Bool (transparent_color, set_transparent_color);
        TransparentColorValue: Color (transparent_color_value, set_transparent_color_value);
        PopupMode: Ident (popup_mode, set_popup_mode);
        PopupParent: Ref (popup_parent, set_popup_parent);
        DefaultMonitor: Ident (default_monitor, set_default_monitor);
        ScreenSnap: Bool (screen_snap, set_screen_snap);
        SnapBuffer: Int (snap_buffer, set_snap_buffer);
        AllowDropFiles: Bool (allow_drop_files, set_allow_drop_files);
        EnterAsTab: Bool (enter_as_tab, set_enter_as_tab);
        AutoScroll: Bool (auto_scroll, set_auto_scroll);
        Backdrop: Ident (backdrop, set_backdrop);
        TitleBarTheme: Ident (title_bar_theme, set_title_bar_theme);
        Corners: Ident (corners, set_corners);
        CaptionColor: Color (caption_color, set_caption_color);
        BorderColor: Color (border_color, set_border_color);
        Uses: Strings { get(s) s.uses.clone(); set(s, v) s.uses = v; }
        OnShortCut: Event (on_short_cut);
        OnDropFiles: Event (on_drop_files);
        OnWindowStateChange: Event (on_window_state_change);
        OnPaint: Event (on_paint);
    }
}

/// Accessors generated by [`crate::impl_component!`] with `form = ...`.
pub trait FormAccess {
    fn form(&self) -> &FormBase;
    fn form_mut(&mut self) -> &mut FormBase;
}

/// `TCustomForm`'s virtual methods.
pub trait FormControl: Control + FormAccess {
    /// Form-specific messages, called from `Control::wnd_proc`.
    fn form_wnd_proc(&mut self, app: &mut App, msg: &mut Message) {
        match msg {
            Message::Activate => self.activate(app),
            Message::Deactivate => self.deactivate(app),
            Message::CloseQuery(a) => self.close_query(app, a),
            Message::Close(a) => self.do_close(app, a),
            _ => {}
        }
    }
    fn activate(&mut self, app: &mut App) {
        self.form_mut().active = true;
        fire_form(
            app,
            self.as_component_mut(),
            |f| &mut f.on_activate,
            &mut (),
        );
    }
    fn deactivate(&mut self, app: &mut App) {
        self.form_mut().active = false;
        fire_form(
            app,
            self.as_component_mut(),
            |f| &mut f.on_deactivate,
            &mut (),
        );
    }
    /// `CloseQuery`: fires `OnCloseQuery`; `args.can_close` decides.
    fn close_query(&mut self, app: &mut App, args: &mut CloseQueryArgs) {
        fire_form(
            app,
            self.as_component_mut(),
            |f| &mut f.on_close_query,
            args,
        );
    }
    /// `DoClose`: fires `OnClose`; `args.action` decides what happens.
    fn do_close(&mut self, app: &mut App, args: &mut CloseArgs) {
        fire_form(app, self.as_component_mut(), |f| &mut f.on_close, args);
    }
    /// `DoShow` – fires `OnShow` (and `OnCreate` the first time).
    fn do_show(&mut self, app: &mut App) {
        if !self.form().shown_once {
            self.form_mut().shown_once = true;
        }
        fire_form(app, self.as_component_mut(), |f| &mut f.on_show, &mut ());
    }
    fn do_hide(&mut self, app: &mut App) {
        fire_form(app, self.as_component_mut(), |f| &mut f.on_hide, &mut ());
    }
    /// `DoCreate` – fired by the application right after construction.
    fn do_create(&mut self, app: &mut App) {
        fire_form(app, self.as_component_mut(), |f| &mut f.on_create, &mut ());
    }
    fn do_destroy(&mut self, app: &mut App) {
        fire_form(app, self.as_component_mut(), |f| &mut f.on_destroy, &mut ());
    }
    /// `OnShortCut`: a key before the controls see it.
    fn short_cut(&mut self, app: &mut App, args: &mut ShortCutArgs) {
        fire_form(app, self.as_component_mut(), |f| &mut f.on_short_cut, args);
    }
    /// `OnDropFiles`: files dropped from the desktop.
    fn drop_files(&mut self, app: &mut App, args: &mut DropFilesArgs) {
        fire_form(app, self.as_component_mut(), |f| &mut f.on_drop_files, args);
    }
    /// `OnMenuBarContext`.
    fn menu_bar_context(&mut self, app: &mut App, args: &mut MenuBarContextArgs) {
        fire_form(
            app,
            self.as_component_mut(),
            |f| &mut f.on_menu_bar_context,
            args,
        );
    }
    /// `OnWindowStateChange`.
    fn window_state_change(&mut self, app: &mut App) {
        fire_form(
            app,
            self.as_component_mut(),
            |f| &mut f.on_window_state_change,
            &mut (),
        );
    }
}

/// Fires one of [`FormBase`]'s events with `sender` as the sender (the
/// shared body of [`FormControl`]'s default hooks).
#[inline(never)]
pub fn fire_form<A: 'static>(
    app: &mut App,
    sender: &mut dyn Component,
    field: fn(&mut FormBase) -> &mut Event<A>,
    args: &mut A,
) {
    let Some(f) = sender.as_form_mut() else {
        return;
    };
    let taken = std::mem::take(field(f.form_mut()));
    // As `fire!`: a handler that panics stays assigned.
    let panic = taken
        .is_assigned()
        .then(|| taken.fire_caught(app, sender, args))
        .flatten();
    if let Some(f) = sender.as_form_mut() {
        field(f.form_mut()).restore(taken);
    }
    if let Some(p) = panic {
        std::panic::resume_unwind(p);
    }
}

/// `Form.Show`, `Close`... on a form's handle (`app` does the work).
impl<T: FormControl> crate::component::Handle<T> {
    /// `Show`.
    pub fn show(self, app: &mut App) {
        app.show_form(self.id());
    }
    /// `Hide`.
    pub fn hide(self, app: &mut App) {
        app.hide_form(self.id());
    }
    /// `ShowModal`.
    pub fn show_modal(self, app: &mut App) -> ModalResult {
        app.show_modal(self.id())
    }
    /// `Close`: whether it closed.
    pub fn close(self, app: &mut App) -> bool {
        app.close_form(self.id())
    }
    /// `Release`: freed once the current message is handled.
    pub fn release(self, app: &mut App) {
        app.release(self.id());
    }
}

impl dyn FormControl {
    pub fn id(&self) -> ComponentId {
        self.base().id()
    }
    pub fn caption(&self) -> &str {
        self.form().caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.form_mut().set_caption(s);
    }
    pub fn modal_result(&self) -> ModalResult {
        self.form().modal_result()
    }
    pub fn set_modal_result(&mut self, r: ModalResult) {
        self.form_mut().set_modal_result(r);
    }
    pub fn active_control(&self) -> Option<ComponentId> {
        self.form().active_control()
    }
}

/// `Form`: a plain form.  Embed it in your own struct to add fields.
#[derive(Default, Debug)]
pub struct Form {
    pub form: FormBase,
}

crate::impl_component!(Form, class = "Form", form = form);

impl Component for Form {}

impl Control for Form {
    fn paint_with_app(
        &self,
        app: &App,
        c: &mut dyn crate::graphics::Canvas,
        info: &crate::controls::PaintInfo,
    ) {
        self.paint(c, info);
        if self.form.on_paint.is_assigned() {
            let mut args = PaintArgs::new(info);
            self.form.on_paint.fire(app, self, c, &mut args);
        }
        if self.form.ctl.base.is_designing() {
            crate::forms::paint_designing(app, self.form.ctl.base.id(), c, info);
        }
    }
}

impl FormControl for Form {}

/// Paints what a designed form shows over itself (grid, selection).
pub type DesignPainter =
    fn(&App, ComponentId, &mut dyn crate::graphics::Canvas, &crate::controls::PaintInfo);

static DESIGN_PAINTER: std::sync::OnceLock<DesignPainter> = std::sync::OnceLock::new();

/// Installs the form designer's painter (Final Forge does, when it first
/// designs a form); applications never design, so never need one.
pub fn set_design_painter(f: DesignPainter) {
    let _ = DESIGN_PAINTER.set(f);
}

/// The designer's paint of the designed form or frame `root`.
pub(crate) fn paint_designing(
    app: &App,
    root: ComponentId,
    c: &mut dyn crate::graphics::Canvas,
    info: &crate::controls::PaintInfo,
) {
    if let Some(f) = DESIGN_PAINTER.get() {
        f(app, root, c, info);
    }
}

/// `DataModule`: a container for non-visual components (datasets, data
/// sources, connections, timers) that forms share; never shown.  Load it
/// from its `.rfm` with `ccl::rfm::load` before the forms that use it:
/// they name its components `DataModule1.Source`.
#[derive(Debug, Default)]
pub struct DataModule {
    pub base: crate::component::ComponentBase,
    /// Where the module's window was in the designer (design information
    /// only, as in Lazarus).
    pub(crate) design_bounds: Rect,
    /// `Uses`: the other data modules this one refers to.
    pub uses: Vec<String>,
    /// `OnCreate`: the module and its components are loaded.
    pub on_create: crate::event::Event<()>,
    pub on_destroy: crate::event::Event<()>,
}

crate::impl_component!(DataModule, class = "DataModule", base = base);

impl DataModule {
    /// Where the module was in the designer (design information only).
    pub fn set_design_bounds(&mut self, left: i32, top: i32, width: i32, height: i32) {
        self.design_bounds = Rect::bounds(left, top, width, height);
    }
}

impl Component for DataModule {
    fn loaded(&mut self, app: &mut App) {
        crate::fire!(self.on_create, app, self, &mut ());
    }
    fn before_destruction(&mut self, app: &mut App) {
        crate::fire!(self.on_destroy, app, self, &mut ());
    }
}

crate::published! {
    impl DataModule {
        @base base;
        Left: Int { get(s) s.design_bounds.left; set(s, v) s.set_design_bounds(v, s.design_bounds.top, s.design_bounds.width(), s.design_bounds.height()); }
        Top: Int { get(s) s.design_bounds.top; set(s, v) s.set_design_bounds(s.design_bounds.left, v, s.design_bounds.width(), s.design_bounds.height()); }
        Width: Int { get(s) s.design_bounds.width(); set(s, v) s.set_design_bounds(s.design_bounds.left, s.design_bounds.top, v, s.design_bounds.height()); }
        Height: Int { get(s) s.design_bounds.height(); set(s, v) s.set_design_bounds(s.design_bounds.left, s.design_bounds.top, s.design_bounds.width(), v); }
        Uses: Strings { get(s) s.uses.clone(); set(s, v) s.uses = v; }
        OnCreate: Event (on_create);
        OnDestroy: Event (on_destroy);
    }
}

crate::published! {
    impl Form {
        @base form;
    }
}

// ---------------------------------------------------------------------------
// ScrollBox
// ---------------------------------------------------------------------------

/// `ScrollBox`: a container that scrolls its children.  As in Lazarus
/// (`TScrollingWinControl.CalculateAutoRanges` / `ComputeScrollbars`), the
/// range is the extent of the visible children, a bar shows when the range
/// exceeds the viewport, and the page is the viewport.
#[derive(Debug)]
pub struct ScrollBox {
    pub ctl: ControlBase,
    pub(crate) auto_scroll: bool,
    /// Pixels per line (arrow buttons, wheel).
    pub increment: i32,
    /// Thickness of a scroll bar (17 on Windows).
    pub(crate) scroll_bar_size: i32,
    h_pos: i32,
    v_pos: i32,
    range: Size,
    /// `Some(grab)` while the thumb of the drawn bar is dragged.
    drag: Option<(bool, i32)>,
    /// `HorzScrollBar` / `VertScrollBar`.
    pub horz_scroll_bar: ControlScrollBar,
    pub vert_scroll_bar: ControlScrollBar,
}

/// `TControlScrollBar`: one scroll bar of a scroll box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlScrollBar {
    /// `Increment`: pixels per line (arrow buttons, wheel).
    pub increment: i32,
    /// `Range`: the scrolled extent when `AutoScroll` is off (0: none).
    pub range: i32,
    /// `Visible`: whether the bar may show.
    pub visible: bool,
    /// `Tracking`: the content follows the thumb while it is dragged.
    pub tracking: bool,
    /// `Margin`: extra room past the last control (`AutoScroll`).
    pub margin: i32,
}

impl Default for ControlScrollBar {
    fn default() -> Self {
        ControlScrollBar {
            increment: 8,
            range: 0,
            visible: true,
            tracking: true,
            margin: 0,
        }
    }
}

crate::published! {
    impl ControlScrollBar {
        Increment: Int (increment);
        Range: Int (range);
        Visible: Bool (visible);
        Tracking: Bool (tracking);
        Margin: Int (margin);
    }
}

impl Default for ScrollBox {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(150, 150);
        ctl.border_style = BorderStyle::Single;
        ScrollBox {
            ctl,
            auto_scroll: true,
            increment: 8,
            scroll_bar_size: 17,
            h_pos: 0,
            v_pos: 0,
            range: Size::default(),
            drag: None,
            horz_scroll_bar: ControlScrollBar::default(),
            vert_scroll_bar: ControlScrollBar::default(),
        }
    }
}

impl ScrollBox {
    crate::property! {
        /// `AutoScroll`: show scroll bars when the children extend past
        /// the viewport.
        auto_scroll, set_auto_scroll: bool => Dirty::CONTENT | Dirty::LAYOUT | Dirty::PAINT;
        /// `HorzScrollBar.Increment` / `VertScrollBar.Increment`: pixels
        /// per line (arrow buttons, wheel).
        increment, set_increment: i32;
        /// The thickness of a drawn scroll bar (17 on Windows).
        scroll_bar_size, set_scroll_bar_size: i32 => Dirty::LAYOUT | Dirty::PAINT;
    }
    fn border(&self) -> i32 {
        i32::from(self.ctl.border_style() == BorderStyle::Single)
    }
    /// Which bars are needed, accounting for the room each one takes.
    pub fn bars(&self) -> (bool, bool) {
        let (hv, vv) = (self.horz_scroll_bar.visible, self.vert_scroll_bar.visible);
        if !self.auto_scroll && self.horz_scroll_bar.range <= 0 && self.vert_scroll_bar.range <= 0 {
            return (false, false);
        }
        let w = self.ctl.width() - 2 * self.border();
        let h = self.ctl.height() - 2 * self.border();
        let mut need_h = hv && self.range.cx > w;
        let mut need_v = vv && self.range.cy > h;
        if need_v && !need_h {
            need_h = hv && self.range.cx > w - self.scroll_bar_size;
        }
        if need_h && !need_v {
            need_v = vv && self.range.cy > h - self.scroll_bar_size;
        }
        (need_h, need_v)
    }
    /// The line step of one bar.
    fn line(&self, horizontal: bool) -> i32 {
        let b = if horizontal {
            &self.horz_scroll_bar
        } else {
            &self.vert_scroll_bar
        };
        if b.increment != 8 {
            b.increment.max(1)
        } else {
            self.increment.max(1)
        }
    }
    /// The visible part of the scrolled area.
    pub fn viewport(&self) -> Size {
        let (h, v) = self.bars();
        let b = self.border();
        Size::new(
            (self.ctl.width() - 2 * b - if v { self.scroll_bar_size } else { 0 }).max(0),
            (self.ctl.height() - 2 * b - if h { self.scroll_bar_size } else { 0 }).max(0),
        )
    }
    pub fn range(&self) -> Size {
        self.range
    }
    pub fn position(&self) -> Point {
        Point::new(self.h_pos, self.v_pos)
    }
    fn max_pos(&self) -> Point {
        let vp = self.viewport();
        Point::new(
            (self.range.cx - vp.cx).max(0),
            (self.range.cy - vp.cy).max(0),
        )
    }
    /// Recomputes the range from the children.
    pub fn update_range(&mut self, app: &mut App) {
        let mut r = Size::default();
        for ch in self.ctl.children() {
            let Some(c) = app.control(*ch) else { continue };
            if !c.ctl().visible() || matches!(c.ctl().align(), Align::Client) {
                continue;
            }
            let b = c.ctl().bounds();
            let bs = c.ctl().border_spacing();
            r.cx = r.cx.max(b.right + bs.total_right());
            r.cy = r.cy.max(b.bottom + bs.total_bottom());
        }
        if self.auto_scroll {
            r.cx += self.horz_scroll_bar.margin.max(0);
            r.cy += self.vert_scroll_bar.margin.max(0);
        } else {
            // `Range` sets the extent by hand.
            r = Size::new(
                self.horz_scroll_bar.range.max(0),
                self.vert_scroll_bar.range.max(0),
            );
        }
        if r != self.range {
            self.range = r;
            self.ctl
                .mark_dirty(Dirty::CONTENT | Dirty::PAINT | Dirty::LAYOUT);
        }
        let p = self.position();
        self.scroll_to(app, p.x, p.y);
    }
    /// Scrolls so that `(x, y)` of the scrolled area is at the top left.
    pub fn scroll_to(&mut self, app: &mut App, x: i32, y: i32) {
        let m = self.max_pos();
        let (mut x, mut y) = (x.clamp(0, m.x), y.clamp(0, m.y));
        // A cell screen scrolls by whole cells (the way of the move: a line of 8 px still moves a cell).
        if let Some(c) = app
            .metrics()
            .character_cell()
            .filter(|_| app.metrics().whole_cells())
        {
            let whole = |v: i32, now: i32, cell: i32, max: i32| {
                let cells = if v > now {
                    (v + cell - 1) / cell
                } else {
                    v / cell
                };
                (cells * cell).min(max)
            };
            (x, y) = (
                whole(x, self.h_pos, c.cx, m.x),
                whole(y, self.v_pos, c.cy, m.y),
            );
        }
        if (x, y) == (self.h_pos, self.v_pos) {
            return;
        }
        self.h_pos = x;
        self.v_pos = y;
        self.ctl.mark_dirty(Dirty::CONTENT | Dirty::PAINT);
        for ch in self.ctl.children().to_vec() {
            if let Some(c) = app.control_mut(ch) {
                c.ctl_mut().mark_dirty(Dirty::BOUNDS);
            }
        }
    }
    /// Scrolls the least amount that makes `r` (scrolled-area
    /// coordinates) visible.
    pub fn scroll_in_view(&mut self, app: &mut App, r: Rect) {
        let vp = self.viewport();
        let mut p = self.position();
        if r.right > p.x + vp.cx {
            p.x = r.right - vp.cx;
        }
        if r.left < p.x {
            p.x = r.left;
        }
        if r.bottom > p.y + vp.cy {
            p.y = r.bottom - vp.cy;
        }
        if r.top < p.y {
            p.y = r.top;
        }
        self.scroll_to(app, p.x, p.y);
    }
    /// Track and thumb of a drawn bar (control coordinates).
    pub(crate) fn bar_rects(&self, horizontal: bool) -> Option<(Rect, Rect)> {
        let (h, v) = self.bars();
        let b = self.border();
        let vp = self.viewport();
        let s = self.scroll_bar_size;
        let (track, range, pos, page) = if horizontal {
            if !h {
                return None;
            }
            (
                Rect::bounds(b, b + vp.cy, vp.cx, s),
                self.range.cx,
                self.h_pos,
                vp.cx,
            )
        } else {
            if !v {
                return None;
            }
            (
                Rect::bounds(b + vp.cx, b, s, vp.cy),
                self.range.cy,
                self.v_pos,
                vp.cy,
            )
        };
        let len = if horizontal {
            track.width()
        } else {
            track.height()
        };
        // In i64: a scrolled area may be up to `MAX_COORD` tall.
        let scale =
            |v: i32, m: i32, d: i32| (i64::from(v) * i64::from(m) / i64::from(d.max(1))) as i32;
        let th = scale(len, page, range).clamp(s.min(len), len);
        let off = scale(len - th, pos, range - page);
        let thumb = if horizontal {
            Rect::bounds(track.left + off, track.top, th, s)
        } else {
            Rect::bounds(track.left, track.top + off, s, th)
        };
        Some((track, thumb))
    }
}

/// `AutoScrollInView`: the scroll boxes around `id` (just focused) scroll
/// so that it shows, with a little room around it.
pub(crate) fn scroll_in_view_of_scroll_boxes(app: &mut App, id: ComponentId) {
    let Some(c) = app.control(id) else { return };
    // `r` in the client coordinates of `parent` (its scrolled area).
    let mut r = c.ctl().bounds().inflate(0, 8);
    let mut parent = c.ctl().parent();
    while let Some(p) = parent {
        if app.get::<ScrollBox>(p).is_some() {
            app.with_taken_as::<ScrollBox, _>(p, |app, sb| sb.scroll_in_view(app, r));
        }
        let Some(pc) = app.control(p) else { return };
        let (b, o) = (pc.ctl().bounds(), pc.client_origin());
        r = r.offset(b.left + o.x, b.top + o.y);
        parent = pc.ctl().parent();
        if app.form(p).is_some() {
            return;
        }
    }
}

crate::impl_component!(ScrollBox, class = "ScrollBox", control = ctl);

impl Component for ScrollBox {
    fn loaded(&mut self, app: &mut App) {
        self.update_range(app);
    }
    fn wants_idle(&self) -> bool {
        true
    }
    /// Children move and resize at any time; keep the range current.
    fn idle(&mut self, app: &mut App) {
        self.update_range(app);
    }
}

impl Control for ScrollBox {
    fn native_kind(&self) -> crate::controls::NativeKind {
        crate::controls::NativeKind::ScrollBox
    }
    fn client_insets(&self) -> Rect {
        let b = self.border();
        let (h, v) = self.bars();
        Rect::new(
            b,
            b,
            b + if v { self.scroll_bar_size } else { 0 },
            b + if h { self.scroll_bar_size } else { 0 },
        )
    }
    fn client_origin(&self) -> Point {
        let b = self.border();
        Point::new(b - self.h_pos, b - self.v_pos)
    }
    fn scroll_bars(
        &self,
    ) -> (
        Option<crate::controls::ScrollBarInfo>,
        Option<crate::controls::ScrollBarInfo>,
    ) {
        let (h, v) = self.bars();
        let vp = self.viewport();
        (
            h.then_some(crate::controls::ScrollBarInfo {
                range: self.range.cx,
                page: vp.cx,
                position: self.h_pos,
            }),
            v.then_some(crate::controls::ScrollBarInfo {
                range: self.range.cy,
                page: vp.cy,
                position: self.v_pos,
            }),
        )
    }
    fn scroll(&mut self, app: &mut App, args: ScrollArgs) {
        let vp = self.viewport();
        let (cur, page, max) = if args.horizontal {
            (self.h_pos, vp.cx, self.max_pos().x)
        } else {
            (self.v_pos, vp.cy, self.max_pos().y)
        };
        let line = self.line(args.horizontal);
        if matches!(args.code, ScrollCode::Track(_))
            && !(if args.horizontal {
                self.horz_scroll_bar.tracking
            } else {
                self.vert_scroll_bar.tracking
            })
            && self.drag.is_some()
        {
            return;
        }
        let new = match args.code {
            ScrollCode::LineUp => cur - line,
            ScrollCode::LineDown => cur + line,
            ScrollCode::PageUp => cur - page,
            ScrollCode::PageDown => cur + page,
            ScrollCode::Track(p) => p,
            ScrollCode::Top => 0,
            ScrollCode::Bottom => max,
        };
        if args.horizontal {
            let y = self.v_pos;
            self.scroll_to(app, new, y);
        } else {
            let x = self.h_pos;
            self.scroll_to(app, x, new);
        }
    }
    fn resize(&mut self, app: &mut App) {
        self.update_range(app);
        if !self.ctl.base.is_loading() {
            crate::fire!(self.ctl.on_resize, app, self, &mut ());
        }
    }
    fn child_list_changed(&mut self, app: &mut App, _child: ComponentId, _inserted: bool) {
        self.update_range(app);
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if args.handled {
            return;
        }
        let lines = (args.delta.abs() * 3 / 120).max(1);
        // A scroll box whose bars are hidden (a touch page) still scrolls by the wheel or a drag when its content is larger.
        let (mut h, mut v) = self.bars();
        if self.auto_scroll && !h && !v {
            let vp = self.viewport();
            v = self.range.cy > vp.cy;
            h = self.range.cx > vp.cx;
        }
        let horizontal = !v || args.shift.contains(ShiftKey::Shift);
        let step = self.line(horizontal) * lines * if args.delta > 0 { -1 } else { 1 };
        if v && !args.shift.contains(ShiftKey::Shift) {
            let (x, y) = (self.h_pos, self.v_pos + step);
            self.scroll_to(app, x, y);
            args.handled = true;
        } else if h {
            let (x, y) = (self.h_pos + step, self.v_pos);
            self.scroll_to(app, x, y);
            args.handled = true;
        }
    }
    // The drawn bars (character widgetsets; Win32 shows native ones).
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        // Mouse coordinates are client relative; the bars are outside.
        let o = self.client_origin();
        let p = Point::new(args.x + o.x, args.y + o.y);
        for horizontal in [false, true] {
            if let Some((track, thumb)) = self.bar_rects(horizontal) {
                if !track.contains(p) {
                    continue;
                }
                if thumb.contains(p) {
                    self.drag = Some((
                        horizontal,
                        if horizontal {
                            p.x - thumb.left
                        } else {
                            p.y - thumb.top
                        },
                    ));
                } else {
                    let before = if horizontal {
                        p.x < thumb.left
                    } else {
                        p.y < thumb.top
                    };
                    self.scroll(
                        app,
                        ScrollArgs {
                            horizontal,
                            code: if before {
                                ScrollCode::PageUp
                            } else {
                                ScrollCode::PageDown
                            },
                        },
                    );
                }
                return;
            }
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let Some((horizontal, grab)) = self.drag else {
            return;
        };
        let o = self.client_origin();
        let p = Point::new(args.x + o.x, args.y + o.y);
        if let Some((track, thumb)) = self.bar_rects(horizontal) {
            let (len, th, start, at) = if horizontal {
                (track.width(), thumb.width(), track.left, p.x)
            } else {
                (track.height(), thumb.height(), track.top, p.y)
            };
            let span = (len - th).max(1);
            let off = (at - grab - start).clamp(0, span);
            let max = if horizontal {
                self.max_pos().x
            } else {
                self.max_pos().y
            };
            let pos = (i64::from(off) * i64::from(max) / i64::from(span)) as i32;
            self.scroll(
                app,
                ScrollArgs {
                    horizontal,
                    code: ScrollCode::Track(pos),
                },
            );
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        self.drag = None;
    }
    /// The horizontal wheel scrolls sideways.
    fn mouse_wheel_horz(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel_horz, app, self, args);
        if args.handled || !self.bars().0 {
            return;
        }
        let step = self.line(true)
            * (args.delta.abs() / 120).max(1)
            * 3
            * if args.delta > 0 { 1 } else { -1 };
        let (x, y) = (self.h_pos + step, self.v_pos);
        self.scroll_to(app, x, y);
        args.handled = true;
    }
    /// A drag near an edge of the viewport scrolls towards it.
    fn drag_auto_scroll(&mut self, app: &mut App, pos: Point) -> bool {
        const EDGE: i32 = 16;
        let vp = self.viewport();
        // `pos` is in scrolled-area coordinates; the viewport shows
        // `position()..position() + vp`.
        let (x, y) = (pos.x - self.h_pos, pos.y - self.v_pos);
        let (h, v) = self.bars();
        let dx = if !h {
            0
        } else if x < EDGE {
            -self.line(true)
        } else if x >= vp.cx - EDGE {
            self.line(true)
        } else {
            0
        };
        let dy = if !v {
            0
        } else if y < EDGE {
            -self.line(false)
        } else if y >= vp.cy - EDGE {
            self.line(false)
        } else {
            0
        };
        let before = self.position();
        let (nx, ny) = (self.h_pos + dx, self.v_pos + dy);
        self.scroll_to(app, nx, ny);
        self.position() != before
    }
    fn paint(&self, c: &mut dyn crate::graphics::Canvas, info: &crate::controls::PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        // Native widgetsets show the border and bars as non-client parts.
        if c.character_cell().is_none() {
            return;
        }
        if self.border() > 0 {
            c.frame_rect(r, Color::System(SystemColor::BtnShadow));
        }
        for horizontal in [false, true] {
            if let Some((track, thumb)) = self.bar_rects(horizontal) {
                c.fill_rect(track, Color::BTN_FACE);
                c.fill_rect(thumb, Color::GRAY);
            }
        }
    }
}

crate::published! {
    impl ScrollBox {
        @base ctl;
        AutoScroll: Bool (auto_scroll, set_auto_scroll);
        BorderStyle: Ident { get(s) s.ctl.border_style(); set(s, v) s.ctl.set_border_style(v); }
        HorzScrollBar: Object (horz_scroll_bar);
        VertScrollBar: Object (vert_scroll_bar);

    }
}
