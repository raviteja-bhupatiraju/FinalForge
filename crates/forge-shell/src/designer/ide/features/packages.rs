//! Packages: the language-neutral side of dependencies (`crate::pkg`).
//!
//! * "newer version available" hints at the end of the dependency lines of
//!   `Cargo.toml`, `package.json`, `pyproject.toml` / `requirements.txt`,
//!   `go.mod`, `vcpkg.json`, Conan files and Craw's `craw.toml`: dimmed ghost text, green for a
//!   compatible step, amber for a breaking one, red for yanked or vulnerable;
//!   a click on it, Ctrl+1 (Quick Fix) or Packages: Update All applies the
//!   update as one undoable edit that keeps the manifest's layout.
//! * Name and version completion inside those manifests (`Cargo.toml` keeps
//!   its own, `designer/ide/crates.rs`).
//! * Project > Add Package... (`dialog.rs`).
//! * Tools > Options > Packages, and the commands "Packages: Check for
//!   Updates Now", "Upgrade All Dependencies in This File" (Project menu), "Packages: Update Dependency at Caret", "Packages: Add Missing Crate to Manifest" (the crate a diagnostic says is not a dependency, from crates.io, into craw.toml or Cargo.toml: also Ctrl+. on the diagnostic), "Packages: Hide Update Notice".
//!
//! All network work runs on worker threads (`crate::par`); with the hints off
//! nothing is checked, and offline mode serves what is cached.

mod dialog;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use super::*;
use crate::par;
use crate::pkg::hints::{self, Hint, HintKind, PkgInfo};
use crate::pkg::manifest::{self, Dep, ManifestKind, Spot};
use crate::pkg::{self, Details, Eco, Http, HttpConfig, PackageHit, PkgError, VersionInfo};
use ccl::extra::{CompletionEntry, CompletionEntryKind, TextPos, TextRange};
use ccl::stdctrls::CheckBox;

pub const ADD: &str = "Pkg.Add";
pub const CHECK: &str = "Pkg.Check";
pub const UPDATE_ALL: &str = "Pkg.UpdateAll";
pub const UPDATE_ONE: &str = "Pkg.UpdateOne";
pub const ADD_MISSING: &str = "Pkg.AddMissingCrate";
pub const DISMISS: &str = "Pkg.Dismiss";
const STATUS: &str = "pkg";
pub const LAYER: &str = "packages";

pub const SET_HINTS: &str = "pkg.hints";
pub const SET_PRE: &str = "pkg.prerelease";
pub const SET_HOURS: &str = "pkg.hours";
pub const SET_VULNS: &str = "pkg.vulns";
pub const SET_OFFLINE: &str = "pkg.offline";

// ---- settings ------------------------------------------------------------------------

/// Tools > Options > Packages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PkgSettings {
    /// Show newer-version hints (and check for them).
    pub hints: bool,
    pub prerelease: bool,
    /// How long an answer is used before the registry is asked again.
    pub hours: u64,
    pub vulns: bool,
    /// Never use the network; hints and completion come from what is cached.
    pub offline: bool,
}

impl Default for PkgSettings {
    fn default() -> Self {
        PkgSettings {
            hints: true,
            prerelease: false,
            hours: 6,
            vulns: false,
            offline: false,
        }
    }
}

impl PkgSettings {
    pub fn from(values: &FeatureSettings) -> PkgSettings {
        PkgSettings {
            hints: values.get(SET_HINTS) != Some("false"),
            prerelease: values.get_bool(SET_PRE, false),
            hours: values
                .get(SET_HOURS)
                .and_then(|h| h.parse().ok())
                .filter(|h| *h >= 1)
                .unwrap_or(6),
            vulns: values.get_bool(SET_VULNS, false),
            offline: values.get_bool(SET_OFFLINE, false),
        }
    }

    /// Writes only what differs from the defaults.
    pub fn store(&self, values: &mut FeatureSettings) {
        values.set(SET_HINTS, if self.hints { "" } else { "false" });
        values.set(SET_PRE, if self.prerelease { "true" } else { "" });
        values.set(
            SET_HOURS,
            if self.hours == 6 {
                String::new()
            } else {
                self.hours.to_string()
            },
        );
        values.set(SET_VULNS, if self.vulns { "true" } else { "" });
        values.set(SET_OFFLINE, if self.offline { "true" } else { "" });
    }

    pub fn ttl(&self) -> Duration {
        Duration::from_secs(self.hours.max(1) * 3600)
    }

    pub fn http(&self, force: bool) -> Http {
        Http::curl(HttpConfig {
            ttl: if force { Duration::ZERO } else { self.ttl() },
            offline: self.offline,
            ..Default::default()
        })
    }
}

#[derive(Default)]
pub struct PackagesOptions {
    hints: Option<Handle<CheckBox>>,
    pre: Option<Handle<CheckBox>>,
    vulns: Option<Handle<CheckBox>>,
    offline: Option<Handle<CheckBox>>,
    hours: Option<Handle<Edit>>,
}

