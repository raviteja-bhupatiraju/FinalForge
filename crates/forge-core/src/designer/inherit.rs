//! Visual form inheritance (Delphi's inherited forms), the design side.
//!
//! A form can inherit another form of its project.  Its `.rfm` names the
//! ancestor where a form names its class, and holds only what differs:
//!
//! ```text
//! inherited Form2: Form1
//!   Caption = 'Orders'
//!   inherited Button1: Button
//!     Caption = 'Save'
//!   end
//!   object Edit1: Edit
//!     Left = 8
//!   end
//! end
//! ```
//!
//! `inherited X: Class` blocks hold what the descendant changes of the
//! ancestor's component `X` (a block under another parent moves it there);
//! `object` blocks are what it adds; a property it resets is written with
//! its value (`Caption = ''`, `OnClick = nil`).  CCL loads such a form with
//! [`ccl::rfm::load_inherited`] from the ancestor's text and its own, so a
//! change to the ancestor shows in every descendant.
//!
//! The designer shows the whole form.  When it opens a descendant it loads
//! the ancestor (its file beside the descendant's, found by form name) into
//! an application of its own and keeps it, to save only the difference
//! ([`DesignSurface::save_to_file`]), to show overridden properties in bold,
//! and to revert them ([`DesignSurface::revert_to_inherited`]).  Inherited
//! components cannot be deleted or renamed in the descendant.
//!
//! The unit: `ccl::form! { pub Form2 in "unit2.rfm" inherits
//! crate::unit1::Form1 { ... } }` lists every component, the inherited
//! ones too, so Form2's handlers use them.  Events of inherited components
//! keep the ancestor's handlers (`OnClick = button1_click`): the ancestor's
//! unit registers them, and they find their components by name, so they
//! run on Form2's.  Form2's unit has no stubs for them (that would register
//! a second `Button1Click`); giving such an event another handler in Form2
//! overrides it, and Form2's own handlers are named after it
//! (`form2_button2_click`) so they never clash with its ancestor's.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::reflect::{Reflect, Value};

use super::DesignSurface;
pub use forge_kit::formfiles::*;

/// The ancestor of a designed inherited form, as loaded.
pub struct Ancestor {
    /// Its form's name: what the descendant's `.rfm` header names.
    form: String,
    /// The `.rfm` files of the chain, the first ancestor first.
    files: Vec<PathBuf>,
    texts: Vec<String>,
    /// The ancestor loaded in an application of its own.
    app: App,
    root: ComponentId,
    /// It written out whole, parsed.
    tree: Node,
}

thread_local! {
    /// The ancestor of each designed inherited form, by its root.
    static ANCESTORS: RefCell<HashMap<ComponentId, Ancestor>> = RefCell::new(HashMap::new());
}

// ---------------------------------------------------------------------------
// The header, the files
// ---------------------------------------------------------------------------

/// Loads `texts` (an ancestor's, then descendants') into an application of
/// its own that knows the classes of `app` (the IDE's, packages' too).
fn load_scratch(app: &mut App, texts: &[&str]) -> Result<(App, ComponentId), String> {
    let mut scratch = App::headless();
    std::mem::swap(&mut scratch.classes, &mut app.classes);
    let r = ccl::rfm::load_inherited(&mut scratch, texts);
    std::mem::swap(&mut scratch.classes, &mut app.classes);
    let root = r
        .map_err(|e| e.to_string())?
        .root
        .ok_or("nothing was loaded")?;
    Ok((scratch, root))
}

/// The form in `text` (read from `path`) as the designer loads it: the
/// whole form, and its ancestor when it inherits one.
pub fn prepare(
    app: &mut App,
    path: &Path,
    text: &str,
) -> Result<(String, Option<Ancestor>), String> {
    let Some(form) = ancestor_name(text) else {
        return Ok((text.to_string(), None));
    };
    let dir = path.parent().unwrap_or(Path::new("."));
    let (files, texts) = chain(dir, &form)?;
    let mut all: Vec<&str> = texts.iter().map(String::as_str).collect();
    let (aapp, aroot) = load_scratch(app, &all)?;
    let tree = parse(&ccl::rfm::write(&aapp, aroot)).ok_or("the ancestor did not write back")?;
    all.push(text);
    let (fapp, froot) = load_scratch(app, &all)?;
    let full = ccl::rfm::write(&fapp, froot);
    Ok((
        full,
        Some(Ancestor {
            form,
            files,
            texts,
            app: aapp,
            root: aroot,
            tree,
        }),
    ))
}

