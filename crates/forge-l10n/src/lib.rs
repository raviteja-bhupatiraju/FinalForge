//! Localization of the IDE itself.
//!
//! # How strings reach the catalog without editing every call site
//!
//! The IDE builds its menus, dialogs, tool tips and pages from English
//! literals in hundreds of places.  Rather than wrapping each one, the
//! translation happens at two central points:
//!
//! * **A post-build walk** ([`translate_all`]): every control's caption
//!   (except controls that show a value in it: edits, lists, editors) and
//!   hint, and every menu item's caption, is looked up by its English text
//!   in the language's catalog.  The walk runs when a language is chosen,
//!   when a dialog opens (`on_modal_begin`), when the active form changes
//!   and, throttled, on idle (see the feature `designer::ide::features::access`),
//!   so later-built pages and retargeted tool bar buttons are translated
//!   too.  The first text a control is seen with is its *original*; the walk
//!   remembers it, so switching language back and forth never translates a
//!   translation, and a caption the IDE sets later is a new original.
//! * **`Ide::set_status`** and the code-level helpers [`tr`], [`tr_args`]:
//!   messages built in code.
//!
//! Exceptions are marked by what the walk skips: value-bearing controls,
//! `&&`-free strings that are not in the catalog (they stay English), and
//! anything a call site passes through [`keep`] (a project name in a title).
//!
//! # Catalogs
//!
//! gettext `.po` files keyed by the English text as written, mnemonic
//! included (`&File` -> `&Datei`): English needs none (the code is the
//! English catalog; `final-forge --l10n pot` writes the template of every
//! string it can find).  `locale/de.po` and `locale/es.po` ship in the
//! program as a sample; more `.po` files are read from `locale/` beside
//! the program, `FINAL_FORGE_LOCALE_DIR` and the settings folder's
//! `locale/` ([`load_dir`]).  The **pseudo-locale** (`pseudo`) accents and
//! lengthens English ([`pseudo::pseudo`]); `pseudo-rtl` also mirrors the
//! layout (CCL's `BiDiMode`).  Menu mnemonics are kept unique after
//! translation.
//!
//! # Tooling
//!
//! `final-forge --l10n pot|missing <lang>|stats|pseudo <text>|languages`,
//! and the command palette's "Localization: List Untranslated Strings".

pub mod catalog;
pub mod format;
pub mod pseudo;
pub mod scan;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ccl::access::default_role;
use ccl::app::App;
use ccl::component::ComponentId;
use ccl::menus::{MainMenu, MenuItem, PopupMenu};

use catalog::Catalog;

/// The settings key of the language.
pub const SETTING: &str = "l10n.language";

/// A language the IDE can show.
#[derive(Clone, Copy, Debug)]
pub struct Language {
    pub code: &'static str,
    /// Its name in itself.
    pub name: &'static str,
    /// The culture CCL gets for its own built-in strings, number and date
    /// formats (and `BiDiMode` for a right-to-left one).
    pub culture: &'static str,
}

pub const LANGUAGES: &[Language] = &[
    Language {
        code: "en",
        name: "English",
        culture: "en",
    },
    Language {
        code: "de",
        name: "Deutsch",
        culture: "de",
    },
    Language {
        code: "es",
        name: "Español",
        culture: "es",
    },
    Language {
        code: "pseudo",
        name: "Pseudo-locale (accented, expanded)",
        culture: "en",
    },
    Language {
        code: "pseudo-rtl",
        name: "Pseudo-locale, right to left",
        culture: "ar",
    },
];

const DE_PO: &str = include_str!("../../final-forge/locale/de.po");
const ES_PO: &str = include_str!("../../final-forge/locale/es.po");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    English,
    Pseudo,
    Real,
}

