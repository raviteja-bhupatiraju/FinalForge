//! `Toast`: a native OS notification (WinRT `ToastNotification`, the
//! freedesktop notification service), with buttons and `OnActivated`.
//!
//! - **Windows**: a real toast through WinRT, called by hand-declared COM
//!   vtables (no WinRT crate). An unpackaged program needs an
//!   AppUserModelID: `AppID` (empty: `CCL.<program name>`) is registered
//!   under `HKCU\Software\Classes\AppUserModelId` with the program's
//!   title as its display name when `RegisterAppID` is on. Button clicks and
//!   dismissals arrive while the program runs (no COM activator: a toast
//!   clicked after the program ended does not start it).
//! - **Linux**: `org.freedesktop.Notifications` over D-Bus, through GIO
//!   loaded when first used (`libgio-2.0.so.0`). Buttons and dismissals
//!   arrive when a GLib main loop runs (the GTK widgetset).
//! - Anything else, or when the native path fails: a balloon of a tray icon
//!   the toast makes for the purpose (`OnActivated` with button -1 on a click).
//! - The headless and text widgetsets show nothing; the toasts are recorded
//!   ([`recorded`]) and tests drive the events with
//!   [`Toast::simulate_activation`] / [`Toast::simulate_dismissal`].
//!
//! `DesktopAlert` (feature `notifications`) stays the in-app, styled option.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use crate::app::{App, AppSender};
use crate::component::{ClassRegistry, Component, ComponentBase, ComponentId};
use crate::event::Event;

#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(windows)]
mod win32;

crate::ccl_enum! {
    /// How long a toast stays on screen (`Duration`).
    #[derive(Default)]
    pub enum ToastDuration {
        /// The system's default (about 7 s on Windows).
        #[default]
        Short => "tdShort",
        /// About 25 s.
        Long => "tdLong",
    }
}

crate::ccl_enum! {
    /// Why a toast went away (`ToastDismissedArgs.reason`).
    #[derive(Default)]
    pub enum ToastDismissReason {
        /// The user closed it.
        #[default]
        UserCanceled => "drUserCanceled",
        /// The program hid it (`hide`).
        ApplicationHidden => "drApplicationHidden",
        /// It timed out.
        TimedOut => "drTimedOut",
    }
}

crate::ccl_enum! {
    /// How the last `show` was delivered (`Toast::delivered_by`).
    #[derive(Default)]
    pub enum ToastBackend {
        /// Not shown yet.
        #[default]
        None => "tbNone",
        /// The OS notification service (WinRT toast, freedesktop).
        Native => "tbNative",
        /// A tray icon balloon (the fallback).
        Balloon => "tbBalloon",
        /// Recorded only (headless and text widgetsets, `set_recording`).
        Recorded => "tbRecorded",
    }
}

/// `OnActivated`: the user clicked the toast (`button` -1) or one of its
/// `Buttons` (its index; `caption` is its text).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToastActivatedArgs {
    pub button: i32,
    pub caption: String,
}

/// `OnDismissed`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToastDismissedArgs {
    pub reason: ToastDismissReason,
}

/// `OnFailed`: the native toast could not be shown (the balloon fallback
/// was tried after it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToastFailedArgs {
    pub message: String,
}

/// What a recorded `show` contained (see [`recorded`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShownToast {
    pub component: Option<ComponentId>,
    pub app_id: String,
    pub title: String,
    pub text: String,
    pub image: String,
    pub buttons: Vec<String>,
    pub silent: bool,
    pub duration: ToastDuration,
}

/// An event from the OS, delivered on the UI thread.
#[derive(Clone, Debug)]
pub(crate) enum ToastEvent {
    Activated(i32),
    Dismissed(ToastDismissReason),
    #[cfg_attr(not(windows), allow(dead_code))]
    Failed(String),
}

thread_local! {
    static RECORDED: RefCell<Vec<ShownToast>> = const { RefCell::new(Vec::new()) };
    static FORCE_RECORDING: Cell<bool> = const { Cell::new(false) };
}

/// The toasts shown on this thread without an OS call (headless and text
/// widgetsets, or [`set_recording`]), oldest first.
pub fn recorded() -> Vec<ShownToast> {
    RECORDED.with(|r| r.borrow().clone())
}

/// Forgets the [`recorded`] toasts.
pub fn clear_recorded() {
    RECORDED.with(|r| r.borrow_mut().clear());
}

/// Records toasts instead of showing them, on any widgetset (a program's
/// own tests).
pub fn set_recording(on: bool) {
    FORCE_RECORDING.with(|f| f.set(on));
}