impl OptionsPage for PackagesOptions {
    fn caption(&self) -> &str {
        "Packages"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        let s = PkgSettings::from(values);
        page.group(app, "Newer versions");
        self.hints = Some(page.check(
            app,
            "Show &newer-version hints at the end of dependency lines",
            s.hints,
        ));
        page.note(app, "Cargo.toml, package.json, pyproject.toml, requirements.txt, go.mod, vcpkg.json and Conan files. Click a hint, press Ctrl+1 on its line, or use Packages: Update All. Turning this off stops the checks at once.");
        self.pre = Some(page.check(app, "Include &pre-releases", s.prerelease));
        self.hours = Some(page.edit(
            app,
            "Check again after (hours):",
            &s.hours.to_string(),
            Width::Fixed(60),
        ));
        page.group(app, "Network");
        self.vulns = Some(page.check(
            app,
            "Check for known &vulnerabilities (OSV.dev; sends package names and versions)",
            s.vulns,
        ));
        self.offline =
            Some(page.check(app, "&Offline: use only what was fetched before", s.offline));
        page.note(app, "Answers are cached on disk (crates.io, npm, PyPI, the Go module proxy, vcpkg and Conan Center) and revalidated with ETag. A proxy comes from HTTPS_PROXY.");
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        let get = |c: Option<Handle<CheckBox>>, d: bool| c.map_or(d, |c| app[c].checked());
        let defaults = PkgSettings::default();
        PkgSettings {
            hints: get(self.hints, defaults.hints),
            prerelease: get(self.pre, false),
            vulns: get(self.vulns, false),
            offline: get(self.offline, false),
            hours: self
                .hours
                .and_then(|e| app[e].text().trim().parse().ok())
                .filter(|h| *h >= 1)
                .unwrap_or(6),
        }
        .store(values);
    }
}

// ---- the feature ---------------------------------------------------------------------------

struct Cached {
    versions: Vec<VersionInfo>,
    at: Instant,
    /// The lookup failed (offline, unknown name): tried again after a short while.
    failed: bool,
}

#[derive(Default)]
struct FileState {
    hints: Vec<Hint>,
    locked: HashMap<String, String>,
    lock_time: Option<std::time::SystemTime>,
}

/// PKG-02: how long a failed vulnerability query is left alone.
const VULN_RETRY: Duration = Duration::from_secs(600);

pub struct PackagesFeature {
    settings: PkgSettings,
    /// Bumped when the hints are turned off: answers of earlier checks are dropped.
    epoch: u64,
    versions: HashMap<(Eco, String), Cached>,
    vulns: HashMap<(String, String), Vec<String>>,
    vuln_checked: HashSet<(String, String)>,
    /// PKG-02: pairs whose OSV query failed, and when; not asked again for ten minutes.
    vuln_failed: HashMap<(String, String), Instant>,
    files: HashMap<PathBuf, FileState>,
    pending: HashSet<PathBuf>,
    dismissed: HashSet<PathBuf>,
    /// The editor version last rendered, per file.
    rendered: HashMap<PathBuf, u64>,
    /// The active manifest's editor version and when it was first seen.
    seen: Option<(PathBuf, u64, Instant)>,
    last_idle: Instant,
    last_sweep: Instant,
    // completion
    search_cache: HashMap<(Eco, String), Vec<PackageHit>>,
    details: HashMap<(Eco, String), Details>,
    lookup: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Replaces the network (tests).
    pub transport: Option<std::sync::Arc<dyn pkg::http::Transport>>,
}

impl Default for PackagesFeature {
    fn default() -> Self {
        PackagesFeature {
            settings: PkgSettings::default(),
            epoch: 0,
            versions: HashMap::new(),
            vulns: HashMap::new(),
            vuln_checked: HashSet::new(),
            vuln_failed: HashMap::new(),
            files: HashMap::new(),
            pending: HashSet::new(),
            dismissed: HashSet::new(),
            rendered: HashMap::new(),
            seen: None,
            last_idle: Instant::now(),
            last_sweep: Instant::now(),
            search_cache: HashMap::new(),
            details: HashMap::new(),
            lookup: Default::default(),
            transport: None,
        }
    }
}

/// The ghost text of each line: `(line, text, tone)`; several hints on a line are joined.
pub fn ghost_lines(hints: &[Hint]) -> Vec<(usize, String, u8)> {
    let mut out: Vec<(usize, String, u8)> = Vec::new();
    for h in hints {
        let t = hints::tone(h.kind);
        match out.iter_mut().find(|o| o.0 == h.dep.line) {
            Some(o) => {
                o.1.push_str("   ");
                o.1.push_str(&h.text);
                o.2 = o.2.max(t);
            }
            None => out.push((h.dep.line, format!("  {}", h.text), t)),
        }
    }
    out
}

pub fn tone_color(tone: u8) -> ccl::types::Color {
    use ccl::types::Color::Rgb;
    match tone {
        1 => Rgb(78, 168, 98),
        2 => Rgb(212, 150, 34),
        3 => Rgb(224, 86, 86),
        _ => Rgb(138, 138, 138),
    }
}

/// The edits for "update all": the latest of every hint, or (compatible) only the steps that are not breaking.
pub fn update_all_edits(hints: &[Hint], compatible_only: bool) -> Vec<(Dep, String)> {
    hints
        .iter()
        .filter_map(|h| {
            let a = if compatible_only {
                h.actions
                    .iter()
                    .find(|a| a.title.contains("(compatible)"))
                    .or_else(|| {
                        (h.kind == HintKind::Update)
                            .then(|| h.actions.last())
                            .flatten()
                    })
            } else {
                h.actions.last()
            }?;
            Some((h.dep.clone(), a.new_req.clone()))
        })
        .collect()
}

pub fn manifests_open(ide: &Ide) -> Vec<PathBuf> {
    ide.docs
        .iter()
        .filter(|d| ManifestKind::detect(&d.path).is_some())
        .map(|d| d.path.clone())
        .collect()
}

impl PackagesFeature {
    /// The registry client: the settings' (or the test transport, with no cache).
    fn http(&self, force: bool) -> Http {
        match &self.transport {
            Some(t) => Http::new(
                t.clone(),
                HttpConfig {
                    cache_dir: None,
                    retries: 0,
                    backoff: Duration::ZERO,
                    ..Default::default()
                },
            ),
            None => self.settings.http(force),
        }
    }

    fn editor_text(ide: &Ide, app: &App, path: &Path) -> Option<(Handle<CodeEdit>, String)> {
        let i = ide.doc_index(path)?;
        let e = ide.docs[i].editor;
        Some((e, app[e].text()))
    }