/// Records (or forgets) the ancestor of the designed form `root`.
pub fn set_ancestor(root: ComponentId, ancestor: Option<Ancestor>) {
    ANCESTORS.with_borrow_mut(|m| match ancestor {
        Some(a) => {
            m.insert(root, a);
        }
        None => {
            m.remove(&root);
        }
    });
}

/// DESIGN-16: forgets the ancestors of design roots that no longer exist.
pub(crate) fn forget_dead_roots(app: &App) {
    ANCESTORS.with_borrow_mut(|m| m.retain(|root, _| app.exists(*root)));
}

/// The ancestor form the designed form `root` inherits (`Form1`).
pub fn ancestor_of(root: ComponentId) -> Option<String> {
    ANCESTORS.with_borrow(|m| m.get(&root).map(|a| a.form.clone()))
}

/// Whether the designed form `root` inherits another form.
pub fn is_inherited_form(root: ComponentId) -> bool {
    ANCESTORS.with_borrow(|m| m.contains_key(&root))
}

/// The designed form a component belongs to.
fn root_of(app: &App, id: ComponentId) -> ComponentId {
    app.get_dyn(id).and_then(|c| c.owner()).unwrap_or(id)
}

/// The non-visual components attached below `id` through their parent
/// component (menu items below a menu or item, actions below an action
/// list), at every level.  Child controls are not listed.
pub(crate) fn parented_components(app: &App, id: ComponentId) -> Vec<ComponentId> {
    let mut out = Vec::new();
    let mut todo = vec![id];
    while let Some(cur) = todo.pop() {
        let root = root_of(app, cur);
        for owned in app.registry.owned_by(root) {
            let Some(c) = app.get_dyn(owned) else {
                continue;
            };
            if c.as_control().is_none()
                && c.parent_component() == Some(cur)
                && !out.contains(&owned)
                && owned != id
            {
                out.push(owned);
                todo.push(owned);
            }
        }
    }
    out
}

/// The ancestor's component that `id` (of a designed inherited form) is,
/// or the ancestor form itself for the form.
fn ancestor_id(app: &App, a: &Ancestor, root: ComponentId, id: ComponentId) -> Option<ComponentId> {
    if id == root {
        return Some(a.root);
    }
    let c = app.get_dyn(id)?;
    if c.name().is_empty() {
        return None;
    }
    a.app.find_component(a.root, c.name()).filter(|x| {
        a.app
            .get_dyn(*x)
            .is_some_and(|x| ccl::component::same_class(x.class_name(), c.class_name()))
    })
}

/// Whether `id` is a component a designed form inherits (not one it adds,
/// nor the form itself).
pub fn is_inherited(app: &App, id: ComponentId) -> bool {
    let root = root_of(app, id);
    id != root
        && ANCESTORS.with_borrow(|m| {
            m.get(&root)
                .is_some_and(|a| ancestor_id(app, a, root, id).is_some())
        })
}

/// Calls `f` with the ancestor's version of `id` (its component, or the
/// ancestor form for the form); `None` when `id` is not inherited.
pub fn with_ancestor_of<R>(
    app: &App,
    id: ComponentId,
    f: impl FnOnce(Option<&dyn Reflect>) -> R,
) -> R {
    let root = root_of(app, id);
    ANCESTORS.with_borrow(|m| {
        let found = m
            .get(&root)
            .and_then(|a| ancestor_id(app, a, root, id).and_then(|x| a.app.get_dyn(x)));
        f(found.map(|c| c.as_component() as &dyn Reflect))
    })
}

/// Whether event `event` of `id` has the handler its ancestor gave it
/// (`method`): the ancestor's unit has that handler.
pub fn handler_is_inherited(app: &App, id: ComponentId, event: &str, method: &str) -> bool {
    with_ancestor_of(app, id, |a| {
        a.and_then(|r| r.get_path(event)).is_some_and(
            |v| matches!(v, Value::Method(Some(m)) if ccl::event::same_method(&m, method)),
        )
    })
}

