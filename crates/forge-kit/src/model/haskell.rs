//! Haskell's reader for the UML views (over the editor's tree-sitter grammar).
//!
//! `data` (a single constructor with its fields, or several constructors as
//! variants; GADT syntax too), `newtype`, `class` (a typeclass: its method
//! signatures, defaults, superclasses), `instance` (a realization of the class
//! by the type), `type` synonyms, type and data families.  The module's export
//! list decides the visibility (a type exported without its constructors keeps
//! its fields private).  Types are written in the model's Rust-like notation
//! (`Maybe a` is `Option<a>`, `[a]` is `Vec<a>`, `a -> b` is `fn(a) -> b`).

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use super::symbols::*;
use super::tree::*;
use super::*;

/// What a module's export list names.
#[derive(Default)]
struct Exports {
    /// Types and classes with how much of them: `None` abstract, `Some(None)` all (`(..)`).
    types: HashMap<String, Option<Option<Vec<String>>>>,
    values: HashSet<String>,
}

fn exports_of(cx: &Cx, root: Node) -> Option<Exports> {
    let header = named(root).into_iter().find(|n| n.kind() == "header")?;
    let list = header.child_by_field_name("exports")?;
    let mut e = Exports::default();
    for x in by_field(list, "export") {
        if let Some(t) = x.child_by_field_name("type") {
            let name = simple_name(cx.text(t));
            let kids = x.child_by_field_name("children");
            let detail = match kids {
                None => None,
                Some(k) if has_kind_deep(k, "all_names") => Some(None),
                Some(k) => Some(Some(
                    named(k)
                        .iter()
                        .map(|n| cx.text(*n).trim_matches(['(', ')']).to_string())
                        .collect(),
                )),
            };
            e.types.insert(name, detail);
        } else if let Some(v) = x.child_by_field_name("variable") {
            e.values
                .insert(cx.text(v).trim_matches(['(', ')']).to_string());
        }
    }
    Some(e)
}

fn has_kind_deep(n: Node, kind: &str) -> bool {
    n.kind() == kind || named(n).into_iter().any(|c| has_kind_deep(c, kind))
}

impl Exports {
    fn type_vis(&self, name: &str) -> Visibility {
        if self.types.contains_key(name) {
            Visibility::Public
        } else {
            Visibility::Private
        }
    }
    /// Whether the members (constructors, fields, methods) `member` of type `ty` are exported.
    fn member_vis(&self, ty: &str, member: &str) -> Visibility {
        match self.types.get(ty) {
            Some(Some(None)) => Visibility::Public,
            Some(Some(Some(list))) if list.iter().any(|m| m == member) => Visibility::Public,
            _ if self.values.contains(member) => Visibility::Public,
            _ => Visibility::Private,
        }
    }
}

