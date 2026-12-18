//! Live data at design time (Delphi's datasets that show their rows in
//! the designer while `Active = True`), the IDE's side; the mechanism is
//! [`ccl::livedata`].
//!
//! * A dataset whose `Active` is set to True in the Object Inspector
//!   opens at once; when it cannot, why is shown (status bar, Messages)
//!   without a dialog, and it is left closed (`Active` back to False, as
//!   in Delphi).  Datasets that fail to open when a form loads are
//!   reported the same way, once.
//! * Data-aware controls and bindings show the open datasets' values,
//!   one way, without marking the form modified or reaching its `.rfm`.
//! * The designer's "Live Data" switch turns it off for every form: the
//!   datasets close (their `Active` stays) and the controls show their
//!   designed values again.
//! * A form that uses a data module's components (`DataModule1.CustomersSource`)
//!   gets a copy of that module loaded beside it from the project's
//!   `.rfm`, designed (so it opens only while live data is on), so its
//!   references resolve and its controls show the module's data.
//! * Connections never prompt while designing: servers take `Password`
//!   or `PasswordEnv` (an environment variable), SQLite and files need
//!   none.  Test Connection in the database wizard is where a password
//!   is typed.
//!
//! A program opens a dataset streamed with `Active = True` when its form
//! loads (on the first idle cycle, before the user can act), as Delphi
//! opens it in `Loaded`: design and run time agree.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use ccl::app::App;
use ccl::component::ComponentId;

/// A data module loaded for the references of the designed form.
struct ModuleCopy {
    name: String,
    path: PathBuf,
    stamp: Option<std::time::SystemTime>,
    root: ComponentId,
}

thread_local! {
    static MODULES: RefCell<Vec<ModuleCopy>> = const { RefCell::new(Vec::new()) };
}

/// The forms an `.rfm` text refers to: `Source = DataModule1.CustomersSource`
/// names `DataModule1`.
pub fn referenced_forms(text: &str) -> Vec<String> {
    let ident = |s: &str| {
        !s.is_empty()
            && s.chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || c == '_')
            && s.chars().all(|c| c.is_alphanumeric() || c == '_')
    };
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let Some((_, value)) = line.split_once(" = ") else {
            continue;
        };
        let Some((form, comp)) = value.trim().split_once('.') else {
            continue;
        };
        if ident(form)
            && ident(comp)
            && !form.eq_ignore_ascii_case("Owner")
            && !out.iter().any(|f| f.eq_ignore_ascii_case(form))
        {
            out.push(form.to_string());
        }
    }
    out
}

/// The name and class in an `.rfm` text's first line.
fn head(text: &str) -> Option<(String, String)> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let (name, class) = line
        .strip_prefix("object ")
        .or_else(|| line.strip_prefix("inherited "))?
        .split_once(':')?;
    Some((name.trim().to_string(), class.trim().to_string()))
}

/// The top-level component named `name`, other than `except`.
fn loaded_form(app: &App, name: &str, except: Option<ComponentId>) -> Option<ComponentId> {
    app.registry
        .iter()
        .find(|(id, c)| {
            Some(*id) != except && c.base().owner().is_none() && c.name().eq_ignore_ascii_case(name)
        })
        .map(|(id, _)| id)
}

fn unload(app: &mut App, m: &ModuleCopy) {
    if app.exists(m.root) {
        app.destroy(m.root);
    }
}