    /// The `(name, version)` pairs still to ask OSV about (PKG-02: not those that failed lately).
    fn vuln_pairs_wanted(&mut self, eco: Eco, deps: &[Dep], force: bool) -> Vec<(String, String)> {
        let mut vuln_pairs: Vec<(String, String)> = Vec::new();
        if self.settings.vulns && eco.osv_name().is_some() {
            for d in deps {
                let versions = self
                    .versions
                    .get(&(eco, d.name.clone()))
                    .map(|c| c.versions.as_slice())
                    .unwrap_or(&[]);
                if let Some(b) = hints::resolved_version(eco, d, versions, self.settings.prerelease)
                {
                    let key = (d.name.clone(), b);
                    if force {
                        self.vuln_failed.remove(&key);
                    }
                    let backing_off = self
                        .vuln_failed
                        .get(&key)
                        .is_some_and(|t| t.elapsed() < VULN_RETRY);
                    if !self.vuln_checked.contains(&key)
                        && !backing_off
                        && !vuln_pairs.contains(&key)
                    {
                        vuln_pairs.push(key);
                    }
                }
            }
        }
        vuln_pairs
    }

    /// Records the answer of an OSV query; returns the error when a failure is new (worth telling the user).
    fn note_vulns(
        &mut self,
        pairs: Vec<(String, String)>,
        vulns: Result<Vec<Vec<String>>, PkgError>,
    ) -> Option<PkgError> {
        match vulns {
            Ok(v) => {
                for (pair, ids) in pairs.into_iter().zip(v) {
                    self.vuln_checked.insert(pair.clone());
                    self.vuln_failed.remove(&pair);
                    self.vulns.insert(pair, ids);
                }
                None
            }
            Err(e) => {
                let now = Instant::now();
                let first = pairs.iter().any(|p| !self.vuln_failed.contains_key(p));
                for pair in pairs {
                    self.vuln_failed.insert(pair, now);
                }
                first.then_some(e)
            }
        }
    }

