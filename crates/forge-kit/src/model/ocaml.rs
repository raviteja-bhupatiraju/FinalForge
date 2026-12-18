//! OCaml's reader for the UML views.  The editor's OCaml grammar is about
//! 9 MB of parse tables and is not built into the IDE, so the model reads
//! the declarations that matter for a class diagram from a token stream:
//!
//! * `type` (records, variants incl. GADT syntax and inline records,
//!   polymorphic variants, aliases, extensible and abstract types),
//! * `module` / `module type` (`struct`/`sig` bodies, functors with their
//!   parameters, `module M : S = ...` realizing `S`, `module M = F(X)`
//!   applying a functor, `include`), with the values of the module as its
//!   members (functions are methods, other values fields),
//! * `class` / `class type` (`inherit`, `val`, `method`, virtual members),
//! * `open` / `include` as module dependencies.
//!
//! Types of nested modules belong to the file's module and are named by their
//! module path (`Heap.Make.t`), so two modules' `t` stay apart; references to a
//! type inside its module resolve to it.  A signature's abstract types are the
//! module type's associated types, a module's own signature decides its
//! members.  Comments (nested), strings and quoted strings are skipped.  Not
//! understood: first-class module expressions (`(module M)` is read as a type
//! reference to the signature), `let open`, local modules in expressions.

use std::collections::HashSet;

use super::symbols::*;
use super::*;

// ---- tokens ----------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum K {
    Id,
    Kw,
    Sym,
    Lit,
}

#[derive(Clone, Debug)]
struct Tok {
    k: K,
    s: String,
    a: usize,
    b: usize,
}

const KEYWORDS: &[&str] = &[
    "and",
    "as",
    "assert",
    "begin",
    "class",
    "constraint",
    "do",
    "done",
    "downto",
    "else",
    "end",
    "exception",
    "external",
    "false",
    "for",
    "fun",
    "function",
    "functor",
    "if",
    "in",
    "include",
    "inherit",
    "initializer",
    "lazy",
    "let",
    "match",
    "method",
    "module",
    "mutable",
    "new",
    "nonrec",
    "object",
    "of",
    "open",
    "or",
    "private",
    "rec",
    "sig",
    "struct",
    "then",
    "to",
    "true",
    "try",
    "type",
    "val",
    "virtual",
    "when",
    "while",
    "with",
];

fn tokenize(src: &str) -> Vec<Tok> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let n = b.len();
    // Skips a string literal starting at `i` (at its opening quote); returns the end.
    let skip_str = |mut j: usize| -> usize {
        j += 1;
        while j < n {
            match b[j] {
                b'\\' => j += 2,
                b'"' => return j + 1,
                _ => j += 1,
            }
        }
        n
    };
    while i < n {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'(' && b.get(i + 1) == Some(&b'*') && b.get(i + 2) != Some(&b')') {
            // A (nested) comment; strings inside are skipped whole.
            let mut depth = 1;
            i += 2;
            while i < n && depth > 0 {
                if b[i] == b'"' {
                    i = skip_str(i);
                } else if b[i] == b'(' && b.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    i += 2;
                } else if b[i] == b'*' && b.get(i + 1) == Some(&b')') {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
        } else if c == b'"' {
            let e = skip_str(i);
            out.push(Tok {
                k: K::Lit,
                s: "\"\"".into(),
                a: i,
                b: e,
            });
            i = e;
        } else if c == b'{' && {
            // `{|...|}` and `{id|...|id}`.
            let mut j = i + 1;
            while j < n && (b[j].is_ascii_lowercase() || b[j] == b'_') {
                j += 1;
            }
            j < n && b[j] == b'|'
        } {
            let mut j = i + 1;
            while b[j] != b'|' {
                j += 1;
            }
            let id = &src[i + 1..j];
            let close = format!("|{id}}}");
            let e = src[j + 1..]
                .find(&close)
                .map_or(n, |p| j + 1 + p + close.len());
            out.push(Tok {
                k: K::Lit,
                s: "\"\"".into(),
                a: i,
                b: e,
            });
            i = e;
        } else if c == b'\'' {
            // A character literal or a type variable.
            if b.get(i + 1) == Some(&b'\\') {
                let mut j = i + 2;
                while j < n && b[j] != b'\'' {
                    j += 1;
                }
                out.push(Tok {
                    k: K::Lit,
                    s: "'c'".into(),
                    a: i,
                    b: (j + 1).min(n),
                });
                i = (j + 1).min(n);
            } else if b.get(i + 2) == Some(&b'\'') && i + 1 < n {
                out.push(Tok {
                    k: K::Lit,
                    s: "'c'".into(),
                    a: i,
                    b: i + 3,
                });
                i += 3;
            } else {
                let mut j = i + 1;
                while j < n && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || b[j] == b'\'') {
                    j += 1;
                }
                out.push(Tok {
                    k: K::Id,
                    s: src[i..j].to_string(),
                    a: i,
                    b: j,
                });
                i = j.max(i + 1);
            }
        } else if c.is_ascii_alphabetic() || c == b'_' || c >= 0x80 {
            let mut j = i;
            while j < n
                && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || b[j] == b'\'' || b[j] >= 0x80)
            {
                j += 1;
            }
            let s = &src[i..j];
            let k = if KEYWORDS.contains(&s) { K::Kw } else { K::Id };
            out.push(Tok {
                k,
                s: s.to_string(),
                a: i,
                b: j,
            });
            i = j;
        } else if c.is_ascii_digit() {
            let mut j = i;
            while j < n && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || b[j] == b'.') {
                j += 1;
            }
            out.push(Tok {
                k: K::Lit,
                s: "0".into(),
                a: i,
                b: j,
            });
            i = j;
        } else {
            // Symbols: `;;`, `->`, `<-`, `:=`, `+=` and the single characters.
            let two = src.get(i..i + 2).unwrap_or("");
            let len = if matches!(
                two,
                ";;" | "->" | "<-" | ":=" | "+=" | "|>" | "||" | "&&" | "::" | ".."
            ) {
                2
            } else {
                1
            };
            let e = (i + len).min(n);
            let e = (e..=n).find(|&x| src.is_char_boundary(x)).unwrap_or(n);
            out.push(Tok {
                k: K::Sym,
                s: src[i..e].to_string(),
                a: i,
                b: e,
            });
            i = e;
        }
    }
    out
}

fn opens(t: &Tok) -> bool {
    (t.k == K::Sym && matches!(t.s.as_str(), "(" | "[" | "{"))
        || (t.k == K::Kw && matches!(t.s.as_str(), "begin" | "struct" | "sig" | "object"))
}

fn closes(t: &Tok) -> bool {
    (t.k == K::Sym && matches!(t.s.as_str(), ")" | "]" | "}")) || (t.k == K::Kw && t.s == "end")
}

/// Whether a token can be the last of an expression or declaration (so an item keyword after it starts a new item).
fn ends_item(t: &Tok) -> bool {
    match t.k {
        K::Id | K::Lit => true,
        K::Sym => matches!(t.s.as_str(), ")" | "]" | "}" | ";;" | ">" | "!" | "?"),
        K::Kw => matches!(
            t.s.as_str(),
            "end" | "done" | "true" | "false" | "struct" | "sig" | "object"
        ),
    }
}

// ---- the parser ----------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum FK {
    Root,
    Struct,
    Sig,
    Object,
}

