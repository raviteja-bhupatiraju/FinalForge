//! Syntax colors of cabal's files (`*.cabal`, `cabal.project`, `cabal.project.local`, `cabal.project.freeze`): a line
//! scanner (no tree-sitter grammar).  `field: value` lines (fields as properties, `import:` as a keyword), section
//! headers (`library`, `executable foo`, `test-suite`, `common`, `flag`, `source-repository`, `package`) with their
//! names as types, `if` / `elif` / `else` conditionals with `os(windows)` / `arch(..)` / `impl(ghc >= 9.2)` /
//! `flag(name)` tests, `--` comments, version ranges (`>=4.14 && <5`, `^>=1.2`, `4.*`), package lists (package names
//! of `build-depends`, which continue over indented lines, as namespaces), module names, strings and `ghc-options`
//! flags.  The state (1) carries "inside a package list" to the continuation lines.

use ccl::extra::codeedit::{Highlighter, Token, TokenKind};

fn push(out: &mut Vec<Token>, start: usize, end: usize, kind: TokenKind) {
    if end > start {
        out.push(Token { start, end, kind });
    }
}

/// Whether `path` is a cabal file (`x.cabal`, `cabal.project`, `cabal.project.local`, `cabal.project.freeze`).
pub fn is_cabal_syntax(path: &std::path::Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    name.to_ascii_lowercase().ends_with(".cabal")
        || name == "cabal.project"
        || name.starts_with("cabal.project.")
}

/// The highlighter of cabal file `path` (`None`: not one).
pub fn highlighter_for(path: &std::path::Path) -> Option<Box<dyn Highlighter>> {
    is_cabal_syntax(path).then(|| Box::new(CabalHighlighter) as Box<dyn Highlighter>)
}

/// Section keywords: a header line is `keyword [name]`.
const SECTIONS: &[&str] = &[
    "library",
    "executable",
    "test-suite",
    "benchmark",
    "foreign-library",
    "common",
    "flag",
    "source-repository",
    "custom-setup",
    "package",
    "source-repository-package",
    "repository",
    "program-options",
    "program-locations",
];
const CONDITIONALS: &[&str] = &["if", "elif", "else"];
/// Fields whose value is a list of packages with version ranges.
const PACKAGE_FIELDS: &[&str] = &[
    "build-depends",
    "setup-depends",
    "build-tool-depends",
    "build-tools",
    "constraints",
    "extra-packages",
    "tested-with",
    "allow-newer",
    "allow-older",
];
const TESTS: &[&str] = &["os", "arch", "impl", "flag", "true", "false"];

#[derive(Clone, Copy, Debug, Default)]
pub struct CabalHighlighter;

fn word_char(c: char) -> bool {
    !(c.is_whitespace()
        || matches!(
            c,
            ',' | '(' | ')' | '"' | '{' | '}' | '<' | '>' | '=' | '!' | '&' | '|' | '^' | ':'
        ))
}

fn is_version(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_digit())
        && word
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '*' | '-' | '_'))
}

