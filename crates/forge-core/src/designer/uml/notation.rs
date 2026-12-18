//! The words of a diagram that depend on the project's language: types in
//! the language's own notation (the model keeps Rust's for every
//! language), what "hide std traits" hides, and how a module is named.
//! `lang` is the language id (`rust`, `python`, `haskell`...); an empty or
//! unknown id means Rust, so nothing changes for it.

/// A type read from the model's (Rust-like) text.
#[derive(Clone, Debug, PartialEq)]
enum Ty {
    /// `Name` or `Name<A, B>`.
    Named(String, Vec<Ty>),
    /// `&T`, `&mut T`.
    Ref(Box<Ty>),
    /// `*const T`.
    Ptr(Box<Ty>),
    /// `(A, B)`, `()`.
    Tuple(Vec<Ty>),
    /// `[T]`.
    Slice(Box<Ty>),
    /// `[T; N]`.
    Array(Box<Ty>, String),
    /// `fn(A, B) -> C`.
    Func(Vec<Ty>, Option<Box<Ty>>),
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    depth: u32,
}

impl<'a> Parser<'a> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn eat(&mut self, t: &str) -> bool {
        self.ws();
        if self.s[self.i..].starts_with(t.as_bytes()) {
            self.i += t.len();
            true
        } else {
            false
        }
    }
    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.s.get(self.i).copied()
    }
    fn word(&mut self) -> String {
        self.ws();
        let st = self.i;
        while self.i < self.s.len()
            && (self.s[self.i].is_ascii_alphanumeric()
                || matches!(self.s[self.i], b'_' | b':' | b'.' | b'\'' | b'$' | b'#'))
            || (self.i < self.s.len() && self.s[self.i] >= 0x80)
        {
            self.i += 1;
        }
        String::from_utf8_lossy(&self.s[st..self.i]).into_owned()
    }
    fn list(&mut self, close: u8) -> Option<Vec<Ty>> {
        let mut out = Vec::new();
        loop {
            if self.peek()? == close {
                self.i += 1;
                return Some(out);
            }
            out.push(self.ty()?);
            if self.peek()? == b',' {
                self.i += 1;
            }
        }
    }
    /// EXT-08: a depth limit, so a hostile or generated type cannot overflow the stack.
    fn ty(&mut self) -> Option<Ty> {
        self.depth += 1;
        let r = if self.depth > 64 {
            None
        } else {
            self.ty_inner()
        };
        self.depth -= 1;
        r
    }
    fn ty_inner(&mut self) -> Option<Ty> {
        match self.peek()? {
            b'&' => {
                self.i += 1;
                self.ws();
                if self.peek()? == b'\'' {
                    self.word();
                }
                if self.s[self.i..].starts_with(b"mut ") {
                    self.i += 4;
                }
                Some(Ty::Ref(Box::new(self.ty()?)))
            }
            b'*' => {
                self.i += 1;
                if !self.eat("const ") {
                    self.eat("mut ");
                }
                Some(Ty::Ptr(Box::new(self.ty()?)))
            }
            b'(' => {
                self.i += 1;
                Some(Ty::Tuple(self.list(b')')?))
            }
            b'[' => {
                self.i += 1;
                let inner = self.ty()?;
                if self.eat(";") {
                    let st = self.i;
                    while self.peek()? != b']' {
                        self.i += 1;
                    }
                    let n = String::from_utf8_lossy(&self.s[st..self.i])
                        .trim()
                        .to_string();
                    self.i += 1;
                    Some(Ty::Array(Box::new(inner), n))
                } else if self.eat("]") {
                    Some(Ty::Slice(Box::new(inner)))
                } else {
                    None
                }
            }
            _ => {
                let mut w = self.word();
                if w.is_empty() {
                    return None;
                }
                if matches!(w.as_str(), "dyn" | "impl" | "mut" | "const") {
                    return self.ty();
                }
                if (w == "fn" || w == "Fn" || w == "FnMut" || w == "FnOnce")
                    && self.peek() == Some(b'(')
                {
                    self.i += 1;
                    let params = self.list(b')')?;
                    let ret = if self.eat("->") {
                        Some(Box::new(self.ty()?))
                    } else {
                        None
                    };
                    return Some(Ty::Func(params, ret));
                }
                // `a::B<C>`: the path stays in the name.
                while self.s[self.i..].starts_with(b"::<") {
                    self.i += 2;
                    w.push_str("::");
                }
                let args = if self.peek() == Some(b'<') {
                    self.i += 1;
                    self.list(b'>')?
                } else {
                    Vec::new()
                };
                Some(Ty::Named(w, args))
            }
        }
    }
}

