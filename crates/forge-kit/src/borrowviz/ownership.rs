//! The ownership view's analysis.  **Approximate**: it reads the syntax tree (tree-sitter) and the type facts
//! rust-analyzer already sent; it is not the borrow checker.  A binding is live from its declaration to its last use
//! (over the loops that use it); `Copy`-ness comes from the annotation, a type hint, a literal or a reference.

use std::collections::HashSet;
use std::sync::OnceLock;

use regex::Regex;
use tree_sitter::{Node, Parser, Point};

use super::facts::{FACT_CONSUMING, FACT_MUTABLE, FACT_REFERENCE, TypeFacts};
use crate::lsp::{CharPos, CharRange};

/// Whether a binding's type is `Copy` (`Unknown` is treated as not `Copy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Copyness {
    Copy,
    NotCopy,
    Unknown,
}

/// What an ownership mark says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnKind {
    Live,
    Moved,
    BorrowShared,
    BorrowMut,
    PossibleConflict,
}

/// A range of the view with its hover note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnMark {
    pub range: CharRange,
    pub kind: OwnKind,
    pub note: String,
}

/// A local binding: where it is declared and used, its type's `Copy`-ness, and its marks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingView {
    pub name: String,
    pub decl: CharRange,
    pub uses: Vec<CharRange>,
    pub copy: Copyness,
    pub marks: Vec<OwnMark>,
}

/// Every local binding of one function.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FnOwnership {
    pub fn_range: CharRange,
    pub bindings: Vec<BindingView>,
}

/// How much is analyzed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub max_fn_lines: usize,
    pub max_file_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_fn_lines: 300,
            max_file_bytes: 512 * 1024,
        }
    }
}

/// What an analysis found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    NotInFunction,
    TooLarge {
        what: &'static str,
        size: usize,
        limit: usize,
    },
    Analyzed(FnOwnership),
}

/// Positions in chars from tree-sitter's byte points.
struct Lines<'a>(Vec<&'a str>);

impl Lines<'_> {
    fn pos(&self, p: Point) -> CharPos {
        let line = self.0.get(p.row).copied().unwrap_or("");
        let col = line
            .get(..p.column.min(line.len()))
            .map_or(p.column, |s| s.chars().count());
        CharPos::new(p.row as u32, col as u32)
    }
    fn range(&self, n: Node) -> CharRange {
        CharRange::new(self.pos(n.start_position()), self.pos(n.end_position()))
    }
}

fn holds(r: CharRange, p: CharPos) -> bool {
    r.start <= p && p <= r.end
}

/// How a use touches its binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UseKind {
    Shared,
    /// A by-value context: a move unless the type is `Copy`.
    ByValue,
    /// A by-value coercion site (an argument, a field initializer, a typed `let`): a `&mut` is reborrowed there.
    Coerced,
    /// A consuming method (`into_iter`): a move.
    Consume,
    BorrowShared,
    BorrowMut,
    Reassign,
    /// `x += e`.
    MutUse,
    /// Inside a macro invocation (or a format string): a shared use, approximately.
    Macro,
}

/// Where control goes after a use whose block ends in `return`, `break` or `continue`.
#[derive(Clone, Copy)]
struct Exit {
    /// The positions it skips (from the block's end).
    skip: (CharPos, CharPos),
    /// It leaves the loop the use is in (no next iteration).
    leaves_loop: bool,
}

/// A use of a binding.
struct UseRec {
    range: CharRange,
    kind: UseKind,
    /// The end of the statement holding it (where a temporary borrow ends).
    stmt_end: CharPos,
    /// The outermost loop around it that started after the declaration.
    outer_loop: Option<CharRange>,
    /// `let r = &x`: the binding `r` that holds this borrow.
    bound_ref: Option<usize>,
    /// A method call's `&mut` autoref is two-phase: it activates after the arguments (which may read the value).
    activates_at: Option<CharPos>,
    /// The `if`/`match` branches around it: (the construct's start, the branch's index).
    branch: Vec<(CharPos, usize)>,
    exit: Option<Exit>,
}