/// A module, signature or class being read: its placeholder type and members.
struct Frame {
    kind: FK,
    /// Index of its type in the file's types.
    idx: Option<usize>,
    trait_: bool,
    methods: Vec<Method>,
    fields: Vec<Field>,
    extends: Vec<String>,
    last: &'static str,
}

impl Frame {
    fn new(kind: FK, idx: Option<usize>, trait_: bool) -> Self {
        Frame {
            kind,
            idx,
            trait_,
            methods: Vec::new(),
            fields: Vec::new(),
            extends: Vec::new(),
            last: "",
        }
    }
}

struct Scope {
    qual: String,
    types: HashSet<String>,
}

struct P<'a, 'b> {
    cx: &'a Cx<'b>,
    /// The source with comments blanked (same offsets).
    clean: String,
    out: &'a mut Out,
    t: Vec<Tok>,
    i: usize,
    scopes: Vec<Scope>,
    is_mli: bool,
    has_ml: bool,
}

const ITEMS: &[&str] = &[
    "let",
    "type",
    "module",
    "open",
    "include",
    "class",
    "exception",
    "external",
    "val",
    "and",
];
const OBJ_ITEMS: &[&str] = &[
    "method",
    "val",
    "inherit",
    "initializer",
    "constraint",
    "end",
];

