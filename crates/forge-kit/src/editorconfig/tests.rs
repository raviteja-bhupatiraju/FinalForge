//! The specification as a table: glob cases after the official
//! editorconfig-core-test suite (glob, parser and properties groups),
//! plus resolution through a virtual file system.

use super::*;
use std::collections::HashMap;

/// `pattern` against `path` (relative to the file's folder).
fn m(pattern: &str, path: &str) -> bool {
    Glob::new(pattern).is_some_and(|g| g.is_match(path))
}

#[test]
fn glob_star_and_question() {
    // (pattern, path, expected)
    let cases: &[(&str, &str, bool)] = &[
        ("*", "a.c", true),
        ("*", "a/b.c", true), // no slash: every level
        ("*.py", "x.py", true),
        ("*.py", "sub/dir/x.py", true),
        ("*.py", "x.pyc", false),
        ("a*e.c", "ace.c", true),
        ("a*e.c", "a/e.c", false),
        ("a*e.c", "abcde.c", true),
        ("a?c.c", "abc.c", true),
        ("a?c.c", "a/c.c", false),
        ("a?c.c", "ac.c", false),
        ("Makefile", "Makefile", true),
        ("Makefile", "sub/Makefile", true),
        ("Makefile", "makefile", false), // case sensitive
        ("Makefile", "Makefile2", false),
        ("*.TXT", "a.txt", false),
    ];
    for (p, path, want) in cases {
        assert_eq!(m(p, path), *want, "[{p}] vs {path}");
    }
}

#[test]
fn glob_star_star() {
    let cases: &[(&str, &str, bool)] = &[
        ("a**z.c", "a/z.c", true),
        ("a**z.c", "amnz.c", true),
        ("a**z.c", "am/nz.c", true),
        ("a**z.c", "a/m/n/z.c", true),
        ("b/**z.c", "b/z.c", true),
        ("b/**z.c", "b/mnz.c", true),
        ("b/**z.c", "b/m/nz.c", true),
        ("b/**z.c", "x/b/z.c", false), // anchored
        ("c**/z.c", "c/z.c", true),
        ("c**/z.c", "cmn/z.c", true),
        ("d/**/z.c", "d/z.c", true),
        ("d/**/z.c", "d/a/z.c", true),
        ("d/**/z.c", "d/a/b/z.c", true),
        ("d/**/z.c", "d/ax.c", false),
        ("src/**", "src/a/b.c", true),
        ("src/**", "other/a.c", false),
        ("**.rs", "deep/er/x.rs", true),
        ("**/foo.txt", "foo.txt", true),
        ("**/foo.txt", "a/b/foo.txt", true),
    ];
    for (p, path, want) in cases {
        assert_eq!(m(p, path), *want, "[{p}] vs {path}");
    }
}

#[test]
fn glob_brackets() {
    let cases: &[(&str, &str, bool)] = &[
        ("[ab].c", "a.c", true),
        ("[ab].c", "b.c", true),
        ("[ab].c", "c.c", false),
        ("[a-c].c", "b.c", true),
        ("[a-c].c", "d.c", false),
        ("[!ab].c", "c.c", true),
        ("[!ab].c", "a.c", false),
        ("[!a-c]x", "dx", true),
        ("[!a-c]x", "bx", false),
        ("[a-]x", "-x", true),
        ("[]]x", "]x", true),
        ("a[b]c", "abc", true),
        // A bracket that holds a slash is text.
        ("ab[e/]cd.i", "ab[e/]cd.i", true),
        ("ab[e/]cd.i", "abecd.i", false),
        // Unterminated: text.
        ("[abc", "[abc", true),
        ("a[b", "a[b", true),
        // A class never matches a slash.
        ("a[!b]c", "a/c", false),
    ];
    for (p, path, want) in cases {
        assert_eq!(m(p, path), *want, "[{p}] vs {path}");
    }
}

