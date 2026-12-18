//! Highlighting, comment tokens and indentation of the languages the code editor knows beyond Rust.

use std::cell::RefCell;

use super::languages;
use super::tests::*;
use super::*;

/// Highlights `src` as `lang` and checks `(line, needle, kind)`: the kind
/// of the first character of the first `needle` on `line`.  Reports every
/// mismatch with the line's tokens.
fn check_kinds(lang: CodeLanguage, src: &str, expect: &[(usize, &str, TokenKind)]) {
    let (_, e) = editor(lang, src);
    let mut bad = Vec::new();
    for (line, needle, kind) in expect {
        let got = kind_of(&e, *line, needle);
        if got != *kind {
            let chars: Vec<char> = e.line_text(*line).chars().collect();
            let toks: Vec<(String, TokenKind)> = e
                .line_tokens(*line)
                .iter()
                .map(|t| (chars[t.start..t.end].iter().collect(), t.kind))
                .collect();
            bad.push(format!(
                "{lang:?} line {line} {needle:?}: {got:?}, expected {kind:?}\n    {toks:?}"
            ));
        }
    }
    MISMATCHES.with(|m| m.borrow_mut().extend(bad));
}

thread_local! {
    /// [`check_kinds`] mismatches of the running test.
    static MISMATCHES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Fails with every mismatch [`check_kinds`] found.
fn assert_kinds_matched() {
    let bad = MISMATCHES.with(|m| std::mem::take(&mut *m.borrow_mut()));
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

#[test]
fn every_grammar_query_compiles() {
    for def in languages::all_defs() {
        assert!(def.highlight_query().is_some(), "{} highlights", def.name);
        if !def.injections.is_empty() {
            assert!(def.injection_query().is_some(), "{} injections", def.name);
        }
    }
}

/// Every grammar is a feature of its own (what the IDE writes into a
/// project for a CodeEdit's `Language`), `code-editor` has them all but
/// Nim's, and a language is highlighted exactly when its feature is on.
#[test]
fn every_language_has_its_grammar_feature() {
    use crate::types::EnumValue;
    let manifest = include_str!("../../../Cargo.toml");
    let all = manifest
        .lines()
        .find(|l| l.starts_with("code-editor = ["))
        .expect("the code-editor feature");
    for l in CodeLanguage::ALL {
        let Some(f) = l.cargo_feature() else {
            assert!(
                matches!(l, CodeLanguage::None | CodeLanguage::Rfm),
                "{l:?} needs a grammar feature"
            );
            assert!(l.is_available());
            continue;
        };
        assert!(
            manifest
                .lines()
                .any(|line| line.starts_with(&format!("{f} = [\"code-editor-core\""))),
            "{f} is declared"
        );
        // Nim's and OCaml's grammars are big or vendored: not in `code-editor`.  OCaml is highlighted by a lexer without it.
        let optional = matches!(
            l,
            CodeLanguage::Nim | CodeLanguage::OCaml | CodeLanguage::OCamlInterface
        );
        assert_eq!(
            all.contains(&format!("\"{f}\"")),
            !optional,
            "{f} in code-editor"
        );
        let lexed = matches!(l, CodeLanguage::OCaml | CodeLanguage::OCamlInterface);
        assert_eq!(
            l.is_available(),
            !optional || lexed || cfg!(feature = "code-editor-nim"),
            "{l:?} highlighted"
        );
    }
}

/// OCaml has a grammar (opt-in, `code-editor-ocaml`) and a lexer (always): both give comments, strings and keywords.
#[cfg(feature = "code-editor-ocaml")]
#[test]
fn ocaml_grammar_highlighting() {
    use TokenKind::*;
    check_kinds(
        CodeLanguage::OCaml,
        "(* note *)\nlet f x = \"hi\" ^ x\n",
        &[
            (0, "(* note *)", Comment),
            (1, "let", Keyword),
            (1, "\"hi\"", String),
        ],
    );
}

#[test]
fn ocaml_lexer_is_the_fallback_without_a_grammar() {
    assert!(CodeLanguage::OCaml.is_available() && CodeLanguage::OCamlInterface.is_available());
    assert_eq!(CodeLanguage::OCaml.comment_tokens().1, Some(("(*", "*)")));
    let (_, e) = editor(CodeLanguage::OCaml, "(* a *)\nlet x = 1\n");
    let kinds: Vec<TokenKind> = e.line_tokens(0).iter().map(|t| t.kind).collect();
    assert_eq!(kinds, [TokenKind::Comment]);
    assert!(
        e.line_tokens(1)
            .iter()
            .any(|t| t.kind == TokenKind::Keyword)
    );
}

#[test]
fn c_family_highlighting() {
    use TokenKind::*;
    check_kinds(
        CodeLanguage::C,
        "#include <stdio.h>\n/* block */\nint main(void) { // entry\n    printf(\"hi %d\\n\", 42);\n    return 0;\n}\n",
        &[
            (0, "#include", ControlKeyword),
            (1, "/*", Comment),
            (2, "// entry", Comment),
            (3, "printf", Function),
            (3, "\"hi", String),
            (3, "42", Number),
            (4, "return", ControlKeyword),
        ],
    );
    check_kinds(
        CodeLanguage::Cpp,
        "namespace app {\nclass Widget : public Base {\n  // note\n  std::string name = \"w\";\n  virtual void draw() const;\n};\n}\n",
        &[
            (0, "namespace", Keyword),
            (1, "class", Keyword),
            (1, "Widget", Type),
            (2, "// note", Comment),
            (3, "\"w\"", String),
            (4, "virtual", Keyword),
        ],
    );
    check_kinds(
        CodeLanguage::CSharp,
        "using System;\nclass Program {\n    // greet\n    static void Main() { Console.WriteLine(\"hi\"); return; }\n}\n",
        &[
            (0, "using", Keyword),
            (1, "Program", Type),
            (2, "// greet", Comment),
            (3, "static", Keyword),
            (3, "\"hi\"", String),
            (3, "WriteLine", Function),
        ],
    );
    check_kinds(
        CodeLanguage::Java,
        "public class Main {\n    // run\n    public static void main(String[] args) {\n        System.out.println(\"hi\" + 1);\n    }\n}\n",
        &[
            (0, "public", Keyword),
            (0, "Main", Type),
            (1, "// run", Comment),
            (2, "main", Method),
            (3, "\"hi\"", String),
            (3, "1", Number),
        ],
    );
    check_kinds(
        CodeLanguage::Go,
        "package main\n\nimport \"fmt\"\n\n// Main runs.\nfunc main() {\n\tfmt.Println(\"hi\", 3)\n}\n",
        &[
            (0, "package", Keyword),
            (2, "\"fmt\"", String),
            (4, "// Main", Comment),
            (5, "func", Keyword),
            (5, "main", Function),
            (6, "3", Number),
            (6, "Println", Method),
        ],
    );
    check_kinds(
        CodeLanguage::Zig,
        "const std = @import(\"std\");\n// main\npub fn main() void {\n    return;\n}\n",
        &[
            (0, "const", Keyword),
            (0, "\"std\"", String),
            (1, "// main", Comment),
            (2, "fn", Keyword),
            (2, "main", Function),
            (3, "return", ControlKeyword),
        ],
    );
    #[cfg(feature = "code-editor-nim")]
    check_kinds(
        CodeLanguage::Nim,
        "import std/os\nproc greet(name: string): string =\n  # hi\n  if name.len > 0:\n    return \"Hello, \" & name\n",
        &[
            (0, "import", ControlKeyword),
            (1, "proc", Keyword),
            (1, "greet", Function),
            (2, "# hi", Comment),
            (3, "if", ControlKeyword),
            (4, "\"Hello, \"", String),
        ],
    );
    check_kinds(
        CodeLanguage::Swift,
        "import Foundation\n// greet\nfunc greet(name: String) -> String {\n    return \"Hi \" + name\n}\n",
        &[
            (0, "import", ControlKeyword),
            (1, "// greet", Comment),
            (2, "func", Keyword),
            (2, "greet", Method),
            (3, "return", ControlKeyword),
            (3, "\"Hi", String),
        ],
    );
    check_kinds(
        CodeLanguage::Dart,
        "// main\nvoid main() {\n  var s = 'hi';\n  print(s);\n  return;\n}\n",
        &[
            (0, "// main", Comment),
            (1, "void", BuiltinType),
            (2, "var", Keyword),
            (2, "'hi'", String),
            (3, "print", Function),
            (4, "return", ControlKeyword),
        ],
    );
    check_kinds(
        CodeLanguage::Scala,
        "object Main {\n  // run\n  def main(args: Array[String]): Unit = println(\"hi\")\n}\n",
        &[
            (0, "object", Keyword),
            (1, "// run", Comment),
            (2, "def", Keyword),
            (2, "main", Method),
            (2, "println", Function),
            (2, "\"hi\"", String),
        ],
    );
    check_kinds(
        CodeLanguage::Protobuf,
        "syntax = \"proto3\";\n// A message.\nmessage Point {\n  int32 x = 1;\n}\n",
        &[
            (0, "syntax", ControlKeyword),
            (0, "\"proto3\"", String),
            (1, "// A", Comment),
            (2, "message", Keyword),
            (3, "int32", BuiltinType),
            (3, "1", Number),
        ],
    );
    assert_kinds_matched();
}

#[test]
fn web_language_highlighting() {
    use TokenKind::*;
    check_kinds(
        CodeLanguage::JavaScript,
        "// util\nimport { a } from './a.js';\nfunction add(x, y) {\n  return x + y + `t${x}`;\n}\nconst el = <div className=\"c\">hi</div>;\n",
        &[
            (0, "// util", Comment),
            (1, "import", ControlKeyword),
            (1, "'./a.js'", String),
            (2, "function", Keyword),
            (2, "add", Function),
            (3, "return", ControlKeyword),
            (3, "${", Keyword),
            (5, "div", Tag),
        ],
    );
    check_kinds(
        CodeLanguage::TypeScript,
        "// types\ninterface Point { x: number; }\nexport function len(p: Point): number {\n  return p.x * 2;\n}\nconst s: string = \"a\";\n",
        &[
            (0, "// types", Comment),
            (1, "interface", Keyword),
            (1, "Point", Type),
            (1, "number", BuiltinType),
            (2, "len", Function),
            (3, "2", Number),
            (5, "\"a\"", String),
        ],
    );
    check_kinds(
        CodeLanguage::Tsx,
        "// view\nexport const App = (p: Props) => <main id=\"x\">{p.title}</main>;\n",
        &[
            (0, "// view", Comment),
            (1, "const", Keyword),
            (1, "Props", Type),
            (1, "main", Tag),
            (1, "\"x\"", String),
        ],
    );
    check_kinds(
        CodeLanguage::Html,
        "<!-- page -->\n<div class=\"box\">Hi</div>\n<script>\nlet x = 1; // js\n</script>\n<style>\nbody { color: red; }\n</style>\n",
        &[
            (0, "<!--", Comment),
            (1, "div", Keyword),
            (1, "class", Property),
            (1, "box", String),
            (3, "let", Keyword),
            (3, "// js", Comment),
            (6, "body", Keyword),
            (6, "color", Property),
        ],
    );
    check_kinds(
        CodeLanguage::Css,
        "/* theme */\n@media screen {\n  .box > a { margin: 4px; content: \"x\"; }\n}\n",
        &[
            (0, "/*", Comment),
            (1, "@media", Keyword),
            (2, "a {", Keyword),
            (2, "margin", Property),
            (2, "4", Number),
            (2, "\"x\"", String),
        ],
    );
    check_kinds(
        CodeLanguage::Php,
        "<?php\n// say hi\nfunction hi($name) {\n    echo \"Hi $name\";\n    return 1;\n}\n",
        &[
            (1, "// say", Comment),
            (2, "function", Keyword),
            (2, "hi", Function),
            (2, "name", Variable),
            (3, "echo", Keyword),
            (3, "\"Hi", String),
            (4, "1", Number),
        ],
    );
    check_kinds(
        CodeLanguage::Xml,
        "<?xml version=\"1.0\"?>\n<!-- conf -->\n<root id=\"1\">text</root>\n",
        &[
            (1, "<!--", Comment),
            (2, "root", Tag),
            (2, "id", TagAttribute),
            (2, "1", String),
        ],
    );
    assert_kinds_matched();
}

#[test]
fn scripting_language_highlighting() {
    use TokenKind::*;
    check_kinds(
        CodeLanguage::Python,
        "import os\n# helper\ndef greet(name):\n    return f\"Hi {name}\" + str(42)\n\nclass Box:\n    pass\n",
        &[
            (0, "import", ControlKeyword),
            (1, "# helper", Comment),
            (2, "def", Keyword),
            (2, "greet", Function),
            (3, "return", ControlKeyword),
            (3, "f\"Hi", String),
            (3, "42", Number),
            (5, "Box", Type),
        ],
    );
    check_kinds(
        CodeLanguage::Ruby,
        "# greet\ndef greet(name)\n  puts \"Hi #{name}\"\n  return :ok\nend\n",
        &[
            (0, "# greet", Comment),
            (1, "def", Keyword),
            (1, "greet", Method),
            (2, "\"Hi", String),
            (3, "return", ControlKeyword),
            (3, ":ok", Constant),
        ],
    );
    check_kinds(
        CodeLanguage::Lua,
        "-- greet\nlocal function greet(name)\n  return \"Hi \" .. name\nend\n",
        &[
            (0, "-- greet", Comment),
            (1, "local", Keyword),
            (1, "greet", Function),
            (2, "return", ControlKeyword),
            (2, "\"Hi", String),
        ],
    );
    check_kinds(
        CodeLanguage::Bash,
        "#!/bin/bash\n# build\nif [ -f x ]; then\n  echo \"hi $USER\"\nfi\n",
        &[
            (1, "# build", Comment),
            (2, "if", ControlKeyword),
            (3, "echo", Function),
            (3, "\"hi", String),
            (4, "fi", ControlKeyword),
        ],
    );
    check_kinds(
        CodeLanguage::PowerShell,
        "# list\nfunction Get-Thing {\n    param($Name)\n    if ($Name) { Write-Output \"hi\" }\n}\n",
        &[
            (0, "# list", Comment),
            (1, "function", Keyword),
            (2, "param", Keyword),
            (3, "if", ControlKeyword),
            (3, "\"hi\"", String),
            (3, "Write-Output", Function),
        ],
    );
    check_kinds(
        CodeLanguage::Batch,
        "@echo off\nREM build it\nset NAME=world\necho hello %NAME%\n",
        &[
            (0, "echo off", Keyword),
            (1, "REM", Comment),
            (2, "set", Keyword),
            (3, "%NAME%", Variable),
        ],
    );
    check_kinds(
        CodeLanguage::R,
        "# stats\nf <- function(x) {\n  if (x > 1) return(\"big\")\n  mean(c(1, 2))\n}\n",
        &[
            (0, "# stats", Comment),
            (1, "function", Keyword),
            (2, "if", ControlKeyword),
            (2, "\"big\"", String),
            (3, "mean", Function),
            (3, "1", Number),
        ],
    );
    check_kinds(
        CodeLanguage::Elixir,
        "# math\ndefmodule Math do\n  def add(a, b), do: a + b\n  @doc \"Docs\"\nend\n",
        &[
            (0, "# math", Comment),
            (1, "defmodule", Keyword),
            (1, "Math", Namespace),
            (2, "add", Function),
            (3, "\"Docs\"", DocComment),
        ],
    );
    check_kinds(
        CodeLanguage::Haskell,
        "-- main\nmodule Main where\nmain :: IO ()\nmain = putStrLn \"hi\"\n",
        &[
            (0, "-- main", Comment),
            (1, "module", ControlKeyword),
            (2, "IO", Type),
            (3, "\"hi\"", String),
        ],
    );
    check_kinds(
        CodeLanguage::Sql,
        "-- users\nSELECT name, COUNT(*) FROM users WHERE id = 'x' AND n > 3;\n",
        &[
            (0, "-- users", Comment),
            (1, "SELECT", Keyword),
            (1, "'x'", String),
            (1, "3", Number),
            (1, "COUNT", Function),
        ],
    );
    check_kinds(
        CodeLanguage::Pascal,
        "unit Main;\n// comment\ninterface\nprocedure Run(const S: string);\nimplementation\nprocedure Run(const S: string);\nbegin\n  WriteLn('Hi ', 42);\n  Exit;\nend;\nend.\n",
        &[
            (0, "unit", Keyword),
            (1, "// comment", Comment),
            (3, "procedure", Keyword),
            (3, "Run", Function),
            (7, "'Hi", String),
            (7, "42", Number),
            (8, "Exit", Keyword),
        ],
    );
    assert_kinds_matched();
}

#[test]
fn data_and_markup_highlighting() {
    use TokenKind::*;
    check_kinds(
        CodeLanguage::Json,
        "{\n  \"name\": \"ccl\",\n  \"n\": 1,\n  \"ok\": true\n}\n",
        &[
            (1, "\"name\"", Property),
            (1, "\"ccl\"", String),
            (2, "1", Number),
            (3, "true", Keyword),
        ],
    );
    check_kinds(
        CodeLanguage::Toml,
        "# deps\n[package]\nname = \"ccl\"\nversion = 1\n",
        &[
            (0, "# deps", Comment),
            (1, "package", Type),
            (2, "name", Property),
            (2, "\"ccl\"", String),
            (3, "1", Number),
        ],
    );
    check_kinds(
        CodeLanguage::Yaml,
        "# ci\non: push\njobs:\n  build:\n    steps: [\"a\", 2, true]\n",
        &[
            (0, "# ci", Comment),
            (1, "on", Property),
            (4, "\"a\"", String),
            (4, "2", Number),
            (4, "true", Keyword),
        ],
    );
    check_kinds(
        CodeLanguage::Ini,
        "; settings\n[core]\neditor = vim\n",
        &[
            (0, "; settings", Comment),
            (1, "core", Type),
            (2, "editor", Property),
        ],
    );
    check_kinds(
        CodeLanguage::Makefile,
        "# build\nNAME = app\nall: main.o\n\t$(CC) -o $(NAME) main.o\n",
        &[
            (0, "# build", Comment),
            (1, "NAME", Constant),
            (2, "all", Macro),
            (3, "NAME", Constant),
        ],
    );
    check_kinds(
        CodeLanguage::CMake,
        "# project\ncmake_minimum_required(VERSION 3.10)\nif(WIN32)\n  set(NAME \"x\")\nendif()\n",
        &[
            (0, "# project", Comment),
            (1, "cmake_minimum_required", Function),
            (2, "if", ControlKeyword),
            (3, "\"x\"", String),
        ],
    );
    check_kinds(
        CodeLanguage::Diff,
        "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-old\n+new\n",
        &[(4, "-old", Deleted), (5, "+new", Inserted)],
    );
    check_kinds(
        CodeLanguage::Markdown,
        "# Title\n\nSome *em* and **strong** text with `code` and [a link](http://x.org).\n\n```python\ndef f(): return 1\n```\n\n- item\n",
        &[
            (0, "Title", Heading),
            (2, "em*", Emphasis),
            (2, "strong*", Strong),
            (2, "code`", String),
            (2, "a link", Link),
            (5, "def", Keyword),
            (5, "return", ControlKeyword),
            (8, "-", Keyword),
        ],
    );
    assert_kinds_matched();
}

#[test]
fn languages_from_paths_and_tags() {
    use std::path::Path;
    let cases = [
        ("main.rs", CodeLanguage::Rust),
        ("unit1.rfm", CodeLanguage::Rfm),
        ("Unit1.PAS", CodeLanguage::Pascal),
        ("project1.dpr", CodeLanguage::Pascal),
        ("project1.lpi", CodeLanguage::Xml),
        ("a/b/script.py", CodeLanguage::Python),
        ("index.HTML", CodeLanguage::Html),
        ("app.tsx", CodeLanguage::Tsx),
        ("app.ts", CodeLanguage::TypeScript),
        ("app.jsx", CodeLanguage::JavaScript),
        ("main.cpp", CodeLanguage::Cpp),
        ("main.h", CodeLanguage::C),
        ("Program.cs", CodeLanguage::CSharp),
        ("Cargo.toml", CodeLanguage::Toml),
        ("Cargo.lock", CodeLanguage::Toml),
        ("Makefile", CodeLanguage::Makefile),
        ("CMakeLists.txt", CodeLanguage::CMake),
        (".bashrc", CodeLanguage::Bash),
        ("build.cmd", CodeLanguage::Batch),
        ("README.md", CodeLanguage::Markdown),
        ("ci.yml", CodeLanguage::Yaml),
        ("fix.patch", CodeLanguage::Diff),
        ("notes.txt", CodeLanguage::None),
        ("LICENSE", CodeLanguage::None),
        (".gitignore", CodeLanguage::None),
    ];
    for (path, lang) in cases {
        assert_eq!(CodeLanguage::from_path(Path::new(path)), lang, "{path}");
    }
    use crate::types::EnumValue;
    for l in CodeLanguage::ALL {
        assert!(!l.name().is_empty(), "{l:?} has a name");
    }
    assert_eq!(CodeLanguage::Python.name(), "Python");
    assert_eq!(CodeLanguage::CSharp.name(), "C#");
    assert_eq!(CodeLanguage::None.name(), "Plain Text");
    assert_eq!(CodeLanguage::from_tag("js"), CodeLanguage::JavaScript);
    assert_eq!(CodeLanguage::from_tag("Delphi"), CodeLanguage::Pascal);
    assert_eq!(CodeLanguage::from_tag("c++"), CodeLanguage::Cpp);
    assert_eq!(
        CodeLanguage::from_tag("python {.numberLines}"),
        CodeLanguage::Python
    );
}

#[test]
fn comments_and_pairs_follow_the_language() {
    // `#` line comments.
    let (mut app, mut e) = editor(CodeLanguage::Python, "def f():\n    x = 1\n    return x\n");
    e.select(p(1, 0), p(2, 3));
    key(&mut app, &mut e, VirtualKey::OEM_2, ctrl());
    assert_eq!(e.text(), "def f():\n    # x = 1\n    # return x\n");
    key(&mut app, &mut e, VirtualKey::OEM_2, ctrl());
    assert_eq!(e.text(), "def f():\n    x = 1\n    return x\n");
    // Python closes single quotes (Rust does not after `&`).
    e.goto(p(2, 12));
    type_str(&mut app, &mut e, " + '");
    assert_eq!(e.line_text(2), "    return x + ''");
    // Not inside a string.
    let (mut app, mut e) = editor(CodeLanguage::Python, "s = \"ab\"\n");
    e.goto(p(0, 6));
    type_str(&mut app, &mut e, "'");
    assert_eq!(e.line_text(0), "s = \"a'b\"");
    // Block comments: Shift+Alt+A, and Ctrl+/ in a language without line
    // comments.
    let (mut app, mut e) = editor(CodeLanguage::Css, "a { color: red; }\n");
    e.select(p(0, 4), p(0, 15));
    key(
        &mut app,
        &mut e,
        VirtualKey::from_char('a'),
        ShiftState::of(&[ShiftKey::Shift, ShiftKey::Alt]),
    );
    assert_eq!(e.text(), "a { /* color: red; */ }\n");
    e.select(p(0, 4), p(0, 21));
    key(
        &mut app,
        &mut e,
        VirtualKey::from_char('a'),
        ShiftState::of(&[ShiftKey::Shift, ShiftKey::Alt]),
    );
    assert_eq!(e.text(), "a { color: red; }\n");
    let (mut app, mut e) = editor(CodeLanguage::Html, "  <p>Hi</p>\n");
    key(&mut app, &mut e, VirtualKey::OEM_2, ctrl());
    assert_eq!(e.text(), "  <!-- <p>Hi</p> -->\n");
    key(&mut app, &mut e, VirtualKey::OEM_2, ctrl());
    assert_eq!(e.text(), "  <p>Hi</p>\n");
    // `--` comments and bracket matching through the tree.
    let (mut app, mut e) = editor(CodeLanguage::Sql, "SELECT f(1, (2)) FROM t;\n");
    key(&mut app, &mut e, VirtualKey::OEM_2, ctrl());
    assert_eq!(e.line_text(0), "-- SELECT f(1, (2)) FROM t;");
    let (mut app, mut e) = editor(CodeLanguage::JavaScript, "f(a, [1, {b: 2}]);\n");
    e.set_caret(p(0, 1), false);
    key(
        &mut app,
        &mut e,
        VirtualKey::OEM_5,
        ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]),
    );
    assert_eq!(e.caret(), p(0, 16));
}

