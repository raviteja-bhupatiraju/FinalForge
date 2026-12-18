//! Typed application settings (feature `settings`; .NET
//! `ApplicationSettingsBase` / `Properties.Settings.Default`).
//!
//! The settings are an [`observable!`](crate::observable) object, so code
//! reads and writes them through typed getters and setters, and controls
//! bind to them like to any view model.  An [`AppSettings`] component
//! loads them from the user's configuration folder, saves them when they
//! change (`AutoSave`, at the next idle), keeps their defaults for
//! `reset`, and runs `OnUpgrade` when the file was written by another
//! `Version`.
//!
//! ```ignore
//! ccl::observable! {
//!     #[derive(Debug, Clone, PartialEq)]
//!     pub struct Prefs {
//!         theme, set_theme: String => Theme: Str;
//!         font_size, set_font_size: i64 => FontSize: Int;
//!         recent, set_recent: Vec<String> => Recent: Strings;
//!     }
//! }
//! impl Default for Prefs { /* the defaults */ }
//!
//! // In the form's OnCreate (AppSettings1 dropped on the form):
//! let prefs = ccl::binding::shared(Prefs::default());
//! app.with_taken_as::<AppSettings, _>(settings1, |app, s| s.attach(app, prefs.clone()));
//! prefs.borrow_mut().set_theme("Dark".into());   // saved at the next idle
//! // An `.rfm` binding: `object Binding1: Binding Source = AppSettings1
//! // SourcePath = 'Theme' Target = ComboBox1 TargetProperty = 'Text' end`.
//! ```
//!
//! Files: `FileName` (default `<program>.<ext>`) in the folder `Scope`
//! names: `ssUser` (`%APPDATA%\<AppName>`, `~/.config/<AppName>`),
//! `ssMachine` (`%PROGRAMDATA%\<AppName>`, `/etc/<AppName>`) or
//! `ssPortable` (beside the executable); an absolute `FileName` is used as
//! it is.  `Format`: `sfIni` and `sfJson` (CCL's storage back-ends) or
//! `sfToml` (feature `settings-toml`, the `toml` crate).  Programs that
//! already use serde can skip all this: serde + a config-folder crate do
//! the same for plain structs.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use crate::app::App;
use crate::binding::{Observable, Shared, Subscription};
use crate::component::{ClassRegistry, Component, ComponentBase};
use crate::event::Event;
use crate::extra::appstorage::{AppStorage, IniStorage, StorageBackend, application_name};
use crate::reflect::{ErasedHandler, PropError, PropInfo, PropKind, Reflect, Value};

crate::ccl_enum! {
    /// `Format`: the file format.
    #[derive(Default)]
    pub enum SettingsFormat {
        #[default]
        Ini => "sfIni",
        Json => "sfJson",
        /// Needs feature `settings-toml`; without it the file is JSON.
        Toml => "sfToml",
    }
}

crate::ccl_enum! {
    /// `Scope`: which folder the file is in.
    #[derive(Default)]
    pub enum SettingsScope {
        /// The user's configuration folder (.NET user scope).
        #[default]
        User => "ssUser",
        /// The machine-wide folder (.NET application scope; usually
        /// read-only for users: saving may fail, `OnError` says so).
        Machine => "ssMachine",
        /// Beside the executable (portable programs).
        Portable => "ssPortable",
    }
}

/// `OnSettingChanged`: the property that changed (`PropertyChanged`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingChangedArgs {
    pub name: String,
}

/// `OnUpgrade`: the file was saved by another `Version` (`from` is empty
/// for a file without one).  Migrate values here; the file is saved with
/// the new version afterwards.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingsUpgradeArgs {
    pub from: String,
    pub to: String,
}

/// `OnError`: loading or saving failed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingsErrorArgs {
    pub message: String,
}

/// The key the settings version is stored under, beside the values.
pub const VERSION_KEY: &str = "SettingsVersion";

/// The attached object: its dynamic view, the typed `Rc` (for
/// [`AppSettings::object`]) and the change subscription.
struct Attached {
    obj: Rc<RefCell<dyn Observable>>,
    typed: Rc<dyn Any>,
    sub: Subscription,
    /// Cleared on detach: the handler then does nothing, even when the
    /// object was borrowed and it could not be unsubscribed.
    live: Rc<Cell<bool>>,
}