/// Where an ancestor of the designed form `root` has handler `method`:
/// its unit and the 0-based line of the function.
pub fn ancestor_handler(root: ComponentId, method: &str) -> Option<(PathBuf, usize)> {
    let files = ANCESTORS.with_borrow(|m| m.get(&root).map(|a| a.files.clone()))?;
    files.iter().rev().find_map(|rfm| {
        // The unit in the ancestor's language.
        let units = crate::lang::form_units_for(rfm);
        let unit = units.unit_path(rfm);
        let text = std::fs::read_to_string(&unit).ok()?;
        let line = units.handler_line(&text, method).or_else(|| {
            let fname = units.handler_name(method);
            text.lines().position(|l| {
                let l = l.trim_start();
                let l = l.strip_prefix("pub ").unwrap_or(l);
                l.strip_prefix("fn ")
                    .is_some_and(|r| r.starts_with(&format!("{fname}(")))
            })
        })?;
        Some((unit, line))
    })
}

/// Why deleting `ids` is refused: one of them (or a control inside one) is
/// inherited.
pub fn refuse_delete(app: &App, ids: &[ComponentId]) -> Option<String> {
    let mut all: Vec<ComponentId> = Vec::new();
    for id in ids {
        all.push(*id);
        all.extend(app.descendants(*id));
        // DESIGN-03: menu items and actions hang below their menu or list.
        all.extend(parented_components(app, *id));
    }
    let id = all.into_iter().find(|id| is_inherited(app, *id))?;
    let name = app
        .get_dyn(id)
        .map(|c| c.name().to_string())
        .unwrap_or_default();
    let form = ancestor_of(root_of(app, id)).unwrap_or_default();
    Some(format!(
        "Cannot delete {name}: it was introduced in the ancestor form {form}."
    ))
}

/// Why renaming `id` is refused: it is inherited.
pub fn refuse_rename(app: &App, id: ComponentId) -> Option<String> {
    is_inherited(app, id).then(|| {
        let name = app
            .get_dyn(id)
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        let form = ancestor_of(root_of(app, id)).unwrap_or_default();
        format!("Cannot rename {name}: it was introduced in the ancestor form {form}.")
    })
}

// ---------------------------------------------------------------------------
// Form text as a tree, and the difference
// ---------------------------------------------------------------------------

/// A component of a form's text: properties as their text (`Key`, and the
/// value with continuation lines relative to the key's indentation).
#[derive(Clone, Debug, Default, PartialEq)]
struct Node {
    keyword: String,
    name: String,
    class: String,
    props: Vec<(String, String)>,
    children: Vec<Node>,
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn is_object_line(t: &str) -> bool {
    ["object ", "inherited ", "inline "]
        .iter()
        .any(|k| t.starts_with(k))
}

/// Parses text as [`ccl::rfm::write`] writes it.
fn parse(text: &str) -> Option<Node> {
    let lines: Vec<&str> = text.lines().collect();
    let mut i = lines.iter().position(|l| is_object_line(l.trim_start()))?;
    parse_object(&lines, &mut i)
}

fn parse_object(lines: &[&str], i: &mut usize) -> Option<Node> {
    let head = lines.get(*i)?;
    let indent = indent_of(head);
    let (keyword, rest) = head.trim().split_once(' ')?;
    let (name, class) = match rest.split_once(':') {
        Some((n, c)) => (n.trim().to_string(), c.trim().to_string()),
        None => (String::new(), rest.trim().to_string()),
    };
    let mut node = Node {
        keyword: keyword.to_string(),
        name,
        class,
        ..Node::default()
    };
    *i += 1;
    while let Some(line) = lines.get(*i) {
        let t = line.trim_start();
        let ind = indent_of(line);
        if t == "end" && ind == indent {
            *i += 1;
            return Some(node);
        }
        if is_object_line(t) {
            node.children.push(parse_object(lines, i)?);
            continue;
        }
        *i += 1;
        let Some((key, value)) = t.split_once(" = ") else {
            continue;
        };
        let mut value = value.to_string();
        // Continuation lines: deeper, or the closing `)`, `>`, `}`.
        while let Some(next) = lines.get(*i) {
            let nt = next.trim_start();
            let ni = indent_of(next);
            if !nt.is_empty() && (ni > ind || (ni == ind && nt.starts_with([')', '>', '}']))) {
                value.push('\n');
                value.push_str(&next[ind.min(next.len())..]);
                *i += 1;
            } else {
                break;
            }
        }
        node.props.push((key.to_string(), value));
    }
    None
}

fn write_node(n: &Node, depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth);
    if n.name.is_empty() {
        out.push_str(&format!("{pad}{} {}\n", n.keyword, n.class));
    } else {
        out.push_str(&format!("{pad}{} {}: {}\n", n.keyword, n.name, n.class));
    }
    let inner = "  ".repeat(depth + 1);
    for (k, v) in &n.props {
        out.push_str(&format!(
            "{inner}{k} = {}\n",
            v.replace('\n', &format!("\n{inner}"))
        ));
    }
    for c in &n.children {
        write_node(c, depth + 1, out);
    }
    out.push_str(&format!("{pad}end\n"));
}