pub fn run(cx: &Cx, root: Node, out: &mut Out) {
    if let Some(imports) = root.child_by_field_name("imports") {
        for i in named(imports).into_iter().filter(|i| i.kind() == "import") {
            if let Some(m) = i.child_by_field_name("module") {
                let parts: Vec<String> = cx.text(m).split('.').map(str::to_string).collect();
                out.import_rooted(cx, parts, cx.span(i));
            }
        }
    }
    let Some(decls) = root.child_by_field_name("declarations") else {
        return;
    };
    let exports = exports_of(cx, root);
    let type_vis = |name: &str| {
        exports
            .as_ref()
            .map_or(Visibility::Public, |e| e.type_vis(name))
    };
    let member_vis = |ty: &str, m: &str| {
        exports
            .as_ref()
            .map_or(Visibility::Public, |e| e.member_vis(ty, m))
    };
    let mut standalone: Vec<(String, String)> = Vec::new();
    let mut first_sigs: HashSet<String> = HashSet::new();
    for d in named(decls) {
        match d.kind() {
            "data_type" | "newtype" => data(cx, d, out, &type_vis, &member_vis),
            "data_family" => {
                let Some(n) = d.child_by_field_name("name") else {
                    continue;
                };
                let mut c = Class::new(cx, cx.text(n), TypeKind::Struct, "data family", n, d);
                c.decl.vis = type_vis(cx.text(n));
                c.decl.generics = generics(cx, d);
                out.class(c);
            }
            "type_family" => {
                let Some(n) = d.child_by_field_name("name") else {
                    continue;
                };
                let mut c = Class::new(cx, cx.text(n), TypeKind::Alias, "type family", n, d);
                c.decl.vis = type_vis(cx.text(n));
                c.decl.generics = generics(cx, d);
                out.class(c);
            }
            "type_synonym" => {
                let Some(n) = d.child_by_field_name("name") else {
                    continue;
                };
                let mut c = Class::new(cx, cx.text(n), TypeKind::Alias, "type", n, d);
                c.decl.vis = type_vis(cx.text(n));
                c.decl.generics = generics(cx, d);
                c.decl.alias_of = d.child_by_field_name("type").map(|t| hs_type(cx.text(t)));
                c.decl.uses = c
                    .decl
                    .alias_of
                    .as_deref()
                    .map(alias_uses)
                    .unwrap_or_default();
                out.class(c);
            }
            "class" => class(cx, d, out, &type_vis, &member_vis),
            "instance" => instance(cx, d, out),
            "deriving_instance" => {
                if let (Some(c), Some(p)) = (
                    d.child_by_field_name("name"),
                    d.child_by_field_name("patterns"),
                ) {
                    for h in heads(cx, p) {
                        standalone.push((h, simple_name(cx.text(c))));
                    }
                }
            }
            "signature" => {
                // A top-level function: its name and type.
                for n in by_field(d, "name") {
                    let name = cx.text(n).trim_matches(['(', ')']).to_string();
                    if first_sigs.insert(name.clone()) {
                        let vis = exports.as_ref().map_or(Visibility::Public, |e| {
                            if e.values.contains(&name) {
                                Visibility::Public
                            } else {
                                Visibility::Private
                            }
                        });
                        let mut m = method(cx, &name, vis, true, d, n);
                        m.receiver = None;
                        m.has_body = false;
                        if let Some(t) = d.child_by_field_name("type") {
                            let (params, ret) = hs_sig(cx.text(t));
                            m.params = params
                                .into_iter()
                                .enumerate()
                                .map(|(i, p)| Param {
                                    name: format!("a{i}"),
                                    ty: p,
                                })
                                .collect();
                            m.ret = Some(ret).filter(|r| !r.is_empty());
                        }
                        out.function(cx, m);
                    }
                }
            }
            _ => {}
        }
    }
    for (ty, class) in standalone {
        if let Some(t) = out.fm.types.iter_mut().find(|t| t.name == ty)
            && !t.derives.contains(&class)
        {
            t.derives.push(class);
        }
    }
}

fn generics(cx: &Cx, d: Node) -> Vec<String> {
    named(d)
        .iter()
        .filter(|p| p.kind() == "type_params")
        .flat_map(|p| named(*p))
        .map(|v| {
            let t = cx.text(v);
            let t = t
                .strip_prefix('(')
                .and_then(|x| x.strip_suffix(')'))
                .unwrap_or(t);
            squash_ws(t)
        })
        .collect()
}

/// One constructor: its name, whether its fields are positional, the fields.
struct Con {
    name: String,
    tuple: bool,
    fields: Vec<(String, String)>,
    span: Span,
}

fn record_fields(cx: &Cx, rec: Node) -> Vec<(String, String)> {
    let list = rec.child_by_field_name("fields").unwrap_or(rec);
    by_field(list, "field")
        .into_iter()
        .flat_map(|f| {
            let ty = f
                .child_by_field_name("type")
                .map(|t| hs_type(cx.text(t)))
                .unwrap_or_default();
            // `a, b :: Int` names several fields.
            let names = by_field(f, "name");
            let mut v: Vec<(String, String)> = Vec::new();
            for n in names {
                v.push((cx.text(n).to_string(), ty.clone()));
            }
            v
        })
        .collect()
}