    /// Fetches what the file's dependencies need (in the background), then renders.
    fn refresh(&mut self, ide: &mut Ide, app: &mut App, path: &Path, force: bool) {
        if !self.settings.hints {
            return;
        }
        let Some(kind) = ManifestKind::detect(path) else {
            return;
        };
        let Some((_, text)) = Self::editor_text(ide, app, path) else {
            return;
        };
        let eco = kind.eco();
        let deps = manifest::parse(kind, &text);
        let ttl = self.settings.ttl();
        let mut want: Vec<String> = Vec::new();
        for d in &deps {
            let stale = match self.versions.get(&(eco, d.name.clone())) {
                None => true,
                Some(c) => {
                    force
                        || c.at.elapsed()
                            > if c.failed {
                                Duration::from_secs(120)
                            } else {
                                ttl
                            }
                }
            };
            if stale && !want.contains(&d.name) && !d.req.trim().is_empty() {
                want.push(d.name.clone());
            }
        }
        let vuln_pairs = self.vuln_pairs_wanted(eco, &deps, force);
        if want.is_empty() && vuln_pairs.is_empty() {
            self.render(ide, app, path);
            return;
        }
        if !self.pending.insert(path.to_path_buf()) {
            return;
        }
        let (http, epoch, me, p) = (self.http(force), self.epoch, ide.me(), path.to_path_buf());
        let failures = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        par::spawn_ui(
            app,
            "pkg-check",
            move || {
                // PKG-08: a panic must still reach `checked`, which clears `pending`.
                let guarded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let reg = pkg::registry(eco);
                    let results = par::par_map_min(&want, 2, |name| {
                        use std::sync::atomic::Ordering::Relaxed;
                        // A dead network is noticed once, not once per dependency.
                        if failures.load(Relaxed) >= 3 {
                            return (name.clone(), Err(PkgError::Offline));
                        }
                        let r = reg.versions(&http, name);
                        if matches!(r, Err(PkgError::Network(_))) {
                            failures.fetch_add(1, Relaxed);
                        }
                        (name.clone(), r)
                    });
                    let vulns = if vuln_pairs.is_empty() {
                        Ok(Vec::new())
                    } else {
                        pkg::registry::osv_query(&http, eco, &vuln_pairs)
                    };
                    (results, vuln_pairs.clone(), vulns)
                }));
                guarded.unwrap_or_else(|_| {
                    (
                        Vec::new(),
                        vuln_pairs,
                        Err(PkgError::Parse("internal error".into())),
                    )
                })
            },
            move |app, (results, vuln_pairs, vulns)| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.with_feature::<PackagesFeature, _>(app, |f, ide, app| {
                        f.checked(ide, app, epoch, eco, &p, results, vuln_pairs, vulns)
                    });
                });
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn checked(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        epoch: u64,
        eco: Eco,
        path: &Path,
        results: Vec<(String, Result<Vec<VersionInfo>, PkgError>)>,
        pairs: Vec<(String, String)>,
        vulns: Result<Vec<Vec<String>>, PkgError>,
    ) {
        self.pending.remove(path);
        if epoch != self.epoch || !self.settings.hints {
            return;
        }
        for (name, r) in results {
            let (versions, failed) = match r {
                Ok(v) => (v, false),
                Err(_) => (Vec::new(), true),
            };
            // An old answer survives a failed refresh.
            if failed
                && self
                    .versions
                    .get(&(eco, name.clone()))
                    .is_some_and(|c| !c.versions.is_empty())
            {
                if let Some(c) = self.versions.get_mut(&(eco, name)) {
                    c.at = Instant::now();
                }
                continue;
            }
            self.versions.insert(
                (eco, name),
                Cached {
                    versions,
                    at: Instant::now(),
                    failed,
                },
            );
        }
        // Without a backoff the refresh below would ask again at once, forever (PKG-02).
        if let Some(e) = self.note_vulns(pairs, vulns)
            && !matches!(e, PkgError::Offline)
        {
            ide.set_status(app, format!("Vulnerability check failed (OSV.dev): {e}"));
        }
        self.refresh(ide, app, path, false);
    }

    fn render(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        if !self.settings.hints {
            return;
        }
        let Some(kind) = ManifestKind::detect(path) else {
            return;
        };
        let Some((editor, text)) = Self::editor_text(ide, app, path) else {
            return;
        };
        let eco = kind.eco();
        let deps = manifest::parse(kind, &text);
        let infos: HashMap<String, PkgInfo> = deps
            .iter()
            .filter_map(|d| {
                self.versions.get(&(eco, d.name.clone())).map(|c| {
                    (
                        d.name.clone(),
                        PkgInfo {
                            versions: c.versions.clone(),
                        },
                    )
                })
            })
            .collect();
        let st = self.files.entry(path.to_path_buf()).or_default();
        if kind == ManifestKind::CargoToml {
            let lock = path.with_file_name("Cargo.lock");
            let time = std::fs::metadata(&lock).and_then(|m| m.modified()).ok();
            if time != st.lock_time || st.locked.is_empty() {
                st.locked = std::fs::read_to_string(&lock)
                    .map(|t| hints::parse_cargo_lock(&t))
                    .unwrap_or_default();
                st.lock_time = time;
            }
        }
        let vulns = if self.settings.vulns {
            self.vulns.clone()
        } else {
            HashMap::new()
        };
        let computed = hints::compute(
            eco,
            &deps,
            &infos,
            &vulns,
            &st.locked,
            hints::Opts {
                prerelease: self.settings.prerelease,
            },
        );
        let ghost: Vec<GhostText> = ghost_lines(&computed)
            .into_iter()
            .map(|(line, text, tone)| GhostText {
                color: Some(tone_color(tone)),
                italic: true,
                ..GhostText::new(line, text)
            })
            .collect();
        st.hints = computed;
        self.rendered
            .insert(path.to_path_buf(), app[editor].version());
        ide.set_decorations(
            app,
            path,
            LAYER,
            Decorations {
                ghost,
                ..Default::default()
            },
        );
        self.update_status(ide, app);
    }

    fn update_status(&self, ide: &mut Ide, app: &mut App) {
        let text = match ide.active_path(app) {
            Some(p) if self.settings.hints && !self.dismissed.contains(&p) => {
                let n = self
                    .files
                    .get(&p)
                    .map_or(0, |s| s.hints.iter().filter(|h| h.updates()).count());
                if n == 0 {
                    String::new()
                } else {
                    format!(
                        "{n} package update{} available \u{2014} click to update all",
                        if n == 1 { "" } else { "s" }
                    )
                }
            }
            _ => String::new(),
        };
        ide.set_status_item(app, STATUS, text);
    }

    /// Hints off: the decorations go, the checks stop, answers in flight are dropped.
    fn clear_all(&mut self, ide: &mut Ide, app: &mut App) {
        self.epoch += 1;
        self.pending.clear();
        self.vuln_failed.clear();
        let paths: Vec<PathBuf> = self
            .files
            .keys()
            .cloned()
            .chain(manifests_open(ide))
            .collect();
        for p in paths {
            ide.set_decorations(app, &p, LAYER, Decorations::default());
        }
        self.files.clear();
        self.rendered.clear();
        ide.set_status_item(app, STATUS, "");
    }

    fn reload_settings(&mut self, ide: &mut Ide, app: &mut App) {
        let new = PkgSettings::from(&ide.settings.features);
        crate::network::set_offline(new.offline);
        let old = std::mem::replace(&mut self.settings, new);
        if !new.hints {
            if old.hints {
                self.clear_all(ide, app);
            }
            return;
        }
        if old != new {
            if old.vulns != new.vulns || old.prerelease != new.prerelease {
                self.files.clear();
            }
            if old.vulns != new.vulns || old.offline != new.offline {
                self.vuln_failed.clear();
            }
            for p in manifests_open(ide) {
                self.refresh(ide, app, &p, false);
            }
        }
    }

    /// Applies `edits` (requirement replacements) to the open manifest as one undoable edit.
    fn apply_edits(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        path: &Path,
        edits: &[(Dep, String)],
    ) -> bool {
        let Some((_, text)) = Self::editor_text(ide, app, path) else {
            return false;
        };
        // PKG-09: the hints may be older than the text; never write into a different line.
        let Some(kind) = ManifestKind::detect(path) else {
            return false;
        };
        let (edits, skipped) = manifest::revalidate_edits(kind, &text, edits);
        if skipped > 0 {
            ide.set_status(
                app,
                format!(
                    "The file changed: {skipped} update(s) were skipped. Hints are being refreshed."
                ),
            );
            self.refresh(ide, app, path, false);
        }
        if edits.is_empty() {
            return false;
        }
        let new = manifest::replace_reqs(&text, &edits);
        let ok = Self::apply_text(ide, app, path, &text, &new);
        if ok {
            self.render(ide, app, path);
        }
        ok
    }

    /// Replaces the changed lines of the manifest by the new ones (one undo step).
    pub(crate) fn apply_text(
        ide: &mut Ide,
        app: &mut App,
        path: &Path,
        old: &str,
        new: &str,
    ) -> bool {
        let Some(i) = ide.doc_index(path) else {
            return false;
        };
        let editor = ide.docs[i].editor;
        let Some((first, count, text)) = manifest::minimal_edit(old, new) else {
            return true;
        };
        let edit = if count == 0 {
            (
                TextRange::new(TextPos::new(first, 0), TextPos::new(first, 0)),
                format!("{text}\n"),
            )
        } else {
            let last = first + count - 1;
            let end = TextPos::new(last, app[editor].line_len(last));
            (TextRange::new(TextPos::new(first, 0), end), text)
        };
        app.with_taken_as::<CodeEdit, _>(editor.id(), |app, ed| ed.apply_edits(app, &[edit]))
            .unwrap_or(false)
    }

    fn update_all(&mut self, ide: &mut Ide, app: &mut App, path: &Path, compatible_only: bool) {
        let hints = self
            .files
            .get(path)
            .map(|s| s.hints.clone())
            .unwrap_or_default();
        let edits = update_all_edits(&hints, compatible_only);
        if edits.is_empty() {
            ide.set_status(app, "No package updates to apply in this file.");
            return;
        }
        let n = edits.len();
        if self.apply_edits(ide, app, path, &edits) {
            ide.set_status(
                app,
                format!(
                    "Updated {n} package{} in {} (unsaved; Ctrl+Z undoes it).",
                    if n == 1 { "" } else { "s" },
                    path.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                ),
            );
        }
    }

    fn manifest_path(ide: &Ide, app: &App) -> Option<PathBuf> {
        ide.active_path(app)
            .filter(|p| ManifestKind::detect(p).is_some())
    }

    /// Ctrl+1 in a manifest: the updates on the caret's line, and update all.
    fn quick_fix(&mut self, ide: &mut Ide, app: &mut App, path: &Path) -> bool {
        let Some((editor, _)) = Self::editor_text(ide, app, path) else {
            return false;
        };
        if !self.settings.hints {
            return false;
        }
        let line = app[editor].caret().line;
        let hints = self
            .files
            .get(path)
            .map(|s| s.hints.clone())
            .unwrap_or_default();
        let mut titles = Vec::new();
        let mut picks: Vec<Vec<(Dep, String)>> = Vec::new();
        for h in hints.iter().filter(|h| h.dep.line == line) {
            for a in &h.actions {
                titles.push(a.title.clone());
                picks.push(vec![(h.dep.clone(), a.new_req.clone())]);
            }
        }
        let n = hints.iter().filter(|h| h.updates()).count();
        if n > 0 {
            titles.push(format!("Update all {n} in this file (latest)"));
            picks.push(update_all_edits(&hints, false));
            if hints.iter().any(|h| {
                h.actions
                    .last()
                    .is_some_and(|a| a.title.contains("(major)"))
            }) {
                titles.push("Update all to the latest compatible (no major steps)".into());
                picks.push(update_all_edits(&hints, true));
            }
        }
        if titles.is_empty() {
            ide.set_status(app, "No package updates here.");
            return true;
        }
        if let Some(k) = quick_pick_dialog(app, "Quick Fix", "Choose an update", titles, false) {
            let edits = picks[k].clone();
            if !edits.is_empty() && self.apply_edits(ide, app, path, &edits) {
                ide.set_status(app, "Package updated (unsaved; Ctrl+Z undoes it).");
            }
        }
        true
    }

    /// A click on the hint at the end of `line`: its preferred update.
    fn hint_clicked(&mut self, ide: &mut Ide, app: &mut App, path: &Path, line: usize) {
        let Some(h) = self.files.get(path).and_then(|s| {
            s.hints
                .iter()
                .find(|h| h.dep.line == line && h.updates())
                .cloned()
        }) else {
            if let Some(h) = self
                .files
                .get(path)
                .and_then(|s| s.hints.iter().find(|h| h.dep.line == line).cloned())
            {
                ide.set_status(app, h.tooltip.replace(['*', '`'], ""));
            }
            return;
        };
        let a = h.actions[0].clone();
        if self.apply_edits(ide, app, path, &[(h.dep.clone(), a.new_req)]) {
            ide.set_status(app, format!("{} (unsaved; Ctrl+Z undoes it).", a.title));
        }
    }

    fn hover_markdown(&self, path: &Path, line: usize) -> Option<String> {
        let hs: Vec<&Hint> = self
            .files
            .get(path)?
            .hints
            .iter()
            .filter(|h| h.dep.line == line)
            .collect();
        if hs.is_empty() {
            return None;
        }
        let mut s = String::new();
        for h in hs {
            s.push_str(&h.tooltip);
            if h.updates() {
                s.push_str("\n\nClick the hint, press Ctrl+1 or use Packages: Update All.");
            }
            s.push_str("\n\n");
        }
        Some(s.trim().to_string())
    }
}

