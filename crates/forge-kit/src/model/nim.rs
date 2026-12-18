//! Nim's reader for the UML views (over the editor's tree-sitter grammar).
//!
//! Types are the `type` sections' `object` / `ref object` / `ptr object` (with
//! `of` inheritance and variant `case` fields), `tuple`, `enum` (with values),
//! `concept` (an interface) and aliases (`distinct`, `seq[T]`, `proc(...)`).
//! Routines (`proc`, `func`, `method`, `iterator`, `converter`) whose first
//! parameter is a type are its methods, wherever they are declared; the `*`
//! export mark is the visibility.  Field and signature types are written in the
//! model's Rust-like notation (`ref T` is `&T`, `seq[T]` is `Vec<T>`,
//! `array[N, T]` is `[T; N]`, `Table[K, V]` is `HashMap<K, V>`).

use tree_sitter::Node;

use super::symbols::*;
use super::tree::*;
use super::*;

fn name_of<'a>(cx: &Cx, n: Option<Node<'a>>) -> Option<(String, Visibility, Node<'a>)> {
    let n = n?;
    let (id, vis) = if n.kind() == "exported_symbol" {
        (named(n).first().copied()?, Visibility::Public)
    } else {
        (n, Visibility::Private)
    };
    let name = cx
        .text(id)
        .trim_end_matches('*')
        .trim_matches('`')
        .to_string();
    Some((name, vis, id))
}

pub fn run(cx: &Cx, root: Node, out: &mut Out) {
    for c in named(root) {
        match c.kind() {
            "type_section" => {
                for t in named(c)
                    .into_iter()
                    .filter(|t| t.kind() == "type_declaration")
                {
                    type_decl(cx, t, out);
                }
            }
            "import_statement"
            | "from_statement"
            | "import_from_statement"
            | "include_statement" => imports(cx, c, out),
            "proc_declaration"
            | "func_declaration"
            | "method_declaration"
            | "iterator_declaration"
            | "converter_declaration"
            | "template_declaration"
            | "macro_declaration" => routine(cx, c, out),
            _ => {}
        }
    }
}

/// `import a, b/c, std/[x, y], ./d as e` / `from m import n` / `include f`.
fn imports(cx: &Cx, stmt: Node, out: &mut Out) {
    let text = squash_ws(cx.text(stmt));
    let (kw, rest) = text.split_once(' ').unwrap_or((&text, ""));
    let mut rest = rest.to_string();
    if kw == "from" || rest.contains(" import ") && kw != "import" {
        rest = rest.split(" import ").next().unwrap_or("").to_string();
    } else if let Some(i) = rest.find(" except ") {
        rest.truncate(i);
    }
    let mut specs: Vec<String> = Vec::new();
    for part in split_commas(&rest) {
        // `std/[a, b]` expands to its members.
        if let (Some(o), true) = (part.find("/["), part.ends_with(']')) {
            let base = &part[..o];
            for m in split_commas(&part[o + 2..part.len() - 1]) {
                specs.push(format!("{base}/{m}"));
            }
        } else {
            specs.push(part);
        }
    }
    for s in specs {
        let s = s
            .split(" as ")
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches('"');
        if s.is_empty() || s.starts_with("std/") || s.starts_with("pkg/") {
            continue;
        }
        let span = cx.span(stmt);
        if s.starts_with('.') || s.contains('/') {
            if let Some(segs) = cx.relative_module(s) {
                out.import(cx, segs, span);
            }
        } else if s.chars().all(|ch| ch.is_alphanumeric() || ch == '_') {
            out.import_rooted(cx, vec![s.to_string()], span);
        }
    }
}

fn routine(cx: &Cx, c: Node, out: &mut Out) {
    let Some((name, vis, id)) = name_of(cx, c.child_by_field_name("name")) else {
        return;
    };
    let mut m = method(cx, &name, vis, true, c, id);
    m.ret = c
        .child_by_field_name("return_type")
        .map(|r| nim_type(cx.text(r)))
        .filter(|r| r != "void");
    m.generics = c
        .child_by_field_name("generic_parameters")
        .map(|g| squash_ws(cx.text(g)))
        .unwrap_or_default();
    let mut owner: Option<String> = None;
    if let Some(ps) = c.child_by_field_name("parameters") {
        for (i, p) in named(ps).into_iter().enumerate() {
            let ty = p
                .child_by_field_name("type")
                .map(|t| squash_ws(cx.text(t)))
                .unwrap_or_default();
            for pn in named(p)
                .into_iter()
                .filter(|x| x.kind() == "symbol_declaration_list")
                .flat_map(named)
            {
                let nm = name_of(cx, pn.child_by_field_name("name"))
                    .map(|x| x.0)
                    .unwrap_or_default();
                if i == 0 && owner.is_none() && ty.starts_with("typedesc[") {
                    // `proc make(_: typedesc[T])`: a static routine of T.
                    owner = Some(simple_name(&nim_type(&ty)));
                } else if i == 0 && owner.is_none() {
                    owner = Some(simple_name(&nim_type(&ty)));
                    m.receiver = Some(nm);
                } else {
                    m.params.push(Param {
                        name: nm,
                        ty: nim_type(&ty),
                    });
                }
            }
        }
    }
    let routine_has_owner = matches!(
        c.kind(),
        "proc_declaration"
            | "func_declaration"
            | "method_declaration"
            | "iterator_declaration"
            | "converter_declaration"
    );
    match owner.filter(|o| routine_has_owner && o.chars().next().is_some_and(char::is_uppercase)) {
        Some(o) => out.methods_of(cx, &o, vec![m], cx.span(c)),
        None => {
            m.receiver = None;
            // A routine without an owner keeps its first parameter as a parameter.
            out.function(cx, m);
        }
    }
}

