//! Surround With statements (IntelliJ's Ctrl+Alt+T: if, while, for, try,
//! region...) as pure text functions: the templates a language has and the
//! wrapping of whole lines in one.  A language without templates for a
//! construct is not offered it (Rust has no `try`, Go no `while`); a
//! language without a row gets none.  The brackets, quotes and tags of the
//! editor's own Surround With are not here.

/// One way to wrap lines.  `{c}` in an opening line marks the placeholder
/// the caret selects afterwards; a leading `\t` in a closing line is one
/// extra indent level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Template {
    pub label: &'static str,
    open: &'static [&'static str],
    close: &'static [&'static str],
    placeholder: &'static str,
    /// Whether the wrapped lines move one level in.
    indent: bool,
}

const fn t(
    label: &'static str,
    open: &'static [&'static str],
    close: &'static [&'static str],
    placeholder: &'static str,
) -> Template {
    Template {
        label,
        open,
        close,
        placeholder,
        indent: true,
    }
}

const REGION: Template = Template {
    label: "region",
    open: &[],
    close: &[],
    placeholder: "name",
    indent: false,
};

/// The templates of `lang` (the IDE's language id), region last.
pub fn templates(lang: &str) -> Vec<Template> {
    let mut all: Vec<Template> = match lang {
        "rust" => vec![
            t("if", &["if {c} {"], &["}"], "condition"),
            t(
                "if / else",
                &["if {c} {"],
                &["} else {", "\t", "}"],
                "condition",
            ),
            t("while", &["while {c} {"], &["}"], "condition"),
            t("for", &["for item in {c} {"], &["}"], "items"),
            t("loop", &["loop {"], &["}"], ""),
            t("unsafe", &["unsafe {"], &["}"], ""),
            t("block", &["{"], &["}"], ""),
        ],
        "go" => vec![
            t("if", &["if {c} {"], &["}"], "condition"),
            t(
                "if / else",
                &["if {c} {"],
                &["} else {", "\t", "}"],
                "condition",
            ),
            t("for", &["for {c} {"], &["}"], "condition"),
            t(
                "for range",
                &["for _, item := range {c} {"],
                &["}"],
                "items",
            ),
            t("func literal", &["func() {"], &["}()"], ""),
            t("block", &["{"], &["}"], ""),
        ],
        "zig" => vec![
            t("if", &["if ({c}) {"], &["}"], "condition"),
            t(
                "if / else",
                &["if ({c}) {"],
                &["} else {", "\t", "}"],
                "condition",
            ),
            t("while", &["while ({c}) {"], &["}"], "condition"),
            t("for", &["for ({c}) |item| {"], &["}"], "items"),
            t("block", &["{"], &["}"], ""),
        ],
        "c" | "cpp" | "java" | "csharp" => vec![
            t("if", &["if ({c}) {"], &["}"], "condition"),
            t(
                "if / else",
                &["if ({c}) {"],
                &["} else {", "\t", "}"],
                "condition",
            ),
            t("while", &["while ({c}) {"], &["}"], "condition"),
            t("for", &["for (int i = 0; i < {c}; i++) {"], &["}"], "count"),
            t(
                "try / catch",
                &["try {"],
                &["} catch (...) {", "\t", "}"],
                "",
            ),
            t("block", &["{"], &["}"], ""),
        ],
        "javascript" | "typescript" => vec![
            t("if", &["if ({c}) {"], &["}"], "condition"),
            t(
                "if / else",
                &["if ({c}) {"],
                &["} else {", "\t", "}"],
                "condition",
            ),
            t("while", &["while ({c}) {"], &["}"], "condition"),
            t("for of", &["for (const item of {c}) {"], &["}"], "items"),
            t(
                "try / catch",
                &["try {"],
                &["} catch (error) {", "\tthrow error;", "}"],
                "",
            ),
            t("block", &["{"], &["}"], ""),
        ],
        "python" => vec![
            t("if", &["if {c}:"], &[], "condition"),
            t("if / else", &["if {c}:"], &["else:", "\tpass"], "condition"),
            t("while", &["while {c}:"], &[], "condition"),
            t("for", &["for item in {c}:"], &[], "items"),
            t(
                "try / except",
                &["try:"],
                &["except Exception as error:", "\traise"],
                "",
            ),
            t("with", &["with {c}:"], &[], "open(path) as file"),
        ],
        "nim" => vec![
            t("if", &["if {c}:"], &[], "condition"),
            t(
                "if / else",
                &["if {c}:"],
                &["else:", "\tdiscard"],
                "condition",
            ),
            t("while", &["while {c}:"], &[], "condition"),
            t("for", &["for item in {c}:"], &[], "items"),
            t(
                "try / except",
                &["try:"],
                &["except CatchableError:", "\traise"],
                "",
            ),
            t("block", &["block:"], &[], ""),
        ],
        _ => Vec::new(),
    };
    all.extend(line_comment(lang).map(region));
    all
}

