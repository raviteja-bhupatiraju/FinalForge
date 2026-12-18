//! Go forms: CCL from Go (cgo), the form designer's side.
//!
//! A Go form project is one `package main` folder:
//!
//! ```text
//! go.mod          module, `require ccl v0.0.0` and a `replace ccl => <CCL>/bindings/go/ccl`
//!                 that every build points at the CCL Final Forge runs with
//! main.go         the program: the lists Final Forge keeps between its `rust-studio:` lines
//! unit1.rfm       the designed form
//! unit1.go        the code you write: `type Form1Handlers struct{}` and a method per event handler
//! unit1_form.go   generated: `type Form1 struct { ccl.Form; Button1 ccl.Button; ... }`,
//!                 `RegisterForm1(app)` and `CreateForm1(app, handlers)` (the .rfm embedded)
//! ```
//!
//! The handlers are found by name when the form loads (`ccl.App.BindHandlers`,
//! by reflection): `OnClick = Button1Click` runs `(*Form1Handlers).Button1Click`,
//! which takes the form, the typed sender and the typed event arguments in
//! whatever mix it wants.
//!
//! The build ([`build_steps`]) first builds the CCL runtime (`capi::Runtime`,
//! shared with Nim and Zig), then runs `go build` with cgo pointed at its
//! static library: `CGO_ENABLED=1`, `CGO_CFLAGS=-I<ccl>/bindings/capi/include`,
//! `CGO_LDFLAGS=<libccl.a> <the system libraries rustc names>` and a
//! `CC` found for it ([`find_c_compiler`]; on Windows the build explains what
//! to install when there is none).
//!
//! Windows differs (see [`super::go_win`]): the C compiler is a MinGW one, which cannot read the
//! MSVC static library, so the program links the CCL DLL: `CGO_LDFLAGS=-L<folder of ccl.dll>`
//! with the binding's `#cgo windows LDFLAGS: -lccl` naming the library once (no system
//! libraries: the DLL has its own), and `ccl.dll` is copied beside the program.

use std::path::{Path, PathBuf};

use super::capi::Runtime;
use super::forms::{self, MainSyntax, MainUnit};
use super::{FormUnits, UnitHandler};
use crate::designer::build::BuildStep;

/// Go's form units (see the module docs).
pub struct GoUnits;

// ---- names ------------------------------------------------------------------------

const GO_KEYWORDS: &[&str] = &[
    "break",
    "default",
    "func",
    "interface",
    "select",
    "case",
    "defer",
    "go",
    "map",
    "struct",
    "chan",
    "else",
    "goto",
    "package",
    "switch",
    "const",
    "fallthrough",
    "if",
    "range",
    "type",
    "continue",
    "for",
    "import",
    "return",
    "var",
];

/// `name` as a Go identifier.
pub fn go_ident(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() || s.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        s.insert(0, 'F');
    }
    if GO_KEYWORDS.contains(&s.as_str()) {
        s.push('_');
    }
    s
}

fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// The method a form's `method` is in Go: exported (`button1_click` and
/// `Button1Click` are `Button1Click`).
pub fn handler_method(method: &str) -> String {
    upper_first(&forms::camel(method))
}

fn form_type_for(form: &str) -> String {
    go_ident(form)
}

fn handlers_type(ty: &str) -> String {
    format!("{ty}Handlers")
}

/// The generated file of unit `unit` (`unit1.go` → `unit1_form.go`).
pub fn form_module_path(unit: &Path) -> PathBuf {
    let stem = unit
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    unit.with_file_name(format!("{stem}_form.go"))
}

fn rfm_var(stem: &str) -> String {
    format!("{}RFM", go_ident(stem))
}

/// The form type the generated file declares (`type Form1 struct {`).
fn form_type_in(module_text: &str) -> Option<String> {
    module_text.lines().find_map(|l| {
        l.trim()
            .strip_prefix("type ")
            .and_then(|r| r.strip_suffix(" struct {"))
            .map(|n| n.trim().to_string())
    })
}

fn unit_form_type(unit: &Path, form: &str) -> String {
    std::fs::read_to_string(form_module_path(unit))
        .ok()
        .and_then(|t| form_type_in(&t))
        .unwrap_or_else(|| form_type_for(form))
}

// ---- reading Go ---------------------------------------------------------------------

/// For every byte: whether it is code (not a comment, a string, a raw
/// string or a rune literal).
pub fn code_mask(text: &str) -> Vec<bool> {
    let b = text.as_bytes();
    let mut mask = vec![true; b.len()];
    let mut i = 0;
    while i < b.len() {
        let (start, end) = match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => (
                i,
                b[i..]
                    .iter()
                    .position(|&c| c == b'\n')
                    .map_or(b.len(), |p| i + p),
            ),
            b'/' if b.get(i + 1) == Some(&b'*') => (
                i,
                text[i + 2..].find("*/").map_or(b.len(), |p| i + 2 + p + 2),
            ),
            b'`' => (
                i,
                text[i + 1..].find('`').map_or(b.len(), |p| i + 1 + p + 1),
            ),
            q @ (b'"' | b'\'') => {
                let mut j = i + 1;
                while j < b.len() && b[j] != q && b[j] != b'\n' {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                (i, (j + 1).min(b.len()))
            }
            _ => {
                i += 1;
                continue;
            }
        };
        mask[start..end].iter_mut().for_each(|m| *m = false);
        i = end;
    }
    mask
}

/// A function or method of a Go file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoFn {
    pub name: String,
    /// Where its name is, in bytes.
    pub name_at: usize,
    /// The receiver's type (`*Form1Handlers`), empty for a function.
    pub recv: String,
    /// The receiver's name (`h`), empty without one.
    pub recv_name: String,
    /// The 0-based line of `func` (after its doc comment).
    pub line: usize,
    /// The 0-based first line of it, its doc comment included.
    pub start_line: usize,
    /// `(name, type)` of the parameters (the name empty when unnamed).
    pub params: Vec<(String, String)>,
    /// Byte range of its body (inside the braces).
    pub body: (usize, usize),
    /// The 0-based line after its closing brace.
    pub end_line: usize,
}

fn is_ident_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80
}

