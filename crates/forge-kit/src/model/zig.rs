//! Zig's reader for the UML views (over the editor's tree-sitter grammar).
//!
//! Types are the `const Name = struct/enum/union/opaque/error{...}` declarations
//! (also nested ones), generic types (`fn List(comptime T: type) type { return
//! struct {...}; }`, drawn as `List<T>`), and instantiations of those
//! (`const IntList = List(i32)`, aliases).  Methods are the functions of a
//! container (instance methods when the first parameter is the container, `*Self`,
//! `*const Self`...), `@import("x.zig")` makes a module dependency.  Field and
//! signature types are written in the model's Rust-like notation (`?*T` is
//! `Option<&T>`, `[]T` is `Vec<T>`, `E!T` is `Result<T, E>`, `std.ArrayList(T)`
//! is `Vec<T>`) so the relations (composition, aggregation, dependency) follow.

use tree_sitter::Node;

use super::symbols::*;
use super::tree::*;
use super::*;

pub fn run(cx: &Cx, root: Node, out: &mut Out) {
    for c in named(root) {
        match c.kind() {
            "variable_declaration" => var(cx, c, out, None),
            "function_declaration" => {
                if let Some((name, n, body)) = generic_type_fn(cx, c) {
                    generic_type(cx, c, &name, n, body, out, None);
                } else if let Some(n) = c.child_by_field_name("name") {
                    let mut m = method(cx, cx.text(n), vis_of(c), true, c, n);
                    m.receiver = None;
                    signature(cx, c, "", &mut m);
                    out.function(cx, m);
                }
            }
            _ => {}
        }
    }
}

fn vis_of(n: Node) -> Visibility {
    if has_kind(n, "pub") {
        Visibility::Public
    } else {
        Visibility::Private
    }
}

/// `@import("path")` (also `@import("path").Name`): the path.
fn import_of<'a>(cx: &Cx<'a>, v: Node) -> Option<String> {
    let b = match v.kind() {
        "builtin_function" => v,
        "field_expression" => v
            .child_by_field_name("object")
            .filter(|o| o.kind() == "builtin_function")?,
        _ => return None,
    };
    let kids = named(b);
    if cx.text(*kids.first()?) != "@import" {
        return None;
    }
    let args = kids.get(1)?;
    Some(
        cx.text(*args)
            .trim_matches(['(', ')', '"', ' '])
            .to_string(),
    )
}

fn var(cx: &Cx, v: Node, out: &mut Out, parent: Option<&str>) {
    let kids = named(v);
    let Some(name_node) = kids.iter().find(|k| k.kind() == "identifier").copied() else {
        return;
    };
    let Some(val) = kids
        .iter()
        .rev()
        .find(|k| k.id() != name_node.id())
        .copied()
    else {
        return;
    };
    let name = cx.text(name_node);
    if let Some(path) = import_of(cx, val) {
        let span = cx.span(v);
        if path.ends_with(".zig") {
            if let Some(segs) = cx.relative_module(&path) {
                out.import(cx, segs, span);
            }
        } else if !matches!(path.as_str(), "std" | "builtin" | "root" | "c") {
            out.import_rooted(cx, vec![path], span);
        }
        return;
    }
    match val.kind() {
        "struct_declaration"
        | "enum_declaration"
        | "union_declaration"
        | "opaque_declaration"
        | "error_set_declaration" => container(
            cx,
            name,
            name_node,
            v,
            val,
            vis_of(v),
            Vec::new(),
            out,
            parent,
        ),
        "call_expression"
            if name.chars().next().is_some_and(char::is_uppercase)
                && val
                    .child_by_field_name("function")
                    .is_some_and(|f| f.kind() == "identifier") =>
        {
            let mut c = Class::new(cx, name, TypeKind::Alias, "type", name_node, v);
            c.decl.vis = vis_of(v);
            let target = zig_type(cx.text(val));
            c.decl.uses = alias_uses(&target);
            c.decl.alias_of = Some(target);
            out.class(c);
        }
        _ => {}
    }
}

