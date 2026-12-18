//! Localization (N9, feature `i18n`): CCL's GUI side of it.  Message
//! formats, plural rules and catalog formats belong to Fluent and gettext
//! (features `i18n-fluent` and `i18n-gettext`); CCL owns what has to know
//! forms, `.rfm` files and the controls.
//!
//! * **Culture deltas** ([`delta`]): `Form1.de.rfm` beside `Form1.rfm`
//!   holds what German changes (captions, hints, wider buttons).  A form
//!   loads with the UI culture's delta merged in.
//! * **Runtime switch**: [`set_ui_culture`] re-applies the deltas (and the
//!   catalog strings, the built-in captions, `BiDiMode`) to the open forms;
//!   [`on_culture_change`] tells the program.  [`set_culture`] also
//!   switches the number and date formats.
//! * **`tr!` and `resourcestring!`** (crate root): strings in code, looked
//!   up in the catalogs ([`catalog`]: `.po`, simple `.ftl`; `.mo` and full
//!   Fluent with the features).  [`extract`] writes the strings of `.rfm`
//!   files and sources as a `.po` template or an `.ftl` file.
//! * **Built-in captions** ([`builtin`]): dialog buttons, the navigator's
//!   hints, the standard actions, the print dialogs, the calendar, in
//!   English, German, French and Spanish ([`crate::bstr!`]).
//! * **[`FormatSettings`]** ([`locale`]): separators, date patterns, names
//!   and the first weekday from the OS, used by NumberBox, DateEdit,
//!   MonthCalendar, `Field.DisplayFormat` and chart marks.
//! * **`BiDiMode`** ([`bidi`]): right-to-left reading and mirrored layout.
//!
//! A program calls [`ccl::i18n_setup!(app)`](crate::i18n_setup) once (Final
//! Forge writes it): the catalogs and deltas of `locale/` beside the
//! program and of the project's `src/` are loaded, and the UI culture is
//! the OS's.  Without the call the UI culture is empty (the forms as
//! designed) and the formats are the OS's.

pub mod bidi;
mod builtin;
pub mod catalog;
pub mod delta;
pub mod extract;
#[cfg(feature = "i18n-fluent")]
pub mod fluent;
#[cfg(feature = "i18n-gettext")]
pub mod gettext;
pub mod locale;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use crate::app::App;
use crate::component::{ComponentId, ComponentStateFlag};
use crate::ctlext::BiDiMode;
use crate::reflect::{PropKind, Value};

pub use bidi::{
    application_bidi_mode, apply_bidi, bidi_mode_of, flip_children, is_right_to_left,
    set_application_bidi_mode,
};
pub use catalog::{Catalog, FtlCatalog, PoCatalog, ftl_key};
pub use delta::{Delta, DeltaEntry};
pub use locale::{FormatSettings, os_culture, os_ui_culture};

/// The string properties that are translated (deltas may set any).
pub const LOCALIZABLE_PROPERTIES: &[&str] = &[
    "Caption",
    "Hint",
    "Text",
    "TextHint",
    "Title",
    "Filter",
    "DisplayLabel",
    "Description",
    "HeaderText",
    "Placeholder",
    "Items",
    "Lines",
];

pub(crate) struct State {
    ui_culture: String,
    /// `culture_chain(ui_culture)`, kept with it (looked up per string).
    ui_chain: Vec<String>,
    format: Rc<FormatSettings>,
    app_bidi: BiDiMode,
    catalogs: Vec<(String, Box<dyn Catalog>)>,
    /// (form name, culture), lower case.
    deltas: HashMap<(String, String), Delta>,
    /// Per form: what the culture changed, `(component, its name,
    /// property)` -> the value before.  Undone by id: unnamed components
    /// share the name `""` with the form itself.
    originals: HashMap<ComponentId, Vec<(ComponentId, String, String, Value)>>,
    listeners: Vec<fn(&mut App)>,
    extra_builtin: Vec<(String, String, &'static str)>,
    auto_apply: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        ui_culture: String::new(),
        ui_chain: Vec::new(),
        format: Rc::new(FormatSettings::invariant()),
        app_bidi: BiDiMode::LeftToRight,
        catalogs: Vec::new(),
        deltas: HashMap::new(),
        originals: HashMap::new(),
        listeners: Vec::new(),
        extra_builtin: Vec::new(),
        auto_apply: true,
    });
}