impl IdeFeature for PackagesFeature {
    fn id(&self) -> &'static str {
        "packages"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(ADD, "Add &Package...")
                .menu("&Project")
                .group(13),
            CommandSpec::new(CHECK, "Packages: Check for Updates Now"),
            CommandSpec::new(UPDATE_ALL, "Upgrade All &Dependencies in This File")
                .menu("&Project")
                .group(13),
            CommandSpec::new(UPDATE_ONE, "Packages: Update Dependency at Caret"),
            CommandSpec::new(ADD_MISSING, "Packages: Add Missing Crate to Manifest"),
            CommandSpec::new(DISMISS, "Packages: Hide Update Notice"),
        ]
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: STATUS,
            width: 40,
        }]
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::new(PackagesOptions::default())]
    }

    fn setup(&mut self, ide: &mut Ide, _app: &mut App) {
        self.settings = PkgSettings::from(&ide.settings.features);
        crate::network::set_offline(self.settings.offline);
    }

    fn status_clicked(&mut self, ide: &mut Ide, app: &mut App, _id: &str) {
        if let Some(p) = Self::manifest_path(ide, app) {
            self.update_all(ide, app, &p, false);
        }
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            ADD => dialog::add_package(ide, app),
            CHECK => {
                if !self.settings.hints {
                    ide.set_status(
                        app,
                        "Newer-version hints are off (Tools > Options > Packages).",
                    );
                    return;
                }
                if self.settings.offline {
                    ide.set_status(app, "Offline mode is on: only cached answers are used (Tools > Options > Packages).");
                }
                let open = manifests_open(ide);
                if open.is_empty() {
                    ide.set_status(app, "Open a manifest (Cargo.toml, package.json, pyproject.toml, go.mod, vcpkg.json...) to check its packages.");
                }
                self.dismissed.clear();
                for p in open {
                    self.refresh(ide, app, &p, true);
                }
            }
            UPDATE_ALL => match Self::manifest_path(ide, app) {
                Some(p) => self.update_all(ide, app, &p, false),
                None => ide.set_status(app, "Update All works in a manifest tab."),
            },
            UPDATE_ONE => match Self::manifest_path(ide, app) {
                Some(p) => {
                    let line = ide.active_editor(app).map_or(0, |e| app[e].caret().line);
                    self.hint_clicked(ide, app, &p, line);
                }
                None => ide.set_status(app, "Update Dependency works in a manifest tab."),
            },
            ADD_MISSING => ide.add_missing_crates_command(app),
            DISMISS => {
                if let Some(p) = Self::manifest_path(ide, app) {
                    self.dismissed.insert(p);
                    self.update_status(ide, app);
                }
            }
            _ => {}
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::SettingsChanged | IdeEvent::SettingsFileAttached => {
                self.reload_settings(ide, app)
            }
            IdeEvent::FileOpened { path, .. } | IdeEvent::FileSaved(path)
                if ManifestKind::detect(path).is_some() =>
            {
                let p = path.to_path_buf();
                self.refresh(ide, app, &p, false);
            }
            IdeEvent::FileClosed(path) => {
                self.files.remove(*path);
                self.rendered.remove(*path);
            }
            IdeEvent::ActiveFileChanged(_) => self.update_status(ide, app),
            IdeEvent::GhostClicked { path, line } if ManifestKind::detect(path).is_some() => {
                let p = path.to_path_buf();
                self.hint_clicked(ide, app, &p, *line);
            }
            IdeEvent::ProjectClosed(_) => {
                self.files.clear();
                self.rendered.clear();
                self.dismissed.clear();
                ide.set_status_item(app, STATUS, "");
            }
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        if !self.settings.hints || self.last_idle.elapsed() < Duration::from_millis(400) {
            return;
        }
        self.last_idle = Instant::now();
        // The hints follow edits to the active manifest, a moment after typing stops.
        if let Some(p) = Self::manifest_path(ide, app)
            && let Some(i) = ide.doc_index(&p)
        {
            let v = app[ide.docs[i].editor].version();
            match &self.seen {
                Some((sp, sv, _)) if *sp == p && *sv == v => {}
                _ => self.seen = Some((p.clone(), v, Instant::now())),
            }
            if let Some((_, _, since)) = &self.seen
                && since.elapsed() > Duration::from_millis(700)
                && self.rendered.get(&p) != Some(&v)
            {
                self.refresh(ide, app, &p, false);
            }
        }
        // Left open for hours: asked again after the check interval.
        if self.last_sweep.elapsed() > self.settings.ttl() {
            self.last_sweep = Instant::now();
            for p in manifests_open(ide) {
                self.refresh(ide, app, &p, false);
            }
        }
    }
}