/// A function that returns a type: its name, name node and the container it returns.
fn generic_type_fn<'a>(cx: &Cx, f: Node<'a>) -> Option<(String, Node<'a>, Node<'a>)> {
    let ret = f.child_by_field_name("type")?;
    if cx.text(ret).trim() != "type" {
        return None;
    }
    let name = f.child_by_field_name("name")?;
    let body = f.child_by_field_name("body")?;
    for st in named(body) {
        let ret = if st.kind() == "return_expression" {
            Some(st)
        } else {
            named(st)
                .into_iter()
                .find(|x| x.kind() == "return_expression")
        };
        if let Some(r) = ret
            && let Some(c) = named(r).into_iter().find(|x| {
                matches!(
                    x.kind(),
                    "struct_declaration" | "enum_declaration" | "union_declaration"
                )
            })
        {
            return Some((cx.text(name).to_string(), name, c));
        }
    }
    None
}

fn generic_type(
    cx: &Cx,
    f: Node,
    name: &str,
    name_node: Node,
    val: Node,
    out: &mut Out,
    parent: Option<&str>,
) {
    let mut m = Method::default();
    signature(cx, f, "", &mut m);
    let generics: Vec<String> = m
        .params
        .iter()
        .map(|p| {
            if p.ty == "type" {
                p.name.clone()
            } else {
                format!("{}: {}", p.name, p.ty)
            }
        })
        .collect();
    container(
        cx,
        name,
        name_node,
        f,
        val,
        vis_of(f),
        generics,
        out,
        parent,
    );
}

/// The text of a container declaration before its `{`: `packed struct(u8)`.
fn head_of<'a>(cx: &Cx<'a>, val: Node) -> &'a str {
    let t = cx.text(val);
    t[..t.find('{').unwrap_or(t.len())].trim()
}

#[allow(clippy::too_many_arguments)]
fn container(
    cx: &Cx,
    name: &str,
    name_node: Node,
    item: Node,
    val: Node,
    vis: Visibility,
    generics: Vec<String>,
    out: &mut Out,
    parent: Option<&str>,
) {
    let head = squash_ws(head_of(cx, val));
    let (kind, default_label) = if val.kind() == "error_set_declaration" {
        (TypeKind::Enum, "error set")
    } else if val.kind() == "opaque_declaration" {
        (TypeKind::Struct, "opaque")
    } else if head.contains("union") {
        (TypeKind::Union, "union")
    } else if head.starts_with("enum") {
        (TypeKind::Enum, "enum")
    } else {
        (TypeKind::Struct, "struct")
    };
    let label = if val.kind() == "error_set_declaration"
        || val.kind() == "opaque_declaration"
        || head == default_label
    {
        default_label.to_string()
    } else {
        head
    };
    // A nested declaration whose name another type of the file has is written `Outer.Name`.
    let shown = match parent {
        Some(p) if out.fm.types.iter().any(|t| t.name == name) => format!("{p}.{name}"),
        _ => name.to_string(),
    };
    let mut c = Class::new(cx, &shown, kind, &label, name_node, item);
    c.decl.vis = vis;
    c.decl.generics = generics;
    c.decl.body_span = Some(cx.span(val));
    let mut nested: Vec<(Node, bool)> = Vec::new();
    if val.kind() == "error_set_declaration" {
        for e in named(val).into_iter().filter(|e| e.kind() == "identifier") {
            c.decl.variants.push(Variant {
                name: cx.text(e).to_string(),
                span: cx.span(e),
                ..Default::default()
            });
        }
    }
    for m in named(val) {
        match m.kind() {
            "container_field" => {
                let Some(n) = m.child_by_field_name("name") else {
                    continue;
                };
                if val.kind() == "opaque_declaration" || cx.text(n).is_empty() {
                    continue;
                }
                let text = squash_ws(cx.text(m));
                let default = find_top(&text, '=').map(|i| text[i + 1..].trim().to_string());
                if kind == TypeKind::Enum {
                    c.decl.variants.push(Variant {
                        name: cx.text(n).to_string(),
                        discriminant: default,
                        span: cx.span(m),
                        ..Default::default()
                    });
                } else {
                    let ty = m
                        .child_by_field_name("type")
                        .map(|t| zig_type(cx.text(t)))
                        .unwrap_or_else(|| "void".to_string());
                    if !c.decl.fields.iter().any(|f| f.name == cx.text(n)) {
                        c.decl.fields.push(Field {
                            name: cx.text(n).to_string(),
                            ty,
                            vis: Visibility::Public,
                            span: cx.span(m),
                            doc: default.map(|d| format!("= {d}")).unwrap_or_default(),
                        });
                    }
                }
            }
            "function_declaration" => {
                if generic_type_fn(cx, m).is_some() {
                    nested.push((m, true));
                } else if let Some(n) = m.child_by_field_name("name") {
                    let mut me = method(cx, cx.text(n), vis_of(m), true, m, n);
                    me.receiver = None;
                    signature(cx, m, name, &mut me);
                    c.method(me);
                }
            }
            "variable_declaration" => nested.push((m, false)),
            _ => {}
        }
    }
    out.class(c);
    for (n, generic) in nested {
        if generic {
            if let Some((fname, fnode, body)) = generic_type_fn(cx, n) {
                generic_type(cx, n, &fname, fnode, body, out, Some(name));
            }
        } else {
            var(cx, n, out, Some(name));
        }
    }
}

