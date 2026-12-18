//! dune's files for OCaml projects: a tolerant s-expression reader and the stanzas of `dune` files
//! (`executable`, `executables`, `library`, `test`, `tests`), so the IDE knows a project's programs,
//! libraries and tests without running dune.
//!
//! dune files are s-expressions with `;` line comments, `#| ... |#` block comments, `#;` datum
//! comments, `"quoted strings"` and atoms such as `%{deps}`.  The reader never fails: unbalanced
//! text gives what it could read.

use std::path::{Path, PathBuf};

/// An s-expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sexp {
    /// A bare word (`name`, `%{bin:foo}`, `:standard`).
    Atom(String),
    /// A quoted string, unescaped.
    Str(String),
    List(Vec<Sexp>),
}

impl Sexp {
    /// The text of an atom or string.
    pub fn text(&self) -> Option<&str> {
        match self {
            Sexp::Atom(s) | Sexp::Str(s) => Some(s),
            Sexp::List(_) => None,
        }
    }

    pub fn list(&self) -> Option<&[Sexp]> {
        match self {
            Sexp::List(l) => Some(l),
            _ => None,
        }
    }

    /// The first element's text of a list (`executable` in `(executable (name a))`).
    pub fn head(&self) -> Option<&str> {
        self.list()?.first()?.text()
    }

    /// The elements after the head of the field named `name` of this list (`(name main)` gives `[main]`).
    pub fn field(&self, name: &str) -> Option<&[Sexp]> {
        self.list()?
            .iter()
            .filter_map(|e| e.list())
            .find(|l| l.first().and_then(|h| h.text()) == Some(name))
            .map(|l| &l[1..])
    }

    /// The texts of the elements of field `name` (flattening one level of lists: `(libraries a (re_export b))`).
    pub fn field_texts(&self, name: &str) -> Vec<String> {
        fn flat(e: &Sexp, out: &mut Vec<String>) {
            match e {
                Sexp::List(l) => l.iter().for_each(|x| flat(x, out)),
                other => out.extend(other.text().map(str::to_string)),
            }
        }
        let mut out = Vec::new();
        for e in self.field(name).unwrap_or(&[]) {
            flat(e, &mut out);
        }
        out
    }
}

/// Reads all the s-expressions of `text`.
pub fn parse(text: &str) -> Vec<Sexp> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut stack: Vec<Vec<Sexp>> = vec![Vec::new()];
    // Datum comments (`#;`) drop the next datum.
    let mut skip_next: Vec<bool> = vec![false];
    fn push(stack: &mut [Vec<Sexp>], skip: &mut [bool], e: Sexp) {
        if let Some(s) = skip.last_mut()
            && *s
        {
            *s = false;
            return;
        }
        if let Some(top) = stack.last_mut() {
            top.push(e);
        }
    }
    while i < chars.len() {
        let c = chars[i];
        match c {
            c if c.is_whitespace() => i += 1,
            ';' => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '#' if chars.get(i + 1) == Some(&'|') => {
                // Block comments nest.
                let mut depth = 1;
                i += 2;
                while i < chars.len() && depth > 0 {
                    if chars[i] == '|' && chars.get(i + 1) == Some(&'#') {
                        depth -= 1;
                        i += 2;
                    } else if chars[i] == '#' && chars.get(i + 1) == Some(&'|') {
                        depth += 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
            }
            '#' if chars.get(i + 1) == Some(&';') => {
                i += 2;
                if let Some(s) = skip_next.last_mut() {
                    *s = true;
                }
            }
            '(' => {
                stack.push(Vec::new());
                skip_next.push(false);
                i += 1;
            }
            ')' => {
                i += 1;
                if stack.len() > 1 {
                    let items = stack.pop().unwrap_or_default();
                    skip_next.pop();
                    push(&mut stack, &mut skip_next, Sexp::List(items));
                }
            }
            '"' => {
                i += 1;
                let mut s = String::new();
                while i < chars.len() && chars[i] != '"' {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        i += 1;
                        match chars[i] {
                            'n' => s.push('\n'),
                            't' => s.push('\t'),
                            '\n' => {
                                // A backslash-newline skips the next line's indentation.
                                while i + 1 < chars.len()
                                    && (chars[i + 1] == ' ' || chars[i + 1] == '\t')
                                {
                                    i += 1;
                                }
                            }
                            other => s.push(other),
                        }
                    } else {
                        s.push(chars[i]);
                    }
                    i += 1;
                }
                i += 1;
                push(&mut stack, &mut skip_next, Sexp::Str(s));
            }
            _ => {
                let start = i;
                while i < chars.len()
                    && !chars[i].is_whitespace()
                    && !matches!(chars[i], '(' | ')' | ';' | '"')
                {
                    i += 1;
                }
                push(
                    &mut stack,
                    &mut skip_next,
                    Sexp::Atom(chars[start..i].iter().collect()),
                );
            }
        }
    }
    // Unbalanced: close what is open.
    while stack.len() > 1 {
        let items = stack.pop().unwrap_or_default();
        skip_next.pop();
        push(&mut stack, &mut skip_next, Sexp::List(items));
    }
    stack.pop().unwrap_or_default()
}