fn mode_of(code: &str) -> Mode {
    match code {
        "" | "en" => Mode::English,
        "pseudo" | "pseudo-rtl" => Mode::Pseudo,
        _ => Mode::Real,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Caption,
    Hint,
}

#[derive(Default)]
struct Tracked {
    /// (original, applied)
    caption: Option<(String, String)>,
    hint: Option<(String, String)>,
}

#[derive(Default)]
struct State {
    code: String,
    cats: HashMap<String, Rc<Catalog>>,
    extra_codes: BTreeSet<String>,
    tracked: HashMap<ComponentId, Tracked>,
    /// Placeholders (slot 0) and status bar panels (slot 1 + index): `(original, applied)`.
    extra: HashMap<(ComponentId, usize), (String, String)>,
    bidi_done: HashSet<ComponentId>,
    /// Controls whose texts the code translates itself (see [`mark_own`]).
    own: HashSet<ComponentId>,
    original_formats: Option<Rc<ccl::i18n::FormatSettings>>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

impl State {
    fn catalog(&mut self, code: &str) -> Rc<Catalog> {
        if let Some(c) = self.cats.get(code) {
            return c.clone();
        }
        let built = match code {
            "de" => Catalog::parse(DE_PO),
            "es" => Catalog::parse(ES_PO),
            _ => Catalog::default(),
        };
        let rc = Rc::new(built);
        self.cats.insert(code.to_string(), rc.clone());
        rc
    }
}

// ---- languages --------------------------------------------------------------------

/// The language codes available, with their names: the built-in ones, then
/// any more with a `.po` file in a locale folder.
pub fn languages() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = LANGUAGES
        .iter()
        .map(|l| (l.code.to_string(), l.name.to_string()))
        .collect();
    for c in with(|s| s.extra_codes.clone()) {
        if !v.iter().any(|(k, _)| *k == c) {
            v.push((c.clone(), c));
        }
    }
    v
}

/// The language shown (`en` until one is set).
pub fn current() -> String {
    with(|s| {
        if s.code.is_empty() {
            "en".to_string()
        } else {
            s.code.clone()
        }
    })
}

/// The language a setting value means: empty is English, `system` is the
/// OS's UI language when the IDE has it, a code is itself when known.
pub fn resolve_setting(setting: &str, os_culture: &str) -> String {
    let s = setting.trim().to_ascii_lowercase();
    let known = |c: &str| languages().iter().any(|(k, _)| k == c);
    if s == "system" {
        let lang = ccl::i18n::locale::language_of(os_culture);
        return if known(&lang) { lang } else { "en".to_string() };
    }
    if known(&s) { s } else { "en".to_string() }
}

/// Reads `<code>.po` (or `ide.<code>.po`) files of `dir` over the shipped
/// catalogs; returns how many were loaded.
pub fn load_dir(dir: &Path) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut n = 0;
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "po") {
            continue;
        }
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let code = stem
            .strip_prefix("ide.")
            .unwrap_or(stem)
            .to_ascii_lowercase()
            .replace('_', "-");
        if code.is_empty() {
            continue;
        }
        match std::fs::read_to_string(&p) {
            Ok(text) => {
                add_catalog_text(&code, &text);
                n += 1;
            }
            Err(_) => eprintln!("l10n: {} is not UTF-8 text and was skipped", p.display()),
        }
    }
    n
}

/// Adds the `.po` text of `code` over what is loaded.
pub fn add_catalog_text(code: &str, text: &str) {
    with(|s| {
        let mut c = (*s.catalog(code)).clone();
        c.merge(Catalog::parse(text));
        s.cats.insert(code.to_string(), Rc::new(c));
        if !LANGUAGES.iter().any(|l| l.code == code) {
            s.extra_codes.insert(code.to_string());
        }
    });
}

/// The folders user catalogs are read from.
pub fn user_dirs(settings_file: Option<&Path>) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(d) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.join("locale")))
    {
        v.push(d);
    }
    if let Ok(d) = std::env::var("FINAL_FORGE_LOCALE_DIR") {
        v.push(PathBuf::from(d));
    }
    if let Some(d) = settings_file
        .and_then(|f| f.parent())
        .map(|p| p.join("locale"))
    {
        v.push(d);
    }
    v
}

// ---- translating text ---------------------------------------------------------------

/// `Label (Keys): what it does` -> (label, ` (Keys)`, what it does).
fn split_tip(e: &str) -> Option<(&str, &str, &str)> {
    let at = e.find(": ")?;
    let (head, tip) = (&e[..at], e[at + 2..].trim_start());
    if head.trim().is_empty() || tip.is_empty() {
        return None;
    }
    // `Label (Keys)`: the keys stay as they are.
    if head.ends_with(')')
        && let Some(open) = head.rfind(" (")
        && open > 0
    {
        return Some((&head[..open], &head[open..], tip));
    }
    Some((head, "", tip))
}

/// A string with its digit runs as `{n}`, and the numbers.
fn template(e: &str) -> Option<(String, Vec<String>)> {
    if !e.chars().any(|c| c.is_ascii_digit()) || e.contains('{') {
        return None;
    }
    let mut out = String::new();
    let mut nums = Vec::new();
    let mut run = String::new();
    for c in e.chars() {
        if c.is_ascii_digit() {
            run.push(c);
        } else {
            if !run.is_empty() {
                out.push_str("{n}");
                nums.push(std::mem::take(&mut run));
            }
            out.push(c);
        }
    }
    if !run.is_empty() {
        out.push_str("{n}");
        nums.push(run);
    }
    Some((out, nums))
}

