//! The model of "Use Data Module" (Delphi's File > Use Unit, for data
//! modules): which data modules a form uses, what a project's modules
//! offer, who refers to a module, and the text rewrites that keep
//! references in step when a module or one of its components is renamed.
//!
//! A form records its modules in a `Uses` list property, streamed in the
//! `.rfm` as `Uses.Strings = ( 'ShopData' )`; a reference to a module's
//! component stays `DataSource = ShopData.CustomersSource`.  The list is
//! kept to cover every reference (a reference typed or picked adds its
//! module), so the program, which ignores `Uses`, and the designer agree.
//! Everything here works on `.rfm` text, so it also serves forms that are
//! not open.

use std::path::{Path, PathBuf};

/// A component of a data module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comp {
    pub name: String,
    pub class: String,
    /// A data source's `DataSet`.
    pub dataset: Option<String>,
}

/// A data module of the project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleInfo {
    pub name: String,
    pub file: PathBuf,
    pub sources: Vec<Comp>,
    pub datasets: Vec<Comp>,
}

impl ModuleInfo {
    /// `Module.Source` for each of its data sources.
    pub fn qualified_sources(&self) -> Vec<String> {
        self.sources
            .iter()
            .map(|s| format!("{}.{}", self.name, s.name))
            .collect()
    }
    /// One line for the Use Data Module dialog.
    pub fn summary(&self) -> String {
        let sources = self
            .sources
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>();
        let sets = self
            .datasets
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>();
        let mut parts = Vec::new();
        if !sets.is_empty() {
            parts.push(format!(
                "{} dataset{}: {}",
                sets.len(),
                if sets.len() == 1 { "" } else { "s" },
                sets.join(", ")
            ));
        }
        if !sources.is_empty() {
            parts.push(format!(
                "{} data source{}: {}",
                sources.len(),
                if sources.len() == 1 { "" } else { "s" },
                sources.join(", ")
            ));
        }
        if parts.is_empty() {
            self.name.clone()
        } else {
            format!("{}  ({})", self.name, parts.join("; "))
        }
    }
}

fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// Whether `class` is a dataset class (a table, query or the like).
pub fn is_dataset_class(class: &str) -> bool {
    let c = class.to_ascii_lowercase();
    !c.ends_with("connection")
        && ["table", "query", "dataset", "storedproc", "proc"]
            .iter()
            .any(|s| c.ends_with(s))
}

/// An object of an `.rfm` text with the `key = value` lines of its own level.
struct Obj {
    depth: usize,
    name: String,
    class: String,
    props: Vec<(String, String)>,
}

fn parse_objects(text: &str) -> Vec<Obj> {
    let mut out: Vec<Obj> = Vec::new();
    // The open nesting: an index into `out` for an object, `None` for an item.
    let mut stack: Vec<Option<usize>> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        let lower = t.to_ascii_lowercase();
        let header = ["object ", "inherited ", "inline "]
            .iter()
            .find_map(|k| lower.starts_with(k).then(|| &t[k.len()..]));
        if let Some(rest) = header {
            let (name, class) = rest
                .split_once(':')
                .map(|(n, c)| {
                    (
                        n.trim().to_string(),
                        c.trim()
                            .split(|ch: char| ch.is_whitespace() || ch == '[')
                            .next()
                            .unwrap_or("")
                            .to_string(),
                    )
                })
                .unwrap_or((rest.trim().to_string(), String::new()));
            out.push(Obj {
                depth: stack.len(),
                name,
                class,
                props: Vec::new(),
            });
            stack.push(Some(out.len() - 1));
        } else if lower == "item" || lower.starts_with("item ") {
            stack.push(None);
        } else if lower == "end" || lower.starts_with("end>") || lower.starts_with("end ") {
            stack.pop();
        } else if let (Some(Some(i)), Some((k, v))) = (stack.last(), t.split_once(" = ")) {
            out[*i]
                .props
                .push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    out
}

/// The name and class of an `.rfm` text's root.
pub fn head(text: &str) -> Option<(String, String)> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let (name, class) = line
        .strip_prefix("object ")
        .or_else(|| line.strip_prefix("inherited "))?
        .split_once(':')?;
    Some((name.trim().to_string(), class.trim().to_string()))
}