// ---- completion, quick fix and hover in manifests (called from lsp.rs) -------------------------

impl Ide {
    /// Ctrl+1 in a package manifest; `false` when the file is not one.
    pub fn pkg_quick_fix(&mut self, app: &mut App) -> bool {
        let Some(path) = self.active_path(app) else {
            return false;
        };
        if ManifestKind::detect(&path).is_none() {
            return false;
        }
        self.with_feature::<PackagesFeature, _>(app, |f, ide, app| f.quick_fix(ide, app, &path))
            .unwrap_or(false)
    }

    /// Hover over a dependency line with a hint; `false` when there is nothing to say.
    pub fn pkg_hover(&mut self, app: &mut App, editor: ComponentId, pos: TextPos) -> bool {
        let Some(i) = self.doc_of_editor(editor) else {
            return false;
        };
        let path = self.docs[i].path.clone();
        if ManifestKind::detect(&path).is_none() {
            return false;
        }
        let md = self
            .feature::<PackagesFeature>()
            .and_then(|f| f.hover_markdown(&path, pos.line));
        match md {
            Some(md) => {
                app[self.docs[i].editor].show_hover(pos, &md);
                true
            }
            None => false,
        }
    }

    /// Completion inside a package manifest other than Cargo.toml (that one is `crates.rs`); `true` when handled.
    pub fn pkg_complete(&mut self, app: &mut App, editor: ComponentId, manual: bool) -> bool {
        let Some(i) = self.doc_of_editor(editor) else {
            return false;
        };
        let path = self.docs[i].path.clone();
        match ManifestKind::detect(&path) {
            Some(ManifestKind::CargoToml) | None => false,
            Some(kind) => {
                self.with_feature::<PackagesFeature, _>(app, |f, ide, app| {
                    f.complete(ide, app, editor, kind, manual)
                });
                true
            }
        }
    }
}

