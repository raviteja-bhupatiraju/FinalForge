//! What Final Forge remembers between runs: the recently opened projects
//! (File > Reopen), the build configuration and Tools > Options (the
//! editor, the form designer, the key mappings).  A small text file,
//! `%APPDATA%\Final Forge\settings.txt`, one `key=value` per line.

use std::path::{Path, PathBuf};

use super::*;
use crate::designer::{configs, workspace};

/// The last entry of the status bar's configuration box.
pub const EDIT_CONFIGURATIONS: &str = "Configurations...";

/// How many projects File > Reopen lists.
const MAX_RECENT: usize = 10;

/// The window's place between runs (`left,top,width,height,maximized`).
const WINDOW_PLACE: &str = "window.place";

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Settings {
    /// Most recent first.
    pub recent_projects: Vec<PathBuf>,
    /// When each recent project was last opened (seconds since 1970); older entries have none.
    pub recent_opened: Vec<(PathBuf, u64)>,
    /// The workspace files opened lately (`.code-workspace`), most recent first.
    pub recent_workspaces: Vec<PathBuf>,
    /// The build configuration Compile and Run use: its Cargo profile
    /// (`dev`, `release` or a custom one); empty is `dev`.
    pub config: String,
    /// Run > Parameters: the program's command line.
    pub run_parameters: String,
    /// Component > Install Package: the installed packages' folders.
    pub packages: Vec<PathBuf>,
    /// The data package (loaded by default) was uninstalled.
    pub no_data_package: bool,
    /// The code editors' inlay type hints were turned off.
    pub no_inlay_hints: bool,
    /// The borrow-error explainer was turned off (View > Borrow Error Explainer; on by default).
    pub no_borrow_explainer: bool,
    /// The ribbon was turned on (View > Appearance > Ribbon; off by default): the classic menu bar shows otherwise.
    pub ribbon: bool,
    /// The ribbon shows only its tab strip (Ctrl+F1); off by default.
    pub ribbon_collapsed: bool,
    /// The ownership view is on (View > Ownership View; off by default: it analyzes as the caret rests).
    pub ownership_view: bool,
    /// When rust-analyzer starts for a project: `auto` (after a short delay), `manual` (from the
    /// status bar) or `ask`; empty is `auto`.
    pub analyzer_start: String,
    /// The designer's Live Data was turned off.
    pub no_live_data: bool,
    /// The default component packages (`packages::DEFAULT_PACKAGES`:
    /// Python4Rust, Net) that were uninstalled, by name.
    pub off_packages: Vec<String>,
    /// Keys set before there were key profiles (`key.<Command>=<key>`),
    /// `(ToggleInlayHints, Ctrl+.)`; an empty key is none.  Read once,
    /// into the profile "Custom" (`keymap.rs`), and no longer written.
    pub shortcuts: Vec<(String, String)>,
    /// Tools > Options > Editor.
    pub editor: EditorOptions,
    /// Tools > Options > Form Designer: what a new form's designer starts
    /// with.
    pub designer: DesignerOptions,
    /// Tools > Options > Environment: the external editor's command
    /// (empty: `FINAL_FORGE_EDITOR`, else `code`).
    pub external_editor: String,
    /// Projects whose starter `.vscode` folder was declined (VS Code is
    /// not offered one for them again).
    pub vscode_declined: Vec<PathBuf>,
    /// Tools > Options > Languages: each language's toolchain and
    /// language server as set (a language with a page of its own keeps them as `<id>.toolchain` and `<id>.server` feature settings).
    pub languages: Vec<(String, crate::lang::ToolPaths)>,
    /// The features' settings (`feature.<key>=<value>`).
    pub features: super::features::FeatureSettings,
    /// Lines whose key this version does not know (a newer release wrote them); saved back unchanged (TRUST-31).
    pub unknown: Vec<String>,
    /// The Icon Picker's recent icons as read; the picker holds the ones in use.
    pub recent_icons: Vec<String>,
    /// This window's settings when it last read or wrote the file (TRUST-10: what it changed since
    /// is what it writes over another window's).
    pub base: Base,
}

/// See [`Settings::base`], as the file's text; never part of a comparison.
#[derive(Clone, Debug, Default)]
pub struct Base(String);

