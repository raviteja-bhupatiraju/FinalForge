//! Project > Add Package...: search a registry, pick a version, see the
//! change to the manifest as a diff, and apply it as one undoable edit (or
//! run the ecosystem's own tool).  One dialog for every language the project
//! has a manifest for; each shows only the options that make sense for it.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::*;
use crate::pkg::SearchKind;
use crate::pkg::manifest::AddSpec;
use ccl::stdctrls::{CheckBox, Label};

#[derive(Clone, Debug)]
pub struct Target {
    eco: Eco,
    kind: ManifestKind,
    path: PathBuf,
    /// The manifest's text when the dialog opened (the editor's, else the file's).
    text: String,
}

#[derive(Default)]
struct Dlg {
    eco_index: usize,
    hits: Vec<PackageHit>,
    name: String,
    versions: Vec<VersionInfo>,
    details: Option<Details>,
    search_gen: u64,
    select_gen: u64,
    /// The choices of the target box.
    sections: Vec<String>,
}

#[derive(Clone, Copy)]
struct Ctl {
    lang: ComponentId,
    manifest: ComponentId,
    search: ComponentId,
    list: ComponentId,
    status: ComponentId,
    version: ComponentId,
    req: ComponentId,
    target_label: ComponentId,
    target: ComponentId,
    feat_label: ComponentId,
    feat: ComponentId,
    run: ComponentId,
    preview: ComponentId,
}

pub struct Ctx {
    c: Ctl,
    sh: Mutex<Dlg>,
    targets: Vec<Target>,
    settings: PkgSettings,
}

/// The requirement text a new dependency gets for `version`.
pub fn default_req(eco: Eco, version: &str) -> String {
    match eco {
        Eco::Npm => format!("^{version}"),
        Eco::PyPI => format!(">={version}"),
        // vcpkg: the name alone (the baseline decides); `version>=` is typed when wanted.
        Eco::Vcpkg => String::new(),
        _ => version.to_string(),
    }
}

/// The sections a manifest offers for `eco`.
pub fn sections_for(t: &Target) -> Vec<String> {
    let own = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    match t.kind {
        ManifestKind::CargoToml => own(&["dependencies", "dev-dependencies", "build-dependencies"]),
        ManifestKind::PackageJson => own(&[
            "dependencies",
            "devDependencies",
            "peerDependencies",
            "optionalDependencies",
        ]),
        ManifestKind::PyProject => {
            let mut s = own(&["dependencies"]);
            for d in manifest::parse(t.kind, &t.text) {
                if !s.contains(&d.section) && d.section != "pypi-dependencies" {
                    s.push(d.section);
                }
            }
            if !s.iter().any(|x| x == "group:dev") {
                s.push("group:dev".into());
            }
            s
        }
        _ => own(&["dependencies"]),
    }
}

pub fn section_caption(s: &str) -> String {
    match s {
        s if s.starts_with("extra:") => format!("optional extra \"{}\"", &s[6..]),
        s if s.starts_with("group:") => format!("group \"{}\" (dev tools)", &s[6..]),
        s => s.to_string(),
    }
}

/// The manifests of the project, one per language.
pub fn find_targets(ide: &Ide, app: &App) -> Vec<Target> {
    let Some(root) = ide.project_root.clone().or_else(|| {
        ide.active_path(app)
            .and_then(|p| p.parent().map(Path::to_path_buf))
    }) else {
        return Vec::new();
    };
    // The active file's folders up to the root first (a member crate's own Cargo.toml), then the root.
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(a) = ide.active_path(app) {
        let mut d = a.parent().map(Path::to_path_buf);
        while let Some(x) = d {
            if !crate::debug::adapters::is_inside(&x, &root) {
                break;
            }
            dirs.push(x.clone());
            d = x.parent().map(Path::to_path_buf);
        }
    }
    if !dirs.contains(&root) {
        dirs.push(root);
    }
    let mut out = Vec::new();
    for eco in Eco::ALL {
        'eco: for dir in &dirs {
            for name in ManifestKind::file_names(eco) {
                let p = dir.join(name);
                if p.is_file() {
                    let Some(kind) = ManifestKind::detect(&p) else {
                        continue;
                    };
                    // A requirements.txt is a list of pins; pyproject.toml first.
                    let text = PackagesFeature::editor_text(ide, app, &p)
                        .map(|(_, t)| t)
                        .or_else(|| std::fs::read_to_string(&p).ok())
                        .unwrap_or_default();
                    out.push(Target {
                        eco,
                        kind,
                        path: p,
                        text,
                    });
                    break 'eco;
                }
            }
        }
    }
    out
}

