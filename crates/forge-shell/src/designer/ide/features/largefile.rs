//! Large File Mode: a big file opens degraded instead of freezing the IDE behind a question.
//!
//! A file over the threshold (5 MB; `largefile.threshold_mb`) opens without the "open it anyway?"
//! dialog, in a tab with the costly features off: syntax highlighting, the minimap, folding,
//! word wrap, sticky scroll, bracket colors, inlay hints and the language server (the file is
//! never sent to it).  The status bar says "Large file" for that tab; clicking it, or the command
//! **Large File Mode: Enable Features for This File**, turns everything on for the tab.  Past the
//! ceiling (512 MB; `largefile.ceiling_mb`) a file is still refused.  Turn the mode off with
//! `largefile.enabled=false` (Tools > Options > Large Files): the old question at 32 MB returns.
//!
//! The file is still read on the UI thread (the text is decoded and laid out in one piece), so the
//! IDE does not respond while a very large file loads; what the mode removes is the per-edit and
//! per-scroll work that made such a tab unusable afterwards.

use std::path::Path;
use std::sync::Mutex;

use super::*;
use ccl::extra::codeedit::CodeLanguage;
use ccl::stdctrls::CheckBox;

pub const ENABLE: &str = "LargeFile.EnableFeatures";
pub const SET_ENABLED: &str = "largefile.enabled";
pub const SET_THRESHOLD: &str = "largefile.threshold_mb";
pub const SET_CEILING: &str = "largefile.ceiling_mb";
pub const DEFAULT_THRESHOLD_MB: u64 = 5;
pub const DEFAULT_CEILING_MB: u64 = 512;
const STATUS: &str = "largefile";
const MB: u64 = 1 << 20;

/// The paths opened in Large File Mode (the language server sync asks before it sends a file).
static LARGE: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn key(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if cfg!(windows) { s.to_lowercase() } else { s }
}

fn large_list() -> std::sync::MutexGuard<'static, Vec<String>> {
    LARGE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether `path` is open in Large File Mode.
pub fn is_large(path: &Path) -> bool {
    let k = key(path);
    large_list().contains(&k)
}

/// Records (or forgets) that `path` opens in Large File Mode.
pub fn mark(path: &Path, large: bool) {
    let k = key(path);
    let mut l = large_list();
    l.retain(|p| *p != k);
    if large {
        l.push(k);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Normal,
    /// Opens with the costly features off.
    Large,
    /// Not opened in a tab at all.
    TooBig,
}

/// The size limits (bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub enabled: bool,
    pub threshold: u64,
    pub ceiling: u64,
}

impl Limits {
    /// Reads the settings (`get` finds a setting's text); bad numbers fall back to the defaults.
    pub fn from_settings<'a>(get: impl Fn(&str) -> Option<&'a str>) -> Self {
        let mb = |k: &str, default: u64| {
            get(k)
                .and_then(|v| v.trim().parse::<u64>().ok())
                .unwrap_or(default)
        };
        let threshold = mb(SET_THRESHOLD, DEFAULT_THRESHOLD_MB).clamp(1, 4096);
        let ceiling = mb(SET_CEILING, DEFAULT_CEILING_MB).clamp(threshold, 4096);
        Limits {
            enabled: get(SET_ENABLED) != Some("false"),
            threshold: threshold * MB,
            ceiling: ceiling * MB,
        }
    }

    pub fn from_ide(ide: &Ide) -> Self {
        Self::from_settings(|k| ide.feature_setting(k))
    }

    pub fn classify(&self, len: u64) -> Class {
        if len > self.ceiling {
            Class::TooBig
        } else if self.enabled && len > self.threshold {
            Class::Large
        } else {
            Class::Normal
        }
    }
}

/// Turns the costly features of one editor off.
fn degrade(app: &mut App, e: Handle<CodeEdit>) {
    let ed = &mut app[e];
    ed.set_language(CodeLanguage::None);
    ed.set_highlighter(None);
    ed.set_show_minimap(false);
    ed.set_show_folding(false);
    ed.set_word_wrap(false);
    ed.set_sticky_scroll(false);
    ed.set_bracket_pair_colors(false);
    ed.set_show_inlay_hints(false);
    ed.set_error_lens(false);
}