fn parse(text: &str) -> Option<Ty> {
    let mut p = Parser {
        s: text.as_bytes(),
        i: 0,
        depth: 0,
    };
    let t = p.ty()?;
    (p.peek().is_none()).then_some(t)
}

fn many(lang: &str, items: &[String], sep: &str) -> String {
    let _ = lang;
    items.join(sep)
}

fn r(lang: &str, t: &Ty, top: bool) -> String {
    match t {
        Ty::Named(n, args) => named(lang, n, args, top),
        Ty::Ref(i) => match lang {
            "go" => format!("*{}", r(lang, i, false)),
            "zig" => format!("*{}", r(lang, i, false)),
            "nim" => format!("ref {}", r(lang, i, false)),
            "cpp" => format!("{}*", r(lang, i, false)),
            _ => r(lang, i, top),
        },
        Ty::Ptr(i) => match lang {
            "cpp" => format!("{}*", r(lang, i, false)),
            _ => format!("*{}", r(lang, i, false)),
        },
        Ty::Tuple(v) => {
            let items: Vec<String> = v.iter().map(|x| r(lang, x, true)).collect();
            match lang {
                "ocaml" if !v.is_empty() => {
                    let s = v
                        .iter()
                        .map(|x| r(lang, x, false))
                        .collect::<Vec<_>>()
                        .join(" * ");
                    if top { s } else { format!("({s})") }
                }
                "python" => format!("tuple[{}]", many(lang, &items, ", ")),
                "typescript" | "javascript" => format!("[{}]", many(lang, &items, ", ")),
                "cpp" => format!("std::tuple<{}>", many(lang, &items, ", ")),
                _ => format!("({})", many(lang, &items, ", ")),
            }
        }
        Ty::Slice(i) | Ty::Array(i, _) => {
            let n = if let Ty::Array(_, n) = t {
                n.as_str()
            } else {
                ""
            };
            let inner = r(lang, i, false);
            match lang {
                "haskell" => format!("[{}]", r(lang, i, true)),
                "ocaml" => format!("{inner} {}", if n.is_empty() { "list" } else { "array" }),
                "python" => format!("list[{}]", r(lang, i, true)),
                "go" | "zig" => format!("[{n}]{inner}"),
                "typescript" | "javascript" => format!("{inner}[]"),
                "nim" if n.is_empty() => format!("seq[{}]", r(lang, i, true)),
                "nim" => format!("array[{n}, {}]", r(lang, i, true)),
                "cpp" if n.is_empty() => format!("std::vector<{}>", r(lang, i, true)),
                "cpp" => format!("std::array<{}, {n}>", r(lang, i, true)),
                _ if n.is_empty() => format!("[{}]", r(lang, i, true)),
                _ => format!("[{}; {n}]", r(lang, i, true)),
            }
        }
        Ty::Func(ps, ret) => {
            let arrows = matches!(lang, "haskell" | "ocaml");
            let params: Vec<String> = ps
                .iter()
                .map(|x| r(lang, x, !(arrows && matches!(x, Ty::Func(..)))))
                .collect();
            let ret_s = ret.as_ref().map(|x| r(lang, x, true));
            let wrap = |s: String| if top { s } else { format!("({s})") };
            match lang {
                "haskell" | "ocaml" => {
                    let mut all = params.clone();
                    all.push(ret_s.unwrap_or_else(|| "()".into()));
                    wrap(all.join(" -> "))
                }
                "python" => format!(
                    "Callable[[{}], {}]",
                    params.join(", "),
                    ret_s.unwrap_or_else(|| "None".into())
                ),
                "go" => format!(
                    "func({}){}",
                    params.join(", "),
                    ret_s.map(|x| format!(" {x}")).unwrap_or_default()
                ),
                "typescript" | "javascript" => wrap(format!(
                    "({}) => {}",
                    params.join(", "),
                    ret_s.unwrap_or_else(|| "void".into())
                )),
                "zig" => format!(
                    "fn ({}) {}",
                    params.join(", "),
                    ret_s.unwrap_or_else(|| "void".into())
                ),
                "nim" => format!(
                    "proc ({}){}",
                    params.join(", "),
                    ret_s.map(|x| format!(": {x}")).unwrap_or_default()
                ),
                "cpp" => format!(
                    "std::function<{}({})>",
                    ret_s.unwrap_or_else(|| "void".into()),
                    params.join(", ")
                ),
                _ => format!(
                    "fn({}){}",
                    params.join(", "),
                    ret_s.map(|x| format!(" -> {x}")).unwrap_or_default()
                ),
            }
        }
    }
}