fn constructor(cx: &Cx, con: Node) -> Option<Con> {
    let span = cx.span(con);
    match con.kind() {
        "gadt_constructor" => {
            let name = con
                .child_by_field_name("name")
                .map(|n| cx.text(n).to_string())?;
            let t = con.child_by_field_name("type")?;
            if t.kind() == "record" {
                return Some(Con {
                    name,
                    tuple: false,
                    fields: record_fields(cx, t),
                    span,
                });
            }
            let ty = t.child_by_field_name("type").unwrap_or(t);
            let (params, _) = hs_sig(cx.text(ty));
            let fields = params
                .into_iter()
                .enumerate()
                .map(|(i, p)| (i.to_string(), p))
                .collect();
            Some(Con {
                name,
                tuple: true,
                fields,
                span,
            })
        }
        "newtype_constructor" => {
            let name = con
                .child_by_field_name("name")
                .map(|n| cx.text(n).to_string())?;
            let f = con.child_by_field_name("field")?;
            if f.kind() == "record" {
                Some(Con {
                    name,
                    tuple: false,
                    fields: record_fields(cx, f),
                    span,
                })
            } else {
                Some(Con {
                    name,
                    tuple: true,
                    fields: vec![("0".into(), hs_type(cx.text(f)))],
                    span,
                })
            }
        }
        "record" => {
            let name = con
                .child_by_field_name("name")
                .map(|n| cx.text(n).to_string())?;
            Some(Con {
                name,
                tuple: false,
                fields: record_fields(cx, con),
                span,
            })
        }
        "infix" => {
            let name = con
                .child_by_field_name("operator")
                .map(|n| cx.text(n).to_string())
                .unwrap_or_default();
            let fields = ["left_operand", "right_operand"]
                .iter()
                .filter_map(|f| con.child_by_field_name(f))
                .enumerate()
                .map(|(i, n)| (i.to_string(), hs_type(cx.text(n))))
                .collect();
            Some(Con {
                name,
                tuple: true,
                fields,
                span,
            })
        }
        _ => {
            // `prefix`: a name and positional fields (existential `forall`/context wrappers too).
            let name = con
                .child_by_field_name("name")
                .map(|n| cx.text(n).to_string())
                .or_else(|| {
                    named(con)
                        .into_iter()
                        .find(|n| n.kind() == "constructor")
                        .map(|n| cx.text(n).to_string())
                })?;
            let fields = by_field(con, "field")
                .into_iter()
                .enumerate()
                .map(|(i, f)| (i.to_string(), hs_type(cx.text(f))))
                .collect();
            // An operator constructor `(:>)` is written without its parentheses.
            let name = name.trim_matches(['(', ')']).to_string();
            Some(Con {
                name,
                tuple: true,
                fields,
                span,
            })
        }
    }
}

fn data(
    cx: &Cx,
    d: Node,
    out: &mut Out,
    type_vis: &dyn Fn(&str) -> Visibility,
    member_vis: &dyn Fn(&str, &str) -> Visibility,
) {
    let Some(name_node) = d.child_by_field_name("name") else {
        return;
    };
    let name = cx.text(name_node);
    let is_newtype = d.kind() == "newtype";
    let mut cons: Vec<Con> = Vec::new();
    if let Some(cs) = d.child_by_field_name("constructors") {
        for x in named(cs) {
            let node = if x.kind() == "data_constructor" {
                x.child_by_field_name("constructor")
            } else {
                Some(x)
            };
            if let Some(con) = node.and_then(|n| constructor(cx, n)) {
                cons.push(con);
            }
        }
    }
    if let Some(nc) = d.child_by_field_name("constructor")
        && let Some(con) = constructor(cx, nc)
    {
        cons.push(con);
    }
    let label = if is_newtype { "newtype" } else { "data" };
    let mut c;
    let gadt = d
        .child_by_field_name("constructors")
        .is_some_and(|cs| named(cs).iter().any(|x| x.kind() == "gadt_constructor"));
    if cons.len() <= 1 && !gadt {
        c = Class::new(cx, name, TypeKind::Struct, label, name_node, d);
        if let Some(con) = cons.first() {
            c.decl.tuple = con.tuple;
            for (f, ty) in &con.fields {
                let vis = if con.tuple {
                    member_vis(name, &con.name)
                } else {
                    member_vis(name, f)
                };
                c.decl.fields.push(Field {
                    name: f.clone(),
                    ty: ty.clone(),
                    vis,
                    span: con.span,
                    doc: String::new(),
                });
            }
        }
    } else {
        c = Class::new(cx, name, TypeKind::Enum, label, name_node, d);
        for con in &cons {
            c.decl.variants.push(Variant {
                name: con.name.clone(),
                fields: con
                    .fields
                    .iter()
                    .map(|(f, ty)| Field {
                        name: f.clone(),
                        ty: ty.clone(),
                        vis: Visibility::Public,
                        span: con.span,
                        doc: String::new(),
                    })
                    .collect(),
                tuple: con.tuple,
                discriminant: None,
                span: con.span,
                doc: String::new(),
            });
        }
    }
    c.decl.vis = type_vis(name);
    c.decl.generics = generics(cx, d);
    for dv in by_field(d, "deriving") {
        let mut names = Vec::new();
        collect_names(cx, dv, &mut names);
        for n in names {
            if !c.decl.derives.contains(&n) {
                c.decl.derives.push(n);
            }
        }
    }
    out.class(c);
}

fn collect_names(cx: &Cx, n: Node, out: &mut Vec<String>) {
    for k in named(n) {
        match k.kind() {
            "name" => out.push(simple_name(cx.text(k))),
            "deriving_strategy" => {}
            _ => collect_names(cx, k, out),
        }
    }
}