fn type_decl(cx: &Cx, t: Node, out: &mut Out) {
    let kids = named(t);
    let Some(sym) = kids
        .iter()
        .find(|n| n.kind() == "type_symbol_declaration")
        .copied()
    else {
        return;
    };
    let Some((name, vis, id)) = name_of(cx, sym.child_by_field_name("name")) else {
        return;
    };
    let generics: Vec<String> = named(sym)
        .into_iter()
        .find(|n| n.kind() == "generic_parameter_list")
        .map(|g| {
            let txt = squash_ws(cx.text(g));
            let txt = txt
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .to_string();
            split_commas(&txt)
        })
        .unwrap_or_default();
    let mut body = kids
        .iter()
        .find(|n| n.kind() != "type_symbol_declaration")
        .copied();
    let (mut ref_kind, mut distinct) = ("object", false);
    while let Some(b) = body {
        match b.kind() {
            "ref_type" => ref_kind = "ref object",
            "ptr_type" => ref_kind = "ptr object",
            "distinct_type" => distinct = true,
            _ => break,
        }
        body = named(b).first().copied();
    }
    let Some(b) = body else { return };
    let mk = |kind, label: &str| {
        let mut c = Class::new(cx, &name, kind, label, id, t);
        c.decl.vis = vis.clone();
        c.decl.generics = generics.clone();
        c
    };
    let b = if b.kind() == "type_expression"
        && named(b).len() == 1
        && matches!(
            named(b)[0].kind(),
            "object_declaration" | "tuple_type" | "enum_declaration"
        ) {
        named(b)[0]
    } else {
        b
    };
    match b.kind() {
        "object_declaration" => {
            let mut c = mk(TypeKind::Struct, ref_kind);
            if let Some(i) = b.child_by_field_name("inherits") {
                let base = simple_name(&nim_type(cx.text(i)));
                if !base.is_empty() && base != "RootObj" {
                    c.extends(&base);
                }
            }
            for fl in named(b)
                .into_iter()
                .filter(|x| x.kind() == "field_declaration_list")
            {
                fields(cx, fl, &mut c, "");
            }
            out.class(c);
        }
        "tuple_type" => {
            let mut c = mk(TypeKind::Struct, "tuple");
            for fl in named(b)
                .into_iter()
                .filter(|y| y.kind() == "field_declaration_list")
            {
                fields(cx, fl, &mut c, "");
            }
            out.class(c);
        }
        "enum_declaration" => {
            let mut c = mk(TypeKind::Enum, "enum");
            for e in named(b)
                .into_iter()
                .filter(|e| e.kind() == "enum_field_declaration")
            {
                if let Some((vn, _, _)) = name_of(
                    cx,
                    e.child_by_field_name("name")
                        .or_else(|| named(e).first().copied()),
                ) {
                    c.decl.variants.push(Variant {
                        name: vn,
                        discriminant: e
                            .child_by_field_name("value")
                            .map(|v| cx.text(v).to_string()),
                        span: cx.span(e),
                        ..Default::default()
                    });
                }
            }
            out.class(c);
        }
        "concept_declaration" => {
            let mut c = mk(TypeKind::Trait, "concept");
            c.decl.is_abstract = true;
            out.class(c);
        }
        _ => {
            let label = if distinct { "distinct" } else { "type" };
            let mut c = mk(TypeKind::Alias, label);
            let target = nim_type(cx.text(b));
            c.decl.uses = alias_uses(&target);
            c.decl.alias_of = Some(target);
            out.class(c);
        }
    }
}

