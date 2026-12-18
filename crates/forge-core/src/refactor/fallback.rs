//! Refactorings done here, for languages (or places) where the language
//! server offers none.  Each one refuses (`Err` with the reason) when it
//! cannot be sure the program means the same afterwards: nothing here
//! guesses.
//!
//! * Rust, with tree-sitter: organize `use` groups, extract variable,
//!   inline variable;
//! * Python: organize a plain block of imports at the top of the file;
//! * any language: safe delete, from the server's references.

use lsp_types as lt;
use tree_sitter::{Node, Parser, Tree};

use super::textpos::{self, ByteEdit, LineIndex};
use crate::lsp::Encoding;

fn parse_rust(src: &str) -> Result<Tree, String> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .map_err(|e| e.to_string())?;
    parser
        .parse(src, None)
        .ok_or_else(|| "the file could not be read".to_string())
}

fn text<'a>(src: &'a str, n: Node) -> &'a str {
    &src[n.start_byte()..n.end_byte()]
}

/// The edits as LSP text edits for a server-style plan.
pub fn to_lsp(src: &str, edits: &[ByteEdit], enc: Encoding) -> Vec<lt::TextEdit> {
    let idx = LineIndex::new(src);
    edits
        .iter()
        .map(|e| lt::TextEdit {
            range: lt::Range {
                start: idx.position(src, e.start, enc),
                end: idx.position(src, e.end, enc),
            },
            new_text: e.text.clone(),
        })
        .collect()
}

fn edit(start: usize, end: usize, text: impl Into<String>, index: usize) -> ByteEdit {
    ByteEdit {
        start,
        end,
        text: text.into(),
        index,
    }
}

const KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type",
    "unsafe", "use", "where", "while", "abstract", "become", "box", "do", "final", "macro",
    "override", "priv", "typeof", "unsized", "virtual", "yield", "try", "gen",
];

/// Whether `name` can name a local variable.
pub fn valid_ident(name: &str) -> bool {
    let mut cs = name.chars();
    cs.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && cs.all(|c| c.is_alphanumeric() || c == '_')
        && name != "_"
        && !KEYWORDS.contains(&name)
}

// ---- organize imports: Rust --------------------------------------------------------------------

/// Sorts and de-duplicates each group of `use` declarations (a group: `use`
/// lines next to each other, no blank line, comment or attribute between).
/// It never merges, splits or removes a path.  No edits: already in order.
pub fn organize_rust_imports(src: &str) -> Result<Vec<ByteEdit>, String> {
    let tree = parse_rust(src)?;
    let root = tree.root_node();
    if root.has_error() {
        return Err("the file has syntax errors; fix them first".into());
    }
    let eol = textpos::detect_eol(src);
    let mut edits = Vec::new();
    let mut containers = vec![root];
    let mut cur = root.walk();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        for c in n.named_children(&mut cur) {
            if c.kind() == "mod_item"
                && let Some(b) = c.child_by_field_name("body")
            {
                containers.push(b);
                stack.push(b);
            }
        }
    }
    for container in containers {
        let mut c = container.walk();
        let kids: Vec<Node> = container.named_children(&mut c).collect();
        let mut group: Vec<Node> = Vec::new();
        let flush = |group: &mut Vec<Node>, edits: &mut Vec<ByteEdit>| {
            let commented = group.iter().any(|n| {
                src[n.end_byte()..]
                    .split('\n')
                    .next()
                    .is_some_and(|rest| !rest.trim().is_empty())
            });
            if group.len() > 1 && !commented {
                let mut items: Vec<(String, &str)> = group
                    .iter()
                    .map(|n| (use_key(text(src, *n)), text(src, *n)))
                    .collect();
                let before: Vec<&str> = items.iter().map(|i| i.1).collect();
                items.sort_by(|a, b| a.0.cmp(&b.0));
                items.dedup_by(|a, b| a.1 == b.1);
                let after: Vec<&str> = items.iter().map(|i| i.1).collect();
                if before != after {
                    let (s, e) = (group[0].start_byte(), group[group.len() - 1].end_byte());
                    // The lines after the first one start with the group's indent.
                    let ls = src[..s].rfind('\n').map_or(0, |i| i + 1);
                    let indent: String = src[ls..s]
                        .chars()
                        .take_while(|c| c.is_whitespace())
                        .collect();
                    let sep = format!("{eol}{indent}");
                    edits.push(edit(s, e, after.join(&sep), edits.len()));
                }
            }
            group.clear();
        };
        for k in kids {
            let adjacent = group.last().is_some_and(|l| {
                src[l.end_byte()..k.start_byte()]
                    .chars()
                    .filter(|c| *c == '\n')
                    .count()
                    <= 1
                    && src[l.end_byte()..k.start_byte()].trim().is_empty()
            });
            if k.kind() == "use_declaration" {
                if !group.is_empty() && !adjacent {
                    flush(&mut group, &mut edits);
                }
                group.push(k);
            } else {
                flush(&mut group, &mut edits);
            }
        }
        flush(&mut group, &mut edits);
    }
    Ok(edits)
}