/// The component base plus the attached object's properties, as
/// `published!` sees the base: the object's properties read and write
/// through the component (so a `Binding` whose `Source` is the component
/// reaches them) but are not streamed.
#[derive(Default)]
pub struct SettingsTail {
    pub base: ComponentBase,
    attached: Option<Attached>,
}

impl std::fmt::Debug for SettingsTail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SettingsTail(attached={})", self.attached.is_some())
    }
}

impl SettingsTail {
    fn object_has(&self, name: &str) -> bool {
        self.attached.as_ref().is_some_and(|a| {
            a.obj
                .try_borrow()
                .is_ok_and(|o| o.prop_info(name).is_some())
        })
    }
}

impl Reflect for SettingsTail {
    fn props(&self, out: &mut Vec<PropInfo>) {
        self.base.props(out);
        if let Some(a) = &self.attached
            && let Ok(o) = a.obj.try_borrow()
        {
            out.extend(
                o.prop_list()
                    .into_iter()
                    .filter(|p| p.kind != PropKind::Event)
                    .map(|p| PropInfo { stored: false, ..p }),
            );
        }
    }
    fn get_prop(&self, name: &str) -> Option<Value> {
        if self.base.prop_info(name).is_none() && self.object_has(name) {
            return self
                .attached
                .as_ref()?
                .obj
                .try_borrow()
                .ok()?
                .get_prop(name);
        }
        self.base.get_prop(name)
    }
    fn set_prop(&mut self, name: &str, value: Value) -> Result<(), PropError> {
        if self.base.prop_info(name).is_none() && self.object_has(name) {
            let a = self
                .attached
                .as_ref()
                .ok_or_else(|| PropError::NoSuchProperty(name.to_string()))?;
            let mut o = a
                .obj
                .try_borrow_mut()
                .map_err(|_| PropError::NoSuchProperty(name.to_string()))?;
            o.validate_property(name, &value)
                .map_err(PropError::Invalid)?;
            return o.set_prop(name, value);
        }
        self.base.set_prop(name, value)
    }
    fn enum_values(&self, name: &str) -> Option<Vec<&'static str>> {
        if self.base.prop_info(name).is_none() && self.object_has(name) {
            return self
                .attached
                .as_ref()?
                .obj
                .try_borrow()
                .ok()?
                .enum_values(name);
        }
        self.base.enum_values(name)
    }
    fn bind_event(&mut self, name: &str, handler: ErasedHandler) -> Result<(), PropError> {
        self.base.bind_event(name, handler)
    }
}

/// `AppSettings`: loads, saves and resets an `observable!` settings
/// object (see the module documentation).
pub struct AppSettings {
    pub(crate) tail: SettingsTail,
    file_name: String,
    app_name: String,
    format: SettingsFormat,
    scope: SettingsScope,
    section: String,
    version: String,
    auto_save: bool,
    auto_load: bool,
    /// The values the object had when attached (`Reset`).
    defaults: Vec<(&'static str, Value)>,
    /// Properties changed since the last idle (shared with the object's
    /// subscription).
    changed: Rc<RefCell<Vec<String>>>,
    dirty: Rc<Cell<bool>>,
    loading: Rc<Cell<bool>>,
    /// The last auto-save failed: not retried (and `OnError` not raised
    /// again) on every idle, only after the next change.
    auto_save_failed: bool,
    pub on_loaded: Event<()>,
    pub on_saving: Event<()>,
    pub on_setting_changed: Event<SettingChangedArgs>,
    pub on_upgrade: Event<SettingsUpgradeArgs>,
    pub on_error: Event<SettingsErrorArgs>,
}

impl std::fmt::Debug for AppSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AppSettings({:?}, {:?})", self.file_path(), self.format)
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            tail: SettingsTail::default(),
            file_name: String::new(),
            app_name: String::new(),
            format: SettingsFormat::Ini,
            scope: SettingsScope::User,
            section: "Settings".into(),
            version: String::new(),
            auto_save: true,
            auto_load: true,
            defaults: Vec::new(),
            changed: Rc::default(),
            dirty: Rc::default(),
            loading: Rc::default(),
            auto_save_failed: false,
            on_loaded: Event::new(),
            on_saving: Event::new(),
            on_setting_changed: Event::new(),
            on_upgrade: Event::new(),
            on_error: Event::new(),
        }
    }
}