pub fn default_target(ide: &Ide, app: &App, targets: &[Target]) -> usize {
    let Some(p) = ide.active_path(app) else {
        return 0;
    };
    if let Some(k) = ManifestKind::detect(&p)
        && let Some(i) = targets.iter().position(|t| t.eco == k.eco())
    {
        return i;
    }
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let want = match ext.as_str() {
        "rs" => Some(Eco::Crates),
        "js" | "ts" | "jsx" | "tsx" | "mjs" | "vue" | "svelte" => Some(Eco::Npm),
        "py" | "pyi" => Some(Eco::PyPI),
        "go" => Some(Eco::Go),
        "c" | "cc" | "cpp" | "cxx" | "h" | "hpp" => Some(Eco::Vcpkg),
        _ => None,
    };
    want.and_then(|e| targets.iter().position(|t| t.eco == e))
        .unwrap_or(0)
}

pub fn label(app: &mut App, form: ComponentId, text: &str, x: i32, y: i32, w: i32) -> ComponentId {
    let l = app.create_control::<Label>(Some(form), form);
    app[l].set_caption(text);
    app[l].ctl.set_bounds(x, y, w, 20);
    l.id()
}

pub fn set_caption(app: &mut App, id: ComponentId, text: &str) {
    if let Some(l) = app.get_mut::<Label>(id) {
        l.set_caption(text);
    }
}

pub fn vis_label(app: &mut App, id: ComponentId, on: bool) {
    if let Some(c) = app.get_mut::<Label>(id) {
        c.ctl.set_visible(on);
    }
}

pub fn vis_edit(app: &mut App, id: ComponentId, on: bool) {
    if let Some(c) = app.get_mut::<Edit>(id) {
        c.ctl.set_visible(on);
    }
}

pub fn vis_combo(app: &mut App, id: ComponentId, on: bool) {
    if let Some(c) = app.get_mut::<ComboBox>(id) {
        c.ctl.set_visible(on);
    }
}

pub fn edit_text(app: &App, id: ComponentId) -> String {
    if let Some(s) = app.get::<ccl::searchbox::SearchBox>(id) {
        return s.text();
    }
    app.get::<Edit>(id)
        .map(|e| e.text().to_string())
        .unwrap_or_default()
}

pub fn combo_index(app: &App, id: ComponentId) -> usize {
    app.get::<ComboBox>(id)
        .map_or(0, |c| c.item_index().max(0) as usize)
}

pub fn set_combo(app: &mut App, id: ComponentId, items: Vec<String>, at: i32) {
    if let Some(c) = app.get_mut::<ComboBox>(id) {
        c.items_mut().set_from_vec(items);
        c.set_item_index(at);
    }
}

/// The spec the controls describe.
pub fn spec_of(app: &App, cx: &Ctx) -> Option<AddSpec> {
    let name = cx.sh.lock().ok()?.name.clone();
    if name.is_empty() {
        return None;
    }
    let sh = cx.sh.lock().ok()?;
    let section = sh
        .sections
        .get(combo_index(app, cx.c.target))
        .cloned()
        .unwrap_or_else(|| "dependencies".into());
    let features = edit_text(app, cx.c.feat)
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    Some(AddSpec {
        name,
        req: edit_text(app, cx.c.req).trim().to_string(),
        section,
        features,
    })
}

pub fn target_of<'a>(app: &App, cx: &'a Ctx) -> &'a Target {
    let i = cx.sh.lock().map_or(0, |s| s.eco_index);
    let _ = app;
    &cx.targets[i.min(cx.targets.len() - 1)]
}