/// Before `rfm` is loaded into the designer (on `design_root`): the
/// project's data modules (those it refers to, and every other one, so
/// the Object Inspector can offer their components: `ShopData.CustomersSource`)
/// are loaded beside it (made again when their files changed), and those
/// it no longer needs are dropped, as is a copy of the form itself (it is
/// about to be designed).  `dir`: where the project's `.rfm` files are.
/// The modules loaded.
pub fn prepare_load(
    app: &mut App,
    rfm: &Path,
    dir: &Path,
    design_root: Option<ComponentId>,
) -> Vec<String> {
    let text = std::fs::read_to_string(rfm).unwrap_or_default();
    let own = head(&text).map(|h| h.0).unwrap_or_default();
    let mut wanted: Vec<String> = referenced_forms(&text)
        .into_iter()
        .filter(|f| !f.eq_ignore_ascii_case(&own))
        .collect();
    let files: Vec<PathBuf> = super::workspace::project_files(dir)
        .into_iter()
        .filter(|f| {
            f.extension().is_some_and(|e| e.eq_ignore_ascii_case("rfm")) && f.as_path() != rfm
        })
        .collect();
    for f in &files {
        if let Some((name, class)) = std::fs::read_to_string(f).ok().as_deref().and_then(head)
            && class.eq_ignore_ascii_case("DataModule")
            && !name.eq_ignore_ascii_case(&own)
            && !wanted.iter().any(|w| w.eq_ignore_ascii_case(&name))
        {
            wanted.push(name);
        }
    }
    // Copies not wanted any more (or of the form about to be designed).
    let gone: Vec<ModuleCopy> = MODULES.with(|m| {
        let mut m = m.borrow_mut();
        let (keep, gone): (Vec<ModuleCopy>, Vec<ModuleCopy>) =
            std::mem::take(&mut *m).into_iter().partition(|c| {
                app.exists(c.root)
                    && wanted.iter().any(|w| w.eq_ignore_ascii_case(&c.name))
                    && std::fs::metadata(&c.path).and_then(|md| md.modified()).ok() == c.stamp
            });
        *m = keep;
        gone
    });
    for g in &gone {
        unload(app, g);
    }
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut loaded = Vec::new();
    for name in wanted {
        if MODULES.with(|m| {
            m.borrow()
                .iter()
                .any(|c| c.name.eq_ignore_ascii_case(&name))
        }) || loaded_form(app, &name, design_root).is_some()
        {
            continue;
        }
        let Some((path, text)) = files.iter().find_map(|f| {
            let t = std::fs::read_to_string(f).ok()?;
            head(&t)
                .filter(|(n, _)| n.eq_ignore_ascii_case(&name))
                .map(|_| (f.clone(), t))
        }) else {
            continue;
        };
        let Ok(report) = ccl::rfm::load(app, &text) else {
            continue;
        };
        let Some(root) = report.root else { continue };
        super::mark_designing(app, root, true);
        let stamp = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        MODULES.with(|m| {
            m.borrow_mut().push(ModuleCopy {
                name: name.clone(),
                path,
                stamp,
                root,
            })
        });
        loaded.push(name);
    }
    loaded
}

/// The data modules loaded for the designed form's references.
pub fn module_copies() -> Vec<(String, ComponentId)> {
    MODULES.with(|m| {
        m.borrow()
            .iter()
            .map(|c| (c.name.clone(), c.root))
            .collect()
    })
}

/// The datasets the designer may open: those of `root` and of the data
/// modules loaded for it.
pub fn designed_data_sets(app: &App, root: ComponentId) -> Vec<ComponentId> {
    let mut roots = vec![root];
    roots.extend(module_copies().into_iter().map(|(_, r)| r));
    roots
        .into_iter()
        .flat_map(|r| app.registry.owned_by(r))
        .filter(|id| app.get_dyn(*id).is_some_and(|c| c.as_data_set().is_some()))
        .collect()
}

/// Whether any of `root`'s datasets (or its modules') has `Active = True`.
pub fn any_active(app: &App, root: ComponentId) -> bool {
    designed_data_sets(app, root).into_iter().any(|d| {
        app.get_dyn(d)
            .and_then(|c| c.get_prop("Active"))
            .and_then(|v| v.as_bool())
            == Some(true)
    })
}

/// Opens the designed dataset `id` now (its `Active` was just set): `Err`
/// says why it did not open (it is left closed).  Live data off: nothing
/// opens.
pub fn open_now(app: &mut App, id: ComponentId) -> Result<(), String> {
    if !ccl::livedata::enabled() {
        return Ok(());
    }
    let r = app.open_data_set(id);
    // Bound controls show the record at once, not on the next idle cycle.
    ccl::db::sync_bindings(app);
    app.sync();
    r
}

/// The open errors already reported (dataset name, message), so each is
/// told once.
#[derive(Debug, Default)]
pub struct ErrorWatch {
    reported: Vec<(String, String)>,
}

impl ErrorWatch {
    /// The datasets of `root` (and its modules) that failed to open since
    /// the last look: "Name: why".
    pub fn new_errors(&mut self, app: &App, root: ComponentId) -> Vec<String> {
        let mut out = Vec::new();
        let mut current = Vec::new();
        for id in designed_data_sets(app, root) {
            let Some(core) = ccl::db::data_set(app, id) else {
                continue;
            };
            let Some(e) = core.last_error.clone().filter(|_| !core.active()) else {
                continue;
            };
            let name = app
                .get_dyn(id)
                .map(|c| c.name().to_string())
                .unwrap_or_default();
            if !self.reported.contains(&(name.clone(), e.clone())) {
                out.push(format!("{name}: {e}"));
            }
            current.push((name, e));
        }
        self.reported = current;
        out
    }
    /// `name`'s error was reported already (by an Object Inspector edit).
    pub fn note(&mut self, name: &str, error: &str) {
        let k = (name.to_string(), error.to_string());
        if !self.reported.contains(&k) {
            self.reported.push(k);
        }
    }
}
