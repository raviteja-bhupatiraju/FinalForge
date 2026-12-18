//! The Manage Dependencies dialog: Installed, Browse and Updates pages.
//! Each change is written to the manifest at once (Close closes).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use super::*;
use crate::workflow::deps::{CrateHit, DepKind, NimPackage, Source};
use ccl::checklst::CheckListBox;
use ccl::stdctrls::{CheckBox, Label};

struct State {
    manifest: PathBuf,
    language: &'static str,
    deps: RefCell<Vec<Dependency>>,
    outdated: RefCell<Vec<Outdated>>,
    outcome: RefCell<Outcome>,
    /// The search's hits (filled by a worker thread).
    hits: Arc<Mutex<Vec<CrateHit>>>,
    /// Nim: the package search's hits.
    nim_hits: Arc<Mutex<Vec<NimPackage>>>,
    /// Tools > Options > Packages > Offline: nothing is fetched (PKG-06).
    offline: bool,
}

impl State {
    fn reload(&self) {
        *self.deps.borrow_mut() = deps::read_manifest(&self.manifest);
    }

    fn installed_rows(&self) -> Vec<String> {
        let out = self.outdated.borrow();
        self.deps
            .borrow()
            .iter()
            .map(|d| {
                let up = out
                    .iter()
                    .find(|(o, _, _)| o.name == d.name && o.kind == d.kind && o.target == d.target)
                    .map(|(_, v, k)| {
                        format!(
                            "   \u{2B06} {v}{}",
                            if *k == Update::Breaking {
                                " (breaking)"
                            } else {
                                ""
                            }
                        )
                    })
                    .unwrap_or_default();
                format!("{}{up}", d.row())
            })
            .collect()
    }

    fn update_rows(&self) -> Vec<String> {
        let compatible = match self.language {
            "nim" => "compatible: nimble install takes it",
            "zig" => "newer tag: Update fetches it with zig fetch",
            _ => "compatible: cargo update takes it",
        };
        let breaking = if self.language == "zig" {
            "newer tag, maybe breaking: Update fetches it with zig fetch"
        } else {
            "breaking: the requirement changes"
        };
        self.outdated
            .borrow()
            .iter()
            .map(|(d, v, k)| {
                format!(
                    "{}  {}  \u{2192}  {v}   ({})",
                    d.name,
                    if d.version.is_empty() {
                        "*"
                    } else {
                        &d.version
                    },
                    if *k == Update::Breaking {
                        breaking
                    } else {
                        compatible
                    }
                )
            })
            .collect()
    }

    /// The git repository of dependency `d` (Nim: from Nimble's package
    /// list; Zig: its URL).
    fn repo_of(language: &str, d: &Dependency) -> Option<String> {
        match language {
            "nim" => deps::nim_package_url(&deps::load_nim_packages(), &d.name),
            "zig" => deps::zig_repo_url(&d.source_url()),
            _ => None,
        }
    }

    /// The command that moves Zig dependency `d` to `tag`.
    fn zig_fetch(d: &Dependency, tag: &str) -> (String, Vec<String>, String) {
        let url = deps::zig_url_for_tag(&d.source_url(), tag);
        (
            "zig".into(),
            vec!["fetch".into(), format!("--save={}", d.name), url],
            "zig fetch".into(),
        )
    }

    fn write(&self, f: impl FnOnce(&str) -> Result<String, String>) -> Result<(), String> {
        edit_manifest(&self.manifest, f)?;
        self.outcome.borrow_mut().changed = true;
        self.reload();
        Ok(())
    }
}

/// Runs `work` (git, the network) on a worker thread, then `then` with
/// its result on the UI thread, so the dialog stays responsive.  The
/// dialog's state is not `Send`: `then` waits in a thread-local table
/// while the worker runs.
fn in_background<T: Send + 'static>(
    app: &App,
    work: impl FnOnce() -> T + Send + 'static,
    then: impl FnOnce(&mut App, T) + 'static,
) {
    type Then = Box<dyn FnOnce(&mut App, Box<dyn std::any::Any + Send>)>;
    thread_local! {
        static WAITING: RefCell<Vec<(u64, Then)>> = const { RefCell::new(Vec::new()) };
        static NEXT: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
    }
    let id = NEXT.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    });
    let then: Then = Box::new(move |app, v| {
        if let Ok(v) = v.downcast::<T>() {
            then(app, *v);
        }
    });
    WAITING.with(|w| w.borrow_mut().push((id, then)));
    let sender = app.sender();
    std::thread::spawn(move || {
        let v: Box<dyn std::any::Any + Send> = Box::new(work());
        sender.queue(move |app| {
            let f = WAITING.with(|w| {
                let mut w = w.borrow_mut();
                w.iter()
                    .position(|(i, _)| *i == id)
                    .map(|at| w.remove(at).1)
            });
            if let Some(f) = f {
                f(app, v);
            }
        });
    });
}

/// The number of the newest Browse search; older answers are dropped (PKG-28).
static SEARCH_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

const OFFLINE_TEXT: &str = "Offline mode is on (Tools > Options > Packages).";