/// A binding while the function is walked.
struct Binding {
    name: String,
    decl: CharRange,
    ty: Option<String>,
    literal: bool,
    uses: Vec<UseRec>,
    live_end: CharPos,
}

struct Walk<'a> {
    src: &'a str,
    lines: &'a Lines<'a>,
    facts: &'a TypeFacts,
    /// The borrow `&x` just recorded as a `let` initializer: (binding, use), linked to the `let`'s binding.
    last_borrow: Option<(usize, usize)>,
    scopes: Vec<Vec<(String, usize)>>,
    binds: Vec<Binding>,
    /// The loops around the node being walked (outermost first).
    loops: Vec<CharRange>,
    /// The `if`/`match` branches around the node being walked (outermost first).
    branches: Vec<(CharPos, usize)>,
}

/// The macros whose first string literal is a format string (`{name}` uses `name`).
const FORMAT_MACROS: &[&str] = &[
    "print",
    "println",
    "eprint",
    "eprintln",
    "format",
    "write",
    "writeln",
    "panic",
    "assert",
    "assert_eq",
    "debug_assert",
];

/// `p` moved over `s` (lines and chars).
fn advance(mut p: CharPos, s: &str) -> CharPos {
    for c in s.chars() {
        if c == '\n' {
            p = CharPos::new(p.line + 1, 0);
        } else {
            p.col += 1;
        }
    }
    p
}

const LITERALS: &[&str] = &[
    "integer_literal",
    "float_literal",
    "boolean_literal",
    "char_literal",
    "string_literal",
];