/// Queues `ev` for toast `id` (shown as `serial`) on the UI thread: what
/// the platform callbacks call, from any thread.
pub(crate) fn post(sender: &AppSender, id: ComponentId, serial: u64, ev: ToastEvent) {
    sender.queue(move |app| {
        app.with_taken_as::<Toast, _>(id, |app, t| t.deliver(app, serial, ev));
    });
}

/// A native toast on screen (released when dropped).
pub(crate) enum Native {
    #[cfg(windows)]
    Win(win32::Shown),
    #[cfg(all(unix, not(target_os = "macos")))]
    Linux(u32),
    /// The balloon fallback's tray icon, removed at the deadline.
    Balloon(ComponentId, Instant),
    Recorded,
}

/// `Toast`: a native OS notification. Set `Title`, `Text` and `Buttons`,
/// then call [`Toast::show`].
pub struct Toast {
    pub(crate) base: ComponentBase,
    pub(crate) title: String,
    pub(crate) text: String,
    /// `Image`: a picture file shown beside the text.
    pub(crate) image: String,
    pub(crate) buttons: Vec<String>,
    pub(crate) app_id: String,
    pub(crate) silent: bool,
    pub(crate) duration: ToastDuration,
    pub(crate) register_app_id: bool,
    serial: u64,
    native: Option<Native>,
    delivered_by: ToastBackend,
    pub on_activated: Event<ToastActivatedArgs>,
    pub on_dismissed: Event<ToastDismissedArgs>,
    pub on_failed: Event<ToastFailedArgs>,
}

impl std::fmt::Debug for Toast {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Toast({:?}, shown={})",
            self.title,
            self.native.is_some()
        )
    }
}

impl Default for Toast {
    fn default() -> Self {
        Toast {
            base: ComponentBase::default(),
            title: String::new(),
            text: String::new(),
            image: String::new(),
            buttons: Vec::new(),
            app_id: String::new(),
            silent: false,
            duration: ToastDuration::Short,
            register_app_id: true,
            serial: 0,
            native: None,
            delivered_by: ToastBackend::None,
            on_activated: Event::new(),
            on_dismissed: Event::new(),
            on_failed: Event::new(),
        }
    }
}

crate::impl_component!(Toast, class = "Toast", base = base);

impl Toast {
    crate::property! {
        /// `Title`: the first, bold line.
        title, set_title: String;
        /// `Text`: the message.
        text, set_text: String;
        /// `Image`: a picture file (PNG, JPEG) shown with the toast.
        image, set_image: String;
        /// `AppID`: the AppUserModelID on Windows, the application name on
        /// Linux (empty: `CCL.<program>` / the program's title).
        app_id, set_app_id: String;
        /// `Silent`: no sound.
        silent, set_silent: bool;
        /// `Duration`: short or long.
        duration, set_duration: ToastDuration;
        /// `RegisterAppID`: register `AppID` for the current user on
        /// Windows (needed by unpackaged programs to show toasts).
        register_app_id, set_register_app_id: bool;
    }
    /// `Buttons`: the action buttons, left to right.
    pub fn buttons(&self) -> &[String] {
        &self.buttons
    }
    pub fn set_buttons(&mut self, v: Vec<String>) {
        self.buttons = v;
    }
    /// How the last `show` was delivered.
    pub fn delivered_by(&self) -> ToastBackend {
        self.delivered_by
    }
    /// Whether a toast of this component is on screen (as far as known).
    pub fn is_shown(&self) -> bool {
        self.native.is_some()
    }

    /// The AppUserModelID / application name used for `AppID`.
    pub fn effective_app_id(&self, app: &App) -> String {
        if !self.app_id.is_empty() {
            return self.app_id.clone();
        }
        #[cfg(windows)]
        {
            let _ = app;
            let name: String = crate::extra::appstorage::application_name()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_')
                .collect();
            format!("CCL.{}", if name.is_empty() { "App".into() } else { name })
        }
        #[cfg(not(windows))]
        {
            if app.title.is_empty() {
                crate::extra::appstorage::application_name()
            } else {
                app.title.clone()
            }
        }
    }

    fn snapshot(&self, app: &App) -> ShownToast {
        ShownToast {
            component: Some(self.base.id()),
            app_id: self.effective_app_id(app),
            title: self.title.clone(),
            text: self.text.clone(),
            image: self.image.clone(),
            buttons: self.buttons.clone(),
            silent: self.silent,
            duration: self.duration,
        }
    }