fn strip_mnemonic(e: &str) -> String {
    let mut out = String::with_capacity(e.len());
    let mut it = e.chars().peekable();
    while let Some(c) = it.next() {
        if c == '&' {
            if it.peek() == Some(&'&') {
                out.push('&');
                it.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn lookup(cat: &Catalog, e: &str, depth: u8) -> Option<String> {
    if let Some(t) = cat.get(e) {
        return Some(t.to_string());
    }
    if e.contains('&')
        && let Some(t) = cat.get(&strip_mnemonic(e))
    {
        return Some(t.to_string());
    }
    if depth > 2 {
        return None;
    }
    if let Some((left, tail)) = e.split_once('\t') {
        return lookup(cat, left, depth + 1).map(|t| format!("{t}\t{tail}"));
    }
    if let Some((label, keys, tip)) = split_tip(e) {
        let (l, t) = (lookup(cat, label, depth + 1), lookup(cat, tip, depth + 1));
        if l.is_some() || t.is_some() {
            return Some(format!(
                "{}{keys}: {}",
                l.unwrap_or_else(|| label.to_string()),
                t.unwrap_or_else(|| tip.to_string())
            ));
        }
    }
    if let Some((tpl, nums)) = template(e)
        && let Some(t) = cat.get(&tpl)
    {
        let mut out = String::new();
        let mut it = nums.iter();
        let mut rest = t;
        while let Some(at) = rest.find("{n}") {
            out.push_str(&rest[..at]);
            out.push_str(it.next().map(String::as_str).unwrap_or("{n}"));
            rest = &rest[at + 3..];
        }
        out.push_str(rest);
        return Some(out);
    }
    None
}

fn pseudo_text(e: &str) -> String {
    match split_tip(e) {
        Some((l, k, t)) => format!("{}{k}: {}", pseudo::pseudo(l), pseudo::pseudo(t)),
        None => pseudo::pseudo(e),
    }
}

fn translate_with(mode: Mode, cat: Option<&Catalog>, e: &str) -> String {
    if e.trim().is_empty() || e == "-" {
        return e.to_string();
    }
    match mode {
        Mode::English => e.to_string(),
        Mode::Pseudo => pseudo_text(e),
        Mode::Real => cat
            .and_then(|c| lookup(c, e, 0))
            .unwrap_or_else(|| e.to_string()),
    }
}

fn current_catalog() -> (Mode, Option<Rc<Catalog>>) {
    with(|s| {
        let code = s.code.clone();
        let m = mode_of(&code);
        (m, (m == Mode::Real).then(|| s.catalog(&code)))
    })
}

/// The current language's text for `english` (English when the language is
/// English or the catalog has no entry).
pub fn tr(english: &str) -> String {
    let (m, c) = current_catalog();
    translate_with(m, c.as_deref(), english)
}

/// [`tr`] for a status message: numbers in it may differ (`3 problems` finds
/// `{n} problems`).
pub fn tr_status(english: &str) -> String {
    tr(english)
}

/// Text with its own entries in the catalog (`tour|<English>`), the guided tours' titles and bodies:
/// the same English word may mean something else there than on a button (`Run`, `Stop`).  Falls back
/// to [`tr`] when the catalog has no tour entry.  The control that shows it is marked with
/// [`mark_own`] so the walk leaves it as it is.
pub fn tr_own(english: &str) -> String {
    let (m, c) = current_catalog();
    if m == Mode::Real
        && let Some(t) = c.as_deref().and_then(|c| c.get(&format!("tour|{english}")))
    {
        return t.to_string();
    }
    translate_with(m, c.as_deref(), english)
}

/// [`tr_own`] with `{name}` placeholders filled from `args`.
pub fn tr_own_args(english: &str, args: &[(&str, String)]) -> String {
    let mut t = tr_own(english);
    for (k, v) in args {
        t = t.replace(&format!("{{{k}}}"), v);
    }
    t
}

/// Tells the walk that `id`'s texts are translated by the code that sets them ([`tr_own`]): it is
/// not looked up (a tour's `Run` title would otherwise take the tool bar button's translation).
pub fn mark_own(id: ComponentId) {
    with(|s| {
        s.own.insert(id);
    });
}

/// [`tr`] with `{name}` placeholders filled from `args`.
pub fn tr_args(english: &str, args: &[(&str, String)]) -> String {
    let mut t = tr(english);
    for (k, v) in args {
        t = t.replace(&format!("{{{k}}}"), v);
    }
    t
}

/// Marks a string the translation must not touch (a project name in a
/// title): returned as it is; the walk leaves any text it is told to keep.
pub fn keep(text: &str) -> String {
    text.to_string()
}

// ---- the walk -----------------------------------------------------------------------

/// Whether a control of this role shows its value in its caption (an edit,
/// a list): the walk leaves those alone.
fn caption_is_text(role: ccl::access::AccessibleRole) -> bool {
    use ccl::access::AccessibleRole as R;
    matches!(
        role,
        R::Text
            | R::ComboBox
            | R::DropList
            | R::List
            | R::Outline
            | R::Table
            | R::Document
            | R::Cell
            | R::ListItem
            | R::OutlineItem
            | R::Chart
            | R::ProgressBar
            | R::Slider
            | R::SpinButton
    )
}

fn check(
    code_mode: Mode,
    cat: Option<&Catalog>,
    tracked: &mut HashMap<ComponentId, Tracked>,
    id: ComponentId,
    field: Field,
    current: &str,
    updates: &mut Vec<(ComponentId, Field, String)>,
) {
    if current.trim().is_empty() {
        return;
    }
    let slot_of = |t: &mut Tracked| match field {
        Field::Caption => t.caption.clone(),
        Field::Hint => t.hint.clone(),
    };
    let prev = tracked.get_mut(&id).map(slot_of).unwrap_or(None);
    let original = match prev {
        Some((o, a)) if a == current => o,
        _ => current.to_string(),
    };
    let mut want = translate_with(code_mode, cat, &original);
    // `fix_mnemonics` may have moved the access key of the applied (or an untranslated) text: that
    // is still the same translation.  Taking the walk's text back would undo it and the next pass
    // redo it, forever (the menu bar was rebuilt on every pass, so no menu could stay open).
    if code_mode == Mode::Real
        && want != current
        && strip_mnemonic(&want) == strip_mnemonic(current)
    {
        want = current.to_string();
    }
    let new_slot = if want == original {
        None
    } else {
        Some((original, want.clone()))
    };
    if new_slot.is_some() || tracked.contains_key(&id) {
        let t = tracked.entry(id).or_default();
        match field {
            Field::Caption => t.caption = new_slot,
            Field::Hint => t.hint = new_slot,
        }
        if t.caption.is_none() && t.hint.is_none() {
            tracked.remove(&id);
        }
    }
    if want != current {
        updates.push((id, field, want));
    }
}

/// The placeholders (`TextHint`) and status bar panels: texts the walk above does not see
/// (not the caption, not the hint); same rules: the first text seen is the original.
fn translate_extra(app: &mut App, mode: Mode, cat: Option<&Catalog>) -> usize {
    let mut wants: Vec<((ComponentId, usize), String)> = Vec::new();
    let mut seen: Vec<(ComponentId, usize)> = Vec::new();
    let mut texts: Vec<((ComponentId, usize), String)> = Vec::new();
    for (id, c) in app.registry.iter() {
        if let Some(ctl) = c.as_control()
            && let Some(h) = ctl
                .get_prop("TextHint")
                .map(|v| v.to_text())
                .filter(|t| !t.trim().is_empty())
        {
            texts.push(((id, 0), h));
        }
        if let Some(sb) = c.as_any().downcast_ref::<ccl::comctrls::StatusBar>() {
            for i in 0..sb.panels().count() {
                let t = sb.panel_text(i);
                if !t.trim().is_empty() {
                    texts.push(((id, i + 1), t.to_string()));
                }
            }
        }
    }
    with(|st| {
        st.extra.retain(|(id, _), _| app.exists(*id));
        for (key, current) in &texts {
            let original = match st.extra.get(key) {
                Some((o, a)) if a == current => o.clone(),
                _ => current.clone(),
            };
            let want = translate_with(mode, cat, &original);
            if want == original {
                st.extra.remove(key);
            } else {
                st.extra.insert(*key, (original, want.clone()));
            }
            if &want != current {
                wants.push((*key, want));
            }
            seen.push(*key);
        }
        // A text that went away (or became empty) is forgotten.
        st.extra.retain(|k, _| seen.contains(k));
    });
    let n = wants.len();
    for ((id, slot), text) in wants {
        if slot == 0 {
            if let Some(c) = app.control_mut(id) {
                let _ = c.set_prop("TextHint", ccl::reflect::Value::Str(text));
            }
        } else if let Some(sb) = app.get_mut::<ccl::comctrls::StatusBar>(id) {
            sb.set_panel_text(slot - 1, text);
        }
    }
    n
}

/// Translates every caption and hint of every open form and menu to the
/// current language (and puts them back to English, or pseudo, when it
/// changed).  Returns how many texts changed.  Cheap enough to run often;
/// returns at once while the language is English and nothing is translated.
pub fn translate_all(app: &mut App) -> usize {
    let (mode, cat) = current_catalog();
    if mode == Mode::English && with(|s| s.tracked.is_empty() && s.extra.is_empty()) {
        return 0;
    }
    let mut updates: Vec<(ComponentId, Field, String)> = Vec::new();
    let mut containers: Vec<ComponentId> = Vec::new();
    let mut roots: Vec<ComponentId> = Vec::new();
    with(|s| {
        s.tracked.retain(|id, _| app.exists(*id));
        s.own.retain(|id| app.exists(*id));
        for (id, c) in app.registry.iter() {
            if let Some(ctl) = c.as_control() {
                if s.own.contains(&id) {
                    continue;
                }
                let b = ctl.ctl();
                if b.parent().is_none() && c.base().owner().is_none() {
                    roots.push(id);
                }
                let role = default_role(ctl.class_name(), ctl.native_kind());
                if !caption_is_text(role) {
                    check(
                        mode,
                        cat.as_deref(),
                        &mut s.tracked,
                        id,
                        Field::Caption,
                        b.caption(),
                        &mut updates,
                    );
                }
                check(
                    mode,
                    cat.as_deref(),
                    &mut s.tracked,
                    id,
                    Field::Hint,
                    b.hint(),
                    &mut updates,
                );
            } else if let Some(m) = c.as_any().downcast_ref::<MenuItem>() {
                if !m.is_separator() {
                    check(
                        mode,
                        cat.as_deref(),
                        &mut s.tracked,
                        id,
                        Field::Caption,
                        m.caption(),
                        &mut updates,
                    );
                }
                containers.push(id);
            } else if c.as_any().is::<MainMenu>() || c.as_any().is::<PopupMenu>() {
                containers.push(id);
            }
        }
    });
    let changed = updates.len() + translate_extra(app, mode, cat.as_deref());
    for (id, field, text) in updates {
        if let Some(m) = app.get_mut::<MenuItem>(id) {
            m.set_caption(text);
        } else if let Some(c) = app.control_mut(id) {
            match field {
                Field::Caption => c.ctl_mut().set_caption(text),
                Field::Hint => c.ctl_mut().set_hint(text),
            }
        }
    }
    // CCL's automatic hotkeys and `fix_mnemonics` both rewrite access keys; running together they
    // undid each other on every pass (the menu bar was rebuilt constantly, so no menu could stay
    // open in a translated IDE).  While translated, `fix_mnemonics` alone decides.
    let flag = if mode == Mode::Real {
        ccl::menus::MenuAutoFlag::Manual
    } else {
        ccl::menus::MenuAutoFlag::Automatic
    };
    for c in &containers {
        if let Some(m) = app
            .get_mut::<MainMenu>(*c)
            .filter(|m| m.auto_hotkeys() != flag)
        {
            m.set_auto_hotkeys(flag);
        }
        if let Some(m) = app
            .get_mut::<PopupMenu>(*c)
            .filter(|m| m.auto_hotkeys() != flag)
        {
            m.set_auto_hotkeys(flag);
        }
    }
    if mode == Mode::Real {
        fix_mnemonics(app, &containers);
    }
    // FEATB-19: real right-to-left languages mirror the layout too.
    let rtl = current() == "pseudo-rtl"
        || matches!(
            ccl::i18n::locale::language_of(&current()).as_str(),
            "ar" | "he" | "fa" | "ur"
        );
    if rtl {
        let fresh: Vec<ComponentId> = with(|s| {
            roots
                .iter()
                .copied()
                .filter(|r| s.bidi_done.insert(*r))
                .collect()
        });
        for r in fresh {
            ccl::i18n::apply_bidi(app, r);
        }
    }
    changed
}

/// Whether `id` and everything above it is shown.
fn shown_now(app: &App, id: ComponentId) -> bool {
    let mut cur = Some(id);
    for _ in 0..64 {
        let Some(c) = cur else { return true };
        match app.control(c) {
            Some(ctl) if !ctl.ctl().visible() => return false,
            Some(ctl) => cur = ctl.ctl().parent(),
            None => return true,
        }
    }
    true
}

/// In the pseudo-locale: the texts of the controls shown now that the walk
/// left in plain English (captions, tool tips, placeholders, status bar
/// panels and the open menus' items), as `name (Class): text`.  Texts that
/// have no letters, and any that contain one of `allow` (file names,
/// versions, what the user typed), are not listed.  Empty in any other
/// language: only the pseudo-locale can tell a missing translation from a
/// word that is the same in both.
pub fn untranslated_visible(app: &App, allow: &[&str]) -> Vec<String> {
    if !current().starts_with("pseudo") {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut add = |what: String, text: &str| {
        let body = text.split('\t').next().unwrap_or(text);
        if body.chars().any(char::is_alphabetic)
            && !pseudo::is_pseudo(body)
            && !allow.iter().any(|a| body.contains(a))
        {
            out.push(format!("{what}: {text}"));
        }
    };
    for (id, c) in app.registry.iter() {
        let Some(ctl) = c.as_control() else { continue };
        if !shown_now(app, id) {
            continue;
        }
        let b = ctl.ctl();
        let what = format!("{} ({})", b.name(), ctl.class_name());
        let role = default_role(ctl.class_name(), ctl.native_kind());
        if !caption_is_text(role) {
            add(what.clone(), b.caption());
        }
        add(format!("{what} hint"), b.hint());
        if let Some(h) = ctl.get_prop("TextHint").map(|v| v.to_text()) {
            add(format!("{what} placeholder"), &h);
        }
        if let Some(sb) = c.as_any().downcast_ref::<ccl::comctrls::StatusBar>() {
            for i in 0..sb.panels().count() {
                add(format!("{what} panel {i}"), sb.panel_text(i));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The mnemonic letter of a caption (lower case).
fn mnemonic(caption: &str) -> Option<char> {
    ccl::menus::accel_char(caption.split('\t').next().unwrap_or(caption))
        .map(|c| c.to_ascii_lowercase())
}

/// Captions with a unique access key each: a caption whose original had one
/// but lost it in translation, or whose key another item of the menu has,
/// takes the first free letter (word starts first).  Pure; tested.
pub fn unique_mnemonics(items: &[(String, bool)]) -> Vec<String> {
    let mut used: Vec<char> = Vec::new();
    let mut out = Vec::new();
    for (cap, wanted) in items {
        if cap == "-" || cap.is_empty() {
            out.push(cap.clone());
            continue;
        }
        let (body, tail) = match cap.split_once('\t') {
            Some((b, t)) => (b.to_string(), format!("\t{t}")),
            None => (cap.clone(), String::new()),
        };
        let has = mnemonic(&body);
        if let Some(k) = has
            && !used.contains(&k)
        {
            used.push(k);
            out.push(cap.clone());
            continue;
        }
        if has.is_none() && !*wanted {
            out.push(cap.clone());
            continue;
        }
        // Re-pick: drop the clashing mark, take a free letter.
        let plain = strip_mnemonic(&body);
        let free = |ch: char| ch.is_alphanumeric() && !used.contains(&ch.to_ascii_lowercase());
        let word_start = |i: usize| i == 0 || !plain[..i].ends_with(char::is_alphanumeric);
        let pick = plain
            .char_indices()
            .find(|(i, ch)| word_start(*i) && free(*ch))
            .or_else(|| plain.char_indices().find(|(_, ch)| free(*ch)));
        match pick {
            Some((i, ch)) => {
                used.push(ch.to_ascii_lowercase());
                out.push(format!("{}&{}{tail}", &plain[..i], &plain[i..]));
            }
            // Every letter is taken (a menu of thirty items): a shared key (Alt+letter cycles through
            // the items that have it) beats none.
            None => match plain.char_indices().find(|(_, ch)| ch.is_alphanumeric()) {
                Some((i, _)) => out.push(format!("{}&{}{tail}", &plain[..i], &plain[i..])),
                None => out.push(cap.clone()),
            },
        }
    }
    out
}

fn fix_mnemonics(app: &mut App, containers: &[ComponentId]) {
    for c in containers {
        let ids = app.menu_items(*c);
        if ids.is_empty() {
            continue;
        }
        let items: Vec<(String, bool)> = ids
            .iter()
            .map(|id| {
                let cap = app
                    .get::<MenuItem>(*id)
                    .map(|m| m.caption().to_string())
                    .unwrap_or_default();
                let wanted = with(|s| {
                    s.tracked
                        .get(id)
                        .and_then(|t| t.caption.as_ref())
                        .is_some_and(|(o, _)| o.contains('&'))
                });
                (cap, wanted)
            })
            .collect();
        let fixed = unique_mnemonics(&items);
        for ((id, (old, _)), new) in ids.iter().zip(items.iter()).zip(fixed) {
            if *old != new {
                if let Some(m) = app.get_mut::<MenuItem>(*id) {
                    m.set_caption(new.clone());
                }
                // Remember it: the walk must be able to put the English back.
                with(|s| {
                    let t = s.tracked.entry(*id).or_default();
                    match t.caption.as_mut() {
                        Some((_, applied)) => *applied = new,
                        None => t.caption = Some((old.clone(), new)),
                    }
                });
            }
        }
    }
}

/// Switches the IDE to `code` (see [`LANGUAGES`]; unknown: English): CCL's
/// own strings, number and date formats and layout direction follow, and
/// every open form is translated at once.  Returns the code in effect.
pub fn set_language(app: &mut App, code: &str) -> String {
    let code = {
        let c = code.trim().to_ascii_lowercase().replace('_', "-");
        if languages().iter().any(|(k, _)| *k == c) {
            c
        } else {
            "en".to_string()
        }
    };
    with(|s| {
        s.code = code.clone();
        s.bidi_done.clear();
    });
    let culture = LANGUAGES
        .iter()
        .find(|l| l.code == code)
        .map(|l| l.culture)
        .unwrap_or(code.as_str())
        .to_string();
    let english = code == "en";
    if english {
        if let Some(formats) = with(|s| s.original_formats.take()) {
            ccl::i18n::set_format_settings((*formats).clone());
        }
        ccl::i18n::set_ui_culture(app, "");
    } else {
        with(|s| {
            s.original_formats
                .get_or_insert_with(ccl::i18n::format_settings);
        });
        ccl::i18n::set_culture(app, &culture);
    }
    translate_all(app);
    code
}

// ---- finding the strings -------------------------------------------------------------

/// The catalog keys a text stands for: a tool tip is its label and its
/// tip, a menu item without its shortcut.
pub fn pieces(e: &str) -> Vec<String> {
    let body = e.split('\t').next().unwrap_or(e);
    let mut v = Vec::new();
    match split_tip(body) {
        Some((l, _, t)) => {
            v.push(l.to_string());
            v.push(t.to_string());
        }
        None => v.push(body.to_string()),
    }
    v.into_iter()
        .map(|s| template(&s).map(|(t, _)| t).unwrap_or(s))
        .filter(|s| s.chars().any(char::is_alphabetic) && s.trim() != "-")
        .collect()
}

/// The English strings on screen now: captions and hints of the open
/// forms, menu items.  The translated text a control shows is mapped back
/// to its original.
pub fn live_strings(app: &App) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let original = |id: ComponentId, field: Field, current: &str| -> String {
        with(|s| {
            s.tracked
                .get(&id)
                .and_then(|t| {
                    if field == Field::Caption {
                        t.caption.clone()
                    } else {
                        t.hint.clone()
                    }
                })
                .filter(|(_, a)| a == current)
                .map(|(o, _)| o)
        })
        .unwrap_or_else(|| current.to_string())
    };
    for (id, c) in app.registry.iter() {
        if let Some(ctl) = c.as_control() {
            let b = ctl.ctl();
            let role = default_role(ctl.class_name(), ctl.native_kind());
            if !caption_is_text(role) {
                out.extend(pieces(&original(id, Field::Caption, b.caption())));
            }
            out.extend(pieces(&original(id, Field::Hint, b.hint())));
            // Placeholders and status bar panels (the walk's other two kinds of text).
            let extra = |slot: usize, current: &str| {
                with(|s| {
                    s.extra
                        .get(&(id, slot))
                        .filter(|(_, a)| a == current)
                        .map(|(o, _)| o.clone())
                })
                .unwrap_or_else(|| current.to_string())
            };
            if let Some(h) = ctl
                .get_prop("TextHint")
                .map(|v| v.to_text())
                .filter(|t| !t.trim().is_empty())
            {
                out.extend(pieces(&extra(0, &h)));
            }
            if let Some(sb) = c.as_any().downcast_ref::<ccl::comctrls::StatusBar>() {
                for i in 0..sb.panels().count() {
                    let t = sb.panel_text(i);
                    if !t.trim().is_empty() {
                        out.extend(pieces(&extra(i + 1, t)));
                    }
                }
            }
        } else if let Some(m) = c.as_any().downcast_ref::<MenuItem>() {
            out.extend(pieces(&original(id, Field::Caption, m.caption())));
        }
    }
    out
}

/// Strings of the sources under `dir` (see [`scan`]).
pub fn source_strings(dir: &Path) -> BTreeMap<String, Vec<String>> {
    let mut m: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (s, refs) in scan::index(scan::from_dir(dir)) {
        for p in pieces(&s) {
            m.entry(p).or_default().extend(refs.iter().cloned());
        }
    }
    m
}

/// The strings (of `known`) that `code` has no translation for.
pub fn missing(code: &str, known: &BTreeSet<String>) -> Vec<String> {
    let cat = with(|s| s.catalog(code));
    known
        .iter()
        .filter(|k| cat.get(k).is_none() && cat.get(&strip_mnemonic(k)).is_none())
        .cloned()
        .collect()
}

/// Catalog entries nothing uses any more (typos, renamed strings).
pub fn unused(code: &str, known: &BTreeSet<String>) -> Vec<String> {
    let cat = with(|s| s.catalog(code));
    let plain: BTreeSet<String> = known.iter().map(|k| strip_mnemonic(k)).collect();
    cat.keys()
        .filter(|k| !known.contains(*k) && !plain.contains(&strip_mnemonic(k)))
        .cloned()
        .collect()
}

/// How many of `known` `code` translates.
pub fn coverage(code: &str, known: &BTreeSet<String>) -> (usize, usize) {
    (known.len() - missing(code, known).len(), known.len())
}

// ---- the command line ----------------------------------------------------------------

/// The folders to read strings from: the one named, else the IDE's crates (from the repository root), else `src`.
fn source_dirs(arg: Option<&String>) -> Vec<PathBuf> {
    if let Some(a) = arg {
        return vec![PathBuf::from(a)];
    }
    // Every IDE crate of the repository root's `crates` folder (the program and the `forge-*` libraries).
    let mut crates: Vec<PathBuf> = std::fs::read_dir("crates")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n == "final-forge" || n.starts_with("forge-"))
        })
        .map(|e| e.path().join("src"))
        .filter(|p| p.is_dir())
        .collect();
    crates.sort();
    if !crates.is_empty() {
        return crates;
    }
    let roots = ["core/src", "shell/src"];
    if roots.iter().all(|d| Path::new(d).is_dir()) {
        return roots.iter().map(PathBuf::from).collect();
    }
    ["src"]
        .iter()
        .map(PathBuf::from)
        .find(|p| p.join("designer").is_dir())
        .into_iter()
        .collect()
}

/// Strings of the sources under all of `dirs` (see [`source_strings`]).
pub fn source_strings_in(dirs: &[PathBuf]) -> BTreeMap<String, Vec<String>> {
    let mut m: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for d in dirs {
        for (s, refs) in source_strings(d) {
            m.entry(s).or_default().extend(refs);
        }
    }
    m
}

fn all_known(src: &[PathBuf], open_ide: OpenIde) -> (BTreeMap<String, Vec<String>>, usize) {
    use ccl::widgetsets::text::TextWidgetset;
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = open_ide(&mut app);
    app.show_form(ide);
    app.sync();
    let live = live_strings(&app);
    let live_n = live.len();
    let mut all: BTreeMap<String, Vec<String>> = source_strings_in(src);
    for s in live {
        all.entry(s).or_default().push("(on screen)".into());
    }
    (all, live_n)
}

/// Opens the IDE in `app` (the program passes this in: the IDE's window is not part of this crate) and returns its form.
pub type OpenIde = fn(&mut App) -> ccl::component::ComponentId;

/// `final-forge --l10n <command>`: the translators' tool.  Returns the exit
/// code.
///
/// * `languages`: the codes and their names.
/// * `pot [src-dir]`: the template of every string found (on screen and in
///   the sources) on standard output.
/// * `missing <lang> [src-dir]`: the strings `<lang>` has no translation
///   for; exit code 1 when there are any.
/// * `stats [src-dir]`: per language, translated / total.
/// * `pseudo <text>`: the pseudo-locale rendering of a text.
pub fn cli(args: &[String], open_ide: OpenIde) -> i32 {
    let cmd = args.first().map(String::as_str).unwrap_or("");
    match cmd {
        "languages" => {
            for (c, n) in languages() {
                println!("{c}\t{n}");
            }
            0
        }
        "pseudo" => {
            println!("{}", pseudo::pseudo(&args[1..].join(" ")));
            0
        }
        "pot" => {
            let (all, _) = all_known(&source_dirs(args.get(1)), open_ide);
            print!("{}", catalog::to_pot(&all));
            0
        }
        "missing" => {
            let Some(lang) = args.get(1) else {
                eprintln!("usage: final-forge --l10n missing <lang> [src-dir]");
                return 2;
            };
            load_user_dirs();
            let (all, _) = all_known(&source_dirs(args.get(2)), open_ide);
            let known: BTreeSet<String> = all.keys().cloned().collect();
            let miss = missing(lang, &known);
            for m in &miss {
                println!("{}", catalog::quote(m));
            }
            eprintln!(
                "{lang}: {} of {} strings untranslated",
                miss.len(),
                known.len()
            );
            i32::from(!miss.is_empty())
        }
        "stats" => {
            load_user_dirs();
            let (all, live) = all_known(&source_dirs(args.get(1)), open_ide);
            let known: BTreeSet<String> = all.keys().cloned().collect();
            println!("{} strings ({} on screen)", known.len(), live);
            for (code, name) in languages() {
                if mode_of(&code) != Mode::Real {
                    continue;
                }
                let (done, total) = coverage(&code, &known);
                println!(
                    "{code}\t{name}\t{done}/{total}\t{} unused entries",
                    unused(&code, &known).len()
                );
            }
            0
        }
        _ => {
            eprintln!(
                "usage: final-forge --l10n languages | pot [src-dir] | missing <lang> [src-dir] | stats [src-dir] | pseudo <text>"
            );
            2
        }
    }
}

fn load_user_dirs() {
    for d in user_dirs(None) {
        load_dir(&d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lang(code: &str) {
        with(|s| {
            s.code = code.to_string();
        });
    }

    #[test]
    fn returning_to_english_restores_custom_formats_across_languages() {
        use ccl::i18n::{FormatSettings, format_settings, set_format_settings};
        let mut app = App::new(Box::new(
            ccl::widgetsets::text::TextWidgetset::scripted(Vec::<String>::new()).silent(),
        ));
        let original = FormatSettings {
            thousand_separator: Some('_'),
            short_date_format: "yyyy/mm/dd".into(),
            ..FormatSettings::invariant()
        };
        set_format_settings(original.clone());

        set_language(&mut app, "de");
        set_language(&mut app, "es");
        set_language(&mut app, "en");

        assert_eq!(*format_settings(), original);
    }

    #[test]
    fn english_is_the_code_and_pseudo_wraps() {
        lang("en");
        assert_eq!(tr("&File"), "&File");
        lang("pseudo");
        assert!(tr("&File").starts_with("[&F"), "{}", tr("&File"));
        lang("en");
    }

    #[test]
    fn german_looks_up_menu_tips_and_numbers() {
        lang("de");
        assert_eq!(tr("&File"), "&Datei");
        // A catalog key without a mnemonic serves the English text with one.
        add_catalog_text("de", "msgid \"Zork All\"\nmsgstr \"Zorkalles\"\n");
        assert_eq!(tr("Zork &All"), "Zorkalles");
        // Label (Keys): tip is translated in pieces.
        let tip = tr("Run (Ctrl+Alt+Enter): Run the statement at the caret");
        assert!(tip.contains("(Ctrl+Alt+Enter): "), "{tip}");
        assert!(!tip.starts_with("Run"), "{tip}");
        // Unknown text stays English.
        assert_eq!(tr("No such string anywhere"), "No such string anywhere");
        lang("en");
    }

    #[test]
    fn numbers_in_messages_find_their_template() {
        add_catalog_text(
            "de",
            "msgid \"{n} problem(s) found.\"\nmsgstr \"{n} Problem(e) gefunden.\"\n",
        );
        lang("de");
        assert_eq!(tr("12 problem(s) found."), "12 Problem(e) gefunden.");
        lang("en");
    }

    #[test]
    fn mnemonics_stay_unique() {
        let items = vec![
            ("&Datei".to_string(), true),
            ("&Drucken".to_string(), true),
            ("Suchen".to_string(), true),
            ("-".to_string(), false),
            ("Hilfe\tF1".to_string(), true),
        ];
        let fixed = unique_mnemonics(&items);
        assert_eq!(fixed[0], "&Datei");
        assert_ne!(mnemonic(&fixed[1]), Some('d'), "{fixed:?}");
        assert!(
            mnemonic(&fixed[1]).is_some()
                && mnemonic(&fixed[2]).is_some()
                && mnemonic(&fixed[4]).is_some(),
            "{fixed:?}"
        );
        assert!(fixed[4].ends_with("\tF1"));
        let keys: Vec<char> = fixed.iter().filter_map(|c| mnemonic(c)).collect();
        let mut dedup = keys.clone();
        dedup.sort();
        dedup.dedup();
        assert_eq!(keys.len(), dedup.len(), "{fixed:?}");
    }

    #[test]
    fn pieces_split_tips_and_numbers() {
        assert_eq!(
            pieces("Run (Ctrl+F5): Run it"),
            vec!["Run".to_string(), "Run it".to_string()]
        );
        assert_eq!(pieces("&Save\tCtrl+S"), vec!["&Save".to_string()]);
        assert_eq!(pieces("3 errors"), vec!["{n} errors".to_string()]);
        assert!(pieces("-").is_empty());
    }

    #[test]
    fn shipped_samples_cover_the_main_menus() {
        for (code, po) in [("de", DE_PO), ("es", ES_PO)] {
            let c = Catalog::parse(po);
            assert!(c.len() >= 50, "{code} has {} entries", c.len());
            for key in ["&File", "&Edit", "&View", "&Help"] {
                assert!(c.get(key).is_some(), "{code}: {key}");
            }
            // Every translation keeps the mnemonic the English has.
            for k in c.keys() {
                if k.contains('&') && !k.contains("&&") {
                    assert!(
                        c.get(k).unwrap().contains('&'),
                        "{code}: {k:?} lost its access key"
                    );
                }
            }
        }
    }
}