/// The module described by `.rfm` text when it is a data module.
pub fn scan_module(text: &str, file: &Path) -> Option<ModuleInfo> {
    let (name, class) = head(text)?;
    if !class.eq_ignore_ascii_case("DataModule") {
        return None;
    }
    let objs = parse_objects(text);
    let mut m = ModuleInfo {
        name,
        file: file.to_path_buf(),
        sources: Vec::new(),
        datasets: Vec::new(),
    };
    for o in objs.iter().filter(|o| o.depth == 1 && !o.name.is_empty()) {
        if o.class.eq_ignore_ascii_case("DataSource") {
            let dataset = o
                .props
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("DataSet"))
                .map(|(_, v)| v.clone());
            m.sources.push(Comp {
                name: o.name.clone(),
                class: o.class.clone(),
                dataset,
            });
        } else if is_dataset_class(&o.class) {
            m.datasets.push(Comp {
                name: o.name.clone(),
                class: o.class.clone(),
                dataset: None,
            });
        }
    }
    Some(m)
}

/// The `.rfm` files of the project in `dir` (not translations).
pub fn project_rfms(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = super::workspace::project_files(dir)
        .into_iter()
        .filter(|f| {
            f.extension().is_some_and(|e| e.eq_ignore_ascii_case("rfm"))
                && ccl::i18n::delta::culture_of_file(f).is_none()
        })
        .collect();
    v.sort();
    v
}

/// The data modules of the project in `dir`, other than the one in `except`.
pub fn project_modules(dir: &Path, except: Option<&Path>) -> Vec<ModuleInfo> {
    project_rfms(dir)
        .into_iter()
        .filter(|f| except.is_none_or(|e| e != f.as_path()))
        .filter_map(|f| scan_module(&std::fs::read_to_string(&f).ok()?, &f))
        .collect()
}

/// The modules a text names in its `Uses` list.
pub fn uses_in_text(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut lines = text.lines();
    while let Some(l) = lines.next() {
        if l.trim().eq_ignore_ascii_case("Uses.Strings = (") {
            for l in lines.by_ref() {
                let t = l.trim();
                if t.starts_with(')') {
                    break;
                }
                if let Some(s) = t.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
                    out.push(s.replace("''", "'"));
                }
            }
            break;
        }
    }
    out
}

/// The forms an `.rfm` text refers to: `Source = DataModule1.CustomersSource`
/// names `DataModule1`.
pub fn referenced_modules(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let Some((_, value)) = line.split_once(" = ") else {
            continue;
        };
        let Some((form, comp)) = value.trim().split_once('.') else {
            continue;
        };
        if is_ident(form)
            && is_ident(comp)
            && !form.eq_ignore_ascii_case("Owner")
            && !out.iter().any(|f| f.eq_ignore_ascii_case(form))
        {
            out.push(form.to_string());
        }
    }
    out
}

/// The modules a form uses: its `Uses` list, then those its references
/// name that are in `known` (the project's module names) or already listed.
pub fn effective_uses(text: &str, known: &[String]) -> Vec<String> {
    let own = head(text).map(|h| h.0).unwrap_or_default();
    let mut out = uses_in_text(text);
    for r in referenced_modules(text) {
        if !r.eq_ignore_ascii_case(&own)
            && known.iter().any(|k| k.eq_ignore_ascii_case(&r))
            && !out.iter().any(|u| u.eq_ignore_ascii_case(&r))
        {
            out.push(r);
        }
    }
    out.retain(|u| !u.eq_ignore_ascii_case(&own));
    out
}

/// A reference from a component of a form to a component of a module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    pub component: String,
    pub property: String,
    pub module: String,
    pub target: String,
}

impl Reference {
    pub fn describe(&self) -> String {
        format!("{}.{}", self.component, self.property)
    }
}

/// Every reference in `text` to a component of `module` (`None`: of any).
pub fn references(text: &str, module: Option<&str>) -> Vec<Reference> {
    parse_objects(text)
        .into_iter()
        .flat_map(|o| {
            let component = o.name.clone();
            o.props.into_iter().filter_map(move |(k, v)| {
                let (m, t) = v.split_once('.')?;
                (is_ident(m) && is_ident(t) && !m.eq_ignore_ascii_case("Owner")).then(|| {
                    Reference {
                        component: component.clone(),
                        property: k,
                        module: m.to_string(),
                        target: t.to_string(),
                    }
                })
            })
        })
        .filter(|r| module.is_none_or(|m| r.module.eq_ignore_ascii_case(m)))
        .collect()
}

