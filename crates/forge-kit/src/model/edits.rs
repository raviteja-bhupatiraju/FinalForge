//! The Rust code the diagrams write: fields, methods and variants added to
//! a type, new types, `impl Trait for Type` with the trait's methods as
//! stubs, members deleted.  Each edit is computed on the file's current
//! text (re-read with tree-sitter) and is one [`TextEdit`] the IDE applies
//! through the editor, so it shows and undoes like typing.

use super::rust::parse_text;
use super::*;

/// Rust's [`CodeGen`].
#[derive(Clone, Copy, Debug, Default)]
pub struct RustCodeGen;

const KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type",
    "unsafe", "use", "where", "while", "abstract", "become", "box", "do", "final", "macro",
    "override", "priv", "typeof", "unsized", "virtual", "yield", "try", "gen",
];

/// The white space a line starts with (the line holding byte `at`).
fn indent_at(src: &str, at: usize) -> String {
    let start = src[..at.min(src.len())].rfind('\n').map_or(0, |i| i + 1);
    src[start..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

fn line_start(src: &str, at: usize) -> usize {
    src[..at.min(src.len())].rfind('\n').map_or(0, |i| i + 1)
}

/// `text`'s lines, each after `indent` (blank lines stay empty), each
/// ending in a line break.
fn indented(text: &str, indent: &str) -> String {
    let mut out = String::new();
    for l in text.lines() {
        if !l.trim().is_empty() {
            out.push_str(indent);
            out.push_str(l);
        }
        out.push('\n');
    }
    out
}

/// One indentation step, as the file does it (tabs, or four spaces).
fn step(src: &str) -> &'static str {
    if src.lines().filter(|l| l.starts_with('\t')).count()
        > src.lines().filter(|l| l.starts_with("    ")).count()
    {
        "\t"
    } else {
        "    "
    }
}

/// Inserts `item` (unindented, perhaps several lines) as the last item of
/// a braced (or parenthesized) body, after `items`; `comma`: the items are
/// separated by commas.  `base`: the indentation of the line the body's
/// owner is on.
fn insert_in_body(
    src: &str,
    body: Span,
    items: &[Span],
    item: &str,
    comma: bool,
    base: &str,
    blank_line: bool,
) -> TextEdit {
    let close = body.end_byte - 1;
    let open = body.start_byte;
    let close_ch = &src[close..body.end_byte];
    let ls = line_start(src, close);
    let own_line = src[ls..close].trim().is_empty() && ls > open;
    let one = step(src);
    if own_line {
        let indent = items
            .last()
            .map(|s| indent_at(src, s.start_byte))
            .unwrap_or_else(|| format!("{base}{one}"));
        let mut new = String::new();
        if blank_line && !items.is_empty() {
            new.push('\n');
        }
        new.push_str(&indented(item, &indent));
        if let Some(last) = items.last().filter(|_| comma) {
            let between = &src[last.end_byte..ls];
            if !between.trim_start().starts_with(',') {
                return TextEdit {
                    start: last.end_byte,
                    end: ls,
                    text: format!(",{between}{new}"),
                };
            }
        }
        return TextEdit::insert(ls, new);
    }
    // All on one line (`{}`, `{ a: u8 }`): written out again, one item a line.
    let inner = format!("{base}{one}");
    let mut text = String::new();
    text.push_str(&src[open..open + 1]);
    text.push('\n');
    for s in items {
        text.push_str(&inner);
        text.push_str(src[s.start_byte..s.end_byte].trim());
        if comma {
            text.push(',');
        }
        text.push('\n');
    }
    if blank_line && !items.is_empty() {
        text.push('\n');
    }
    text.push_str(&indented(item, &inner));
    text.push_str(base);
    text.push_str(close_ch);
    TextEdit {
        start: open,
        end: body.end_byte,
        text,
    }
}

/// A type as the diagrams name it to the code generator (EXT-05): its name,
/// optionally after the inline-module path it is declared in, relative to
/// the file (`v2::Request`; `::Request` for the file's own level).  A bare
/// name is accepted when the file declares only one type of that name.
fn split_ref(type_ref: &str) -> (Option<&str>, &str) {
    match type_ref.rsplit_once("::") {
        Some((module, name)) => (Some(module), name),
        None => (None, type_ref),
    }
}

/// An inline module's path relative to the file (`x::a::b` is `a::b`).
fn relative_module(module: &str) -> &str {
    module.split_once("::").map_or("", |(_, rest)| rest)
}

fn find_type<'a>(fm: &'a FileModel, type_ref: &str) -> Result<&'a TypeDecl, String> {
    let (module, name) = split_ref(type_ref);
    let same: Vec<&TypeDecl> = fm
        .types
        .iter()
        .filter(|t| t.name == name && module.is_none_or(|m| relative_module(&t.module) == m))
        .collect();
    match same.as_slice() {
        [] => Err(format!("{type_ref} is not declared in this file")),
        [one] => Ok(one),
        _ => Err(format!(
            "{name} is declared more than once in this file; edit it in the code"
        )),
    }
}

