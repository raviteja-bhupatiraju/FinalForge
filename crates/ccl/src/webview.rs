//! `WebView`: a web page in the form (WinForms' `WebBrowser`/`WebView2`,
//! Delphi's `TEdgeBrowser`).  With the `webview` feature on Windows it is
//! a real WebView2 browser (through wry), placed over the control's
//! rectangle: `navigate`, `load_html`, `execute_script`, and
//! `window.ipc.postMessage(text)` from the page arrives as `OnMessage`.
//! Otherwise (and while designing) it shows its address, and a click
//! opens the page in the system's browser.
//!
//! Navigation keeps a history (`GoBack`, `GoForward`, `CanGoBack`,
//! `CanGoForward`, `LocationURL`) and reports `OnNavigationStarting` (which
//! can cancel), `OnSourceChanged`, `OnNavigationCompleted`,
//! `OnDocumentTitleChanged` and `OnNewWindowRequested`.  Without a browser
//! the same events follow the program's own navigations, so a program
//! behaves the same (and tests run) everywhere.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

use crate::app::App;
use crate::component::Component;
use crate::controls::{Control, ControlBase, Dirty, PaintInfo};
use crate::event::Event;
use crate::graphics::Canvas;
use crate::messages::*;
use crate::types::*;

/// What the page sent (`window.ipc.postMessage(text)`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WebMessageArgs {
    pub message: String,
}

/// `OnNavigationStarting`, `OnNavigationCompleted`,
/// `OnNewWindowRequested`: the address; a starting navigation is stopped
/// by setting `cancel`, a completed one says `is_success`, a new window
/// opens in this view unless a handler sets `handled`.  (One type for the
/// three events keeps programs small.)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WebNavigationArgs {
    pub uri: String,
    pub cancel: bool,
    pub is_success: bool,
    pub handled: bool,
}
pub type NavigationStartingArgs = WebNavigationArgs;
pub type NavigationCompletedArgs = WebNavigationArgs;
pub type NewWindowRequestedArgs = WebNavigationArgs;

/// `OnExecuteScript`: the JSON result of `execute_script_with_result`
/// (`succeeded` is false without a browser).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptResultArgs {
    pub result: String,
    pub succeeded: bool,
}

/// Answers a custom URL scheme (`register_scheme`): the MIME type and the
/// content for a URI, or `None` for "not found".  Runs on the browser's
/// thread.
pub type SchemeHandler = Arc<dyn Fn(&str) -> Option<(String, Vec<u8>)> + Send + Sync>;

/// A script result callback.
type ScriptCallback = Box<dyn FnOnce(&mut App, Option<String>)>;

/// A navigation waiting for the idle cycle (no browser), or a command for
/// the browser.
enum NavStep {
    /// Load `uri` (after `OnNavigationStarting`).
    Load(String),
    /// Move in the history.
    Back,
    Forward,
    Reload,
    Stop,
}

/// Between the browser's navigation callback and the component: which
/// addresses may load without asking `OnNavigationStarting` first.
#[derive(Default)]
#[cfg_attr(not(all(windows, feature = "webview")), allow(dead_code))]
struct NavGate {
    ask: bool,
    allowed: Vec<String>,
}

/// `WebView`.
pub struct WebView {
    pub(crate) ctl: ControlBase,
    url: String,
    html: Vec<String>,
    /// Scripts waiting for the browser to exist (with their result keys).
    pending_scripts: Vec<(String, Option<u64>)>,
    /// The address or page changed since the browser last loaded it.
    reload: bool,
    steps: VecDeque<NavStep>,
    history: Vec<String>,
    history_index: usize,
    /// The browser is moving to this history entry (not a new visit).
    history_target: Option<String>,
    location_url: String,
    document_title: String,
    zoom_factor: f64,
    zoom_dirty: bool,
    print_requested: bool,
    /// `DevToolsEnabled`, `DefaultContextMenusEnabled` (used when the
    /// browser is made).
    pub dev_tools_enabled: bool,
    pub default_context_menus_enabled: bool,
    schemes: Vec<(String, SchemeHandler)>,
    script_callbacks: Vec<(u64, ScriptCallback)>,
    next_script: u64,
    #[cfg_attr(not(all(windows, feature = "webview")), allow(dead_code))]
    gate: Rc<RefCell<NavGate>>,
    /// The browser could not be made (no WebView2 runtime): navigation
    /// runs as without the `webview` feature.
    no_browser: bool,
    pub on_message: Event<WebMessageArgs>,
    pub on_navigation_starting: Event<NavigationStartingArgs>,
    pub on_navigation_completed: Event<NavigationCompletedArgs>,
    pub on_source_changed: Event<()>,
    pub on_document_title_changed: Event<()>,
    pub on_new_window_requested: Event<NewWindowRequestedArgs>,
    pub on_execute_script: Event<ScriptResultArgs>,
}