impl PackagesFeature {
    fn complete(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        editor: ComponentId,
        kind: ManifestKind,
        manual: bool,
    ) {
        let Some(i) = ide.doc_of_editor(editor) else {
            return;
        };
        let e = &app[ide.docs[i].editor];
        let lines: Vec<String> = (0..e.line_count()).map(|l| e.line_text(l)).collect();
        let pos = e.caret();
        let eco = kind.eco();
        let Some(spot) = manifest::spot(kind, &lines, pos.line, pos.col) else {
            return;
        };
        // Cached: shown at once.
        if self.show(app, editor, kind, &spot, &lines, pos) {
            return;
        }
        let n = self
            .lookup
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        let current = self.lookup.clone();
        let (http, me) = (self.http(false), ide.me());
        match spot {
            Spot::Name { prefix, .. } => {
                if prefix.chars().count() < 2 && !(manual && !prefix.is_empty()) {
                    return;
                }
                par::spawn_ui(
                    app,
                    "pkg-search",
                    move || {
                        // Typing on starts a newer lookup: only the last one is made.
                        std::thread::sleep(Duration::from_millis(180));
                        if current.load(std::sync::atomic::Ordering::SeqCst) != n {
                            return None;
                        }
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            (prefix.clone(), pkg::registry(eco).search(&http, &prefix, 0))
                        }))
                        .ok()
                    },
                    move |app, r| {
                        let Some((q, r)) = r else { return };
                        app.with_taken_as::<Ide, _>(me, |app, ide| {
                            ide.with_feature::<PackagesFeature, _>(app, |f, ide, app| {
                                if let Ok(hits) = r {
                                    f.search_cache.insert((eco, q), hits);
                                } else if !f.settings.offline {
                                    ide.set_status(
                                        app,
                                        "The package registry could not be reached.",
                                    );
                                }
                                f.reshow(ide, app, editor, kind);
                            });
                        });
                    },
                );
            }
            Spot::Version { name, .. } => {
                par::spawn_ui(
                    app,
                    "pkg-versions",
                    move || {
                        let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let reg = pkg::registry(eco);
                            let v = reg.versions(&http, &name);
                            let d = reg.details(&http, &name, None).ok();
                            (v, d)
                        }));
                        match got {
                            Ok((v, d)) => (name, v, d),
                            Err(_) => (name, Err(PkgError::Parse("internal error".into())), None),
                        }
                    },
                    move |app, (name, v, d)| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| {
                            ide.with_feature::<PackagesFeature, _>(app, |f, ide, app| {
                                match v {
                                    Ok(v) => {
                                        f.versions.insert(
                                            (eco, name.clone()),
                                            Cached {
                                                versions: v,
                                                at: Instant::now(),
                                                failed: false,
                                            },
                                        );
                                    }
                                    Err(_) if !f.settings.offline => ide.set_status(
                                        app,
                                        "The package registry could not be reached.",
                                    ),
                                    Err(_) => {}
                                }
                                if let Some(d) = d {
                                    f.details.insert((eco, name), d);
                                }
                                f.reshow(ide, app, editor, kind);
                            });
                        });
                    },
                );
            }
        }
    }

    fn reshow(&mut self, ide: &mut Ide, app: &mut App, editor: ComponentId, kind: ManifestKind) {
        let Some(i) = ide.doc_of_editor(editor) else {
            return;
        };
        let e = &app[ide.docs[i].editor];
        let lines: Vec<String> = (0..e.line_count()).map(|l| e.line_text(l)).collect();
        let pos = e.caret();
        if let Some(spot) = manifest::spot(kind, &lines, pos.line, pos.col) {
            self.show(app, editor, kind, &spot, &lines, pos);
        }
    }

    /// Shows the cached answer for `spot`; `false` when it is not cached.
    fn show(
        &self,
        app: &mut App,
        editor: ComponentId,
        kind: ManifestKind,
        spot: &Spot,
        lines: &[String],
        pos: TextPos,
    ) -> bool {
        let eco = kind.eco();
        let rest_empty = lines.get(pos.line).is_some_and(|l| {
            l.chars()
                .skip(pos.col)
                .all(|c| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ']'))
        });
        let entries: Vec<CompletionEntry>;
        let at;
        match spot {
            Spot::Name { prefix, col } => {
                // The newest cached search whose query the typed text extends.
                let q = prefix.to_ascii_lowercase();
                let Some(hits) = (1..=q.len())
                    .rev()
                    .filter_map(|n| q.get(..n))
                    .find_map(|p| self.search_cache.get(&(eco, p.to_string())))
                else {
                    return false;
                };
                at = *col;
                entries = hits
                    .iter()
                    .enumerate()
                    .map(|(n, h)| {
                        let mut e =
                            CompletionEntry::new(h.name.clone(), CompletionEntryKind::Module);
                        if !h.version.is_empty() {
                            e.detail = Some(h.version.clone());
                            e.label_detail = Some(format!(" {}", h.version));
                        }
                        let mut doc = h.description.clone();
                        let facts: Vec<String> = [
                            h.downloads
                                .map(|d| format!("{} downloads", pkg::format_count(d))),
                            h.license.clone(),
                        ]
                        .into_iter()
                        .flatten()
                        .collect();
                        if !facts.is_empty() {
                            doc = format!("{doc}\n\n{}", facts.join(" \u{00B7} "));
                        }
                        e.documentation = (!doc.trim().is_empty()).then_some(doc);
                        if kind == ManifestKind::ConanTxt && rest_empty && !h.version.is_empty() {
                            e.insert_text = format!("{}/{}", h.name, h.version);
                        }
                        e.sort_text = Some(format!("{n:03}"));
                        e
                    })
                    .collect();
            }
            Spot::Version { name, prefix, col } => {
                let Some(c) = self.versions.get(&(eco, name.clone())) else {
                    return false;
                };
                let det = self.details.get(&(eco, name.clone()));
                let latest = pkg::newest(eco, &c.versions, self.settings.prerelease, |_| true)
                    .map(|v| v.version.clone());
                at = *col;
                let style = |v: &str| -> String {
                    match (eco, kind) {
                        // Keep the operator the user typed (`>=`, `~=`) out of the way: the list is of whole requirements.
                        (Eco::Npm, _) => v.to_string(),
                        _ => v.to_string(),
                    }
                };
                let mut out: Vec<CompletionEntry> = Vec::new();
                if eco == Eco::Npm
                    && let Some(l) = &latest
                {
                    for (op, what) in [
                        ("^", "compatible with this major"),
                        ("~", "patch updates only"),
                    ] {
                        let mut e =
                            CompletionEntry::new(format!("{op}{l}"), CompletionEntryKind::Value);
                        e.detail = Some(what.into());
                        e.sort_text = Some(format!("{:03}", out.len()));
                        out.push(e);
                    }
                }
                for v in c.versions.iter().take(80) {
                    let mut e = CompletionEntry::new(style(&v.version), CompletionEntryKind::Value);
                    e.sort_text = Some(format!("{:03}", out.len()));
                    let mut notes = Vec::new();
                    if latest.as_deref() == Some(v.version.as_str()) {
                        notes.push("latest".to_string());
                    }
                    if v.yanked {
                        notes.push("yanked".into());
                        e.deprecated = true;
                    }
                    if let Some(d) = &v.deprecated {
                        notes.push(format!("deprecated: {d}"));
                        e.deprecated = true;
                    }
                    if pkg::version::is_prerelease(eco, &v.version) {
                        notes.push("pre-release".into());
                    }
                    if let Some(p) = &v.published {
                        notes.push(p.split('T').next().unwrap_or(p).to_string());
                    }
                    e.detail = (!notes.is_empty()).then(|| notes.join(", "));
                    if latest.as_deref() == Some(v.version.as_str()) {
                        e.documentation = det.map(Details::markdown);
                        e.preselect = prefix.is_empty();
                    }
                    out.push(e);
                }
                entries = out;
            }
        }
        match app.get_mut::<CodeEdit>(editor) {
            Some(ed) => {
                ed.show_completions(TextPos::new(pos.line, at), entries);
                true
            }
            None => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pkg::manifest::parse;

    #[test]
    fn settings_round_trip_and_defaults() {
        let d = PkgSettings::from(&FeatureSettings::default());
        assert_eq!(d, PkgSettings::default());
        assert!(d.hints && !d.prerelease && !d.vulns && !d.offline && d.hours == 6);
        let mut v = FeatureSettings::default();
        PkgSettings {
            hints: false,
            prerelease: true,
            hours: 12,
            vulns: true,
            offline: true,
        }
        .store(&mut v);
        let s = PkgSettings::from(&v);
        assert_eq!(
            s,
            PkgSettings {
                hints: false,
                prerelease: true,
                hours: 12,
                vulns: true,
                offline: true
            }
        );
        // Back to the defaults leaves nothing in the file.
        PkgSettings::default().store(&mut v);
        assert!(v.0.is_empty(), "{:?}", v.0);
        // Junk falls back to the defaults.
        let mut v = FeatureSettings::default();
        v.set(SET_HOURS, "0");
        assert_eq!(PkgSettings::from(&v).hours, 6);
        assert_eq!(PkgSettings::default().ttl(), Duration::from_secs(6 * 3600));
    }

    // Ticket id of the original fix: pkg02
    #[test]
    fn a_failed_vulnerability_query_is_not_repeated_until_an_explicit_refresh() {
        let mut f = PackagesFeature::default();
        f.settings.vulns = true;
        let toml = "[dependencies]\na = \"=1.0.0\"\n";
        let deps = parse(ManifestKind::CargoToml, toml);
        f.versions.insert(
            (Eco::Crates, "a".into()),
            Cached {
                versions: vec![VersionInfo {
                    version: "1.0.0".into(),
                    ..Default::default()
                }],
                at: Instant::now(),
                failed: false,
            },
        );
        let pairs = f.vuln_pairs_wanted(Eco::Crates, &deps, false);
        assert_eq!(pairs.len(), 1);
        assert!(f.note_vulns(pairs, Err(PkgError::Status(400))).is_some());
        // The same refresh again asks nothing (no second worker, no second POST).
        assert!(f.vuln_pairs_wanted(Eco::Crates, &deps, false).is_empty());
        // An explicit refresh tries again; a success is recorded and stays quiet.
        let pairs = f.vuln_pairs_wanted(Eco::Crates, &deps, true);
        assert_eq!(pairs.len(), 1);
        assert!(f.note_vulns(pairs, Ok(vec![vec![]])).is_none());
        assert!(f.vuln_pairs_wanted(Eco::Crates, &deps, false).is_empty());
        assert!(f.vuln_failed.is_empty());
    }

    #[test]
    fn ghost_lines_and_update_all() {
        let toml = "[dependencies]\na = \"=1.0.0\"\nb = \"=2.0.0\"\nc = \"3\"\n";
        let deps = parse(ManifestKind::CargoToml, toml);
        let mk = |v: &[&str]| PkgInfo {
            versions: v
                .iter()
                .map(|s| VersionInfo {
                    version: s.to_string(),
                    ..Default::default()
                })
                .collect(),
        };
        let infos: HashMap<String, PkgInfo> = [
            ("a".to_string(), mk(&["1.0.0", "1.1.0"])),
            ("b".to_string(), mk(&["2.0.0", "2.5.0", "3.0.0"])),
            ("c".to_string(), mk(&["3.0.0", "3.4.0"])),
        ]
        .into_iter()
        .collect();
        let h = hints::compute(
            Eco::Crates,
            &deps,
            &infos,
            &HashMap::new(),
            &HashMap::new(),
            hints::Opts::default(),
        );
        // c = "3" already allows 3.4.0: no hint.
        assert_eq!(h.len(), 2);
        let g = ghost_lines(&h);
        assert_eq!(
            g.iter().map(|x| (x.0, x.2)).collect::<Vec<_>>(),
            vec![(1, 1), (2, 1)]
        );
        assert!(g[0].1.contains("1.1.0 available"));
        let all = update_all_edits(&h, false);
        let out = manifest::replace_reqs(toml, &all);
        assert!(
            out.contains("a = \"=1.1.0\"") && out.contains("b = \"=3.0.0\""),
            "{out}"
        );
        let compat = update_all_edits(&h, true);
        let out = manifest::replace_reqs(toml, &compat);
        assert!(
            out.contains("a = \"=1.1.0\"") && out.contains("b = \"=2.5.0\""),
            "{out}"
        );
        // Turning the hints off needs no hints to draw.
        assert!(ghost_lines(&[]).is_empty());
    }
}