impl AppSettings {
    crate::property! {
        /// `FileName`: the file (empty: `<program>.<ext>`); absolute paths
        /// ignore `Scope`.
        file_name, set_file_name: String;
        /// `AppName`: the folder in the configuration folder (empty: the
        /// executable's name).
        app_name, set_app_name: String;
        /// `Format`: INI, JSON or TOML.
        format, set_format: SettingsFormat;
        /// `Scope`: the user's, the machine's or the program's folder.
        scope, set_scope: SettingsScope;
        /// `Section`: the INI section / JSON or TOML table holding the
        /// values (empty: the top level).
        section, set_section: String;
        /// `Version`: the settings version saved with them (`OnUpgrade`).
        version, set_version: String;
        /// `AutoSave`: save at the next idle after a change.
        auto_save, set_auto_save: bool;
        /// `AutoLoad`: load when an object is attached.
        auto_load, set_auto_load: bool;
    }

    /// The file the settings are in.
    pub fn file_path(&self) -> PathBuf {
        let ext = match self.format {
            SettingsFormat::Ini => "ini",
            SettingsFormat::Json => "json",
            SettingsFormat::Toml if cfg!(feature = "settings-toml") => "toml",
            SettingsFormat::Toml => "json",
        };
        let name = if self.file_name.is_empty() {
            format!("{}.{ext}", application_name())
        } else {
            self.file_name.clone()
        };
        let p = PathBuf::from(&name);
        if p.is_absolute() {
            return p;
        }
        let app = if self.app_name.is_empty() {
            application_name()
        } else {
            self.app_name.clone()
        };
        let dir = match self.scope {
            SettingsScope::User => user_dir(),
            SettingsScope::Machine => machine_dir(),
            SettingsScope::Portable => {
                return std::env::current_exe()
                    .ok()
                    .and_then(|e| e.parent().map(|d| d.join(&name)))
                    .unwrap_or(p);
            }
        };
        dir.join(app).join(name)
    }

    /// Attaches the settings object: its current values become the
    /// defaults ([`AppSettings::reset`]), its changes are watched, and
    /// with `AutoLoad` the file is read into it now.
    pub fn attach<T: Observable>(&mut self, app: &mut App, obj: Shared<T>) {
        self.detach();
        let dynamic: Rc<RefCell<dyn Observable>> = obj.clone();
        self.defaults = snapshot(&*dynamic.borrow());
        let (changed, dirty, loading) = (
            self.changed.clone(),
            self.dirty.clone(),
            self.loading.clone(),
        );
        let live = Rc::new(Cell::new(true));
        let alive = live.clone();
        let sub = dynamic.borrow().notifier().subscribe(move |name| {
            if loading.get() || !alive.get() {
                return;
            }
            dirty.set(true);
            let mut c = changed.borrow_mut();
            if !c.iter().any(|n| n == name) {
                c.push(name.to_string());
            }
        });
        self.tail.attached = Some(Attached {
            obj: dynamic,
            typed: obj,
            sub,
            live,
        });
        if self.auto_load && !self.tail.base.is_designing() {
            self.load(app);
        }
    }

    /// Stops watching the object (it keeps its values).
    pub fn detach(&mut self) {
        if let Some(a) = self.tail.attached.take() {
            a.live.set(false);
            if let Ok(o) = a.obj.try_borrow() {
                o.notifier().unsubscribe(a.sub);
            }
        }
    }

    /// The attached object, if it is a `T`.
    pub fn object<T: Observable>(&self) -> Option<Shared<T>> {
        self.tail
            .attached
            .as_ref()?
            .typed
            .clone()
            .downcast::<RefCell<T>>()
            .ok()
    }

    /// Whether changes are waiting to be saved.
    pub fn is_dirty(&self) -> bool {
        self.dirty.get()
    }

    /// `Reload`: reads the file into the object (values missing from it
    /// keep theirs).  `false` when nothing is attached or reading failed
    /// (`OnError`).  A file of another `Version` runs `OnUpgrade` and is
    /// saved again.
    pub fn load(&mut self, app: &mut App) -> bool {
        let Some(obj) = self.tail.attached.as_ref().map(|a| a.obj.clone()) else {
            return false;
        };
        let path = self.file_path();
        // CCLCORE-24: an object the program holds mutably is reported, not panicked on.
        let Ok(mut o) = obj.try_borrow_mut() else {
            self.error(app, "the settings object is in use".into());
            return false;
        };
        self.loading.set(true);
        let result = read_file(&path, self.format, &self.section, &mut *o);
        drop(o);
        self.loading.set(false);
        let stored_version = match result {
            Ok(v) => v,
            Err(e) => {
                self.error(app, format!("{}: {e}", path.display()));
                return false;
            }
        };
        if let Ok(o) = obj.try_borrow() {
            o.notifier().notify("");
        }
        self.dirty.set(false);
        self.changed.borrow_mut().clear();
        crate::fire!(self.on_loaded, app, self, &mut ());
        if let Some(from) = stored_version
            && from != self.version
        {
            let mut a = SettingsUpgradeArgs {
                from,
                to: self.version.clone(),
            };
            crate::fire!(self.on_upgrade, app, self, &mut a);
            self.save(app);
        }
        true
    }