/// The sort key of a `use`: the path without `pub` and the semicolon;
/// `std`, `core`, `alloc` first, `crate`, `self`, `super` last.
fn use_key(decl: &str) -> String {
    let mut s = decl.trim().trim_end_matches(';').trim();
    if let Some(r) = s.strip_prefix("pub") {
        // `pub(crate) use`, `pub use`.
        let r = r.trim_start();
        let r = if r.starts_with('(') {
            r.split_once(')').map_or(r, |x| x.1)
        } else {
            r
        };
        s = r.trim_start();
    }
    let s = s.strip_prefix("use").unwrap_or(s).trim();
    let first = s.split(['{', ' ']).next().unwrap_or("");
    let first = first.split("::").next().unwrap_or("");
    let rank = match first {
        "std" | "core" | "alloc" => 0,
        "crate" | "self" | "super" => 2,
        _ => 1,
    };
    format!("{rank}{}", s.to_lowercase())
}

// ---- organize imports: Python -----------------------------------------------------------------

/// Sorts and de-duplicates the plain `import x` / `from x import y` lines
/// at the top of a Python file, a group (lines up to a blank line) at a
/// time; `from __future__` stays first.  Lines it cannot reorder safely
/// (parenthesized or continued imports, a `;`) end the block.
pub fn organize_python_imports(src: &str) -> Result<Vec<ByteEdit>, String> {
    let eol = textpos::detect_eol(src);
    // (byte start, byte end, text) of each line, without the line break.
    let idx = LineIndex::new(src);
    let n = idx.line_count();
    let line = |i: usize| {
        let (s, e) = idx.line_range(i);
        (s, e, &src[s..e])
    };
    let mut i = 0;
    // Shebang, encoding line, comments, blank lines.
    while i < n {
        let t = line(i).2.trim();
        if t.is_empty() || t.starts_with('#') {
            i += 1;
        } else {
            break;
        }
    }
    // A module docstring.
    if i < n {
        let t = line(i).2.trim_start();
        for q in ["\"\"\"", "'''"] {
            if let Some(rest) = t.strip_prefix(q) {
                if rest.contains(q) {
                    i += 1;
                } else {
                    i += 1;
                    while i < n && !line(i).2.contains(q) {
                        i += 1;
                    }
                    i += 1;
                }
                break;
            }
        }
    }
    let mut edits = Vec::new();
    let mut group: Vec<(usize, usize, String)> = Vec::new();
    let flush = |group: &mut Vec<(usize, usize, String)>, edits: &mut Vec<ByteEdit>| {
        if group.len() > 1 {
            let before: Vec<&str> = group.iter().map(|g| g.2.as_str()).collect();
            let mut items: Vec<(String, &str)> =
                group.iter().map(|g| (py_key(&g.2), g.2.as_str())).collect();
            items.sort_by(|a, b| a.0.cmp(&b.0));
            items.dedup_by(|a, b| a.1 == b.1);
            let after: Vec<&str> = items.iter().map(|i| i.1).collect();
            if before != after {
                edits.push(edit(
                    group[0].0,
                    group[group.len() - 1].1,
                    after.join(eol),
                    edits.len(),
                ));
            }
        }
        group.clear();
    };
    while i < n {
        let (s, e, l) = line(i);
        let t = l.trim_end();
        if t.trim().is_empty() {
            flush(&mut group, &mut edits);
        } else if (t.starts_with("import ") || t.starts_with("from "))
            && !t.contains(['(', '\\', ';'])
            && (t.starts_with("import ") || t.contains(" import "))
        {
            group.push((s, e, t.to_string()));
            // Trailing white space stays out of the edit: the group ends at the text's end.
            if let Some(g) = group.last_mut() {
                g.1 = s + t.len();
            }
        } else {
            break;
        }
        i += 1;
    }
    flush(&mut group, &mut edits);
    Ok(edits)
}