impl Highlighter for CabalHighlighter {
    fn highlight_line(&self, line: &str, state: u32) -> (Vec<Token>, u32) {
        let chars: Vec<char> = line.chars().collect();
        let n = chars.len();
        let mut out = Vec::new();
        let Some(first) = chars.iter().position(|c| !c.is_whitespace()) else {
            return (out, state);
        };
        if chars[first] == '-' && chars.get(first + 1) == Some(&'-') {
            push(&mut out, first, n, TokenKind::Comment);
            return (out, state);
        }
        let mut i = first;
        let mut packages = state == 1;
        // What starts the line decides its role.
        let word_end = (first..n).find(|&k| !word_char(chars[k])).unwrap_or(n);
        let head: String = chars[first..word_end].iter().collect();
        let lower = head.to_ascii_lowercase();
        let mut after_ident = false; // the next word is a name (section header) or a module (`import:`)
        let mut conditional = false;
        if chars.get(word_end) == Some(&':') && !head.is_empty() {
            // `field: value`
            let kind = if lower == "import" {
                TokenKind::Keyword
            } else {
                TokenKind::Property
            };
            push(&mut out, first, word_end, kind);
            push(&mut out, word_end, word_end + 1, TokenKind::Punctuation);
            i = word_end + 1;
            packages = PACKAGE_FIELDS.contains(&lower.as_str());
            after_ident = lower == "import";
        } else if CONDITIONALS.contains(&lower.as_str()) {
            push(&mut out, first, word_end, TokenKind::ControlKeyword);
            i = word_end;
            conditional = true;
            packages = false;
        } else if SECTIONS.contains(&lower.as_str()) {
            // Cabal reads section names without case, as field names (`Library`, `Executable foo`).
            push(&mut out, first, word_end, TokenKind::Keyword);
            i = word_end;
            after_ident = true;
            packages = false;
        }
        // The rest: a value (or a header's name, or a condition).
        let mut prev_sep = true; // at the start of a list item
        while i < n {
            let c = chars[i];
            let start = i;
            if c.is_whitespace() {
                i += 1;
                continue;
            }
            if c == '-'
                && chars.get(i + 1) == Some(&'-')
                && (i == 0 || chars[i - 1].is_whitespace())
            {
                push(&mut out, i, n, TokenKind::Comment);
                break;
            }
            if c == '"' {
                let mut j = i + 1;
                while j < n && chars[j] != '"' {
                    j += if chars[j] == '\\' { 2 } else { 1 };
                }
                i = (j + 1).min(n);
                push(&mut out, start, i, TokenKind::String);
                prev_sep = false;
                continue;
            }
            if matches!(c, '<' | '>' | '=' | '!' | '&' | '|' | '^') {
                while i < n && matches!(chars[i], '<' | '>' | '=' | '!' | '&' | '|' | '^') {
                    i += 1;
                }
                push(&mut out, start, i, TokenKind::Operator);
                prev_sep = false;
                continue;
            }
            if matches!(c, ',' | '(' | ')' | '{' | '}' | ':') {
                i += 1;
                push(&mut out, start, i, TokenKind::Punctuation);
                prev_sep = c == ',' || c == '(' && packages;
                continue;
            }
            // A word.
            while i < n && word_char(chars[i]) {
                i += 1;
            }
            if i == start {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let lower = word.to_ascii_lowercase();
            let call = chars.get(i) == Some(&'(');
            let kind = if after_ident {
                after_ident = false;
                if word.starts_with(|c: char| c.is_alphabetic()) {
                    TokenKind::Type
                } else {
                    TokenKind::Value
                }
            } else if conditional && call && TESTS.contains(&lower.as_str()) {
                TokenKind::Function
            } else if matches!(lower.as_str(), "true" | "false") {
                TokenKind::Constant
            } else if is_version(&word) {
                TokenKind::Number
            } else if word.starts_with('-') && word.len() > 1 {
                TokenKind::Attribute
            } else if (packages && prev_sep && word.starts_with(|c: char| c.is_alphabetic()))
                || (word.starts_with(|c: char| c.is_uppercase())
                    && word
                        .chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '\'')))
            {
                TokenKind::Namespace
            } else {
                TokenKind::Value
            };
            push(&mut out, start, i, kind);
            prev_sep = false;
        }
        (out, u32::from(packages))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind as K;

    fn lex(text: &str) -> Vec<(String, TokenKind)> {
        let mut state = 0;
        let mut all = Vec::new();
        for line in text.lines() {
            let (toks, next) = CabalHighlighter.highlight_line(line, state);
            state = next;
            let chars: Vec<char> = line.chars().collect();
            let mut last = 0;
            for t in toks {
                assert!(
                    t.start >= last && t.end > t.start && t.end <= chars.len(),
                    "bad token {t:?} in {line:?}"
                );
                assert!(t.kind != K::Text, "unknown token {t:?} in {line:?}");
                last = t.end;
                all.push((chars[t.start..t.end].iter().collect(), t.kind));
            }
        }
        all
    }
    fn has(toks: &[(String, TokenKind)], text: &str, kind: TokenKind) -> bool {
        toks.iter().any(|(t, k)| t == text && *k == kind)
    }