impl<'a> Walk<'a> {
    fn text(&self, n: Node) -> &'a str {
        &self.src[n.byte_range()]
    }

    fn kids<'t>(n: Node<'t>) -> Vec<Node<'t>> {
        let mut c = n.walk();
        n.named_children(&mut c).collect()
    }

    fn scoped(&mut self, f: impl FnOnce(&mut Self)) {
        self.scopes.push(Vec::new());
        f(self);
        self.scopes.pop();
    }

    /// Declares the bindings of a pattern; `ty` and `literal` apply when the pattern is one identifier.
    fn declare(&mut self, pattern: Node, ty: Option<String>, literal: bool) {
        let single = matches!(pattern.kind(), "identifier")
            || (pattern.kind() == "mut_pattern"
                && Self::kids(pattern).iter().any(|k| k.kind() == "identifier"));
        let (ty, literal) = if single { (ty, literal) } else { (None, false) };
        let mut found = Vec::new();
        self.pattern_names(pattern, &mut found);
        for n in found {
            let name = self.text(n).to_string();
            let decl = self.lines.range(n);
            self.binds.push(Binding {
                name: name.clone(),
                decl,
                ty: ty.clone(),
                literal,
                uses: Vec::new(),
                live_end: decl.end,
            });
            let i = self.binds.len() - 1;
            if let Some(s) = self.scopes.last_mut() {
                s.push((name, i));
            }
        }
    }

    fn pattern_names<'t>(&self, n: Node<'t>, out: &mut Vec<Node<'t>>) {
        match n.kind() {
            "identifier" | "shorthand_field_identifier" => {
                let t = self.text(n);
                if t != "_" && !t.starts_with(|c: char| c.is_uppercase()) {
                    out.push(n);
                }
            }
            "scoped_identifier" | "field_identifier" | "type_identifier" => {}
            _ => {
                let skip = [
                    n.child_by_field_name("type"),
                    n.child_by_field_name("condition"),
                ];
                for k in Self::kids(n) {
                    if !skip.contains(&Some(k)) {
                        self.pattern_names(k, out);
                    }
                }
            }
        }
    }

    fn walk_opt(&mut self, n: Option<Node>) {
        if let Some(n) = n {
            self.walk(n);
        }
    }

    fn walk(&mut self, n: Node) {
        match n.kind() {
            "function_item" | "line_comment" | "block_comment" | "attribute_item" => {}
            "block" => self.scoped(|w| Self::kids(n).into_iter().for_each(|k| w.walk(k))),
            "let_declaration" => {
                self.last_borrow = None;
                self.walk_opt(n.child_by_field_name("value"));
                let borrow = self.last_borrow.take();
                self.walk_opt(n.child_by_field_name("alternative"));
                if let Some(p) = n.child_by_field_name("pattern") {
                    let ty = n
                        .child_by_field_name("type")
                        .map(|t| self.text(t).to_string());
                    let literal = n
                        .child_by_field_name("value")
                        .is_some_and(|v| LITERALS.contains(&v.kind()));
                    let single = matches!(p.kind(), "identifier" | "mut_pattern");
                    self.declare(p, ty, literal);
                    if let (Some((b, u)), true) = (borrow, single) {
                        let r = self.binds.len() - 1;
                        self.binds[b].uses[u].bound_ref = Some(r);
                    }
                }
            }
            "macro_invocation" => {
                let name = n.child_by_field_name("macro").map_or("", |m| self.text(m));
                let name = name.rsplit("::").next().unwrap_or(name);
                if FORMAT_MACROS.contains(&name) {
                    let lit = Self::kids(n)
                        .into_iter()
                        .filter(|k| k.kind() == "token_tree")
                        .flat_map(Self::kids)
                        .find(|k| k.kind() == "string_literal");
                    if let Some(lit) = lit {
                        self.format_uses(lit);
                    }
                }
                Self::kids(n).into_iter().for_each(|k| self.walk(k));
            }
            "let_condition" => {
                self.walk_opt(n.child_by_field_name("value"));
                if let Some(p) = n.child_by_field_name("pattern") {
                    self.declare(p, None, false);
                }
            }
            "closure_expression" => self.scoped(|w| {
                if let Some(ps) = n.child_by_field_name("parameters") {
                    for p in Self::kids(ps) {
                        w.parameter(p);
                    }
                }
                w.walk_opt(n.child_by_field_name("body"));
            }),
            "for_expression" => {
                self.walk_opt(n.child_by_field_name("value"));
                self.loops.push(self.lines.range(n));
                self.scoped(|w| {
                    if let Some(p) = n.child_by_field_name("pattern") {
                        w.declare(p, None, false);
                    }
                    w.walk_opt(n.child_by_field_name("body"));
                });
                self.loops.pop();
            }
            "loop_expression" | "while_expression" => {
                self.loops.push(self.lines.range(n));
                self.scoped(|w| Self::kids(n).into_iter().for_each(|k| w.walk(k)));
                self.loops.pop();
            }
            "if_expression" => self.scoped(|w| {
                let id = w.lines.pos(n.start_position());
                w.walk_opt(n.child_by_field_name("condition"));
                w.branch(id, 0, n.child_by_field_name("consequence"));
                w.branch(id, 1, n.child_by_field_name("alternative"));
            }),
            "match_expression" => {
                let id = self.lines.pos(n.start_position());
                self.walk_opt(n.child_by_field_name("value"));
                if let Some(body) = n.child_by_field_name("body") {
                    for (i, arm) in Self::kids(body).into_iter().enumerate() {
                        self.branch(id, i, Some(arm));
                    }
                }
            }
            "match_arm" => self.scoped(|w| {
                if let Some(p) = n.child_by_field_name("pattern") {
                    w.declare(p, None, false);
                    w.walk_opt(p.child_by_field_name("condition"));
                }
                w.walk_opt(n.child_by_field_name("value"));
            }),
            "identifier" => self.use_of(n),
            _ => Self::kids(n).into_iter().for_each(|k| self.walk(k)),
        }
    }

    fn branch(&mut self, id: CharPos, arm: usize, n: Option<Node>) {
        self.branches.push((id, arm));
        self.walk_opt(n);
        self.branches.pop();
    }

    fn parameter(&mut self, p: Node) {
        if p.kind() == "parameter" {
            let ty = p
                .child_by_field_name("type")
                .map(|t| self.text(t).to_string());
            if let Some(pat) = p.child_by_field_name("pattern") {
                self.declare(pat, ty, false);
            }
        } else if p.kind() != "self_parameter" {
            self.declare(p, None, false);
        }
    }

    /// An identifier that names a local: field names, path segments, method and macro names are not uses.
    fn use_of(&mut self, n: Node) {
        if let Some(parent) = n.parent() {
            let name_of = |f: &str| parent.child_by_field_name(f) == Some(n);
            match parent.kind() {
                "scoped_identifier" | "scoped_type_identifier" | "label" | "lifetime" => return,
                "macro_invocation" if name_of("macro") => return,
                _ => {}
            }
        }
        let kind = self.kind_of(n);
        let is_let_borrow = matches!(kind, UseKind::BorrowShared | UseKind::BorrowMut)
            && n.parent()
                .and_then(|r| r.parent().map(|l| (r, l)))
                .is_some_and(|(r, l)| {
                    l.kind() == "let_declaration" && l.child_by_field_name("value") == Some(r)
                });
        let name = self.text(n);
        let Some((b, u)) = self.record(name, self.lines.range(n), kind, n) else {
            return;
        };
        if is_let_borrow {
            self.last_borrow = Some((b, u));
        }
        if kind == UseKind::BorrowMut {
            self.binds[b].uses[u].activates_at = self.two_phase_end(n);
        }
    }

    /// `x.m(args)` with a `&mut self` method: the end of `args`, where the borrow of `x` activates.
    fn two_phase_end(&self, n: Node) -> Option<CharPos> {
        let field = n.parent().filter(|p| p.kind() == "field_expression")?;
        let call = field.parent().filter(|c| c.kind() == "call_expression")?;
        let args = call.child_by_field_name("arguments")?;
        (call.child_by_field_name("function") == Some(field))
            .then(|| self.lines.pos(args.end_position()))
    }

    /// Where control goes when the innermost block around `n` ends, after `n`, in `return`, `break` or `continue`.
    fn exit(&self, n: Node, outer_loop: Option<CharRange>) -> Option<Exit> {
        let mut up = n.parent();
        while let Some(b) = up.filter(|b| b.kind() != "block") {
            if matches!(b.kind(), "closure_expression" | "function_item") {
                return None;
            }
            up = b.parent();
        }
        let block = up?;
        let jump = Self::kids(block)
            .into_iter()
            .filter(|k| k.end_byte() >= n.end_byte())
            .find_map(|k| {
                let e = if k.kind() == "expression_statement" {
                    k.named_child(0)?
                } else {
                    k
                };
                matches!(
                    e.kind(),
                    "return_expression" | "break_expression" | "continue_expression"
                )
                .then(|| e.kind())
            })?;
        let end = self.lines.pos(block.end_position());
        if jump == "return_expression" {
            return Some(Exit {
                skip: (end, CharPos::new(u32::MAX, u32::MAX)),
                leaves_loop: true,
            });
        }
        let innermost = *self.loops.last()?;
        Some(Exit {
            skip: (end, innermost.end),
            leaves_loop: jump == "break_expression" && Some(innermost) == outer_loop,
        })
    }

    /// The `{name}` placeholders of a format string are uses of `name`, ranged over the name inside the string.
    fn format_uses(&mut self, lit: Node) {
        static PLACEHOLDER: OnceLock<Regex> = OnceLock::new();
        let re = PLACEHOLDER.get_or_init(|| {
            Regex::new(r"\{\{|\{([A-Za-z_][A-Za-z0-9_]*)(?::[^}]*)?\}").expect("a valid pattern")
        });
        let text = self.text(lit);
        let base = self.lines.pos(lit.start_position());
        for c in re.captures_iter(text) {
            let Some(m) = c.get(1) else {
                continue;
            };
            let start = advance(base, &text[..m.start()]);
            let end = advance(start, m.as_str());
            self.record(m.as_str(), CharRange::new(start, end), UseKind::Macro, lit);
        }
    }

    /// Records a use (at node `at`) of the binding `name` resolves to: `(binding, use)` indices, `None` when it names
    /// no local.
    fn record(
        &mut self,
        name: &str,
        r: CharRange,
        kind: UseKind,
        at: Node,
    ) -> Option<(usize, usize)> {
        let i = self
            .scopes
            .iter()
            .rev()
            .find_map(|s| s.iter().rev().find(|(m, _)| m == name).map(|(_, i)| *i))?;
        let decl = self.binds[i].decl.start;
        let outer_loop = self.loops.iter().find(|l| l.start > decl).copied();
        // A use inside a loop that started after the declaration keeps the value live to the loop's end.
        let end = outer_loop.map_or(r.end, |l| l.end.max(r.end));
        let rec = UseRec {
            range: r,
            kind,
            stmt_end: self.statement_end(at),
            outer_loop,
            bound_ref: None,
            activates_at: None,
            branch: self.branches.clone(),
            exit: self.exit(at, outer_loop),
        };
        let b = &mut self.binds[i];
        b.uses.push(rec);
        b.live_end = b.live_end.max(end);
        Some((i, b.uses.len() - 1))
    }

    /// How the use `n` touches its binding, from where it stands.
    fn kind_of(&self, n: Node) -> UseKind {
        let Some(p) = n.parent() else {
            return UseKind::Shared;
        };
        let is = |f: &str| p.child_by_field_name(f) == Some(n);
        match p.kind() {
            "token_tree" => UseKind::Macro,
            "reference_expression" => {
                let mut c = p.walk();
                if p.children(&mut c).any(|k| k.kind() == "mutable_specifier") {
                    UseKind::BorrowMut
                } else {
                    UseKind::BorrowShared
                }
            }
            "field_expression" if is("value") => match p.parent() {
                Some(g)
                    if g.kind() == "call_expression"
                        && g.child_by_field_name("function") == Some(p) =>
                {
                    let flags = p.child_by_field_name("field").map_or(0, |m| {
                        self.facts.flags_at(self.lines.pos(m.start_position()))
                    });
                    if flags & FACT_MUTABLE != 0 {
                        UseKind::BorrowMut
                    } else if flags & FACT_CONSUMING != 0 {
                        UseKind::Consume
                    } else {
                        UseKind::Shared
                    }
                }
                _ => UseKind::Shared,
            },
            "assignment_expression" if is("left") => UseKind::Reassign,
            "compound_assignment_expr" if is("left") => UseKind::MutUse,
            "arguments" | "field_initializer" | "shorthand_field_initializer" => UseKind::Coerced,
            "let_declaration" if p.child_by_field_name("type").is_some() => UseKind::Coerced,
            "let_declaration"
            | "return_expression"
            | "array_expression"
            | "tuple_expression"
            | "assignment_expression"
            | "compound_assignment_expr" => UseKind::ByValue,
            "block" if Self::kids(p).last() == Some(&n) => UseKind::ByValue,
            _ => UseKind::Shared,
        }
    }

    /// The end of the statement holding `n` (its own end outside one); in the head of an `if`, `while` or `match` the
    /// end of the head, so a temporary there does not cover the body.
    fn statement_end(&self, n: Node) -> CharPos {
        let mut cur = n;
        while let Some(p) = cur.parent() {
            let head = match p.kind() {
                "if_expression" | "while_expression" => p.child_by_field_name("condition"),
                "match_expression" => p.child_by_field_name("value"),
                _ => None,
            };
            if head == Some(cur) {
                return self.lines.pos(cur.end_position());
            }
            if matches!(p.kind(), "expression_statement" | "let_declaration") {
                return self.lines.pos(p.end_position());
            }
            if p.kind() == "block" {
                break;
            }
            cur = p;
        }
        self.lines.pos(n.end_position())
    }
}