/// Replaces comments with spaces (newlines kept), so offsets stay.
fn blank_comments(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = b.to_vec();
    let (mut i, mut depth, mut in_str) = (0, 0, false);
    while i < b.len() {
        if depth == 0 && in_str {
            if b[i] == b'\\' {
                i += 2;
                continue;
            }
            if b[i] == b'"' {
                in_str = false;
            }
            i += 1;
        } else if depth > 0 && b[i] == b'"' {
            // A string inside a comment: skipped whole.
            out[i] = b' ';
            i += 1;
            while i < b.len() && b[i] != b'"' {
                if b[i] == b'\\' && i + 1 < b.len() {
                    out[i] = b' ';
                    i += 1;
                }
                if b[i] != b'\n' {
                    out[i] = b' ';
                }
                i += 1;
            }
            if i < b.len() {
                out[i] = b' ';
                i += 1;
            }
        } else if depth == 0 && b[i] == b'"' {
            in_str = true;
            i += 1;
        } else if b[i] == b'(' && b.get(i + 1) == Some(&b'*') && b.get(i + 2) != Some(&b')') {
            depth += 1;
            out[i] = b' ';
            out[i + 1] = b' ';
            i += 2;
        } else if depth > 0 && b[i] == b'*' && b.get(i + 1) == Some(&b')') {
            depth -= 1;
            out[i] = b' ';
            out[i + 1] = b' ';
            i += 2;
        } else {
            if depth > 0 && b[i] != b'\n' && b[i] != b'\r' {
                out[i] = b' ';
            }
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| src.to_string())
}

pub fn extract(cx: &Cx, out: &mut Out) {
    let clean = blank_comments(cx.src);
    let t = tokenize(&clean);
    let is_mli = cx.file.path.extension().is_some_and(|e| e == "mli");
    let has_ml = is_mli && cx.file.path.with_extension("ml").exists();
    let mut p = P {
        cx,
        clean,
        out,
        t,
        i: 0,
        scopes: vec![Scope {
            qual: String::new(),
            types: HashSet::new(),
        }],
        is_mli,
        has_ml,
    };
    let mut root = Frame::new(FK::Root, None, false);
    p.items(&mut root);
}

impl<'a, 'b> P<'a, 'b> {
    fn tok(&self, i: usize) -> Option<&Tok> {
        self.t.get(i)
    }
    fn cur(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn is(&self, i: usize, s: &str) -> bool {
        self.t.get(i).is_some_and(|t| t.s == s && t.k != K::Lit)
    }
    fn at_kw(&self, s: &str) -> bool {
        self.is(self.i, s)
    }
    /// The token before `i` ends an item or expression.
    fn prev_ends(&self, i: usize) -> bool {
        i == 0 || self.t.get(i - 1).is_some_and(ends_item)
    }
    fn span(&self, a: usize, b: usize) -> Span {
        self.cx.span_bytes(a, b)
    }
    fn text(&self, from: usize, to: usize) -> &str {
        if from >= to || from >= self.t.len() {
            return "";
        }
        let to = to.min(self.t.len());
        &self.clean[self.t[from].a..self.t[to - 1].b]
    }

    /// A dotted path at `i` (`A.B.c`): its text and the index after it.
    fn path_at(&self, mut i: usize) -> (String, usize) {
        let mut s = String::new();
        while let Some(t) = self.tok(i) {
            if t.k == K::Id {
                s.push_str(&t.s);
                i += 1;
                if self.is(i, ".") && self.tok(i + 1).is_some_and(|n| n.k == K::Id) {
                    s.push('.');
                    i += 1;
                    continue;
                }
            }
            break;
        }
        (s, i)
    }

    /// Moves past a balanced group opened by the current token.
    fn skip_group(&mut self) {
        let mut depth = 0i32;
        while let Some(t) = self.cur() {
            if opens(t) {
                depth += 1;
            } else if closes(t) {
                depth -= 1;
                if depth <= 0 {
                    self.i += 1;
                    return;
                }
            }
            self.i += 1;
        }
    }

    /// Finds the end of the item or expression starting at `from`: the index of the
    /// first token at depth 0 that starts an item (one of `stops`, after a token that
    /// ends an expression) or closes the enclosing group; moves nothing.
    fn end_of(&self, from: usize, stops: &[&str]) -> usize {
        let mut depth = 0i32;
        let mut j = from;
        while let Some(t) = self.tok(j) {
            if closes(t) {
                depth -= 1;
                if depth < 0 {
                    return j;
                }
            } else if opens(t) {
                depth += 1;
            } else if depth == 0
                && ((t.k == K::Kw && stops.contains(&t.s.as_str()) && self.prev_ends(j))
                    || (t.k == K::Sym && t.s == ";;"))
            {
                return j;
            }
            j += 1;
        }
        j
    }

    // ---- items ----

    fn items(&mut self, fr: &mut Frame) {
        while let Some(t) = self.cur() {
            let s = t.s.clone();
            let kw = t.k == K::Kw;
            if kw && s == "end" && fr.kind != FK::Root {
                self.i += 1;
                return;
            }
            if fr.kind == FK::Object {
                match (kw, s.as_str()) {
                    (true, "inherit") => {
                        self.i += 1;
                        self.inherit(fr);
                    }
                    (true, "method") => {
                        self.i += 1;
                        self.method(fr);
                    }
                    (true, "val") => {
                        self.i += 1;
                        self.instance_var(fr);
                    }
                    (true, "initializer" | "constraint") => {
                        self.i += 1;
                        self.i = self.end_of(self.i, OBJ_ITEMS).max(self.i);
                    }
                    _ => self.skip_stray(),
                }
                continue;
            }
            if kw && self.prev_ends(self.i) {
                match s.as_str() {
                    "type" => {
                        self.i += 1;
                        fr.last = "type";
                        self.type_decl(fr);
                        continue;
                    }
                    "module" => {
                        self.i += 1;
                        fr.last = "module";
                        self.module(fr);
                        continue;
                    }
                    "class" => {
                        self.i += 1;
                        fr.last = "class";
                        self.class(fr);
                        continue;
                    }
                    "let" => {
                        self.i += 1;
                        fr.last = "let";
                        self.let_item(fr);
                        continue;
                    }
                    "val" | "external" => {
                        self.i += 1;
                        fr.last = "val";
                        self.val_item(fr);
                        continue;
                    }
                    "open" | "include" => {
                        self.i += 1;
                        self.open_include(fr, &s);
                        continue;
                    }
                    "exception" => {
                        self.i += 1;
                        self.i = self.end_of(self.i, ITEMS).max(self.i);
                        continue;
                    }
                    "and" => {
                        self.i += 1;
                        match fr.last {
                            "type" => self.type_decl(fr),
                            "module" => self.module(fr),
                            "class" => self.class(fr),
                            "let" => self.let_item(fr),
                            _ => self.skip_stray(),
                        }
                        continue;
                    }
                    _ => {}
                }
            }
            self.skip_stray();
        }
    }

    /// A token no item starts with: past it (past its whole group when it opens one).
    fn skip_stray(&mut self) {
        match self.cur() {
            Some(t) if opens(t) => self.skip_group(),
            Some(_) => self.i += 1,
            None => {}
        }
    }

    fn current_qual(&self) -> String {
        self.scopes
            .last()
            .map(|s| s.qual.clone())
            .unwrap_or_default()
    }

    fn qualified(&self, name: &str) -> String {
        let q = self.current_qual();
        if q.is_empty() {
            name.to_string()
        } else {
            format!("{q}.{name}")
        }
    }

    fn open_include(&mut self, fr: &mut Frame, kw: &str) {
        if self.is(self.i, "!") {
            self.i += 1;
        }
        let (path, next) = self.path_at(self.i);
        let span = self.span(
            self.t[self.i.min(self.t.len() - 1)].a,
            self.t[next.saturating_sub(1).max(self.i).min(self.t.len() - 1)].b,
        );
        if kw == "include" && fr.kind != FK::Root {
            // `include S`: the module extends S; `include F(X)` and `include (val ...)` are not read.
            if !path.is_empty() && !self.is(next, "(") {
                fr.extends
                    .push(path.rsplit('.').next().unwrap_or(&path).to_string());
            }
        } else if path.chars().next().is_some_and(char::is_uppercase) {
            let parts: Vec<String> = path.split('.').map(str::to_string).collect();
            self.out.import_rooted(self.cx, parts, span);
        }
        self.i = self.end_of(next.max(self.i), ITEMS).max(next.max(self.i));
    }

    // ---- types ----

    fn register(&mut self, name: &str) {
        if let Some(s) = self.scopes.last_mut() {
            s.types.insert(name.to_string());
        }
    }

    fn type_decl(&mut self, fr: &mut Frame) {
        if self.at_kw("nonrec") {
            self.i += 1;
        }
        // Parameters: `'a`, `+'a`, `_`, `('a, 'b)`.
        let mut generics: Vec<String> = Vec::new();
        loop {
            match self.cur() {
                Some(t) if t.k == K::Sym && (t.s == "+" || t.s == "-") => self.i += 1,
                Some(t) if t.k == K::Id && (t.s.starts_with('\'') || t.s == "_") => {
                    generics.push(t.s.clone());
                    self.i += 1;
                }
                Some(t) if t.k == K::Sym && t.s == "(" => {
                    let start = self.i;
                    self.skip_group();
                    let inner = self.text(start + 1, self.i - 1);
                    generics.extend(
                        inner
                            .split(',')
                            .map(|g| g.trim().trim_start_matches(['+', '-']).to_string())
                            .filter(|g| !g.is_empty()),
                    );
                }
                _ => break,
            }
        }
        let Some(name_tok) = self.cur().cloned().filter(|t| t.k == K::Id) else {
            self.i = self.end_of(self.i, ITEMS).max(self.i + 1);
            return;
        };
        self.i += 1;
        let name = name_tok.s.clone();
        let end = self.end_of(
            self.i,
            &[
                "let",
                "type",
                "module",
                "open",
                "include",
                "class",
                "exception",
                "external",
                "val",
                "and",
            ],
        );
        let end = end.max(self.i);
        let after_name = self.i;
        self.register(&name);
        let shown = self.qualified(&name);
        let span = self.span(
            name_tok.a,
            self.t
                .get(end.saturating_sub(1))
                .map_or(name_tok.b, |t| t.b)
                .max(name_tok.b),
        );
        let name_span = self.span(name_tok.a, name_tok.b);
        let abstract_ty = !(self.is(after_name, "="));
        let mut c = Class::at(self.cx, &shown, TypeKind::Alias, "type", name_span, span);
        c.decl.generics = generics;
        if self.is(after_name, "+=") {
            self.i = end;
            return;
        }
        if abstract_ty {
            self.i = end;
            match (fr.kind, fr.idx) {
                (FK::Sig | FK::Struct, Some(idx)) if fr.trait_ => {
                    let d = &mut self.out.fm.types[idx];
                    if !d.assoc_types.contains(&name) {
                        d.assoc_types.push(name);
                    }
                }
                (FK::Root, _) if self.is_mli => self.out.class(c),
                _ => {}
            }
            return;
        }
        let rhs_from = after_name + 1;
        let mut rhs = self.text(rhs_from, end).to_string();
        // `type t = M.t = A | B`: the manifest first, the definition after it.
        if let Some(i) = find_top(&rhs, '=') {
            rhs = rhs[i + 1..].to_string();
        }
        let rhs = rhs.trim();
        let rhs = strip_kw(rhs, "private");
        let rhs = strip_kw(rhs, "nonrec");
        let rhs = rhs.split(" constraint ").next().unwrap_or(rhs).trim();
        self.type_rhs(&mut c, rhs, span);
        self.out.class(c);
        self.i = end;
    }

    fn type_rhs(&mut self, c: &mut Class, rhs: &str, span: Span) {
        if rhs.starts_with('{') {
            c.decl.kind = Some(TypeKind::Struct);
            c.decl.label = "record".into();
            let close = rhs.rfind('}').unwrap_or(rhs.len());
            for f in split_top(&rhs[1..close], ';') {
                let f = strip_kw(f, "mutable");
                if let Some((n, ty)) = f.split_once(':') {
                    let ty = self.ty(ty);
                    c.field(n.trim(), "", Visibility::Public, span);
                    if let Some(x) = c.decl.fields.iter_mut().find(|x| x.name == n.trim()) {
                        x.ty = ty;
                    }
                }
            }
        } else if rhs == ".." {
            c.decl.kind = Some(TypeKind::Enum);
            c.decl.label = "extensible variant".into();
        } else if rhs.starts_with('[') {
            c.decl.kind = Some(TypeKind::Enum);
            c.decl.label = "polymorphic variant".into();
            let inner = rhs
                .trim_start_matches('[')
                .trim_end_matches(']')
                .trim_start_matches(['<', '>'])
                .trim();
            for v in split_top(inner, '|') {
                let v = v.trim().trim_start_matches('`');
                if v.is_empty() {
                    continue;
                }
                let (vn, rest) = match v.find([' ', '\t']) {
                    Some(i) => (&v[..i], v[i..].trim()),
                    None => (v, ""),
                };
                let fields = match strip_kw(rest, "of") {
                    r if r != rest => self.variant_args(r, span),
                    _ => Vec::new(),
                };
                c.decl.variants.push(Variant {
                    name: format!("`{vn}"),
                    tuple: fields.first().is_some_and(|f| f.name == "0"),
                    fields,
                    discriminant: None,
                    span,
                    doc: String::new(),
                });
            }
        } else if rhs.starts_with('|') || starts_with_constructor(rhs) {
            c.decl.kind = Some(TypeKind::Enum);
            c.decl.label = "variant".into();
            for v in split_top(rhs, '|') {
                let v = v.trim();
                if v.is_empty() {
                    continue;
                }
                let end = v
                    .find(|ch: char| !(ch.is_alphanumeric() || ch == '_' || ch == '\''))
                    .unwrap_or(v.len());
                let vn = &v[..end];
                if vn.is_empty() {
                    continue;
                }
                let after = v[end..].trim();
                let mut fields = Vec::new();
                if let Some(args) = after.strip_prefix(':') {
                    // GADT syntax: `A : int -> t`, `B : { x : int } -> t`, `C : t`.
                    let args = args.trim();
                    let parts = split_at_top(args, "->");
                    if parts.len() > 1 {
                        for (k, a) in parts[..parts.len() - 1].iter().enumerate() {
                            let a = a.trim();
                            if a.starts_with('{') {
                                fields.extend(self.record_args(a, span));
                            } else {
                                for (j, t) in split_at_top(a, "*").into_iter().enumerate() {
                                    fields.push(Field {
                                        name: (k + j).to_string(),
                                        ty: self.ty(t),
                                        vis: Visibility::Public,
                                        span,
                                        doc: String::new(),
                                    });
                                }
                            }
                        }
                    }
                } else if let Some(args) = keyword(after, "of") {
                    fields = self.variant_args(args.trim(), span);
                }
                c.decl.variants.push(Variant {
                    name: vn.to_string(),
                    tuple: fields.first().is_some_and(|f| f.name == "0"),
                    fields,
                    discriminant: None,
                    span,
                    doc: String::new(),
                });
            }
        } else {
            c.decl.kind = Some(TypeKind::Alias);
            c.decl.label = String::new();
            let target = self.ty(rhs);
            c.decl.uses = alias_uses(&target);
            c.decl.alias_of = Some(target);
        }
    }

    fn record_args(&self, args: &str, span: Span) -> Vec<Field> {
        let inner = &args[1..args.rfind('}').unwrap_or(args.len())];
        split_top(inner, ';')
            .into_iter()
            .filter_map(|f| {
                let f = strip_kw(f, "mutable");
                f.split_once(':').map(|(n, ty)| Field {
                    name: n.trim().to_string(),
                    ty: self.ty(ty),
                    vis: Visibility::Public,
                    span,
                    doc: String::new(),
                })
            })
            .collect()
    }

    fn variant_args(&self, args: &str, span: Span) -> Vec<Field> {
        let args = args.trim();
        if args.starts_with('{') {
            return self.record_args(args, span);
        }
        split_at_top(args, "*")
            .into_iter()
            .enumerate()
            .map(|(k, a)| Field {
                name: k.to_string(),
                ty: self.ty(a),
                vis: Visibility::Public,
                span,
                doc: String::new(),
            })
            .collect()
    }

    // ---- modules ----

    fn module(&mut self, _fr: &mut Frame) {
        let is_type = self.at_kw("type");
        if is_type {
            self.i += 1;
        }
        if self.at_kw("rec") {
            self.i += 1;
        }
        let Some(name_tok) = self.cur().cloned().filter(|t| t.k == K::Id) else {
            self.i = self.end_of(self.i, ITEMS).max(self.i + 1);
            return;
        };
        self.i += 1;
        let name = name_tok.s.clone();
        if !name.chars().next().is_some_and(char::is_uppercase) {
            self.i = self.end_of(self.i, ITEMS).max(self.i);
            return;
        }
        // Functor parameters: `(X : S)`.
        let mut params: Vec<(String, String)> = Vec::new();
        while self.is(self.i, "(") {
            let start = self.i;
            self.skip_group();
            let inner = self.text(start + 1, self.i - 1);
            if let Some((pn, sig)) = inner.split_once(':') {
                let first = sig
                    .trim()
                    .split(|c: char| c.is_whitespace() || c == '(')
                    .next()
                    .unwrap_or("")
                    .to_string();
                // `(X : sig ... end)`: an inline signature, written `sig…end`.
                let first = if first == "sig" {
                    "sig\u{2026}end".to_string()
                } else {
                    first
                };
                params.push((pn.trim().to_string(), first));
            }
        }
        let shown = self.qualified(&name);
        let span = self.span(name_tok.a, name_tok.b);
        let (kind, label) = if is_type {
            (TypeKind::Trait, "module type")
        } else if !params.is_empty() {
            (TypeKind::Struct, "functor")
        } else {
            (TypeKind::Struct, "module")
        };
        let mut c = Class::at(self.cx, &shown, kind, label, span, span);
        c.decl.generics = params.iter().map(|(n, s)| format!("{n} : {s}")).collect();
        c.decl.uses = params
            .iter()
            .filter(|(_, s)| !s.is_empty() && !s.starts_with("sig"))
            .map(|(_, s)| s.rsplit('.').next().unwrap_or(s).to_string())
            .collect();
        c.decl.is_abstract = is_type;
        let idx = self.out.fm.types.len();
        let before = idx;
        self.out.class(c);
        let placed = self.out.fm.types.len() > before;
        let idx = placed.then_some(idx);
        let mut sig_fr = Frame::new(FK::Sig, idx, is_type);
        let mut body_fr = Frame::new(FK::Struct, idx, false);
        let mut has_sig = false;
        let mut realizes: Vec<String> = Vec::new();
        let mut uses: Vec<String> = Vec::new();
        self.register(&name);
        self.scopes.push(Scope {
            qual: shown.clone(),
            types: HashSet::new(),
        });
        // `: SIG` (not for a module type, whose `=` is its definition).
        if self.is(self.i, ":") && !is_type {
            self.i += 1;
            has_sig = self.sig_expr(&mut sig_fr, &mut realizes);
        }
        if self.is(self.i, "=") {
            self.i += 1;
            if is_type {
                self.sig_expr(&mut sig_fr, &mut realizes);
                has_sig = true;
            } else {
                self.module_body(&mut body_fr, &mut uses);
            }
        }
        self.scopes.pop();
        // Signature types referenced as `t` while reading the module's body were registered in its scope.
        let members_from = if has_sig || is_type {
            &mut sig_fr
        } else {
            &mut body_fr
        };
        let methods = std::mem::take(&mut members_from.methods);
        let fields = std::mem::take(&mut members_from.fields);
        let mut extends = std::mem::take(&mut sig_fr.extends);
        extends.extend(std::mem::take(&mut body_fr.extends));
        if let Some(idx) = idx {
            let d = &mut self.out.fm.types[idx];
            d.fields = fields;
            for e in extends {
                if !d.supertraits.contains(&e) {
                    d.supertraits.push(e);
                }
            }
            for u in uses.iter() {
                if !d.uses.contains(u) {
                    d.uses.push(u.clone());
                }
            }
            if is_type {
                d.methods = methods;
            } else if !methods.is_empty() {
                let ms = methods;
                self.out.methods_of(self.cx, &shown, ms, span);
            }
        }
        for r in realizes {
            let rn = r.rsplit('.').next().unwrap_or(&r).to_string();
            self.out.implements(self.cx, &shown, &rn, Vec::new(), span);
        }
    }

    /// A module expression after `=`: `struct ... end`, a functor, an application or an alias.
    fn module_body(&mut self, fr: &mut Frame, uses: &mut Vec<String>) {
        match self.cur().map(|t| (t.k, t.s.clone())) {
            Some((K::Kw, s)) if s == "struct" => {
                self.i += 1;
                self.items(fr);
            }
            Some((K::Kw, s)) if s == "functor" => {
                self.i += 1;
                while self.is(self.i, "(") {
                    let start = self.i;
                    self.skip_group();
                    let inner = self.text(start + 1, self.i - 1);
                    if let Some((_, sig)) = inner.split_once(':') {
                        let first = sig
                            .trim()
                            .split(|c: char| c.is_whitespace() || c == '(')
                            .next()
                            .unwrap_or("")
                            .to_string();
                        if !first.is_empty() && first != "sig" {
                            uses.push(first.rsplit('.').next().unwrap_or(&first).to_string());
                        }
                    }
                }
                if self.is(self.i, "->") {
                    self.i += 1;
                }
                self.module_body(fr, uses);
            }
            Some((K::Id, _)) => {
                // `F(X)(Y)`, `M`, `M.N`: an application depends on the functor and its arguments.
                let (path, next) = self.path_at(self.i);
                self.i = next;
                let applied = self.is(self.i, "(");
                if applied {
                    uses.push(path.rsplit('.').next().unwrap_or(&path).to_string());
                }
                while self.is(self.i, "(") {
                    let start = self.i;
                    self.skip_group();
                    let (arg, _) = self.path_at(start + 1);
                    if !arg.is_empty() {
                        uses.push(arg.rsplit('.').next().unwrap_or(&arg).to_string());
                    }
                }
                self.i = self.end_of(self.i, ITEMS).max(self.i);
            }
            _ => self.i = self.end_of(self.i, ITEMS).max(self.i),
        }
    }

    /// A module type expression: `sig ... end` (read into `fr`), or `S`, `S with ...`, `functor ...`
    /// (the name goes to `names`).  Returns whether an inline signature was read.
    fn sig_expr(&mut self, fr: &mut Frame, names: &mut Vec<String>) -> bool {
        match self.cur().map(|t| (t.k, t.s.clone())) {
            Some((K::Kw, s)) if s == "sig" => {
                self.i += 1;
                self.items(fr);
                true
            }
            Some((K::Kw, s)) if s == "functor" => {
                while let Some(t) = self.cur() {
                    if t.s == "=" || (t.k == K::Kw && ITEMS.contains(&t.s.as_str())) || closes(t) {
                        break;
                    }
                    self.i += 1;
                }
                false
            }
            Some((K::Id, _)) => {
                let (path, next) = self.path_at(self.i);
                names.push(path.clone());
                if fr.trait_ {
                    // `module type S = T with ...` extends T.
                    fr.extends
                        .push(path.rsplit('.').next().unwrap_or(&path).to_string());
                }
                self.i = next;
                self.skip_with_constraints();
                false
            }
            _ => {
                self.i = self.end_of(self.i, ITEMS).max(self.i);
                false
            }
        }
    }

    /// `with type t = int and type u = ...`, `with module M = N`: the `=` inside belongs to the
    /// constraint, a second one (the module's own) ends it.
    fn skip_with_constraints(&mut self) {
        while self.at_kw("with") || self.at_kw("and") {
            self.i += 1;
            let mut seen_eq = false;
            while let Some(t) = self.cur() {
                let stop = if t.k == K::Sym && (t.s == "=" || t.s == ":=") {
                    std::mem::replace(&mut seen_eq, true)
                } else if t.k == K::Kw && (t.s == "with" || t.s == "and") {
                    seen_eq
                } else {
                    closes(t)
                        || (t.k == K::Kw
                            && ITEMS.contains(&t.s.as_str())
                            && !matches!(t.s.as_str(), "and" | "type" | "module"))
                };
                if stop {
                    break;
                }
                if opens(t) {
                    self.skip_group();
                } else {
                    self.i += 1;
                }
            }
        }
    }

    // ---- values ----

    /// Splits `a -> b -> c` into parameter types and the result.
    fn sig_parts(&self, ty: &str) -> (Vec<String>, String) {
        let t = self.ty(ty);
        match t.strip_prefix("fn(") {
            Some(_) => {
                let parts = split_at_top(ty.trim(), "->");
                let mut v: Vec<String> = parts.iter().map(|p| self.ty(strip_label(p))).collect();
                let ret = v.pop().unwrap_or_default();
                (v, ret)
            }
            None => (Vec::new(), t),
        }
    }

    fn val_item(&mut self, fr: &mut Frame) {
        let (name, name_at, name_end) = match self.cur() {
            Some(t) if t.k == K::Id => (t.s.clone(), t.a, t.b),
            _ => {
                self.i = self.end_of(self.i, ITEMS).max(self.i + 1);
                return;
            }
        };
        self.i += 1;
        let end = self.end_of(self.i, ITEMS).max(self.i);
        let text = self.text(self.i, end);
        let text = text.trim_start().strip_prefix(':').unwrap_or("").trim();
        // `external f : t = "c_name"`: the type ends at the `=`.
        let ty_text = match find_top(text, '=') {
            Some(i) => &text[..i],
            None => text,
        };
        let sig_span = self.span(
            name_at,
            self.t
                .get(end.saturating_sub(1))
                .map_or(name_end, |t| t.b)
                .max(name_end),
        );
        let (params, ret) = self.sig_parts(ty_text);
        let is_fn = !params.is_empty();
        if is_fn || fr.kind == FK::Root {
            let m = Method {
                name: name.clone(),
                vis: Visibility::Public,
                receiver: if fr.kind == FK::Root {
                    None
                } else {
                    Some(String::new())
                },
                params: params
                    .into_iter()
                    .enumerate()
                    .map(|(i, ty)| Param {
                        name: format!("a{i}"),
                        ty,
                    })
                    .collect(),
                ret: Some(ret).filter(|r| !r.is_empty()),
                is_abstract: false,
                has_body: false,
                signature: squash_ws(
                    &self.clean[name_at
                        ..self
                            .t
                            .get(end.saturating_sub(1))
                            .map_or(name_end, |t| t.b)
                            .max(name_end)],
                ),
                span: sig_span,
                name_span: self.span(name_at, name_end),
                ..Default::default()
            };
            if fr.kind == FK::Root {
                if !self.has_ml {
                    self.out.function(self.cx, m);
                }
            } else {
                fr.methods.push(m);
            }
        } else {
            fr.fields.push(Field {
                name,
                ty: ret,
                vis: Visibility::Public,
                span: sig_span,
                doc: String::new(),
            });
        }
        self.i = end;
    }

    fn let_item(&mut self, fr: &mut Frame) {
        if self.at_kw("rec") {
            self.i += 1;
        }
        let head_start = self.i;
        let end = self.end_of(self.i, ITEMS).max(self.i);
        // The name: a lowercase identifier (not a pattern, `()` or an operator).
        let name_tok = self
            .cur()
            .cloned()
            .filter(|t| t.k == K::Id && t.s != "_" && !t.s.starts_with('\''));
        let Some(name_tok) = name_tok.filter(|t| {
            t.s.chars()
                .next()
                .is_some_and(|c| c.is_lowercase() || c == '_')
        }) else {
            self.i = end;
            return;
        };
        self.i += 1;
        // Parameters up to `:` or `=` at depth 0.
        let mut params: Vec<Param> = Vec::new();
        let mut unit_param = false;
        let mut j = self.i;
        let mut depth = 0i32;
        while let Some(t) = self.tok(j) {
            if j >= end {
                break;
            }
            if opens(t) {
                if depth == 0 {
                    // `(x : t)`, `~(x : t)`, `()`.
                    let start = j;
                    let mut d = 0;
                    let mut k = j;
                    while let Some(u) = self.tok(k) {
                        if opens(u) {
                            d += 1;
                        } else if closes(u) {
                            d -= 1;
                            if d == 0 {
                                break;
                            }
                        }
                        k += 1;
                    }
                    let inner = self.text(start + 1, k);
                    if inner.trim().is_empty() {
                        // `()`: a parameter that takes nothing, but the binding is a function.
                        unit_param = true;
                    } else {
                        params.extend(self.param_of(inner));
                    }
                    j = k + 1;
                    continue;
                }
                depth += 1;
            } else if closes(t) {
                depth -= 1;
            } else if depth == 0 && t.k == K::Sym && (t.s == ":" || t.s == "=") {
                break;
            } else if depth == 0 && t.k == K::Id && !t.s.starts_with('\'') {
                params.push(Param {
                    name: t.s.clone(),
                    ty: String::new(),
                });
            } else if depth == 0 && t.k == K::Sym && (t.s == "~" || t.s == "?") {
                // A label: the identifier after it is the parameter.
            } else if depth == 0 && t.k == K::Sym && t.s == "," {
                // `let a, b = ...`: a tuple pattern, not a binding.
                self.i = end;
                return;
            }
            j += 1;
        }
        let mut ret: Option<String> = None;
        let mut annotated_fn = false;
        if self.is(j, ":") {
            // The annotation runs to the `=` at depth 0.
            let mut k = j + 1;
            let mut d = 0;
            while let Some(t) = self.tok(k) {
                if k >= end {
                    break;
                }
                if opens(t) {
                    d += 1;
                } else if closes(t) {
                    d -= 1;
                } else if d == 0 && t.k == K::Sym && t.s == "=" {
                    break;
                }
                k += 1;
            }
            let ann = self.text(j + 1, k).to_string();
            let (ps, r) = self.sig_parts(&ann);
            if params.is_empty() && !ps.is_empty() {
                annotated_fn = true;
                params = ps
                    .into_iter()
                    .enumerate()
                    .map(|(i, ty)| Param {
                        name: format!("a{i}"),
                        ty,
                    })
                    .collect();
            }
            ret = Some(r).filter(|r| !r.is_empty());
            j = k;
        }
        let body_fun = self
            .tok(j + 1)
            .is_some_and(|t| t.k == K::Kw && (t.s == "fun" || t.s == "function"));
        let is_fn = !params.is_empty() || unit_param || annotated_fn || body_fun;
        let name = name_tok.s.clone();
        let vis = if name.starts_with('_') {
            Visibility::Private
        } else {
            Visibility::Public
        };
        let span = self.span(
            self.t[head_start.min(self.t.len() - 1)].a,
            self.t
                .get(end.saturating_sub(1))
                .map_or(name_tok.b, |t| t.b)
                .max(name_tok.b),
        );
        let name_span = self.span(name_tok.a, name_tok.b);
        let signature = squash_ws(
            &self.clean[name_tok.a
                ..self
                    .t
                    .get(j.min(self.t.len() - 1))
                    .map_or(name_tok.b, |t| t.a)
                    .max(name_tok.b)],
        );
        if is_fn {
            let m = Method {
                name,
                vis,
                receiver: if fr.kind == FK::Root {
                    None
                } else {
                    Some(String::new())
                },
                params,
                ret,
                has_body: true,
                signature,
                span,
                name_span,
                ..Default::default()
            };
            if fr.kind == FK::Root {
                self.out.function(self.cx, m);
            } else {
                fr.methods.push(m);
            }
        } else if fr.kind != FK::Root {
            fr.fields.push(Field {
                name,
                ty: ret.unwrap_or_default(),
                vis,
                span,
                doc: String::new(),
            });
        }
        self.i = end;
    }

    // ---- classes ----

    fn class(&mut self, _fr: &mut Frame) {
        let is_type = self.at_kw("type");
        if is_type {
            self.i += 1;
        }
        let mut virt = false;
        if self.at_kw("virtual") {
            virt = true;
            self.i += 1;
        }
        // Type parameters `['a, 'b]`.
        let mut generics = Vec::new();
        if self.is(self.i, "[") {
            let start = self.i;
            self.skip_group();
            generics = self
                .text(start + 1, self.i - 1)
                .split(',')
                .map(|g| g.trim().to_string())
                .filter(|g| !g.is_empty())
                .collect();
        }
        let Some(name_tok) = self.cur().cloned().filter(|t| t.k == K::Id) else {
            self.i = self.end_of(self.i, ITEMS).max(self.i + 1);
            return;
        };
        self.i += 1;
        let name = name_tok.s.clone();
        let shown = self.qualified(&name);
        let name_span = self.span(name_tok.a, name_tok.b);
        let (kind, label) = if is_type {
            (TypeKind::Trait, "class type")
        } else {
            (TypeKind::Struct, "class")
        };
        let mut c = Class::at(self.cx, &shown, kind, label, name_span, name_span);
        c.decl.is_abstract = virt;
        c.decl.generics = generics;
        let idx = self.out.fm.types.len();
        self.out.class(c);
        let idx = (self.out.fm.types.len() > idx).then_some(idx);
        self.register(&name);
        let end = self.end_of(self.i, ITEMS).max(self.i);
        let mut cf = Frame::new(FK::Object, idx, is_type);
        // Find `object` at depth 0 before the end; before it, the constructor parameters and annotation.
        let mut obj = None;
        let mut depth = 0i32;
        for (k, t) in self.t[self.i..end].iter().enumerate() {
            if depth == 0 && t.k == K::Kw && t.s == "object" {
                obj = Some(self.i + k);
                break;
            }
            if opens(t) {
                depth += 1;
            } else if closes(t) {
                depth -= 1;
            }
        }
        if let Some(j) = obj {
            self.i = j + 1;
            // `object (self : 'a)`.
            if self.is(self.i, "(") {
                self.skip_group();
            }
            self.scopes.push(Scope {
                qual: shown.clone(),
                types: HashSet::new(),
            });
            self.items(&mut cf);
            self.scopes.pop();
            // `class c : object ... end = object ... end`: the second body adds nothing new to show.
            if self.is(self.i, "=") {
                self.i = self.end_of(self.i, ITEMS).max(self.i);
            }
        } else {
            // `class b = a args` / `class b x = a x`: inherits the first class named after the `=`.
            if let Some(eq) = (self.i..end).find(|&j| self.is(j, "=")) {
                let (path, _) = self.path_at(eq + 1);
                if !path.is_empty() {
                    cf.extends
                        .push(path.rsplit('.').next().unwrap_or(&path).to_string());
                }
            }
        }
        self.i = self.i.max(end.min(self.i.max(end)));
        if let Some(idx) = idx {
            let d = &mut self.out.fm.types[idx];
            for e in std::mem::take(&mut cf.extends) {
                if !d.supertraits.contains(&e) {
                    d.supertraits.push(e);
                }
            }
            d.fields = std::mem::take(&mut cf.fields);
            let ms = std::mem::take(&mut cf.methods);
            if is_type {
                d.methods = ms;
            } else if !ms.is_empty() {
                self.out.methods_of(self.cx, &shown, ms, name_span);
            }
        }
        self.i = self.i.max(end.min(self.t.len()));
        if self.i > end {
            // The class body closed beyond the estimated end (nested items): stay after it.
        }
    }

    fn inherit(&mut self, fr: &mut Frame) {
        if self.at_kw("virtual") {
            self.i += 1;
        }
        let from = if self.is(self.i, "(") {
            self.i + 1
        } else {
            self.i
        };
        let (path, _) = self.path_at(from);
        if !path.is_empty() {
            fr.extends
                .push(path.rsplit('.').next().unwrap_or(&path).to_string());
        }
        self.i = self.end_of(self.i, OBJ_ITEMS).max(self.i);
    }

    fn instance_var(&mut self, fr: &mut Frame) {
        while self.cur().is_some_and(|t| {
            t.k == K::Kw && matches!(t.s.as_str(), "mutable" | "virtual" | "private")
        }) || self.is(self.i, "!")
        {
            self.i += 1;
        }
        let Some(name_tok) = self.cur().cloned().filter(|t| t.k == K::Id) else {
            self.i = self.end_of(self.i, OBJ_ITEMS).max(self.i + 1);
            return;
        };
        self.i += 1;
        let end = self.end_of(self.i, OBJ_ITEMS).max(self.i);
        let mut ty = String::new();
        if self.is(self.i, ":") {
            let mut k = self.i + 1;
            let mut d = 0;
            while k < end {
                let t = &self.t[k];
                if opens(t) {
                    d += 1;
                } else if closes(t) {
                    d -= 1;
                } else if d == 0 && t.k == K::Sym && t.s == "=" {
                    break;
                }
                k += 1;
            }
            ty = self.ty(self.text(self.i + 1, k));
        }
        let span = self.span(
            name_tok.a,
            self.t
                .get(end.saturating_sub(1))
                .map_or(name_tok.b, |t| t.b)
                .max(name_tok.b),
        );
        if !fr.fields.iter().any(|f| f.name == name_tok.s) {
            fr.fields.push(Field {
                name: name_tok.s,
                ty,
                vis: Visibility::Private,
                span,
                doc: String::new(),
            });
        }
        self.i = end;
    }

    fn method(&mut self, fr: &mut Frame) {
        let (mut private, mut virt) = (false, false);
        while self
            .cur()
            .is_some_and(|t| t.k == K::Kw && matches!(t.s.as_str(), "private" | "virtual"))
            || self.is(self.i, "!")
        {
            private |= self.at_kw("private");
            virt |= self.at_kw("virtual");
            self.i += 1;
        }
        let Some(name_tok) = self.cur().cloned().filter(|t| t.k == K::Id) else {
            self.i = self.end_of(self.i, OBJ_ITEMS).max(self.i + 1);
            return;
        };
        self.i += 1;
        let end = self.end_of(self.i, OBJ_ITEMS).max(self.i);
        let mut params: Vec<Param> = Vec::new();
        let mut j = self.i;
        while j < end {
            let t = &self.t[j];
            if t.k == K::Sym && (t.s == ":" || t.s == "=") {
                break;
            }
            if opens(t) {
                let start = j;
                let mut d = 0;
                let mut k = j;
                while k < end {
                    if opens(&self.t[k]) {
                        d += 1;
                    } else if closes(&self.t[k]) {
                        d -= 1;
                        if d == 0 {
                            break;
                        }
                    }
                    k += 1;
                }
                let inner = self.text(start + 1, k);
                if !inner.trim().is_empty() {
                    params.extend(self.param_of(inner));
                }
                j = k + 1;
                continue;
            }
            if t.k == K::Id && !t.s.starts_with('\'') {
                params.push(Param {
                    name: t.s.clone(),
                    ty: String::new(),
                });
            }
            j += 1;
        }
        let mut ret = None;
        if self.is(j, ":") {
            let mut k = j + 1;
            let mut d = 0;
            while k < end {
                let t = &self.t[k];
                if opens(t) {
                    d += 1;
                } else if closes(t) {
                    d -= 1;
                } else if d == 0 && t.k == K::Sym && t.s == "=" {
                    break;
                }
                k += 1;
            }
            let ann = self.text(j + 1, k).to_string();
            let (ps, r) = self.sig_parts(&ann);
            if params.is_empty() {
                params = ps
                    .into_iter()
                    .enumerate()
                    .map(|(i, ty)| Param {
                        name: format!("a{i}"),
                        ty,
                    })
                    .collect();
            }
            ret = Some(r).filter(|r| !r.is_empty());
        }
        let span = self.span(
            name_tok.a,
            self.t
                .get(end.saturating_sub(1))
                .map_or(name_tok.b, |t| t.b)
                .max(name_tok.b),
        );
        fr.methods.push(Method {
            name: name_tok.s.clone(),
            vis: if private {
                Visibility::Private
            } else {
                Visibility::Public
            },
            receiver: Some("self".into()),
            params,
            ret,
            is_abstract: virt,
            has_body: !virt,
            signature: squash_ws(self.text(self.i - 1, j.min(end).max(self.i))),
            span,
            name_span: self.span(name_tok.a, name_tok.b),
            ..Default::default()
        });
        self.i = end;
    }

    /// A parameter written in parentheses: `x : t`, `(module M : S)`, `(a, b)`, `x = default`.
    fn param_of(&self, inner: &str) -> Option<Param> {
        let inner = inner.trim();
        if inner.starts_with("type ") {
            return None;
        }
        let (pat, ty) = match find_top(inner, ':') {
            Some(i) => (inner[..i].trim(), self.ty(&inner[i + 1..])),
            None => (inner, String::new()),
        };
        let pat = pat.trim_start_matches(['~', '?']);
        let pat = pat
            .strip_prefix('(')
            .and_then(|p| p.strip_suffix(')'))
            .unwrap_or(pat)
            .trim();
        if let Some(m) = pat.strip_prefix("module ") {
            let mut it = m.splitn(2, ':');
            let name = it.next().unwrap_or("").trim().to_string();
            let sig = it
                .next()
                .map(|s| self.path_ref(s.trim()))
                .unwrap_or_default();
            return Some(Param {
                name,
                ty: if sig.is_empty() { ty } else { sig },
            });
        }
        let name = pat.split(['=', ' ']).next().unwrap_or("").to_string();
        Some(Param {
            name: if name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                name
            } else {
                "_".into()
            },
            ty,
        })
    }

    // ---- type expressions ----

    /// The type `t` in the model's notation (`a list` is `Vec<a>`, `a -> b` is `fn(a) -> b`...).
    fn ty(&self, t: &str) -> String {
        let t = strip_poly(t.trim());
        if t.is_empty() {
            return String::new();
        }
        let arrows = split_at_top(t, "->");
        if arrows.len() > 1 {
            let (last, params) = arrows.split_last().expect("non-empty");
            return format!(
                "fn({}) -> {}",
                params
                    .iter()
                    .map(|p| self.ty(strip_label(p)))
                    .collect::<Vec<_>>()
                    .join(", "),
                self.ty(last)
            );
        }
        let tuple = split_at_top(t, "*");
        if tuple.len() > 1 {
            return format!(
                "({})",
                tuple
                    .into_iter()
                    .map(|p| self.ty(p))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if let Some(m) = t.strip_prefix("(module ").and_then(|r| r.strip_suffix(')')) {
            return self.path_ref(m.split_whitespace().next().unwrap_or(""));
        }
        let un = unwrap_parens(t);
        if un != t {
            return self.ty(un);
        }
        if let Some(m) = t.strip_prefix("module ") {
            return self.path_ref(m.split_whitespace().next().unwrap_or(""));
        }
        if let Some(m) = t.strip_prefix("(module ").and_then(|r| r.strip_suffix(')')) {
            let name = m.split_whitespace().next().unwrap_or("");
            return self.path_ref(name);
        }
        if t.starts_with('[') || t.starts_with('<') || t.starts_with('#') {
            return "_".into();
        }
        // Postfix application: `int list`, `(string, int) Hashtbl.t`.
        let parts = top_words(t);
        match parts.as_slice() {
            [] => String::new(),
            [one] => {
                if one.starts_with('(') && one.ends_with(')') {
                    // `(a, b)` alone: a tuple of arguments.
                    let items = split_top(&one[1..one.len() - 1], ',');
                    return if items.len() > 1 {
                        format!(
                            "({})",
                            items
                                .into_iter()
                                .map(|p| self.ty(p))
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    } else {
                        self.ty(&one[1..one.len() - 1])
                    };
                }
                self.path_ref(one)
            }
            [rest @ .., head] => {
                let arg_text = rest.join(" ");
                let args: Vec<String> =
                    if rest.len() == 1 && rest[0].starts_with('(') && rest[0].ends_with(')') {
                        split_top(&rest[0][1..rest[0].len() - 1], ',')
                            .into_iter()
                            .map(|a| self.ty(a))
                            .collect()
                    } else {
                        vec![self.ty(&arg_text)]
                    };
                let last = head.rsplit('.').next().unwrap_or(head);
                let wrap = match (head.as_str(), last) {
                    (_, "list" | "array" | "seq" | "option_list")
                        if !head.contains('.') || head.starts_with("Stdlib") =>
                    {
                        "Vec"
                    }
                    (
                        "Seq.t" | "Queue.t" | "Stack.t" | "Set.t" | "List.t" | "Array.t"
                        | "Dynarray.t" | "Deque.t",
                        _,
                    ) => "Vec",
                    (_, "option") => "Option",
                    (_, "ref") | (_, "lazy_t") | ("Lazy.t", _) | ("Atomic.t", _) => "Box",
                    ("Hashtbl.t" | "Map.t" | "Hashtbl.t'", _) => "HashMap",
                    (_, "result") => "Result",
                    _ => "",
                };
                if !wrap.is_empty() {
                    return format!("{wrap}<{}>", args.join(", "));
                }
                format!("{}<{}>", self.path_ref(head), args.join(", "))
            }
        }
    }

    /// A written type name: the declared type it means (`t` inside `Make` is `Make::t`), or as written.
    fn path_ref(&self, name: &str) -> String {
        if name.contains('.') {
            return name.to_string();
        }
        for s in self.scopes.iter().rev() {
            if s.types.contains(name) {
                return if s.qual.is_empty() {
                    name.to_string()
                } else {
                    format!("{}.{name}", s.qual)
                };
            }
        }
        name.to_string()
    }
}

// ---- text helpers --------------------------------------------------------------------------------

/// `t` without a polymorphic prefix: `type a b. t` and `'a 'b. t`.
fn strip_poly(t: &str) -> &str {
    let rest = t.strip_prefix("type ");
    let from = rest.unwrap_or(t);
    if let Some(i) = from.find('.') {
        let vars = &from[..i];
        let ok = !vars.trim().is_empty()
            && vars.split_whitespace().all(|w| {
                (rest.is_some() && w.chars().all(|c| c.is_alphanumeric() || c == '_'))
                    || (w.starts_with('\'')
                        && w[1..].chars().all(|c| c.is_alphanumeric() || c == '_'))
            });
        if ok {
            return from[i + 1..].trim();
        }
    }
    t
}

/// Whether `rhs` starts with a constructor (`A`, `A of ...`, `A : ...`), not a module path (`M.t`).
fn starts_with_constructor(rhs: &str) -> bool {
    if !rhs.chars().next().is_some_and(char::is_uppercase) {
        return false;
    }
    let end = rhs
        .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '\''))
        .unwrap_or(rhs.len());
    !rhs[end..].starts_with('.')
}

fn strip_kw<'a>(t: &'a str, kw: &str) -> &'a str {
    t.strip_prefix(kw)
        .filter(|r| r.is_empty() || r.starts_with(char::is_whitespace))
        .map_or(t, str::trim_start)
}