    /// `Save`: writes the object to the file (creating its folder).
    pub fn save(&mut self, app: &mut App) -> bool {
        let Some(obj) = self.tail.attached.as_ref().map(|a| a.obj.clone()) else {
            return false;
        };
        // CCLCORE-24: in use: nothing is written, the next idle tries again.
        if obj.try_borrow().is_err() {
            return false;
        }
        crate::fire!(self.on_saving, app, self, &mut ());
        let path = self.file_path();
        let Ok(o) = obj.try_borrow() else {
            return false;
        };
        let r = write_file(&path, self.format, &self.section, &self.version, &*o);
        drop(o);
        match r {
            Ok(()) => {
                self.dirty.set(false);
                self.auto_save_failed = false;
                true
            }
            Err(e) => {
                self.error(app, format!("{}: {e}", path.display()));
                false
            }
        }
    }

    /// `Reset`: the defaults (the values at `attach`) again; saved with
    /// `AutoSave`.
    pub fn reset(&mut self, app: &mut App) {
        let Some(obj) = self.tail.attached.as_ref().map(|a| a.obj.clone()) else {
            return;
        };
        let Ok(mut o) = obj.try_borrow_mut() else {
            self.error(app, "the settings object is in use".into());
            return;
        };
        for (name, v) in &self.defaults {
            let _ = o.set_prop(name, v.clone());
        }
    }

    fn error(&mut self, app: &mut App, message: String) {
        let mut a = SettingsErrorArgs { message };
        if self.on_error.is_assigned() {
            crate::fire!(self.on_error, app, self, &mut a);
        } else {
            app.handle_exception(a.message);
        }
    }
}

/// The stored, non-event values of `obj`.
fn snapshot(obj: &dyn Reflect) -> Vec<(&'static str, Value)> {
    obj.prop_list()
        .into_iter()
        .filter(|p| {
            p.stored
                && !matches!(
                    p.kind,
                    PropKind::Event | PropKind::Ref | PropKind::Collection
                )
        })
        .filter_map(|p| obj.get_prop(p.name).map(|v| (p.name, v)))
        .collect()
}

fn user_dir() -> PathBuf {
    #[cfg(windows)]
    let d = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let d = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    d.unwrap_or_else(std::env::temp_dir)
}