#[test]
fn glob_braces() {
    let cases: &[(&str, &str, bool)] = &[
        ("*.{py,js,html}", "x.py", true),
        ("*.{py,js,html}", "x.html", true),
        ("*.{py,js,html}", "x.css", false),
        ("{a,b}.c", "a.c", true),
        ("{a,b}.c", "b.c", true),
        ("{a,b}.c", "c.c", false),
        // Nesting.
        ("{a,{b,c}d}.x", "a.x", true),
        ("{a,{b,c}d}.x", "bd.x", true),
        ("{a,{b,c}d}.x", "cd.x", true),
        ("{a,{b,c}d}.x", "b.x", false),
        // Alternatives with globs and slashes.
        ("{src,lib}/**.rs", "src/a/b.rs", true),
        ("{src,lib}/**.rs", "lib/b.rs", true),
        ("{src,lib}/**.rs", "doc/b.rs", false),
        ("{*.rs,*.toml}", "Cargo.toml", true),
        // An empty alternative.
        ("a{,b}.c", "a.c", true),
        ("a{,b}.c", "ab.c", true),
        // One choice, or none: the braces are text.
        ("{single}", "{single}", true),
        ("{single}", "single", false),
        ("a{}b", "a{}b", true),
        // Unbalanced: text.
        ("{a,b", "{a,b", true),
        ("a}b", "a}b", true),
        // Escaped comma.
        ("{a\\,b,c}", "a,b", true),
        ("{a\\,b,c}", "c", true),
        ("{a\\,b,c}", "a", false),
    ];
    for (p, path, want) in cases {
        assert_eq!(m(p, path), *want, "[{p}] vs {path}");
    }
}

#[test]
fn glob_numeric_ranges() {
    let cases: &[(&str, &str, bool)] = &[
        ("{1..5}", "3", true),
        ("{1..5}", "1", true),
        ("{1..5}", "5", true),
        ("{1..5}", "6", false),
        ("{1..5}", "0", false),
        ("{1..5}", "05", true), // leading zeros do not matter
        ("file{1..5}.txt", "file4.txt", true),
        ("file{1..5}.txt", "file7.txt", false),
        ("file{1..5}.txt", "file.txt", false),
        ("{-3..3}", "-2", true),
        ("{-3..3}", "-4", false),
        ("{-3..3}", "0", true),
        ("{5..1}", "3", true), // reversed bounds
        ("{10..20}", "15", true),
        ("{10..20}", "150", false),
        // Not a range: text.
        ("{a..b}", "{a..b}", true),
        // A range among alternatives.
        ("{x,{1..3}}", "2", true),
        ("{x,{1..3}}", "x", true),
        ("{x,{1..3}}", "4", false),
        // Digits followed by more pattern.
        ("v{1..12}.0", "v12.0", true),
        ("v{1..12}.0", "v13.0", false),
    ];
    for (p, path, want) in cases {
        assert_eq!(m(p, path), *want, "[{p}] vs {path}");
    }
}

#[test]
fn glob_slashes_and_anchors() {
    let cases: &[(&str, &str, bool)] = &[
        ("/a.c", "a.c", true),
        ("/a.c", "x/a.c", false),
        ("a/b.c", "a/b.c", true),
        ("a/b.c", "x/a/b.c", false),
        ("/a/b.c", "a/b.c", true),
        ("lib/*.js", "lib/x.js", true),
        ("lib/*.js", "lib/sub/x.js", false),
        ("lib/**.js", "lib/sub/x.js", true),
    ];
    for (p, path, want) in cases {
        assert_eq!(m(p, path), *want, "[{p}] vs {path}");
    }
}

#[test]
fn glob_escapes_and_unicode() {
    assert!(m("a\\*b", "a*b"));
    assert!(!m("a\\*b", "axb"));
    assert!(m("a\\?b", "a?b"));
    assert!(m("a\\[b\\]", "a[b]"));
    assert!(m("a\\{b\\}", "a{b}"));
    assert!(m("*.rs", "日本語/ファイル.rs"));
    assert!(m("ü?.txt", "üx.txt"));
    assert!(m("[а-я].md", "ж.md"));
    assert!(!m("[а-я].md", "z.md"));
}

#[test]
fn glob_degenerate_patterns() {
    assert!(Glob::new("").is_none());
    // Many alternatives are dropped, not slow.
    let many = format!("{}x", "{a,b,c,d}".repeat(8));
    assert!(Glob::new(&many).is_none());
    // Long runs of stars do not blow up.
    let g = Glob::new("*a*a*a*a*a*a*a*a*b").unwrap();
    assert!(!g.is_match(&"a".repeat(200)));
    assert!(g.is_match(&format!("{}b", "a".repeat(20))));
}

// ---- the parser -------------------------------------------------------------------------------

#[test]
fn parser_basics() {
    let f = parse(
        "# comment\n; another\nroot = true\n\n[*.rs]\nindent_style = space\nIndent_Size=4\n\n[Makefile]\nindent_style = tab\n",
    );
    assert!(f.root);
    assert_eq!(f.sections.len(), 2);
    assert_eq!(f.sections[0].pattern, "*.rs");
    assert_eq!(
        f.sections[0].pairs,
        vec![
            ("indent_style".to_string(), "space".to_string()),
            ("indent_size".to_string(), "4".to_string())
        ]
    );
}