    /// `Show`: shows the toast (a shown one is replaced). Returns `false`
    /// when nothing could show it (`OnFailed` has fired).
    pub fn show(&mut self, app: &mut App) -> bool {
        self.hide_quietly(app);
        self.serial += 1;
        let shown = self.snapshot(app);
        let ws = app.ws_ref().map_or("nogui", |w| w.name());
        if FORCE_RECORDING.with(|f| f.get()) || !matches!(ws, "win32" | "gtk") {
            RECORDED.with(|r| r.borrow_mut().push(shown));
            self.native = Some(Native::Recorded);
            self.delivered_by = ToastBackend::Recorded;
            return true;
        }
        let sender = app.sender();
        let (id, serial) = (self.base.id(), self.serial);
        #[allow(unused_mut, unused_assignments)]
        let mut error = String::from("no notification service on this platform");
        #[cfg(windows)]
        match win32::show(
            &shown,
            &app.title,
            self.register_app_id,
            sender.clone(),
            id,
            serial,
        ) {
            Ok(s) => {
                self.native = Some(Native::Win(s));
                self.delivered_by = ToastBackend::Native;
                return true;
            }
            Err(e) => error = e,
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        match linux::show(&shown, sender.clone(), id, serial) {
            Ok(n) => {
                self.native = Some(Native::Linux(n));
                self.delivered_by = ToastBackend::Native;
                return true;
            }
            Err(e) => error = e,
        }
        let _ = sender;
        crate::fire!(
            self.on_failed,
            app,
            self,
            &mut ToastFailedArgs { message: error }
        );
        self.show_balloon(app)
    }

    /// The fallback: a balloon from a tray icon made for it.
    fn show_balloon(&mut self, app: &mut App) -> bool {
        let tray = app.create::<crate::trayicon::TrayIcon>(None);
        let (me, serial) = (self.base.id(), self.serial);
        let ok = app
            .with_taken_as::<crate::trayicon::TrayIcon, _>(tray, |app, t| {
                t.set_hint(if app.title.is_empty() {
                    self.title.clone()
                } else {
                    app.title.clone()
                });
                t.set_balloon_title(self.title.clone());
                t.set_balloon_hint(self.text.clone());
                t.set_balloon_flags(crate::trayicon::BalloonFlags::Info);
                t.set_balloon_timeout(if self.duration == ToastDuration::Long {
                    25_000
                } else {
                    7_000
                });
                t.on_balloon_click.set(move |app, _, _| {
                    let s = app.sender();
                    post(&s, me, serial, ToastEvent::Activated(-1));
                });
                t.set_visible(true);
                t.show_balloon_hint(app);
            })
            .is_some();
        let keep = if self.duration == ToastDuration::Long {
            30
        } else {
            12
        };
        self.native = Some(Native::Balloon(
            tray.id(),
            Instant::now() + Duration::from_secs(keep),
        ));
        self.delivered_by = ToastBackend::Balloon;
        ok
    }

    /// Removes what shows the toast without firing anything.
    fn hide_quietly(&mut self, app: &mut App) {
        match self.native.take() {
            #[cfg(windows)]
            Some(Native::Win(s)) => s.hide(),
            #[cfg(all(unix, not(target_os = "macos")))]
            Some(Native::Linux(n)) => linux::close(n),
            Some(Native::Balloon(tray, _)) => app.destroy(tray),
            _ => {}
        }
    }

    /// `Hide`: takes the toast off the screen (`OnDismissed` with
    /// `drApplicationHidden`).
    pub fn hide(&mut self, app: &mut App) {
        if self.native.is_none() {
            return;
        }
        self.hide_quietly(app);
        crate::fire!(
            self.on_dismissed,
            app,
            self,
            &mut ToastDismissedArgs {
                reason: ToastDismissReason::ApplicationHidden
            }
        );
    }

    /// Tests: as if the user clicked the toast (`-1`) or button `button`.
    pub fn simulate_activation(&mut self, app: &mut App, button: i32) {
        let s = self.serial;
        self.deliver(app, s, ToastEvent::Activated(button));
    }

    /// Tests: as if the toast went away for `reason`.
    pub fn simulate_dismissal(&mut self, app: &mut App, reason: ToastDismissReason) {
        let s = self.serial;
        self.deliver(app, s, ToastEvent::Dismissed(reason));
    }

    /// An event of the toast shown as `serial` (older ones are dropped).
    pub(crate) fn deliver(&mut self, app: &mut App, serial: u64, ev: ToastEvent) {
        if serial != self.serial {
            return;
        }
        match ev {
            ToastEvent::Activated(button) => {
                let caption = usize::try_from(button)
                    .ok()
                    .and_then(|i| self.buttons.get(i))
                    .cloned()
                    .unwrap_or_default();
                self.hide_quietly(app);
                crate::fire!(
                    self.on_activated,
                    app,
                    self,
                    &mut ToastActivatedArgs { button, caption }
                );
            }
            ToastEvent::Dismissed(reason) => {
                if reason == ToastDismissReason::ApplicationHidden {
                    return;
                }
                self.hide_quietly(app);
                crate::fire!(
                    self.on_dismissed,
                    app,
                    self,
                    &mut ToastDismissedArgs { reason }
                );
            }
            ToastEvent::Failed(message) => {
                self.native = None;
                crate::fire!(self.on_failed, app, self, &mut ToastFailedArgs { message });
                self.show_balloon(app);
            }
        }
    }
}

impl Component for Toast {
    fn wants_idle(&self) -> bool {
        matches!(self.native, Some(Native::Balloon(..)))
    }
    fn idle(&mut self, app: &mut App) {
        if let Some(Native::Balloon(_, due)) = &self.native
            && Instant::now() >= *due
        {
            self.hide_quietly(app);
            crate::fire!(
                self.on_dismissed,
                app,
                self,
                &mut ToastDismissedArgs {
                    reason: ToastDismissReason::TimedOut
                }
            );
        }
    }
    fn before_destruction(&mut self, app: &mut App) {
        self.hide_quietly(app);
    }
}

crate::published! {
    impl Toast {
        @base base;
        Title: Str { get(s) s.title.clone(); set(s, v) s.set_title(v); }
        Text: Str { get(s) s.text.clone(); set(s, v) s.set_text(v); }
        Image: Str { get(s) s.image.clone(); set(s, v) s.set_image(v); }
        Buttons: Strings { get(s) s.buttons.clone(); set(s, v) s.set_buttons(v); }
        AppID: Str { get(s) s.app_id.clone(); set(s, v) s.set_app_id(v); }
        RegisterAppID: Bool (register_app_id, set_register_app_id);
        Silent: Bool (silent, set_silent);
        Duration: Ident (duration, set_duration);
        OnActivated: Event (on_activated);
        OnDismissed: Event (on_dismissed);
        OnFailed: Event (on_failed);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<Toast>();
    use crate::event::register_args_type as args;
    args::<ToastActivatedArgs>("ccl::toast::ToastActivatedArgs");
    args::<ToastDismissedArgs>("ccl::toast::ToastDismissedArgs");
    args::<ToastFailedArgs>("ccl::toast::ToastFailedArgs");
}

/// Escapes `s` for XML text and attributes.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// The toast XML of `t` (Windows' `ToastGeneric` template).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn toast_xml(t: &ShownToast) -> String {
    let mut x = String::from("<toast launch=\"ccl:-1\"");
    if t.duration == ToastDuration::Long {
        x.push_str(" duration=\"long\"");
    }
    x.push_str("><visual><binding template=\"ToastGeneric\">");
    x.push_str(&format!("<text>{}</text>", xml_escape(&t.title)));
    if !t.text.is_empty() {
        x.push_str(&format!("<text>{}</text>", xml_escape(&t.text)));
    }
    if !t.image.is_empty() {
        let path = std::fs::canonicalize(&t.image)
            .map(|p| plain_path(&p))
            .unwrap_or_else(|_| t.image.clone())
            .replace('\\', "/");
        // `file://server/share/..` for a UNC path, `file:///C:/..` else.
        let uri = if path.starts_with("//") {
            format!("file:{path}")
        } else {
            format!("file:///{path}")
        };
        x.push_str(&format!(
            "<image placement=\"appLogoOverride\" src=\"{}\"/>",
            xml_escape(&uri)
        ));
    }
    x.push_str("</binding></visual>");
    if !t.buttons.is_empty() {
        x.push_str("<actions>");
        for (i, b) in t.buttons.iter().enumerate() {
            x.push_str(&format!(
                "<action content=\"{}\" arguments=\"ccl:{i}\" activationType=\"foreground\"/>",
                xml_escape(b)
            ));
        }
        x.push_str("</actions>");
    }
    if t.silent {
        x.push_str("<audio silent=\"true\"/>");
    }
    x.push_str("</toast>");
    x
}

#[cfg_attr(not(windows), allow(unused_imports))]
pub(crate) use crate::utils::plain_path;

/// The button index in an activation argument (`ccl:2` -> 2; else -1).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn parse_argument(arg: &str) -> i32 {
    arg.strip_prefix("ccl:")
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::plain_path;
    use std::path::Path;

    #[test]
    fn plain_path_drops_the_verbatim_prefix() {
        assert_eq!(plain_path(Path::new(r"\\?\C:\a\b.png")), r"C:\a\b.png");
        assert_eq!(
            plain_path(Path::new(r"\\?\UNC\server\share\b.png")),
            r"\\server\share\b.png"
        );
        assert_eq!(plain_path(Path::new("/tmp/b.png")), "/tmp/b.png");
    }
}