/// A form of the project that uses a module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    pub file: PathBuf,
    pub form: String,
    /// `Component.Property` of each reference.
    pub refs: Vec<String>,
}

/// The forms and modules of the project that use `module`: by their `Uses`
/// list or by a reference.
pub fn users_of(dir: &Path, module: &str) -> Vec<User> {
    let mut out = Vec::new();
    for f in project_rfms(dir) {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let Some((form, _)) = head(&text) else {
            continue;
        };
        if form.eq_ignore_ascii_case(module) {
            continue;
        }
        let refs: Vec<String> = references(&text, Some(module))
            .iter()
            .map(Reference::describe)
            .collect();
        if !refs.is_empty()
            || uses_in_text(&text)
                .iter()
                .any(|u| u.eq_ignore_ascii_case(module))
        {
            out.push(User {
                file: f,
                form,
                refs,
            });
        }
    }
    out
}

/// Renames a reference: `(module, component)` to the new pair, `None`: unchanged.
pub type RefMap<'a> = dyn Fn(&str, &str) -> Option<(String, String)> + 'a;

/// `text` with the references renamed by `map` (`(module, component)` to
/// the new pair; `None`: unchanged) and the `Uses` entries renamed by
/// `map_module`; the number of lines changed.
pub fn rewrite_refs(
    text: &str,
    map: &RefMap<'_>,
    map_module: &dyn Fn(&str) -> Option<String>,
) -> (String, usize) {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut changed = 0;
    let mut in_uses = false;
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if in_uses {
            if t.starts_with(')') {
                in_uses = false;
            } else if let Some(name) = t.strip_prefix('\'').and_then(|s| s.strip_suffix('\''))
                && let Some(new) = map_module(name)
            {
                let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
                out.push(format!("{indent}'{new}'"));
                changed += 1;
                continue;
            }
            out.push(line.to_string());
            continue;
        }
        if t.eq_ignore_ascii_case("Uses.Strings = (") {
            in_uses = true;
        } else if let Some((k, v)) = line.split_once(" = ")
            && let Some((m, c)) = v.trim().split_once('.')
            && is_ident(m)
            && is_ident(c)
            && let Some((nm, nc)) = map(m, c)
        {
            out.push(format!("{k} = {nm}.{nc}"));
            changed += 1;
            continue;
        }
        out.push(line.to_string());
    }
    let mut s = out.join(eol);
    if text.ends_with('\n') {
        s.push_str(eol);
    }
    (s, changed)
}

/// `text` with module `old` named `new` in its references and `Uses`.
pub fn rename_module_in(text: &str, old: &str, new: &str) -> (String, usize) {
    rewrite_refs(
        text,
        &|m, c| {
            m.eq_ignore_ascii_case(old)
                .then(|| (new.to_string(), c.to_string()))
        },
        &|m| m.eq_ignore_ascii_case(old).then(|| new.to_string()),
    )
}

/// `text` with component `old` of `module` named `new` in its references.
pub fn rename_component_in(text: &str, module: &str, old: &str, new: &str) -> (String, usize) {
    rewrite_refs(
        text,
        &|m, c| {
            (m.eq_ignore_ascii_case(module) && c.eq_ignore_ascii_case(old))
                .then(|| (m.to_string(), new.to_string()))
        },
        &|_| None,
    )
}

/// `text` with `module` removed from its `Uses` list.
pub fn without_use(text: &str, module: &str) -> String {
    let uses: Vec<String> = uses_in_text(text)
        .into_iter()
        .filter(|u| !u.eq_ignore_ascii_case(module))
        .collect();
    with_uses(text, &uses)
}