#[test]
fn parser_root_is_case_insensitive_and_only_in_the_preamble() {
    assert!(parse("ROOT = True\n").root);
    assert!(!parse("root = false\n").root);
    assert!(!parse("[*]\nroot = true\n").root);
    assert!(!parse("").root);
}

#[test]
fn parser_crlf_and_bom() {
    let f = parse("\u{feff}root = true\r\n[*]\r\nindent_size = 2\r\n");
    assert!(f.root);
    assert_eq!(f.sections[0].pairs[0], ("indent_size".into(), "2".into()));
}

#[test]
fn parser_whitespace_around_everything() {
    let f = parse("   [ *.c ]  \n\t key\t=\t value \t\n");
    // The brackets' text is the pattern as written, spaces included.
    assert_eq!(f.sections[0].pattern, " *.c ");
    assert_eq!(f.sections[0].pairs[0], ("key".into(), "value".into()));
}

#[test]
fn parser_malformed_lines_are_skipped() {
    let f = parse(
        "[*]\nthis is not a pair\n=novalue\nindent_size = 3\n[unterminated\nindent_size = 9\n[*.x]\ntab_width = 5\n",
    );
    // The broken header drops its whole section, `[*]` keeps its good pair.
    assert_eq!(f.sections.len(), 2);
    assert_eq!(
        f.sections[0].pairs,
        vec![("indent_size".into(), "3".into())]
    );
    assert_eq!(f.sections[1].pattern, "*.x");
}

#[test]
fn parser_value_may_hold_equals_and_semicolons() {
    let f = parse("[*]\nkey = a=b ; not a comment\n");
    assert_eq!(f.sections[0].pairs[0].1, "a=b ; not a comment");
}

#[test]
fn parser_section_header_with_trailing_comment_is_invalid() {
    let f = parse("[*.rs] ; comment\nindent_size = 4\n");
    assert!(f.sections.is_empty());
}

#[test]
fn parser_empty_and_pairs_before_sections() {
    assert!(parse("").sections.is_empty());
    let f = parse("indent_size = 4\n[*]\ntab_width = 2\n");
    assert_eq!(f.sections.len(), 1);
    assert_eq!(f.sections[0].pairs.len(), 1);
}

#[test]
fn parser_limits() {
    let long_key = "k".repeat(2000);
    let f = parse(&format!("[*]\n{long_key} = 1\nok = 2\n"));
    assert_eq!(f.sections[0].pairs.len(), 1);
    let long_section = format!("[{}]\na = 1\n", "x".repeat(5000));
    assert!(parse(&long_section).sections.is_empty());
}

// ---- properties and resolution ----------------------------------------------------------------

/// Resolves `file` with a virtual file system of `.editorconfig` texts.
fn resolve_in(files: &[(&str, &str)], file: &str) -> Resolved {
    let map: HashMap<PathBuf, Vec<u8>> = files
        .iter()
        .map(|(p, t)| (PathBuf::from(p), t.as_bytes().to_vec()))
        .collect();
    resolve_with(Path::new(file), &|p| map.get(p).cloned())
}

#[test]
fn nearest_file_wins_and_root_stops_the_climb() {
    let files = [
        (
            "/p/.editorconfig",
            "root = true\n[*]\nindent_size = 8\nend_of_line = lf\n",
        ),
        ("/p/src/.editorconfig", "[*.rs]\nindent_size = 4\n"),
        ("/.editorconfig", "[*]\ncharset = latin1\n"),
    ];
    let r = resolve_in(&files, "/p/src/main.rs");
    assert_eq!(r.indent_size, Some(IndentSize::Columns(4)));
    assert_eq!(r.end_of_line, Some(EndOfLine::Lf));
    // The file above the root is not read.
    assert_eq!(r.charset, None);
    assert_eq!(
        r.sources,
        vec![
            PathBuf::from("/p/src/.editorconfig"),
            PathBuf::from("/p/.editorconfig")
        ]
    );
    assert!(!r.visited.contains(&PathBuf::from("/.editorconfig")));
}

#[test]
fn without_a_root_the_climb_goes_to_the_top() {
    let files = [("/.editorconfig", "[*]\ncharset = latin1\n")];
    let r = resolve_in(&files, "/a/b/c.txt");
    assert_eq!(r.charset, Some(Charset::Latin1));
    assert_eq!(r.sources, vec![PathBuf::from("/.editorconfig")]);
    assert_eq!(r.visited.len(), 3); // /a/b, /a, /
}