pub(crate) fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// Installs localization in `app` (`App::lean` calls it with the
/// feature): the extension properties (`BiDiMode`) and the formats of the
/// OS locale (as the widgetset reports them; the headless one reports
/// none, so tests keep the invariant formats).
pub fn install(app: &mut App) {
    crate::ctlext::install();
    let os = app.widgetset().locale_settings();
    if let Some(f) = os {
        set_format_settings(f);
    }
}

/// What [`crate::i18n_setup!`] does: loads `locale/` beside the program
/// and `src_dir` (the project's sources while developing), then takes
/// the OS's UI culture.
pub fn setup(app: &mut App, src_dir: &str) {
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.join("locale")))
    {
        load_dir(&dir);
    }
    if let Ok(dir) = std::env::var("CCL_LOCALE_DIR") {
        load_dir(Path::new(&dir));
    }
    load_dir(Path::new(src_dir));
    let culture = std::env::var("CCL_UI_CULTURE").unwrap_or_else(|_| os_ui_culture());
    set_ui_culture(app, &culture);
}

/// Whether loaded forms get the UI culture and `BiDiMode` (default true;
/// a designer turns it off, so that it edits forms as designed).
pub fn set_auto_apply(on: bool) {
    with_state(|s| s.auto_apply = on);
}

// ---- cultures -------------------------------------------------------------------

/// The UI culture (`de-DE`; empty: the forms as designed, English
/// built-in strings).
pub fn ui_culture() -> String {
    with_state(|s| s.ui_culture.clone())
}

/// `culture` and its language, lower case (`de-AT` -> `de-at`, `de`).
pub fn culture_chain(culture: &str) -> Vec<String> {
    let c = culture.trim().replace('_', "-").to_ascii_lowercase();
    if c.is_empty() {
        return Vec::new();
    }
    let mut out = vec![c.clone()];
    let mut cur = c.as_str();
    while let Some((head, _)) = cur.rsplit_once('-') {
        out.push(head.to_string());
        cur = head;
    }
    out
}

/// Whether `culture` is written right to left (Arabic, Hebrew, Persian,
/// Urdu, ...).
pub fn is_rtl_culture(culture: &str) -> bool {
    matches!(
        locale::language_of(culture).as_str(),
        "ar" | "he" | "iw" | "fa" | "ur" | "ps" | "sd" | "ug" | "yi" | "dv" | "ckb"
    )
}

/// Sets the UI culture and re-applies it to every open form: the previous
/// culture's changes are undone, then this one's delta, catalog strings
/// and built-in captions are applied; a right-to-left culture makes the
/// application `bdRightToLeft`.  Listeners ([`on_culture_change`]) run
/// last.  The number and date formats stay ([`set_culture`] changes
/// both).
pub fn set_ui_culture(app: &mut App, culture: &str) {
    let rtl = is_rtl_culture(culture);
    with_state(|s| {
        s.ui_culture = culture.trim().to_string();
        s.ui_chain = culture_chain(&s.ui_culture);
        s.app_bidi = if rtl {
            BiDiMode::RightToLeft
        } else if s.app_bidi == BiDiMode::RightToLeft {
            BiDiMode::LeftToRight
        } else {
            s.app_bidi
        };
    });
    for f in root_forms(app) {
        apply_culture(app, f);
        apply_bidi(app, f);
        for id in app.descendants(f) {
            app.invalidate(id);
        }
    }
    for l in with_state(|s| s.listeners.clone()) {
        l(app);
    }
}

/// [`set_ui_culture`], and the formats of `culture` (the OS's when it is
/// the OS culture, else CCL's data for its language; unknown: unchanged).
pub fn set_culture(app: &mut App, culture: &str) {
    let os = os_culture();
    let lang = locale::language_of(culture);
    let f =
        if !os.is_empty() && locale::language_of(&os) == lang && os.eq_ignore_ascii_case(culture) {
            FormatSettings::from_os()
        } else {
            FormatSettings::for_culture(culture).unwrap_or_else(|| (*format_settings()).clone())
        };
    set_format_settings(f);
    set_ui_culture(app, culture);
}

/// Calls `f` after every [`set_ui_culture`] (rebuild texts made in code).
pub fn on_culture_change(f: fn(&mut App)) {
    with_state(|s| {
        if !s.listeners.iter().any(|x| std::ptr::fn_addr_eq(*x, f)) {
            s.listeners.push(f);
        }
    });
}

