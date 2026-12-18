use ccl::extra::CodeLanguage;
use std::collections::BTreeMap;
use std::ops::{ControlFlow, Range};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use tree_sitter::{
    ParseOptions, Parser, Query, QueryCursor, QueryCursorOptions, StreamingIterator,
};

pub(super) const MAX_SOURCE: usize = 2 * 1024 * 1024;
pub(super) const MAX_QUERY: usize = 8192;
pub(super) const MAX_HITS: usize = 500;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Error {
    Language(String),
    Query(String),
    Capture(String),
    Template(String),
    Limit(&'static str),
    Cancelled,
    Overlap,
    Boundary,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Language(s) | Self::Query(s) | Self::Capture(s) | Self::Template(s) => {
                f.write_str(s)
            }
            Self::Limit(s) => write!(
                f,
                "Limit reached: {s}. Narrow the query or use a smaller file."
            ),
            Self::Cancelled => f.write_str("Structural search canceled."),
            Self::Overlap => {
                f.write_str("Replacement ranges overlap. Use a query selecting disjoint nodes.")
            }
            Self::Boundary => {
                f.write_str("A capture does not identify a nonempty UTF-8 source range.")
            }
        }
    }
}

impl std::error::Error for Error {}

#[derive(Debug)]
pub(super) struct Hit {
    pub range: Range<usize>,
    pub captures: BTreeMap<String, Range<usize>>,
}

#[derive(Debug)]
pub(super) struct Found {
    pub hits: Vec<Hit>,
    pub names: Vec<String>,
    pub limited: bool,
}

#[cfg(test)]
pub(super) fn search(
    language: CodeLanguage,
    source: &str,
    query: &str,
    cancel: &AtomicBool,
) -> Result<Found, Error> {
    search_until(
        language,
        source,
        query,
        cancel,
        Instant::now() + std::time::Duration::from_secs(2),
    )
}

/// Searches until `deadline`, which the caller shares with any follow-up work.
pub(super) fn search_until(
    language: CodeLanguage,
    source: &str,
    query: &str,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<Found, Error> {
    if cancel.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    if language == CodeLanguage::Java {
        return Err(Error::Language(
            "Structural search does not support Java.".into(),
        ));
    }
    let grammar = language.tree_sitter_language().ok_or_else(|| {
        Error::Language(format!(
            "{} has no compiled syntax grammar. Choose a supported source language.",
            language.name()
        ))
    })?;
    if source.len() > MAX_SOURCE || query.len() > MAX_QUERY {
        return Err(Error::Limit("2 MiB source / 8 KiB query"));
    }
    let interrupted = || {
        if cancel.load(Ordering::Relaxed) {
            Err(Error::Cancelled)
        } else if Instant::now() >= deadline {
            Err(Error::Limit("2 second search and replacement budget"))
        } else {
            Ok(())
        }
    };
    interrupted()?;
    let query = Query::new(&grammar, query).map_err(|e| {
        Error::Query(format!(
            "Query at {}:{}: {}",
            e.row + 1,
            e.column + 1,
            e.message
        ))
    })?;
    // Query compilation cannot be interrupted; stop here if it consumed the budget.
    interrupted()?;
    let names = query.capture_names();
    if !names.contains(&"match") {
        return Err(Error::Capture(
            "Add exactly one @match capture to each query result.".into(),
        ));
    }
    if names.len() > 128 || query.pattern_count() > 64 {
        return Err(Error::Limit("128 captures / 64 patterns"));
    }
    for pattern in 0..query.pattern_count() {
        if !query.general_predicates(pattern).is_empty()
            || !query.property_predicates(pattern).is_empty()
            || !query.property_settings(pattern).is_empty()
        {
            return Err(Error::Query("Use tree-sitter text predicates such as #eq? or #match?; custom/property predicates are unsupported.".into()));
        }
    }
    let mut parser = Parser::new();
    parser
        .set_language(&grammar)
        .map_err(|e| Error::Language(e.to_string()))?;
    let mut parse_progress = |_: &tree_sitter::ParseState| {
        if interrupted().is_err() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let tree = parser.parse_with_options(
        &mut |byte, _| source.as_bytes().get(byte..).unwrap_or_default(),
        None,
        Some(ParseOptions::new().progress_callback(&mut parse_progress)),
    );
    interrupted()?;
    let tree = tree.ok_or(Error::Limit("syntax parsing stopped"))?;
    let mut cursor = QueryCursor::new();
    cursor.set_match_limit(4096);
    let mut progress = |_: &tree_sitter::QueryCursorState| {
        if interrupted().is_err() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let mut hits = Vec::new();
    let mut limited = false;
    {
        let mut matches = cursor.matches_with_options(
            &query,
            tree.root_node(),
            source.as_bytes(),
            QueryCursorOptions::new().progress_callback(&mut progress),
        );
        while let Some(found) = matches.next() {
            interrupted()?;
            if hits.len() == MAX_HITS {
                limited = true;
                break;
            }
            let mut captures = BTreeMap::new();
            for capture in found.captures() {
                let index = usize::try_from(capture.index).map_err(|_| Error::Boundary)?;
                let name = names[index];
                let range = capture.node.byte_range();
                if source.get(range.clone()).is_none() {
                    return Err(Error::Boundary);
                }
                if captures.insert(name.to_string(), range).is_some() {
                    return Err(Error::Capture(format!(
                        "@{name} occurs more than once in a result. Give captures unique names."
                    )));
                }
            }
            let range = captures
                .get("match")
                .ok_or_else(|| Error::Capture("A result has no @match capture.".into()))?
                .clone();
            if range.is_empty() {
                return Err(Error::Boundary);
            }
            hits.push(Hit { range, captures });
        }
    }
    interrupted()?;
    limited |= cursor.did_exceed_match_limit();
    hits.sort_by_key(|h| (h.range.start, h.range.end));
    Ok(Found {
        hits,
        names: names.iter().map(|s| (*s).to_string()).collect(),
        limited,
    })
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