fn named(lang: &str, n: &str, args: &[Ty], top: bool) -> String {
    let base = n.rsplit("::").next().unwrap_or(n);
    let a = |k: usize, top: bool| args.get(k).map(|x| r(lang, x, top)).unwrap_or_default();
    let is_list = matches!(base, "Vec" | "VecDeque" | "LinkedList") && args.len() == 1;
    let is_set = matches!(base, "HashSet" | "BTreeSet") && args.len() == 1;
    let is_map = matches!(base, "HashMap" | "BTreeMap") && args.len() == 2;
    let is_opt = base == "Option" && args.len() == 1;
    let is_res = base == "Result" && !args.is_empty() && args.len() <= 2;
    let paren = |s: String| if top { s } else { format!("({s})") };
    match lang {
        "haskell" => {
            if is_list {
                return format!("[{}]", a(0, true));
            }
            let head = match base {
                "Option" => "Maybe",
                "HashMap" | "BTreeMap" => "Map",
                "HashSet" | "BTreeSet" => "Set",
                "Result" => "Either",
                "Rc" | "Arc" => "IORef",
                x => x,
            };
            if args.is_empty() {
                return head.to_string();
            }
            let mut parts: Vec<String> = args.iter().map(|x| r(lang, x, false)).collect();
            if is_res {
                parts.reverse();
            }
            paren(format!("{head} {}", parts.join(" ")))
        }
        "ocaml" => {
            if args.is_empty() {
                return base.to_string();
            }
            let suffix = match base {
                "Vec" | "VecDeque" | "LinkedList" => "list".to_string(),
                "Option" => "option".to_string(),
                "HashMap" | "BTreeMap" => "Hashtbl.t".to_string(),
                "HashSet" | "BTreeSet" => "Set.t".to_string(),
                "Result" => "result".to_string(),
                x => x.to_string(),
            };
            // Postfix application nests without parentheses: `int list option`.
            let parts: Vec<String> = args.iter().map(|x| r(lang, x, false)).collect();
            if parts.len() == 1 {
                format!("{} {suffix}", parts[0])
            } else {
                format!("({}) {suffix}", parts.join(", "))
            }
        }
        "python" => {
            let args_s = |top: bool| {
                args.iter()
                    .map(|x| r(lang, x, top))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            if is_list {
                return format!("list[{}]", a(0, true));
            }
            if is_set {
                return format!("set[{}]", a(0, true));
            }
            if is_map {
                return format!("dict[{}]", args_s(true));
            }
            if is_opt {
                return format!("{} | None", a(0, false));
            }
            if matches!(base, "Box" | "Rc" | "Arc" | "RefCell" | "Cell") && args.len() == 1 {
                return r(lang, &args[0], top);
            }
            if args.is_empty() {
                base.to_string()
            } else {
                format!("{base}[{}]", args_s(true))
            }
        }
        "go" => {
            if is_list {
                return format!("[]{}", a(0, false));
            }
            if is_map {
                return format!("map[{}]{}", a(0, true), a(1, false));
            }
            if is_opt {
                return format!("*{}", a(0, false));
            }
            if base == "Chan" && args.len() == 1 {
                return paren(format!("chan {}", a(0, false)));
            }
            if args.is_empty() {
                base.to_string()
            } else {
                format!(
                    "{base}[{}]",
                    args.iter()
                        .map(|x| r(lang, x, true))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
        "typescript" | "javascript" => {
            if is_list {
                let inner = a(0, false);
                return if inner.contains(' ') && !inner.starts_with('(') && !inner.starts_with('[')
                {
                    format!("({inner})[]")
                } else {
                    format!("{inner}[]")
                };
            }
            if is_set {
                return format!("Set<{}>", a(0, true));
            }
            if is_map {
                return format!("Map<{}, {}>", a(0, true), a(1, true));
            }
            if is_opt {
                return format!("{} | null", a(0, false));
            }
            let head = base;
            if args.is_empty() {
                head.to_string()
            } else {
                format!(
                    "{head}<{}>",
                    args.iter()
                        .map(|x| r(lang, x, true))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
        "zig" => {
            if is_list {
                return format!("[]{}", a(0, false));
            }
            if is_opt {
                return format!("?{}", a(0, false));
            }
            if is_res {
                return if args.len() == 2 {
                    format!("{}!{}", a(1, false), a(0, false))
                } else {
                    format!("!{}", a(0, false))
                };
            }
            if args.is_empty() {
                base.to_string()
            } else {
                format!(
                    "{base}({})",
                    args.iter()
                        .map(|x| r(lang, x, true))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
        "nim" => {
            if is_list {
                return format!("seq[{}]", a(0, true));
            }
            if is_map {
                return format!("Table[{}, {}]", a(0, true), a(1, true));
            }
            if is_set {
                return format!("HashSet[{}]", a(0, true));
            }
            if args.is_empty() {
                base.to_string()
            } else {
                format!(
                    "{base}[{}]",
                    args.iter()
                        .map(|x| r(lang, x, true))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
        "cpp" | "c" => {
            let std = |n: &str, args: &[Ty]| {
                format!(
                    "std::{n}<{}>",
                    args.iter()
                        .map(|x| r(lang, x, true))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            if is_list {
                return std("vector", args);
            }
            if is_set {
                return std("set", args);
            }
            if is_map {
                return std("map", args);
            }
            if is_opt {
                return std("optional", args);
            }
            if matches!(base, "Rc" | "Arc") && args.len() == 1 {
                return std("shared_ptr", args);
            }
            if base == "Weak" && args.len() == 1 {
                return std("weak_ptr", args);
            }
            if base == "Union" && !args.is_empty() {
                return std("variant", args);
            }
            if args.is_empty() {
                base.to_string()
            } else {
                format!(
                    "{base}<{}>",
                    args.iter()
                        .map(|x| r(lang, x, true))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
        _ => {
            if args.is_empty() {
                n.to_string()
            } else {
                format!(
                    "{n}<{}>",
                    args.iter()
                        .map(|x| r(lang, x, true))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
    }
}

/// Whether types of `lang` are written differently from Rust.
pub fn has_own_notation(lang: &str) -> bool {
    matches!(
        lang,
        "haskell"
            | "ocaml"
            | "python"
            | "go"
            | "typescript"
            | "javascript"
            | "zig"
            | "nim"
            | "cpp"
            | "c"
    )
}

/// The type `ty` (the model's Rust-like text, paths already short) in
/// `lang`'s notation; the text itself when it cannot be read.
pub fn render_type(lang: &str, ty: &str) -> String {
    if !has_own_notation(lang) {
        return ty.to_string();
    }
    match parse(ty) {
        Some(t) => r(lang, &t, true),
        None => ty.to_string(),
    }
}

/// What "hide noise" leaves out, by language: derives, supertraits and
/// implemented interfaces that every type has and that say nothing about
/// the design.  `None`: Rust's list (the scene's `NOISE`).
pub fn noise_names(lang: &str) -> Option<&'static [&'static str]> {
    Some(match lang {
        "haskell" => &[
            "Show",
            "Eq",
            "Ord",
            "Read",
            "Enum",
            "Bounded",
            "Ix",
            "Generic",
            "Generic1",
            "NFData",
            "Typeable",
            "Data",
            "Lift",
            "Hashable",
            "Functor",
            "Foldable",
            "Traversable",
            "Semigroup",
            "Monoid",
        ],
        "python" => &[
            "object",
            "ABC",
            "ABCMeta",
            "Generic",
            "Protocol",
            "NamedTuple",
            "TypedDict",
            "Sized",
            "Hashable",
            "Iterable",
            "Container",
            "Collection",
            "Callable",
            "metaclass",
        ],
        "go" => &[
            "error",
            "Stringer",
            "fmt.Stringer",
            "any",
            "comparable",
            "Error",
            "String",
        ],
        "cpp" | "c" => &[
            "enable_shared_from_this",
            "exception",
            "runtime_error",
            "logic_error",
            "noncopyable",
        ],
        "nim" => &[
            "RootObj",
            "RootRef",
            "CatchableError",
            "Defect",
            "Exception",
        ],
        "javascript" | "typescript" => &[
            "Object",
            "Function",
            "Error",
            "Iterable",
            "Iterator",
            "EventTarget",
        ],
        "rust" | "" | "craw" => return None,
        _ => &[],
    })
}

/// The "hide noise" check box for `lang`: its caption, its hint and
/// whether there is anything it could hide.
pub fn noise_option(lang: &str) -> (&'static str, &'static str, bool) {
    match lang {
        "rust" | "" => (
            "Hide std traits",
            "Leave out derives and impls of std traits (Debug, Clone, Display...)",
            true,
        ),
        "haskell" => (
            "Hide deriving noise",
            "Leave out derived and boilerplate classes: Show, Eq, Ord, Read, Enum, Bounded, Functor, Foldable, Traversable...",
            true,
        ),
        "python" => (
            "Hide object and ABC bases",
            "Leave out bases that every class has or that only mark a kind: object, ABC, Generic, Protocol, NamedTuple...",
            true,
        ),
        "go" => (
            "Hide error and Stringer",
            "Leave out the error and Stringer interfaces and the std embedded types",
            true,
        ),
        "cpp" | "c" => (
            "Hide std:: bases",
            "Leave out bases from the std namespace (std::exception, std::enable_shared_from_this...)",
            true,
        ),
        "nim" => (
            "Hide RootObj",
            "Leave out the root and exception bases (RootObj, CatchableError...)",
            true,
        ),
        "javascript" | "typescript" => (
            "Hide built-in bases",
            "Leave out built-in bases (Object, Error, Iterable...)",
            true,
        ),
        _ => (
            "Hide std traits",
            "Nothing is left out for this language: it has no derives or std interfaces to hide",
            false,
        ),
    }
}

/// Whether `name` (a trait, base class or derive as written, path or not)
/// is noise in `lang`; `rust_list` is Rust's list.
pub fn is_noise(lang: &str, name: &str, rust_list: &[&str]) -> bool {
    let base = name.trim();
    let last = base.rsplit("::").next().unwrap_or(base);
    let last = last.rsplit('.').next().unwrap_or(last);
    let head = base.split('<').next().unwrap_or(base).trim();
    let last_head = head.rsplit("::").next().unwrap_or(head);
    let last_head = last_head.rsplit('.').next().unwrap_or(last_head);
    match noise_names(lang) {
        None => rust_list.contains(&last_head),
        Some(list) => {
            list.contains(&last_head)
                || list.contains(&head)
                || ((lang == "cpp" || lang == "c") && base.starts_with("std::"))
                || (lang == "python" && last.starts_with("__") && last.ends_with("__"))
        }
    }
}

/// A module's path as a reader of `lang` writes it: the project's name
/// dropped, a package file named like its folder collapsed
/// (`py::shop::models::models` reads `shop.models`), and the language's
/// separator.  Rust's paths (and an empty `lang`) stay as they are.
pub fn display_module(lang: &str, path: &str) -> String {
    if matches!(lang, "rust" | "" | "craw") {
        return path.to_string();
    }
    let mut segs: Vec<&str> = path.split("::").collect();
    if segs.len() > 1 {
        segs.remove(0);
    }
    let mut out: Vec<&str> = Vec::new();
    for s in segs {
        if out.last() != Some(&s) {
            out.push(s);
        }
    }
    let sep = match lang {
        "python" | "haskell" | "ocaml" => ".",
        "go" | "javascript" | "typescript" | "zig" | "nim" | "cpp" | "c" => "/",
        _ => "::",
    };
    out.join(sep)
}

/// [`display_module`] of every path of one diagram, kept unique: where two
/// modules would read the same (a package file named like its folder next
/// to the folder's own module), the longer spelling is used for both.
pub fn display_modules(lang: &str, paths: &[&str]) -> Vec<String> {
    let short: Vec<String> = paths.iter().map(|p| display_module(lang, p)).collect();
    let mut out = short.clone();
    for i in 0..paths.len() {
        if short
            .iter()
            .enumerate()
            .any(|(j, s)| j != i && *s == short[i])
        {
            // Without the collapse of repeated names.
            let mut segs: Vec<&str> = paths[i].split("::").collect();
            if segs.len() > 1 {
                segs.remove(0);
            }
            let sep = match lang {
                "python" | "haskell" | "ocaml" => ".",
                "go" | "javascript" | "typescript" | "zig" | "nim" | "cpp" | "c" => "/",
                _ => "::",
            };
            out[i] = segs.join(sep);
        }
    }
    out
}

/// A word in the plural (`class` -> `classes`, `alias` -> `aliases`).
pub fn plural_word(word: &str, n: usize) -> String {
    if n == 1 {
        return word.to_string();
    }
    if word.ends_with('s') || word.ends_with('x') {
        format!("{word}es")
    } else if word.ends_with('y') && !word.ends_with("ey") {
        format!("{}ies", &word[..word.len() - 1])
    } else {
        format!("{word}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deeply_nested_types_fall_back_to_the_raw_text() {
        assert!(parse(&"&".repeat(100_000)).is_none());
        assert!(
            parse(&format!(
                "{}u8{}",
                "Vec<".repeat(100_000),
                ">".repeat(100_000)
            ))
            .is_none()
        );
    }

    #[test]
    fn types_are_written_in_the_languages_own_notation() {
        assert_eq!(render_type("haskell", "Vec<Circle>"), "[Circle]");
        assert_eq!(
            render_type("haskell", "Option<Vec<Style>>"),
            "Maybe [Style]"
        );
        assert_eq!(
            render_type("haskell", "HashMap<String, Circle>"),
            "Map String Circle"
        );
        assert_eq!(
            render_type("haskell", "fn(Circle) -> IO<()>"),
            "Circle -> IO ()"
        );
        assert_eq!(render_type("ocaml", "Vec<Circle>"), "Circle list");
        assert_eq!(render_type("ocaml", "Option<Vec<i32>>"), "i32 list option");
        assert_eq!(render_type("ocaml", "(i32, String)"), "i32 * String");
        assert_eq!(render_type("python", "Vec<Item>"), "list[Item]");
        assert_eq!(render_type("python", "Option<Customer>"), "Customer | None");
        assert_eq!(
            render_type("python", "HashMap<String, Item>"),
            "dict[String, Item]"
        );
        assert_eq!(render_type("go", "Vec<&Node>"), "[]*Node");
        assert_eq!(
            render_type("go", "HashMap<String, Node>"),
            "map[String]Node"
        );
        assert_eq!(render_type("zig", "Option<&Node>"), "?*Node");
        assert_eq!(render_type("zig", "Vec<u8>"), "[]u8");
        assert_eq!(render_type("zig", "Result<u32, Err>"), "Err!u32");
        assert_eq!(render_type("nim", "Vec<Node>"), "seq[Node]");
        assert_eq!(render_type("nim", "&Node"), "ref Node");
        assert_eq!(render_type("typescript", "Vec<Point>"), "Point[]");
        assert_eq!(
            render_type("typescript", "HashMap<String, Point>"),
            "Map<String, Point>"
        );
        assert_eq!(render_type("cpp", "Vec<Widget>"), "std::vector<Widget>");
        assert_eq!(render_type("cpp", "&Widget"), "Widget*");
        // Rust, an empty id and an unknown language keep the text.
        assert_eq!(render_type("rust", "Vec<Option<A>>"), "Vec<Option<A>>");
        assert_eq!(render_type("", "Vec<A>"), "Vec<A>");
        // Unreadable text stays.
        assert_eq!(render_type("python", "a b c"), "a b c");
    }

    #[test]
    fn noise_is_language_specific() {
        assert!(is_noise("haskell", "Show", &[]));
        assert!(is_noise("haskell", "Traversable", &[]));
        assert!(!is_noise("haskell", "Shape", &[]));
        assert!(is_noise("python", "object", &[]));
        assert!(is_noise("python", "abc.ABC", &[]));
        assert!(!is_noise("python", "Base", &[]));
        assert!(is_noise("go", "error", &[]));
        assert!(is_noise("go", "fmt.Stringer", &[]));
        assert!(is_noise("cpp", "std::exception", &[]));
        assert!(!is_noise("cpp", "Widget", &[]));
        assert!(is_noise("rust", "Debug", &["Debug"]));
        assert!(!noise_option("zig").2, "nothing to hide in Zig");
        assert!(noise_option("haskell").0.contains("deriving"));
    }

    #[test]
    fn modules_read_without_the_project_prefix_or_a_repeated_folder_name() {
        assert_eq!(
            display_module("python", "py::shop::models::models"),
            "shop.models"
        );
        assert_eq!(display_module("python", "py::shop::cart"), "shop.cart");
        assert_eq!(display_module("go", "app::store"), "store");
        assert_eq!(
            display_module("rust", "kit::model::symbols"),
            "kit::model::symbols"
        );
        assert_eq!(display_module("python", "py"), "py");
    }

    #[test]
    fn two_modules_never_read_the_same() {
        let d = display_modules(
            "python",
            &[
                "py::shop::models",
                "py::shop::models::models",
                "py::shop::cart",
            ],
        );
        assert_eq!(d, ["shop.models", "shop.models.models", "shop.cart"]);
    }

    #[test]
    fn plurals_of_kind_words() {
        assert_eq!(plural_word("alias", 2), "aliases");
        assert_eq!(plural_word("class", 3), "classes");
        assert_eq!(plural_word("union", 1), "union");
        assert_eq!(plural_word("struct", 4), "structs");
        assert_eq!(plural_word("family", 2), "families");
    }
}