#[test]
fn later_sections_win_within_a_file() {
    let files = [(
        "/p/.editorconfig",
        "root = true\n[*]\nindent_size = 2\n[*.rs]\nindent_size = 4\n[*.md]\nindent_size = 9\n",
    )];
    assert_eq!(
        resolve_in(&files, "/p/a.rs").indent_size,
        Some(IndentSize::Columns(4))
    );
    assert_eq!(
        resolve_in(&files, "/p/a.txt").indent_size,
        Some(IndentSize::Columns(2))
    );
}

#[test]
fn unset_removes_a_property() {
    let files = [
        (
            "/p/.editorconfig",
            "root = true\n[*]\nindent_size = 2\ntrim_trailing_whitespace = true\n",
        ),
        (
            "/p/doc/.editorconfig",
            "[*.md]\ntrim_trailing_whitespace = unset\nindent_size = UNSET\n",
        ),
    ];
    let r = resolve_in(&files, "/p/doc/a.md");
    assert_eq!(r.trim_trailing_whitespace, None);
    assert_eq!(r.indent_size, None);
    assert!(r.is_empty());
    let r = resolve_in(&files, "/p/doc/a.rs");
    assert_eq!(r.trim_trailing_whitespace, Some(true));
}

#[test]
fn values_and_names_are_case_insensitive() {
    let files = [(
        "/p/.editorconfig",
        "root=true\n[*]\nINDENT_STYLE = TAB\nEnd_Of_Line = CRLF\nCharset = UTF-8-BOM\nTrim_Trailing_Whitespace = TRUE\nInsert_Final_Newline = False\nMax_Line_Length = OFF\n",
    )];
    let r = resolve_in(&files, "/p/x");
    assert_eq!(r.indent_style, Some(IndentStyle::Tab));
    assert_eq!(r.end_of_line, Some(EndOfLine::CrLf));
    assert_eq!(r.charset, Some(Charset::Utf8Bom));
    assert_eq!(r.trim_trailing_whitespace, Some(true));
    assert_eq!(r.insert_final_newline, Some(false));
    assert_eq!(r.max_line_length, Some(MaxLineLength::Off));
}

#[test]
fn indent_defaults_follow_the_specification() {
    let one = |body: &str| {
        let t = format!("root = true\n[*]\n{body}");
        resolve_in(&[("/p/.editorconfig", t.as_str())], "/p/x")
    };
    // indent_style = tab alone: indent_size = tab.
    let r = one("indent_style = tab\n");
    assert_eq!(r.indent_size, Some(IndentSize::Tab));
    assert_eq!(r.raw["indent_size"], "tab");
    assert_eq!(r.tab_width, None);
    // indent_size = tab with a tab_width: that width.
    let r = one("indent_size = tab\ntab_width = 8\n");
    assert_eq!(r.indent_size, Some(IndentSize::Columns(8)));
    // A number is the default tab_width.
    let r = one("indent_size = 4\n");
    assert_eq!(r.tab_width, Some(4));
    assert_eq!(r.raw["tab_width"], "4");
    let r = one("indent_size = 4\ntab_width = 8\n");
    assert_eq!((r.indent_columns(), r.tab_width), (Some(4), Some(8)));
    // tab with nothing else: no number at all.
    let r = one("indent_size = tab\n");
    assert_eq!(r.indent_columns(), None);
    // Space style, no size: nothing invented.
    let r = one("indent_style = space\n");
    assert_eq!(r.indent_size, None);
}

#[test]
fn invalid_values_are_ignored_but_kept_raw() {
    let files = [(
        "/p/.editorconfig",
        "root=true\n[*]\nindent_style = tabs\nindent_size = big\ntab_width = 0\nend_of_line = windows\ncharset = ebcdic\nmax_line_length = x\ninsert_final_newline = maybe\ncustom = Value\n",
    )];
    let r = resolve_in(&files, "/p/x");
    assert_eq!(r.indent_style, None);
    assert_eq!(r.indent_size, None);
    assert_eq!(r.tab_width, None);
    assert_eq!(r.end_of_line, None);
    assert_eq!(r.charset, None);
    assert_eq!(r.max_line_length, None);
    assert_eq!(r.insert_final_newline, None);
    // Unknown properties keep their case.
    assert_eq!(r.raw["custom"], "Value");
}

#[test]
fn max_line_length_number() {
    let files = [(
        "/p/.editorconfig",
        "root=true\n[*.rs]\nmax_line_length = 100\n",
    )];
    assert_eq!(
        resolve_in(&files, "/p/a.rs").max_line_length,
        Some(MaxLineLength::Columns(100))
    );
    assert_eq!(resolve_in(&files, "/p/a.py").max_line_length, None);
}