impl std::fmt::Debug for WebView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebView")
            .field("url", &self.url)
            .field("location_url", &self.location_url)
            .field("history", &self.history)
            .finish()
    }
}

impl Default for WebView {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(300, 200);
        ctl.color = Color::WINDOW;
        WebView {
            ctl,
            url: String::new(),
            html: Vec::new(),
            pending_scripts: Vec::new(),
            reload: true,
            steps: VecDeque::new(),
            history: Vec::new(),
            history_index: 0,
            history_target: None,
            location_url: String::new(),
            document_title: String::new(),
            zoom_factor: 1.0,
            zoom_dirty: false,
            print_requested: false,
            dev_tools_enabled: false,
            default_context_menus_enabled: true,
            schemes: Vec::new(),
            script_callbacks: Vec::new(),
            next_script: 1,
            gate: Rc::new(RefCell::new(NavGate::default())),
            no_browser: false,
            on_message: Event::new(),
            on_navigation_starting: Event::new(),
            on_navigation_completed: Event::new(),
            on_source_changed: Event::new(),
            on_document_title_changed: Event::new(),
            on_new_window_requested: Event::new(),
            on_execute_script: Event::new(),
        }
    }
}

impl WebView {
    /// `URL`: the page asked for (`about:blank` when empty and no `HTML`).
    pub fn url(&self) -> &str {
        &self.url
    }
    /// `Navigate(url)`.
    pub fn navigate(&mut self, url: impl Into<String>) {
        let url = url.into();
        self.url = url.clone();
        self.html.clear();
        self.reload = true;
        self.steps.push_back(NavStep::Load(url));
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    /// `HTML`: a page given as text (shown when `URL` is empty).
    pub fn html(&self) -> String {
        self.html.join("\n")
    }
    /// Shows `html`.
    pub fn load_html(&mut self, html: &str) {
        self.html = html.lines().map(str::to_string).collect();
        self.url.clear();
        self.reload = true;
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    fn set_html_lines(&mut self, lines: Vec<String>) {
        self.html = lines;
        self.reload = true;
    }
    /// Runs JavaScript in the page (when the browser exists).
    pub fn execute_script(&mut self, js: &str) {
        // Without a browser nothing would ever run (or drop) the queue.
        if cfg!(all(windows, feature = "webview")) {
            self.pending_scripts.push((js.to_string(), None));
        }
    }
    /// `ExecuteScript` with its result: `done` gets the result as JSON
    /// (`None` without a browser or on an error), and `OnExecuteScript`
    /// fires.
    pub fn execute_script_with_result(
        &mut self,
        js: &str,
        done: impl FnOnce(&mut App, Option<String>) + 'static,
    ) {
        let key = self.next_script;
        self.next_script += 1;
        self.script_callbacks.push((key, Box::new(done)));
        self.pending_scripts.push((js.to_string(), Some(key)));
    }
    fn script_result(&mut self, app: &mut App, key: u64, result: Option<String>) {
        let mut a = ScriptResultArgs {
            succeeded: result.is_some(),
            result: result.clone().unwrap_or_default(),
        };
        if let Some(i) = self.script_callbacks.iter().position(|(k, _)| *k == key) {
            let (_, cb) = self.script_callbacks.remove(i);
            cb(app, result);
        }
        crate::fire!(self.on_execute_script, app, self, &mut a);
    }
    /// Whether a real browser shows the page (the `webview` feature on
    /// Windows, at run time).
    pub fn is_native(&self) -> bool {
        self.ctl.base.try_id().is_some_and(native::exists)
    }

    // ---- history -------------------------------------------------------------

    /// `LocationURL`: the address shown now.
    pub fn location_url(&self) -> &str {
        &self.location_url
    }
    /// `DocumentTitle`: the page's title.
    pub fn document_title(&self) -> &str {
        &self.document_title
    }
    /// The addresses visited, oldest first, and the current one's index.
    pub fn history(&self) -> (&[String], usize) {
        (&self.history, self.history_index)
    }
    /// `CanGoBack`.
    pub fn can_go_back(&self) -> bool {
        !self.history.is_empty() && self.history_index > 0
    }
    /// `CanGoForward`.
    pub fn can_go_forward(&self) -> bool {
        self.history_index + 1 < self.history.len()
    }
    /// `GoBack`.
    pub fn go_back(&mut self) {
        if self.can_go_back() {
            self.steps.push_back(NavStep::Back);
        }
    }
    /// `GoForward`.
    pub fn go_forward(&mut self) {
        if self.can_go_forward() {
            self.steps.push_back(NavStep::Forward);
        }
    }
    /// `Refresh` (`Reload`).
    pub fn reload_page(&mut self) {
        self.steps.push_back(NavStep::Reload);
    }
    /// `Stop`.
    pub fn stop(&mut self) {
        self.steps.push_back(NavStep::Stop);
    }
    /// `ZoomFactor` (1.0: 100 %).
    pub fn zoom_factor(&self) -> f64 {
        self.zoom_factor
    }
    pub fn set_zoom_factor(&mut self, v: f64) {
        self.zoom_factor = v.clamp(0.25, 5.0);
        self.zoom_dirty = true;
    }
    /// `Print`: the browser's print dialog.
    pub fn print(&mut self) {
        self.print_requested = true;
    }
    /// A custom URL scheme (`name://...`) answered by `handler` (register
    /// before the browser is made, i.e. before the form shows).
    pub fn register_scheme(
        &mut self,
        name: &str,
        handler: impl Fn(&str) -> Option<(String, Vec<u8>)> + Send + Sync + 'static,
    ) {
        self.schemes.push((name.to_string(), Arc::new(handler)));
    }

    /// A visit to `uri`: the history, `LocationURL`, `OnSourceChanged`.
    fn visited(&mut self, app: &mut App, uri: String) {
        if self.history_target.as_deref() == Some(uri.as_str()) {
            self.history_target = None;
        } else if self.history.get(self.history_index).map(String::as_str) != Some(uri.as_str())
            || self.history.is_empty()
        {
            if !self.history.is_empty() {
                self.history.truncate(self.history_index + 1);
            }
            self.history.push(uri.clone());
            self.history_index = self.history.len() - 1;
        }
        if self.location_url != uri {
            self.location_url = uri;
            crate::fire!(self.on_source_changed, app, self, &mut ());
        }
    }
    fn completed(&mut self, app: &mut App, uri: String, is_success: bool) {
        let mut a = WebNavigationArgs {
            uri,
            is_success,
            ..Default::default()
        };
        crate::fire!(self.on_navigation_completed, app, self, &mut a);
    }
    #[cfg_attr(not(all(windows, feature = "webview")), allow(dead_code))]
    fn title_changed(&mut self, app: &mut App, title: String) {
        if self.document_title != title {
            self.document_title = title;
            crate::fire!(self.on_document_title_changed, app, self, &mut ());
        }
    }
    /// `OnNavigationStarting` for `uri`; `true` unless canceled.
    fn starting(&mut self, app: &mut App, uri: &str) -> bool {
        let mut a = WebNavigationArgs {
            uri: uri.to_string(),
            ..Default::default()
        };
        crate::fire!(self.on_navigation_starting, app, self, &mut a);
        !a.cancel
    }
    #[cfg_attr(not(all(windows, feature = "webview")), allow(dead_code))]
    fn new_window(&mut self, app: &mut App, uri: String) {
        let mut a = WebNavigationArgs {
            uri: uri.clone(),
            ..Default::default()
        };
        crate::fire!(self.on_new_window_requested, app, self, &mut a);
        if !a.handled {
            self.navigate(uri);
        }
    }

    /// Runs the navigation steps without a browser: the events follow the
    /// program's navigations.
    fn run_steps_without_browser(&mut self, app: &mut App) {
        while let Some(step) = self.steps.pop_front() {
            match step {
                NavStep::Load(uri) => {
                    if self.starting(app, &uri) {
                        self.visited(app, uri.clone());
                        self.completed(app, uri, true);
                    }
                }
                NavStep::Back | NavStep::Forward => {
                    let back = matches!(step, NavStep::Back);
                    let ok = if back {
                        self.can_go_back()
                    } else {
                        self.can_go_forward()
                    };
                    if !ok {
                        continue;
                    }
                    let i = if back {
                        self.history_index - 1
                    } else {
                        self.history_index + 1
                    };
                    let uri = self.history[i].clone();
                    if self.starting(app, &uri) {
                        self.history_index = i;
                        self.history_target = Some(uri.clone());
                        self.url = uri.clone();
                        self.visited(app, uri.clone());
                        self.completed(app, uri, true);
                    }
                }
                NavStep::Reload => {
                    let uri = self.location_url.clone();
                    if !uri.is_empty() && self.starting(app, &uri) {
                        self.completed(app, uri, true);
                    }
                }
                NavStep::Stop => {}
            }
        }
        // Scripts cannot run: their callbacks hear so.
        for (_, key) in std::mem::take(&mut self.pending_scripts) {
            if let Some(k) = key {
                self.script_result(app, k, None);
            }
        }
        self.print_requested = false;
        self.zoom_dirty = false;
    }

    /// The page in the system's browser. Only web and mail links: the
    /// system handlers would also run a local program given its path.
    pub fn open_externally(&self) {
        let scheme = self
            .url
            .split_once(':')
            .map(|(s, _)| s.to_ascii_lowercase());
        if !matches!(scheme.as_deref(), Some("http" | "https" | "mailto")) {
            return;
        }
        let url = self.url.clone();
        crate::utils::open_url(&url);
    }
    /// The control's rectangle in its form's client area, and the part of
    /// it its parents show (their client areas clip it).
    #[cfg_attr(not(all(windows, feature = "webview")), allow(dead_code))]
    fn rect_in_form(&self, app: &App) -> Option<(crate::component::ComponentId, Rect, Rect)> {
        let form = self.ctl.parent().and_then(|p| app.parent_form(p))?;
        let mut r = self.ctl.bounds();
        let mut clip = r;
        let mut parent = self.ctl.parent();
        while let Some(pid) = parent {
            let pc = app.control(pid)?;
            clip = clip.intersect(&pc.client_rect());
            if pid == form {
                break;
            }
            let o = pc.client_origin();
            let pb = pc.ctl().bounds();
            let (dx, dy) = (pb.left + o.x, pb.top + o.y);
            r = r.offset(dx, dy);
            clip = clip.offset(dx, dy);
            parent = pc.ctl().parent();
        }
        Some((form, r, clip))
    }
}

crate::impl_component!(WebView, class = "WebView", control = ctl);

impl Component for WebView {
    fn wants_idle(&self) -> bool {
        if self.ctl.base.is_designing() {
            return false;
        }
        (cfg!(all(windows, feature = "webview")) && !self.no_browser)
            || !self.steps.is_empty()
            || !self.pending_scripts.is_empty()
    }
    /// Creates, moves and feeds the browser (or, without one, runs the
    /// navigation steps).
    fn idle(&mut self, app: &mut App) {
        native::sync(app, self);
        if !cfg!(all(windows, feature = "webview")) || self.no_browser {
            self.run_steps_without_browser(app);
        }
    }
}

impl Drop for WebView {
    fn drop(&mut self) {
        // The class registry makes unregistered ones to learn the name.
        if let Some(id) = self.ctl.base.try_id() {
            native::forget(id);
        }
    }
}

impl Control for WebView {
    fn accepts_children(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left && !self.is_native() && !self.ctl.base.is_designing() {
            self.open_externally();
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::bounds(0, 0, w, h), info.color);
        if self.is_native() {
            return;
        }
        let cell = c.character_cell().is_some();
        let bar = if cell { 1 } else { 26 };
        c.fill_rect(Rect::bounds(0, 0, w, bar), Color::Rgb(243, 243, 243));
        let shown = if !self.url.is_empty() {
            self.url.clone()
        } else if !self.html.is_empty() {
            "(HTML)".into()
        } else {
            "about:blank".into()
        };
        c.text_rect(
            Rect::new(8, 0, w - 4, bar),
            &shown,
            &info.font,
            Color::WINDOW_TEXT,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        let note = if self.ctl.base.is_designing() {
            "Web page"
        } else {
            "Click to open the page in your browser (the webview feature shows it here)"
        };
        c.text_rect(
            Rect::new(4, bar, w - 4, h),
            note,
            &info.font,
            Color::GRAY_TEXT,
            Alignment::Center,
            TextLayout::Center,
        );
        if !cell {
            c.frame_rect(Rect::bounds(0, 0, w, h), Color::Rgb(200, 200, 200));
        }
    }
}

crate::published! {
    impl WebView {
        @base ctl;
        URL: Str { get(s) s.url.clone(); set(s, v) s.navigate(v); }
        HTML: Strings { get(s) s.html.clone(); set(s, v) s.set_html_lines(v); }
        ZoomFactor: Float { get(s) s.zoom_factor; set(s, v) s.set_zoom_factor(v); }
        DevToolsEnabled: Bool { get(s) s.dev_tools_enabled; set(s, v) s.dev_tools_enabled = v; }
        DefaultContextMenusEnabled: Bool { get(s) s.default_context_menus_enabled; set(s, v) s.default_context_menus_enabled = v; }
        OnMessage: Event (on_message);
        OnNavigationStarting: Event (on_navigation_starting);
        OnNavigationCompleted: Event (on_navigation_completed);
        OnSourceChanged: Event (on_source_changed);
        OnDocumentTitleChanged: Event (on_document_title_changed);
        OnNewWindowRequested: Event (on_new_window_requested);
        OnExecuteScript: Event (on_execute_script);
    }
}

/// Registers the event argument types (for the IDE's handler stubs).
pub(crate) fn register_args(_classes: &mut crate::component::ClassRegistry) {
    use crate::event::register_args_type as args;
    args::<WebNavigationArgs>("ccl::webview::WebNavigationArgs");
    args::<ScriptResultArgs>("ccl::webview::ScriptResultArgs");
}

#[cfg(all(windows, feature = "webview"))]
mod native {
    use std::borrow::Cow;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::num::NonZeroIsize;

    use super::*;
    use crate::component::ComponentId;
    use wry::WebViewBuilderExtWindows;
    use wry::dpi::{LogicalPosition, LogicalSize};
    use wry::raw_window_handle::{
        HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
    };

    struct Parent(isize);

    impl HasWindowHandle for Parent {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let h =
                Win32WindowHandle::new(NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?);
            // SAFETY: the form's window outlives the web view (it is
            // dropped with the control).
            Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(h)) })
        }
    }

    struct Native {
        view: wry::WebView,
        rect: Rect,
        /// The DPI `rect` was mapped at (the form's: PerMonitorV2).
        dpi: u32,
        /// The part shown, relative to `rect` (`None`: all of it).
        clip: Option<Rect>,
        visible: bool,
    }

    /// Clips the browser's window to `clip` (relative to its rectangle,
    /// logical pixels; `None`: no clipping).
    fn set_clip(view: &wry::WebView, clip: Option<Rect>) {
        use crate::widgetsets::win32::ffi::{CreateRectRgn, GetDpiForWindow, SetWindowRgn};
        use wry::WebViewExtWindows;
        let hwnd = view.hwnd().0;
        // SAFETY: the window is the web view's own (alive with `view`); the
        // system owns the region once it is set.
        unsafe {
            let rgn = match clip {
                None => std::ptr::null_mut(),
                Some(c) => {
                    let dpi = GetDpiForWindow(hwnd as _).max(96) as f64;
                    let d = |v: i32| (v as f64 * dpi / 96.0).round() as i32;
                    CreateRectRgn(d(c.left), d(c.top), d(c.right), d(c.bottom))
                }
            };
            SetWindowRgn(hwnd as _, rgn as _, 1);
        }
    }

    thread_local! {
        static VIEWS: RefCell<HashMap<ComponentId, Native>> = RefCell::new(HashMap::new());
    }

    pub fn exists(id: ComponentId) -> bool {
        VIEWS.with(|v| v.borrow().contains_key(&id))
    }

    pub fn forget(id: ComponentId) {
        VIEWS.with(|v| v.borrow_mut().remove(&id));
    }

    fn bounds(r: Rect) -> wry::Rect {
        wry::Rect {
            position: LogicalPosition::new(r.left, r.top).into(),
            size: LogicalSize::new(r.width().max(1) as u32, r.height().max(1) as u32).into(),
        }
    }

    /// Runs `f` on the web view component `id` on the UI thread.
    fn post(
        sender: &crate::app::AppSender,
        id: ComponentId,
        f: impl FnOnce(&mut App, &mut WebView) + Send + 'static,
    ) {
        sender.queue(move |app| {
            app.with_taken_as::<WebView, _>(id, |app, w| f(app, w));
        });
    }

    pub fn sync(app: &mut App, w: &mut WebView) {
        let id = w.ctl.base.id();
        let Some((form, rect, shown)) = w.rect_in_form(app) else {
            return;
        };
        // A native window of its own: it shows only while the control does
        // (every parent visible: not on a hidden page), and only the part
        // its parents show.
        let visible = w.ctl.visible()
            && w.ctl.parent().is_some_and(|p| app.is_showing(p))
            && !shown.is_empty();
        let clip = (shown != rect).then(|| shown.offset(-rect.left, -rect.top));
        w.gate.borrow_mut().ask = w.on_navigation_starting.is_assigned();
        if !exists(id) {
            let Some(hwnd) = app.native_window(form) else {
                return;
            };
            let sender = app.sender();
            let ipc_sender = sender.clone();
            let mut b = wry::WebViewBuilder::new()
                .with_bounds(bounds(rect))
                .with_visible(visible)
                .with_devtools(w.dev_tools_enabled)
                .with_default_context_menus(w.default_context_menus_enabled)
                .with_ipc_handler(move |req: wry::http::Request<String>| {
                    let message = req.body().clone();
                    post(&ipc_sender, id, move |app, w| {
                        let mut a = WebMessageArgs { message };
                        crate::fire!(w.on_message, app, w, &mut a);
                    });
                });
            // Navigation: asks OnNavigationStarting first when it is set
            // (the address loads again once allowed).
            {
                let (gate, s) = (w.gate.clone(), sender.clone());
                b = b.with_navigation_handler(move |uri: String| {
                    let mut g = gate.borrow_mut();
                    if let Some(i) = g.allowed.iter().position(|a| *a == uri) {
                        g.allowed.remove(i);
                        return true;
                    }
                    if !g.ask {
                        return true;
                    }
                    post(&s, id, move |app, w| {
                        if w.starting(app, &uri) {
                            w.gate.borrow_mut().allowed.push(uri.clone());
                            w.url = uri;
                            w.reload = true;
                        }
                    });
                    false
                });
            }
            {
                let s = sender.clone();
                b = b.with_on_page_load_handler(move |ev, uri| {
                    let started = matches!(ev, wry::PageLoadEvent::Started);
                    post(&s, id, move |app, w| {
                        if started {
                            w.visited(app, uri);
                        } else {
                            w.completed(app, uri, true);
                        }
                    });
                });
            }
            {
                let s = sender.clone();
                b = b.with_document_title_changed_handler(move |title| {
                    post(&s, id, move |app, w| w.title_changed(app, title))
                });
            }
            {
                let s = sender.clone();
                b = b.with_new_window_req_handler(move |uri, _features| {
                    post(&s, id, move |app, w| w.new_window(app, uri));
                    wry::NewWindowResponse::Deny
                });
            }
            for (name, handler) in &w.schemes {
                let handler = handler.clone();
                b = b.with_custom_protocol(name.clone(), move |_, req| {
                    let uri = req.uri().to_string();
                    match handler(&uri) {
                        Some((mime, body)) => wry::http::Response::builder()
                            .header("Content-Type", mime)
                            .body(Cow::Owned(body))
                            .unwrap_or_else(|_| wry::http::Response::new(Cow::Borrowed(&[][..]))),
                        None => wry::http::Response::builder()
                            .status(404)
                            .body(Cow::Borrowed(&[][..]))
                            .unwrap_or_else(|_| wry::http::Response::new(Cow::Borrowed(&[][..]))),
                    }
                });
            }
            if !w.url.is_empty() {
                w.gate.borrow_mut().allowed.push(w.url.clone());
            }
            b = if !w.url.is_empty() {
                b.with_url(&w.url)
            } else if !w.html.is_empty() {
                b.with_html(w.html.join("\n"))
            } else {
                b.with_url("about:blank")
            };
            match b.build_as_child(&Parent(hwnd as isize)) {
                Ok(view) => {
                    VIEWS.with(|v| {
                        v.borrow_mut().insert(
                            id,
                            Native {
                                view,
                                rect,
                                clip: None,
                                visible,
                                dpi: 0,
                            },
                        )
                    });
                    w.reload = false;
                    w.zoom_dirty = w.zoom_factor != 1.0;
                    w.ctl.invalidate();
                }
                Err(e) => {
                    eprintln!("WebView: {e}");
                    w.no_browser = true;
                    return;
                }
            }
        }
        let sender = app.sender();
        VIEWS.with(|v| {
            let mut v = v.borrow_mut();
            let Some(n) = v.get_mut(&id) else { return };
            // The form moved to a monitor with another DPI: the same logical
            // rectangle is another device one.
            let dpi = {
                use wry::WebViewExtWindows;
                // SAFETY: the web view's own window, alive with `view`.
                unsafe { crate::widgetsets::win32::ffi::GetDpiForWindow(n.view.hwnd().0 as _) }
            };
            let rescaled = n.dpi != 0 && n.dpi != dpi;
            n.dpi = dpi;
            if n.rect != rect || rescaled {
                let _ = n.view.set_bounds(bounds(rect));
                n.rect = rect;
            }
            if visible && (n.clip != clip || rescaled) {
                set_clip(&n.view, clip);
                n.clip = clip;
            }
            if n.visible != visible {
                let _ = n.view.set_visible(visible);
                n.visible = visible;
            }
            if w.reload {
                w.reload = false;
                if !w.url.is_empty() {
                    let _ = n.view.load_url(&w.url);
                } else {
                    let _ = n.view.load_html(&w.html.join("\n"));
                }
            }
            while let Some(step) = w.steps.pop_front() {
                let _ = match step {
                    // `reload` loads the newest address (above).
                    NavStep::Load(_) => continue,
                    NavStep::Back | NavStep::Forward => {
                        let back = matches!(step, NavStep::Back);
                        let ok = if back {
                            w.can_go_back()
                        } else {
                            w.can_go_forward()
                        };
                        if !ok {
                            continue;
                        }
                        w.history_index = if back {
                            w.history_index - 1
                        } else {
                            w.history_index + 1
                        };
                        w.history_target = w.history.get(w.history_index).cloned();
                        if let Some(t) = &w.history_target {
                            w.gate.borrow_mut().allowed.push(t.clone());
                        }
                        n.view.evaluate_script(if back {
                            "history.back()"
                        } else {
                            "history.forward()"
                        })
                    }
                    NavStep::Reload => n.view.reload(),
                    NavStep::Stop => n.view.evaluate_script("window.stop()"),
                };
            }
            if w.zoom_dirty {
                w.zoom_dirty = false;
                let _ = n.view.zoom(w.zoom_factor);
            }
            if w.print_requested {
                w.print_requested = false;
                let _ = n.view.print();
            }
            for (js, key) in w.pending_scripts.drain(..) {
                match key {
                    None => {
                        let _ = n.view.evaluate_script(&js);
                    }
                    Some(k) => {
                        let s = sender.clone();
                        let r = n.view.evaluate_script_with_callback(&js, move |result| {
                            post(&s, id, move |app, w| w.script_result(app, k, Some(result)));
                        });
                        if r.is_err() {
                            post(&sender, id, move |app, w| w.script_result(app, k, None));
                        }
                    }
                }
            }
        });
    }
}

#[cfg(not(all(windows, feature = "webview")))]
mod native {
    use super::*;
    use crate::component::ComponentId;

    pub fn exists(_id: ComponentId) -> bool {
        false
    }
    pub fn forget(_id: ComponentId) {}
    pub fn sync(_app: &mut App, _w: &mut WebView) {}
}