/// Whether an impl block belongs to the type the diagram named: by name,
/// and by module whenever the reference explicitly names one.
fn impl_of(type_ref: &str, i: &ImplDecl) -> bool {
    let (module, name) = split_ref(type_ref);
    if i.self_name != name {
        return false;
    }
    module.is_none_or(|m| relative_module(&i.module) == m)
}

/// The generic parameters' names (`T: Clone` is `T`, `const N: usize` is
/// `N`), for `Type<T, N>`.
fn generic_args(generics: &[String]) -> Vec<String> {
    generics
        .iter()
        .map(|g| {
            let g = g.trim_start_matches("const ").trim();
            g.split([':', '=']).next().unwrap_or(g).trim().to_string()
        })
        .collect()
}

/// `impl<T: Clone> ... Type<T>`: the header parts for a generic type.
fn impl_header(t: &TypeDecl) -> (String, String) {
    if t.generics.is_empty() {
        return (String::new(), t.name.clone());
    }
    // Defaults (`T = u8`) are not allowed on impls.
    let params: Vec<String> = t
        .generics
        .iter()
        .map(|g| g.split('=').next().unwrap_or(g).trim().to_string())
        .collect();
    (
        format!("<{}>", params.join(", ")),
        format!("{}<{}>", t.name, generic_args(&t.generics).join(", ")),
    )
}

/// A signature as typed into the diagram, as Rust: `area(&self) -> f64`
/// becomes `fn area(&self) -> f64`.
pub fn normalize_signature(sig: &str) -> String {
    let s = sig
        .trim()
        .trim_end_matches(';')
        .trim_end_matches('{')
        .trim();
    let s = s.strip_prefix("pub ").unwrap_or(s).trim();
    let has_fn = s.starts_with("fn ")
        || ["async ", "const ", "unsafe ", "extern "]
            .iter()
            .any(|m| s.starts_with(m))
            && s.contains("fn ");
    let mut out = if has_fn {
        s.to_string()
    } else {
        format!("fn {s}")
    };
    if !out.contains('(') {
        out.push_str("()");
    }
    out
}