fn py_key(line: &str) -> String {
    let code = line.split('#').next().unwrap_or(line).trim();
    let future = code.starts_with("from __future__");
    let is_from = code.starts_with("from ");
    let module = code.split_whitespace().nth(1).unwrap_or("").to_lowercase();
    format!(
        "{}{}{module} {code}",
        if future { 0 } else { 1 },
        if is_from { 1 } else { 0 }
    )
}

// ---- extract / inline variable: Rust ---------------------------------------------------------

fn has_effects(n: Node) -> bool {
    if matches!(
        n.kind(),
        "call_expression"
            | "macro_invocation"
            | "await_expression"
            | "assignment_expression"
            | "compound_assignment_expr"
            | "try_expression"
            | "yield_expression"
            | "unsafe_block"
            | "closure_expression"
    ) {
        return true;
    }
    let mut c = n.walk();
    n.children(&mut c).any(has_effects)
}

fn is_literal_only(n: Node) -> bool {
    match n.kind() {
        "integer_literal" | "float_literal" | "string_literal" | "raw_string_literal"
        | "char_literal" | "boolean_literal" => true,
        "unary_expression"
        | "binary_expression"
        | "parenthesized_expression"
        | "tuple_expression"
        | "array_expression" => {
            let mut c = n.walk();
            n.named_children(&mut c)
                .all(|k| is_literal_only(k) || k.kind().ends_with("comment"))
        }
        _ => false,
    }
}

/// Whether the value of `n` can move to the front of the statement
/// `stop` (or the statement can move to where `n` is) with the same
/// meaning: every construct between them evaluates its parts once and
/// unconditionally, and nothing evaluated before `n` has an effect.
fn straight_line(src: &str, n: Node, stop: Node) -> Result<(), String> {
    let mut cur = n;
    while cur.id() != stop.id() {
        let Some(p) = cur.parent() else {
            return Err("outside a statement".into());
        };
        match p.kind() {
            "arguments"
            | "call_expression"
            | "unary_expression"
            | "parenthesized_expression"
            | "tuple_expression"
            | "array_expression"
            | "field_initializer_list"
            | "field_initializer"
            | "struct_expression"
            | "type_cast_expression"
            | "range_expression"
            | "await_expression"
            | "try_expression"
            | "return_expression"
            | "reference_expression"
            | "expression_statement"
            | "index_expression"
            | "field_expression" => {}
            "binary_expression" => {
                let op = p
                    .child_by_field_name("operator")
                    .map(|o| text(src, o))
                    .unwrap_or("");
                if (op == "&&" || op == "||")
                    && p.child_by_field_name("left")
                        .is_some_and(|l| l.id() != cur.id())
                {
                    return Err("it is evaluated only conditionally (right of && or ||)".into());
                }
            }
            "let_declaration" | "assignment_expression" | "compound_assignment_expr" => {
                let side = if p.kind() == "let_declaration" {
                    "value"
                } else {
                    "right"
                };
                if p.child_by_field_name(side)
                    .is_none_or(|v| v.id() != cur.id())
                {
                    return Err("it is not on the right of the binding".into());
                }
            }
            "if_expression" => {
                if p.child_by_field_name("condition")
                    .is_none_or(|v| v.id() != cur.id())
                {
                    return Err("it is in a branch that runs only sometimes".into());
                }
            }
            "match_expression" => {
                if p.child_by_field_name("value")
                    .is_none_or(|v| v.id() != cur.id())
                {
                    return Err("it is in a match arm that runs only sometimes".into());
                }
            }
            other => {
                return Err(format!(
                    "it is inside a {} (evaluated conditionally, repeatedly or by a macro)",
                    other.replace('_', " ")
                ));
            }
        }
        // Parts evaluated before `n` must be free of effects.
        let mut c = p.walk();
        for sib in p.children(&mut c) {
            if sib.end_byte() <= cur.start_byte() && has_effects(sib) {
                return Err("something with an effect is evaluated before it; moving it would change the order".into());
            }
        }
        cur = p;
    }
    Ok(())
}

/// The statement of a block that holds `n`.
fn statement_of(n: Node) -> Option<Node> {
    let mut cur = n;
    loop {
        let p = cur.parent()?;
        if p.kind() == "block" {
            return Some(cur);
        }
        cur = p;
    }
}

