//! What a field's type says about the relation to the types it names:
//! owned (composition), shared (aggregation) or borrowed (association),
//! and how many.  `Vec<Box<Node>>` owns any number of `Node`s,
//! `Option<Rc<Cell>>` shares at most one `Cell`, `&'a Parser` refers to one.
//!
//! The type is read from its text with a small tokenizer, so this works for
//! any frontend whose types look like Rust's (paths, `<...>` arguments,
//! references, slices, arrays and tuples); other languages bring their own.

/// How a field holds what its type names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ownership {
    Owned,
    Shared,
    Borrowed,
}

/// A type named inside a field's type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeUse {
    /// Its path as written, without arguments (`Node`, `crate::a::Node`).
    pub path: String,
    pub kind: Ownership,
    /// `1`, `0..1`, `*` or an array's length.
    pub multiplicity: String,
}

/// Wrappers that hold one value the way their argument says.
const TRANSPARENT: &[&str] = &[
    "Box",
    "RefCell",
    "Cell",
    "Mutex",
    "RwLock",
    "Pin",
    "Cow",
    "ManuallyDrop",
    "MaybeUninit",
    "UnsafeCell",
    "OnceCell",
    "OnceLock",
    "Lazy",
    "LazyCell",
    "LazyLock",
    "Wrapping",
    "Reverse",
    "AssertUnwindSafe",
];
const SHARED: &[&str] = &["Rc", "Arc"];
const WEAK: &[&str] = &["Weak"];
/// Markers that name a type without holding one.
const MARKERS: &[&str] = &["PhantomData", "PhantomPinned"];
const MANY: &[&str] = &[
    "Vec",
    "VecDeque",
    "LinkedList",
    "HashSet",
    "BTreeSet",
    "BinaryHeap",
    "SmallVec",
    "IndexSet",
    "ThinVec",
    "ArrayVec",
];
/// Maps: the values count (the keys only qualify them).
const MAPS: &[&str] = &["HashMap", "BTreeMap", "IndexMap"];
const OPTIONAL: &[&str] = &["Option"];

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Lifetime,
    Sym(char),
    PathSep,
    Number(String),
}

fn tokenize(s: &str) -> Vec<Tok> {
    let cs: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == ':' && cs.get(i + 1) == Some(&':') {
            out.push(Tok::PathSep);
            i += 2;
        } else if c == '.'
            && matches!(out.last(), Some(Tok::Ident(_)))
            && cs
                .get(i + 1)
                .is_some_and(|n| n.is_alphabetic() || *n == '_')
        {
            // `Module.name` (OCaml, Haskell...): a path.
            out.push(Tok::PathSep);
            i += 1;
        } else if c == '\'' {
            i += 1;
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            out.push(Tok::Lifetime);
        } else if c.is_ascii_digit() {
            let start = i;
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            out.push(Tok::Number(cs[start..i].iter().collect()));
        } else if c == 'r'
            && cs.get(i + 1) == Some(&'#')
            && cs
                .get(i + 2)
                .is_some_and(|n| n.is_alphabetic() || *n == '_')
        {
            // A raw identifier is the identifier itself.
            i += 2;
        } else if c.is_alphabetic() || c == '_' || c == '$' {
            let start = i;
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_' || cs[i] == '$') {
                i += 1;
            }
            out.push(Tok::Ident(cs[start..i].iter().collect()));
        } else {
            out.push(Tok::Sym(c));
            i += 1;
        }
    }
    out
}