/// A function's parameters (a first one of the owner's type is the receiver) and result.
fn signature(cx: &Cx, f: Node, owner: &str, m: &mut Method) {
    if let Some(ps) = named(f).into_iter().find(|p| p.kind() == "parameters") {
        for (i, p) in named(ps).into_iter().enumerate() {
            let text = squash_ws(cx.text(p));
            let text = text
                .strip_prefix("comptime ")
                .or_else(|| text.strip_prefix("noalias "))
                .unwrap_or(&text)
                .to_string();
            let (name, ty) = match text.split_once(':') {
                Some((n, t)) => (n.trim().to_string(), t.trim().to_string()),
                None => ("_".to_string(), text.clone()),
            };
            let zt = zig_type(&ty);
            let base = simple_name(&zt);
            if i == 0 && !owner.is_empty() && (base == owner || base == "Self") {
                m.receiver = Some(name);
            } else {
                m.params.push(Param { name, ty: zt });
            }
        }
    }
    m.ret = f
        .child_by_field_name("type")
        .map(|t| zig_type(cx.text(t)))
        .filter(|r| !matches!(r.as_str(), "void" | "Result<void>" | "noreturn"));
}

const LISTS: &[&str] = &[
    "ArrayList",
    "ArrayListUnmanaged",
    "ArrayListAligned",
    "ArrayListAlignedUnmanaged",
    "BoundedArray",
    "BoundedArrayAligned",
    "MultiArrayList",
    "SegmentedList",
    "PriorityQueue",
    "PriorityDequeue",
    "ArrayDeque",
    "Deque",
    "SinglyLinkedList",
    "DoublyLinkedList",
    "TailQueue",
];
const MAPS: &[&str] = &[
    "AutoHashMap",
    "AutoHashMapUnmanaged",
    "HashMap",
    "HashMapUnmanaged",
    "AutoArrayHashMap",
    "AutoArrayHashMapUnmanaged",
    "ArrayHashMap",
    "ArrayHashMapUnmanaged",
    "StringHashMap",
    "StringHashMapUnmanaged",
    "StringArrayHashMap",
    "StringArrayHashMapUnmanaged",
];

/// `s` without leading pointer qualifiers (`const`, `volatile`, `allowzero`, `align(n)`).
fn strip_quals(mut s: &str) -> &str {
    loop {
        s = s.trim_start();
        let mut hit = false;
        for q in ["const ", "volatile ", "allowzero "] {
            if let Some(r) = s.strip_prefix(q) {
                s = r;
                hit = true;
            }
        }
        if let Some(r) = s.strip_prefix("align(")
            && let Some(i) = r.find(')')
        {
            s = &r[i + 1..];
            hit = true;
        }
        if !hit {
            return s.trim_start();
        }
    }
}