    #[test]
    fn a_cabal_package_description_is_highlighted() {
        let t = lex(
            "cabal-version:      3.0\nname:               demo\n-- a comment\ncommon warnings\n    ghc-options: -Wall -O2\n\nlibrary\n    import:           warnings\n    exposed-modules:  Data.Demo, Demo.Types\n    build-depends:    base >=4.14 && <5,\n                      containers ^>=0.6,\n                      text\n    default-language: Haskell2010\n\nexecutable demo-exe\n    main-is: Main.hs\n\ntest-suite spec\n    type: exitcode-stdio-1.0\nsource-repository head\n    type: git\n    location: \"https://x/y\"\n",
        );
        assert!(has(&t, "cabal-version", K::Property));
        assert!(has(&t, "3.0", K::Number));
        assert!(has(&t, "-- a comment", K::Comment));
        assert!(has(&t, "common", K::Keyword));
        assert!(has(&t, "warnings", K::Type));
        assert!(has(&t, "-Wall", K::Attribute));
        assert!(has(&t, "library", K::Keyword));
        assert!(has(&t, "import", K::Keyword));
        assert!(has(&t, "Data.Demo", K::Namespace));
        assert!(has(&t, "base", K::Namespace));
        assert!(has(&t, ">=", K::Operator));
        assert!(has(&t, "4.14", K::Number));
        assert!(has(&t, "&&", K::Operator));
        assert!(has(&t, "containers", K::Namespace));
        assert!(has(&t, "^>=", K::Operator));
        assert!(has(&t, "text", K::Namespace));
        assert!(has(&t, "executable", K::Keyword));
        assert!(has(&t, "demo-exe", K::Type));
        assert!(has(&t, "test-suite", K::Keyword));
        assert!(has(&t, "source-repository", K::Keyword));
        assert!(has(&t, "\"https://x/y\"", K::String));
        assert!(!has(&t, "default-language", K::Namespace));
    }

    #[test]
    fn section_names_ignore_case() {
        let t = lex("Library
  Build-Depends: base
Executable demo
  If os(windows)
");
        assert!(has(&t, "Library", K::Keyword));
        assert!(has(&t, "base", K::Namespace));
        assert!(has(&t, "Executable", K::Keyword));
        assert!(has(&t, "demo", K::Type));
        assert!(has(&t, "If", K::ControlKeyword));
    }

    #[test]
    fn conditionals() {
        let t = lex(
            "  if os(windows) && !flag(vendored)\n    build-depends: Win32 >=2.5\n  elif impl(ghc >= 9.2)\n    ghc-options: -Wno-x\n  else\n    cpp-options: -DX\n",
        );
        assert!(has(&t, "if", K::ControlKeyword));
        assert!(has(&t, "elif", K::ControlKeyword));
        assert!(has(&t, "else", K::ControlKeyword));
        assert!(has(&t, "os", K::Function));
        assert!(has(&t, "flag", K::Function));
        assert!(has(&t, "impl", K::Function));
        assert!(has(&t, "windows", K::Value));
        assert!(has(&t, "9.2", K::Number));
        assert!(has(&t, "Win32", K::Namespace));
    }

    #[test]
    fn cabal_project_files_and_names_are_highlighted() {
        let t = lex(
            "packages: ./*.cabal\n          ./sub/pkg\nwith-compiler: ghc-9.6\npackage foo\n  tests: True\nconstraints: aeson ==2.1.*,\n   text <2\n",
        );
        assert!(has(&t, "packages", K::Property));
        assert!(has(&t, "package", K::Keyword));
        assert!(has(&t, "foo", K::Type));
        assert!(has(&t, "True", K::Constant));
        assert!(has(&t, "aeson", K::Namespace));
        assert!(has(&t, "2.1.*", K::Number));
        assert!(has(&t, "text", K::Namespace));
        for n in [
            "x.cabal",
            "cabal.project",
            "cabal.project.local",
            "cabal.project.freeze",
        ] {
            assert!(highlighter_for(std::path::Path::new(n)).is_some(), "{n}");
        }
        assert!(highlighter_for(std::path::Path::new("a.hs")).is_none());
    }
}