impl PartialEq for Base {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// The code editors' options.
#[derive(Clone, Debug, PartialEq)]
pub struct EditorOptions {
    pub font_name: String,
    pub font_size: i32,
    pub tab_width: usize,
    pub line_numbers: bool,
    pub current_line: bool,
    pub indent_guides: bool,
    pub folding: bool,
    pub minimap: bool,
    pub dark: bool,
    /// Milliseconds the mouse rests before a hover shows.
    pub hover_delay: u32,
}

/// The editor font preference list: the first installed family is used (a single name works too).
pub const MONO_STACK: &str = "JetBrains Mono, Cascadia Code, Fira Code, Source Code Pro, Consolas, DejaVu Sans Mono, Monospace";

/// The first installed family of the comma separated list `list` (the last one when none is installed).
pub fn resolve_font(app: &App, list: &str) -> String {
    thread_local! {
        static FONTS: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
    }
    let names: Vec<&str> = list
        .split(',')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .collect();
    if names.len() <= 1 {
        return list.trim().to_string();
    }
    FONTS.with(|f| {
        let mut f = f.borrow_mut();
        let installed = f.get_or_insert_with(|| {
            app.screen_fonts()
                .into_iter()
                .map(|n| n.to_ascii_lowercase())
                .collect()
        });
        names
            .iter()
            .find(|n| installed.iter().any(|i| i == &n.to_ascii_lowercase()))
            .or(names.last())
            .map_or_else(String::new, |n| n.to_string())
    })
}

/// The installed families that look like code fonts (the platform has no monospace flag to ask), sorted.
pub fn monospace_families(app: &App) -> Vec<String> {
    const MARKS: [&str; 20] = [
        "mono",
        "code",
        "courier",
        "consol",
        "console",
        "fixed",
        "typewriter",
        "terminal",
        "hack",
        "menlo",
        "iosevka",
        "inconsolata",
        "lucida console",
        "cousine",
        "monaco",
        "input",
        "ubuntu mono",
        "fantasque",
        "anonymous",
        "liberation mono",
    ];
    let mut v: Vec<String> = app
        .screen_fonts()
        .into_iter()
        .filter(|n| {
            let l = n.to_ascii_lowercase();
            MARKS.iter().any(|m| l.contains(m)) && !l.contains("sans mono bold")
        })
        .collect();
    v.sort_by_key(|n| n.to_ascii_lowercase());
    v.dedup_by_key(|n| n.to_ascii_lowercase());
    v
}

impl Default for EditorOptions {
    fn default() -> Self {
        EditorOptions {
            font_name: MONO_STACK.into(),
            font_size: 10,
            tab_width: 4,
            line_numbers: true,
            current_line: true,
            indent_guides: true,
            folding: true,
            minimap: true,
            dark: false,
            hover_delay: 500,
        }
    }
}

/// The form designer's options.
#[derive(Clone, Debug, PartialEq)]
pub struct DesignerOptions {
    pub grid_x: i32,
    pub grid_y: i32,
    pub show_grid: bool,
    /// A larger dot at every 5th or 10th grid dot (0: none).
    pub grid_major: u8,
    pub snap_to_grid: bool,
    pub guides: bool,
    pub anchors: bool,
    /// Snap text baselines to each other.
    pub baselines: bool,
    /// Show the distances to the neighbors and the position or size by
    /// the mouse while dragging.
    pub distances: bool,
    /// The spacing between controls and the padding from a container's
    /// edges the guides offer.
    pub spacing: i32,
    pub padding: i32,
    /// How near an edge must come to snap (pixels).
    pub snap_distance: i32,
    /// The guides' color scheme (`GuideColors::SCHEMES`).
    pub guide_colors: String,
}

impl Default for DesignerOptions {
    fn default() -> Self {
        DesignerOptions {
            grid_x: 8,
            grid_y: 8,
            show_grid: true,
            grid_major: 0,
            snap_to_grid: true,
            guides: true,
            anchors: true,
            baselines: true,
            distances: true,
            spacing: 8,
            padding: 8,
            snap_distance: 6,
            guide_colors: "Standard".into(),
        }
    }
}

impl DesignerOptions {
    /// The designer's guide settings.
    pub fn guide_options(&self) -> crate::designer::guides::GuideOptions {
        crate::designer::guides::GuideOptions {
            snap_distance: self.snap_distance,
            spacing: self.spacing,
            padding: self.padding,
            baselines: self.baselines,
            show_distances: self.distances,
            colors: crate::designer::guides::GuideColors::scheme(&self.guide_colors),
        }
    }
}

/// A feature key as one settings line may hold it: `%`, `=`, CR and LF escaped (TRUST-12).
fn encode_key(k: &str) -> String {
    let mut o = String::with_capacity(k.len());
    for c in k.chars() {
        match c {
            '%' => o.push_str("%25"),
            '=' => o.push_str("%3D"),
            '\r' => o.push_str("%0D"),
            '\n' => o.push_str("%0A"),
            c => o.push(c),
        }
    }
    o
}

/// The inverse of [`encode_key`] (only its four sequences are decoded).
fn decode_key(k: &str) -> String {
    k.replace("%3D", "=")
        .replace("%0D", "\r")
        .replace("%0A", "\n")
        .replace("%25", "%")
}

/// The lines of a settings text by their key (a list has several with the same one).
fn by_key(text: &str) -> std::collections::HashMap<&str, Vec<&str>> {
    let mut map = std::collections::HashMap::<_, Vec<_>>::new();
    for line in text.lines() {
        if let Some((key, _)) = line.split_once('=') {
            map.entry(key).or_default().push(line);
        }
    }
    map
}

fn has(list: &[PathBuf], p: &Path) -> bool {
    list.iter().any(|x| workspace::same_path(x, p))
}

/// The entries of `theirs` less those removed in `ours` since `base`, then those added in `ours`.
fn merge_set(base: &[PathBuf], ours: &[PathBuf], theirs: &[PathBuf]) -> Vec<PathBuf> {
    let kept = theirs.iter().filter(|p| has(ours, p) || !has(base, p));
    let added = ours.iter().filter(|p| !has(base, p) && !has(theirs, p));
    kept.chain(added).cloned().collect()
}

/// The same for a list with the latest entry first: what `ours` put in front since `base` comes first.
fn merge_recent(base: &[PathBuf], ours: &[PathBuf], theirs: &[PathBuf]) -> Vec<PathBuf> {
    let in_base_order = |part: &[PathBuf]| {
        let mut rest = base.iter();
        part.iter()
            .all(|p| rest.any(|x| workspace::same_path(x, p)))
    };
    let fronted = (0..ours.len())
        .find(|n| in_base_order(&ours[*n..]))
        .unwrap_or(ours.len());
    // A full list drops its oldest entry by itself: that one was not removed.
    let removed = |p: &Path| ours.len() < MAX_RECENT && has(base, p) && !has(ours, p);
    let mut out = ours[..fronted].to_vec();
    for p in theirs {
        if !removed(p) && !has(&out, p) {
            out.push(p.clone());
        }
    }
    out.truncate(MAX_RECENT);
    out
}

pub fn flag(v: &str) -> bool {
    v.trim() == "true"
}

impl Settings {
    /// Whether the default component package `name` was uninstalled.
    pub fn package_off(&self, name: &str) -> bool {
        self.off_packages.iter().any(|n| n == name)
    }

    /// Marks the default component package `name` uninstalled, or installed.
    pub fn set_package_off(&mut self, name: &str, off: bool) {
        self.off_packages.retain(|n| n != name);
        if off {
            self.off_packages.push(name.to_string());
        }
    }

    /// The settings in `path`; defaults for a missing or unreadable file.
    pub fn load(path: &Path) -> Settings {
        Self::try_load(path).unwrap_or_default()
    }

    /// The settings in `path`: defaults when the file is missing, an error when it cannot be
    /// read (TRUST-09).  Bytes that are not UTF-8 never fail the read.
    pub fn try_load(path: &Path) -> std::io::Result<Settings> {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
            Err(e) => return Err(e),
        };
        let mut s = Self::parse(&String::from_utf8_lossy(&bytes));
        s.base = Base(s.to_text());
        Ok(s)
    }

    fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        let (e, d) = (EditorOptions::default(), DesignerOptions::default());
        for line in text.lines() {
            let Some((key, v)) = line.split_once('=') else {
                continue;
            };
            let n = || v.trim().parse::<i64>().ok();
            match key {
                "recent" if !v.trim().is_empty() => s.recent_projects.push(PathBuf::from(v.trim())),
                "recent_ws" if !v.trim().is_empty() => {
                    s.recent_workspaces.push(PathBuf::from(v.trim()))
                }
                "recent_at" => {
                    if let Some((secs, path)) = v
                        .trim()
                        .split_once('|')
                        .and_then(|(a, b)| Some((a.parse::<u64>().ok()?, b)))
                    {
                        s.recent_opened.push((PathBuf::from(path), secs));
                    }
                }
                // Written before custom configurations.
                "release" if v.trim() == "true" && s.config.is_empty() => {
                    s.config = "release".into()
                }
                "config" => s.config = v.trim().to_string(),
                "package" if !v.trim().is_empty() => s.packages.push(PathBuf::from(v.trim())),
                "params" => s.run_parameters = v.trim().to_string(),
                // The Icon Picker's recent icons.
                "icons.recent" => {
                    let names = v.split(',').map(str::trim).filter(|n| !n.is_empty());
                    s.recent_icons = names.map(str::to_string).collect()
                }
                "data_package" => s.no_data_package = v.trim() == "off",
                k if v.trim() == "off"
                    && k.strip_suffix("_package").is_some_and(|n| {
                        crate::designer::packages::DEFAULT_PACKAGES.contains(&n)
                    }) =>
                {
                    s.off_packages
                        .push(k.trim_end_matches("_package").to_string());
                }
                "inlay_hints" => s.no_inlay_hints = v.trim() == "off",
                "borrow_explainer" => s.no_borrow_explainer = v.trim() == "off",
                "ownership_view" => s.ownership_view = v.trim() == "on",
                "ribbon" => s.ribbon = v.trim() == "on",
                "ribbon_collapsed" => s.ribbon_collapsed = v.trim() == "on",
                "analyzer_start" => s.analyzer_start = analyzer_start_mode(v).to_string(),
                "live_data" => s.no_live_data = v.trim() == "off",
                "external_editor" => s.external_editor = v.trim().to_string(),
                "vscode.no_starter" if !v.trim().is_empty() => {
                    s.vscode_declined.push(PathBuf::from(v.trim()))
                }
                // Settings files written before Python's page became a feature's: the same values, as feature settings.
                "python.interpreter" => s.features.set("python.toolchain", v.trim()),
                "python.lsp" => s.features.set("python.server", v.trim()),
                "python.uv" => s.features.set("python.uv", v.trim()),
                "python.pixi" => s.features.set("python.pixi", v.trim()),
                "editor.font" if !v.trim().is_empty() => s.editor.font_name = v.trim().to_string(),
                "editor.font_size" => {
                    s.editor.font_size = n().map_or(e.font_size, |n| n.clamp(6, 48) as i32)
                }
                "editor.tab_width" => {
                    s.editor.tab_width = n().map_or(e.tab_width, |n| n.clamp(1, 16) as usize)
                }
                "editor.line_numbers" => s.editor.line_numbers = flag(v),
                "editor.current_line" => s.editor.current_line = flag(v),
                "editor.indent_guides" => s.editor.indent_guides = flag(v),
                "editor.folding" => s.editor.folding = flag(v),
                "editor.minimap" => s.editor.minimap = flag(v),
                "editor.dark" => s.editor.dark = flag(v),
                "editor.hover_delay" => {
                    s.editor.hover_delay = n().map_or(e.hover_delay, |n| n.clamp(0, 5000) as u32)
                }
                "designer.grid_x" => {
                    s.designer.grid_x = n().map_or(d.grid_x, |n| n.clamp(2, 64) as i32)
                }
                "designer.grid_y" => {
                    s.designer.grid_y = n().map_or(d.grid_y, |n| n.clamp(2, 64) as i32)
                }
                "designer.show_grid" => s.designer.show_grid = flag(v),
                "designer.grid_major" => {
                    s.designer.grid_major = n().map_or(d.grid_major, |n| {
                        if n >= 10 {
                            10u8
                        } else if n >= 5 {
                            5
                        } else {
                            0
                        }
                    })
                }
                "designer.snap" => s.designer.snap_to_grid = flag(v),
                "designer.guides" => s.designer.guides = flag(v),
                "designer.anchors" => s.designer.anchors = flag(v),
                "designer.baselines" => s.designer.baselines = flag(v),
                "designer.distances" => s.designer.distances = flag(v),
                "designer.spacing" => {
                    s.designer.spacing = n().map_or(d.spacing, |n| n.clamp(0, 64) as i32)
                }
                "designer.padding" => {
                    s.designer.padding = n().map_or(d.padding, |n| n.clamp(0, 64) as i32)
                }
                "designer.snap_distance" => {
                    s.designer.snap_distance =
                        n().map_or(d.snap_distance, |n| n.clamp(0, 32) as i32)
                }
                "designer.guide_colors" if !v.trim().is_empty() => {
                    s.designer.guide_colors = v.trim().to_string()
                }
                k if k.starts_with("lang.") => {
                    let Some((id, what)) = k["lang.".len()..].split_once('.') else {
                        continue;
                    };
                    let mut paths = s.tool_paths(id);
                    match what {
                        "toolchain" => paths.toolchain = v.trim().to_string(),
                        "server" => paths.server = v.trim().to_string(),
                        _ => continue,
                    }
                    s.set_tool_paths(id, paths);
                }
                k if k.starts_with("key.") => s
                    .shortcuts
                    .push((k["key.".len()..].to_string(), v.trim().to_string())),
                k if k.starts_with("feature.") => s
                    .features
                    .set(&decode_key(&k["feature.".len()..]), v.trim()),
                "version" => {}
                _ => s.unknown.push(line.trim_end().to_string()),
            }
        }
        s.recent_projects.truncate(MAX_RECENT);
        s.recent_workspaces.truncate(MAX_RECENT);
        s
    }

    /// Writes the settings into a file that another window may have written since this one read it
    /// (TRUST-10): what this window changed (added, changed, removed) is laid over the file's current
    /// settings.  The features' settings of the result are this window's from now on.
    pub fn save_merged(&mut self, path: &Path) -> std::io::Result<()> {
        let disk = path.exists().then(|| Self::try_load(path));
        if let Some(Ok(disk)) = disk {
            let merged = self.merged_over(&disk);
            merged.save(path)?;
            self.features = merged.features;
        } else {
            self.save(path)?;
        }
        self.base = Base(self.to_text());
        Ok(())
    }

    /// `disk` with what this window changed since its base.
    fn merged_over(&self, disk: &Settings) -> Settings {
        let (base, ours, theirs) = (&self.base.0, self.to_text(), disk.to_text());
        let (b, o, d) = (by_key(base), by_key(&ours), by_key(&theirs));
        let mut seen = std::collections::HashSet::new();
        let mut text = String::new();
        for (key, _) in theirs
            .lines()
            .chain(ours.lines())
            .filter_map(|l| l.split_once('='))
        {
            if !seen.insert(key) {
                continue;
            }
            let from = if o.get(key) == b.get(key) { &d } else { &o };
            for line in from.get(key).into_iter().flatten() {
                text.push_str(line);
                text.push('\n');
            }
        }
        let mut m = Self::parse(&text);
        // The lists are merged entry by entry.
        let base = Self::parse(base);
        m.recent_projects = merge_recent(
            &base.recent_projects,
            &self.recent_projects,
            &disk.recent_projects,
        );
        m.recent_workspaces = merge_recent(
            &base.recent_workspaces,
            &self.recent_workspaces,
            &disk.recent_workspaces,
        );
        m.recent_opened = m
            .recent_projects
            .iter()
            .filter_map(|p| Some((p.clone(), self.opened_at(p).max(disk.opened_at(p))?)))
            .collect();
        m.packages = merge_set(&base.packages, &self.packages, &disk.packages);
        m.vscode_declined = merge_set(
            &base.vscode_declined,
            &self.vscode_declined,
            &disk.vscode_declined,
        );
        m
    }

    /// The file's text.
    fn to_text(&self) -> String {
        let mut text = format!("config={}\nparams={}\n", self.config, self.run_parameters);
        for p in &self.recent_projects {
            text.push_str(&format!("recent={}\n", p.display()));
        }
        for p in &self.recent_workspaces {
            text.push_str(&format!("recent_ws={}\n", p.display()));
        }
        for (p, secs) in self
            .recent_opened
            .iter()
            .filter(|(p, _)| self.recent_projects.contains(p))
        {
            text.push_str(&format!("recent_at={secs}|{}\n", p.display()));
        }
        for p in &self.packages {
            text.push_str(&format!("package={}\n", p.display()));
        }
        if !self.recent_icons.is_empty() {
            text.push_str(&format!("icons.recent={}\n", self.recent_icons.join(",")));
        }
        if self.no_data_package {
            text.push_str("data_package=off\n");
        }
        if self.no_inlay_hints {
            text.push_str("inlay_hints=off\n");
        }
        if self.no_borrow_explainer {
            text.push_str("borrow_explainer=off\n");
        }
        if self.ownership_view {
            text.push_str("ownership_view=on\n");
        }
        if self.ribbon {
            text.push_str("ribbon=on\n");
        }
        if self.ribbon_collapsed {
            text.push_str("ribbon_collapsed=on\n");
        }
        if analyzer_start_mode(&self.analyzer_start) != "auto" {
            text.push_str(&format!(
                "analyzer_start={}\n",
                analyzer_start_mode(&self.analyzer_start)
            ));
        }
        if self.no_live_data {
            text.push_str("live_data=off\n");
        }
        for name in &self.off_packages {
            text.push_str(&format!("{name}_package=off\n"));
        }
        if !self.external_editor.is_empty() {
            text.push_str(&format!("external_editor={}\n", self.external_editor));
        }
        for p in &self.vscode_declined {
            text.push_str(&format!("vscode.no_starter={}\n", p.display()));
        }
        let (e, d) = (&self.editor, &self.designer);
        for (k, v) in [
            ("editor.font", e.font_name.clone()),
            ("editor.font_size", e.font_size.to_string()),
            ("editor.tab_width", e.tab_width.to_string()),
            ("editor.line_numbers", e.line_numbers.to_string()),
            ("editor.current_line", e.current_line.to_string()),
            ("editor.indent_guides", e.indent_guides.to_string()),
            ("editor.folding", e.folding.to_string()),
            ("editor.minimap", e.minimap.to_string()),
            ("editor.dark", e.dark.to_string()),
            ("editor.hover_delay", e.hover_delay.to_string()),
            ("designer.grid_x", d.grid_x.to_string()),
            ("designer.grid_y", d.grid_y.to_string()),
            ("designer.show_grid", d.show_grid.to_string()),
            ("designer.grid_major", d.grid_major.to_string()),
            ("designer.snap", d.snap_to_grid.to_string()),
            ("designer.guides", d.guides.to_string()),
            ("designer.anchors", d.anchors.to_string()),
            ("designer.baselines", d.baselines.to_string()),
            ("designer.distances", d.distances.to_string()),
            ("designer.spacing", d.spacing.to_string()),
            ("designer.padding", d.padding.to_string()),
            ("designer.snap_distance", d.snap_distance.to_string()),
            ("designer.guide_colors", d.guide_colors.clone()),
        ] {
            text.push_str(&format!("{k}={v}\n"));
        }
        for (id, paths) in &self.languages {
            for (what, v) in [("toolchain", &paths.toolchain), ("server", &paths.server)] {
                if !v.is_empty() {
                    text.push_str(&format!("lang.{id}.{what}={v}\n"));
                }
            }
        }
        for (k, v) in &self.shortcuts {
            text.push_str(&format!("key.{k}={v}\n"));
        }
        for (k, v) in &self.features.0 {
            // One setting per line: a line break in a value would turn its rest into a stray line.
            let v = v.replace(['\r', '\n'], " ");
            text.push_str(&format!("feature.{}={v}\n", encode_key(k)));
        }
        for line in &self.unknown {
            text.push_str(line);
            text.push('\n');
        }
        text
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Written beside the file and renamed over it: a crash while writing must not leave a truncated settings file.
        // One generation survives a bad write: the file as it was at the first save of this run.
        static BACKED_UP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if path.is_file() && !BACKED_UP.swap(true, std::sync::atomic::Ordering::Relaxed) {
            let mut bak = path.as_os_str().to_owned();
            bak.push(".bak");
            let _ = std::fs::copy(path, std::path::PathBuf::from(bak));
        }
        ccl::fsutil::write_atomic(path, self.to_text())
    }

    /// The paths set for language `id`.
    pub fn tool_paths(&self, id: &str) -> crate::lang::ToolPaths {
        if let Some((_, p)) = self.languages.iter().find(|(l, _)| l == id) {
            return p.clone();
        }
        let get = |part: &str| {
            self.features
                .get(&format!("{id}.{part}"))
                .unwrap_or_default()
                .to_string()
        };
        crate::lang::ToolPaths {
            toolchain: get("toolchain"),
            server: get("server"),
        }
    }

    /// Sets the paths of language `id`.
    pub fn set_tool_paths(&mut self, id: &str, paths: crate::lang::ToolPaths) {
        self.languages.retain(|(l, _)| l != id);
        if paths != crate::lang::ToolPaths::default() {
            self.languages.push((id.to_string(), paths));
        }
    }

    /// Puts `dir` first in the recent projects.
    pub fn note_project(&mut self, dir: &Path) {
        self.recent_projects
            .retain(|p| !workspace::same_path(p, dir));
        self.recent_projects.insert(0, dir.to_path_buf());
        self.recent_projects.truncate(MAX_RECENT);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        self.recent_opened
            .retain(|(p, _)| !workspace::same_path(p, dir));
        self.recent_opened.push((dir.to_path_buf(), now));
        let kept = self.recent_projects.clone();
        self.recent_opened.retain(|(p, _)| kept.contains(p));
    }

    /// Puts the workspace file `file` first in the recent workspaces.
    pub fn note_workspace(&mut self, file: &Path) {
        self.recent_workspaces
            .retain(|p| !workspace::same_path(p, file));
        self.recent_workspaces.insert(0, file.to_path_buf());
        self.recent_workspaces.truncate(MAX_RECENT);
    }

    /// When `dir` was last opened (seconds since 1970), if it was noted.
    pub fn opened_at(&self, dir: &Path) -> Option<u64> {
        self.recent_opened
            .iter()
            .find(|(p, _)| workspace::same_path(p, dir))
            .map(|(_, t)| *t)
    }
}