pub fn update_preview(app: &mut App, cx: &Arc<Ctx>) {
    let t = target_of(app, cx).clone();
    let text = match spec_of(app, cx) {
        None => "Search for a package and choose it from the list.".to_string(),
        Some(spec) => {
            if app.get::<CheckBox>(cx.c.run).is_some_and(|c| c.checked()) {
                match manifest::tool_command(t.kind, &spec) {
                    Some((prog, args)) => format!(
                        "Will run in {}:\n\n  {prog} {}\n\nThe tool edits the manifest (and the lock file) itself.",
                        t.path
                            .parent()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default(),
                        args.join(" ")
                    ),
                    None => {
                        "There is no command line tool for this manifest: untick \"Run the tool\"."
                            .to_string()
                    }
                }
            } else {
                match manifest::add_dependency(t.kind, &t.text, &spec) {
                    Ok(new) => format!(
                        "{}\n{}",
                        t.path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        manifest::diff_preview(&t.text, &new)
                    ),
                    Err(e) => format!("Cannot edit {}: {e}", t.path.display()),
                }
            }
        }
    };
    if let Some(m) = app.get_mut::<Memo>(cx.c.preview) {
        m.set_text(&text);
    }
}

/// Shows the options the current language has.
pub fn set_eco(app: &mut App, cx: &Arc<Ctx>, index: usize) {
    let t = cx.targets[index].clone();
    let sections = sections_for(&t);
    if let Ok(mut s) = cx.sh.lock() {
        s.eco_index = index;
        s.hits.clear();
        s.versions.clear();
        s.details = None;
        s.name.clear();
        s.sections = sections.clone();
    }
    set_caption(app, cx.c.manifest, &t.path.display().to_string());
    set_combo(
        app,
        cx.c.target,
        sections.iter().map(|s| section_caption(s)).collect(),
        0,
    );
    let has_target = sections.len() > 1;
    let (feat_caption, has_feat) = match t.eco {
        Eco::Crates => ("Cargo features (comma separated):", true),
        Eco::PyPI => (
            "Extras to install (comma separated):",
            t.kind == ManifestKind::PyProject || t.kind == ManifestKind::Requirements,
        ),
        Eco::Vcpkg => ("vcpkg features (comma separated):", true),
        _ => ("", false),
    };
    set_caption(
        app,
        cx.c.target_label,
        match t.eco {
            Eco::Crates => "Add to:",
            Eco::Npm => "Add to:",
            _ => "Group:",
        },
    );
    vis_label(app, cx.c.target_label, has_target);
    vis_combo(app, cx.c.target, has_target);
    set_caption(app, cx.c.feat_label, feat_caption);
    vis_label(app, cx.c.feat_label, has_feat);
    vis_edit(app, cx.c.feat, has_feat);
    if let Some(e) = app.get_mut::<Edit>(cx.c.feat) {
        e.set_text("");
    }
    if let Some(e) = app.get_mut::<Edit>(cx.c.req) {
        e.set_text("");
    }
    let tool = match manifest::tool_command(
        t.kind,
        &AddSpec {
            name: "x".into(),
            ..Default::default()
        },
    ) {
        Some((p, _)) => format!("Run {p} instead of editing the file"),
        None => String::new(),
    };
    if let Some(c) = app.get_mut::<CheckBox>(cx.c.run) {
        c.set_caption(&tool);
        c.set_checked(false);
        c.ctl.set_visible(!tool.is_empty());
    }
    let hint = match pkg::registry(t.eco).search_kind() {
        SearchKind::Full => "Type to search the registry",
        SearchKind::Names => {
            "Type part of a name (searches the most used packages; an exact name is looked up)"
        }
        SearchKind::Exact => {
            "Type the full module path (Go has no search service), e.g. github.com/gorilla/mux"
        }
    };
    if let Some(e) = app.get_mut::<ccl::searchbox::SearchBox>(cx.c.search) {
        e.set_text_hint(hint);
        e.set_text("");
    }
    if let Some(l) = app.get_mut::<ListBox>(cx.c.list) {
        l.items_mut().set_from_vec(Vec::new());
    }
    set_combo(app, cx.c.version, Vec::new(), -1);
    set_caption(app, cx.c.status, hint);
    update_preview(app, cx);
}

pub fn hit_row(h: &PackageHit) -> String {
    let mut s = format!("{}  {}", h.name, h.version);
    if let Some(d) = h.downloads {
        s.push_str(&format!("   \u{2193}{}", pkg::format_count(d)));
    }
    if let Some(l) = &h.license {
        s.push_str(&format!("   {l}"));
    }
    if h.yanked {
        s.push_str("   [yanked]");
    }
    if h.deprecated {
        s.push_str("   [deprecated]");
    }
    if !h.description.is_empty() {
        s.push_str(&format!(
            "   \u{2014} {}",
            h.description.lines().next().unwrap_or("")
        ));
    }
    s
}