/// What a stanza declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Executable,
    Library,
    Test,
}

/// One `executable(s)`, `library` or `test(s)` stanza.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stanza {
    pub kind: Kind,
    /// The names: one for a library, one or more for executables and tests (the main modules).
    pub names: Vec<String>,
    /// The `public_name`(s), for executables and libraries.
    pub public_names: Vec<String>,
    /// The folder of the `dune` file, relative to the project root (`bin`; empty: the root).
    pub dir: PathBuf,
    pub libraries: Vec<String>,
    pub preprocess: Vec<String>,
    /// A library with `(inline_tests)`.
    pub inline_tests: bool,
    /// The `(modes ...)` of an executable (`byte`, `exe`, `native`, ...); empty: dune's default (`exe` only).
    pub modes: Vec<String>,
}

impl Stanza {
    /// The path (relative to the root) of the program built for executable `name`, in dune's `_build/default`.
    pub fn exe_path(&self, name: &str) -> PathBuf {
        Path::new("_build")
            .join("default")
            .join(&self.dir)
            .join(format!("{name}.exe"))
    }

    /// The built bytecode program of executable `name` (it exists when the stanza's `modes` has `byte`).
    pub fn bytecode_path(&self, name: &str) -> PathBuf {
        Path::new("_build")
            .join("default")
            .join(&self.dir)
            .join(format!("{name}.bc"))
    }

    /// The dune target of the bytecode program (`bin/main.bc`, `./main.bc` at the root).
    pub fn bytecode_target(&self, name: &str) -> String {
        self.target(name).trim_end_matches(".exe").to_string() + ".bc"
    }

    /// Whether dune can build the bytecode program (`(modes byte exe)`).
    pub fn builds_bytecode(&self) -> bool {
        self.modes.iter().any(|m| m == "byte")
    }

    /// The dune target of executable `name` (`bin/main.exe`, `./main.exe` at the root).
    pub fn target(&self, name: &str) -> String {
        let dir = self.dir.to_string_lossy().replace('\\', "/");
        if dir.is_empty() {
            format!("./{name}.exe")
        } else {
            format!("{dir}/{name}.exe")
        }
    }
}

/// The stanzas of one `dune` file's text, in folder `dir`.
pub fn stanzas(text: &str, dir: &Path) -> Vec<Stanza> {
    parse(text)
        .iter()
        .filter_map(|s| {
            let kind = match s.head()? {
                "executable" | "executables" | "public_executables" => Kind::Executable,
                "library" => Kind::Library,
                "test" | "tests" => Kind::Test,
                _ => return None,
            };
            let mut names = s.field_texts("name");
            names.extend(s.field_texts("names"));
            let mut public_names = s.field_texts("public_name");
            public_names.extend(s.field_texts("public_names"));
            Some(Stanza {
                kind,
                names,
                public_names,
                dir: dir.to_path_buf(),
                libraries: s
                    .field_texts("libraries")
                    .into_iter()
                    .filter(|l| l != "re_export")
                    .collect(),
                preprocess: s.field_texts("preprocess"),
                inline_tests: s.field("inline_tests").is_some(),
                modes: s.field_texts("modes"),
            })
        })
        .collect()
}

/// Folders that never hold the project's own `dune` files.
const SKIP: &[&str] = &[
    "_build",
    "_opam",
    "_esy",
    "node_modules",
    ".git",
    "_coverage",
    "_doc",
];

/// The stanzas of every `dune` file under `root` (a few levels deep, dune's own folders skipped), sorted by folder.
pub fn project_stanzas(root: &Path) -> Vec<Stanza> {
    fn walk(root: &Path, rel: &Path, depth: usize, out: &mut Vec<Stanza>) {
        let dir = root.join(rel);
        if let Ok(text) = std::fs::read_to_string(dir.join("dune")) {
            out.extend(stanzas(&text, rel));
        }
        if depth == 0 {
            return;
        }
        let mut subs: Vec<String> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.') && !SKIP.contains(&n.as_str()))
            .collect();
        subs.sort();
        for s in subs {
            walk(root, &rel.join(s), depth - 1, out);
        }
    }
    let mut out = Vec::new();
    walk(root, Path::new(""), 5, &mut out);
    out
}

/// The `(name ...)` and `(lang dune ...)` of a `dune-project`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DuneProject {
    pub name: Option<String>,
    pub dune_lang: Option<String>,
    /// `(generate_opam_files true)`.
    pub generates_opam: bool,
}