/// The class names of a context (`(Eq a, Show a) =>`, `Monad m =>`).
fn constraints(cx: &Cx, n: Node, out: &mut Vec<String>) {
    match n.kind() {
        "context" => {
            if let Some(c) = n.child_by_field_name("context") {
                constraints(cx, c, out)
            }
        }
        "tuple" | "parens" => {
            for k in named(n) {
                constraints(cx, k, out)
            }
        }
        "apply" => {
            if let Some(h) = head_name(cx, n) {
                out.push(h)
            }
        }
        "name" => out.push(simple_name(cx.text(n))),
        _ => {}
    }
}

/// The type constructor an application or name starts with.
fn head_name(cx: &Cx, n: Node) -> Option<String> {
    match n.kind() {
        "name" => Some(simple_name(cx.text(n))),
        "apply" => head_name(cx, n.child_by_field_name("constructor")?),
        "parens" => head_name(
            cx,
            n.child_by_field_name("type")
                .or_else(|| named(n).first().copied())?,
        ),
        _ => None,
    }
}

/// The type constructors of an instance head's patterns.
fn heads(cx: &Cx, patterns: Node) -> Vec<String> {
    named(patterns)
        .into_iter()
        .filter_map(|p| head_name(cx, p))
        .collect()
}

fn class(
    cx: &Cx,
    d: Node,
    out: &mut Out,
    type_vis: &dyn Fn(&str) -> Visibility,
    member_vis: &dyn Fn(&str, &str) -> Visibility,
) {
    let Some(name_node) = d.child_by_field_name("name") else {
        return;
    };
    let name = cx.text(name_node);
    let mut c = Class::new(cx, name, TypeKind::Trait, "typeclass", name_node, d);
    c.decl.is_abstract = true;
    c.decl.vis = type_vis(name);
    c.decl.generics = generics(cx, d);
    if let Some(ctx) = d.child_by_field_name("context") {
        let mut supers = Vec::new();
        constraints(cx, ctx, &mut supers);
        for s in supers {
            c.extends(&s);
        }
    }
    if let Some(cd) = d.child_by_field_name("declarations") {
        let mut defaults: HashSet<String> = HashSet::new();
        for f in by_field(cd, "declaration") {
            if matches!(f.kind(), "function" | "bind")
                && let Some(n) = f.child_by_field_name("name")
            {
                defaults.insert(cx.text(n).trim_matches(['(', ')']).to_string());
            }
        }
        for s in by_field(cd, "declaration")
            .into_iter()
            .filter(|s| s.kind() == "signature")
        {
            for n in by_field(s, "name") {
                let mname = cx.text(n).trim_matches(['(', ')']).to_string();
                let has_default = defaults.contains(&mname);
                let mut m = method(cx, &mname, member_vis(name, &mname), false, s, n);
                m.is_abstract = !has_default;
                m.has_body = has_default;
                m.signature = squash_ws(cx.text(s));
                if let Some(t) = s.child_by_field_name("type") {
                    let (params, ret) = hs_sig(cx.text(t));
                    m.params = params
                        .into_iter()
                        .enumerate()
                        .map(|(i, p)| Param {
                            name: format!("a{i}"),
                            ty: p,
                        })
                        .collect();
                    m.ret = Some(ret).filter(|r| !r.is_empty());
                }
                c.method(m);
            }
        }
    }
    out.class(c);
}

fn instance(cx: &Cx, d: Node, out: &mut Out) {
    let Some(class_name) = d.child_by_field_name("name") else {
        return;
    };
    let Some(patterns) = d.child_by_field_name("patterns") else {
        return;
    };
    let mut methods = Vec::new();
    if let Some(idecl) = d.child_by_field_name("declarations") {
        for f in by_field(idecl, "declaration")
            .into_iter()
            .filter(|f| f.kind() == "function" || f.kind() == "bind")
        {
            if let Some(n) = f.child_by_field_name("name") {
                let nm = cx.text(n).trim_matches(['(', ')']).to_string();
                if !methods.iter().any(|m: &Method| m.name == nm) {
                    methods.push(method(cx, &nm, Visibility::Public, false, f, n));
                }
            }
        }
    }
    let mut first = true;
    for h in heads(cx, patterns) {
        let ms = if first {
            std::mem::take(&mut methods)
        } else {
            Vec::new()
        };
        first = false;
        out.implements(cx, &h, cx.text(class_name), ms, cx.span(d));
    }
}