pub use crate::designer::shared::default_settings_file;

/// Where crash reports and minidumps go: `%LOCALAPPDATA%\Final Forge\crashes`
/// (`~/.local/state/final-forge/crashes` elsewhere).
pub fn crash_folder() -> Option<PathBuf> {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return Some(PathBuf::from(local).join("Final Forge").join("crashes"));
    }
    // REL-14: XDG_STATE_HOME (when set and non-empty) wins over ~/.local/state.
    let state = match std::env::var_os("XDG_STATE_HOME").filter(|v| !v.is_empty()) {
        Some(x) => PathBuf::from(x),
        None => PathBuf::from(std::env::var_os("HOME")?)
            .join(".local")
            .join("state"),
    };
    Some(state.join("final-forge").join("crashes"))
}

impl Ide {
    /// Reads and from now on writes the settings at `path` (the program
    /// does this; tests do not, so they never touch the real list).
    pub fn use_settings_file(&mut self, app: &mut App, path: PathBuf) {
        self.settings_read_failed = false;
        let read = match Settings::try_load(&path) {
            Ok(s) => Ok(s),
            Err(first) => {
                // A sharing violation while another instance renames the file passes quickly.
                std::thread::sleep(std::time::Duration::from_millis(200));
                Settings::try_load(&path).map_err(|_| first)
            }
        };
        match read {
            Ok(s) => self.settings = s,
            Err(e) => {
                // Not replaced by defaults and not written over (TRUST-09); a copy is kept.
                self.settings = Settings::default();
                self.settings_read_failed = true;
                let mut bad = path.as_os_str().to_owned();
                bad.push(".bad");
                let _ = std::fs::copy(&path, std::path::PathBuf::from(bad));
                self.set_status_as(
                    app,
                    super::notifications::Severity::Error,
                    "Settings",
                    None,
                    format!(
                        "Could not read the settings ({}): {e}. They are not changed in this session.",
                        path.display()
                    ),
                );
            }
        }
        crate::designer::icon_picker::set_recent(self.settings.recent_icons.clone());
        self.settings_file = Some(path);
        crate::startup::phase("  settings load");
        self.load_key_profiles(app);
        crate::startup::phase("  load_key_profiles");
        self.show_build_config(app);
        self.rebuild_reopen_menu(app);
        crate::startup::phase("  build config + reopen menu");
        self.apply_options(app);
        crate::startup::phase("  apply_options");
        self.fill_ribbon(app);
        self.apply_ribbon(app);
        self.restore_inspector_view(app);
        self.apply_window_place(app);
        self.apply_saved_layout(app);
        crate::startup::phase("  window place + saved layout");
        self.load_packages(app);
        crate::startup::phase("  load_packages");
        self.feature_event(app, &super::features::IdeEvent::SettingsFileAttached);
        crate::startup::phase("  SettingsFileAttached event");
    }