/// A parsed type: what the relations need.
#[derive(Clone, Debug, PartialEq)]
enum Ty {
    Path {
        path: Vec<String>,
        args: Vec<Ty>,
    },
    Ref(Box<Ty>),
    /// `[T; N]` (`Some(N)`) or `[T]`.
    Array(Box<Ty>, Option<String>),
    Tuple(Vec<Ty>),
    /// `dyn A + B`, `impl A + B`.
    Bounds(Vec<Ty>),
    /// `fn(...)`, `!`, `_` and other things that name nothing.
    Other,
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }
    fn eat_sym(&mut self, c: char) -> bool {
        if self.peek() == Some(&Tok::Sym(c)) {
            self.at += 1;
            true
        } else {
            false
        }
    }
    fn eat_ident(&mut self, w: &str) -> bool {
        if matches!(self.peek(), Some(Tok::Ident(x)) if x == w) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn ty(&mut self) -> Ty {
        // Leading lifetimes and `mut`/`const`/`dyn`/`impl`.
        match self.peek().cloned() {
            None => Ty::Other,
            Some(Tok::Sym('&')) => {
                self.at += 1;
                while matches!(self.peek(), Some(Tok::Lifetime)) {
                    self.at += 1;
                }
                self.eat_ident("mut");
                Ty::Ref(Box::new(self.ty()))
            }
            Some(Tok::Sym('*')) => {
                self.at += 1;
                if !self.eat_ident("const") {
                    self.eat_ident("mut");
                }
                Ty::Ref(Box::new(self.ty()))
            }
            Some(Tok::Sym('[')) => {
                self.at += 1;
                let inner = self.ty();
                let mut len = None;
                if self.eat_sym(';') {
                    let mut n = String::new();
                    let mut depth = 0;
                    while let Some(t) = self.peek().cloned() {
                        match t {
                            Tok::Sym(']') if depth == 0 => break,
                            Tok::Sym('[') | Tok::Sym('(') | Tok::Sym('{') => depth += 1,
                            Tok::Sym(']') | Tok::Sym(')') | Tok::Sym('}') => depth -= 1,
                            _ => {}
                        }
                        n.push_str(&match t {
                            Tok::Ident(s) | Tok::Number(s) => s,
                            Tok::Sym(c) => c.to_string(),
                            Tok::PathSep => "::".into(),
                            Tok::Lifetime => "'_".into(),
                        });
                        self.at += 1;
                    }
                    len = Some(n);
                }
                self.eat_sym(']');
                Ty::Array(Box::new(inner), len)
            }
            Some(Tok::Sym('(')) => {
                self.at += 1;
                let mut items = Vec::new();
                while !self.eat_sym(')') {
                    if self.peek().is_none() {
                        break;
                    }
                    items.push(self.ty());
                    if !self.eat_sym(',') && !matches!(self.peek(), Some(Tok::Sym(')'))) {
                        self.at += 1;
                    }
                }
                Ty::Tuple(items)
            }
            Some(Tok::Ident(w)) if w == "dyn" || w == "impl" => {
                self.at += 1;
                Ty::Bounds(self.bounds())
            }
            Some(Tok::Ident(w)) if w == "fn" || w == "unsafe" || w == "extern" => {
                self.skip_fn();
                Ty::Other
            }
            Some(Tok::Sym('<')) => {
                // `<T as Trait>::Assoc`: names T and Trait, loosely.
                self.at += 1;
                let a = self.ty();
                self.eat_ident("as");
                let b = if matches!(self.peek(), Some(Tok::Sym('>'))) {
                    Ty::Other
                } else {
                    self.ty()
                };
                self.eat_sym('>');
                while self.peek() == Some(&Tok::PathSep) {
                    self.at += 1;
                    self.at += 1;
                }
                Ty::Tuple(vec![Ty::Ref(Box::new(a)), Ty::Ref(Box::new(b))])
            }
            Some(Tok::Ident(_)) | Some(Tok::PathSep) => self.path_ty(),
            Some(_) => {
                self.at += 1;
                Ty::Other
            }
        }
    }

    fn bounds(&mut self) -> Vec<Ty> {
        let mut out = Vec::new();
        loop {
            match self.peek() {
                Some(Tok::Lifetime) => self.at += 1,
                Some(Tok::Sym('?')) => {
                    self.at += 1;
                    self.path_ty();
                }
                Some(Tok::Sym('(')) => {
                    self.at += 1;
                    out.extend(self.bounds());
                    self.eat_sym(')');
                }
                Some(Tok::Ident(_)) | Some(Tok::PathSep) => out.push(self.path_ty()),
                _ => break,
            }
            if !self.eat_sym('+') {
                break;
            }
        }
        out
    }

    fn skip_fn(&mut self) {
        // `fn(A, B) -> R`, with `unsafe extern "C"` before it.
        while let Some(t) = self.peek().cloned() {
            self.at += 1;
            if t == Tok::Sym('(') {
                let mut depth = 1;
                while depth > 0 {
                    match self.peek() {
                        Some(Tok::Sym('(')) => depth += 1,
                        Some(Tok::Sym(')')) => depth -= 1,
                        None => return,
                        _ => {}
                    }
                    self.at += 1;
                }
                if self.eat_sym('-') && self.eat_sym('>') {
                    self.ty();
                }
                return;
            }
        }
    }

    fn path_ty(&mut self) -> Ty {
        let mut path = Vec::new();
        let mut args = Vec::new();
        if self.peek() == Some(&Tok::PathSep) {
            self.at += 1;
        }
        while let Some(Tok::Ident(w)) = self.peek().cloned() {
            self.at += 1;
            path.push(w);
            // Arguments: `<...>` (or `(...) -> R` of the Fn traits).
            if self.peek() == Some(&Tok::PathSep)
                && matches!(self.toks.get(self.at + 1), Some(Tok::Sym('<')))
            {
                self.at += 1;
            }
            if self.eat_sym('<') {
                args.clear();
                while !self.eat_sym('>') {
                    if self.peek().is_none() {
                        break;
                    }
                    match self.peek() {
                        Some(Tok::Lifetime) => self.at += 1,
                        // `Item = T`
                        Some(Tok::Ident(_))
                            if self.toks.get(self.at + 1) == Some(&Tok::Sym('=')) =>
                        {
                            self.at += 2;
                            args.push(self.ty());
                        }
                        Some(Tok::Number(_)) | Some(Tok::Sym('{')) => {
                            self.at += 1;
                        }
                        _ => args.push(self.ty()),
                    }
                    if !self.eat_sym(',') && !matches!(self.peek(), Some(Tok::Sym('>'))) {
                        self.at += 1;
                    }
                }
            } else if self.peek() == Some(&Tok::Sym('('))
                && path
                    .last()
                    .is_some_and(|l| l == "Fn" || l == "FnMut" || l == "FnOnce")
            {
                self.at -= 1;
                self.skip_fn();
                return Ty::Other;
            }
            if self.peek() == Some(&Tok::PathSep) {
                self.at += 1;
                continue;
            }
            break;
        }
        if path.is_empty() {
            return Ty::Other;
        }
        Ty::Path { path, args }
    }
}