/// The first top-level `!` that is an error-union mark.
fn bang(t: &str) -> Option<usize> {
    let mut depth = 0i32;
    let b = t.as_bytes();
    for (i, c) in t.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '!' if depth == 0 && b.get(i + 1) != Some(&b'=') => return Some(i),
            _ => {}
        }
    }
    None
}

/// A Zig type in the model's Rust-like notation.
pub fn zig_type(t: &str) -> String {
    let t = squash_ws(t);
    let t = t.trim();
    if t.is_empty() {
        return "void".into();
    }
    if let Some(i) = bang(t) {
        let (e, ok) = (t[..i].trim(), zig_type(&t[i + 1..]));
        return if e.is_empty() || e.starts_with("error") {
            format!("Result<{ok}>")
        } else {
            format!("Result<{ok}, {}>", zig_type(e))
        };
    }
    if let Some(r) = t.strip_prefix('?') {
        return format!("Option<{}>", zig_type(r));
    }
    if let Some(r) = t.strip_prefix('*') {
        return format!("&{}", zig_type(strip_quals(r)));
    }
    if t.starts_with('[')
        && let Some(close) = t.find(']')
    {
        let inside = t[1..close].trim();
        let rest = zig_type(strip_quals(&t[close + 1..]));
        let len = inside.split(':').next().unwrap_or("").trim();
        return if len.is_empty() || len.starts_with('*') {
            format!("Vec<{rest}>")
        } else {
            format!("[{rest}; {len}]")
        };
    }
    if t.starts_with("fn ") || t.starts_with("fn(") {
        let Some(open) = t.find('(') else {
            return "fn".into();
        };
        let close = {
            let mut depth = 0;
            let mut at = t.len() - 1;
            for (i, c) in t.char_indices().skip(open) {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            at = i;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            at
        };
        let params: Vec<String> = split_commas(&t[open + 1..close])
            .iter()
            .map(|p| {
                let p = p
                    .trim()
                    .trim_start_matches("comptime ")
                    .trim_start_matches("noalias ");
                zig_type(p.split_once(':').map_or(p, |(_, ty)| ty))
            })
            .collect();
        let mut ret = t[close + 1..].trim();
        if let Some(r) = ret.strip_prefix("callconv(")
            && let Some(i) = r.find(')')
        {
            ret = r[i + 1..].trim();
        }
        return if ret.is_empty() {
            format!("fn({})", params.join(", "))
        } else {
            format!("fn({}) -> {}", params.join(", "), zig_type(ret))
        };
    }
    if [
        "struct", "enum", "union", "packed ", "extern ", "opaque", "error{", "error {",
    ]
    .iter()
    .any(|k| t.starts_with(k))
    {
        return t.to_string();
    }
    if t == "@This()" {
        return "Self".into();
    }
    if t.ends_with(')')
        && let Some(open) = find_open(t)
    {
        let head = t[..open].trim();
        let head = head.rsplit('.').next().unwrap_or(head).to_string();
        let args: Vec<String> = split_commas(&t[open + 1..t.len() - 1])
            .iter()
            .map(|a| zig_type(a))
            .collect();
        if LISTS.contains(&head.as_str()) {
            return format!("Vec<{}>", args.first().cloned().unwrap_or_default());
        }
        if MAPS.contains(&head.as_str()) {
            return if head.starts_with("String") {
                format!(
                    "HashMap<String, {}>",
                    args.first().cloned().unwrap_or_default()
                )
            } else {
                format!("HashMap<{}>", args.join(", "))
            };
        }
        return format!("{head}<{}>", args.join(", "));
    }
    t.rsplit('.').next().unwrap_or(t).to_string()
}

/// The `(` of the call at the end of `t` (`a.B(args)`).
fn find_open(t: &str) -> Option<usize> {
    let mut depth = 0i32;
    for (i, c) in t.char_indices().rev() {
        match c {
            ')' => depth += 1,
            '(' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}