    /// The window's place when the IDE was last closed: `left,top,width,
    /// height,maximized` (the restored bounds while maximized).
    pub fn apply_window_place(&mut self, app: &mut App) {
        let Some(v) = self.settings.features.get(WINDOW_PLACE) else {
            return;
        };
        let n: Vec<i32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        let [l, t, w, h, max] = n[..] else { return };
        let r = Rect::bounds(l, t, w.max(400), h.max(300));
        // Not on any screen now (a monitor was unplugged): stay centered.
        if !app.monitors().iter().any(|m| {
            m.work_area.intersect(&r).width() >= 100 && m.work_area.intersect(&r).height() >= 50
        }) {
            return;
        }
        self.form.set_position(Position::Designed);
        self.form
            .ctl
            .set_bounds(r.left, r.top, r.width(), r.height());
        if max != 0 {
            self.form.set_window_state(WindowState::Maximized);
        }
    }

    /// Notes the window's place for the next start (closing the IDE).
    pub fn remember_window_place(&mut self) {
        let max = self.form.window_state() == WindowState::Maximized;
        let b = self.form.ctl.bounds();
        let restored = if max {
            self.settings
                .features
                .get(WINDOW_PLACE)
                .map(|v| v.rsplit_once(',').map_or(v, |(r, _)| r).to_string())
        } else {
            None
        };
        let restored = restored
            .unwrap_or_else(|| format!("{},{},{},{}", b.left, b.top, b.width(), b.height()));
        self.settings
            .features
            .set(WINDOW_PLACE, format!("{restored},{}", u8::from(max)));
    }

    pub fn save_settings(&mut self, app: &mut App) {
        if self.settings_read_failed {
            // Written over, the defaults would destroy what the file holds (TRUST-09).
            return;
        }
        if let Some(path) = self.settings_file.clone() {
            self.settings.recent_icons = crate::designer::icon_picker::recent();
            // Another window's changes are not written over (TRUST-10).
            if let Err(e) = self.settings.save_merged(&path) {
                self.set_status(
                    app,
                    format!("Could not save the settings to {}: {e}", path.display()),
                );
            }
        }
    }

    /// A project was opened or made: first in File > Reopen.
    pub fn remember_project(&mut self, app: &mut App, dir: &Path) {
        // The scratch folder holds whatever was tried last: not a project
        // to reopen.
        if workspace::same_path(&Self::scratch_dir(), dir)
            || self
                .settings
                .recent_projects
                .first()
                .is_some_and(|p| workspace::same_path(p, dir))
        {
            return;
        }
        self.settings.note_project(dir);
        self.save_settings(app);
        self.rebuild_reopen_menu(app);
    }

    /// The recent projects, most recent first.
    /// When the recent project `dir` was last opened (seconds since 1970).
    pub fn recent_opened_at(&self, dir: &Path) -> Option<u64> {
        self.settings.opened_at(dir)
    }

    /// Takes `dir` off the recent projects (the Start page's Delete); where it was, for `restore_recent`.
    pub fn forget_recent(&mut self, app: &mut App, dir: &Path) -> Option<(usize, Option<u64>)> {
        let i = self
            .settings
            .recent_projects
            .iter()
            .position(|p| workspace::same_path(p, dir))?;
        let at = self.settings.opened_at(dir);
        self.settings.recent_projects.remove(i);
        self.settings
            .recent_opened
            .retain(|(p, _)| !workspace::same_path(p, dir));
        self.save_settings(app);
        self.rebuild_reopen_menu(app);
        Some((i, at))
    }

    /// Puts a forgotten project back where it was (Undo).
    pub fn restore_recent(&mut self, app: &mut App, dir: &Path, at: (usize, Option<u64>)) {
        if self
            .settings
            .recent_projects
            .iter()
            .any(|p| workspace::same_path(p, dir))
        {
            return;
        }
        let i = at.0.min(self.settings.recent_projects.len());
        self.settings.recent_projects.insert(i, dir.to_path_buf());
        if let Some(t) = at.1 {
            self.settings.recent_opened.push((dir.to_path_buf(), t));
        }
        self.save_settings(app);
        self.rebuild_reopen_menu(app);
    }

