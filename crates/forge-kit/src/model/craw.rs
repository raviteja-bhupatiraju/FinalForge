//! Craw's reader for the UML views.  Craw is Python-like (indentation
//! blocks), and its declarations all start a line, so a line scanner finds
//! them without Craw's parser (which lives in the `craw` tools, not in
//! the IDE): `class`, `component [class]`, `data`, `struct` and `trait`
//! declarations, `impl Trait for Type` blocks, and in a class its `def`
//! methods, `property` / `published property` accessors, `event`s and the
//! fields it assigns (`name = v` in the body, `self.name = v` in methods,
//! the constructor arguments of `class Point(x, y)`).  `extends` is the
//! base class (a generalization), `with` the traits (realizations);
//! `from a.b import x` / `import a.b` are the module dependencies.
//! A name starting with `_` is private (`__x`) or protected (`_x`).
//!
//! It reads what `craw lsp`'s outline reports for a file, from the same
//! text, without waiting for a server, and tolerates code that does not
//! compile yet.

use super::symbols::*;
use super::*;

/// The Craw definition for [`SymbolFrontend`].
pub const CRAW: LangDef = LangDef {
    id: "craw",
    name: "Craw",
    extensions: &["craw"],
    folder_files: &["__init__"],
    module_is_dir: false,
    skip_dirs: &[".craw", "build"],
    extract: Extract::Text(extract),
};

struct Line {
    start: usize,
    end: usize,
    indent: usize,
    /// The logical line: a statement that continues over lines while its
    /// brackets are open is joined into one (`data P(\n a,\n b\n)`).
    text: String,
}

/// The line without its `#` comment (outside strings).
fn strip_comment(s: &str) -> &str {
    let mut quote: Option<char> = None;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '#') => return &s[..i],
            _ => {}
        }
    }
    s
}

/// How many brackets the line leaves open (outside strings).
fn open_brackets(s: &str) -> i32 {
    let (mut depth, mut quote) = (0, None);
    for c in s.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') => depth -= 1,
            _ => {}
        }
    }
    depth
}

fn lines(src: &str) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut start = 0;
    // A statement still open over earlier lines: its brackets, and its line.
    let mut open: Option<(i32, usize, usize)> = None;
    for raw in src.split_inclusive('\n') {
        let end = start + raw.trim_end_matches(['\n', '\r']).len();
        let body = strip_comment(raw.trim_end_matches(['\n', '\r']));
        let t = body.trim();
        if !t.is_empty() {
            if let Some((depth, at, joined)) = open {
                let l = &mut out[at];
                l.text.push(' ');
                l.text.push_str(t);
                l.end = end;
                let depth = depth + open_brackets(t);
                // An unclosed bracket does not swallow the file.
                open = (depth > 0 && joined < 60).then_some((depth, at, joined + 1));
            } else {
                let indent = body
                    .chars()
                    .take_while(|c| c.is_whitespace())
                    .map(|c| if c == '\t' { 4 } else { 1 })
                    .sum();
                let depth = open_brackets(t);
                out.push(Line {
                    start: start + (body.len() - body.trim_start().len()),
                    end,
                    indent,
                    text: t.to_string(),
                });
                open = (depth > 0).then_some((depth, out.len() - 1, 0));
            }
        }
        start += raw.len();
    }
    out
}

/// The identifier (with dots) at the start of `s` and the rest.
fn ident(s: &str) -> (&str, &str) {
    let s = s.trim_start();
    let n = s
        .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
        .unwrap_or(s.len());
    (&s[..n], &s[n..])
}

/// `(a, b: T = 1)` at the start of `s`: its text inside, and the rest.
fn parens(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start();
    if !s.starts_with('(') {
        return None;
    }
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&s[1..i], &s[i + 1..]));
                }
            }
            _ => {}
        }
    }
    None
}