#[derive(Default)]
pub struct LargeFileFeature;

impl LargeFileFeature {
    fn show_state(ide: &mut Ide, app: &mut App, path: Option<&Path>) {
        let on = path.is_some_and(is_large);
        ide.set_status_item(app, STATUS, if on { "Large file" } else { "" });
    }

    fn degrade_all(ide: &Ide, app: &mut App) {
        for d in &ide.docs {
            if is_large(&d.path) {
                degrade(app, d.editor);
            }
        }
    }

    fn enable_here(ide: &mut Ide, app: &mut App) {
        let Some(i) = ide.active_doc(app) else {
            ide.set_status(app, "Open a file first.");
            return;
        };
        let path = ide.docs[i].path.clone();
        if !is_large(&path) {
            ide.set_status(app, "This file is not in Large File Mode.");
            return;
        }
        mark(&path, false);
        let e = ide.docs[i].editor;
        app[e].set_language(crate::designer::ide::code::language_for(&path));
        app[e].set_highlighter(crate::lang::custom_highlighter(&path));
        ide.apply_editor_options_to(app, e.id());
        // The editor feature applies its own flags (wrap, sticky, brackets) to every tab.
        ide.feature_event(app, &IdeEvent::SettingsChanged);
        ide.announce_doc(app, i);
        Self::show_state(ide, app, Some(&path));
        ide.set_status(
            app,
            "Large File Mode is off for this tab: highlighting, folding, the minimap and the language server are on.",
        );
    }
}

impl IdeFeature for LargeFileFeature {
    fn id(&self) -> &'static str {
        "largefile"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![CommandSpec::new(
            ENABLE,
            "Large File Mode: Enable Features for This File",
        )]
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: STATUS,
            width: 70,
        }]
    }

    fn status_clicked(&mut self, ide: &mut Ide, app: &mut App, _id: &str) {
        Self::enable_here(ide, app);
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::<LargeFileOptions>::default()]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        if cmd == ENABLE {
            Self::enable_here(ide, app);
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::FileOpened { path, editor } if is_large(path) => {
                degrade(app, *editor);
                let p = path.to_path_buf();
                Self::show_state(ide, app, Some(&p));
            }
            IdeEvent::ActiveFileChanged(p) => Self::show_state(ide, app, *p),
            IdeEvent::SettingsChanged => Self::degrade_all(ide, app),
            IdeEvent::FileClosed(p) if ide.doc_index(p).is_none() => mark(p, false),
            _ => {}
        }
    }
}

#[derive(Default)]
struct LargeFileOptions {
    enabled: Option<Handle<CheckBox>>,
    threshold: Option<Handle<Edit>>,
    ceiling: Option<Handle<Edit>>,
}

impl OptionsPage for LargeFileOptions {
    fn caption(&self) -> &str {
        "Large Files"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        page.group(app, "Large File Mode");
        self.enabled = Some(page.check(
            app,
            "Open big files with highlighting, folding, the minimap and the language server off",
            values.get(SET_ENABLED) != Some("false"),
        ));
        self.threshold = Some(page.edit(
            app,
            "Large from (MB):",
            values.get(SET_THRESHOLD).unwrap_or("5"),
            Width::Fixed(80),
        ));
        self.ceiling = Some(page.edit(
            app,
            "Refuse past (MB):",
            values.get(SET_CEILING).unwrap_or("512"),
            Width::Fixed(80),
        ));
        page.note(
            app,
            "A big file is still read in one piece, so the IDE waits while it loads. Click Large file in the status bar to turn the features on for one tab. Off, files over 32 MB ask before they open.",
        );
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        if let Some(c) = self.enabled {
            values.set(SET_ENABLED, if app[c].checked() { "" } else { "false" });
        }
        for (edit, key, default) in [
            (self.threshold, SET_THRESHOLD, DEFAULT_THRESHOLD_MB),
            (self.ceiling, SET_CEILING, DEFAULT_CEILING_MB),
        ] {
            if let Some(e) = edit {
                let n = app[e].text().trim().parse::<u64>().unwrap_or(default);
                values.set(key, n.to_string());
            }
        }
    }
}