    /// The workspace files opened lately, most recent first.
    pub fn recent_workspaces(&self) -> &[PathBuf] {
        &self.settings.recent_workspaces
    }

    pub fn recent_projects(&self) -> &[PathBuf] {
        &self.settings.recent_projects
    }

    /// File > Reopen's items: `1 app  (C:\code\app)` for each recent
    /// project, then Clear List.
    pub fn rebuild_reopen_menu(&mut self, app: &mut App) {
        let me = self.me();
        let Some(menu) = self.reopen_menu.filter(|m| app.exists(*m)) else {
            return;
        };
        for item in app.menu_items(menu) {
            app.destroy(item);
        }
        if self.settings.recent_projects.is_empty() && self.settings.recent_workspaces.is_empty() {
            let none = app.create_menu_item(Some(me), menu, "(no recent projects)");
            app[none].set_enabled(false);
            return;
        }
        // By language (a submenu per language, a polyglot project in each of its) when the list has
        // two or more languages and the Start page's "by language" (or the item below) is on; else
        // one flat list by date.
        let recent = self.settings.recent_projects.clone();
        let languages = |p: &Path| crate::lang::project_langs::recent_languages(p);
        let groups = crate::lang::project_langs::group_recent(&recent, &languages);
        let groupable = groups.len() >= 2;
        let by_language = groupable && self.feature_setting("welcome.recent") == Some("language");
        let sections: Vec<(Option<ComponentId>, Vec<PathBuf>)> = if by_language {
            groups
                .into_iter()
                .map(|g| {
                    let name = g
                        .language
                        .map_or(
                            "Other".to_string(),
                            crate::lang::project_langs::display_name,
                        )
                        .replace('&', "&&");
                    let sub = app.create_menu_item(
                        Some(me),
                        menu,
                        &format!("{name}  ({})", g.items.len()),
                    );
                    (Some(sub.id()), g.items)
                })
                .collect()
        } else {
            vec![(None, recent)]
        };
        for (sub, items) in sections {
            for (i, dir) in items.into_iter().enumerate() {
                let name = dir
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let caption = format!("&{} {name}  ({})", (i + 1) % 10, dir.display());
                let item = app.create_menu_item(Some(me), sub.unwrap_or(menu), &caption);
                app[item].set_icon_name(&ccl::filekind::FileKind::Folder.icon_spec());
                app[item].on_click.set(move |app, _, _| {
                    let d = dir.clone();
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.reopen(app, &d));
                });
            }
        }
        // Workspaces (several folders in one window) follow the projects.
        let workspaces = self.settings.recent_workspaces.clone();
        if !workspaces.is_empty() {
            if !self.settings.recent_projects.is_empty() {
                app.create_menu_item(Some(me), menu, "-");
            }
            // (Numbered on from the projects: one access key per item.)
            let after = if by_language {
                0
            } else {
                self.settings.recent_projects.len()
            };
            for (i, file) in workspaces.into_iter().enumerate() {
                let name = file
                    .file_stem()
                    .map(|n| n.to_string_lossy().replace('&', "&&"))
                    .unwrap_or_default();
                let caption = format!(
                    "&{} {name}  (workspace, {})",
                    (after + i + 1) % 10,
                    file.display()
                );
                let item = app.create_menu_item(Some(me), menu, &caption);
                app[item].on_click.set(move |app, _, _| {
                    let f = file.clone();
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.reopen(app, &f));
                });
            }
        }
        app.create_menu_item(Some(me), menu, "-");
        if groupable {
            let group = app.create_menu_item(Some(me), menu, "Group by &Language");
            app[group].set_checked(by_language);
            app[group].on_click.set(move |app, _, _| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.set_feature_setting(
                        app,
                        "welcome.recent",
                        if by_language { "date" } else { "language" },
                    );
                    ide.rebuild_reopen_menu(app);
                    ide.feature_event(app, &IdeEvent::SettingsChanged);
                });
            });
        }
        let clear = app.create_menu_item(Some(me), menu, "&Clear List");
        app[clear].on_click.set(move |app, _, _| {
            app.with_taken_as::<Ide, _>(me, |app, ide| {
                ide.settings.recent_projects.clear();
                ide.settings.recent_workspaces.clear();
                ide.save_settings(app);
                ide.rebuild_reopen_menu(app);
            });
        });
    }

    /// Opens a recent project (one that has gone is dropped from the list).
    pub fn reopen(&mut self, app: &mut App, dir: &Path) {
        // A workspace file opens its folders together.
        if dir
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(super::super::roots::EXTENSION))
        {
            if !dir.is_file() {
                self.settings
                    .recent_workspaces
                    .retain(|p| !workspace::same_path(p, dir));
                self.save_settings(app);
                self.rebuild_reopen_menu(app);
                self.set_status(
                    app,
                    format!("{} is gone; removed it from the list.", dir.display()),
                );
                return;
            }
            self.open_workspace_file(app, dir);
            return;
        }
        // (A project of another language has its own manifest, not a Cargo.toml.)
        if !dir.join("Cargo.toml").exists()
            && crate::lang::project_langs::recent_languages(dir).is_empty()
        {
            self.settings
                .recent_projects
                .retain(|p| !workspace::same_path(p, dir));
            self.save_settings(app);
            self.rebuild_reopen_menu(app);
            self.set_status(
                app,
                format!(
                    "{} is no longer a project; removed it from the list.",
                    dir.display()
                ),
            );
            return;
        }
        self.open_project_dir(app, dir);
    }

    /// File > Reopen from the command palette: a list of the recent projects.
    pub fn reopen_pick(&mut self, app: &mut App) {
        let mut recent = self.settings.recent_projects.clone();
        recent.extend(self.settings.recent_workspaces.iter().cloned());
        if recent.is_empty() {
            self.set_status(app, "No recent projects yet.");
            return;
        }
        let names: Vec<String> = recent
            .iter()
            .map(|d| {
                let ws = self.settings.recent_workspaces.contains(d);
                let name = if ws { d.file_stem() } else { d.file_name() }
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                format!(
                    "{name}  ({}{})",
                    d.display(),
                    if ws { ", workspace" } else { "" }
                )
            })
            .collect();
        if let Some(i) =
            quick_pick_dialog(app, "Reopen Project", "Type a project name", names, false)
        {
            self.reopen(app, &recent[i]);
        }
    }

    /// Switches between the Debug and the Release configuration.
    pub fn toggle_release(&mut self, app: &mut App) {
        let to = if self.build_profile() == "release" {
            "dev"
        } else {
            "release"
        };
        self.set_build_config(app, to);
    }

    /// Compile and Run build the release (optimized) version when `on`,
    /// the debug version otherwise.
    pub fn set_release_build(&mut self, app: &mut App, on: bool) {
        self.set_build_config(app, if on { "release" } else { "dev" });
    }

    /// Compile and Run build configuration `profile` from now on.
    pub fn set_build_config(&mut self, app: &mut App, profile: &str) {
        let changed = self.build_profile() != profile;
        self.settings.config = profile.to_string();
        self.show_build_config(app);
        if changed {
            self.save_settings(app);
            let how = std::iter::once("cargo build".to_string())
                .chain(configs::cargo_profile_args(profile))
                .collect::<Vec<_>>()
                .join(" ");
            self.set_status(
                app,
                format!(
                    "Compile and Run now build the {} configuration ({how}).",
                    configs::display_name(profile)
                ),
            );
        }
    }

    /// The project's `Cargo.toml`, where its configurations are.
    pub fn manifest_path(&self, app: &mut App) -> Option<PathBuf> {
        let form = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten();
        self.project_root
            .iter()
            .map(|r| r.join("Cargo.toml"))
            .find(|m| m.exists())
            .or_else(|| {
                form.and_then(|f| crate::designer::codegen::find_project(Path::new(&f)))
                    .map(|d| d.join("Cargo.toml"))
            })
    }

    /// The project's configurations (Debug and Release without one).
    pub fn build_configs(&self, app: &mut App) -> Vec<configs::BuildConfig> {
        configs::read_configs(
            &self
                .manifest_path(app)
                .and_then(|m| std::fs::read_to_string(m).ok())
                .unwrap_or_default(),
        )
    }

    /// The status bar's box: the project's configurations, the current one
    /// selected, and the way to the Build Configurations dialog.
    pub fn show_build_config(&mut self, app: &mut App) {
        let names: Vec<String> = self
            .build_configs(app)
            .iter()
            .map(configs::BuildConfig::display_name)
            .collect();
        let current = configs::display_name(&self.build_profile());
        if let Some(c) = self.build_config.and_then(|c| app.get_mut::<ComboBox>(c)) {
            let at = names.iter().position(|n| *n == current).unwrap_or(0);
            c.items_mut().set_from_vec(
                names
                    .into_iter()
                    .chain([EDIT_CONFIGURATIONS.to_string()])
                    .collect(),
            );
            c.set_item_index(at as i32);
        }
    }

    /// The configuration builds use: Debug when none is chosen.
    pub fn build_profile(&self) -> String {
        if self.settings.config.is_empty() {
            "dev".into()
        } else {
            self.settings.config.clone()
        }
    }

    /// Whether builds are release builds.
    pub fn release_build(&self) -> bool {
        self.build_profile() == "release"
    }
}