fn keyword<'a>(t: &'a str, kw: &str) -> Option<&'a str> {
    t.strip_prefix(kw)
        .filter(|r| r.is_empty() || r.starts_with(char::is_whitespace))
        .map(str::trim_start)
}

/// `~lab:t` / `?lab:t` without its label.
fn strip_label(p: &str) -> &str {
    let p = p.trim();
    if (p.starts_with('~') || p.starts_with('?'))
        && let Some(i) = p.find(':')
    {
        return p[i + 1..].trim();
    }
    // `lab:t` (a label without a mark).
    if let Some(i) = p.find(':')
        && p[..i].chars().all(|c| c.is_alphanumeric() || c == '_')
        && !p.starts_with('(')
        && !p[..i].is_empty()
    {
        return p[i + 1..].trim();
    }
    p
}

fn find_top(s: &str, ch: char) -> Option<usize> {
    let mut depth = 0i32;
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            c if c == ch && depth == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

fn split_top(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0i32, 0);
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            c if c == sep && depth == 0 => {
                out.push(s[start..i].trim());
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    if !s[start..].trim().is_empty() {
        out.push(s[start..].trim());
    }
    out
}

/// The parts of `t` split at top-level `sep` (`*`, `->`).
fn split_at_top<'a>(t: &'a str, sep: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let (mut depth, mut start, mut i) = (0i32, 0, 0);
    let b = t.as_bytes();
    while i < b.len() {
        match b[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ if depth == 0 && b[i..].starts_with(sep.as_bytes()) => {
                out.push(t[start..i].trim());
                i += sep.len();
                start = i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out.push(t[start..].trim());
    out
}

fn unwrap_parens(t: &str) -> &str {
    let t = t.trim();
    if t.starts_with('(') && t.ends_with(')') {
        let mut depth = 0;
        for (i, c) in t.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 && i + 1 < t.len() {
                        return t;
                    }
                }
                _ => {}
            }
        }
        let inner = t[1..t.len() - 1].trim();
        // `(a, b)` keeps its parentheses: it is an argument list or a tuple.
        if split_top(inner, ',').len() > 1 {
            return t;
        }
        return inner;
    }
    t
}

/// The space separated words of `t` outside brackets.
fn top_words(t: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let (mut depth, mut cur) = (0i32, String::new());
    for ch in t.chars() {
        match ch {
            '(' | '[' | '{' => {
                depth += 1;
                cur.push(ch);
            }
            ')' | ']' | '}' => {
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
    parts
}

#[cfg(test)]
mod kit10_tests {
    use super::*;

    #[test]
    // Ticket: kit10.
    fn split_at_top_keeps_non_ascii_text_intact() {
        assert_eq!(split_at_top("\u{E9}tage * int", "*"), ["\u{E9}tage", "int"]);
    }
}