/// `text` with its `Uses` list set to `uses`.
pub fn with_uses(text: &str, uses: &[String]) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    let mut placed = false;
    let block = |indent: &str| -> Vec<String> {
        if uses.is_empty() {
            return Vec::new();
        }
        let mut b = vec![format!("{indent}Uses.Strings = (")];
        b.extend(
            uses.iter()
                .map(|u| format!("{indent}  '{}'", u.replace('\'', "''"))),
        );
        b.push(format!("{indent})"));
        b
    };
    while i < lines.len() {
        let l = lines[i];
        if l.trim().eq_ignore_ascii_case("Uses.Strings = (") {
            let indent: String = l.chars().take_while(|c| c.is_whitespace()).collect();
            while i < lines.len() && !lines[i].trim().starts_with(')') {
                i += 1;
            }
            i += 1;
            out.extend(block(&indent));
            placed = true;
            continue;
        }
        out.push(l.to_string());
        // Right after the root's header when there is no list yet.
        if !placed
            && out.len() == 1
            && !uses.is_empty()
            && !lines
                .iter()
                .any(|x| x.trim().eq_ignore_ascii_case("Uses.Strings = ("))
        {
            out.extend(block("  "));
            placed = true;
        }
        i += 1;
    }
    let mut s = out.join(eol);
    if text.ends_with('\n') {
        s.push_str(eol);
    }
    s
}

/// The `Uses` list of the designed form or module `root`.
pub fn design_uses(app: &ccl::app::App, root: ccl::component::ComponentId) -> Vec<String> {
    match app.get_dyn(root).and_then(|c| c.get_prop("Uses")) {
        Some(ccl::reflect::Value::List(l)) => l,
        _ => Vec::new(),
    }
}

/// Sets the `Uses` list of `root` (no undo step, no modified mark: the
/// caller decides).
pub fn set_design_uses(
    app: &mut ccl::app::App,
    root: ccl::component::ComponentId,
    uses: Vec<String>,
) {
    if let Some(c) = app.get_dyn_mut(root) {
        let _ = c.set_prop("Uses", ccl::reflect::Value::List(uses));
    }
}

/// A rename of a module or of one of its components, to follow in the
/// project's other forms when the module is saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rename {
    Module {
        old: String,
        new: String,
    },
    Component {
        module: String,
        old: String,
        new: String,
    },
}

impl Rename {
    /// The rename that takes this one back.
    fn inverse(&self) -> Rename {
        match self.clone() {
            Rename::Module { old, new } => Rename::Module { old: new, new: old },
            Rename::Component { module, old, new } => Rename::Component {
                module,
                old: new,
                new: old,
            },
        }
    }
}

/// The renames made in the designed module, each tied to the undo step that made it, so what the
/// other forms still have to follow is known however the user went back and forth.
#[derive(Clone, Debug, Default)]
pub struct RenameLog {
    /// In effect now, oldest first.
    applied: Vec<(u64, Rename)>,
    /// Taken back by Undo.
    undone: Vec<(u64, Rename)>,
    /// What was in effect when the other forms were last brought up to date.
    followed: Vec<(u64, Rename)>,
}

impl RenameLog {
    /// Undo step `step` renamed something.
    pub fn note(&mut self, step: u64, r: Rename) {
        self.applied.push((step, r));
    }

    /// Step `step` was undone.
    pub fn undo(&mut self, step: u64) {
        Self::carry(&mut self.applied, &mut self.undone, step);
    }

    /// Step `step` was redone.
    pub fn redo(&mut self, step: u64) {
        Self::carry(&mut self.undone, &mut self.applied, step);
    }

    fn carry(from: &mut Vec<(u64, Rename)>, to: &mut Vec<(u64, Rename)>, step: u64) {
        to.extend(from.extract_if(.., |x| x.0 == step));
    }