fn node_text(n: &Node) -> String {
    let mut out = String::new();
    write_node(n, 0, &mut out);
    out
}

/// What resets property `key` of a `class` to its default, when the
/// ancestor set it: `(key, value)` as text.
fn reset_value(app: &App, class: &str, key: &str) -> Option<(String, String)> {
    if key.to_ascii_lowercase().ends_with(".strings") {
        return Some((key.to_string(), "()".into()));
    }
    if let Some(head) = key.strip_suffix(".Data") {
        return Some((head.to_string(), "nil".into()));
    }
    let d = app.classes.construct(class)?;
    let v = d.get_path(key)?;
    let text = match v {
        Value::Items(_) => "<>".to_string(),
        Value::Ref(_) | Value::Method(None) | Value::Picture(None) | Value::Nil => {
            "nil".to_string()
        }
        v => ccl::rfm::value_text(&v),
    };
    Some((key.to_string(), text))
}

/// The properties of `cur` that differ from `anc`'s.
fn prop_diff(app: &App, anc: &Node, cur: &Node) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = cur
        .props
        .iter()
        .filter(|(k, v)| {
            !anc.props
                .iter()
                .any(|(ak, av)| ak.eq_ignore_ascii_case(k) && av == v)
        })
        .cloned()
        .collect();
    for (k, _) in &anc.props {
        if !cur.props.iter().any(|(ck, _)| ck.eq_ignore_ascii_case(k))
            && let Some(r) = reset_value(app, &cur.class, k)
        {
            out.push(r);
        }
    }
    out
}

/// The ancestor's components by lower-cased name: the node and its
/// parent's name (`""` for the form).
fn index<'a>(n: &'a Node, label: &str, out: &mut HashMap<String, (&'a Node, String)>) {
    for c in &n.children {
        if !c.name.is_empty() {
            out.insert(c.name.to_ascii_lowercase(), (c, label.to_ascii_lowercase()));
        }
        index(c, &c.name, out);
    }
}

fn diff_children(
    app: &App,
    cur: &Node,
    label: &str,
    anc: &HashMap<String, (&Node, String)>,
) -> Vec<Node> {
    let mut out = Vec::new();
    for c in &cur.children {
        let children = diff_children(app, c, &c.name, anc);
        match anc
            .get(&c.name.to_ascii_lowercase())
            .filter(|(a, _)| !c.name.is_empty() && ccl::component::same_class(&a.class, &c.class))
        {
            Some((a, parent)) => {
                let props = prop_diff(app, a, c);
                if !props.is_empty()
                    || !children.is_empty()
                    || *parent != label.to_ascii_lowercase()
                {
                    out.push(Node {
                        keyword: "inherited".into(),
                        name: c.name.clone(),
                        class: c.class.clone(),
                        props,
                        children,
                    });
                }
            }
            None => out.push(Node {
                keyword: "object".into(),
                name: c.name.clone(),
                class: c.class.clone(),
                props: c.props.clone(),
                children,
            }),
        }
    }
    out
}

/// The descendant's text: `current` (the whole form) less its ancestor.
fn diff(app: &App, anc: &Node, cur: &Node, ancestor: &str) -> Node {
    let mut idx = HashMap::new();
    index(anc, "", &mut idx);
    // The designed form is shown (embedded in the designer); whether the
    // program shows it is not the form's property.
    let mut props = prop_diff(app, anc, cur);
    props.retain(|(k, _)| !k.eq_ignore_ascii_case("Visible"));
    Node {
        keyword: "inherited".into(),
        name: cur.name.clone(),
        class: ancestor.to_string(),
        props,
        children: diff_children(app, cur, "", &idx),
    }
}

/// The designed form `root` as text, with its own `Left` and `Top`.
fn current_text(app: &App, root: ComponentId) -> String {
    let text = ccl::rfm::write(app, root);
    match super::form_position(root) {
        Some(p) => super::with_form_position(&text, p),
        None => text,
    }
}