// ---- types in the model's notation ----------------------------------------------------------------

/// `t` without a leading `forall ... .` and a context `... =>`.
fn strip_quantifier(t: &str) -> &str {
    let mut t = t.trim();
    if let Some(r) = t.strip_prefix("forall")
        && r.starts_with(char::is_whitespace)
        && let Some(i) = r.find('.')
    {
        t = r[i + 1..].trim();
    }
    if let Some(i) = find_str_top(t, "=>") {
        t = t[i + 2..].trim();
    }
    t
}

/// The index of the first `needle` outside brackets.
fn find_str_top(t: &str, needle: &str) -> Option<usize> {
    let mut depth = 0i32;
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ if depth == 0 && b[i..].starts_with(needle.as_bytes()) => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

fn split_arrows(t: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = t;
    while let Some(i) = find_str_top(rest, "->") {
        out.push(rest[..i].trim());
        rest = &rest[i + 2..];
    }
    out.push(rest.trim());
    out
}

/// A signature's parameter types and result.
pub fn hs_sig(t: &str) -> (Vec<String>, String) {
    let t = squash_ws(t);
    let t = strip_quantifier(&t);
    let mut parts: Vec<String> = split_arrows(t).into_iter().map(hs_type).collect();
    let ret = parts.pop().unwrap_or_default();
    (parts, ret)
}

/// A Haskell type in the model's notation.
pub fn hs_type(t: &str) -> String {
    let t = squash_ws(t);
    let t = strip_quantifier(&t);
    let arrows = split_arrows(t);
    if arrows.len() > 1 {
        let (last, params) = arrows.split_last().expect("non-empty");
        return format!(
            "fn({}) -> {}",
            params
                .iter()
                .map(|p| hs_type(p))
                .collect::<Vec<_>>()
                .join(", "),
            hs_type(last)
        );
    }
    let mut t = t.trim();
    for p in ["{-# UNPACK #-}", "{-# NOUNPACK #-}"] {
        t = t.strip_prefix(p).unwrap_or(t).trim();
    }
    let t = t.trim_start_matches(['!', '~']).trim();
    if let Some(inner) = t.strip_prefix('(').and_then(|x| x.strip_suffix(')'))
        && balanced(inner)
    {
        if inner.trim().is_empty() {
            return "()".into();
        }
        let items = split_commas(inner);
        if items.len() > 1 {
            return format!(
                "({})",
                items
                    .iter()
                    .map(|i| hs_type(i))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        return hs_type(inner);
    }
    if let Some(inner) = t.strip_prefix('[').and_then(|x| x.strip_suffix(']'))
        && balanced(inner)
    {
        return if inner.trim().is_empty() {
            "Vec<()>".into()
        } else {
            format!("Vec<{}>", hs_type(inner))
        };
    }
    let mut parts: Vec<String> = Vec::new();
    let (mut depth, mut cur) = (0i32, String::new());
    for ch in t.chars() {
        match ch {
            '(' | '[' => {
                depth += 1;
                cur.push(ch);
            }
            ')' | ']' => {
                depth -= 1;
                cur.push(ch);
            }
            c if c.is_whitespace() && depth == 0 => {
                if !cur.is_empty() {
                    parts.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        parts.push(cur);
    }
    match parts.as_slice() {
        [] => String::new(),
        [one] => one
            .rsplit('.')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(one)
            .to_string(),
        [head, args @ ..] => {
            let h = match head.rsplit('.').next().unwrap_or(head) {
                "Maybe" => "Option".to_string(),
                "Map" | "HashMap" | "IntMap" => "HashMap".to_string(),
                "Set" | "Seq" | "Vector" | "HashSet" | "IntSet" | "NonEmpty" => "Vec".to_string(),
                "IORef" | "MVar" | "TVar" | "STRef" => "Rc".to_string(),
                x => x.to_string(),
            };
            format!(
                "{h}<{}>",
                args.iter()
                    .map(|a| hs_type(a))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    }
}

/// Whether the brackets of `s` close (it is the inside of one pair).
fn balanced(s: &str) -> bool {
    let mut depth = 0i32;
    for c in s.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
}

#[cfg(test)]
mod kit10_tests {
    use super::*;

    #[test]
    // Ticket: kit10.
    fn non_ascii_type_names_do_not_panic_the_haskell_reader() {
        let t = "\u{2200} a. a \u{2192} a -> b";
        assert_eq!(find_str_top(t, "->"), t.find("->"));
        let _ = strip_quantifier("Gr\u{F6}\u{DF}e a => a");
    }
}