/// The cultures with catalogs or deltas loaded.
pub fn available_cultures() -> Vec<String> {
    with_state(|s| {
        let mut v: Vec<String> = s
            .catalogs
            .iter()
            .map(|(c, _)| c.clone())
            .chain(s.deltas.keys().map(|(_, c)| c.clone()))
            .collect();
        v.sort();
        v.dedup();
        v
    })
}

// ---- formats ----------------------------------------------------------------------

/// The formats in use (shared; cheap to clone).
pub fn format_settings() -> Rc<FormatSettings> {
    with_state(|s| s.format.clone())
}

/// Replaces the formats in use (repaint to show them).
pub fn set_format_settings(f: FormatSettings) {
    with_state(|s| s.format = Rc::new(f));
}

/// A number formatted in the invariant style, with the current
/// separators (what the number controls call).
pub fn localize_number(invariant: String) -> String {
    let f = format_settings();
    if f.decimal_separator == '.' && f.thousand_separator == Some(',') {
        invariant
    } else {
        f.localize_number(&invariant)
    }
}

/// A number typed with the current separators, as `str::parse` reads it.
pub fn delocalize_number(text: &str) -> String {
    let f = format_settings();
    // The invariant style is read as before (`1234,5` too).
    if f.decimal_separator == '.' && f.thousand_separator == Some(',') {
        text.to_string()
    } else {
        f.delocalize_number(text)
    }
}

// ---- built-in strings -------------------------------------------------------------

/// The UI culture's text of a built-in CCL string (`"Cancel"` ->
/// `"Abbrechen"`): added translations, then the shipped table, else the
/// English text.
pub fn builtin(english: &str) -> &str {
    let found = with_state(|s| {
        let chain = &s.ui_chain;
        chain
            .iter()
            .find_map(|c| {
                s.extra_builtin
                    .iter()
                    .find(|(cul, en, _)| cul == c && en == english)
                    .map(|(_, _, t)| *t)
            })
            .or_else(|| {
                chain
                    .iter()
                    .find_map(|c| builtin::column(c))
                    .and_then(|col| builtin::lookup(english, col))
            })
    });
    found.unwrap_or(english)
}

/// Adds (or overrides) the translation of built-in strings for `culture`:
/// `(english, translation)` pairs.  (The texts are kept for the life of
/// the program: add each language once.)
pub fn add_builtin_translations(culture: &str, pairs: &[(&str, &str)]) {
    let c = culture.to_ascii_lowercase();
    with_state(|s| {
        for (en, t) in pairs {
            s.extra_builtin
                .retain(|(cul, e, _)| !(cul == &c && e == en));
            let t: &'static str = Box::leak(t.to_string().into_boxed_str());
            s.extra_builtin.push((c.clone(), en.to_string(), t));
        }
    });
}

/// The English text of `text` when it is a built-in string in a shipped
/// language.
pub fn builtin_english(text: &str) -> Option<&'static str> {
    builtin::english_of(text)
}

/// The English built-in strings (what the extractor and translators see).
pub fn builtin_strings() -> Vec<&'static str> {
    builtin::STRINGS.iter().map(|r| r.0).collect()
}

// ---- catalogs and tr! ---------------------------------------------------------------

/// Adds a catalog for `culture` (later ones win).
pub fn add_catalog(culture: &str, catalog: Box<dyn Catalog>) {
    let c = culture.to_ascii_lowercase().replace('_', "-");
    with_state(|s| s.catalogs.insert(0, (c, catalog)));
}

/// Removes every catalog and delta (tests; a program reloading its files).
pub fn clear() {
    with_state(|s| {
        s.catalogs.clear();
        s.deltas.clear();
        s.extra_builtin.clear();
    });
}

/// Adds the `.po` text of `culture`.
pub fn load_po(culture: &str, text: &str) {
    add_catalog(culture, Box::new(PoCatalog::parse(text)));
}

/// Adds the `.ftl` text of `culture` (through Fluent with `i18n-fluent`).
pub fn load_ftl(culture: &str, text: &str) {
    #[cfg(feature = "i18n-fluent")]
    if let Ok(c) = fluent::FluentCatalog::parse(culture, text) {
        add_catalog(culture, Box::new(c));
        return;
    }
    add_catalog(culture, Box::new(FtlCatalog::parse(text)));
}

