//! `TClipboard` beyond `AsText`: formats (`HasFormat`), HTML, file lists,
//! custom formats, and change notification ([`ClipboardMonitor`],
//! `TJvClipboardMonitor`).
//!
//! Formats are named by MIME type: [`TEXT`], [`HTML`], [`FILES`] (a
//! `text/uri-list` of paths), or any other name for a custom format
//! (`RegisterClipboardFormat`).  Widgetsets without a system clipboard use
//! the application's own, so everything works headless too.

use crate::app::App;
use crate::appevents::AppEventKind;
use crate::component::ClassRegistry;

/// Plain text (`CF_UNICODETEXT`), UTF-8.
pub const TEXT: &str = "text/plain";
/// HTML (`CF_HTML`): the fragment, UTF-8.
pub const HTML: &str = "text/html";
/// A list of files (`CF_HDROP`): one path per line.
pub const FILES: &str = "text/uri-list";

impl App {
    /// `Clipboard.HasFormat`.
    pub fn clipboard_has_format(&mut self, format: &str) -> bool {
        if let Some(b) = self.with_ws(|_, ws| ws.clipboard_has(format)) {
            return b;
        }
        if format == TEXT {
            return !self.clipboard_text().is_empty();
        }
        self.fw.clipboard.iter().any(|(f, _)| f == format)
    }

    /// The formats on the clipboard.
    pub fn clipboard_formats(&mut self) -> Vec<String> {
        if let Some(f) = self.with_ws(|_, ws| ws.clipboard_formats()) {
            return f;
        }
        let mut out: Vec<String> = self.fw.clipboard.iter().map(|(f, _)| f.clone()).collect();
        if !self.clipboard_text().is_empty() && !out.iter().any(|f| f == TEXT) {
            out.insert(0, TEXT.to_string());
        }
        out
    }

    /// The clipboard's data in `format` (`GetAsHandle`), text as UTF-8.
    pub fn clipboard_data(&mut self, format: &str) -> Option<Vec<u8>> {
        if format == TEXT {
            let t = self.clipboard_text();
            return (!t.is_empty()).then(|| t.into_bytes());
        }
        if let Some(d) = self.with_ws(|_, ws| ws.clipboard_get(format)) {
            return Some(d);
        }
        if self.with_ws(|_, ws| ws.clipboard_has(format)).is_some() {
            return None;
        }
        self.fw
            .clipboard
            .iter()
            .find(|(f, _)| f == format)
            .map(|(_, d)| d.clone())
    }

    /// Puts `items` (format, data) on the clipboard, replacing what was
    /// there (`Open`, `SetAsHandle` for each, `Close`).
    pub fn set_clipboard_data(&mut self, items: &[(&str, &[u8])]) {
        let owned: Vec<(String, Vec<u8>)> = items
            .iter()
            .map(|(f, d)| (f.to_string(), d.to_vec()))
            .collect();
        let text = owned
            .iter()
            .find(|(f, _)| f == TEXT)
            .map(|(_, d)| String::from_utf8_lossy(d).into_owned());
        let system = self.with_ws(|_, ws| ws.clipboard_set(&owned));
        if !system {
            self.set_clipboard_text(text.as_deref().unwrap_or(""));
        }
        self.fw.clipboard = if system {
            Vec::new()
        } else {
            owned.into_iter().filter(|(f, _)| f != TEXT).collect()
        };
        self.fw.clipboard_seq += 1;
    }

    /// `Clipboard.Clear`.
    pub fn clear_clipboard(&mut self) {
        self.set_clipboard_data(&[]);
    }

    /// The HTML on the clipboard.
    pub fn clipboard_html(&mut self) -> Option<String> {
        self.clipboard_data(HTML)
            .map(|d| String::from_utf8_lossy(&d).into_owned())
    }

    /// Puts `html` on the clipboard, with `text` as its plain text.
    pub fn set_clipboard_html(&mut self, html: &str, text: &str) {
        self.set_clipboard_data(&[(HTML, html.as_bytes()), (TEXT, text.as_bytes())]);
    }

    /// The files on the clipboard (copied in a file manager).
    pub fn clipboard_files(&mut self) -> Vec<String> {
        self.clipboard_data(FILES)
            .map(|d| {
                String::from_utf8_lossy(&d)
                    .lines()
                    .filter(|l| !l.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Puts a list of files on the clipboard (a file manager pastes them).
    pub fn set_clipboard_files(&mut self, files: &[String]) {
        let list = files.join("\n");
        self.set_clipboard_data(&[(FILES, list.as_bytes())]);
    }

    /// A number that changes with the clipboard's content.
    pub fn clipboard_sequence(&mut self) -> u64 {
        self.with_ws(|_, ws| ws.clipboard_sequence())
            .unwrap_or(self.fw.clipboard_seq)
    }

    /// Fires `OnClipboardChange` (and the monitors') when the clipboard
    /// changed since the last look; from `idle`.
    pub(crate) fn check_clipboard(&mut self) {
        #[cfg(feature = "app-events")]
        let monitors = self
            .fw
            .listeners
            .iter()
            .any(|(l, _)| self.get::<ClipboardMonitor>(*l).is_some());
        #[cfg(not(feature = "app-events"))]
        let monitors = false;
        let wanted = self.events.on_clipboard_change.is_assigned() || monitors;
        if !wanted {
            self.fw.clipboard_seen = None;
            return;
        }
        let seq = self.clipboard_sequence();
        match self.fw.clipboard_seen.replace(seq) {
            Some(old) if old != seq => self.notify_app(AppEventKind::ClipboardChange),
            _ => {}
        }
    }
}

#[cfg(feature = "app-events")]
pub use monitor::ClipboardMonitor;

/// `ClipboardMonitor` (feature `app-events`).
#[cfg(feature = "app-events")]
pub mod monitor {
    use super::*;
    use crate::component::{Component, ComponentBase};
    use crate::event::Event;

    /// `ClipboardMonitor` (`TJvClipboardMonitor`): `OnChange` fires when the
    /// system clipboard's content changes.
    #[derive(Debug)]
    pub struct ClipboardMonitor {
        pub base: ComponentBase,
        pub(crate) enabled: bool,
        pub on_change: Event<()>,
    }

    impl Default for ClipboardMonitor {
        fn default() -> Self {
            ClipboardMonitor {
                base: ComponentBase::default(),
                enabled: true,
                on_change: Event::new(),
            }
        }
    }

    impl ClipboardMonitor {
        crate::property! {
            /// `Enabled`: whether `OnChange` fires.
            enabled, set_enabled: bool;
        }
        pub(crate) fn fire(&mut self, app: &mut App, kind: AppEventKind) {
            if kind == AppEventKind::ClipboardChange && self.enabled {
                crate::fire!(self.on_change, app, self, &mut ());
            }
        }
    }

    crate::impl_component!(ClipboardMonitor, class = "ClipboardMonitor", base = base);

    fn relay_monitor(
        c: &mut dyn Component,
        app: &mut App,
        kind: AppEventKind,
        _args: &mut dyn std::any::Any,
    ) {
        if let Some(m) = c.downcast_mut::<ClipboardMonitor>() {
            m.fire(app, kind);
        }
    }

    impl Component for ClipboardMonitor {
        fn after_construction(&mut self, app: &mut App) {
            app.fw.listeners.push((self.base.id(), relay_monitor));
        }
    }

    crate::published! {
        impl ClipboardMonitor {
            @base base;
            Enabled: Bool (enabled, set_enabled);
            OnChange: Event (on_change);
        }
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    #[cfg(feature = "app-events")]
    classes.register::<ClipboardMonitor>();
    let _ = classes;
}