pub fn start_search(app: &mut App, cx: &Arc<Ctx>) {
    let query = edit_text(app, cx.c.search).trim().to_string();
    let t = target_of(app, cx).clone();
    let g = {
        let Ok(mut s) = cx.sh.lock() else { return };
        s.search_gen += 1;
        s.search_gen
    };
    if query.is_empty() {
        return;
    }
    set_caption(app, cx.c.status, "Searching...");
    let (cx2, http) = (cx.clone(), cx.settings.http(false));
    par::spawn_ui(
        app,
        "pkg-dialog-search",
        {
            let cx = cx.clone();
            move || {
                // Typing on starts a newer search: only the last one is made.
                std::thread::sleep(Duration::from_millis(250));
                if cx.sh.lock().map_or(true, |s| s.search_gen != g) {
                    return None;
                }
                Some(pkg::registry(t.eco).search(&http, &query, 0))
            }
        },
        move |app, r| {
            let Some(r) = r else { return };
            if cx2.sh.lock().map_or(true, |s| s.search_gen != g) {
                return;
            }
            match r {
                Ok(hits) => {
                    let rows: Vec<String> = hits.iter().map(hit_row).collect();
                    let n = rows.len();
                    if let Ok(mut s) = cx2.sh.lock() {
                        s.hits = hits;
                    }
                    if let Some(l) = app.get_mut::<ListBox>(cx2.c.list) {
                        l.items_mut().set_from_vec(rows);
                        l.set_item_index(if n > 0 { 0 } else { -1 });
                    }
                    set_caption(
                        app,
                        cx2.c.status,
                        &if n == 0 {
                            "No package found.".to_string()
                        } else {
                            format!("{n} found. Choose one, then a version.")
                        },
                    );
                    if n > 0 {
                        select_hit(app, &cx2);
                    }
                }
                Err(e) => set_caption(
                    app,
                    cx2.c.status,
                    &format!(
                        "Search failed: {e}{}",
                        if cx2.settings.offline {
                            " (offline mode is on)"
                        } else {
                            ""
                        }
                    ),
                ),
            }
        },
    );
}