fn warn(app: &mut App, text: &str) {
    app.message_dlg(
        "Dependencies",
        text,
        MsgDlgType::Warning,
        MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
    );
}

/// Shows the dialog for `manifest`.
pub fn manage(
    app: &mut App,
    manifest: &Path,
    language: &'static str,
    outdated: Vec<Outdated>,
    offline: bool,
) -> Outcome {
    let state = Rc::new(State {
        manifest: manifest.to_path_buf(),
        language,
        deps: RefCell::new(Vec::new()),
        outdated: RefCell::new(outdated),
        outcome: RefCell::new(Outcome::default()),
        hits: Arc::new(Mutex::new(Vec::new())),
        nim_hits: Arc::new(Mutex::new(Vec::new())),
        offline,
    });
    state.reload();
    let rust = language == "rust";
    let nim = language == "nim";
    let f = app.create_form::<Form>();
    {
        let form = &mut app[f];
        let project = manifest
            .parent()
            .and_then(|d| d.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let file = manifest
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        form.form
            .set_caption(format!("Dependencies of {project} ({file})"));
        form.form.ctl.set_size(780, 540);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Dialog);
    }
    let me = f.id();
    let label = |app: &mut App, parent: ComponentId, text: &str, x: i32, y: i32| -> Handle<Label> {
        let l = app.create_control::<Label>(Some(me), parent);
        app[l].set_caption(text);
        app[l].ctl.set_position(x, y);
        l
    };
    let button = |app: &mut App, parent: ComponentId, text: &str, x: i32, y: i32, w: i32| {
        let b = app.create_control::<Button>(Some(me), parent);
        app[b].ctl.set_caption(text);
        app[b].ctl.set_bounds(x, y, w, 26);
        b
    };
    let bottom = app.create_control::<Panel>(Some(me), me);
    app[bottom].ctl.set_align(Align::Bottom);
    app[bottom].ctl.set_height(44);
    app[bottom].bevel_outer = BevelKind::None;
    let note = label(app, bottom.id(), "", 12, 14);
    let close = button(app, bottom.id(), "Close", 676, 9, 90);
    app[close].modal_result = ModalResult::Ok;
    app[close].cancel = true;
    app[close].default = true;
    let pages = app.create_control::<PageControl>(Some(me), me);
    app[pages].ctl.set_align(Align::Client);
    let sheet = |app: &mut App, caption: &str| {
        let s = app.create_control::<TabSheet>(Some(me), pages.id());
        app[s].set_caption(caption);
        s.id()
    };
    let installed = sheet(app, "Installed");
    let browse = sheet(
        app,
        match language {
            "rust" => "Browse crates.io",
            "nim" => "Browse Nimble Packages",
            _ => "Add by URL",
        },
    );
    let updates = sheet(app, "Updates");

    // ---- Installed ----------------------------------------------------------------------
    let list = app.create_control::<ListBox>(Some(me), installed);
    app[list].ctl.set_bounds(8, 40, 750, 388);
    use crate::designer::ide::iconbar::{self, SEP, tool};
    let ibar = iconbar::icon_bar(
        app,
        me,
        installed,
        "DepsIn",
        vec![
            tool(
                "remove",
                "trash",
                "Remove",
                "",
                "remove the selected dependency from the manifest",
            ),
            SEP,
            tool(
                "version",
                "tag",
                if rust {
                    "Change Version"
                } else {
                    "Change Version (git tags)"
                },
                "",
                "pick another version of the selected dependency",
            ),
            tool(
                "features",
                "toggle-right",
                "Features",
                "",
                "choose the Cargo features of the selected dependency",
            ),
            tool(
                "docs",
                "book-open",
                "Open Documentation",
                "",
                "open the selected dependency's documentation in the browser",
            ),
            SEP,
            tool(
                "lock",
                "refresh-cw",
                match language {
                    "nim" => "Install",
                    "zig" => "Fetch",
                    _ => "Update Lock",
                },
                "",
                match language {
                    "nim" => "run nimble install -d to fetch the dependencies",
                    "zig" => "run zig build --fetch to fetch the dependencies",
                    _ => "run cargo update to refresh the lock file",
                },
            ),
        ],
    );
    ibar.place(app, Rect::bounds(6, 4, ibar.width, 30));
    let tb = |app: &App, n: &str| {
        ibar.button(app, n)
            .expect("deps tool")
            .typed::<ccl::comctrls::ToolButton>()
    };
    let remove = tb(app, "remove");
    let version = tb(app, "version");
    let features = tb(app, "features");
    let docs_b = tb(app, "docs");
    let update_lock = tb(app, "lock");
    if !rust {
        // Nim and Zig: versions are the git tags of the repository.
        app[features].ctl.set_enabled(false);
    }
    let fill_installed = {
        let state = state.clone();
        move |app: &mut App| {
            let rows = state.installed_rows();
            let lb = &mut app[list];
            let at = lb.item_index();
            let empty = rows.is_empty();
            lb.items_mut().set_from_vec(if empty {
                vec!["No dependencies yet: add one on the next page.".into()]
            } else {
                rows
            });
            lb.set_item_index(if empty {
                -1
            } else {
                at.min(lb.items().len() as i32 - 1).max(0)
            });
        }
    };
    let fill_installed: Rc<dyn Fn(&mut App)> = Rc::new(fill_installed);
    let selected_dep = {
        let state = state.clone();
        move |app: &App| -> Option<Dependency> {
            usize::try_from(app[list].item_index())
                .ok()
                .and_then(|i| state.deps.borrow().get(i).cloned())
        }
    };
    type SelectedDep = Rc<dyn Fn(&App) -> Option<Dependency>>;
    let selected_dep: SelectedDep = Rc::new(selected_dep);
    {
        let (state, fill, sel) = (state.clone(), fill_installed.clone(), selected_dep.clone());
        app[remove].ctl.on_click.set(move |app, _, _| {
            let Some(d) = sel(app) else { return };
            let r = app.message_dlg(
                "Dependencies",
                &format!(
                    "Remove {} from {}?",
                    d.name,
                    state
                        .manifest
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                ),
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            );
            if r != ModalResult::Yes {
                return;
            }
            let res = state.write(|t| match state.language {
                "nim" => Ok(deps::remove_nimble(t, &d.name)),
                "zig" => deps::remove_zon(t, &d.name),
                _ => deps::remove_cargo(t, &d.name, d.kind, d.target.as_deref()),
            });
            match res {
                Ok(()) => state.outcome.borrow_mut().removed.push(d.name.clone()),
                Err(e) => warn(app, &e),
            }
            state
                .outdated
                .borrow_mut()
                .retain(|(o, _, _)| o.name != d.name);
            fill(app);
        });
    }
    {
        let (state, fill, sel) = (state.clone(), fill_installed.clone(), selected_dep.clone());
        app[version].ctl.on_click.set(move |app, _, _| {
            let Some(d) = sel(app) else { return };
            if state.offline {
                return warn(app, OFFLINE_TEXT);
            }
            if state.language != "rust" {
                // Nim and Zig: pick one of the repository's version tags
                // (git reads them on a worker).
                app[version].ctl.set_enabled(false);
                app[note].set_caption(format!("Reading the version tags of {} (git ls-remote --tags)...", d.name));
                let (state, fill, language, dep) = (state.clone(), fill.clone(), state.language, d.clone());
                let work = move || match State::repo_of(language, &dep) {
                    None => Err(None),
                    Some(repo) => deps::ls_remote_tags(&repo).map(|t| (repo.clone(), t)).ok_or(Some(repo)),
                };
                in_background(app, work, move |app, found| {
                    if !app.exists(me) {
                        return;
                    }
                    app[version].ctl.set_enabled(true);
                    app[note].set_caption("");
                    let (repo, tags) = match found {
                        Ok(f) => f,
                        Err(None) => return warn(app, &format!("The repository of {} is not known (Nim: not in Nimble's package list; Zig: not a git or archive URL).", d.name)),
                        Err(Some(repo)) => return warn(app, &format!("git ls-remote --tags {repo} failed (offline, or git is not installed).")),
                    };
                    let mut versioned: Vec<(String, (Vec<u64>, bool))> = tags.into_iter().filter_map(|(t, _)| deps::tag_version(&t).map(|v| (t, v))).collect();
                    versioned.sort_by(|a, b| b.1.0.cmp(&a.1.0));
                    let rows: Vec<String> = versioned.into_iter().take(60).map(|(t, _)| t).collect();
                    if rows.is_empty() {
                        warn(app, &format!("{repo} has no version tags."));
                        return;
                    }
                    let Some(i) = quick_pick_dialog(app, &format!("Version of {} ({repo})", d.name), "Tag", rows.clone(), false) else { return };
                    if state.language == "nim" {
                        let req = deps::nim_bumped_requirement(&d.version, &rows[i]);
                        if let Err(e) = state.write(|t| deps::set_nimble_version(t, &d.name, &req)) {
                            warn(app, &e);
                        }
                        state.outdated.borrow_mut().retain(|(o, _, _)| o.name != d.name);
                        fill(app);
                    } else {
                        state.outcome.borrow_mut().run.push(State::zig_fetch(&d, &rows[i]));
                        if let Some(fm) = app.get_mut::<Form>(me) {
                            fm.set_modal_result(ModalResult::Ok);
                        }
                    }
                });
                return;
            }
            if d.source != Source::Registry {
                return;
            }
            app[version].ctl.set_enabled(false);
            app[note].set_caption(format!("Asking crates.io for the versions of {}...", d.name));
            let (state, fill, name) = (state.clone(), fill.clone(), d.crate_name().to_string());
            in_background(app, move || deps::fetch_versions(&name), move |app, versions| {
                if !app.exists(me) {
                    return;
                }
                app[version].ctl.set_enabled(true);
                app[note].set_caption("");
                let Some(versions) = versions else {
                    // Offline: type it.
                    if let Some(v) = input_dialog(app, "Change Version", &format!("Version requirement of {} (crates.io could not be reached):", d.name), &d.version) {
                        if let Err(e) = state.write(|t| deps::set_cargo_version(t, &d.name, d.kind, d.target.as_deref(), v.trim())) {
                            warn(app, &e);
                        }
                        fill(app);
                    }
                    return;
                };
                let mut live: Vec<&deps::IndexVersion> = versions.iter().filter(|v| !v.yanked).collect();
                live.sort_by_key(|v| std::cmp::Reverse(deps::version_key(&v.version)));
                let rows: Vec<String> = live.iter().take(60).map(|v| v.version.clone()).collect();
                let Some(i) = quick_pick_dialog(app, &format!("Version of {}", d.name), "Version", rows.clone(), false) else { return };
                let req = deps::bumped_requirement(&d.version, &rows[i]);
                if let Err(e) = state.write(|t| deps::set_cargo_version(t, &d.name, d.kind, d.target.as_deref(), &req)) {
                    warn(app, &e);
                }
                state.outdated.borrow_mut().retain(|(o, _, _)| o.name != d.name);
                fill(app);
            });
        });
    }
    {
        let (state, fill, sel) = (state.clone(), fill_installed.clone(), selected_dep.clone());
        app[features].ctl.on_click.set(move |app, _, _| {
            let Some(d) = sel(app) else { return };
            if state.offline {
                return warn(app, OFFLINE_TEXT);
            }
            // The crate's features from crates.io, read on a worker.
            app[features].ctl.set_enabled(false);
            app[note].set_caption(format!(
                "Asking crates.io for the features of {}...",
                d.name
            ));
            let (state, fill, name) = (state.clone(), fill.clone(), d.crate_name().to_string());
            in_background(
                app,
                move || deps::fetch_versions(&name),
                move |app, versions| {
                    if !app.exists(me) {
                        return;
                    }
                    app[features].ctl.set_enabled(true);
                    app[note].set_caption("");
                    let available: Vec<String> = versions
                        .and_then(|v| {
                            let want = deps::version_key(&d.version).0;
                            v.iter()
                                .filter(|x| !x.yanked && deps::version_key(&x.version).0 >= want)
                                .min_by_key(|x| deps::version_key(&x.version).0)
                                .or_else(|| deps::newest(&v))
                                .map(|x| x.features.clone())
                        })
                        .unwrap_or_default();
                    let Some((chosen, default)) = features_dialog(app, &d, &available) else {
                        return;
                    };
                    if let Err(e) = state.write(|t| {
                        deps::set_cargo_features(
                            t,
                            &d.name,
                            d.kind,
                            d.target.as_deref(),
                            &chosen,
                            default,
                        )
                    }) {
                        warn(app, &e);
                    }
                    fill(app);
                },
            );
        });
    }
    {
        let (state, sel) = (state.clone(), selected_dep.clone());
        app[docs_b].ctl.on_click.set(move |app, _, _| {
            let Some(d) = sel(app) else { return };
            let url = match (state.language, &d.source) {
                ("rust", _) => format!("https://docs.rs/{}", d.crate_name()),
                ("nim", _) => format!("https://nimble.directory/pkg/{}", d.name.to_lowercase()),
                (_, Source::Git(u)) => u.clone(),
                _ => return,
            };
            ccl::utils::open_url(&url);
        });
    }
    {
        let state = state.clone();
        app[update_lock].ctl.on_click.set(move |app, _, _| {
            let (p, args, what): (&str, Vec<&str>, &str) = match state.language {
                "nim" => (
                    "nimble",
                    vec!["install", "--depsOnly", "-y"],
                    "nimble install",
                ),
                "zig" => ("zig", vec!["build", "--fetch"], "zig build --fetch"),
                _ => ("cargo", vec!["update"], "cargo update"),
            };
            state.outcome.borrow_mut().run.push((
                p.to_string(),
                args.iter().map(|s| s.to_string()).collect(),
                what.to_string(),
            ));
            if let Some(fm) = app.get_mut::<Form>(me) {
                fm.set_modal_result(ModalResult::Ok);
            }
        });
    }

    // ---- Browse / Add ---------------------------------------------------------------------
    let search = crate::designer::filterbox::filter_box(app, me, browse, "");
    app[search].ctl.set_bounds(8, 8, 420, 23);
    app[search].set_text_hint(match language {
        "rust" => "Search crates.io (name or keywords), then Enter",
        "nim" => "Search Nimble's packages (name, tag or words), then Enter",
        _ => "git+https://github.com/owner/repo#v1.0.0, or an archive URL (.tar.gz)",
    });
    let go = button(
        app,
        browse,
        if rust || nim { "Search" } else { "Add by URL" },
        436,
        6,
        90,
    );
    label(app, browse, "Add as:", 540, 12);
    let kind = app.create_control::<ComboBox>(Some(me), browse);
    app[kind].set_style(ComboBoxStyle::DropDownList);
    app[kind].items_mut().set_from_vec(vec![
        "dependency".into(),
        "dev-dependency".into(),
        "build-dependency".into(),
    ]);
    app[kind].set_item_index(0);
    app[kind].ctl.set_bounds(590, 8, 160, 23);
    app[kind].ctl.set_enabled(rust);
    let hits_list = app.create_control::<ListBox>(Some(me), browse);
    app[hits_list].ctl.set_bounds(8, 40, 650, 330);
    app[hits_list].ctl.set_visible(rust || nim);
    let add = button(app, browse, "Add", 666, 40, 92);
    app[add].ctl.set_visible(rust || nim);
    let info = label(
        app,
        browse,
        match language {
            "rust" => {
                "Search, pick a crate and Add (its newest version; Installed > Features... picks features)."
            }
            "nim" => {
                "Search Nimble's package list, pick one and Add: it writes a requires line to the .nimble file (Installed > Install fetches it). Typed text with a version (jester >= 0.6) is added as it is."
            }
            _ => {
                "Zig has no package registry: paste the URL of a git repository (git+https://...#tag or #commit) or of an archive, then Add by URL. zig fetch --save runs after this dialog closes and pins the package's hash in build.zig.zon; Installed > Change Version lists its git tags, Updates checks for newer ones."
            }
        },
        8,
        380,
    );
    app[info].ctl.set_width(740);
    app[info].ctl.set_height(48);
    app[info].set_word_wrap(true);
    let lb_id = hits_list.id();
    let info_id = info.id();
    let run_search = {
        let state = state.clone();
        move |app: &mut App| {
            let q = app[search].text().trim().to_string();
            if q.is_empty() {
                return;
            }
            if state.offline {
                return warn(app, OFFLINE_TEXT);
            }
            app[hits_list].items_mut().set_from_vec(Vec::new());
            // Only the newest search may fill the list and `hits` (PKG-28).
            let generation = SEARCH_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            if state.language == "nim" {
                app[info].set_caption(format!("Searching Nimble's packages for {q}..."));
                let (hits, sender) = (state.nim_hits.clone(), app.sender());
                std::thread::spawn(move || {
                    let packages = deps::load_nim_packages();
                    let found: Vec<NimPackage> = deps::search_nim_packages(&packages, &q, 60)
                        .into_iter()
                        .cloned()
                        .collect();
                    let rows: Vec<String> = found.iter().map(NimPackage::row).collect();
                    let (n, none) = (found.len(), packages.is_empty());
                    sender.queue(move |app| {
                        if SEARCH_GEN.load(std::sync::atomic::Ordering::SeqCst) != generation {
                            return;
                        }
                        *hits
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner) = found;
                        if let Some(lb) = app.get_mut::<ListBox>(lb_id) {
                            lb.items_mut().set_from_vec(rows);
                        }
                        if let Some(l) = app.get_mut::<Label>(info_id) {
                            l.set_caption(match (none, n) {
                                (true, _) => "Nimble's package list could not be read: run nimble refresh, or check the connection.".to_string(),
                                (_, 0) => "No package matches. Typed text with a version (name >= 1.0) is added as it is with Add.".to_string(),
                                (_, n) => format!("{n} package(s), the best matches first. Pick one and Add."),
                            });
                        }
                    });
                });
                return;
            }
            app[info].set_caption(format!("Searching crates.io for {q}..."));
            let (hits, sender) = (state.hits.clone(), app.sender());
            std::thread::spawn(move || {
                let found = crate::workflow::http_get(&deps::search_url(&q))
                    .map(|b| deps::parse_search(&b));
                let n = found.as_ref().map(Vec::len);
                sender.queue(move |app| {
                    if SEARCH_GEN.load(std::sync::atomic::Ordering::SeqCst) != generation {
                        return;
                    }
                    let found = found.unwrap_or_default();
                    let rows: Vec<String> = found.iter().map(CrateHit::row).collect();
                    *hits
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = found;
                    if let Some(lb) = app.get_mut::<ListBox>(lb_id) {
                        lb.items_mut().set_from_vec(rows);
                    }
                    if let Some(l) = app.get_mut::<Label>(info_id) {
                        l.set_caption(match n {
                            None => "crates.io could not be reached (offline?).".to_string(),
                            Some(0) => "No crate matches.".to_string(),
                            Some(n) => {
                                format!("{n} crate(s), the best matches first. Pick one and Add.")
                            }
                        });
                    }
                });
            });
        }
    };
    let add_typed = {
        let (state, fill) = (state.clone(), fill_installed.clone());
        move |app: &mut App| {
            let text = app[search].text().trim().to_string();
            if text.is_empty() {
                return;
            }
            match state.language {
                "nim" => {
                    let (name, ver) = text
                        .split_once(' ')
                        .map_or((text.as_str(), ""), |(a, b)| (a, b));
                    if let Err(e) = state.write(|t| deps::add_nimble(t, name, ver)) {
                        warn(app, &e);
                    }
                    app[info].set_caption(format!("Added {name}. Installed > Install fetches it."));
                    fill(app);
                }
                _ => {
                    state.outcome.borrow_mut().run.push((
                        "zig".into(),
                        vec!["fetch".into(), "--save".into(), text.clone()],
                        "zig fetch --save".into(),
                    ));
                    if let Some(fm) = app.get_mut::<Form>(me) {
                        fm.set_modal_result(ModalResult::Ok);
                    }
                }
            }
        }
    };
    let add_typed: Rc<dyn Fn(&mut App)> = Rc::new(add_typed);
    let go_action: Rc<dyn Fn(&mut App)> = if rust || nim {
        Rc::new(run_search)
    } else {
        add_typed.clone()
    };
    {
        let g = go_action.clone();
        app[go].ctl.on_click.set(move |app, _, _| g(app));
    }
    {
        let g = go_action.clone();
        app[search].ctl.on_key_down.set(move |app, sender, a| {
            if a.key == Some(VirtualKey::RETURN) {
                a.key = None;
                let g = g.clone();
                app.defer_until_back(sender.base().id(), move |app| g(app));
            }
        });
    }
    {
        let state = state.clone();
        app[hits_list]
            .on_selection_change
            .set(move |app, sender, _| {
                let i = sender
                    .downcast_ref::<ListBox>()
                    .map_or(-1, |l| l.item_index());
                if state.language == "nim" {
                    let hit = usize::try_from(i).ok().and_then(|i| {
                        state
                            .nim_hits
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .get(i)
                            .cloned()
                    });
                    if let Some(p) = hit
                        && let Some(l) = app.get_mut::<Label>(info_id)
                    {
                        let license = if p.license.is_empty() {
                            String::new()
                        } else {
                            format!("  ({})", p.license)
                        };
                        l.set_caption(format!(
                            "{}: {}{license}\n{}",
                            p.name,
                            p.description,
                            if p.web.is_empty() { &p.url } else { &p.web }
                        ));
                    }
                    return;
                }
                let hit = usize::try_from(i).ok().and_then(|i| {
                    state
                        .hits
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .get(i)
                        .cloned()
                });
                if let Some(h) = hit
                    && let Some(l) = app.get_mut::<Label>(info_id)
                {
                    let more = if h.repository.is_empty() {
                        String::new()
                    } else {
                        format!("\n{}", h.repository)
                    };
                    l.set_caption(format!("{} {}: {}{more}", h.name, h.version, h.description));
                }
            });
    }
    let add_hit = {
        let (state, fill) = (state.clone(), fill_installed.clone());
        let add_typed = add_typed.clone();
        move |app: &mut App| {
            let i = app[hits_list].item_index();
            if state.language == "nim" {
                let typed = app[search].text().trim().to_string();
                let Some(p) = usize::try_from(i).ok().and_then(|i| {
                    state
                        .nim_hits
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .get(i)
                        .cloned()
                }) else {
                    // Nothing picked: the typed requirement as it is.
                    if typed.is_empty() {
                        warn(
                            app,
                            "Search, then pick a package in the list (or type name and version: jester >= 0.6).",
                        );
                    } else {
                        add_typed(app);
                    }
                    return;
                };
                if state
                    .deps
                    .borrow()
                    .iter()
                    .any(|d| d.name.eq_ignore_ascii_case(&p.name))
                {
                    warn(app, &format!("{} is already required.", p.name));
                    return;
                }
                match state.write(|t| deps::add_nimble(t, &p.name, "")) {
                    Ok(()) => app[info].set_caption(format!(
                        "Added {}. Installed > Install fetches it; Change Version picks a tag.",
                        p.name
                    )),
                    Err(e) => warn(app, &e),
                }
                fill(app);
                return;
            }
            let Some(h) = usize::try_from(i).ok().and_then(|i| {
                state
                    .hits
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .get(i)
                    .cloned()
            }) else {
                warn(app, "Pick a crate in the list first.");
                return;
            };
            let k = match app[kind].item_index() {
                1 => DepKind::Dev,
                2 => DepKind::Build,
                _ => DepKind::Normal,
            };
            if state
                .deps
                .borrow()
                .iter()
                .any(|d| d.name == h.name && d.kind == k)
            {
                warn(
                    app,
                    &format!(
                        "{} is already a {}.",
                        h.name,
                        k.table().trim_end_matches('s')
                    ),
                );
                return;
            }
            let req = deps::bumped_requirement(&h.version, &h.version);
            match state.write(|t| deps::add_cargo(t, &h.name, &req, k, &[])) {
                Ok(()) => app[info].set_caption(format!(
                    "Added {} {req}. Installed > Features... picks its features.",
                    h.name
                )),
                Err(e) => warn(app, &e),
            }
            fill(app);
        }
    };
    let add_hit: Rc<dyn Fn(&mut App)> = Rc::new(add_hit);
    {
        let a = add_hit.clone();
        app[add].ctl.on_click.set(move |app, _, _| a(app));
    }
    {
        let a = add_hit.clone();
        app[hits_list].ctl.on_dbl_click.set(move |app, sender, _| {
            let a = a.clone();
            app.defer_until_back(sender.base().id(), move |app| a(app));
        });
    }

    // ---- Updates ----------------------------------------------------------------------------
    let ulist = app.create_control::<ListBox>(Some(me), updates);
    app[ulist].ctl.set_bounds(8, 40, 750, 388);
    let ubar = iconbar::icon_bar(
        app,
        me,
        updates,
        "DepsUp",
        vec![
            tool(
                "check",
                "refresh-cw",
                "Check Now",
                "",
                "ask for the newest version of every dependency",
            ),
            SEP,
            tool(
                "selected",
                "arrow-up",
                "Update Selected",
                "",
                "update the selected dependencies to their newest versions",
            ),
            tool(
                "all",
                "arrow-up-from-line",
                "Update All",
                "",
                "update every dependency that has a newer version",
            ),
            SEP,
            tool(
                "cargo",
                "package-check",
                match language {
                    "nim" => "nimble install -d",
                    "zig" => "zig build --fetch",
                    _ => "Update Lock File",
                },
                "",
                match language {
                    "nim" => "run nimble install -d for the project",
                    "zig" => "run zig build --fetch for the project",
                    _ => "run cargo update (refresh the lock file)",
                },
            ),
        ],
    );
    ubar.place(app, Rect::bounds(6, 4, ubar.width, 30));
    let utb = |app: &App, n: &str| {
        ubar.button(app, n)
            .expect("deps tool")
            .typed::<ccl::comctrls::ToolButton>()
    };
    let check = utb(app, "check");
    let update_sel = utb(app, "selected");
    let update_all = utb(app, "all");
    let ucargo = utb(app, "cargo");
    let fill_updates: Rc<dyn Fn(&mut App)> = {
        let state = state.clone();
        Rc::new(move |app: &mut App| {
            let rows = state.update_rows();
            let lb = &mut app[ulist];
            lb.items_mut().set_from_vec(if rows.is_empty() {
                vec![match state.language {
                    "rust" => "No updates known. Check Now asks crates.io.".to_string(),
                    "nim" => "No updates known. Check Now compares each requirement with the newest version tag of the package's git repository.".to_string(),
                    _ => "No updates known. Check Now compares each pinned tag (or the tag at a pinned commit) with the newest tag of its git repository.".to_string(),
                }]
            } else {
                rows
            });
        })
    };
    {
        let (state, fill_u, fill_i) = (state.clone(), fill_updates.clone(), fill_installed.clone());
        app[check].ctl.on_click.set(move |app, _, _| {
            if state.offline {
                return warn(app, OFFLINE_TEXT);
            }
            // crates.io or git (ls-remote per dependency) on a worker.
            app[note].set_caption(if state.language == "rust" {
                "Asking crates.io..."
            } else {
                "Asking git for the dependencies' tags (git ls-remote --tags)..."
            });
            app[check].ctl.set_enabled(false);
            let root = state
                .manifest
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default();
            let (list, language) = (state.deps.borrow().clone(), state.language);
            let (state, fill_u, fill_i) = (state.clone(), fill_u.clone(), fill_i.clone());
            in_background(
                app,
                move || super::find_outdated(language, &root, &list, false),
                move |app, found| {
                    if !app.exists(me) {
                        return;
                    }
                    app[check].ctl.set_enabled(true);
                    *state.outdated.borrow_mut() = found.clone();
                    state.outcome.borrow_mut().outdated = Some(found.clone());
                    app[note].set_caption(format!(
                        "{} dependenc{} newer versions.",
                        found.len(),
                        if found.len() == 1 {
                            "y has"
                        } else {
                            "ies have"
                        }
                    ));
                    fill_u(app);
                    fill_i(app);
                },
            );
        });
    }
    let apply_updates = {
        let (state, fill_u, fill_i) = (state.clone(), fill_updates.clone(), fill_installed.clone());
        move |app: &mut App, only: Option<usize>| {
            let list: Vec<Outdated> = state
                .outdated
                .borrow()
                .iter()
                .enumerate()
                .filter(|(i, _)| only.is_none_or(|o| o == *i))
                .map(|(_, o)| o.clone())
                .collect();
            let mut done = Vec::new();
            for (d, v, _) in &list {
                let res = match state.language {
                    "nim" => {
                        let req = deps::nim_bumped_requirement(&d.version, v);
                        state.write(|t| deps::set_nimble_version(t, &d.name, &req))
                    }
                    "zig" => {
                        // zig fetch writes the new URL and hash itself.
                        state.outcome.borrow_mut().run.push(State::zig_fetch(d, v));
                        Ok(())
                    }
                    _ => {
                        let req = deps::bumped_requirement(&d.version, v);
                        state.write(|t| {
                            deps::set_cargo_version(t, &d.name, d.kind, d.target.as_deref(), &req)
                        })
                    }
                };
                match res {
                    Ok(()) => done.push(d.name.clone()),
                    Err(e) => warn(app, &e),
                }
            }
            state
                .outdated
                .borrow_mut()
                .retain(|(d, _, _)| !done.contains(&d.name));
            state.outcome.borrow_mut().outdated = Some(state.outdated.borrow().clone());
            if state.language == "zig" {
                // The fetches run in Messages once the dialog is closed.
                if !done.is_empty()
                    && let Some(fm) = app.get_mut::<Form>(me)
                {
                    fm.set_modal_result(ModalResult::Ok);
                }
                return;
            }
            let then = if state.language == "nim" {
                "Installed > Install fetches them."
            } else {
                "Build to fetch them."
            };
            app[note].set_caption(format!(
                "Updated {} requirement(s) in {}. {then}",
                done.len(),
                state
                    .manifest
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            ));
            fill_u(app);
            fill_i(app);
        }
    };
    type ApplyUpdates = Rc<dyn Fn(&mut App, Option<usize>)>;
    let apply_updates: ApplyUpdates = Rc::new(apply_updates);
    {
        let a = apply_updates.clone();
        app[update_sel].ctl.on_click.set(move |app, _, _| {
            let i = app[ulist].item_index();
            if let Ok(i) = usize::try_from(i) {
                a(app, Some(i));
            }
        });
    }
    {
        let a = apply_updates.clone();
        app[update_all]
            .ctl
            .on_click
            .set(move |app, _, _| a(app, None));
    }
    {
        let state = state.clone();
        app[ucargo].ctl.on_click.set(move |app, _, _| {
            let run: (&str, Vec<&str>, &str) = match state.language {
                "nim" => (
                    "nimble",
                    vec!["install", "--depsOnly", "-y"],
                    "nimble install",
                ),
                "zig" => ("zig", vec!["build", "--fetch"], "zig build --fetch"),
                _ => ("cargo", vec!["update"], "cargo update"),
            };
            state.outcome.borrow_mut().run.push((
                run.0.into(),
                run.1.iter().map(|s| s.to_string()).collect(),
                run.2.into(),
            ));
            if let Some(fm) = app.get_mut::<Form>(me) {
                fm.set_modal_result(ModalResult::Ok);
            }
        });
    }

    fill_installed(app);
    fill_updates(app);
    let n = state.outdated.borrow().len();
    app[note].set_caption(if n > 0 {
        format!(
            "{n} dependenc{} newer versions (Updates page).",
            if n == 1 { "y has" } else { "ies have" }
        )
    } else {
        "Changes are saved in the manifest at once.".to_string()
    });
    app.sync();
    app.show_modal(me);
    app.destroy(f);
    state.outcome.take()
}