/// The index of the bracket closing the one at `open` (`(`, `{`, `[`).
fn matching(text: &str, mask: &[bool], open: usize) -> Option<usize> {
    let b = text.as_bytes();
    let mut depth = 0;
    for k in open..b.len() {
        if !mask[k] {
            continue;
        }
        match b[k] {
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

/// Splits a parameter list at the commas outside brackets.
fn split_params(list: &str) -> Vec<(String, String)> {
    let mut parts: Vec<String> = Vec::new();
    let mut depth = 0;
    let mut cur = String::new();
    for c in list.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    parts.push(cur);
    let mut out: Vec<(String, String)> = Vec::new();
    for p in parts.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
        match p.split_once(char::is_whitespace) {
            Some((n, t)) if !n.contains(['*', '.', '[', '(']) => {
                out.push((n.to_string(), t.trim().to_string()))
            }
            _ => out.push((String::new(), p.to_string())),
        }
    }
    // `a, b int`: the names before a typed one share its type.
    for k in (0..out.len().saturating_sub(1)).rev() {
        if out[k].0.is_empty()
            && !out[k].1.contains(['*', '.', '[', '('])
            && !out[k + 1].0.is_empty()
            && out.iter().skip(k + 1).any(|(n, _)| !n.is_empty())
        {
            let t = out[k + 1].1.clone();
            out[k] = (std::mem::take(&mut out[k].1), t);
        }
    }
    out
}

/// The functions and methods declared at the top level of a Go file.
pub fn go_fns(text: &str) -> Vec<GoFn> {
    let mask = code_mask(text);
    let b = text.as_bytes();
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let line_of = |at: usize| starts.partition_point(|&s| s <= at) - 1;
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut i = 0;
    while i < b.len() {
        if !mask[i] {
            i += 1;
            continue;
        }
        match b[i] {
            b'{' | b'(' | b'[' => depth += 1,
            b'}' | b')' | b']' => depth -= 1,
            b'f' if depth == 0
                && text[i..].starts_with("func")
                && (i == 0 || !is_ident_byte(b[i - 1]))
                && b.get(i + 4).is_some_and(|c| c.is_ascii_whitespace()) =>
            {
                let mut at = i + 4;
                while at < b.len() && b[at].is_ascii_whitespace() {
                    at += 1;
                }
                let (mut recv, mut recv_name) = (String::new(), String::new());
                if b.get(at) == Some(&b'(') {
                    let Some(close) = matching(text, &mask, at) else {
                        break;
                    };
                    let mut n = close + 1;
                    while n < b.len() && b[n].is_ascii_whitespace() {
                        n += 1;
                    }
                    // `func (x T) Name(`: a receiver; `func (x int) {`: a literal.
                    if !b.get(n).is_some_and(|&c| is_ident_byte(c)) {
                        i = close + 1;
                        continue;
                    }
                    let r = text[at + 1..close].trim();
                    let (name, ty) = r.split_once(char::is_whitespace).unwrap_or(("", r));
                    recv = ty.trim().to_string();
                    recv_name = name.to_string();
                    at = n;
                }
                let name: String = text[at..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if name.is_empty() {
                    i += 4;
                    continue;
                }
                let name_at = at;
                at += name.len();
                // Type parameters: `Name[T any](`.
                if b.get(at) == Some(&b'[') {
                    let Some(c) = matching(text, &mask, at) else {
                        break;
                    };
                    at = c + 1;
                }
                let Some(po) = (at..b.len()).find(|&k| mask[k] && b[k] == b'(') else {
                    break;
                };
                let Some(pc) = matching(text, &mask, po) else {
                    break;
                };
                let params = split_params(&text[po + 1..pc]);
                let Some(bo) = (pc..b.len()).find(|&k| mask[k] && b[k] == b'{') else {
                    break;
                };
                let Some(bc) = matching(text, &mask, bo) else {
                    break;
                };
                let line = line_of(i);
                let mut start_line = line;
                while start_line > 0 && lines[start_line - 1].trim_start().starts_with("//") {
                    start_line -= 1;
                }
                out.push(GoFn {
                    name,
                    name_at,
                    recv,
                    recv_name,
                    line,
                    start_line,
                    params,
                    body: (bo + 1, bc),
                    end_line: line_of(bc) + 1,
                });
                i = bc + 1;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// The methods that are handlers: exported methods whose first parameter is
/// a pointer to the form.
fn handler_fns(text: &str) -> Vec<GoFn> {
    go_fns(text)
        .into_iter()
        .filter(|f| {
            !f.recv.is_empty()
                && f.name.chars().next().is_some_and(|c| c.is_uppercase())
                && f.params
                    .first()
                    .is_some_and(|(_, t)| t.starts_with('*') && !t.starts_with("*ccl."))
        })
        .collect()
}

fn handler_fn(text: &str, method: &str) -> Option<GoFn> {
    let name = handler_method(method);
    let ours = handlers_type_in(text);
    let mut found = handler_fns(text);
    found.retain(|f| f.name == name || ccl::event::same_method(&f.name, method));
    // Another type of the unit may have a method of that name.
    let at = found
        .iter()
        .position(|f| Some(handlers_base(&f.recv)) == ours.as_deref())
        .unwrap_or(0);
    (at < found.len()).then(|| found.swap_remove(at))
}

/// The type a receiver or parameter type points to (`*Form1Handlers`).
fn handlers_base(ty: &str) -> &str {
    ty.trim_start_matches('*').trim()
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The words of `text` that are handler `f`: its name, and the method of that name of
/// each receiver and parameter of the handlers' type.
fn handler_words(text: &str, f: &GoFn) -> Vec<std::ops::Range<usize>> {
    let mask = code_mask(text);
    let ours = handlers_base(&f.recv);
    let receivers: Vec<forms::Receiver> = go_fns(text)
        .iter()
        .flat_map(|g| {
            std::iter::once((&g.recv_name, &g.recv))
                .chain(g.params.iter().map(|(n, t)| (n, t)))
                .filter(|(n, t)| !n.is_empty() && handlers_base(t) == ours)
                .map(|(n, _)| forms::Receiver {
                    name: n.clone(),
                    scope: g.body.0..g.body.1,
                })
                .collect::<Vec<_>>()
        })
        .filter(|r| !rebinds(text, &mask, r))
        .collect();
    forms::whole_words(text, &mask, &f.name, is_ident_char)
        .into_iter()
        .filter(|w| {
            w.start == f.name_at || forms::on_receiver(text, w.start, &receivers, is_ident_char)
        })
        .collect()
}

/// Whether the function declares another `r.name` of its own (`h := ...`, `var h`,
/// `func(h *Doc)`).
fn rebinds(text: &str, mask: &[bool], r: &forms::Receiver) -> bool {
    forms::whole_words(text, mask, &r.name, is_ident_char)
        .into_iter()
        .filter(|w| r.scope.contains(&w.start))
        .any(|w| {
            let end = text[w.end..].find('\n').map_or(text.len(), |i| w.end + i);
            let after = &text[w.end..end];
            let typed = after.starts_with([' ', '\t'])
                && after
                    .trim_start()
                    .starts_with(|c: char| is_ident_char(c) || matches!(c, '*' | '['));
            let declared = after.split_once(":=").is_some_and(|(names, _)| {
                names
                    .chars()
                    .all(|c| is_ident_char(c) || c == ',' || c.is_whitespace())
            });
            let var = text[..w.start].trim_end().ends_with("var");
            let member = text[..w.start].ends_with('.');
            !member && (typed || declared || var)
        })
}

/// Whether a method's body has code: anything but comments and the
/// `_ = name` that silence unused variables.
fn body_has_code(text: &str, f: &GoFn) -> bool {
    let mask = code_mask(text);
    let code: String = text[f.body.0..f.body.1]
        .char_indices()
        .map(|(i, c)| if mask[f.body.0 + i] { c } else { ' ' })
        .collect();
    code.split([';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .any(|s| {
            let silenced = s
                .strip_prefix('_')
                .map(str::trim_start)
                .and_then(|r| r.strip_prefix('='))
                .is_some_and(|r| r.trim().chars().all(|c| c.is_alphanumeric() || c == '_'));
            !silenced
        })
}

/// The type of the unit's handlers (`type Form1Handlers struct`).
fn handlers_type_in(text: &str) -> Option<String> {
    let mask = code_mask(text);
    text.match_indices("type ").find_map(|(i, _)| {
        if !mask[i] || (i > 0 && text.as_bytes()[i - 1] != b'\n') {
            return None;
        }
        let name: String = text[i + 5..]
            .trim_start()
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let rest = text[i + 5..].trim_start()[name.len()..].trim_start();
        (name.ends_with("Handlers") && rest.starts_with("struct")).then_some(name)
    })
}

// ---- the generated files -------------------------------------------------------------

/// The bindings' package for a component `class` in a Go form: `ccl.Button`,
/// or `ccl.Component` for a class they have no type for.
fn go_class(class: &str) -> String {
    forms::bound_name(class).map_or_else(|| "Component".to_string(), |c| c.to_string())
}

/// The generated file's text.
fn form_module_text(unit: &Path, ty: &str, info: &forms::RfmInfo) -> String {
    let stem = unit
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let rfm_name = forms::form_file_of(unit)
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    let var = rfm_var(&stem);
    let root_class = go_class(&info.root_class);
    let low = {
        let mut t = ty.to_string();
        if let Some(f) = t.get(..1) {
            t = f.to_lowercase() + &t[1..];
        }
        if t == ty { format!("{t}_") } else { t }
    };
    let mut s = format!(
        "// Code generated by Final Forge from {rfm_name}; DO NOT EDIT.\n// The designer keeps this file in step with the form; your handlers are in {stem}.go.\n\n\
         package main\n\nimport (\n\t_ \"embed\"\n\n\t\"ccl\"\n)\n\n//go:embed {rfm_name}\nvar {var} string\n\n\
         // {ty} is the form {form} ({rfm_name}) and its components.\ntype {ty} struct {{\n\tccl.{root_class}\n",
        form = info.root
    );
    let mut fields: Vec<(String, String, String)> = Vec::new();
    for c in &info.components {
        let mut id = go_ident(&c.name);
        if id == root_class || fields.iter().any(|(f, _, _)| *f == id) {
            id.push('_');
        }
        fields.push((id, c.name.clone(), c.class.clone()));
    }
    let width = fields
        .iter()
        .map(|(id, _, _)| id.chars().count())
        .max()
        .unwrap_or(0);
    for (id, _, class) in &fields {
        s.push_str(&format!("\t{id:width$} ccl.{}\n", go_class(class)));
    }
    s.push_str("}\n\n");
    s.push_str(&format!("// Register{ty} registers the classes {ty} uses (so only they are linked).\nfunc Register{ty}(app *ccl.App) error {{\n\tfor _, register := range []func(*ccl.App) error{{\n"));
    for class in info.classes() {
        match forms::bound_name(&class) {
            Some(c) => s.push_str(&format!("\t\tccl.Register{c},\n")),
            None => s.push_str(&format!(
                "\t\tfunc(app *ccl.App) error {{ return app.RegisterClass(\"{class}\") }},\n"
            )),
        }
    }
    s.push_str("\t} {\n\t\tif err := register(app); err != nil {\n\t\t\treturn err\n\t\t}\n\t}\n\treturn nil\n}\n\n");
    s.push_str(&format!("// {low}Methods are the methods the form's events name (`OnClick = Button1Click`).\nvar {low}Methods = []string{{"));
    s.push_str(
        &info
            .methods
            .iter()
            .map(|m| format!("{:?}", m.name))
            .collect::<Vec<_>>()
            .join(", "),
    );
    s.push_str("}\n\n");
    s.push_str(&format!(
        "// Create{ty} loads the form; each method the .rfm names is bound to the method of\n// handlers of that name (compared without case or underscores), when it has one:\n// `func (h *{h}) Button1Click(form *{ty}, sender ccl.Button)`.\nfunc Create{ty}(app *ccl.App, handlers any) (*{ty}, error) {{\n\tf := &{ty}{{}}\n\tif err := app.BindHandlers(handlers, f, {low}Methods); err != nil {{\n\t\treturn nil, err\n\t}}\n\t// CCL fires OnCreate while the form loads: LoadFormThen holds it back until the fields below are set.\n\t_, err := app.LoadFormThen({var}, func(root ccl.Component) {{\n",
        h = handlers_type(ty)
    ));
    if root_class == "Component" {
        s.push_str("\t\tf.Component = root\n");
    } else {
        s.push_str(&format!("\t\tf.{root_class} = ccl.As{root_class}(root)\n"));
    }
    for (id, name, class) in &fields {
        let c = go_class(class);
        if c == "Component" {
            s.push_str(&format!("\t\tf.{id} = root.Find({name:?})\n"));
        } else {
            s.push_str(&format!("\t\tf.{id} = ccl.As{c}(root.Find({name:?}))\n"));
        }
    }
    s.push_str("\t})\n\tif err != nil {\n\t\treturn nil, err\n\t}\n\treturn f, nil\n}\n");
    s
}

fn unit_text(stem: &str, form: &str, ty: &str, rfm_name: &str) -> String {
    let h = handlers_type(ty);
    format!(
        "// Event handlers of {form} ({rfm_name}).\n//\n// Final Forge adds a method to {h} when you double-click an event; the\n// rest of the file is yours.  The form's components are in {stem}_form.go,\n// which Final Forge keeps in step with the designer: form.Button1 is the button.\npackage main\n\n\
         import \"ccl\"\n\n\
         // {h} is what {form}'s events call: a method per handler, taking the form,\n// then the sender (ccl.Button..., or ccl.Component) and the event's arguments\n// (ccl.KeyArgs..., or ccl.Event) when it wants them.  Its fields are the form's\n// state.\ntype {h} struct {{\n}}\n\n\
         var _ ccl.Component // the handlers' parameter types are in package ccl\n"
    )
}

impl GoUnits {
    fn write_module(&self, unit: &Path, form: &str) -> std::io::Result<bool> {
        let (_, info) = forms::unit_form(unit, form)?;
        let ty = unit_form_type(unit, form);
        let (_, mut changed) = forms::unit_or_new(unit, || {
            let stem = unit
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let rfm_name = forms::form_file_of(unit)
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default();
            unit_text(&stem, form, &ty, &rfm_name)
        })?;
        changed |=
            forms::write_if_changed(&form_module_path(unit), &form_module_text(unit, &ty, &info))?;
        Ok(changed)
    }

    fn main_syntax() -> MainSyntax {
        MainSyntax {
            comment: "//",
            module_line: |m| format!("// {m}.go"),
            parse_module: |l| {
                l.strip_prefix("// ")
                    .and_then(|r| r.trim().strip_suffix(".go"))
                    .map(str::to_string)
            },
            register_lines: |m, f, created| {
                let mut v = vec![format!("check(Register{f}(app)) // {m}.go")];
                if created {
                    v.push(format!("{m}_handlers := &{}{{}}", handlers_type(f)));
                }
                v
            },
            create_line: |m, f| format!("_ = must(Create{f}(app, {m}_handlers))"),
        }
    }

    fn main_text(units: &[MainUnit]) -> String {
        let (modules, body) = Self::main_syntax().lists(units, "\t");
        format!(
            "// Created by Final Forge: the program and its forms (the project file,\n\
             // Delphi's .dpr).  Final Forge keeps the lists between its `rust-studio:`\n\
             // lines; the rest is yours.\n\
             package main\n\n\
             import (\n\t\"fmt\"\n\t\"os\"\n\n\t\"ccl\"\n)\n\n\
             {modules}\n\
             func main() {{\n\
             \t// Only the classes the forms use are registered, and so linked in.\n\
             \tapp, err := ccl.NewApp(ccl.Options{{}})\n\
             \tcheck(err)\n\
             \tdefer app.Close()\n\
             {body}\
             \tcheck(app.Run())\n\
             }}\n\n\
             func check(err error) {{\n\tif err != nil {{\n\t\tfmt.Fprintln(os.Stderr, \"error:\", err)\n\t\tos.Exit(1)\n\t}}\n}}\n\n\
             func must[T any](v T, err error) T {{\n\tcheck(err)\n\treturn v\n}}\n"
        )
    }

    fn main_unit(&self, rfm: &Path, form: &str) -> std::io::Result<MainUnit> {
        Ok(MainUnit {
            module: crate::designer::codegen::unit_module(rfm),
            form: unit_form_type(&self.unit_path(rfm), form),
            auto_create: forms::Listing::of(rfm)?.auto_create,
        })
    }
}

impl FormUnits for GoUnits {
    fn unit_path(&self, rfm: &Path) -> PathBuf {
        let module = crate::designer::codegen::unit_module(rfm);
        rfm.with_file_name(format!("{module}.go"))
    }
    fn handler_name(&self, method: &str) -> String {
        handler_method(method)
    }
    fn new_unit(&self, form: &str, rfm: &str) -> String {
        let rfm = Path::new(rfm);
        let stem = crate::designer::codegen::unit_module(rfm);
        let rfm_name = rfm
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default();
        unit_text(&stem, form, &form_type_for(form), &rfm_name)
    }
    fn sync_components(
        &self,
        unit: &Path,
        form: &str,
        _fields: &[(String, String)],
    ) -> std::io::Result<bool> {
        self.write_module(unit, form)
    }
    fn add_handler(
        &self,
        unit: &Path,
        form: &str,
        method: &str,
        event: &str,
        args: &str,
        sender: &str,
    ) -> std::io::Result<usize> {
        if !unit.exists() {
            self.write_module(unit, form)?;
        }
        let text = std::fs::read_to_string(unit)?;
        if let Some(f) = handler_fn(&text, method) {
            return Ok(f.line + 2);
        }
        forms::unit_form(unit, form)?;
        let name = handler_method(method);
        let ty = unit_form_type(unit, form);
        let recv = handlers_type_in(&text).unwrap_or_else(|| handlers_type(&ty));
        let sender_ty = forms::class_of_type(sender)
            .map_or_else(|| "ccl.Component".to_string(), |c| format!("ccl.{c}"));
        let mut params = format!("form *{ty}, sender {sender_ty}");
        if let Some(a) = forms::args_name(args) {
            if a == "EventArgs" {
                params.push_str(", ev ccl.Event");
            } else {
                params.push_str(&format!(", args ccl.{a}"));
            }
        }
        let note = if name == method {
            String::new()
        } else {
            format!(" (`{method}` in the form)")
        };
        let eol = forms::eol_of(&text);
        let mut out = text.trim_end_matches(['\r', '\n']).to_string();
        out.push_str(&format!("{eol}{eol}// {name} handles `{event}`{note}.{eol}func (h *{recv}) {name}({params}) {{{eol}}}{eol}"));
        forms::save_unit(unit, &out)?;
        self.write_module(unit, form)?;
        Ok(handler_fn(&out, method).map_or(1, |f| f.line + 2))
    }
    fn rename_handler(&self, unit: &Path, old: &str, new: &str) -> std::io::Result<bool> {
        let Some(text) = forms::read_if_exists(unit)? else {
            return Ok(false);
        };
        let Some(f) = handler_fn(&text, old) else {
            return Ok(false);
        };
        let new_name = handler_method(new);
        let taken = |g: &GoFn| {
            handlers_base(&g.recv) == handlers_base(&f.recv)
                && (g.name == new_name || ccl::event::same_method(&g.name, new))
        };
        if go_fns(&text).iter().any(taken) {
            return Ok(false);
        }
        let (_, info) = forms::unit_form(unit, "")?;
        let out = forms::respell(&text, handler_words(&text, &f), &new_name);
        // The doc comment starts with the name too.
        let doc = handler_fn(&out, new).map_or(0..0, |f| f.start_line..f.line);
        let lines: Vec<String> = out
            .lines()
            .enumerate()
            .map(|(i, l)| {
                if !doc.contains(&i) {
                    return l.to_string();
                }
                l.replace(
                    &format!("// {} handles", f.name),
                    &format!("// {new_name} handles"),
                )
                .replace(&format!(" (`{old}` in the form)"), "")
            })
            .collect();
        forms::save_unit(
            unit,
            &forms::join_lines(&lines, forms::eol_of(&text), &text),
        )?;
        self.write_module(unit, &info.root)?;
        Ok(true)
    }
    fn handler_has_code(&self, unit: &Path, method: &str) -> bool {
        let Ok(text) = std::fs::read_to_string(unit) else {
            return false;
        };
        handler_fn(&text, method).is_some_and(|f| body_has_code(&text, &f))
    }
    fn remove_handler(&self, unit: &Path, method: &str) -> std::io::Result<bool> {
        let Some(text) = forms::read_if_exists(unit)? else {
            return Ok(false);
        };
        let Some(f) = handler_fn(&text, method) else {
            return Ok(false);
        };
        if body_has_code(&text, &f) {
            return Ok(false);
        }
        let lines: Vec<&str> = text.lines().collect();
        // With one blank line around it: the one before, else the one after.
        let (mut start, mut end) = (f.start_line, f.end_line);
        if start > 0 && lines[start - 1].trim().is_empty() {
            start -= 1;
        } else if lines.get(end).is_some_and(|l| l.trim().is_empty()) {
            end += 1;
        }
        let out: Vec<String> = lines
            .iter()
            .enumerate()
            .filter(|(i, _)| *i < start || *i >= end)
            .map(|(_, l)| l.to_string())
            .collect();
        let (_, info) = forms::unit_form(unit, "")?;
        forms::save_unit(unit, &forms::join_lines(&out, forms::eol_of(&text), &text))?;
        self.write_module(unit, &info.root)?;
        Ok(true)
    }
    fn handlers(&self, text: &str) -> Vec<UnitHandler> {
        handler_fns(text)
            .into_iter()
            .map(|f| {
                let mut sender = "dyn Component".to_string();
                let mut args = "()".to_string();
                for (_, t) in f.params.iter().skip(1) {
                    let t = t.trim();
                    let Some(r) = t.strip_prefix("ccl.") else {
                        continue;
                    };
                    if r == "Event" {
                        args = "EventArgs".into();
                    } else if r.ends_with("Args") {
                        args = forms::ccl_args_of(r);
                    } else if r != "Component" {
                        sender = r.to_string();
                    }
                }
                UnitHandler {
                    method: f.name,
                    sender,
                    args,
                }
            })
            .collect()
    }
    fn handler_line(&self, text: &str, method: &str) -> Option<usize> {
        handler_fn(text, method).map(|f| f.line)
    }
    fn create_project(&self, dir: &Path, form: &str) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        ensure_go_mod(dir)?;
        let rfm = dir.join("unit1.rfm");
        let main = dir.join("main.go");
        if !main.exists() {
            std::fs::write(
                &main,
                Self::main_text(&[MainUnit {
                    module: "unit1".into(),
                    form: form_type_for(form),
                    auto_create: true,
                }]),
            )?;
        }
        let unit = self.unit_path(&rfm);
        if !unit.exists() {
            std::fs::write(&unit, self.new_unit(form, &rfm.to_string_lossy()))?;
        }
        Ok(rfm)
    }
    fn ensure_project_files(
        &self,
        dir: &Path,
        rfm: &Path,
        form: &str,
    ) -> std::io::Result<Vec<PathBuf>> {
        let mut written = Vec::new();
        if ensure_go_mod(dir)? {
            written.push(dir.join("go.mod"));
        }
        let unit = self.unit_path(rfm);
        if !unit.exists() || !form_module_path(&unit).exists() {
            self.write_module(&unit, form)?;
            written.push(unit.clone());
        }
        let main = dir.join("main.go");
        let in_dir = rfm.parent().is_some_and(|p| super::same_file(p, dir));
        let entry = self.main_unit(rfm, form)?;
        if !main.exists() && in_dir {
            std::fs::write(&main, Self::main_text(&[entry]))?;
            written.push(main);
        } else if in_dir && let Ok(old) = std::fs::read_to_string(&main) {
            let first = forms::Listing::of(rfm)?.data_module;
            if let Some(new) = Self::main_syntax().add_unit(&old, &entry, first) {
                forms::save_unit(&main, &new)?;
                written.push(main);
            }
        }
        Ok(written)
    }
    fn main_file(&self, dir: &Path) -> Option<PathBuf> {
        Some(dir.join("main.go"))
    }
    fn project_units(&self, main_text: &str) -> Vec<String> {
        Self::main_syntax().modules(main_text)
    }
    fn add_project_unit(
        &self,
        dir: &Path,
        rfm: &Path,
        form: &str,
        first: bool,
    ) -> std::io::Result<bool> {
        let main = dir.join("main.go");
        let Ok(old) = std::fs::read_to_string(&main) else {
            return Ok(false);
        };
        match Self::main_syntax().add_unit(&old, &self.main_unit(rfm, form)?, first) {
            Some(new) => forms::save_unit(&main, &new).map(|_| true),
            None => Ok(false),
        }
    }
    fn remove_project_unit(&self, main_text: &str, module: &str) -> Option<String> {
        Self::main_syntax().remove_unit(main_text, module)
    }
    fn generated_files(&self, unit: &Path) -> Vec<PathBuf> {
        vec![form_module_path(unit)]
    }
}

// ---- go.mod --------------------------------------------------------------------------

/// The Go module of the CCL bindings (`bindings/go/ccl` of the CCL
/// `CCL_PATH` names).
pub fn bindings_module() -> PathBuf {
    Path::new(&crate::designer::codegen::ccl_path())
        .join("bindings")
        .join("go")
        .join("ccl")
}

/// The header folder of the C ABI (`bindings/capi/include`).
pub fn header_dir() -> PathBuf {
    Path::new(&crate::designer::codegen::ccl_path())
        .join("bindings")
        .join("capi")
        .join("include")
}

const REPLACE_NOTE: &str = "// rust-studio: the CCL bindings; Final Forge keeps this path pointing at the CCL it runs with";

fn slashes(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// `text` (a go.mod) with the `replace ccl =>` line pointing at `module`.
fn with_replace(text: &str, module: &Path) -> String {
    let line = format!("replace ccl => \"{}\"", slashes(module));
    let eol = forms::eol_of(text);
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    match lines
        .iter()
        .position(|l| l.trim_start().starts_with("replace ccl "))
    {
        Some(i) => lines[i] = line,
        None => {
            if !text.lines().any(|l| l.contains("rust-studio:")) {
                lines.push(String::new());
                lines.push(REPLACE_NOTE.to_string());
            }
            lines.push(line);
        }
    }
    if !lines
        .iter()
        .any(|l| l.trim_start().starts_with("require ccl ") || l.trim() == "ccl v0.0.0")
    {
        let at = lines
            .iter()
            .position(|l| l.trim_start().starts_with("go "))
            .map_or(lines.len(), |i| i + 1);
        lines.splice(at..at, [String::new(), "require ccl v0.0.0".to_string()]);
    }
    forms::join_lines(&lines, eol, text)
}

/// A new go.mod for the project in `dir`.
fn new_go_mod(dir: &Path) -> String {
    let module = super::go::default_module_path(dir);
    with_replace(
        &format!("module {module}\n\ngo {}\n", super::go::language_version()),
        &bindings_module(),
    )
}

/// Makes go.mod (or points the one there at this CCL); whether it wrote.
pub fn ensure_go_mod(dir: &Path) -> std::io::Result<bool> {
    let path = dir.join("go.mod");
    let old = forms::read_if_exists(&path)?;
    let text = match &old {
        Some(t) => with_replace(t, &bindings_module()),
        None => new_go_mod(dir),
    };
    if old.as_ref() == Some(&text) {
        return Ok(false);
    }
    forms::save_unit(&path, &text).map(|()| true)
}

/// Whether the project in `dir` uses CCL (its go.mod requires `ccl`).
pub fn uses_ccl(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("go.mod")).is_ok_and(|t| {
        t.lines().any(|l| {
            l.trim_start().starts_with("replace ccl ") || l.trim_start().starts_with("require ccl ")
        })
    })
}

// ---- the build -----------------------------------------------------------------------

/// A C compiler for cgo and what it needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CCompiler {
    /// `CC`, when cgo should be told (empty: its default, `gcc`/`cc` on the PATH).
    pub cc: String,
    /// A folder to put on the PATH (a MinGW `bin`).
    pub path: Option<PathBuf>,
    /// The compiler is Zig's.
    pub zig: bool,
}

/// The folders MinGW-w64 and friends install to on Windows.
fn windows_gcc_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = [
        "C:/msys64/ucrt64/bin",
        "C:/msys64/mingw64/bin",
        "C:/mingw64/bin",
        "C:/mingw32/bin",
        "C:/ProgramData/mingw64/mingw64/bin",
        "C:/ProgramData/chocolatey/lib/mingw/tools/install/mingw64/bin",
        "C:/TDM-GCC-64/bin",
        "C:/Program Files/mingw-w64/mingw64/bin",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    if let Some(home) = super::home_dir() {
        dirs.push(
            home.join("scoop")
                .join("apps")
                .join("mingw")
                .join("current")
                .join("bin"),
        );
        dirs.push(
            home.join("scoop")
                .join("apps")
                .join("gcc")
                .join("current")
                .join("bin"),
        );
        dirs.push(home.join("scoop").join("shims"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        // winget install BrechtSanders.WinLibs.POSIX.UCRT
        if let Ok(rd) = std::fs::read_dir(
            PathBuf::from(local)
                .join("Microsoft")
                .join("WinGet")
                .join("Packages"),
        ) {
            for e in rd.flatten() {
                if e.file_name()
                    .to_string_lossy()
                    .starts_with("BrechtSanders.WinLibs")
                {
                    dirs.push(e.path().join("mingw64").join("bin"));
                    dirs.push(e.path().join("mingw32").join("bin"));
                }
            }
        }
    }
    dirs
}

/// Finds the C compiler cgo will use, as Go would (the `CC` setting or
/// variable, `gcc` or `cc` or `clang` on the PATH), and on Windows also
/// MinGW-w64 in its usual folders and `zig cc`.  `Err` says what to install.
pub fn find_c_compiler(configured_cc: &str, extra_dirs: &[PathBuf]) -> Result<CCompiler, String> {
    let configured = if configured_cc.trim().is_empty() {
        std::env::var("CC").unwrap_or_default()
    } else {
        configured_cc.trim().to_string()
    };
    if !configured.trim().is_empty() {
        // The user's choice: only checked, never replaced.
        let first = super::split_words(&configured)
            .into_iter()
            .next()
            .unwrap_or_default();
        if Path::new(&first)
            .file_stem()
            .is_some_and(|n| n.eq_ignore_ascii_case("cl"))
        {
            return Err(format!(
                "The C compiler {configured:?} (the CC setting or variable) is Visual Studio's cl.exe, which cgo cannot use.{}",
                super::go_win::no_compiler_help(false)
            ));
        }
        return if super::find_on_path(&first).is_some() || Path::new(&first).is_file() {
            Ok(CCompiler {
                cc: String::new(),
                path: None,
                zig: configured.contains("zig"),
            })
        } else {
            Err(format!(
                "The C compiler {configured:?} (the CC setting or variable) was not found.{}",
                install_hint()
            ))
        };
    }
    let mut dirs = extra_dirs.to_vec();
    if cfg!(windows) {
        // Nim's bundled MinGW, w64devkit, MSYS2, scoop, WinLibs... (the PATH is searched first).
        dirs.extend(super::go_win::usual_places(
            super::find_on_path("nim").as_deref(),
            super::home_dir().as_deref(),
        ));
        dirs.extend(windows_gcc_dirs());
        let path: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        if let Some(gcc) = super::go_win::pick_gcc(&path, &dirs, &|p| p.is_file()) {
            // Plain `gcc` on the PATH is cgo's own default; anything else is named.
            let default = gcc
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("gcc.exe"))
                && super::find_on_path("gcc").is_some_and(|p| p == gcc);
            return Ok(CCompiler {
                cc: if default {
                    String::new()
                } else {
                    slashes(&gcc)
                },
                path: if default {
                    None
                } else {
                    gcc.parent().map(Path::to_path_buf)
                },
                zig: false,
            });
        }
        if let Some(zig) = super::locate_program("", "zig", &dirs) {
            return Ok(CCompiler {
                cc: format!("\"{}\" cc -target x86_64-windows-gnu", slashes(&zig)),
                path: None,
                zig: true,
            });
        }
        return Err(super::go_win::no_compiler_help(
            super::find_on_path("cl").is_some(),
        ));
    }
    for cc in ["gcc", "cc", "clang"] {
        if super::locate_program("", cc, &dirs).is_some() {
            return Ok(CCompiler {
                cc: String::new(),
                path: None,
                zig: false,
            });
        }
    }
    if let Some(zig) = super::locate_program("", "zig", &dirs) {
        return Ok(CCompiler {
            cc: format!("\"{}\" cc", slashes(&zig)),
            path: None,
            zig: true,
        });
    }
    Err(format!(
        "cgo needs a C compiler and none was found.{}",
        install_hint()
    ))
}

/// What to install for cgo.
pub fn install_hint() -> String {
    if cfg!(windows) {
        format!(" {}", super::go_win::no_compiler_help(false))
    } else {
        let how = if cfg!(target_os = "macos") {
            "xcode-select --install".to_string()
        } else {
            crate::sysdeps::install_hint_here(&[crate::sysdeps::Dep::Compiler])
        };
        format!(
            " Go programs that use CCL are built with cgo, which needs a C compiler: install gcc ({how}; Tools > Check Dependencies does it) or set CC in Tools > Options > Languages > Go."
        )
    }
}

/// rustc's native libraries (`-ldl -lgcc_s`, `kernel32.lib`) as linker
/// arguments for gcc, clang or Zig (libc's own left out on Windows).
pub fn link_libs(native: &str) -> Vec<String> {
    native
        .split_whitespace()
        .filter_map(|w| {
            if w.starts_with('/') {
                None // MSVC linker directives (`/defaultlib:msvcrt`): GNU ld takes them for file names
            } else if let Some(l) = w.strip_suffix(".lib") {
                (!matches!(
                    l,
                    "msvcrt" | "ucrt" | "vcruntime" | "legacy_stdio_definitions"
                ))
                .then(|| format!("-l{l}"))
            } else {
                Some(w.to_string())
            }
        })
        .collect()
}

/// `CGO_*` and `CC` for building against `runtime`.
pub fn cgo_env(
    runtime: &Runtime,
    cc: &CCompiler,
    existing: &[(String, String)],
) -> Vec<(String, String)> {
    cgo_env_for(cfg!(windows), runtime, cc, existing)
}

/// [`cgo_env`] for Windows (`windows`) or the other systems; separate so that tests can ask for either.
pub fn cgo_env_for(
    windows: bool,
    runtime: &Runtime,
    cc: &CCompiler,
    existing: &[(String, String)],
) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = vec![("CGO_ENABLED".into(), "1".into())];
    let get = |k: &str| {
        existing
            .iter()
            .rev()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
            .or_else(|| std::env::var(k).ok())
            .unwrap_or_default()
    };
    let quote = |p: &Path| {
        let s = slashes(p);
        if s.contains(' ') {
            format!("\"{s}\"")
        } else {
            s
        }
    };
    let mut cflags = vec![format!("-I{}", quote(&header_dir()))];
    let prev = get("CGO_CFLAGS");
    if !prev.trim().is_empty() {
        cflags.push(prev);
    }
    // Default Go flags are used when CGO_CFLAGS is unset; keep optimization.
    if get("CGO_CFLAGS").trim().is_empty() {
        cflags.push("-O2 -g".into());
    }
    env.push(("CGO_CFLAGS".into(), cflags.join(" ")));
    let mut ld = Vec::new();
    if windows {
        // The DLL (MinGW cannot read the MSVC static library): the folder only, as the binding's
        // `#cgo windows LDFLAGS: -lccl` names the library, once.  A path to the library here
        // would be on the link line once for every cgo package, runtime/cgo's among them.
        ld.push(format!("-L{}", quote(&runtime.dll_dir())));
    } else {
        ld.push(quote(&runtime.lib_file()));
        ld.extend(link_libs(&runtime.native_libs()));
    }
    let prev = get("CGO_LDFLAGS");
    if !prev.trim().is_empty() {
        ld.push(prev);
    }
    env.push(("CGO_LDFLAGS".into(), ld.join(" ")));
    if !cc.cc.is_empty() {
        env.push(("CC".into(), cc.cc.clone()));
    }
    if let Some(dir) = &cc.path {
        let mut paths = vec![dir.clone()];
        let cur = existing
            .iter()
            .rev()
            .find(|(n, _)| n.eq_ignore_ascii_case("PATH"))
            .map(|(_, v)| v.clone())
            .or_else(|| std::env::var("PATH").ok())
            .unwrap_or_default();
        paths.extend(std::env::split_paths(&cur));
        if let Ok(p) = std::env::join_paths(paths) {
            env.push(("PATH".into(), p.to_string_lossy().to_string()));
        }
    }
    env
}

/// The steps of a build of the Go project in `dir` that uses CCL: go.mod
/// pointed at this CCL, the CCL runtime built (cached), then `go build`
/// with cgo's environment; `None` when the project does not use CCL.
pub fn build_steps(
    dir: &Path,
    go: &Path,
    release: bool,
    debug: bool,
) -> Option<(Vec<BuildStep>, Option<PathBuf>)> {
    if !uses_ccl(dir) {
        return None;
    }
    let runtime = Runtime::for_project(dir);
    let dll = runtime.dll_file();
    let (args, exe) = super::go::build_args(dir, release, debug);
    let mut steps: Vec<BuildStep> = Vec::new();
    let d = dir.to_path_buf();
    steps.push(BuildStep::Work {
        status: format!("Pointing go.mod at the CCL bindings in {}", bindings_module().display()),
        work: Box::new(move || {
            let module = bindings_module();
            if !module.join("go.mod").is_file() {
                return Err(format!("The CCL Go bindings were not found in {} (CCL_PATH is {}): Final Forge's bindings/go folder is missing.", module.display(), crate::designer::codegen::ccl_path()));
            }
            ensure_go_mod(&d).map(|_| ()).map_err(|e| format!("Could not update go.mod: {e}"))
        }),
    });
    // The C compiler first: no use building the runtime for nothing.
    let configured = super::go::settings().cc;
    let cc = find_c_compiler(&configured, &[]);
    let cc_ok = cc.clone();
    steps.push(BuildStep::Work {
        status: String::new(),
        work: Box::new(move || cc_ok.map(|_| ())),
    });
    steps.extend(runtime.steps(&super::cargo_program()));
    if let Some(out) = exe.as_ref().and_then(|e| e.parent()) {
        let out = out.to_path_buf();
        steps.push(BuildStep::Work {
            status: format!("Building into {}", out.display()),
            work: Box::new(move || {
                std::fs::create_dir_all(&out)
                    .map_err(|e| format!("cannot create {}: {e}", out.display()))
            }),
        });
    }
    let (go, dir) = (go.to_path_buf(), dir.to_path_buf());
    steps.push(BuildStep::Later(Box::new(move || {
        let mut step = super::go::go_step(&go, &args, &dir, "error");
        match cc {
            Ok(cc) => {
                if let BuildStep::Run { env, .. } = &mut step {
                    let add = cgo_env(&runtime, &cc, env);
                    env.extend(add);
                }
                step
            }
            Err(e) => BuildStep::Work {
                status: String::new(),
                work: Box::new(move || Err(e)),
            },
        }
    })));
    // Windows: the program loads ccl.dll from its own folder.
    if cfg!(windows)
        && let Some(out) = exe.as_ref().and_then(|e| e.parent())
    {
        let (from, to) = (dll, out.join(super::capi::DLL_NAME));
        steps.push(BuildStep::Work {
            status: format!("Copying {} beside the program", super::capi::DLL_NAME),
            work: Box::new(move || copy_dll(&from, &to)),
        });
    }
    Some((steps, exe))
}

pub use super::capi::copy_dll;

/// The form's `OnCreate` event: the `.rfm` binds `FormCreate` (the name the designer gives), and the
/// handler is added by [`GoUnits::add_handler`] with `setter` as its body under a comment that shows
/// how Go sets a property.
fn add_on_create(rfm: &Path, unit: &Path, setter: &str) -> std::io::Result<()> {
    let text = std::fs::read_to_string(rfm)?;
    if !text.contains(
        "
  OnCreate = ",
    ) {
        let at = "  Caption = 'Form1'
";
        if let Some(i) = text.find(at) {
            let end = i + at.len();
            std::fs::write(
                rfm,
                format!(
                    "{}  OnCreate = FormCreate
{}",
                    &text[..end],
                    &text[end..]
                ),
            )?;
        }
    }
    GoUnits.add_handler(unit, "Form1", "FormCreate", "OnCreate", "()", "Form")?;
    let code = std::fs::read_to_string(unit)?;
    let body = format!(
        "{{
	// OnCreate runs once when the form is created. In Go a property is set by calling
	// the component's SetXxx method (SetCaption here), as the designer's bindings do.
{setter}
}}
"
    );
    std::fs::write(
        unit,
        super::common::replace_after(
            &code,
            ") FormCreate(",
            "{
}
",
            &body,
        ),
    )
}

/// The template "go_application": a form project with one form.
pub fn create_application(dir: &Path) -> std::io::Result<PathBuf> {
    let rfm = GoUnits.create_project(dir, "Form1")?;
    if !rfm.exists() {
        std::fs::write(&rfm, super::NEW_FORM_RFM)?;
    }
    let unit = GoUnits.unit_path(&rfm);
    GoUnits.sync_components(&unit, "Form1", &[])?;
    add_on_create(&rfm, &unit, "	form.SetCaption(\"Form1 - set by OnCreate\")")?;
    GoUnits.ensure_project_files(dir, &rfm, "Form1")?;
    super::common::form_notes(
        dir,
        "Go",
        false,
        "unit1.go",
        "F9 builds the CCL runtime once, then `go build` (needs Go and a C compiler), and runs it.",
        "bin/\n*.test\n",
    )?;
    Ok(rfm)
}

/// The template "go_button_demo": the application with `Button1` and `Label1` and the click handler.
pub fn create_button_demo(dir: &Path) -> std::io::Result<PathBuf> {
    let rfm = super::common::button_demo(&GoUnits, dir, super::common::fill_go)?;
    add_on_create(
        &rfm,
        &GoUnits.unit_path(&rfm),
        "	form.Label1.SetCaption(\"Set by OnCreate\")",
    )?;
    super::common::form_notes(
        dir,
        "Go",
        true,
        "unit1.go",
        "F9 builds the CCL runtime once, then `go build` (needs Go and a C compiler), and runs it.",
        "bin/\n*.test\n",
    )?;
    Ok(rfm)
}

/// The template "go_skia_gallery": the gallery form with Go handlers; the program asks for the Skia widgetset.
pub fn create_skia_gallery(dir: &Path) -> std::io::Result<PathBuf> {
    let rfm = super::common::skia_gallery(&GoUnits, dir, fill_gallery)?;
    super::common::form_notes(
        dir,
        "Go",
        false,
        "unit1.go",
        "F9 builds the CCL runtime once with Skia, then `go build` (needs Go and a C compiler), and runs it in a Skia window.",
        "bin/\n*.test\n",
    )?;
    std::fs::write(dir.join("ccl-widgetset"), "skia\n")?;
    let main = dir.join("main.go");
    if let Ok(text) = std::fs::read_to_string(&main) {
        std::fs::write(
            &main,
            text.replacen(
                "ccl.NewApp(ccl.Options{})",
                "ccl.NewApp(ccl.Options{WidgetSet: \"skia\"})",
                1,
            ),
        )?;
    }
    Ok(rfm)
}

/// The handlers of the Skia / Material Gallery (see `common::GALLERY_HANDLERS`).
fn fill_gallery(text: &str) -> String {
    let t = text
        .replacen("struct {\n}", "struct {\n\tclicks int\n}", 1)
        .replacen("import \"ccl\"", "import (\n\t\"fmt\"\n\n\t\"ccl\"\n)", 1);
    let t = super::common::replace_after(
        &t,
        ") FilledButtonClick(",
        "{\n}\n",
        "{\n\th.clicks++\n\tform.AppBar.SetCaption(fmt.Sprintf(\"Filled clicked %dx\", h.clicks))\n}\n",
    );
    let t = super::common::replace_after(
        &t,
        ") DarkSwitchChange(",
        "{\n}\n",
        "{\n\t// The Material look, dark or light (a runtime built for Skia).\n\tif err := sender.App().MaterialDark(sender.On()); err != nil {\n\t\tfmt.Println(\"error:\", err)\n\t}\n}\n",
    );
    super::common::replace_after(
        &t,
        ") NavSelect(",
        "{\n}\n",
        "{\n\tpages := []string{\"Material\", \"Modern\", \"Classic\", \"Data\", \"Dialogs\"}\n\tform.AppBar.SetCaption(pages[args.Value()])\n}\n",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNIT: &str = "package main\n\nimport \"ccl\"\n\ntype Form1Handlers struct {\n\tclicks int\n}\n\n// Button1Click handles `OnClick`.\nfunc (h *Form1Handlers) Button1Click(form *Form1, sender ccl.Button) {\n\th.clicks++ // \"}\"\n\tform.Label1.SetCaption(`}`)\n}\n\nfunc (h *Form1Handlers) Edit1KeyDown(form *Form1, sender ccl.Edit, args ccl.KeyArgs) {\n\tif args.Key() == 13 {\n\t\tform.Button1.Click()\n\t}\n}\n\nfunc helper(x int) int { return x }\n\nfunc (h *Form1Handlers) Any(form *Form1, ev ccl.Event) error { return nil }\n\nfunc (h Form1Handlers) Count() int { return h.clicks }\n";

    #[test]
    fn handlers_are_found_in_a_unit() {
        crate::register();
        let hs = GoUnits.handlers(UNIT);
        assert_eq!(
            hs.iter().map(|h| h.method.as_str()).collect::<Vec<_>>(),
            ["Button1Click", "Edit1KeyDown", "Any"]
        );
        assert_eq!(
            (hs[0].sender.as_str(), hs[0].args.as_str()),
            ("Button", "()")
        );
        assert_eq!(
            (hs[1].sender.as_str(), hs[1].args.as_str()),
            ("Edit", "KeyArgs")
        );
        assert_eq!(
            (hs[2].sender.as_str(), hs[2].args.as_str()),
            ("dyn Component", "EventArgs")
        );
        assert_eq!(GoUnits.handler_line(UNIT, "button1_click"), Some(9));
        assert_eq!(handler_method("button1_click"), "Button1Click");
        assert_eq!(go_fns(UNIT).len(), 5);
    }

    #[test]
    fn a_unit_gets_stubs_renames_and_loses_empty_handlers() {
        crate::register();
        let d = std::env::temp_dir().join(format!("rs-goforms-unit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let rfm = d.join("unit1.rfm");
        std::fs::write(&rfm, "object Form1: Form\n  OnCreate = FormCreate\n  object Button1: Button\n    OnClick = Button1Click\n  end\n  object Edit1: Edit\n    OnKeyDown = edit1KeyDown\n  end\nend\n").unwrap();
        let unit = GoUnits.unit_path(&rfm);
        assert_eq!(unit, d.join("unit1.go"));
        GoUnits.sync_components(&unit, "Form1", &[]).unwrap();
        let module = std::fs::read_to_string(form_module_path(&unit)).unwrap();
        assert!(
            module.contains(
                "type Form1 struct {\n\tccl.Form\n\tButton1 ccl.Button\n\tEdit1   ccl.Edit\n}"
            ),
            "{module}"
        );
        assert!(
            module.contains("//go:embed unit1.rfm\nvar unit1RFM string")
                && module.contains("\t\tf.Button1 = ccl.AsButton(root.Find(\"Button1\"))"),
            "{module}"
        );
        // OnCreate fires while the form loads: the fields must be set before the handlers run.
        let load = module
            .find("app.LoadFormThen(unit1RFM, func(root ccl.Component) {")
            .expect(&module);
        assert!(
            module.find("\t\tf.Form = ccl.AsForm(root)").unwrap() > load
                && !module.contains("app.LoadForm(unit1RFM)"),
            "{module}"
        );
        assert!(
            module.contains("ccl.RegisterButton,")
                && module.contains("ccl.RegisterEdit,")
                && module.contains("ccl.RegisterForm,"),
            "{module}"
        );
        assert!(
            module.contains(
                "var form1Methods = []string{\"FormCreate\", \"Button1Click\", \"edit1KeyDown\"}"
            ),
            "{module}"
        );
        let l1 = GoUnits
            .add_handler(&unit, "Form1", "Button1Click", "OnClick", "()", "Button")
            .unwrap();
        let l2 = GoUnits
            .add_handler(
                &unit,
                "Form1",
                "edit1KeyDown",
                "OnKeyDown",
                "KeyArgs",
                "Edit",
            )
            .unwrap();
        let text = std::fs::read_to_string(&unit).unwrap();
        assert!(text.contains("// Button1Click handles `OnClick`.\nfunc (h *Form1Handlers) Button1Click(form *Form1, sender ccl.Button) {\n}\n"), "{text}");
        assert!(text.contains("func (h *Form1Handlers) Edit1KeyDown(form *Form1, sender ccl.Edit, args ccl.KeyArgs) {\n}\n"), "{text}");
        assert_eq!(text.lines().nth(l1 - 1), Some("}"), "{text}");
        assert!(l2 > l1);
        assert_eq!(
            GoUnits
                .add_handler(&unit, "Form1", "button1Click", "OnClick", "()", "Button")
                .unwrap(),
            l1,
            "once"
        );
        assert!(
            GoUnits
                .rename_handler(&unit, "edit1KeyDown", "edit1Enter")
                .unwrap()
        );
        let text = std::fs::read_to_string(&unit).unwrap();
        assert!(
            text.contains("func (h *Form1Handlers) Edit1Enter(")
                && !text.contains("Edit1KeyDown")
                && !text.contains("in the form"),
            "{text}"
        );
        assert!(!GoUnits.handler_has_code(&unit, "Button1Click"));
        std::fs::write(
            &unit,
            text.replace(
                "sender ccl.Edit, args ccl.KeyArgs) {\n}",
                "sender ccl.Edit, args ccl.KeyArgs) {\n\t_ = form\n\tprintln(\"hi\")\n}",
            ),
        )
        .unwrap();
        assert!(GoUnits.handler_has_code(&unit, "edit1Enter"));
        assert!(GoUnits.remove_handler(&unit, "Button1Click").unwrap());
        assert!(!GoUnits.remove_handler(&unit, "edit1Enter").unwrap());
        let text = std::fs::read_to_string(&unit).unwrap();
        assert!(
            !text.contains("Button1Click") && text.contains("Edit1Enter"),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_templates_set_a_property_in_on_create() {
        crate::register();
        let root = std::env::temp_dir().join(format!("rs-goforms-oncreate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (demo, setter) in [
            (false, "form.SetCaption(\"Form1 - set by OnCreate\")"),
            (true, "form.Label1.SetCaption(\"Set by OnCreate\")"),
        ] {
            let d = root.join(if demo { "demo" } else { "app" });
            std::fs::create_dir_all(&d).unwrap();
            let rfm = if demo {
                create_button_demo(&d)
            } else {
                create_application(&d)
            }
            .unwrap();
            let rfm_text = std::fs::read_to_string(&rfm).unwrap();
            assert!(
                rfm_text.contains(
                    "  Caption = 'Form1'
  OnCreate = FormCreate
"
                ),
                "{rfm_text}"
            );
            let code = std::fs::read_to_string(d.join("unit1.go")).unwrap();
            assert!(
                code.contains(
                    "// FormCreate handles `OnCreate`.
func (h *Form1Handlers) FormCreate(form *Form1, sender ccl.Form) {
	// OnCreate runs once"
                ),
                "{code}"
            );
            assert!(
                code.contains(&format!(
                    "
	{setter}
}}
"
                )) && code.contains("SetXxx method"),
                "{code}"
            );
            let names: Vec<_> = GoUnits
                .handlers(&code)
                .into_iter()
                .map(|h| h.method)
                .collect();
            assert_eq!(
                names,
                if demo {
                    vec!["Button1Click", "FormCreate"]
                } else {
                    vec!["FormCreate"]
                },
                "{code}"
            );
            let module = std::fs::read_to_string(form_module_path(&d.join("unit1.go"))).unwrap();
            assert!(module.contains("\"FormCreate\""), "{module}");
            if demo {
                assert!(
                    code.contains("Clicked %d time%s")
                        && code.contains("form.Label1.SetCaption(fmt.Sprintf("),
                    "{code}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_project_lists_its_forms_in_main_go() {
        crate::register();
        let d = std::env::temp_dir()
            .join(format!("rs-goforms-main-{}", std::process::id()))
            .join("project1");
        let _ = std::fs::remove_dir_all(d.parent().unwrap());
        std::fs::create_dir_all(&d).unwrap();
        let rfm = create_application(&d).unwrap();
        assert_eq!(rfm, d.join("unit1.rfm"));
        let gomod = std::fs::read_to_string(d.join("go.mod")).unwrap();
        assert!(
            gomod.contains("module project1\n")
                && gomod.contains("require ccl v0.0.0")
                && gomod.contains("replace ccl => \""),
            "{gomod}"
        );
        assert!(uses_ccl(&d));
        let main = std::fs::read_to_string(d.join("main.go")).unwrap();
        assert_eq!(GoUnits.project_units(&main), ["unit1"]);
        assert!(
            main.contains(
                "check(RegisterForm1(app)) // unit1.go\n\tunit1_handlers := &Form1Handlers{}"
            ) && main.contains("_ = must(CreateForm1(app, unit1_handlers))"),
            "{main}"
        );
        let rfm2 = d.join("unit2.rfm");
        std::fs::write(&rfm2, "object Form2: Form\nend\n").unwrap();
        GoUnits.ensure_project_files(&d, &rfm2, "Form2").unwrap();
        let main = std::fs::read_to_string(d.join("main.go")).unwrap();
        assert_eq!(GoUnits.project_units(&main), ["unit1", "unit2"]);
        assert!(d.join("unit2.go").exists() && d.join("unit2_form.go").exists());
        let rest = GoUnits.remove_project_unit(&main, "unit2").unwrap();
        assert_eq!(GoUnits.project_units(&rest), ["unit1"]);
        assert!(!rest.contains("unit2") && !rest.contains("Form2"), "{rest}");
        // A moved CCL: go.mod follows.
        let moved = with_replace(&gomod, Path::new("/elsewhere/bindings/go/ccl"));
        assert!(
            moved.contains("replace ccl => \"/elsewhere/bindings/go/ccl\"")
                && moved.matches("replace ccl").count() == 1,
            "{moved}"
        );
        let _ = std::fs::remove_dir_all(d.parent().unwrap());
    }

    #[test]
    fn cgo_gets_the_runtime_library() {
        crate::register();
        let rt = Runtime {
            root: PathBuf::from("/rt/linux-x86_64"),
            packages: Vec::new(),
            skia: false,
            tui: false,
        };
        let cc = CCompiler {
            cc: "zig cc".into(),
            path: Some(PathBuf::from("/mingw/bin")),
            zig: false,
        };
        let env = cgo_env_for(false, &rt, &cc, &[("PATH".into(), "/usr/bin".into())]);
        let get = |k: &str| {
            env.iter()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.as_str())
                .unwrap_or("")
        };
        assert_eq!(get("CGO_ENABLED"), "1");
        assert!(
            get("CGO_CFLAGS").starts_with("-I")
                && get("CGO_CFLAGS").contains("bindings/capi/include"),
            "{env:?}"
        );
        assert_eq!(get("CGO_LDFLAGS").matches("libccl.").count(), 1, "{env:?}");
        assert_eq!(get("CC"), "zig cc");
        assert!(get("PATH").starts_with("/mingw/bin"), "{env:?}");
        assert_eq!(
            link_libs("-ldl -lgcc_s kernel32.lib msvcrt.lib ws2_32.lib /defaultlib:msvcrt"),
            ["-ldl", "-lgcc_s", "-lkernel32", "-lws2_32"]
        );
        assert!(install_hint().contains("C compiler"));
    }

    /// The environment of a Windows build, on a simulated Windows runtime folder (a MinGW gcc found off the PATH).
    #[test]
    fn a_windows_build_links_the_dll_once_and_copies_it() {
        crate::register();
        let d = std::env::temp_dir().join(format!("rs-gowin-env-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let rt = Runtime {
            root: d.join("ccl-runtime").join("windows-x86_64"),
            packages: Vec::new(),
            skia: false,
            tui: false,
        };
        std::fs::create_dir_all(rt.dll_dir()).unwrap();
        std::fs::write(rt.dll_file(), b"MZ dll").unwrap();
        std::fs::write(rt.lib_dir().join("ccl.lib"), b"!<arch>\n").unwrap();
        std::fs::write(
            rt.lib_dir().join("native-libs.txt"),
            "kernel32.lib gdi32.lib /defaultlib:msvcrt\n",
        )
        .unwrap();
        let cc = CCompiler {
            cc: "/Apps/nim/dist/mingw64/bin/gcc.exe".into(),
            path: Some(PathBuf::from("/Apps/nim/dist/mingw64/bin")),
            zig: false,
        };
        let env = cgo_env_for(
            true,
            &rt,
            &cc,
            &[
                ("PATH".into(), "/Windows".into()),
                ("CGO_LDFLAGS".into(), "-s".into()),
            ],
        );
        let get = |k: &str| {
            env.iter()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        let ld = get("CGO_LDFLAGS");
        assert_eq!(
            ld,
            format!("-L{} -s", slashes(&rt.dll_dir())),
            "the DLL folder once, the user's flags kept"
        );
        assert!(
            !ld.contains("-lccl")
                && !ld.contains("libccl")
                && !ld.contains("ccl.dll")
                && !ld.contains("kernel32")
                && !ld.contains("defaultlib")
                && !ld.contains(".lib"),
            "the library is named by the binding's #cgo line, once: {ld}"
        );
        assert_eq!(
            (get("CGO_ENABLED").as_str(), get("CC").as_str()),
            ("1", "/Apps/nim/dist/mingw64/bin/gcc.exe")
        );
        assert!(
            get("PATH").starts_with("/Apps/nim/dist/mingw64/bin"),
            "{}",
            get("PATH")
        );
        // the folder holds the DLL and nothing a linker could prefer to it
        let names: Vec<_> = std::fs::read_dir(rt.dll_dir())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, ["ccl.dll"]);
        // the DLL is copied beside the program, and again when it changes
        let out = d.join("bin");
        std::fs::create_dir_all(&out).unwrap();
        copy_dll(&rt.dll_file(), &out.join("ccl.dll")).unwrap();
        assert_eq!(std::fs::read(out.join("ccl.dll")).unwrap(), b"MZ dll");
        std::fs::write(rt.dll_file(), b"MZ dll, newer and longer").unwrap();
        copy_dll(&rt.dll_file(), &out.join("ccl.dll")).unwrap();
        assert_eq!(
            std::fs::read(out.join("ccl.dll")).unwrap(),
            b"MZ dll, newer and longer"
        );
        assert!(copy_dll(&d.join("missing.dll"), &out.join("x.dll")).is_err());
        // elsewhere: the static library and rustc's libraries, still the library once
        let lin = cgo_env_for(
            false,
            &rt,
            &CCompiler {
                cc: String::new(),
                path: None,
                zig: false,
            },
            &[],
        );
        let lin = lin
            .iter()
            .find(|(n, _)| n == "CGO_LDFLAGS")
            .unwrap()
            .1
            .clone();
        assert_eq!(
            lin.matches(crate::lang::capi::lib_name()).count(),
            1,
            "{lin}"
        );
        assert!(!lin.contains("defaultlib"), "{lin}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The binding names the library for Windows only, and once.
    #[test]
    fn the_binding_names_the_windows_library_once() {
        crate::register();
        let go = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bindings/go/ccl");
        let src = std::fs::read_to_string(go.join("ccl.go")).unwrap();
        let cgo_ld: Vec<&str> = src
            .lines()
            .filter(|l| l.trim_start().starts_with("#cgo") && l.contains("LDFLAGS"))
            .collect();
        assert_eq!(cgo_ld, ["#cgo windows LDFLAGS: -lccl"], "{cgo_ld:?}");
        assert!(
            !std::fs::read_to_string(go.join("classes.go"))
                .unwrap()
                .contains("LDFLAGS")
        );
    }

    #[test]
    fn a_configured_cl_is_refused() {
        crate::register();
        let e = find_c_compiler("C:/VS/bin/cl.exe", &[]).unwrap_err();
        assert!(e.contains("cl.exe") && e.contains("cannot use"), "{e}");
    }

    /// Cross-builds a generated form project for Windows with the environment [`cgo_env_for`] makes:
    /// `RS_GOWIN_RUNTIME` is a runtime folder with `lib/dll/ccl.dll`, `RS_GOWIN_CC` a MinGW gcc
    /// (or a `zig cc` wrapper), `RS_GOWIN_OUT` where the project and `app.exe` go (run it under Wine).
    #[test]
    #[ignore = "external: go, a MinGW cross compiler and a cross-built ccl.dll (set RS_GOWIN_RUNTIME, RS_GOWIN_CC, RS_GOWIN_OUT)"]
    fn a_form_project_cross_builds_for_windows() {
        crate::register();
        let (rt, cc, out) = (
            std::env::var("RS_GOWIN_RUNTIME").expect("RS_GOWIN_RUNTIME is not set"),
            std::env::var("RS_GOWIN_CC").expect("RS_GOWIN_CC is not set"),
            std::env::var("RS_GOWIN_OUT").expect("RS_GOWIN_OUT is not set"),
        );
        let out = PathBuf::from(out);
        let _ = std::fs::remove_dir_all(&out);
        let dir = out.join("project1");
        std::fs::create_dir_all(&dir).unwrap();
        create_application(&dir).unwrap();
        let runtime = Runtime {
            root: PathBuf::from(rt),
            packages: Vec::new(),
            skia: false,
            tui: false,
        };
        let c = CCompiler {
            cc: cc.clone(),
            path: None,
            zig: false,
        };
        let env = cgo_env_for(true, &runtime, &c, &[]);
        let mut cmd = std::process::Command::new("go");
        cmd.args(["build", "-o", "bin/app.exe", "."])
            .current_dir(&dir)
            .env("GOOS", "windows")
            .env("GOARCH", "amd64")
            .env("GOFLAGS", "-mod=mod");
        for (k, v) in &env {
            cmd.env(k, v);
        }
        let o = cmd.output().unwrap();
        assert!(
            o.status.success(),
            "{}\n{env:?}",
            String::from_utf8_lossy(&o.stderr)
        );
        copy_dll(
            &runtime.dll_file(),
            &dir.join("bin").join(super::super::capi::DLL_NAME),
        )
        .unwrap();
        assert!(
            dir.join("bin").join("app.exe").is_file() && dir.join("bin").join("ccl.dll").is_file()
        );
    }
}