fn fields(cx: &Cx, list: Node, c: &mut Class, when: &str) {
    for f in named(list) {
        match f.kind() {
            "field_declaration" => push_fields(cx, f, c, when),
            "variant_declaration" => {
                for part in named(f) {
                    match part.kind() {
                        "variant_discriminator_declaration" => push_fields(cx, part, c, when),
                        "of_branch" | "elif_branch" | "else_branch" => {
                            let cond = match part.kind() {
                                "of_branch" => part
                                    .child_by_field_name("values")
                                    .map(|v| squash_ws(cx.text(v)))
                                    .unwrap_or_default(),
                                _ => "else".to_string(),
                            };
                            if let Some(fl) = part.child_by_field_name("consequence") {
                                fields(cx, fl, c, &cond);
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

fn push_fields(cx: &Cx, f: Node, c: &mut Class, when: &str) {
    let ty = f
        .child_by_field_name("type")
        .map(|t| nim_type(cx.text(t)))
        .unwrap_or_default();
    for sl in named(f)
        .into_iter()
        .filter(|x| x.kind() == "symbol_declaration_list")
    {
        for sd in named(sl) {
            if let Some((n, vis, _)) = name_of(cx, sd.child_by_field_name("name"))
                && !n.is_empty()
                && !c.decl.fields.iter().any(|x| x.name == n)
            {
                c.decl.fields.push(Field {
                    name: n,
                    ty: ty.clone(),
                    vis,
                    span: cx.span(f),
                    doc: if when.is_empty() {
                        String::new()
                    } else {
                        format!("when {when}")
                    },
                });
            }
        }
    }
}

const SEQS: &[&str] = &[
    "seq",
    "openArray",
    "set",
    "HashSet",
    "OrderedSet",
    "Deque",
    "SinglyLinkedList",
    "DoublyLinkedList",
    "SinglyLinkedRing",
    "DoublyLinkedRing",
    "HeapQueue",
    "CritBitTree",
    "IntSet",
];
const TABLES: &[&str] = &[
    "Table",
    "OrderedTable",
    "TableRef",
    "OrderedTableRef",
    "CountTable",
    "CountTableRef",
    "StringTableRef",
];

/// A Nim type in the model's Rust-like notation.
pub fn nim_type(t: &str) -> String {
    let t = squash_ws(t);
    let mut t = t.trim();
    // Pragmas and defaults do not belong to the type.
    if let Some(i) = t.find(" {.") {
        t = &t[..i];
    }
    for (kw, wrap) in [
        ("ref ", true),
        ("ptr ", true),
        ("var ", true),
        ("sink ", false),
        ("lent ", true),
        ("static ", false),
        ("out ", true),
    ] {
        if let Some(r) = t.strip_prefix(kw) {
            let inner = nim_type(r);
            return if wrap { format!("&{inner}") } else { inner };
        }
    }
    if t == "ref" || t == "ptr" {
        return t.to_string();
    }
    if let Some(r) = t.strip_prefix("distinct ") {
        return nim_type(r);
    }
    if t.starts_with("proc") || t.starts_with("func") {
        let rest = t[4..].trim_start();
        if rest.starts_with('(') {
            let mut depth = 0;
            let mut close = rest.len();
            for (i, c) in rest.char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            close = i;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let pieces = split_commas(&rest[1..close.min(rest.len())].replace(';', ","));
            let typed = pieces.iter().any(|p| p.contains(':'));
            let mut params: Vec<String> = Vec::new();
            let mut pending = 0;
            for p in &pieces {
                match p.rsplit_once(':') {
                    // `a, b: int` names two parameters of one type.
                    Some((_, ty)) => {
                        params.extend(std::iter::repeat_n(
                            nim_type(ty.split('=').next().unwrap_or(ty)),
                            pending + 1,
                        ));
                        pending = 0;
                    }
                    None if typed => pending += 1,
                    None => params.push(nim_type(p)),
                }
            }
            let after = rest.get(close + 1..).unwrap_or("").trim();
            let ret = after
                .strip_prefix(':')
                .map(|r| r.split(" {.").next().unwrap_or(r).trim());
            return match ret {
                Some(r) if !r.is_empty() => format!("fn({}) -> {}", params.join(", "), nim_type(r)),
                _ => format!("fn({})", params.join(", ")),
            };
        }
        return "fn".into();
    }
    if let Some(r) = t.strip_prefix("tuple[").and_then(|r| r.strip_suffix(']')) {
        let items: Vec<String> = split_commas(r)
            .iter()
            .map(|p| nim_type(p.split_once(':').map_or(p.as_str(), |(_, ty)| ty)))
            .collect();
        return format!("({})", items.join(", "));
    }
    if let (Some(o), true) = (t.find('['), t.ends_with(']')) {
        let head = t[..o].rsplit('.').next().unwrap_or("").trim();
        let args: Vec<String> = split_commas(&t[o + 1..t.len() - 1])
            .iter()
            .map(|a| nim_type(a))
            .collect();
        if head == "array" && args.len() == 2 {
            return format!("[{}; {}]", args[1], args[0]);
        }
        if head == "array" && args.len() == 1 {
            return format!("Vec<{}>", args[0]);
        }
        if SEQS.contains(&head) {
            return format!("Vec<{}>", args.first().cloned().unwrap_or_default());
        }
        if TABLES.contains(&head) {
            return format!("HashMap<{}>", args.join(", "));
        }
        if head == "Option" || head == "Opt" {
            return format!("Option<{}>", args.first().cloned().unwrap_or_default());
        }
        if head == "range" {
            // `range[0..9]` names no type.
            return t.to_string();
        }
        if matches!(head, "typedesc" | "Natural" | "Positive" | "lent") {
            return args.first().cloned().unwrap_or_default();
        }
        return format!("{head}<{}>", args.join(", "));
    }
    t.rsplit('.').next().unwrap_or(t).trim().to_string()
}