/// Picks `d`'s features from `available` (the crate's, from the index;
/// empty offline: typed instead).  `(features, default features)`.
fn features_dialog(
    app: &mut App,
    d: &Dependency,
    available: &[String],
) -> Option<(Vec<String>, bool)> {
    if available.is_empty() {
        let typed = input_dialog(
            app,
            &format!("Features of {}", d.name),
            "Features (space separated; crates.io could not be reached to list them):",
            &d.features.join(" "),
        )?;
        return Some((
            typed
                .split([' ', ','])
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect(),
            d.default_features,
        ));
    }
    let f = app.create_form::<Form>();
    {
        let form = &mut app[f];
        form.form
            .set_caption(format!("Features of {} {}", d.name, d.version));
        form.form.ctl.set_size(420, 460);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Dialog);
    }
    let me = f.id();
    let defaults = app.create_control::<CheckBox>(Some(me), me);
    app[defaults].set_caption("Default features");
    app[defaults].ctl.set_bounds(12, 10, 300, 20);
    app[defaults].set_checked(d.default_features);
    let list = app.create_control::<CheckListBox>(Some(me), me);
    app[list].ctl.set_bounds(12, 36, 390, 340);
    let names: Vec<String> = available
        .iter()
        .filter(|f| *f != "default")
        .cloned()
        .collect();
    app[list].set_items(names.clone());
    for (i, n) in names.iter().enumerate() {
        app[list].set_checked(i, d.features.contains(n));
    }
    let ok = app.create_control::<Button>(Some(me), me);
    app[ok].ctl.set_caption("OK");
    app[ok].ctl.set_bounds(214, 388, 90, 26);
    app[ok].modal_result = ModalResult::Ok;
    app[ok].default = true;
    let cancel = app.create_control::<Button>(Some(me), me);
    app[cancel].ctl.set_caption("Cancel");
    app[cancel].ctl.set_bounds(312, 388, 90, 26);
    app[cancel].modal_result = ModalResult::Cancel;
    app[cancel].cancel = true;
    app.sync();
    let r = app.show_modal(me);
    let chosen: Vec<String> = names
        .iter()
        .enumerate()
        .filter(|(i, _)| app[list].checked(*i))
        .map(|(_, n)| n.clone())
        .collect();
    let default = app[defaults].checked();
    app.destroy(f);
    (r == ModalResult::Ok).then_some((chosen, default))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::widgetsets::text::TextWidgetset;

    /// The dialog's git and network calls run on a worker: the UI thread
    /// goes on at once and gets the result in a later message cycle.
    #[test]
    fn background_work_does_not_block_the_ui_thread() {
        let mut app = App::new(Box::new(
            TextWidgetset::scripted(Vec::<String>::new()).silent(),
        ));
        let got: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let g = got.clone();
        in_background(
            &app,
            move || {
                // Like a slow git ls-remote: it waits until the test lets it go.
                let _ = release_rx.recv_timeout(std::time::Duration::from_secs(10));
                "tags".to_string()
            },
            move |_app, v| *g.borrow_mut() = Some(v),
        );
        // Had in_background blocked, it would have waited out the 10 s above and `got` would be set.
        app.pump(2);
        assert!(got.borrow().is_none(), "still working");
        release_tx.send(()).unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while got.borrow().is_none() && std::time::Instant::now() < until {
            app.pump(1);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(got.borrow().as_deref(), Some("tags"));
    }
}