/// The name a signature declares.
pub fn signature_name(sig: &str) -> String {
    let s = normalize_signature(sig);
    let after = s.split("fn ").nth(1).unwrap_or_default();
    after
        .split(['(', '<', ' '])
        .next()
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// Where a whole member (with its attributes and doc comments, and the
/// comma after it) is, for deleting it.
fn member_range(src: &str, span: Span, comma: bool) -> (usize, usize) {
    let mut start = span.start_byte;
    let mut end = span.end_byte;
    if comma {
        let rest = &src[end..];
        let ws = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        if rest[ws..].starts_with(',') {
            end += ws + 1;
        }
    }
    let ls = line_start(src, start);
    let own_start = src[ls..start].trim().is_empty();
    let le = src[end..].find('\n').map_or(src.len(), |i| end + i);
    let own_end = src[end..le].trim().is_empty() || src[end..le].trim_start().starts_with("//");
    if !(own_start && own_end) {
        // Inside a line: the member and the white space after it.
        let rest = &src[end..];
        end += rest.len() - rest.trim_start_matches([' ', '\t']).len();
        return (start, end);
    }
    // Whole lines, with the attributes and doc comments above.
    start = ls;
    loop {
        if start == 0 {
            break;
        }
        let prev = line_start(src, start - 1);
        let t = src[prev..start - 1].trim();
        if t.starts_with("#[")
            || t.starts_with("///")
            || t.starts_with("/**")
            || t.starts_with("*") && t.ends_with("*/")
        {
            start = prev;
        } else {
            break;
        }
    }
    end = (le + 1).min(src.len());
    // One blank line goes with it, so none is left doubled.
    let next_le = src[end..].find('\n').map(|i| end + i);
    let next_blank = next_le.is_some_and(|n| src[end..n].trim().is_empty());
    let prev_line_blank = start > 0 && {
        let p = line_start(src, start - 1);
        src[p..start - 1].trim().is_empty()
    };
    if next_blank {
        // The blank line after it (the next member keeps the one before).
        end = next_le.unwrap() + 1;
    } else if prev_line_blank && src[end..].trim_start().starts_with(['}', ')']) {
        start = line_start(src, start - 1);
    }
    (start, end)
}

impl CodeGen for RustCodeGen {
    fn add_field(
        &self,
        source: &str,
        type_ref: &str,
        name: &str,
        ty: &str,
        public: bool,
    ) -> Result<TextEdit, String> {
        let fm = parse_text("x", source);
        let type_name = split_ref(type_ref).1;
        let t = find_type(&fm, type_ref)?;
        if !matches!(t.kind(), TypeKind::Struct | TypeKind::Union) {
            return Err(format!(
                "{type_name} is {} {}: fields go in structs",
                if t.kind() == TypeKind::Enum {
                    "an"
                } else {
                    "a"
                },
                t.kind().keyword()
            ));
        }
        let vis = if public { "pub " } else { "" };
        let base = indent_at(source, t.span.start_byte);
        if t.unit {
            // `struct S;` becomes `struct S { name: Ty }`.
            let item = &source[t.span.start_byte..t.span.end_byte];
            let semi = item.rfind(';').ok_or("no `;` after the unit struct")? + t.span.start_byte;
            let one = step(source);
            let text = format!(" {{\n{base}{one}{vis}{name}: {ty},\n{base}}}");
            let start = source[..semi].trim_end().len();
            return Ok(TextEdit {
                start,
                end: semi + 1,
                text,
            });
        }
        let body = t.body_span.ok_or("the struct has no body")?;
        if t.tuple {
            let close = body.end_byte - 1;
            let inner = source[body.start_byte + 1..close].trim_end();
            let sep = if inner.trim().is_empty() || inner.ends_with(',') {
                if inner.ends_with(',') { " " } else { "" }
            } else {
                ", "
            };
            let start = body.start_byte + 1 + inner.len();
            return Ok(TextEdit {
                start,
                end: close,
                text: format!("{sep}{vis}{ty}"),
            });
        }
        if t.fields.iter().any(|f| f.name == name) {
            return Err(format!("{type_name} has a field {name} already"));
        }
        let items: Vec<Span> = t.fields.iter().map(|f| f.span).collect();
        Ok(insert_in_body(
            source,
            body,
            &items,
            &format!("{vis}{name}: {ty},"),
            true,
            &base,
            false,
        ))
        .map(|mut e| {
            // The new item carries its own comma: none doubled.
            e.text = e.text.replace(",,", ",");
            e
        })
    }

    fn add_method(
        &self,
        source: &str,
        type_ref: &str,
        signature: &str,
        public: bool,
    ) -> Result<TextEdit, String> {
        let fm = parse_text("x", source);
        let type_name = split_ref(type_ref).1;
        let t = find_type(&fm, type_ref)?;
        let sig = normalize_signature(signature);
        let name = signature_name(&sig);
        if !self.is_identifier(&name) {
            return Err(format!("`{name}` is not a function name"));
        }
        let one = step(source);
        if t.kind() == TypeKind::Trait {
            if t.methods.iter().any(|m| m.name == name) {
                return Err(format!("{type_name} has a method {name} already"));
            }
            let body = t.body_span.ok_or("the trait has no body")?;
            let items: Vec<Span> = t.methods.iter().map(|m| m.span).collect();
            let base = indent_at(source, t.span.start_byte);
            return Ok(insert_in_body(
                source,
                body,
                &items,
                &format!("{sig};"),
                false,
                &base,
                false,
            ));
        }
        let vis = if public { "pub " } else { "" };
        let method = format!("{vis}{sig} {{\n{one}todo!()\n}}");
        let own = fm
            .impls
            .iter()
            .filter(|i| impl_of(type_ref, i) && i.trait_ty.is_none())
            .collect::<Vec<_>>();
        if own.iter().any(|i| i.methods.iter().any(|m| m.name == name)) {
            return Err(format!("{type_name} has a method {name} already"));
        }
        if let Some(imp) = own.first() {
            let body = imp.body_span.ok_or("the impl block has no body")?;
            let items: Vec<Span> = imp.methods.iter().map(|m| m.span).collect();
            let base = indent_at(source, imp.span.start_byte);
            return Ok(insert_in_body(
                source, body, &items, &method, false, &base, true,
            ));
        }
        // No `impl Type` here yet: one after the type.
        let base = indent_at(source, t.span.start_byte);
        let (params, ty) = impl_header(t);
        let block = format!("impl{params} {ty} {{\n{}}}", indented(&method, one));
        Ok(TextEdit::insert(
            t.span.end_byte,
            format!(
                "\n\n{}",
                indented(&block, &base).trim_end_matches('\n').trim_start()
            ),
        ))
    }

    fn add_variant(&self, source: &str, enum_ref: &str, variant: &str) -> Result<TextEdit, String> {
        let fm = parse_text("x", source);
        let enum_name = split_ref(enum_ref).1;
        let t = find_type(&fm, enum_ref)?;
        if t.kind() != TypeKind::Enum {
            return Err(format!("{enum_name} is not an enum"));
        }
        let v = variant.trim().trim_end_matches(',').trim();
        let vname: String = v
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if !self.is_identifier(&vname) {
            return Err(format!("`{v}` is not a variant"));
        }
        if t.variants.iter().any(|x| x.name == vname) {
            return Err(format!("{enum_name} has a variant {vname} already"));
        }
        let body = t.body_span.ok_or("the enum has no body")?;
        let items: Vec<Span> = t.variants.iter().map(|x| x.span).collect();
        let base = indent_at(source, t.span.start_byte);
        Ok(insert_in_body(
            source,
            body,
            &items,
            &format!("{v},"),
            true,
            &base,
            false,
        ))
        .map(|mut e| {
            e.text = e.text.replace(",,", ",");
            e
        })
    }

    fn new_type(
        &self,
        source: &str,
        kind: TypeKind,
        name: &str,
        public: bool,
    ) -> Result<TextEdit, String> {
        if !self.is_identifier(name) {
            return Err(format!("`{name}` is not a type name"));
        }
        let fm = parse_text("x", source);
        if fm.types.iter().any(|t| t.name == name) {
            return Err(format!("{name} is declared in this file already"));
        }
        let vis = if public { "pub " } else { "" };
        let decl = match kind {
            TypeKind::Struct => format!("{vis}struct {name} {{}}\n"),
            TypeKind::Enum => format!("{vis}enum {name} {{}}\n"),
            TypeKind::Trait => format!("{vis}trait {name} {{}}\n"),
            TypeKind::Union => format!("{vis}union {name} {{}}\n"),
            TypeKind::Alias => format!("{vis}type {name} = ();\n"),
        };
        // Before the tests module at the end, if there is one.
        let at = source
            .rfind("\n#[cfg(test)]")
            .map(|i| i + 1)
            .filter(|i| source[*i..].contains("mod "))
            .unwrap_or(source.len());
        let before = &source[..at];
        let lead = if before.is_empty() || before.ends_with("\n\n") {
            ""
        } else if before.ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };
        let trail = if at < source.len() { "\n" } else { "" };
        Ok(TextEdit::insert(at, format!("{lead}{decl}{trail}")))
    }

    fn implement_trait(
        &self,
        source: &str,
        type_ref: &str,
        trait_ref: &str,
        trait_decl: &TypeDecl,
    ) -> Result<TextEdit, String> {
        let fm = parse_text("x", source);
        let type_name = split_ref(type_ref).1;
        let t = find_type(&fm, type_ref)?;
        let trait_name = trait_ref.rsplit("::").next().unwrap_or(trait_ref);
        if fm.impls.iter().any(|i| {
            impl_of(type_ref, i)
                && i.trait_path.as_deref().is_some_and(|p| {
                    p.rsplit("::").next()
                        == Some(trait_name.split('<').next().unwrap_or(trait_name))
                })
        }) {
            return Err(format!(
                "{type_name} implements {trait_name} already (in this file)"
            ));
        }
        let one = step(source);
        let (params, ty) = impl_header(t);
        let mut body = String::new();
        for a in &trait_decl.assoc_types {
            body.push_str(&format!("{one}type {a} = ();\n"));
        }
        let required: Vec<&Method> = trait_decl.methods.iter().filter(|m| !m.has_body).collect();
        for (k, m) in required.iter().enumerate() {
            if k > 0 || !trait_decl.assoc_types.is_empty() {
                body.push('\n');
            }
            let sig = m
                .signature
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .replace("( ", "(")
                .replace(" )", ")")
                .replace(" ,", ",");
            body.push_str(&format!("{one}{sig} {{\n{one}{one}todo!()\n{one}}}\n"));
        }
        let block = format!("impl{params} {trait_ref} for {ty} {{\n{body}}}");
        // After the type's last impl block in this file, or after the type.
        let after = fm
            .impls
            .iter()
            .filter(|i| impl_of(type_ref, i))
            .map(|i| i.span.end_byte)
            .chain(std::iter::once(t.span.end_byte))
            .max()
            .unwrap();
        let base = indent_at(source, t.span.start_byte);
        Ok(TextEdit::insert(
            after,
            format!(
                "\n\n{}",
                indented(&block, &base).trim_end_matches('\n').trim_start()
            ),
        ))
    }

    fn delete_member(
        &self,
        source: &str,
        type_ref: &str,
        kind: MemberKind,
        name: &str,
    ) -> Result<TextEdit, String> {
        let fm = parse_text("x", source);
        let type_name = split_ref(type_ref).1;
        // A method may be in an impl block of a file without the type.
        let decl = find_type(&fm, type_ref);
        let (span, comma) = match kind {
            MemberKind::Field => (
                decl?.fields.iter().find(|f| f.name == name).map(|f| f.span),
                true,
            ),
            MemberKind::Variant => (
                decl?
                    .variants
                    .iter()
                    .find(|v| v.name == name)
                    .map(|v| v.span),
                true,
            ),
            MemberKind::Method => {
                let own = decl
                    .ok()
                    .and_then(|t| t.methods.iter().find(|m| m.name == name).map(|m| m.span));
                let in_impl = || {
                    fm.impls
                        .iter()
                        .filter(|i| impl_of(type_ref, i) && i.trait_ty.is_none())
                        .flat_map(|i| i.methods.iter())
                        .find(|m| m.name == name)
                        .map(|m| m.span)
                };
                (own.or_else(in_impl), false)
            }
        };
        if span.is_none() && kind == MemberKind::Method {
            let bare = type_name;
            if let Some(i) = fm.impls.iter().find(|i| {
                impl_of(type_ref, i)
                    && i.trait_ty.is_some()
                    && i.methods.iter().any(|m| m.name == name)
            }) {
                return Err(format!(
                    "{name} is a method of `impl {} for {bare}`; delete it in the code",
                    i.trait_ty.as_deref().unwrap_or("a trait")
                ));
            }
        }
        let span = span.ok_or_else(|| {
            format!(
                "{type_name} has no {} {name} in this file",
                match kind {
                    MemberKind::Field => "field",
                    MemberKind::Method => "method",
                    MemberKind::Variant => "variant",
                }
            )
        })?;
        let (start, end) = member_range(source, span, comma);
        Ok(TextEdit {
            start,
            end,
            text: String::new(),
        })
    }

    fn is_identifier(&self, name: &str) -> bool {
        let mut cs = name.chars();
        let first_ok = cs.next().is_some_and(|c| c.is_alphabetic() || c == '_');
        first_ok
            && name.chars().all(|c| c.is_alphanumeric() || c == '_')
            && name != "_"
            && !KEYWORDS.contains(&name)
    }
}

/// How a type is written from `module` (for `impl Trait for Type` in
/// another module): its name in the same module, else a `crate::` path
/// within the crate, else its full path.
pub fn path_from(module: &str, target_module: &str, name: &str) -> String {
    if module == target_module {
        return name.to_string();
    }
    let (mc, tc) = (
        module.split("::").next().unwrap_or(module),
        target_module.split("::").next().unwrap_or(target_module),
    );
    if mc == tc {
        let rest: Vec<&str> = target_module.split("::").skip(1).collect();
        if rest.is_empty() {
            return format!("crate::{name}");
        }
        return format!("crate::{}::{name}", rest.join("::"));
    }
    format!("{target_module}::{name}")
}