fn split_top(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0, 0);
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' | '>' => depth -= 1,
            ',' if depth == 0 => {
                out.push(s[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    if !s[start..].trim().is_empty() {
        out.push(s[start..].trim());
    }
    out
}

/// `name`, `name: T`, `name = v`, `name: T = v`.
fn name_type(p: &str) -> (&str, String) {
    let p = p.trim().trim_start_matches('*');
    let (name, rest) = ident(p);
    let ty = rest
        .trim_start()
        .strip_prefix(':')
        .map(|t| {
            t.split('=')
                .next()
                .unwrap_or(t)
                .trim()
                .trim_end_matches(',')
                .trim()
        })
        .unwrap_or("");
    (name, ty.to_string())
}

fn vis_of(name: &str) -> Visibility {
    vis_by_underscore(name)
}

/// A method from `def name(params) -> R:` at byte `start`.
fn def_method(cx: &Cx, l: &Line, rest: &str, class_member: bool) -> Option<Method> {
    let (name, after) = ident(rest);
    if name.is_empty() {
        return None;
    }
    let (params, after) = parens(after).unwrap_or(("", after));
    let ret = after
        .trim()
        .strip_prefix("->")
        .map(|r| r.trim().trim_end_matches(':').trim().to_string())
        .filter(|r| !r.is_empty());
    let mut m = Method {
        name: name.to_string(),
        vis: vis_of(name),
        has_body: true,
        ret,
        span: cx.span_bytes(l.start, l.end),
        signature: l.text.trim_end_matches(':').to_string(),
        ..Default::default()
    };
    let name_at = l.start + l.text.find(name).unwrap_or(0);
    m.name_span = cx.span_bytes(name_at, name_at + name.len());
    let mut first = true;
    for p in split_top(params) {
        let (pn, pt) = name_type(p);
        if first && class_member && matches!(pn, "self" | "this") {
            m.receiver = Some(pn.to_string());
        } else if !pn.is_empty() {
            m.params.push(Param {
                name: pn.to_string(),
                ty: normalize_type(&pt),
            });
        }
        first = false;
    }
    Some(m)
}

fn block_end(ls: &[Line], i: usize) -> usize {
    let mut j = i + 1;
    while j < ls.len() && ls[j].indent > ls[i].indent {
        j += 1;
    }
    j
}

pub fn extract(cx: &Cx, out: &mut Out) {
    let ls = lines(cx.src);
    let mut i = 0;
    while i < ls.len() {
        let l = &ls[i];
        let t = l.text.as_str();
        if l.indent > 0 {
            i += 1;
            continue;
        }
        let end = block_end(&ls, i);
        let word_rest = |w: &str| {
            t.strip_prefix(w)
                .filter(|r| r.starts_with(char::is_whitespace))
                .map(str::trim_start)
        };
        if let Some(rest) = word_rest("from") {
            let (module, after) = ident(rest);
            if after.trim_start().starts_with("import") {
                let dots = module.chars().take_while(|c| *c == '.').count();
                let path: Vec<String> = module
                    .trim_start_matches('.')
                    .split('.')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                let span = cx.span_bytes(l.start, l.end);
                // A relative import is from this file's folder; any other is rooted at a source folder.
                let emit = |out: &mut Out, parts: Vec<String>| {
                    if dots > 0 {
                        let mut b: Vec<String> =
                            cx.module().split("::").map(str::to_string).collect();
                        for _ in 0..dots {
                            if b.len() > 1 {
                                b.pop();
                            }
                        }
                        b.extend(parts);
                        out.import(cx, b, span);
                    } else {
                        out.import_rooted(cx, parts, span);
                    }
                };
                let names = after
                    .trim_start()
                    .trim_start_matches("import")
                    .trim()
                    .trim_matches(['(', ')']);
                let mut any = false;
                for n in split_top(names) {
                    let n = ident(n).0;
                    if !n.is_empty() && n != "*" {
                        let mut parts = path.clone();
                        parts.push(n.to_string());
                        emit(out, parts);
                        any = true;
                    }
                }
                if !any {
                    emit(out, path);
                }
            }
        } else if let Some(rest) = word_rest("import") {
            for item in split_top(rest) {
                let m = ident(item).0;
                out.import_rooted(
                    cx,
                    m.split('.')
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect(),
                    cx.span_bytes(l.start, l.end),
                );
            }
        } else if let Some(rest) = word_rest("def") {
            if let Some(m) = def_method(cx, l, rest, false) {
                out.function(cx, m);
            }
        } else if let Some(rest) = word_rest("impl") {
            // `impl Trait for Type:` / `impl Type:`
            let head = rest.trim_end_matches(':').trim();
            let (iface, target) = match head.split_once(" for ") {
                Some((a, b)) => (Some(a.trim()), b.trim()),
                None => (None, head),
            };
            let methods: Vec<Method> = (i + 1..end)
                .filter(|&k| ls[k].indent == ls.get(i + 1).map_or(0, |x| x.indent))
                .filter_map(|k| {
                    ls[k]
                        .text
                        .strip_prefix("def ")
                        .and_then(|r| def_method(cx, &ls[k], r, true))
                })
                .collect();
            let name = simple_name(target);
            match iface {
                Some(tr) => out.implements(
                    cx,
                    &name,
                    tr,
                    methods,
                    cx.span_bytes(l.start, ls[end - 1].end),
                ),
                None => out.methods_of(cx, &name, methods, cx.span_bytes(l.start, ls[end - 1].end)),
            }
        } else if let Some((kind, label, rest)) = declaration(t) {
            let (name, after) = ident(rest);
            if !name.is_empty() {
                let name_at = l.start + t.find(name).unwrap_or(0);
                let item = cx.span_bytes(l.start, ls[end - 1].end);
                let decl = TypeDecl {
                    name: name.to_string(),
                    kind: Some(kind),
                    vis: vis_of(name),
                    module: cx.module().to_string(),
                    label: if label == kind.stereotype() {
                        String::new()
                    } else {
                        label.to_string()
                    },
                    span: item,
                    name_span: cx.span_bytes(name_at, name_at + name.len()),
                    ..Default::default()
                };
                let mut class = Class {
                    qualified: false,
                    decl,
                    methods: Vec::new(),
                    implements: Vec::new(),
                };
                class_body(cx, &ls, i, end, after, &mut class);
                out.class(class);
            }
        }
        i = end.max(i + 1);
    }
}

/// `class X`, `component class X`, `component X`, `data X`, `struct X`,
/// `trait X`: the kind, its word, and what follows the name's keyword.
fn declaration(t: &str) -> Option<(TypeKind, &'static str, &str)> {
    let after = |w: &str| {
        t.strip_prefix(w)
            .filter(|r| r.starts_with(char::is_whitespace))
            .map(str::trim_start)
    };
    if let Some(r) = after("component") {
        let r = r
            .strip_prefix("class")
            .filter(|x| x.starts_with(char::is_whitespace))
            .map_or(r, str::trim_start);
        return Some((TypeKind::Struct, "component", r));
    }
    if let Some(r) = after("class") {
        return Some((TypeKind::Struct, "class", r));
    }
    if let Some(r) = after("data") {
        return Some((TypeKind::Struct, "data", r));
    }
    if let Some(r) = after("struct") {
        return Some((TypeKind::Struct, "struct", r));
    }
    after("trait").map(|r| (TypeKind::Trait, "trait", r))
}

fn class_body(cx: &Cx, ls: &[Line], i: usize, end: usize, header_rest: &str, c: &mut Class) {
    let l = &ls[i];
    let is_data = c.decl.label == "data";
    // The header: constructor arguments, `extends`, `with`.
    let mut rest = header_rest;
    if let Some((args, after)) = parens(rest) {
        for a in split_top(args) {
            let (n, t) = name_type(a);
            if !n.is_empty() {
                let t = field_type(t, default_of(&a.trim().trim_start_matches('*')[n.len()..]));
                c.field(
                    n,
                    &t,
                    if is_data {
                        Visibility::Public
                    } else {
                        vis_of(n)
                    },
                    cx.span_bytes(l.start, l.end),
                );
            }
        }
        rest = after;
    }
    let rest = rest.trim().trim_end_matches(':').trim();
    let (before_with, with) = match rest.split_once(" with ") {
        Some((a, b)) => (a, Some(b)),
        None => (rest, None),
    };
    if let Some(ext) = before_with.trim().strip_prefix("extends") {
        let base = ident(ext).0;
        c.extends(base);
    }
    if let Some(w) = with {
        for t in split_top(w) {
            c.implement(ident(t).0);
        }
    }
    if i + 1 >= end {
        return;
    }
    let body_indent = ls[i + 1].indent;
    let mut k = i + 1;
    while k < end {
        let m = &ls[k];
        let mend = block_end(ls, k).min(end);
        if m.indent != body_indent {
            k += 1;
            continue;
        }
        let t = m.text.as_str();
        let strip = |w: &str| {
            t.strip_prefix(w)
                .filter(|r| r.starts_with(char::is_whitespace))
                .map(str::trim_start)
        };
        let published = strip("published");
        let t2 = published.unwrap_or(t);
        let strip2 = |w: &str| {
            t2.strip_prefix(w)
                .filter(|r| r.starts_with(char::is_whitespace))
                .map(str::trim_start)
        };
        if let Some(r) = strip("static")
            .and_then(|r| r.strip_prefix("def "))
            .or_else(|| strip("static def"))
        {
            if let Some(mut meth) = def_method(cx, m, r, true) {
                meth.receiver = None;
                c.method(meth);
            }
        } else if let Some(r) = strip("def")
            .or_else(|| strip("async").and_then(|r| r.strip_prefix("def ").map(str::trim_start)))
        {
            if let Some(meth) = def_method(cx, m, r, true) {
                // A method whose body assigns `self.x` makes fields.
                for b in &ls[k + 1..mend] {
                    if let Some(a) = b.text.strip_prefix("self.") {
                        let (n, ty) = name_type(a);
                        let tail = a[n.len()..].trim_start();
                        if !n.is_empty()
                            && (tail.starts_with('=') && !tail.starts_with("==")
                                || tail.starts_with(':'))
                        {
                            let ty = field_type(ty, default_of(tail));
                            c.field(n, &ty, vis_of(n), cx.span_bytes(b.start, b.end));
                        }
                    }
                }
                c.method(meth);
            }
        } else if let Some(r) = strip2("property") {
            let (n, ty) = name_type(r);
            let ty = field_type(ty, default_of(r[n.len()..].trim_start()));
            if !n.is_empty() {
                let f = Field {
                    name: n.to_string(),
                    ty: normalize_type(&ty),
                    vis: if published.is_some() {
                        Visibility::Public
                    } else {
                        vis_of(n)
                    },
                    span: cx.span_bytes(m.start, m.end),
                    doc: if published.is_some() {
                        "published property".into()
                    } else {
                        "property".into()
                    },
                };
                if c.decl.fields.iter().all(|x| x.name != n) {
                    c.decl.fields.push(f);
                }
            }
        } else if let Some(r) = strip("event") {
            let (n, _) = ident(r);
            if !n.is_empty() {
                let at = m.start + t.find(n).unwrap_or(0);
                let params: Vec<Param> = parens(&r[n.len()..])
                    .map(|(p, _)| {
                        split_top(p)
                            .into_iter()
                            .map(|x| Param {
                                name: ident(x).0.to_string(),
                                ty: String::new(),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                c.method(Method {
                    name: n.to_string(),
                    vis: Visibility::Public,
                    receiver: Some("self".into()),
                    params,
                    has_body: false,
                    signature: format!("event {r}"),
                    span: cx.span_bytes(m.start, m.end),
                    name_span: cx.span_bytes(at, at + n.len()),
                    doc: "event".into(),
                    ..Default::default()
                });
            }
        } else if c.decl.kind() != TypeKind::Trait || !t.starts_with("def") {
            // `name = value` / `name: T` / `name: T = value`.
            let (n, ty) = name_type(t);
            let tail = t[t.find(n).map_or(0, |p| p + n.len())..].trim_start();
            if !n.is_empty()
                && !n.contains('.')
                && (tail.starts_with('=') && !tail.starts_with("==") || tail.starts_with(':'))
            {
                let ty = field_type(ty, default_of(tail));
                c.field(n, &ty, vis_of(n), cx.span_bytes(m.start, m.end));
            }
        }
        k = mend.max(k + 1);
    }
}

/// The value after `=` in what follows a name (`= v`, `: T = v`).
fn default_of(tail: &str) -> Option<&str> {
    let t = tail.trim_start();
    let t = if t.starts_with(':') {
        &t[t.find('=')?..]
    } else {
        t
    };
    t.strip_prefix('=')
        .filter(|r| !r.starts_with('='))
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

/// A field's type: the annotation (optional when its default is `None`),
/// else what the default value says.
fn field_type(annotation: String, default: Option<&str>) -> String {
    if annotation.is_empty() {
        return default.map(infer).unwrap_or_default();
    }
    match default {
        Some("None") if !annotation.ends_with('?') => format!("{annotation}?"),
        _ => annotation,
    }
}

/// The type a default value says: a literal's (`""` is `String`) or the
/// class it constructs (`Engine()` is `Engine`), else nothing.
fn infer(v: &str) -> String {
    let v = v.trim();
    if v.starts_with(['"', '\'']) || v.starts_with("f\"") || v.starts_with("r\"") {
        return "String".into();
    }
    if v == "True" || v == "False" {
        return "Bool".into();
    }
    if v.starts_with('[') {
        return "List".into();
    }
    if v.starts_with('{') {
        return "Dict".into();
    }
    let num = v.strip_prefix('-').unwrap_or(v);
    if num.starts_with(|c: char| c.is_ascii_digit()) {
        let lit: String = num
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.'))
            .collect();
        let hex = lit.starts_with("0x") || lit.starts_with("0X");
        return if !hex && (lit.contains('.') || lit.contains(['e', 'E'])) {
            "Float".into()
        } else {
            "Int".into()
        };
    }
    let (n, rest) = ident(v);
    if n.chars().next().is_some_and(char::is_uppercase) && rest.trim_start().starts_with('(') {
        return n.to_string();
    }
    String::new()
}