/// The line comment prefix of the languages that have a template row (and Haskell's).
fn line_comment(lang: &str) -> Option<&'static str> {
    match lang {
        "rust" | "go" | "zig" | "c" | "cpp" | "java" | "csharp" | "javascript" | "typescript" => {
            Some("//")
        }
        "python" | "nim" => Some("#"),
        "haskell" => Some("--"),
        _ => None,
    }
}

/// The region template of a line comment prefix.
fn region(prefix: &str) -> Template {
    let (open, close): (&'static [&'static str], &'static [&'static str]) = match prefix {
        "//" => (&["// region {c}"], &["// endregion"]),
        "#" => (&["# region {c}"], &["# endregion"]),
        _ => (&["-- region {c}"], &["-- endregion"]),
    };
    Template {
        open,
        close,
        ..REGION
    }
}

/// The wrapped lines, and the placeholder to select: `(line index, start column, end column)` in them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Surrounded {
    pub lines: Vec<String>,
    pub select: Option<(usize, usize, usize)>,
}

/// Wraps `lines` (whole lines of the file) in `template`; `unit` is one indent level.
pub fn surround(template: &Template, lines: &[String], unit: &str) -> Surrounded {
    let base = lines
        .iter()
        .find(|l| !l.trim().is_empty())
        .map_or("", |l| &l[..l.len() - l.trim_start().len()])
        .to_string();
    let mut out = Vec::new();
    let mut select = None;
    for open in template.open {
        match open.find("{c}") {
            Some(at) => {
                let head = format!("{base}{}", &open[..at]);
                let col = head.chars().count();
                select = Some((out.len(), col, col + template.placeholder.chars().count()));
                out.push(format!("{head}{}{}", template.placeholder, &open[at + 3..]));
            }
            None => out.push(format!("{base}{open}")),
        }
    }
    for l in lines {
        out.push(if template.indent && !l.trim().is_empty() {
            format!("{unit}{l}")
        } else {
            l.clone()
        });
    }
    for close in template.close {
        let rest = close.trim_start_matches('\t');
        let extra = close.len() - rest.len();
        out.push(format!("{base}{}{rest}", unit.repeat(extra)));
    }
    Surrounded { lines: out, select }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(lang: &str, label: &str) -> Template {
        *templates(lang).iter().find(|t| t.label == label).unwrap()
    }

    fn body() -> Vec<String> {
        vec!["    a();".into(), "".into(), "    b();".into()]
    }

    #[test]
    fn rust_if_indents_the_body_and_selects_the_condition() {
        let s = surround(&find("rust", "if"), &body(), "    ");
        assert_eq!(
            s.lines,
            [
                "    if condition {",
                "        a();",
                "",
                "        b();",
                "    }"
            ]
        );
        assert_eq!(s.select, Some((0, 7, 16)));
    }

    #[test]
    fn else_branches_and_closing_lines_use_the_indent_unit() {
        let s = surround(&find("go", "if / else"), &["\tx()".to_string()], "\t");
        assert_eq!(
            s.lines,
            ["\tif condition {", "\t\tx()", "\t} else {", "\t\t", "\t}"]
        );
    }

    #[test]
    fn python_blocks_have_no_closing_lines_and_try_has_a_handler() {
        let s = surround(&find("python", "while"), &["x()".to_string()], "    ");
        assert_eq!(s.lines, ["while condition:", "    x()"]);
        let s = surround(
            &find("python", "try / except"),
            &["x()".to_string()],
            "    ",
        );
        assert_eq!(
            s.lines,
            ["try:", "    x()", "except Exception as error:", "    raise"]
        );
        assert_eq!(s.select, None);
    }

    #[test]
    fn region_is_not_indented_and_only_languages_with_a_comment_have_it() {
        let s = surround(&find("rust", "region"), &["fn a() {}".to_string()], "    ");
        assert_eq!(s.lines, ["// region name", "fn a() {}", "// endregion"]);
        assert!(templates("haskell").iter().all(|t| t.label == "region"));
        assert!(templates("ocaml").is_empty());
        assert!(templates("rust").iter().all(|t| t.label != "try / catch"));
        assert!(templates("rust").iter().any(|t| t.label == "unsafe"));
    }
}