/// Registers a culture delta (`.rfm` text naming its form).
pub fn register_delta(culture: &str, text: &str) -> Result<(), crate::rfm::RfmError> {
    let d = Delta::parse(text)?;
    let key = (
        d.form.to_ascii_lowercase(),
        culture.to_ascii_lowercase().replace('_', "-"),
    );
    with_state(|s| s.deltas.insert(key, d));
    Ok(())
}

/// The delta registered for form `form` and exactly `culture`.
pub fn delta_of(form: &str, culture: &str) -> Option<Delta> {
    with_state(|s| {
        s.deltas
            .get(&(form.to_ascii_lowercase(), culture.to_ascii_lowercase()))
            .cloned()
    })
}

/// Loads one file by its name: `de.po`, `messages.de.po`, `fr.ftl`,
/// `es.mo` (with `i18n-gettext`), `Form1.de.rfm`.  Whether it was one.
pub fn load_file(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let stem = path.file_stem().and_then(|e| e.to_str()).unwrap_or("");
    let culture = || {
        let last = stem.rsplit('.').next().unwrap_or(stem);
        if delta::is_culture_name(last) {
            Some(last.to_string())
        } else {
            // `de/messages.po`.
            path.parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .filter(|n| delta::is_culture_name(n))
                .map(str::to_string)
        }
    };
    match ext.as_str() {
        "rfm" | "lfm" => match (delta::culture_of_file(path), std::fs::read_to_string(path)) {
            (Some(c), Ok(text)) => register_delta(&c, &text).is_ok(),
            _ => false,
        },
        "po" => match (culture(), std::fs::read_to_string(path)) {
            (Some(c), Ok(text)) => {
                load_po(&c, &text);
                true
            }
            _ => false,
        },
        "ftl" => match (culture(), std::fs::read_to_string(path)) {
            (Some(c), Ok(text)) => {
                load_ftl(&c, &text);
                true
            }
            _ => false,
        },
        #[cfg(feature = "i18n-gettext")]
        "mo" => match (culture(), std::fs::read(path)) {
            (Some(c), Ok(data)) => match gettext::MoCatalog::parse(&data) {
                Ok(cat) => {
                    add_catalog(&c, Box::new(cat));
                    true
                }
                Err(_) => false,
            },
            _ => false,
        },
        _ => false,
    }
}

/// Loads every catalog and delta in `dir` and its culture folders
/// (`dir/de/*.po`); how many files.
pub fn load_dir(dir: &Path) -> usize {
    load_dir_at(dir, true)
}

/// One level of culture folders only (a `de` link to its own parent
/// would otherwise recurse for ever).
fn load_dir_at(dir: &Path, folders: bool) -> usize {
    let mut n = 0;
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            if folders
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(delta::is_culture_name)
            {
                n += load_dir_at(&p, false);
            }
        } else if load_file(&p) {
            n += 1;
        }
    }
    n
}

fn lookup(f: impl Fn(&dyn Catalog) -> Option<String>) -> Option<String> {
    with_state(|s| {
        s.ui_chain.iter().find_map(|c| {
            s.catalogs
                .iter()
                .filter(|(cc, _)| cc == c)
                .find_map(|(_, cat)| f(cat.as_ref()))
        })
    })
}

/// `tr!("text")`: the UI culture's translation of `id`, else `id`.
pub fn tr(id: &str) -> String {
    lookup(|c| c.get(None, id)).unwrap_or_else(|| id.to_string())
}

/// `tr!("Hello {name}", name = x)`: translated, then `{name}` filled.
pub fn tr_args(id: &str, args: &[(&str, String)]) -> String {
    lookup(|c| c.format(id, args)).unwrap_or_else(|| catalog::fill(id, args))
}

/// `tr_n!("{n} file", "{n} files", n)`: the form for `n`.
pub fn tr_n(singular: &str, plural: &str, n: i64) -> String {
    lookup(|c| c.plural(singular, plural, n)).unwrap_or_else(|| {
        catalog::fill(
            if n == 1 { singular } else { plural },
            &[("n", n.to_string())],
        )
    })
}

/// The translation of `id` in `context` (`Form1.Button1.Caption`), or of
/// `id` alone.
pub fn tr_ctx(context: &str, id: &str) -> Option<String> {
    lookup(|c| c.get(Some(context), id).or_else(|| c.get(None, id)))
}

// ---- forms ---------------------------------------------------------------------------