fn parse(s: &str) -> Ty {
    let mut p = Parser {
        toks: tokenize(s),
        at: 0,
    };
    p.ty()
}

/// Combines an outer multiplicity with an inner one.
fn combine(outer: &str, inner: &str) -> String {
    match (outer, inner) {
        ("1", x) => x.to_string(),
        (x, "1") => x.to_string(),
        ("0..1", "0..1") => "0..1".into(),
        _ => "*".into(),
    }
}

fn collect(t: &Ty, kind: Ownership, mult: &str, out: &mut Vec<TypeUse>) {
    match t {
        Ty::Path { path, args } => {
            let last = path.last().map(String::as_str).unwrap_or_default();
            // A wrapper only with its arguments (a project's own `Cell` is a
            // type of its own).
            let generic_std = !args.is_empty()
                && (path.len() == 1
                    || matches!(
                        path.first().map(String::as_str),
                        Some("std" | "core" | "alloc")
                    ));
            if generic_std && TRANSPARENT.contains(&last) {
                for a in args {
                    collect(a, kind, mult, out);
                }
            } else if generic_std && SHARED.contains(&last) {
                let k = if kind == Ownership::Borrowed {
                    kind
                } else {
                    Ownership::Shared
                };
                for a in args {
                    collect(a, k, mult, out);
                }
            } else if generic_std && (WEAK.contains(&last) || MARKERS.contains(&last)) {
                // A `Weak` may have lost its target: at most one.
                let m = if WEAK.contains(&last) {
                    combine(mult, "0..1")
                } else {
                    mult.to_string()
                };
                for a in args {
                    collect(a, Ownership::Borrowed, &m, out);
                }
            } else if generic_std && OPTIONAL.contains(&last) {
                let m = combine(mult, "0..1");
                for a in args {
                    collect(a, kind, &m, out);
                }
            } else if generic_std && MANY.contains(&last) {
                let m = combine(mult, "*");
                for a in args {
                    collect(a, kind, &m, out);
                }
            } else if generic_std && MAPS.contains(&last) {
                let m = combine(mult, "*");
                if let Some(v) = args.get(1) {
                    collect(v, kind, &m, out);
                }
                if let Some(k) = args.first() {
                    collect(k, Ownership::Borrowed, &m, out);
                }
            } else {
                out.push(TypeUse {
                    path: path.join("::"),
                    kind,
                    multiplicity: mult.to_string(),
                });
                // A generic type's arguments: held the same way.
                for a in args {
                    collect(a, kind, mult, out);
                }
            }
        }
        Ty::Ref(inner) => collect(inner, Ownership::Borrowed, mult, out),
        Ty::Array(inner, len) => {
            let m = match len {
                Some(n) if mult == "1" => n.clone(),
                _ => combine(mult, "*"),
            };
            collect(inner, kind, &m, out)
        }
        Ty::Tuple(items) => {
            for i in items {
                collect(i, kind, mult, out);
            }
        }
        Ty::Bounds(bs) => {
            for b in bs {
                collect(b, Ownership::Borrowed, mult, out);
            }
        }
        Ty::Other => {}
    }
}