fn delta_tree(app: &App, root: ComponentId, current: &str) -> Option<Node> {
    let cur = parse(current)?;
    ANCESTORS.with_borrow(|m| m.get(&root).map(|a| diff(app, &a.tree, &cur, &a.form)))
}

/// What the designed form `root` saves when it inherits a form: `current`
/// (its whole text) less its ancestor.  `None` for a form that does not.
pub fn delta(app: &App, root: ComponentId, current: &str) -> Option<String> {
    delta_tree(app, root, current).map(|d| node_text(&d))
}

/// The inherited component (or the form) `name` in a descendant's tree.
fn find_node<'a>(n: &'a mut Node, name: Option<&str>) -> Option<&'a mut Node> {
    let Some(name) = name else { return Some(n) };
    for c in n.children.iter_mut() {
        if c.keyword == "inherited" && c.name.eq_ignore_ascii_case(name) {
            return Some(c);
        }
        if let Some(f) = find_node(c, Some(name)) {
            return Some(f);
        }
    }
    None
}

/// Whether property line `key` belongs to the property `path` (itself,
/// or one of its sub-properties: `Font.Style` of `Font`, `Lines.Strings`
/// of `Lines`).
fn covers(key: &str, path: &str) -> bool {
    key.eq_ignore_ascii_case(path)
        || key
            .to_ascii_lowercase()
            .starts_with(&format!("{}.", path.to_ascii_lowercase()))
}

/// The properties of `id` (an inherited component, or the form) that the
/// designed form overrides of its ancestor (`None` for a component it
/// adds, or a form that inherits none).
pub fn overridden(app: &App, id: ComponentId) -> Option<Vec<String>> {
    let root = root_of(app, id);
    if !is_inherited_form(root) || (id != root && !is_inherited(app, id)) {
        return None;
    }
    let mut d = delta_tree(app, root, &current_text(app, root))?;
    let name = (id != root).then(|| {
        app.get_dyn(id)
            .map(|c| c.name().to_string())
            .unwrap_or_default()
    });
    Some(
        find_node(&mut d, name.as_deref())
            .map(|n| n.props.iter().map(|(k, _)| k.clone()).collect())
            .unwrap_or_default(),
    )
}

/// Whether row `path` of the inspector shows a property in `keys` (what
/// [`overridden`] gives).
pub fn is_overridden(keys: &[String], path: &str) -> bool {
    keys.iter().any(|k| covers(k, path) || covers(path, k))
}

impl DesignSurface {
    /// Revert to Inherited: drops what the form overrides of its
    /// ancestor's `id` (an inherited component, or the form): property
    /// `path` with its sub-properties, or all of them for `None`.  One undo
    /// step; `Ok(false)` when nothing was overridden.
    pub fn revert_to_inherited(
        &mut self,
        app: &mut App,
        id: ComponentId,
        path: Option<&str>,
    ) -> Result<bool, String> {
        let root = self.root();
        let name = app
            .get_dyn(id)
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        if !is_inherited_form(root) {
            return Err("The form does not inherit another form.".into());
        }
        if id != root && !is_inherited(app, id) {
            return Err(format!("{name} is not inherited: the form adds it."));
        }
        let current = self.snapshot(app);
        let Some(mut d) = delta_tree(app, root, &current) else {
            return Ok(false);
        };
        let Some(node) = find_node(&mut d, (id != root).then_some(name.as_str())) else {
            return Ok(false);
        };
        let before = node.props.len();
        node.props
            .retain(|(k, _)| path.is_some_and(|p| !covers(k, p)));
        if node.props.len() == before {
            return Ok(false);
        }
        let mut texts = ANCESTORS
            .with_borrow(|m| m.get(&root).map(|a| a.texts.clone()))
            .unwrap_or_default();
        texts.push(node_text(&d));
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        let (sapp, sroot) = load_scratch(app, &refs)?;
        let text = ccl::rfm::write(&sapp, sroot);
        self.checkpoint(app);
        if let Err(e) = self.restore(app, &text) {
            self.drop_checkpoint();
            return Err(e.to_string());
        }
        self.after_change(app);
        Ok(true)
    }
}

// ---------------------------------------------------------------------------
// File > New > Inherited Form
// ---------------------------------------------------------------------------