/// The top-level forms (and data modules).
pub(crate) fn root_forms(app: &App) -> Vec<ComponentId> {
    app.registry
        .iter()
        .filter(|(_, c)| c.base().owner().is_none() && c.as_control().is_some())
        .map(|(id, _)| id)
        .collect()
}

/// Every component owned (directly or through frames) by `root`.
fn owned_tree(app: &App, root: ComponentId) -> Vec<ComponentId> {
    // Depth first, in creation order.
    let mut out = Vec::new();
    let mut stack: Vec<ComponentId> = app.registry.owned_by(root).into_iter().rev().collect();
    while let Some(id) = stack.pop() {
        out.push(id);
        stack.extend(app.registry.owned_by(id).into_iter().rev());
    }
    out
}

/// The rfm hook: a form was loaded (before `Loaded`).
pub(crate) fn form_loaded(app: &mut App, root: ComponentId) {
    if !with_state(|s| s.auto_apply) {
        return;
    }
    if !ui_culture().is_empty() {
        apply_culture(app, root);
    }
    if bidi::form_uses_bidi(app, root) {
        apply_bidi(app, root);
    }
}

fn component_name(app: &App, root: ComponentId, id: ComponentId) -> String {
    if id == root {
        String::new()
    } else {
        app.get_dyn(id)
            .map(|c| c.base().name().to_string())
            .unwrap_or_default()
    }
}

/// Applies the UI culture to form `root`: undoes what the previous
/// culture changed, then applies (in this order, later wins) the built-in
/// captions of standard components, the catalogs' form strings
/// (`Form1.Button1.Caption`, then the text) and the form's delta.
pub fn apply_culture(app: &mut App, root: ComponentId) {
    if app
        .get_dyn(root)
        .is_none_or(|c| c.base().state.contains(ComponentStateFlag::Designing))
    {
        return;
    }
    // Undo.
    let old = with_state(|s| s.originals.remove(&root)).unwrap_or_default();
    let mut ids = vec![root];
    ids.extend(owned_tree(app, root));
    for (id, _, prop, v) in old.iter().rev() {
        if let Some(c) = app.get_dyn_mut(*id) {
            let _ = c.set_path(prop, v.clone());
        }
    }
    // Delta entries name their component; `""` is the form (unnamed
    // components cannot be named, so they are left out).
    let mut by_name: HashMap<String, ComponentId> = HashMap::new();
    for id in ids.iter().skip(1) {
        let name = component_name(app, root, *id);
        if !name.is_empty() {
            by_name.insert(name.to_ascii_lowercase(), *id);
        }
    }
    by_name.insert(String::new(), root);
    let culture = ui_culture();
    let chain = culture_chain(&culture);
    if chain.is_empty() {
        return;
    }
    let form_name = app
        .get_dyn(root)
        .map(|c| c.base().name().to_string())
        .unwrap_or_default();
    // What to set: (component id, property, value).
    let mut sets: Vec<(ComponentId, String, Value)> = Vec::new();
    for id in &ids {
        let Some(c) = app.get_dyn(*id) else { continue };
        let comp = component_name(app, root, *id);
        let mut props = Vec::new();
        c.props(&mut props);
        for p in props
            .iter()
            .filter(|p| LOCALIZABLE_PROPERTIES.contains(&p.name))
        {
            let context = if comp.is_empty() {
                format!("{form_name}.{}", p.name)
            } else {
                format!("{form_name}.{comp}.{}", p.name)
            };
            match (p.kind, c.get_prop(p.name)) {
                (PropKind::Str, Some(Value::Str(text))) if !text.trim().is_empty() => {
                    let english = if matches!(p.name, "Caption" | "Hint" | "Title") {
                        builtin_english(&text)
                    } else {
                        None
                    };
                    let t = tr_ctx(&context, &text).or_else(|| {
                        english.map(|e| tr_ctx(&context, e).unwrap_or_else(|| builtin_for(e)))
                    });
                    if let Some(t) = t.filter(|t| *t != text) {
                        sets.push((*id, p.name.to_string(), Value::Str(t)));
                    }
                }
                (PropKind::Strings, Some(Value::List(lines))) if !lines.is_empty() => {
                    let mut changed = false;
                    let out: Vec<String> = lines
                        .iter()
                        .map(|l| {
                            match (!l.trim().is_empty())
                                .then(|| tr_ctx(&context, l))
                                .flatten()
                            {
                                Some(t) => {
                                    changed |= t != *l;
                                    t
                                }
                                None => l.clone(),
                            }
                        })
                        .collect();
                    if changed {
                        sets.push((*id, p.name.to_string(), Value::List(out)));
                    }
                }
                _ => {}
            }
        }
    }
    // The delta: the culture's own, else its language's.
    let delta = with_state(|s| {
        chain.iter().find_map(|c| {
            s.deltas
                .get(&(form_name.to_ascii_lowercase(), c.clone()))
                .cloned()
        })
    });
    if let Some(d) = delta {
        for e in d.entries {
            if let Some(id) = by_name.get(&e.component.to_ascii_lowercase()) {
                sets.push((*id, e.property, e.value));
            }
        }
    }
    let mut originals: Vec<(ComponentId, String, String, Value)> = Vec::new();
    for (id, prop, v) in sets {
        let name = component_name(app, root, id);
        let Some(c) = app.get_dyn_mut(id) else {
            continue;
        };
        let Some(before) = c.get_path(&prop) else {
            continue;
        };
        if !originals
            .iter()
            .any(|(i, _, p, _)| *i == id && p.eq_ignore_ascii_case(&prop))
        {
            originals.push((id, name, prop.clone(), before));
        }
        let _ = c.set_path(&prop, v);
    }
    if !originals.is_empty() {
        with_state(|s| s.originals.insert(root, originals));
    }
    app.request_align(root);
}