fn machine_dir() -> PathBuf {
    #[cfg(windows)]
    return std::env::var_os("PROGRAMDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    #[cfg(not(windows))]
    PathBuf::from("/etc")
}

/// A storage back-end for `format` on `path` (JSON for TOML without
/// `settings-toml`).
fn backend(
    path: &std::path::Path,
    format: SettingsFormat,
) -> std::io::Result<Box<dyn StorageBackend>> {
    Ok(match format {
        SettingsFormat::Ini => Box::new(IniStorage::open(path)?),
        _ => Box::new(crate::extra::jsonstorage::JsonFileBackend::open(path)?),
    })
}

/// Moves a settings file that cannot be parsed to `<file>.corrupt` (an older
/// one is replaced), so that saving can start afresh and the user's old text
/// is still there (CCLCORE-11).  `true` when the file was moved.
fn quarantine(path: &std::path::Path) -> bool {
    let mut bad = path.as_os_str().to_owned();
    bad.push(".corrupt");
    std::fs::rename(path, std::path::PathBuf::from(bad)).is_ok()
}

fn joined(section: &str, name: &str) -> String {
    if section.is_empty() {
        name.to_string()
    } else {
        format!("{section}/{name}")
    }
}

/// Reads settings file `path` into `obj`; the stored version (`None`: no
/// file).
pub fn read_file(
    path: &std::path::Path,
    format: SettingsFormat,
    section: &str,
    obj: &mut dyn Reflect,
) -> std::io::Result<Option<String>> {
    if !path.exists() {
        return Ok(None);
    }
    #[cfg(feature = "settings-toml")]
    if format == SettingsFormat::Toml {
        return toml_io::read(path, section, obj);
    }
    let storage = AppStorage::with_backend(backend(path, format)?);
    storage.read_persistent(section, obj, true);
    let v = joined(section, VERSION_KEY);
    Ok(Some(if storage.value_stored(&v) {
        storage.read_string(&v, "")
    } else {
        String::new()
    }))
}

/// Writes `obj` (and `version`) to settings file `path`, keeping the
/// file's other sections.
pub fn write_file(
    path: &std::path::Path,
    format: SettingsFormat,
    section: &str,
    version: &str,
    obj: &dyn Reflect,
) -> std::io::Result<()> {
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir)?;
    }
    #[cfg(feature = "settings-toml")]
    if format == SettingsFormat::Toml {
        return match toml_io::write(path, section, version, obj) {
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData && quarantine(path) => {
                toml_io::write(path, section, version, obj)
            }
            r => r,
        };
    }
    let backend = match backend(path, format) {
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData && quarantine(path) => {
            backend(path, format)?
        }
        r => r?,
    };
    let mut storage = AppStorage::with_backend(backend);
    if section.is_empty() {
        for p in obj.prop_list() {
            storage.delete_sub_tree(p.name);
            storage.delete_value(p.name);
        }
    } else {
        storage.delete_sub_tree(section);
    }
    storage.write_persistent(section, obj, true);
    if !version.is_empty() {
        storage.write_string(&joined(section, VERSION_KEY), version);
    }
    storage.flush()
}

#[cfg(feature = "settings-toml")]
mod toml_io {
    use super::*;
    use toml::{Table, Value as T};

    fn to_toml(v: &Value) -> Option<T> {
        Some(match v {
            Value::Bool(b) => T::Boolean(*b),
            Value::Int(i) => T::Integer(*i),
            Value::Float(f) => T::Float(*f),
            Value::List(l) => T::Array(l.iter().map(|s| T::String(s.clone())).collect()),
            Value::Nil | Value::Ref(_) | Value::Method(_) | Value::Items(_) => return None,
            other => T::String(other.to_text()),
        })
    }

    fn from_toml(v: &T, kind: PropKind) -> Option<Value> {
        Some(match (kind, v) {
            (PropKind::Bool, T::Boolean(b)) => Value::Bool(*b),
            (PropKind::Int, T::Integer(i)) => Value::Int(*i),
            (PropKind::Float, T::Float(f)) => Value::Float(*f),
            (PropKind::Float, T::Integer(i)) => Value::Float(*i as f64),
            (PropKind::Strings, T::Array(a)) => Value::List(
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect(),
            ),
            (PropKind::Ident, T::String(s)) => Value::Ident(s.clone()),
            (PropKind::Color, T::String(s)) => Value::Color(crate::types::Color::from_rfm(s)?),
            (_, T::String(s)) => Value::Str(s.clone()),
            _ => return None,
        })
    }

    fn write_obj(t: &mut Table, obj: &dyn Reflect) {
        for p in obj.prop_list() {
            if !p.stored {
                continue;
            }
            match p.kind {
                PropKind::Object => {
                    if let Some(s) = obj.sub_object(p.name) {
                        let mut sub = Table::new();
                        write_obj(&mut sub, s);
                        t.insert(p.name.to_string(), T::Table(sub));
                    }
                }
                PropKind::Event | PropKind::Ref | PropKind::Collection => {}
                _ => {
                    if let Some(v) = obj.get_prop(p.name).as_ref().and_then(to_toml) {
                        t.insert(p.name.to_string(), v);
                    }
                }
            }
        }
    }