/// `a` and `b` are in different branches of one `if` or `match`.
fn exclusive(a: &UseRec, b: &UseRec) -> bool {
    a.branch
        .iter()
        .any(|(id, i)| b.branch.iter().any(|(j, k)| id == j && i != k))
}

/// After the move `m`, control can reach the use `v`.
fn reaches(m: &UseRec, v: &UseRec) -> bool {
    !exclusive(m, v)
        && !m
            .exit
            .is_some_and(|e| e.skip.0 <= v.range.start && v.range.start < e.skip.1)
}

/// The marks of one binding: live range, moves, borrow regions and possible conflicts (all approximate); a `reborrow`
/// binding (a `&mut`) is not moved at a coercion site.
fn binding_marks(
    name: &str,
    copy: Copyness,
    reborrow: bool,
    decl: CharRange,
    live_end: CharPos,
    uses: &[UseRec],
    last_end: &[CharPos],
) -> Vec<OwnMark> {
    let mut marks = Vec::new();
    if live_end > decl.end {
        marks.push(OwnMark {
            range: CharRange::new(decl.end, live_end),
            kind: OwnKind::Live,
            note: format!("`{name}` is live here (from its declaration to its last use)"),
        });
    }
    let moves = |u: &UseRec| match u.kind {
        UseKind::Consume => true,
        UseKind::ByValue => copy != Copyness::Copy,
        UseKind::Coerced => copy != Copyness::Copy && !reborrow,
        _ => false,
    };
    let changes = |v: &UseRec| {
        matches!(
            v.kind,
            UseKind::BorrowMut | UseKind::Reassign | UseKind::MutUse
        ) || moves(v)
    };
    let conflict = |u: &UseRec, note: String| OwnMark {
        range: u.range,
        kind: OwnKind::PossibleConflict,
        note: if u.kind == UseKind::Macro {
            format!("{note} (inside a macro: approximate)")
        } else {
            note
        },
    };
    let mut moved: Vec<&UseRec> = Vec::new();
    for u in uses {
        if u.kind == UseKind::Reassign {
            moved.clear();
            continue;
        }
        if let Some(m) = moved.iter().rev().find(|m| reaches(m, u)) {
            let line = m.range.start.line + 1;
            marks.push(conflict(
                u,
                format!("possible use after move: `{name}` was moved at line {line}"),
            ));
        }
        if moves(u) {
            let suffix = if copy == Copyness::Unknown {
                " (its type is not known to be Copy)"
            } else {
                ""
            };
            marks.push(OwnMark {
                range: u.range,
                kind: OwnKind::Moved,
                note: format!("`{name}` moved here{suffix}"),
            });
            if let Some(lp) = u
                .outer_loop
                .filter(|_| !u.exit.is_some_and(|e| e.leaves_loop))
            {
                let reassigned = uses.iter().any(|v| {
                    v.kind == UseKind::Reassign
                        && v.range.start > u.range.end
                        && v.range.start < lp.end
                });
                if !reassigned {
                    marks.push(conflict(
                        u,
                        "possible move in an earlier iteration of the loop".into(),
                    ));
                }
            }
            moved.push(u);
        }
    }
    for u in uses
        .iter()
        .filter(|u| matches!(u.kind, UseKind::BorrowShared | UseKind::BorrowMut))
    {
        let mutable = u.kind == UseKind::BorrowMut;
        let end = u
            .bound_ref
            .and_then(|r| last_end.get(r).copied())
            .unwrap_or(u.stmt_end)
            .max(u.range.end);
        let line = end.line + 1;
        marks.push(OwnMark {
            range: CharRange::new(u.range.start, end),
            kind: if mutable {
                OwnKind::BorrowMut
            } else {
                OwnKind::BorrowShared
            },
            note: if mutable {
                format!("`{name}` borrowed mutably until line {line}")
            } else {
                format!("`{name}` borrowed (shared) until line {line}")
            },
        });
        let at = u.range.start.line + 1;
        let active = u.activates_at.unwrap_or(u.range.end);
        for v in uses
            .iter()
            .filter(|v| v.range.start >= u.range.end && v.range.start < end)
        {
            if mutable && v.range.start < active && !changes(v) {
                continue;
            }
            if mutable {
                marks.push(conflict(v, format!("possible conflict: `{name}` is used while it is borrowed mutably (line {at})")));
            } else if changes(v) {
                marks.push(conflict(v, format!("possible conflict: `{name}` is changed or moved while it is borrowed (line {at})")));
            }
        }
    }
    marks
}