fn enclosing_scope<'t>(n: Node<'t>) -> Node<'t> {
    let mut cur = n;
    let mut found = None;
    while let Some(p) = cur.parent() {
        if matches!(p.kind(), "function_item" | "closure_expression") {
            found = Some(p);
            if p.kind() == "function_item" {
                break;
            }
        }
        cur = p;
    }
    found.unwrap_or_else(|| {
        let mut r = n;
        while let Some(p) = r.parent() {
            r = p;
        }
        r
    })
}

fn identifier_used(src: &str, scope: Node, name: &str) -> bool {
    let mut stack = vec![scope];
    while let Some(n) = stack.pop() {
        if n.kind() == "identifier" && text(src, n) == name {
            return true;
        }
        let mut c = n.walk();
        stack.extend(n.children(&mut c));
    }
    false
}

/// The line break and indentation of the line holding byte `at`, and
/// whether `at` is the first thing on it.
fn line_info(src: &str, at: usize) -> (usize, String, bool) {
    let ls = src[..at].rfind('\n').map_or(0, |i| i + 1);
    let indent: String = src[ls..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let first = src[ls..at].trim().is_empty();
    (ls, indent, first)
}

/// `let name = <selection>;` before the statement and `name` in its place.
pub fn extract_variable_rust(
    src: &str,
    sel_start: usize,
    sel_end: usize,
    name: &str,
) -> Result<Vec<ByteEdit>, String> {
    if !valid_ident(name) {
        return Err(format!("\"{name}\" is not a valid variable name"));
    }
    // The selection without surrounding white space (made from the caret backwards, it ends first).
    let (sel_start, sel_end) = (sel_start.min(sel_end), sel_start.max(sel_end));
    let raw = src
        .get(sel_start..sel_end)
        .ok_or("select the expression to extract")?;
    let s = sel_start + (raw.len() - raw.trim_start().len());
    let e = sel_end - (raw.len() - raw.trim_end().len());
    if s >= e {
        return Err("select the expression to extract".into());
    }
    let tree = parse_rust(src)?;
    let root = tree.root_node();
    if root.has_error() {
        return Err("the file has syntax errors; fix them first".into());
    }
    let node = root
        .descendant_for_byte_range(s, e)
        .ok_or("select the expression to extract")?;
    if node.start_byte() != s || node.end_byte() != e {
        return Err("the selection is not one whole expression".into());
    }
    let allowed = match node.kind() {
        "integer_literal"
        | "float_literal"
        | "string_literal"
        | "raw_string_literal"
        | "char_literal"
        | "boolean_literal"
        | "call_expression"
        | "binary_expression"
        | "macro_invocation"
        | "struct_expression"
        | "tuple_expression"
        | "array_expression"
        | "range_expression"
        | "type_cast_expression"
        | "parenthesized_expression"
        | "await_expression"
        | "try_expression" => true,
        "unary_expression" => !text(src, node).starts_with('*'),
        _ => false,
    };
    if !allowed {
        return Err(format!(
            "a {} is not extracted (it may be a place that moves or borrows, or has no value of its own)",
            node.kind().replace('_', " ")
        ));
    }
    let stmt = statement_of(node).ok_or("the expression is not inside a function body")?;
    straight_line(src, node, stmt)?;
    if identifier_used(src, enclosing_scope(node), name) {
        return Err(format!(
            "\"{name}\" is already used here; choose another name"
        ));
    }
    let eol = textpos::detect_eol(src);
    let value = text(src, node);
    let (ls, indent, first) = line_info(src, stmt.start_byte());
    let decl_at = if first { ls } else { stmt.start_byte() };
    let decl = if first {
        format!("{indent}let {name} = {value};{eol}")
    } else {
        format!("let {name} = {value}; ")
    };
    Ok(vec![edit(decl_at, decl_at, decl, 0), edit(s, e, name, 1)])
}

/// Replaces the uses of the immutable `let` the caret is on (or uses) by
/// its value and removes the `let`.
pub fn inline_variable_rust(src: &str, caret: usize) -> Result<Vec<ByteEdit>, String> {
    let tree = parse_rust(src)?;
    let root = tree.root_node();
    if root.has_error() {
        return Err("the file has syntax errors; fix them first".into());
    }
    let at = [caret, caret.saturating_sub(1)]
        .into_iter()
        .filter_map(|c| root.descendant_for_byte_range(c, c))
        .find(|n| n.kind() == "identifier");
    let id = at.ok_or("put the caret on a variable")?;
    let name = text(src, id);
    // The declaration: the caret is on it, or the nearest `let name` before a use.
    let decl = {
        let on_decl = id.parent().filter(|p| {
            p.kind() == "let_declaration"
                && p.child_by_field_name("pattern")
                    .is_some_and(|x| x.id() == id.id())
        });
        match on_decl {
            Some(d) => d,
            None => {
                let mut found = None;
                let mut cur = id;
                'up: while let Some(p) = cur.parent() {
                    if p.kind() == "block" {
                        let mut c = p.walk();
                        let kids: Vec<Node> = p.named_children(&mut c).collect();
                        for k in kids.into_iter().rev() {
                            if k.end_byte() <= cur.start_byte()
                                && k.kind() == "let_declaration"
                                && k.child_by_field_name("pattern").is_some_and(|x| {
                                    x.kind() == "identifier" && text(src, x) == name
                                })
                            {
                                found = Some(k);
                                break 'up;
                            }
                        }
                    }
                    cur = p;
                }
                found.ok_or("no `let` of this variable in the function")?
            }
        }
    };
    let pat = decl
        .child_by_field_name("pattern")
        .ok_or("not a simple variable")?;
    if pat.kind() != "identifier" {
        return Err("only a variable bound by a plain `let name = value;` is inlined".into());
    }
    {
        let mut c = decl.walk();
        if decl
            .children(&mut c)
            .any(|k| k.kind() == "mutable_specifier")
        {
            return Err("the variable is mutable".into());
        }
    }
    if decl.child_by_field_name("type").is_some() {
        return Err(
            "the variable has a type annotation (inlining could change the inferred type)".into(),
        );
    }
    if decl.child_by_field_name("alternative").is_some() {
        return Err("a let-else is not inlined".into());
    }
    let value = decl
        .child_by_field_name("value")
        .ok_or("the variable has no value")?;
    let block = decl
        .parent()
        .filter(|b| b.kind() == "block")
        .ok_or("the `let` is not in a block")?;
    // Every use after the declaration.
    let mut uses: Vec<Node> = Vec::new();
    let mut stack = vec![block];
    while let Some(n) = stack.pop() {
        if n.kind() == "identifier" && text(src, n) == name && n.start_byte() >= decl.end_byte() {
            uses.push(n);
            continue;
        }
        if matches!(n.kind(), "shorthand_field_initializer")
            && text(src, n) == name
            && n.start_byte() >= decl.end_byte()
        {
            return Err("it is used as a struct field shorthand".into());
        }
        if n.kind() == "token_tree"
            && n.start_byte() >= decl.end_byte()
            && src[n.start_byte()..n.end_byte()].contains(name)
        {
            // Only a word match matters.
            let t = text(src, n);
            let word = |i: usize| {
                let before = t[..i]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
                let after = t[i + name.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
                before && after
            };
            if t.match_indices(name).any(|(i, _)| word(i)) {
                return Err("it is used inside a macro call".into());
            }
        }
        let mut c = n.walk();
        stack.extend(n.children(&mut c));
    }
    uses.sort_by_key(|n| n.start_byte());
    if uses.is_empty() {
        return Err("the variable is never used; use Safe Delete instead".into());
    }
    for u in &uses {
        let mut cur = *u;
        while let Some(p) = cur.parent() {
            let k = p.kind();
            let in_pattern = |field: &str| {
                p.child_by_field_name(field).is_some_and(|x| {
                    x.start_byte() <= u.start_byte() && u.end_byte() <= x.end_byte()
                })
            };
            if k.ends_with("_pattern")
                || matches!(
                    k,
                    "parameter"
                        | "parameters"
                        | "closure_parameters"
                        | "scoped_identifier"
                        | "token_tree"
                )
                || (k == "let_declaration" && in_pattern("pattern"))
                || (matches!(k, "for_expression") && in_pattern("pattern"))
                || (k == "let_condition" && in_pattern("pattern"))
            {
                return Err(format!(
                    "the name is bound again or used as a path at line {} ({})",
                    src[..u.start_byte()].matches('\n').count() + 1,
                    k.replace('_', " ")
                ));
            }
            if p.id() == block.id() {
                break;
            }
            cur = p;
        }
    }
    let pure = is_literal_only(value);
    if !pure {
        if uses.len() != 1 {
            return Err(format!(
                "its value is computed from other things and the variable is used {} times; inlining would compute it each time",
                uses.len()
            ));
        }
        let u = uses[0];
        // The next statement after the declaration holds the only use.
        let mut c = block.walk();
        let kids: Vec<Node> = block
            .named_children(&mut c)
            .filter(|k| !k.kind().ends_with("comment"))
            .collect();
        let i = kids
            .iter()
            .position(|k| k.id() == decl.id())
            .ok_or("declaration not found")?;
        let next = kids.get(i + 1).ok_or("nothing follows the declaration")?;
        if !(next.start_byte() <= u.start_byte() && u.end_byte() <= next.end_byte()) {
            return Err("the use is not in the statement right after the declaration; moving the value would change the order of evaluation".into());
        }
        straight_line(src, u, *next)?;
    } else {
        for u in &uses {
            // A literal can be anywhere, but not in a position that needs a place.
            if u.parent().is_some_and(|p| {
                (p.kind() == "reference_expression" && text(src, p).starts_with("&mut"))
                    || (p.kind() == "assignment_expression"
                        || p.kind() == "compound_assignment_expr")
                        && p.child_by_field_name("left")
                            .is_some_and(|l| l.id() == u.id())
            }) {
                return Err("it is assigned to or borrowed mutably".into());
            }
        }
    }
    let vt = text(src, value);
    let atomic = matches!(
        value.kind(),
        "identifier"
            | "scoped_identifier"
            | "integer_literal"
            | "float_literal"
            | "string_literal"
            | "raw_string_literal"
            | "char_literal"
            | "boolean_literal"
            | "call_expression"
            | "field_expression"
            | "index_expression"
            | "parenthesized_expression"
            | "macro_invocation"
            | "tuple_expression"
            | "array_expression"
    );
    let mut edits = Vec::new();
    for (i, u) in uses.iter().enumerate() {
        let r = if atomic {
            vt.to_string()
        } else {
            format!("({vt})")
        };
        edits.push(edit(u.start_byte(), u.end_byte(), r, i));
    }
    // The declaration's line goes when it is alone on it.
    let (mut ds, mut de) = (decl.start_byte(), decl.end_byte());
    let ls = src[..ds].rfind('\n').map_or(0, |i| i + 1);
    let le = src[de..].find('\n').map_or(src.len(), |i| de + i + 1);
    if src[ls..ds].trim().is_empty() && src[de..le].trim().is_empty() {
        ds = ls;
        de = le;
    }
    edits.push(edit(ds, de, "", uses.len()));
    Ok(edits)
}

// ---- safe delete ------------------------------------------------------------------------------------

/// What a safe delete found.
#[derive(Clone, Debug, PartialEq)]
pub enum SafeDelete {
    /// Nothing else uses it: the edit that removes the declaration.
    Delete(lt::TextEdit),
    /// These places still use it.
    Blocked(Vec<lt::Location>),
}

fn contains(outer: &lt::Range, inner: &lt::Range) -> bool {
    (outer.start.line, outer.start.character) <= (inner.start.line, inner.start.character)
        && (inner.end.line, inner.end.character) <= (outer.end.line, outer.end.character)
}

/// Deletes the declaration at `decl` (in `src`, the file `uri`) when the
/// server's `refs` (references with the declaration included) show no use
/// outside it.  `Err` when the references do not even contain the
/// declaration (the server did not find the symbol): that proves nothing.
pub fn safe_delete(
    src: &str,
    uri: &lt::Uri,
    decl: lt::Range,
    refs: &[lt::Location],
    enc: Encoding,
) -> Result<SafeDelete, String> {
    let inside = |l: &lt::Location| l.uri == *uri && contains(&decl, &l.range);
    if !refs.iter().any(inside) {
        return Err("the server did not report the declaration among the references, so the usages cannot be trusted".into());
    }
    let used: Vec<lt::Location> = refs.iter().filter(|l| !inside(l)).cloned().collect();
    if !used.is_empty() {
        return Ok(SafeDelete::Blocked(used));
    }
    let idx = LineIndex::new(src);
    let mut s = idx
        .offset(src, decl.start, enc)
        .map_err(|e| e.to_string())?;
    let mut e = idx.offset(src, decl.end, enc).map_err(|e| e.to_string())?;
    // Whole lines when the declaration is alone on them.
    let ls = src[..s].rfind('\n').map_or(0, |i| i + 1);
    let le = src[e..].find('\n').map_or(src.len(), |i| e + i + 1);
    if src[ls..s].trim().is_empty() && src[e..le].trim().is_empty() {
        s = ls;
        e = le;
    }
    let range = lt::Range {
        start: idx.position(src, s, enc),
        end: idx.position(src, e, enc),
    };
    Ok(SafeDelete::Delete(lt::TextEdit {
        range,
        new_text: String::new(),
    }))
}