/// The types `ty` names, and how it holds each.
pub fn analyze(ty: &str) -> Vec<TypeUse> {
    let mut out = Vec::new();
    collect(&parse(ty), Ownership::Owned, "1", &mut out);
    out
}

/// A bound's path without arguments (`Iterator<Item = u8>` is `Iterator`).
pub fn base_path(ty: &str) -> String {
    fn of(t: &Ty) -> String {
        match t {
            Ty::Path { path, .. } => path.join("::"),
            Ty::Bounds(b) => b.first().map(of).unwrap_or_default(),
            // `impl Trait for &Type`: the type.
            Ty::Ref(inner) => of(inner),
            _ => String::new(),
        }
    }
    of(&parse(ty))
}

/// The last segment of a path without arguments (`a::Foo<T>` is `Foo`).
pub fn base_name(ty: &str) -> String {
    let p = base_path(ty);
    p.rsplit("::").next().unwrap_or_default().to_string()
}

/// What a type alias stands for: its parameters (`T`, `T: Clone`, `'a`,
/// `const N: usize`, as declared) and the type it names.
pub type AliasDef = (Vec<String>, String);

/// The name a generic parameter declares (`T: Clone` is `T`); lifetimes
/// and `const` parameters are not types.
fn param_name(p: &str) -> Option<String> {
    let p = p.trim();
    if p.starts_with('\'') || p.starts_with("const ") {
        return None;
    }
    let n: String = p
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!n.is_empty()).then_some(n)
}