/// The canonical name of a start mode setting: `auto`, `manual` or `ask`; anything else is `auto`.
pub fn analyzer_start_mode(v: &str) -> &'static str {
    match v.trim().to_ascii_lowercase().as_str() {
        "manual" | "off" | "never" => "manual",
        "ask" => "ask",
        _ => "auto",
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn analyzer_start_modes() {
        assert_eq!(super::analyzer_start_mode(""), "auto");
        assert_eq!(super::analyzer_start_mode(" Manual "), "manual");
        assert_eq!(super::analyzer_start_mode("off"), "manual");
        assert_eq!(super::analyzer_start_mode("ask"), "ask");
        assert_eq!(super::analyzer_start_mode("bogus"), "auto");
    }

    use super::*;

    fn save_window(s: &mut Settings, file: &Path) {
        s.save_merged(file).unwrap();
    }

    /// A settings file made by `seed`, and two windows that read it.
    fn two_windows(name: &str, seed: impl FnOnce(&mut Settings)) -> (PathBuf, Settings, Settings) {
        let dir = std::env::temp_dir().join(format!("final-forge-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("settings.txt");
        let mut s = Settings::default();
        seed(&mut s);
        s.save(&file).unwrap();
        let [a, b] = [(); 2].map(|_| Settings::try_load(&file).unwrap());
        (file, a, b)
    }

    #[test]
    fn two_windows_keep_each_others_settings() {
        let (file, mut a, mut b) = two_windows("merge", |s| {
            s.no_inlay_hints = true;
            s.run_parameters = "--old".into();
            s.packages = vec!["/p/one".into(), "/p/two".into()];
            s.vscode_declined = vec!["/v/one".into()];
            s.off_packages = vec!["python".into()];
            s.unknown = vec!["future.key=1".into()];
        });
        a.editor.font_size = 20;
        a.no_inlay_hints = false;
        a.packages.remove(0);
        a.packages.push("/p/three".into());
        a.vscode_declined.push("/v/two".into());
        a.off_packages.clear();
        a.set_tool_paths(
            "zig",
            crate::lang::ToolPaths {
                toolchain: "/zig".into(),
                server: String::new(),
            },
        );
        save_window(&mut a, &file);
        b.editor.dark = !b.editor.dark;
        b.designer.grid_x = 12;
        b.run_parameters = "--new".into();
        b.packages.push("/p/four".into());
        b.off_packages.push("net".into());
        b.set_tool_paths(
            "zig",
            crate::lang::ToolPaths {
                toolchain: String::new(),
                server: "/zls".into(),
            },
        );
        save_window(&mut b, &file);
        // Nothing changed since: saving again writes nothing back.
        save_window(&mut a, &file);

        let end = Settings::try_load(&file).unwrap();
        assert_eq!(end.editor.font_size, 20);
        assert_eq!(end.editor.dark, b.editor.dark);
        assert_eq!(end.designer.grid_x, 12);
        assert!(!end.no_inlay_hints);
        assert_eq!(end.run_parameters, "--new");
        let paths =
            |v: &[PathBuf]| -> Vec<String> { v.iter().map(|p| p.display().to_string()).collect() };
        assert_eq!(paths(&end.packages), ["/p/two", "/p/three", "/p/four"]);
        assert_eq!(paths(&end.vscode_declined), ["/v/one", "/v/two"]);
        assert_eq!(end.off_packages, ["net"]);
        assert_eq!(end.unknown, ["future.key=1"]);
        let zig = end.tool_paths("zig");
        assert_eq!(
            (zig.toolchain.as_str(), zig.server.as_str()),
            ("/zig", "/zls")
        );
        // What the other window set is not applied here, only kept in the file.
        assert_ne!(b.editor.font_size, 20);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn recent_projects_of_two_windows_are_one_list() {
        let names = |s: &Settings| -> Vec<String> {
            let v = s.recent_projects.iter();
            v.map(|p| p.display().to_string()).collect()
        };
        let (file, mut a, mut b) = two_windows("recent", |s| {
            for p in ["/c", "/b", "/a"] {
                s.note_project(Path::new(p));
            }
        });
        a.note_project(Path::new("/new"));
        a.recent_projects.retain(|p| p != Path::new("/b"));
        save_window(&mut a, &file);
        b.note_project(Path::new("/c"));
        b.note_workspace(Path::new("/w.code-workspace"));
        save_window(&mut b, &file);
        let end = Settings::try_load(&file).unwrap();
        assert_eq!(names(&end), ["/c", "/new", "/a"]);
        assert!(
            end.recent_projects
                .iter()
                .all(|p| end.opened_at(p).is_some())
        );
        assert_eq!(end.recent_workspaces, [PathBuf::from("/w.code-workspace")]);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());

        // A full list drops its oldest entry by itself: the other window's use of that project stays.
        let (file, mut a, mut b) = two_windows("recentfull", |s| {
            for i in 0..MAX_RECENT {
                s.note_project(&PathBuf::from(format!("/p{i}")));
            }
        });
        a.note_project(Path::new("/p0"));
        save_window(&mut a, &file);
        b.note_project(Path::new("/new"));
        save_window(&mut b, &file);
        let end = names(&Settings::try_load(&file).unwrap());
        assert_eq!(end.len(), MAX_RECENT);
        assert_eq!(end[..3], ["/new", "/p0", "/p9"]);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn a_deleted_settings_file_is_written_whole_again() {
        let (file, mut a, _) = two_windows("gone", |s| {
            s.editor.font_size = 20;
            s.features.set("x.y", "1");
        });
        std::fs::remove_file(&file).unwrap();
        save_window(&mut a, &file);
        let end = Settings::try_load(&file).unwrap();
        assert_eq!(end.editor.font_size, 20);
        assert_eq!(end.features.get("x.y"), Some("1"));
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    // Ticket id of the original fix: trust10
    #[test]
    fn a_stale_window_does_not_resurrect_a_removed_trusted_folder() {
        let dir = std::env::temp_dir().join(format!("final-forge-trust10-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.txt");
        let mut seed = Settings::default();
        seed.features.set("trust.folder.x", "1");
        seed.save(&file).unwrap();
        let mut a = Settings::try_load(&file).unwrap();
        let mut b = Settings::try_load(&file).unwrap();
        // Window A removes the trusted folder and saves.
        a.features.set("trust.folder.x", "");
        a.save_merged(&file).unwrap();
        // Window B (stale) changes its place and saves through the merge.
        b.features.set("window.place", "1,2,3,4,0");
        b.save_merged(&file).unwrap();
        let end = Settings::try_load(&file).unwrap();
        assert_eq!(end.features.get("trust.folder.x"), None);
        assert_eq!(end.features.get("window.place"), Some("1,2,3,4,0"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_non_utf8_byte_does_not_reset_the_settings() {
        // TRUST-09
        let dir = std::env::temp_dir().join(format!("final-forge-trust09a-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.txt");
        std::fs::write(&file, b"config=release\nfeature.x=\xff\n").unwrap();
        let s = Settings::try_load(&file).unwrap();
        assert_eq!(s.config, "release");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_settings_file_is_an_error() {
        // TRUST-09: a directory in place of the file cannot be read.
        let dir = std::env::temp_dir().join(format!("final-forge-trust09b-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(Settings::try_load(&dir).is_err());
        assert!(Settings::try_load(&dir.join("missing.txt")).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Ticket id of the original fix: trust 12 31
    #[test]
    fn keys_with_equals_and_line_breaks_round_trip_without_injecting_lines() {
        let file = std::env::temp_dir()
            .join(format!("final-forge-settings-keys-{}", std::process::id()))
            .join("settings.txt");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "future_key=1\n").unwrap();
        let mut s = Settings::load(&file);
        s.features.set("a=b", "v");
        s.features.set("x\nfeature.trust.folder.zz", "evil");
        s.save(&file).unwrap();
        let back = Settings::load(&file);
        assert_eq!(back.features.get("a=b"), Some("v"));
        assert_eq!(back.features.get("trust.folder.zz"), None);
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("future_key=1\n")
        );
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn borrow_toggles_default_to_explainer_on_and_ownership_off() {
        let s = Settings::default();
        assert!(!s.no_borrow_explainer);
        assert!(!s.ownership_view);
    }

    #[test]
    fn the_ribbon_is_off_by_default_and_only_on_is_written() {
        let dir =
            std::env::temp_dir().join(format!("final-forge-ribbon-setting-{}", std::process::id()));
        let file = dir.join("settings.txt");
        let mut s = Settings::default();
        assert!(!s.ribbon);
        s.save(&file).unwrap();
        assert!(!std::fs::read_to_string(&file).unwrap().contains("ribbon"));
        s.ribbon = true;
        s.save(&file).unwrap();
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("ribbon=on\n")
        );
        assert!(Settings::load(&file).ribbon);
        std::fs::write(&file, "ribbon=off\n").unwrap();
        assert!(
            !Settings::load(&file).ribbon,
            "an old ribbon=off line still loads, as off"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_round_trip_and_recent_projects_stay_unique() {
        let file = std::env::temp_dir()
            .join(format!("final-forge-settings-{}", std::process::id()))
            .join("settings.txt");
        let mut s = Settings::default();
        for p in ["C:\\a", "C:\\b", "c:\\A"] {
            s.note_project(Path::new(p));
        }
        s.config = "small".into();
        s.packages.push(PathBuf::from("C:\\pkg\\gauges"));
        s.no_data_package = true;
        s.no_inlay_hints = true;
        s.no_borrow_explainer = true;
        s.ribbon = true;
        s.ownership_view = true;
        s.off_packages = vec!["python".into(), "net".into()];
        s.shortcuts
            .push(("ToggleInlayHints".into(), "Ctrl+Shift+I".into()));
        s.editor.font_size = 12;
        s.editor.dark = true;
        s.designer.grid_x = 4;
        s.designer.snap_to_grid = false;
        s.external_editor = "notepad".into();
        s.features
            .set("python.toolchain", "C:\\Python313\\python.exe");
        s.features.set("python.server", "pylsp -v");
        s.set_tool_paths(
            "zig",
            crate::lang::ToolPaths {
                toolchain: "C:\\zig\\zig.exe".into(),
                server: String::new(),
            },
        );
        s.set_tool_paths(
            "nim",
            crate::lang::ToolPaths {
                toolchain: String::new(),
                server: "nimlangserver --stdio".into(),
            },
        );
        s.run_parameters = "--verbose \"a b\"".into();
        s.features.set("debug.adapter", "lldb-dap");
        assert_eq!(s.recent_projects.len(), if cfg!(windows) { 2 } else { 3 });
        assert_eq!(s.recent_projects[0], PathBuf::from("c:\\A"));
        s.save(&file).unwrap();
        assert_eq!(Settings::load(&file), s);
        for i in 0..20 {
            s.note_project(&PathBuf::from(format!("C:\\p{i}")));
        }
        assert_eq!(s.recent_projects.len(), MAX_RECENT);
        assert_eq!(
            Settings::load(Path::new("no such file")),
            Settings::default()
        );
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
}