    fn read_obj(t: &Table, obj: &mut dyn Reflect) {
        for p in obj.prop_list() {
            if !p.stored {
                continue;
            }
            let Some(v) = t
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(p.name))
                .map(|(_, v)| v)
            else {
                continue;
            };
            match (p.kind, v) {
                (PropKind::Object, T::Table(sub)) => {
                    if let Some(s) = obj.sub_object_mut(p.name) {
                        read_obj(sub, s);
                    }
                }
                (PropKind::Event | PropKind::Ref | PropKind::Collection | PropKind::Object, _) => {}
                (kind, v) => {
                    if let Some(val) = from_toml(v, kind) {
                        let _ = obj.set_prop(p.name, val);
                    }
                }
            }
        }
    }

    fn load_table(path: &std::path::Path) -> std::io::Result<Table> {
        match std::fs::read_to_string(path) {
            Ok(text) => text
                .parse::<Table>()
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Table::new()),
            Err(e) => Err(e),
        }
    }

    /// The table at `section` (`a/b` or `a.b`), made when `create`.
    fn table_at<'a>(root: &'a mut Table, section: &str, create: bool) -> Option<&'a mut Table> {
        let mut cur = root;
        for part in section.split(['/', '.']).filter(|s| !s.is_empty()) {
            // A value of that name is not replaced (the caller reports it).
            if create && cur.get(part).is_none() {
                cur.insert(part.to_string(), T::Table(Table::new()));
            }
            cur = match cur.get_mut(part)? {
                T::Table(t) => t,
                _ => return None,
            };
        }
        Some(cur)
    }

    pub(super) fn read(
        path: &std::path::Path,
        section: &str,
        obj: &mut dyn Reflect,
    ) -> std::io::Result<Option<String>> {
        let mut root = load_table(path)?;
        let Some(t) = table_at(&mut root, section, false) else {
            return Ok(Some(String::new()));
        };
        read_obj(t, obj);
        Ok(Some(
            t.get(VERSION_KEY)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        ))
    }

    pub(super) fn write(
        path: &std::path::Path,
        section: &str,
        version: &str,
        obj: &dyn Reflect,
    ) -> std::io::Result<()> {
        let mut root = load_table(path)?;
        let t = table_at(&mut root, section, true).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("'{section}' is not a table"),
            )
        })?;
        for p in obj.prop_list() {
            t.remove(p.name);
        }
        write_obj(t, obj);
        t.remove(VERSION_KEY);
        if !version.is_empty() {
            t.insert(VERSION_KEY.to_string(), T::String(version.to_string()));
        }
        crate::fsutil::write_atomic(path, root.to_string().as_bytes())
    }
}

crate::impl_component!(AppSettings, class = "AppSettings", base = tail.base);

impl Component for AppSettings {
    fn wants_idle(&self) -> bool {
        !self.changed.borrow().is_empty()
            || (self.dirty.get() && self.auto_save && !self.auto_save_failed)
    }
    fn idle(&mut self, app: &mut App) {
        let changed: Vec<String> = std::mem::take(&mut *self.changed.borrow_mut());
        if !changed.is_empty() {
            self.auto_save_failed = false;
        }
        for name in changed {
            let mut a = SettingChangedArgs { name };
            crate::fire!(self.on_setting_changed, app, self, &mut a);
        }
        if self.dirty.get()
            && self.auto_save
            && !self.auto_save_failed
            && !self.tail.base.is_designing()
            && !self.save(app)
        {
            self.auto_save_failed = true;
        }
    }
    fn binding_stamp(&self) -> u64 {
        self.tail
            .attached
            .as_ref()
            .and_then(|a| a.obj.try_borrow().ok().map(|o| o.notifier().version()))
            .unwrap_or(0)
    }
    fn before_destruction(&mut self, app: &mut App) {
        if self.dirty.get() && self.auto_save && !self.tail.base.is_designing() {
            self.save(app);
        }
        self.detach();
    }
}

crate::published! {
    impl AppSettings {
        @base tail;
        #[meta(editor = "file", filter = "Settings files (*.ini;*.toml;*.json)|*.ini;*.toml;*.json|All files (*.*)|*.*")] FileName: Str (file_name, set_file_name);
        AppName: Str (app_name, set_app_name);
        Format: Ident (format, set_format);
        Scope: Ident (scope, set_scope);
        Section: Str (section, set_section);
        Version: Str (version, set_version);
        AutoSave: Bool (auto_save, set_auto_save);
        AutoLoad: Bool (auto_load, set_auto_load);
        OnLoaded: Event (on_loaded);
        OnSaving: Event (on_saving);
        OnSettingChanged: Event (on_setting_changed);
        OnUpgrade: Event (on_upgrade);
        OnError: Event (on_error);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<AppSettings>();
    use crate::event::register_args_type as args;
    args::<SettingChangedArgs>("ccl::settings::SettingChangedArgs");
    args::<SettingsUpgradeArgs>("ccl::settings::SettingsUpgradeArgs");
    args::<SettingsErrorArgs>("ccl::settings::SettingsErrorArgs");
}