/// Replaces the identifiers of `text` named in `map`.
fn subst_idents(text: &str, map: &[(String, String)]) -> String {
    let cs: Vec<char> = text.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < cs.len() {
        let c = cs[i];
        if c == '\'' || c.is_alphabetic() || c == '_' {
            let start = i;
            i += 1;
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            let w: String = cs[start..i].iter().collect();
            let after_sep = start >= 2 && cs[start - 1] == ':' && cs[start - 2] == ':';
            match map.iter().find(|(k, _)| *k == w) {
                Some((_, v)) if !after_sep => out.push_str(v),
                _ => out.push_str(&w),
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// `ty` with the type aliases written out (`Shared<Node>` with
/// `type Shared<T> = Rc<RefCell<T>>` is `Rc<RefCell<Node>>`), so the
/// relations say how the alias holds what it names, not the alias's
/// argument as if it were held directly. `lookup` answers for a path as
/// written. Expansion stops after a few levels (recursive aliases).
pub fn expand_aliases(ty: &str, lookup: &dyn Fn(&str) -> Option<AliasDef>) -> String {
    let mut cur = ty.to_string();
    for _ in 0..4 {
        let (next, changed) = expand_once(&cur, lookup);
        cur = next;
        if !changed {
            break;
        }
    }
    cur
}

fn expand_once(ty: &str, lookup: &dyn Fn(&str) -> Option<AliasDef>) -> (String, bool) {
    let cs: Vec<char> = ty.chars().collect();
    let (mut out, mut i, mut changed) = (String::new(), 0, false);
    while i < cs.len() {
        let c = cs[i];
        if c == '\'' {
            out.push(c);
            i += 1;
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                out.push(cs[i]);
                i += 1;
            }
            continue;
        }
        if !(c.is_alphabetic() || c == '_') {
            out.push(c);
            i += 1;
            continue;
        }
        let start = i;
        loop {
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            if i + 2 < cs.len()
                && cs[i] == ':'
                && cs[i + 1] == ':'
                && (cs[i + 2].is_alphabetic() || cs[i + 2] == '_')
            {
                i += 2;
                continue;
            }
            break;
        }
        let path: String = cs[start..i].iter().collect();
        // `<args>` right after the path.
        let mut args: Vec<String> = Vec::new();
        let mut end = i;
        if cs.get(i) == Some(&'<') {
            let (mut depth, mut j, mut cur) = (1, i + 1, String::new());
            while j < cs.len() {
                let ch = cs[j];
                let arrow = ch == '>' && j > 0 && cs[j - 1] == '-';
                match ch {
                    '<' | '(' | '[' => depth += 1,
                    '>' if !arrow => depth -= 1,
                    ')' | ']' => depth -= 1,
                    _ => {}
                }
                if depth == 0 {
                    break;
                }
                if ch == ',' && depth == 1 {
                    args.push(std::mem::take(&mut cur));
                } else {
                    cur.push(ch);
                }
                j += 1;
            }
            if depth == 0 {
                if !cur.trim().is_empty() {
                    args.push(cur);
                }
                end = j + 1;
            } else {
                args.clear();
            }
        }
        match lookup(&path) {
            Some((params, body)) => {
                let names: Vec<String> = params.iter().filter_map(|p| param_name(p)).collect();
                let type_args: Vec<String> = args
                    .iter()
                    .map(|a| a.trim().to_string())
                    .filter(|a| !a.starts_with('\''))
                    .collect();
                let map: Vec<(String, String)> = names.into_iter().zip(type_args).collect();
                out.push('(');
                out.push_str(&subst_idents(&body, &map));
                out.push(')');
                // `(T)` parses as the type inside the parentheses? Tuples of one
                // item, so keep it a plain group.
                i = end;
                changed = true;
            }
            None => out.push_str(&path),
        }
    }
    (out, changed)
}

/// The parameters of a method's `<T: Clone, 'a, const N: usize>` as written.
pub fn split_generics(g: &str) -> Vec<String> {
    let g = g.trim();
    let Some(inner) = g.strip_prefix('<').and_then(|x| x.strip_suffix('>')) else {
        return Vec::new();
    };
    let (mut out, mut depth, mut cur) = (Vec::new(), 0, String::new());
    for c in inner.chars() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}