#[test]
fn nested_pattern_is_relative_to_its_own_file() {
    let files = [
        (
            "/p/.editorconfig",
            "root=true\n[src/*.rs]\nindent_size = 4\n",
        ),
        ("/p/src/.editorconfig", "[inner/*.rs]\nindent_size = 3\n"),
    ];
    assert_eq!(
        resolve_in(&files, "/p/src/a.rs").indent_size,
        Some(IndentSize::Columns(4))
    );
    assert_eq!(
        resolve_in(&files, "/p/src/inner/a.rs").indent_size,
        Some(IndentSize::Columns(3))
    );
    assert_eq!(resolve_in(&files, "/p/other/a.rs").indent_size, None);
}

#[test]
fn pattern_with_alternatives_and_ranges_in_a_file() {
    let files = [(
        "/p/.editorconfig",
        "root = true\n[*.{rs,toml}]\nindent_size = 4\n[migrations/{1..99}_*.sql]\nindent_size = 2\n",
    )];
    assert_eq!(
        resolve_in(&files, "/p/Cargo.toml").indent_size,
        Some(IndentSize::Columns(4))
    );
    assert_eq!(
        resolve_in(&files, "/p/migrations/42_users.sql").indent_size,
        Some(IndentSize::Columns(2))
    );
    assert_eq!(
        resolve_in(&files, "/p/migrations/100_users.sql").indent_size,
        None
    );
}

#[test]
fn relative_paths_are_built_from_components_and_match_globs() {
    // Windows paths split on both separators when the host is Windows; on
    // other hosts the relative path is built from the components.
    let rel = relative(Path::new("/a/b/c d/e.rs"), Path::new("/a"));
    assert_eq!(rel, "b/c d/e.rs");
    assert!(m("b/*/e.rs", &rel));
}

#[test]
fn a_missing_or_invalid_utf8_file_does_not_break_resolution() {
    let mut map: HashMap<PathBuf, Vec<u8>> = HashMap::new();
    let mut bytes = b"root = true\n[*]\nindent_size = 5\n; \xff\xfe\n".to_vec();
    bytes.extend_from_slice(b"end_of_line = lf\n");
    map.insert(PathBuf::from("/p/.editorconfig"), bytes);
    let r = resolve_with(Path::new("/p/x.rs"), &|p| map.get(p).cloned());
    assert_eq!(r.indent_size, Some(IndentSize::Columns(5)));
    assert_eq!(r.end_of_line, Some(EndOfLine::Lf));
    let none = resolve_with(Path::new("/p/x.rs"), &|_| None);
    assert_eq!((none.indent_size, none.end_of_line), (None, None));
}

#[test]
fn describe_for_the_tooltip() {
    let files = [(
        "/p/.editorconfig",
        "root=true\n[*]\nindent_style = space\nindent_size = 4\nend_of_line = lf\ncharset = utf-8\n",
    )];
    assert_eq!(
        resolve_in(&files, "/p/x").describe(),
        "EditorConfig: 4 spaces, LF, utf-8"
    );
    let files = [(
        "/p/.editorconfig",
        "root=true\n[*]\nindent_style = tab\ntab_width = 8\ntrim_trailing_whitespace = true\ninsert_final_newline = true\nmax_line_length = 80\n",
    )];
    assert_eq!(
        resolve_in(&files, "/p/x").describe(),
        "EditorConfig: tabs (width 8), trim trailing whitespace, final newline, max line 80"
    );
    assert_eq!(
        resolve_in(&[], "/p/x").describe(),
        "EditorConfig: no properties set"
    );
}

#[test]
fn tidy_text() {
    assert_eq!(tidy("a  \nb\t\n", true, None), "a\nb\n");
    assert_eq!(tidy("a  \nb", false, None), "a  \nb");
    assert_eq!(tidy("a", false, Some(true)), "a\n");
    assert_eq!(tidy("a\n", false, Some(true)), "a\n");
    assert_eq!(tidy("a\n\n\n", false, Some(false)), "a");
    assert_eq!(tidy("", true, Some(true)), "");
    assert_eq!(tidy("a  ", true, Some(true)), "a\n");
    assert_eq!(tidy("日本  \n", true, None), "日本\n");
}

#[test]
fn deep_trees_are_bounded() {
    let deep = format!("/{}/x.rs", vec!["d"; 600].join("/"));
    let r = resolve_in(&[], &deep);
    assert!(r.visited.len() <= MAX_DEPTH);
}