/// The type names with a visible `#[derive(.. Copy ..)]` in `text`.
fn local_copy_types(text: &str) -> HashSet<String> {
    static DERIVE: OnceLock<Regex> = OnceLock::new();
    let re = DERIVE.get_or_init(|| {
        Regex::new(r"#\[derive\(([^)]*)\)\]\s*(?:pub(?:\([^)]*\))?\s+)?(?:struct|enum)\s+([A-Za-z_][A-Za-z0-9_]*)")
            .expect("a valid pattern")
    });
    re.captures_iter(text)
        .filter(|c| c[1].split(',').any(|d| d.trim() == "Copy"))
        .map(|c| c[2].to_string())
        .collect()
}

/// The parts of a tuple's inside, split at its top-level commas.
fn top_level(inner: &str) -> Vec<&str> {
    let (mut depth, mut start, mut out) = (0i32, 0, Vec::new());
    for (i, c) in inner.char_indices() {
        match c {
            '(' | '[' | '<' => depth += 1,
            ')' | ']' | '>' => depth -= 1,
            ',' if depth == 0 => {
                out.push(inner[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(inner[start..].trim());
    out.into_iter().filter(|s| !s.is_empty()).collect()
}

/// The owning standard types: never `Copy`.
const OWNING: &[&str] = &[
    "String",
    "Vec",
    "Box",
    "HashMap",
    "HashSet",
    "BTreeMap",
    "BTreeSet",
    "VecDeque",
    "BinaryHeap",
    "LinkedList",
    "Rc",
    "Arc",
    "Weak",
    "RefCell",
    "Cell",
    "Mutex",
    "RwLock",
    "PathBuf",
    "OsString",
    "CString",
    "File",
    "TcpStream",
    "Sender",
    "Receiver",
    "JoinHandle",
];

/// Whether `ty` is a `&mut T` (with or without a lifetime).
fn is_mut_ref(ty: &str) -> bool {
    let Some(rest) = ty.trim().strip_prefix('&').map(str::trim_start) else {
        return false;
    };
    let rest = if rest.starts_with('\'') {
        rest.split_once(char::is_whitespace).map_or("", |(_, r)| r)
    } else {
        rest
    };
    rest.trim_start().starts_with("mut ")
}

/// Whether type `ty` is `Copy`: primitives, `&T`, raw pointers, `()`, tuples, arrays and `Option`s of `Copy` types and
/// the `local_copy` types are; the owning standard types are not; any other type (or none) is `Unknown`.
pub fn copyness(ty: &str, local_copy: &HashSet<String>) -> Copyness {
    const PRIMITIVES: &[&str] = &[
        "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize",
        "f32", "f64", "bool", "char", "!",
    ];
    let t = ty.trim();
    if t.is_empty() {
        return Copyness::Unknown;
    }
    if t.starts_with("&mut ") || t.starts_with("&mut\t") {
        return Copyness::NotCopy;
    }
    if t.starts_with('&') || t.starts_with("*const ") || t.starts_with("*mut ") || t == "()" {
        return Copyness::Copy;
    }
    let all = |parts: Vec<&str>| {
        let cs: Vec<Copyness> = parts.iter().map(|p| copyness(p, local_copy)).collect();
        if cs.iter().all(|c| *c == Copyness::Copy) {
            Copyness::Copy
        } else if cs.contains(&Copyness::NotCopy) {
            Copyness::NotCopy
        } else {
            Copyness::Unknown
        }
    };
    if let Some(inner) = t.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        return all(top_level(inner));
    }
    if let Some(inner) = t.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        let elem = inner.split(';').next().unwrap_or("");
        return all(vec![elem]);
    }
    let base = t.split('<').next().unwrap_or(t).trim();
    let base = base.rsplit("::").next().unwrap_or(base);
    if PRIMITIVES.contains(&base) || local_copy.contains(base) {
        Copyness::Copy
    } else if OWNING.contains(&base) {
        Copyness::NotCopy
    } else if let Some(args) = (base == "Option")
        .then(|| t.split_once('<').and_then(|(_, a)| a.strip_suffix('>')))
        .flatten()
    {
        all(top_level(args))
    } else {
        Copyness::Unknown
    }
}

/// The innermost function around `caret`.
fn function_at<'t>(root: Node<'t>, lines: &Lines, caret: CharPos) -> Option<Node<'t>> {
    let mut best = None;
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if !holds(lines.range(n), caret) {
            continue;
        }
        if n.kind() == "function_item" {
            best = Some(n);
        }
        let mut c = n.walk();
        stack.extend(n.named_children(&mut c));
    }
    best
}

