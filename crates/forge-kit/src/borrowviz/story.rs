//! A borrow-checker error as a story the editor draws: the borrow region, the conflicting point, the related
//! locations (rustc's labels, verbatim) and a one-line explanation with a tip.  Message text is used only to name the
//! variable; when it cannot be read the story degrades to the related locations and the compiler's own message.

use std::path::PathBuf;
use std::sync::OnceLock;

use regex::Regex;

use super::codes::{Shape, code_info};
use crate::lsp::CharRange;

/// A related location of a diagnostic (`file: None` is the diagnostic's own file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelatedInput {
    pub file: Option<PathBuf>,
    pub range: CharRange,
    pub message: String,
}

/// A diagnostic as the story builder reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagInput {
    pub code: Option<String>,
    pub is_error: bool,
    pub message: String,
    pub range: CharRange,
    pub related: Vec<RelatedInput>,
}

/// A place the story points to, with rustc's label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoryPoint {
    pub file: Option<PathBuf>,
    pub range: CharRange,
    pub label: String,
}

/// What the editor draws for an explainable error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BorrowStory {
    pub code: &'static str,
    pub var: Option<String>,
    /// The borrow from where it starts to its last use (same file only).
    pub region: Option<CharRange>,
    /// The diagnostic's own range: the use that conflicts.
    pub conflict: CharRange,
    /// Same-file points in position order, then other files' in the server's order.
    pub points: Vec<StoryPoint>,
    pub explanation: String,
    pub tip: &'static str,
    /// The variable could not be read from the message: only the related locations are shown.
    pub degraded: bool,
}

/// An error (not a companion hint) whose code the table knows.
pub fn explainable(d: &DiagInput) -> bool {
    d.is_error && d.code.as_deref().and_then(code_info).is_some()
}

/// The first backtick-quoted place expression of a message (`x`, `*x`, `self.items`, `v[..]`); types and paths are
/// not places.
pub fn variable_name(message: &str) -> Option<String> {
    static PLACE: OnceLock<Regex> = OnceLock::new();
    let place = PLACE.get_or_init(|| {
        Regex::new(r"^\**[A-Za-z_][A-Za-z0-9_]*(\.[A-Za-z0-9_]+|\[[^\]]*\])*$")
            .expect("a valid pattern")
    });
    message
        .split('`')
        .skip(1)
        .step_by(2)
        .find(|t| place.is_match(t))
        .map(str::to_string)
}

/// The story of an explainable error, `None` for anything else.
pub fn build_story(d: &DiagInput) -> Option<BorrowStory> {
    if !explainable(d) {
        return None;
    }
    let info = code_info(d.code.as_deref()?)?;
    let mut seen: Vec<(Option<PathBuf>, CharRange)> = Vec::new();
    let (mut same, mut other) = (Vec::new(), Vec::new());
    for r in &d.related {
        let key = (r.file.clone(), r.range);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let p = StoryPoint {
            file: r.file.clone(),
            range: r.range,
            label: r.message.clone(),
        };
        if r.file.is_none() {
            same.push(p)
        } else {
            other.push(p)
        }
    }
    same.sort_by_key(|p| (p.range.start, p.range.end));
    let var = variable_name(&d.message);
    let (explanation, region) = match &var {
        None => (format!("{}: {}", info.code, d.message), None),
        Some(v) => {
            // From the nearest point at or before the conflict to the last one after it: a far-away note (a
            // parameter to change, a declaration) does not stretch the borrow.
            let region = (info.shape == Shape::Region && !same.is_empty()).then(|| {
                let at = d.range.start;
                let start = same
                    .iter()
                    .map(|p| p.range.start)
                    .filter(|s| *s <= at)
                    .max()
                    .unwrap_or(at);
                let end = same
                    .iter()
                    .filter(|p| p.range.start >= at)
                    .map(|p| p.range.end)
                    .chain([d.range.end])
                    .max();
                CharRange::new(start, end.unwrap_or(d.range.end))
            });
            (
                format!("{}: {}", info.code, info.summary.replace("{var}", v)),
                region,
            )
        }
    };
    Some(BorrowStory {
        code: info.code,
        degraded: var.is_none(),
        var,
        region,
        conflict: d.range,
        points: same.into_iter().chain(other).collect(),
        explanation,
        tip: info.tip,
    })
}