/// File > New Items > Inherited Form: a new form in the project in `dir`
/// that inherits the form in `ancestor` (an `.rfm` of its `src`), with its
/// unit, listed in `main.rs`.  Returns the new form's file.
pub fn add_inherited_form(dir: &Path, ancestor: &Path) -> std::io::Result<PathBuf> {
    let invalid = |m: String| std::io::Error::new(std::io::ErrorKind::InvalidData, m);
    let other = crate::lang::of_project(dir).filter(|l| l.id() != "rust");
    let src = dir.join("src");
    let ancestor_text = std::fs::read_to_string(ancestor)?;
    let base = form_name(&ancestor_text)
        .ok_or_else(|| invalid(format!("{} holds no form", ancestor.display())))?;
    let (module, name) = super::wizards::next_unit_name(&src, super::wizards::Wizard::Form);
    let rfm_name = format!("{module}.rfm");
    let text = format!("inherited {name}: {base}\nend\n");
    // Its components are its ancestor's: they are the unit's fields.
    let (_, texts) = chain(ancestor.parent().unwrap_or(&src), &base).map_err(invalid)?;
    let mut all: Vec<&str> = texts.iter().map(String::as_str).collect();
    all.push(&text);
    let mut app = App::headless();
    let root = ccl::rfm::load_inherited(&mut app, &all)
        .map_err(|e| invalid(e.to_string()))?
        .root
        .ok_or_else(|| invalid("nothing was loaded".into()))?;
    let rfm = src.join(&rfm_name);
    // A Nim or Zig project: its units (the form's type builds on its
    // ancestor's; the program loads the chain of texts through CCL's C
    // ABI, ccl_load_form_chain), listed in its main module.
    if let Some(language) = other {
        let units = language.form_units().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                format!("{} projects have no forms", language.name()),
            )
        })?;
        std::fs::write(&rfm, &text)?;
        let unit = units.unit_path(&rfm);
        units.sync_components(&unit, &name, &super::form_fields(&app, root))?;
        units.add_project_unit(dir, &rfm, &name, false)?;
        return Ok(rfm);
    }
    std::fs::write(&rfm, &text)?;
    let unit = src.join(format!("{module}.rs"));
    std::fs::write(&unit, super::codegen::new_file(&name, &rfm_name))?;
    super::codegen::sync_form_struct(&unit, &name, &super::form_fields(&app, root))?;
    let main = src.join("main.rs");
    if let Ok(t) = std::fs::read_to_string(&main) {
        // Created at start-up, as a new form is (after its ancestor, whose
        // unit registers the handlers the inherited events use).
        if let Some(new) = super::project::add_unit(
            &t,
            &super::project::Unit::new(&module, &super::codegen::form_struct_for(&name), true),
        ) {
            super::fsutil::write_atomic(&main, new.as_bytes())?;
        }
    }
    Ok(rfm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tree_reads_what_rfm_writes() {
        let text = "object Form1: Form\n  Caption = 'x'\n  object Memo1: Memo\n    Lines.Strings = (\n      'a'\n      'end'\n    )\n    Left = 8\n  end\n  object S: StatusBar\n    Panels = <\n      item\n        Text = 'p'\n      end>\n  end\nend\n";
        let n = parse(text).unwrap();
        assert_eq!(
            (n.name.as_str(), n.class.as_str(), n.children.len()),
            ("Form1", "Form", 2)
        );
        assert_eq!(
            n.children[0].props,
            vec![
                (
                    "Lines.Strings".to_string(),
                    "(\n  'a'\n  'end'\n)".to_string()
                ),
                ("Left".to_string(), "8".to_string())
            ]
        );
        assert_eq!(
            n.children[1].props[0].1,
            "<\n  item\n    Text = 'p'\n  end>"
        );
        assert_eq!(node_text(&n), text);
    }

    #[test]
    fn headers() {
        assert_eq!(
            ancestor_name("inherited Form2: Form1\nend\n").as_deref(),
            Some("Form1")
        );
        assert_eq!(ancestor_name("object Form1: Form\nend\n"), None);
        assert_eq!(
            form_name("inherited Form2: Form1\nend\n").as_deref(),
            Some("Form2")
        );
        assert!(
            is_overridden(&["Font.Style".into()], "Font")
                && is_overridden(&["Lines.Strings".into()], "Lines")
                && !is_overridden(&["Left".into()], "LeftMargin")
        );
    }
}
