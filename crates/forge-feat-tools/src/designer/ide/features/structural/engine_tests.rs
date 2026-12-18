use super::super::template::replacements;
use super::*;

const CALLS: &str =
    "(call_expression function: (identifier) @name arguments: (arguments) @args) @match";

fn find(source: &str, query: &str) -> Result<Found, Error> {
    search(CodeLanguage::Rust, source, query, &AtomicBool::new(false))
}

#[test]
fn structural_query_matches_calls_in_unsaved_source_not_comments_or_strings() {
    let source = "fn main() { old(1); let text = \"old(2)\"; /* old(3) */ old(4); }";
    let found = find(source, CALLS).unwrap();
    assert_eq!(
        found
            .hits
            .iter()
            .map(|h| &source[h.range.clone()])
            .collect::<Vec<_>>(),
        ["old(1)", "old(4)"]
    );
    assert_eq!(&source[found.hits[0].captures["name"].clone()], "old");
    assert_eq!(&source[found.hits[1].captures["args"].clone()], "(4)");
}

#[test]
fn structural_unicode_multiline_templates_preserve_source_and_escape_dollars() {
    let source = "fn main() { let 名 = \"😀\";\n    old(\n        名\n    ); }";
    let found = find(source, CALLS).unwrap();
    assert_eq!(
        replacements(&found, source, "new${args} + $$")
            .unwrap()
            .items
            .into_iter()
            .map(|(_, text)| text)
            .collect::<Vec<_>>(),
        ["new(\n        名\n    ) + $"]
    );
    let index = crate::refactor::textpos::LineIndex::new(source);
    assert_eq!(index.char_pos(source, found.hits[0].range.start), (1, 4));
    assert_eq!(index.char_pos(source, found.hits[0].range.end), (3, 5));
}

#[test]
fn structural_nim_uses_its_existing_compiled_grammar() {
    let source = "let count = 3\necho count\n";
    let found = search(
        CodeLanguage::Nim,
        source,
        "(identifier) @match",
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(
        found
            .hits
            .iter()
            .filter(|h| &source[h.range.clone()] == "count")
            .count()
            >= 2
    );
}

#[test]
fn structural_invalid_queries_captures_and_templates_are_errors() {
    for query in [
        "(",
        "(identifier) @name",
        "(identifier) @match @match",
        "(identifier) @match @same @same",
        "((identifier) @match (#unknown? @match))",
    ] {
        assert!(find("fn main() { old(1); }", query).is_err(), "{query}");
    }
    let source = "fn main() { old(1); }";
    let found = find(source, CALLS).unwrap();
    for template in ["${missing}", "${args", "$args", "${}"] {
        assert!(
            replacements(&found, source, template).is_err(),
            "{template}"
        );
    }
    let optional = find(source, "(call_expression function: (identifier) @name arguments: (arguments (identifier)? @optional)) @match").unwrap();
    assert!(replacements(&optional, source, "${optional}").is_err());
}

#[test]
fn structural_overlaps_and_truncated_results_cannot_be_replaced() {
    let nested = "fn main() { outer(inner(1)); }";
    let found = find(nested, CALLS).unwrap();
    assert_eq!(found.hits.len(), 2);
    // The outermost hit is kept; the nested one is skipped and counted.
    let planned = replacements(&found, nested, "new${args}").unwrap();
    assert_eq!(planned.skipped, 1);
    assert_eq!(planned.items.len(), 1);
    assert_eq!(
        &nested[found.hits[planned.items[0].0].range.clone()],
        "outer(inner(1))"
    );
    // Identical ranges (two patterns matching one node) are deduplicated.
    let twice = find("fn main() { old(1); }", &format!("{CALLS}\n{CALLS}")).unwrap();
    assert_eq!(twice.hits.len(), 2);
    let planned = replacements(&twice, "fn main() { old(1); }", "new${args}").unwrap();
    assert_eq!((planned.items.len(), planned.skipped), (1, 1));
    let many = format!("fn main() {{ {} }}", "old(1);".repeat(MAX_HITS + 1));
    let found = find(&many, CALLS).unwrap();
    assert_eq!(found.hits.len(), MAX_HITS);
    assert!(found.limited);
    assert!(replacements(&found, &many, "new${args}").is_err());
}

#[test]
fn structural_zero_cancel_limits_and_java_refusal_are_explicit() {
    assert!(find("fn main() {}", CALLS).unwrap().hits.is_empty());
    assert!(matches!(
        search(CodeLanguage::Rust, "", CALLS, &AtomicBool::new(true)),
        Err(Error::Cancelled)
    ));
    assert!(matches!(
        find(&" ".repeat(MAX_SOURCE + 1), CALLS),
        Err(Error::Limit(_))
    ));
    assert!(matches!(
        find("", &" ".repeat(MAX_QUERY + 1)),
        Err(Error::Limit(_))
    ));
    assert!(matches!(
        search(
            CodeLanguage::Java,
            "",
            "(_) @match",
            &AtomicBool::new(false)
        ),
        Err(Error::Language(_))
    ));
    assert!(matches!(
        search(
            CodeLanguage::None,
            "",
            "(_) @match",
            &AtomicBool::new(false)
        ),
        Err(Error::Language(_))
    ));
}