#[test]
fn fold_ranges_for_other_languages() {
    let py = "def f(x):\n    if x:\n        return 1\n    else:\n        return 2\n\nclass A:\n    \"\"\"Docs\n    more\"\"\"\n    v = [\n        1,\n    ]\n";
    let (_, e) = editor(CodeLanguage::Python, py);
    let r = e.folding_ranges();
    for want in [(0, 4), (1, 2), (3, 4), (6, 11), (7, 8), (9, 10)] {
        assert!(r.contains(&want), "python {want:?} in {r:?}");
    }
    let json = "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": {\n    \"c\": 3\n  }\n}\n";
    let (_, e) = editor(CodeLanguage::Json, json);
    assert_eq!(e.folding_ranges(), vec![(0, 7), (1, 3), (5, 6)]);
    let rb = "def f\n  if x\n    1\n  end\nend\n";
    let (_, e) = editor(CodeLanguage::Ruby, rb);
    let r = e.folding_ranges();
    assert!(r.contains(&(0, 3)) && r.contains(&(1, 2)), "ruby {r:?}");
    let html = "<ul>\n  <li>a</li>\n  <li>b</li>\n</ul>\n";
    let (_, e) = editor(CodeLanguage::Html, html);
    assert_eq!(e.folding_ranges(), vec![(0, 2)]);
}

#[test]
fn hover_code_blocks_use_the_fence_language() {
    let l = layout_markdown("```python\nimport os\n```\n\n```\nfn f() {}\n```", 60);
    let kind_of_run = |line: &MdLine, text: &str| {
        line.runs
            .iter()
            .find(|r| r.text.contains(text))
            .and_then(|r| r.style.kind)
    };
    assert_eq!(
        kind_of_run(&l[0], "import"),
        Some(TokenKind::ControlKeyword)
    );
    let rust_line = l
        .iter()
        .find(|x| x.runs.iter().any(|r| r.text.contains("fn")))
        .unwrap();
    assert_eq!(kind_of_run(rust_line, "fn"), Some(TokenKind::Keyword));
}

#[test]
fn other_languages_reparse_incrementally() {
    let (mut app, mut e) = editor(CodeLanguage::Python, "x = 1\n");
    e.goto(p(0, 5));
    type_str(&mut app, &mut e, "\n# note");
    assert_eq!(kind_of(&e, 1, "note"), TokenKind::Comment);
    e.goto(p(1, 0));
    type_str(&mut app, &mut e, "y = ");
    assert_eq!(kind_of(&e, 1, "note"), TokenKind::Comment);
    assert_eq!(kind_of(&e, 1, "y"), TokenKind::Variable);
    // Switching languages re-highlights the same text.
    let (_, mut e) = editor(CodeLanguage::None, "# a\n");
    assert_eq!(kind_of(&e, 0, "a"), TokenKind::Text);
    e.set_language(CodeLanguage::Python);
    assert_eq!(kind_of(&e, 0, "a"), TokenKind::Comment);
    e.set_language(CodeLanguage::Markdown);
    assert_eq!(kind_of(&e, 0, "a"), TokenKind::Heading);
}

#[test]
fn ctrl_shift_i_and_u_indent_blocks() {
    let (mut app, mut e) = rust(
        "a
b
",
    );
    e.select(p(0, 0), p(1, 1));
    let ctrl_shift = ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift]);
    e.handle_key(&mut app, VirtualKey::from_char('I'), ctrl_shift);
    assert_eq!(
        e.text(),
        "    a
    b
"
    );
    e.handle_key(&mut app, VirtualKey::from_char('U'), ctrl_shift);
    assert_eq!(
        e.text(),
        "a
b
"
    );
}