/// Every local binding of the function around `caret` (positions in chars).
pub fn analyze_function(text: &str, caret: CharPos, facts: &TypeFacts, limits: Limits) -> Outcome {
    if text.len() > limits.max_file_bytes {
        return Outcome::TooLarge {
            what: "file",
            size: text.len(),
            limit: limits.max_file_bytes,
        };
    }
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .is_err()
    {
        return Outcome::NotInFunction;
    }
    let Some(tree) = parser.parse(text, None) else {
        return Outcome::NotInFunction;
    };
    let lines = Lines(text.split('\n').collect());
    let Some(func) = function_at(tree.root_node(), &lines, caret) else {
        return Outcome::NotInFunction;
    };
    let size = func.end_position().row - func.start_position().row + 1;
    if size > limits.max_fn_lines {
        return Outcome::TooLarge {
            what: "function",
            size,
            limit: limits.max_fn_lines,
        };
    }
    let mut w = Walk {
        src: text,
        lines: &lines,
        facts,
        last_borrow: None,
        scopes: vec![Vec::new()],
        binds: Vec::new(),
        loops: Vec::new(),
        branches: Vec::new(),
    };
    if let Some(ps) = func.child_by_field_name("parameters") {
        for p in Walk::kids(ps) {
            w.parameter(p);
        }
    }
    w.walk_opt(func.child_by_field_name("body"));
    let local = local_copy_types(text);
    let last_end: Vec<CharPos> = w
        .binds
        .iter()
        .map(|b| {
            b.uses
                .iter()
                .map(|u| u.range.end)
                .max()
                .unwrap_or(b.decl.end)
        })
        .collect();
    let bindings = w
        .binds
        .into_iter()
        .map(|mut b| {
            let ty =
                b.ty.clone()
                    .or_else(|| facts.type_hint_at(b.decl.end).map(str::to_string));
            let reborrow = ty.as_deref().is_some_and(is_mut_ref);
            let copy = if let Some(t) = &ty {
                copyness(t, &local)
            } else if b.literal {
                Copyness::Copy
            } else {
                let f = facts.flags_at(b.decl.start);
                if f & FACT_REFERENCE != 0 && f & FACT_MUTABLE == 0 {
                    Copyness::Copy
                } else {
                    Copyness::Unknown
                }
            };
            b.uses.sort_by_key(|u| (u.range.start, u.range.end));
            let marks = binding_marks(
                &b.name, copy, reborrow, b.decl, b.live_end, &b.uses, &last_end,
            );
            BindingView {
                uses: b.uses.iter().map(|u| u.range).collect(),
                name: b.name,
                decl: b.decl,
                copy,
                marks,
            }
        })
        .collect();
    Outcome::Analyzed(FnOwnership {
        fn_range: lines.range(func),
        bindings,
    })
}

/// The binding whose declaration or one of whose uses holds `caret`.
pub fn binding_at(f: &FnOwnership, caret: CharPos) -> Option<&BindingView> {
    f.bindings
        .iter()
        .find(|b| holds(b.decl, caret))
        .or_else(|| {
            f.bindings
                .iter()
                .find(|b| b.uses.iter().any(|u| holds(*u, caret)))
        })
}