pub fn parse_dune_project(text: &str) -> DuneProject {
    let all = parse(text);
    let root = Sexp::List(all.clone());
    let lang = all
        .iter()
        .find(|s| s.head() == Some("lang"))
        .and_then(|s| s.list())
        .and_then(|l| l.get(2))
        .and_then(|v| v.text())
        .map(str::to_string);
    DuneProject {
        name: root
            .field("name")
            .and_then(|f| f.first())
            .and_then(|e| e.text())
            .map(str::to_string),
        dune_lang: lang,
        generates_opam: root
            .field("generate_opam_files")
            .and_then(|f| f.first())
            .and_then(|e| e.text())
            == Some("true"),
    }
}

/// The first executable of the project, preferring `bin/`, as `(stanza, name)`.
pub fn main_executable(stanzas: &[Stanza]) -> Option<(&Stanza, &str)> {
    let exes = || {
        stanzas
            .iter()
            .filter(|s| s.kind == Kind::Executable)
            .flat_map(|s| s.names.iter().map(move |n| (s, n.as_str())))
    };
    exes()
        .find(|(s, _)| s.dir == Path::new("bin"))
        .or_else(|| exes().next())
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL_DUNE: &str = r#"; the app
(executable
 (name main)
 (public_name hello)
 (libraries core (re_export fmt) lwt.unix)
 (preprocess (pps ppx_deriving.show ppx_expect)))
#| a block
   #| nested |# comment |#
(library
 (name greeter)
 #;(modules ignored)
 (inline_tests)
 (libraries str))
(tests
 (names test_a test_b)
 (libraries alcotest greeter))
(rule (targets x.ml) (action (with-stdout-to %{targets} (echo "let x = \"1\""))))
(cram (deps %{bin:hello}))
"#;

    #[test]
    fn the_reader_reads_atoms_strings_comments_and_lists() {
        crate::register();
        let v = parse("(a \"b c\\n\" ; note\n (d #;(skipped) e))\n#| x |# f");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].list().unwrap()[1], Sexp::Str("b c\n".into()));
        assert_eq!(
            v[0].list().unwrap()[2],
            Sexp::List(vec![Sexp::Atom("d".into()), Sexp::Atom("e".into())])
        );
        assert_eq!(v[1], Sexp::Atom("f".into()));
        // Unbalanced text gives what could be read.
        assert_eq!(
            parse("(a (b"),
            vec![Sexp::List(vec![
                Sexp::Atom("a".into()),
                Sexp::List(vec![Sexp::Atom("b".into())])
            ])]
        );
        assert_eq!(parse("a ) b").len(), 2);
    }

    #[test]
    fn stanzas_of_a_real_dune_file() {
        crate::register();
        let s = stanzas(REAL_DUNE, Path::new("bin"));
        assert_eq!(s.len(), 3, "rule and cram are not programs");
        assert_eq!(
            (s[0].kind, s[0].names.clone(), s[0].public_names.clone()),
            (
                Kind::Executable,
                vec!["main".to_string()],
                vec!["hello".to_string()]
            )
        );
        assert_eq!(s[0].libraries, ["core", "fmt", "lwt.unix"]);
        assert_eq!(s[0].preprocess, ["pps", "ppx_deriving.show", "ppx_expect"]);
        assert_eq!(
            (s[1].kind, s[1].names.clone(), s[1].inline_tests),
            (Kind::Library, vec!["greeter".to_string()], true)
        );
        assert_eq!(
            (s[2].kind, s[2].names.clone()),
            (Kind::Test, vec!["test_a".to_string(), "test_b".to_string()])
        );
        assert_eq!(s[0].target("main"), "bin/main.exe");
        assert_eq!(
            s[0].exe_path("main"),
            Path::new("_build/default/bin/main.exe")
        );
        assert_eq!(
            stanzas("(executable (name m))", Path::new(""))
                .first()
                .map(|s| s.target("m")),
            Some("./m.exe".into())
        );
    }

    #[test]
    fn the_dune_project_file() {
        crate::register();
        let p = parse_dune_project(
            "(lang dune 3.16)\n(name demo)\n(generate_opam_files true)\n(package (name demo) (depends ocaml dune))",
        );
        assert_eq!(
            (p.name.as_deref(), p.dune_lang.as_deref(), p.generates_opam),
            (Some("demo"), Some("3.16"), true)
        );
        assert_eq!(parse_dune_project("").name, None);
    }

    #[test]
    fn the_main_executable_prefers_bin() {
        crate::register();
        let a = stanzas("(executable (name tool))", Path::new("tools"));
        let b = stanzas("(executable (name main))", Path::new("bin"));
        let all: Vec<Stanza> = a.into_iter().chain(b).collect();
        assert_eq!(
            main_executable(&all).map(|(s, n)| (s.dir.clone(), n.to_string())),
            Some((PathBuf::from("bin"), "main".to_string()))
        );
        assert!(main_executable(&[]).is_none());
    }
}