    /// The renames, in order, that bring the other forms from where they are to the names in
    /// effect now; from here on they count as followed.
    pub fn take_pending(&mut self) -> Vec<Rename> {
        let common = self
            .followed
            .iter()
            .zip(&self.applied)
            .take_while(|(a, b)| a == b)
            .count();
        let back = self.followed[common..].iter().rev().map(|x| x.1.inverse());
        let forth = self.applied[common..].iter().map(|x| x.1.clone());
        let pending = back.chain(forth).collect();
        self.followed.clone_from(&self.applied);
        pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODULE: &str = "object ShopData: DataModule\n  object Conn: SQLiteConnection\n    DatabaseName = 'x.db'\n  end\n  object CustomersTable: SQLiteTable\n    Connection = Conn\n    TableName = 'customers'\n  end\n  object CustomersSource: DataSource\n    DataSet = CustomersTable\n  end\n  object OrdersSource: DataSource\n    DataSet = OrdersTable\n  end\nend\n";
    const FORM: &str = "object Form1: Form\n  Caption = 'a.b'\n  Uses.Strings = (\n    'ShopData'\n  )\n  object Grid: DBGrid\n    DataSource = ShopData.CustomersSource\n  end\n  object Nav: DBNavigator\n    DataSource = ShopData.OrdersSource\n    Hint = 'x.y'\n  end\nend\n";

    #[test]
    fn a_module_is_scanned() {
        let m = scan_module(MODULE, Path::new("shop.rfm")).unwrap();
        assert_eq!(m.name, "ShopData");
        assert_eq!(
            m.qualified_sources(),
            ["ShopData.CustomersSource", "ShopData.OrdersSource"]
        );
        assert_eq!(
            m.datasets
                .iter()
                .map(|d| d.name.as_str())
                .collect::<Vec<_>>(),
            ["CustomersTable"]
        );
        assert_eq!(m.sources[0].dataset.as_deref(), Some("CustomersTable"));
        assert!(m.summary().contains("2 data sources"));
        assert!(scan_module(FORM, Path::new("f.rfm")).is_none());
    }

    #[test]
    fn uses_and_references_are_read() {
        assert_eq!(uses_in_text(FORM), ["ShopData"]);
        assert_eq!(referenced_modules(FORM), ["ShopData"]);
        let refs = references(FORM, Some("shopdata"));
        assert_eq!(
            refs.iter().map(Reference::describe).collect::<Vec<_>>(),
            ["Grid.DataSource", "Nav.DataSource"]
        );
        // An old form with references but no list: the references name its modules.
        let old = FORM.replace("  Uses.Strings = (\n    'ShopData'\n  )\n", "");
        assert_eq!(effective_uses(&old, &["ShopData".into()]), ["ShopData"]);
        assert!(
            effective_uses(&old, &["Other".into()]).is_empty(),
            "only the project's modules"
        );
    }

    #[test]
    fn renames_rewrite_references_and_the_list() {
        let (t, n) = rename_module_in(FORM, "ShopData", "Shop");
        assert_eq!(n, 3);
        assert!(
            t.contains("'Shop'")
                && t.contains("DataSource = Shop.CustomersSource")
                && t.contains("Hint = 'x.y'")
                && t.contains("Caption = 'a.b'"),
            "{t}"
        );
        let (t, n) = rename_component_in(FORM, "shopdata", "CustomersSource", "Clients");
        assert_eq!(n, 1);
        assert!(
            t.contains("DataSource = ShopData.Clients") && t.contains("ShopData.OrdersSource"),
            "{t}"
        );
        assert_eq!(
            rename_component_in(FORM, "Other", "CustomersSource", "X").1,
            0
        );
    }

    #[test]
    fn renames_follow_undo_and_redo() {
        let r = |old: &str, new: &str| Rename::Component {
            module: "M".into(),
            old: old.into(),
            new: new.into(),
        };
        let mut log = RenameLog::default();
        log.note(1, r("A", "B"));
        log.undo(1);
        assert_eq!(log.take_pending(), []);
        log.redo(1);
        assert_eq!(log.take_pending(), [r("A", "B")]);
        assert_eq!(log.take_pending(), [], "told once");
        // Undone after the forms followed, and renamed to something else instead.
        log.undo(1);
        log.note(2, r("A", "C"));
        assert_eq!(log.take_pending(), [r("B", "A"), r("A", "C")]);
        // A name that is free again is taken by another component.
        log.note(3, r("C", "T"));
        log.note(4, r("D", "C"));
        assert_eq!(log.take_pending(), [r("C", "T"), r("D", "C")]);
        log.undo(4);
        log.undo(3);
        assert_eq!(log.take_pending(), [r("C", "D"), r("T", "C")]);
    }

    #[test]
    fn the_list_is_set_and_removed() {
        let none = FORM.replace("  Uses.Strings = (\n    'ShopData'\n  )\n", "");
        let t = with_uses(&none, &["ShopData".into(), "Other".into()]);
        assert_eq!(uses_in_text(&t), ["ShopData", "Other"]);
        assert!(t.starts_with("object Form1: Form\n  Uses.Strings = (\n    'ShopData'\n    'Other'\n  )\n  Caption"), "{t}");
        let t2 = with_uses(&t, &["Other".into()]);
        assert_eq!(uses_in_text(&t2), ["Other"]);
        assert_eq!(with_uses(&t2, &[]), none);
        assert_eq!(
            uses_in_text(&without_use(FORM, "shopdata")),
            Vec::<String>::new()
        );
    }
}