/// The UI culture's text of built-in string `english` as an owned string.
fn builtin_for(english: &str) -> String {
    builtin(english).to_string()
}

/// The value form `root`'s property had before the culture changed it
/// (the designed text), if it did.
pub fn original_value(root: ComponentId, component: &str, property: &str) -> Option<Value> {
    with_state(|s| {
        s.originals.get(&root).and_then(|v| {
            v.iter()
                .find(|(id, c, p, _)| {
                    (*id == root || !c.is_empty())
                        && c.eq_ignore_ascii_case(component)
                        && p.eq_ignore_ascii_case(property)
                })
                .map(|(.., v)| v.clone())
        })
    })
}

/// Forgets what was recorded for a destroyed form.
pub fn forget_form(root: ComponentId) {
    with_state(|s| s.originals.remove(&root));
}

/// Sets what `delta` gives form `root`'s components (a preview of a
/// culture; nothing is recorded to undo).  The names it did not find.
pub fn apply_delta(app: &mut App, root: ComponentId, delta: &Delta) -> Vec<String> {
    let mut ids = vec![root];
    ids.extend(owned_tree(app, root));
    let mut missing = Vec::new();
    for e in &delta.entries {
        let id = ids
            .iter()
            .copied()
            .find(|id| component_name(app, root, *id).eq_ignore_ascii_case(&e.component));
        match id.and_then(|id| app.get_dyn_mut(id)) {
            Some(c) => {
                if c.set_path(&e.property, e.value.clone()).is_err() {
                    missing.push(format!("{}.{}", e.component, e.property));
                }
            }
            None => missing.push(e.component.clone()),
        }
    }
    app.request_align(root);
    missing
}

/// One translatable string of a form: what a translator sees.
#[derive(Clone, Debug, PartialEq)]
pub struct LocalizableString {
    /// The component (empty: the form).
    pub component: String,
    pub class: String,
    /// `Caption`, `Hint`, `Items` ...
    pub property: String,
    /// The text (a list's lines joined with new lines).
    pub text: String,
}

/// The translatable strings of form `root` as it is now (the localizable
/// properties that hold text), the form first, then its components in
/// creation order.
pub fn localizable_strings(app: &App, root: ComponentId) -> Vec<LocalizableString> {
    let mut ids = vec![root];
    ids.extend(owned_tree(app, root));
    let mut out = Vec::new();
    for id in ids {
        let Some(c) = app.get_dyn(id) else { continue };
        let mut props = Vec::new();
        c.props(&mut props);
        for p in props
            .iter()
            .filter(|p| LOCALIZABLE_PROPERTIES.contains(&p.name))
        {
            let text = match (p.kind, c.get_prop(p.name)) {
                (PropKind::Str, Some(Value::Str(s))) => s,
                (PropKind::Strings, Some(Value::List(l))) => l.join("\n"),
                _ => continue,
            };
            if text.chars().any(char::is_alphabetic) {
                out.push(LocalizableString {
                    component: component_name(app, root, id),
                    class: c.class_name().to_string(),
                    property: p.name.to_string(),
                    text,
                });
            }
        }
    }
    out
}