pub fn select_hit(app: &mut App, cx: &Arc<Ctx>) {
    let i = app.get::<ListBox>(cx.c.list).map_or(-1, |l| l.item_index());
    let (name, g) = {
        let Ok(mut s) = cx.sh.lock() else { return };
        let Some(h) = (i >= 0).then(|| s.hits.get(i as usize).cloned()).flatten() else {
            return;
        };
        s.name = h.name.clone();
        s.select_gen += 1;
        (h.name, s.select_gen)
    };
    let t = target_of(app, cx).clone();
    set_caption(app, cx.c.status, &format!("Loading {name}..."));
    update_preview(app, cx);
    let (cx2, http) = (cx.clone(), cx.settings.http(false));
    let n2 = name.clone();
    par::spawn_ui(
        app,
        "pkg-dialog-versions",
        move || {
            let reg = pkg::registry(t.eco);
            (
                reg.versions(&http, &name),
                reg.details(&http, &name, None).ok(),
            )
        },
        move |app, (versions, details)| {
            if cx2.sh.lock().map_or(true, |s| s.select_gen != g) {
                return;
            }
            let eco = target_of(app, &cx2).eco;
            let versions = match versions {
                Ok(v) => v,
                Err(e) => {
                    set_caption(
                        app,
                        cx2.c.status,
                        &format!("Could not load the versions of {n2}: {e}"),
                    );
                    return;
                }
            };
            let latest = pkg::newest(eco, &versions, cx2.settings.prerelease, |_| true)
                .map(|v| v.version.clone());
            let mut items = vec![format!(
                "latest ({})",
                latest.clone().unwrap_or_else(|| "none".into())
            )];
            for v in versions.iter().take(60) {
                let mut s = v.version.clone();
                if v.yanked {
                    s.push_str("  [yanked]");
                } else if v.deprecated.is_some() {
                    s.push_str("  [deprecated]");
                } else if pkg::version::is_prerelease(eco, &v.version) {
                    s.push_str("  [pre-release]");
                }
                items.push(s);
            }
            let note = details.as_ref().map(|d| {
                let mut parts = vec![d.description.clone()];
                if !d.features.is_empty() {
                    parts.push(format!(
                        "features/extras: {}",
                        d.features
                            .iter()
                            .take(14)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                parts.retain(|p| !p.is_empty());
                parts.join(" | ")
            });
            if let Ok(mut s) = cx2.sh.lock() {
                s.versions = versions;
                s.details = details;
            }
            set_combo(app, cx2.c.version, items, 0);
            if let Some(e) = app.get_mut::<Edit>(cx2.c.req) {
                e.set_text(latest.map(|l| default_req(eco, &l)).unwrap_or_default());
            }
            set_caption(app, cx2.c.status, &note.unwrap_or_else(|| n2.clone()));
            update_preview(app, &cx2);
        },
    );
}

pub fn version_chosen(app: &mut App, cx: &Arc<Ctx>) {
    let i = combo_index(app, cx.c.version);
    let eco = target_of(app, cx).eco;
    let v = {
        let Ok(s) = cx.sh.lock() else { return };
        if i == 0 {
            pkg::newest(eco, &s.versions, cx.settings.prerelease, |_| true)
                .map(|v| v.version.clone())
        } else {
            s.versions.get(i - 1).map(|v| v.version.clone())
        }
    };
    if let Some(e) = app.get_mut::<Edit>(cx.c.req) {
        e.set_text(v.map(|v| default_req(eco, &v)).unwrap_or_default());
    }
    update_preview(app, cx);
}

/// Runs the ecosystem's tool for `spec` in the manifest's folder.
pub fn run_tool(ide: &mut Ide, app: &mut App, t: &Target, spec: &AddSpec) {
    let Some((prog, args)) = manifest::tool_command(t.kind, spec) else {
        ide.set_status(app, "There is no command line tool for this manifest.");
        return;
    };
    // A name typed as `--registry=...` would be read by the tool as an option, not a package.
    if spec.name.trim().is_empty() || spec.name.trim_start().starts_with('-') {
        ide.set_status(app, "The package name is not valid.");
        return;
    }
    // Unsaved edits of the manifest are saved first: the tool rewrites the file on disk (PKG-25).
    if !ide.flush_doc(app, &t.path) {
        ide.set_status(
            app,
            "Save the manifest first: it has unsaved changes that could not be written.",
        );
        return;
    }
    let (dir, manifest_path) = (
        t.path.parent().map(Path::to_path_buf).unwrap_or_default(),
        t.path.clone(),
    );
    let (line, me) = (format!("{prog} {}", args.join(" ")), ide.me());
    ide.set_status(app, format!("Running {line}..."));
    par::spawn_ui(
        app,
        "pkg-tool",
        move || {
            // The program itself (on Windows `npm` is `npm.cmd`), never through `cmd /C`: cmd reads the
            // requirement's `^` (npm) as an escape and `>`/`<` (`pkg>=1.0`) as redirections.  The
            // standard library quotes a batch file's arguments safely.
            let exe =
                crate::lang::find_on_path(&prog).unwrap_or_else(|| std::path::PathBuf::from(&prog));
            let mut cmd = std::process::Command::new(exe);
            cmd.args(&args);
            crate::workflow::hide_console(&mut cmd);
            cmd.current_dir(&dir).output()
        },
        move |app, r| {
            app.with_taken_as::<Ide, _>(me, |app, ide| {
                let msg = match r {
                    Ok(o) if o.status.success() => {
                        ide.reload_doc(app, &manifest_path);
                        format!("{line}: done. The manifest changed on disk.")
                    }
                    Ok(o) => format!(
                        "{line} failed: {}",
                        String::from_utf8_lossy(&o.stderr)
                            .lines()
                            .rev()
                            .find(|l| !l.trim().is_empty())
                            .unwrap_or("see the terminal")
                    ),
                    Err(e) => format!("{line} could not start: {e}"),
                };
                ide.set_status(app, msg);
            });
        },
    );
}

pub fn add_package(ide: &mut Ide, app: &mut App) {
    let targets = find_targets(ide, app);
    if targets.is_empty() {
        ide.set_status(app, "Add Package needs a project with a Cargo.toml, package.json, pyproject.toml, requirements.txt, go.mod, vcpkg.json or conanfile.txt.");
        return;
    }
    let start = default_target(ide, app, &targets);
    let settings = PkgSettings::from(&ide.settings.features);
    let f = app.create_form::<Form>();
    {
        let form = &mut app[f];
        form.set_caption("Add Package");
        form.set_size(780, 700);
        form.set_position(Position::MainFormCenter);
        form.set_key_preview(true);
    }
    let fid = f.id();
    label(app, fid, "Language:", 12, 14, 70);
    let lang = app.create_control::<ComboBox>(Some(fid), fid);
    app[lang].set_style(ComboBoxStyle::DropDownList);
    app[lang]
        .items_mut()
        .set_from_vec(targets.iter().map(|t| t.eco.label().to_string()).collect());
    app[lang].set_item_index(start as i32);
    app[lang].ctl.set_bounds(90, 10, 250, 23);
    app[lang].ctl.set_visible(targets.len() > 1);
    let manifest_label = label(
        app,
        fid,
        "",
        if targets.len() > 1 { 350 } else { 90 },
        14,
        400,
    );
    label(app, fid, "Search:", 12, 46, 70);
    let search = crate::designer::filterbox::filter_box(app, fid, fid, "");
    app[search].ctl.set_bounds(90, 42, 676, 23);
    let list = app.create_control::<ListBox>(Some(fid), fid);
    app[list].ctl.set_bounds(12, 72, 754, 190);
    let status = label(app, fid, "", 12, 266, 754);
    label(app, fid, "Version:", 12, 296, 70);
    let version = app.create_control::<ComboBox>(Some(fid), fid);
    app[version].set_style(ComboBoxStyle::DropDownList);
    app[version].ctl.set_bounds(90, 292, 250, 23);
    label(app, fid, "Requirement:", 360, 296, 90);
    let req = app.create_control::<Edit>(Some(fid), fid);
    app[req].ctl.set_bounds(456, 292, 310, 23);
    let target_label = label(app, fid, "Add to:", 12, 330, 70);
    let target = app.create_control::<ComboBox>(Some(fid), fid);
    app[target].set_style(ComboBoxStyle::DropDownList);
    app[target].ctl.set_bounds(90, 326, 250, 23);
    let feat_label = label(app, fid, "", 360, 330, 240);
    let feat = app.create_control::<Edit>(Some(fid), fid);
    app[feat].ctl.set_bounds(606, 326, 160, 23);
    let run = app.create_control::<CheckBox>(Some(fid), fid);
    app[run].ctl.set_bounds(12, 362, 500, 20);
    label(app, fid, "The change to the manifest:", 12, 392, 400);
    let preview = app.create_control::<Memo>(Some(fid), fid);
    app[preview].ctl.set_bounds(12, 414, 754, 200);
    app[preview].set_read_only(true);
    for (caption, result, x) in [
        ("Add", ModalResult::Ok, 590),
        ("Cancel", ModalResult::Cancel, 680),
    ] {
        let b = app.create_control::<Button>(Some(fid), fid);
        app[b].set_caption(caption);
        app[b].set_modal_result(result);
        app[b].set_default(result == ModalResult::Ok);
        app[b].set_cancel(result == ModalResult::Cancel);
        app[b].ctl.set_bounds(x, 630, 86, 26);
    }
    let c = Ctl {
        lang: lang.id(),
        manifest: manifest_label,
        search: search.id(),
        list: list.id(),
        status,
        version: version.id(),
        req: req.id(),
        target_label,
        target: target.id(),
        feat_label,
        feat: feat.id(),
        run: run.id(),
        preview: preview.id(),
    };
    let cx = Arc::new(Ctx {
        c,
        sh: Mutex::new(Dlg::default()),
        targets: targets.clone(),
        settings,
    });
    set_eco(app, &cx, start);

    let c2 = cx.clone();
    app[lang].on_select.set(move |app, sender, _| {
        let i = combo_index(app, c2.c.lang);
        let (c3, sid) = (c2.clone(), sender.base().id());
        app.defer_until_back(sid, move |app| set_eco(app, &c3, i));
    });
    let c2 = cx.clone();
    // The control that fired is out of the app while its handler runs: the work is deferred until it is back.
    app[search].on_change.set(move |app, sender, _| {
        let (c3, sid) = (c2.clone(), sender.base().id());
        app.defer_until_back(sid, move |app| start_search(app, &c3));
    });
    let c2 = cx.clone();
    app[list].on_selection_change.set(move |app, sender, _| {
        let (c3, sid) = (c2.clone(), sender.base().id());
        app.defer_until_back(sid, move |app| select_hit(app, &c3));
    });
    let c2 = cx.clone();
    app[version].on_select.set(move |app, sender, _| {
        let (c3, sid) = (c2.clone(), sender.base().id());
        app.defer_until_back(sid, move |app| version_chosen(app, &c3));
    });
    for id in [req.id(), feat.id()] {
        let c2 = cx.clone();
        if let Some(e) = app.get_mut::<Edit>(id) {
            e.on_change.set(move |app, sender, _| {
                let (c3, sid) = (c2.clone(), sender.base().id());
                app.defer_until_back(sid, move |app| update_preview(app, &c3));
            });
        }
    }
    let c2 = cx.clone();
    app[target].on_select.set(move |app, sender, _| {
        let (c3, sid) = (c2.clone(), sender.base().id());
        app.defer_until_back(sid, move |app| update_preview(app, &c3));
    });
    let c2 = cx.clone();
    app[run].on_click.set(move |app, sender, _| {
        let (c3, sid) = (c2.clone(), sender.base().id());
        app.defer_until_back(sid, move |app| update_preview(app, &c3));
    });
    app.sync();
    app.set_focus(search.id());
    let r = app.show_modal(fid);
    let spec = spec_of(app, &cx);
    let run_it = app
        .get::<CheckBox>(cx.c.run)
        .is_some_and(|c| c.checked() && c.ctl.visible());
    let target = target_of(app, &cx).clone();
    app.destroy(f);
    if r != ModalResult::Ok {
        return;
    }
    let Some(spec) = spec else {
        ide.set_status(app, "Add Package: no package was chosen.");
        return;
    };
    if run_it {
        run_tool(ide, app, &target, &spec);
        return;
    }
    if !ide.open_file(app, &target.path, None) {
        ide.set_status(app, format!("Could not open {}.", target.path.display()));
        return;
    }
    let Some((_, old)) = PackagesFeature::editor_text(ide, app, &target.path) else {
        return;
    };
    match manifest::add_dependency(target.kind, &old, &spec) {
        Ok(new) => {
            if PackagesFeature::apply_text(ide, app, &target.path, &old, &new) {
                let install = match target.eco {
                    Eco::Npm => " Run npm install to fetch it.",
                    Eco::PyPI => " Run uv sync (or pip install) to install it.",
                    Eco::Go => " Run go mod tidy to fetch it.",
                    Eco::Vcpkg => " Run vcpkg install to build it.",
                    Eco::Conan => " Run conan install to fetch it.",
                    Eco::Crates => "",
                };
                ide.set_status(
                    app,
                    format!(
                        "Added {} to {} (unsaved; Ctrl+Z undoes it).{install}",
                        spec.name,
                        target
                            .path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    ),
                );
            }
        }
        Err(e) => ide.set_status(app, format!("Add Package: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_version_requirement_follows_each_ecosystem_convention() {
        assert_eq!(default_req(Eco::Crates, "1.0.229"), "1.0.229");
        assert_eq!(default_req(Eco::Npm, "19.3.1"), "^19.3.1");
        assert_eq!(default_req(Eco::PyPI, "2.34.2"), ">=2.34.2");
        assert_eq!(default_req(Eco::Go, "v1.8.1"), "v1.8.1");
        assert_eq!(default_req(Eco::Vcpkg, "1.3.2"), "");
    }

    #[test]
    fn a_manifest_offers_its_dependency_sections_by_kind() {
        let t = Target { eco: Eco::PyPI, kind: ManifestKind::PyProject, path: PathBuf::from("pyproject.toml"), text: "[project]\nname=\"a\"\ndependencies=[\"x\"]\n[project.optional-dependencies]\ncli=[\"click\"]\n".into() };
        assert_eq!(
            sections_for(&t),
            vec!["dependencies", "extra:cli", "group:dev"]
        );
        assert_eq!(section_caption("group:dev"), "group \"dev\" (dev tools)");
        let t = Target {
            eco: Eco::Npm,
            kind: ManifestKind::PackageJson,
            path: PathBuf::from("package.json"),
            text: String::new(),
        };
        assert_eq!(sections_for(&t).len(), 4);
        let t = Target {
            eco: Eco::Go,
            kind: ManifestKind::GoMod,
            path: PathBuf::from("go.mod"),
            text: String::new(),
        };
        assert_eq!(sections_for(&t), vec!["dependencies"]);
    }
}
