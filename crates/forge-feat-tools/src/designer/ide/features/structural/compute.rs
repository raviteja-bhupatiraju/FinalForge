use super::*;
use crate::refactor::textpos::LineIndex;
use std::time::{Duration, Instant};

pub(super) struct Computed {
    pub found: engine::Found,
    pub edits: Option<Vec<lsp_types::TextEdit>>,
    pub rows: Vec<String>,
    /// Nested or duplicate hits left out of the replacement.
    pub skipped: usize,
}

pub(super) fn compute(
    snapshot: &Snapshot,
    replacement: Option<&str>,
    cancel: &AtomicBool,
) -> Result<Computed, engine::Error> {
    let deadline = Instant::now() + Duration::from_secs(2);
    let check = || {
        if cancel.load(Ordering::Relaxed) {
            Err(engine::Error::Cancelled)
        } else if Instant::now() >= deadline {
            Err(engine::Error::Limit(
                "2 second search and replacement budget",
            ))
        } else {
            Ok(())
        }
    };
    let found = engine::search_until(
        snapshot.language,
        &snapshot.source,
        &snapshot.query,
        cancel,
        deadline,
    )?;
    check()?;
    let mut skipped = 0;
    let edits = match replacement {
        None => None,
        Some(template) => {
            let planned = template::replacements(&found, &snapshot.source, template)?;
            skipped = planned.skipped;
            let index = LineIndex::new(&snapshot.source);
            let mut edits = Vec::new();
            for (at, new_text) in planned.items {
                check()?;
                let hit = &found.hits[at];
                edits.push(lsp_types::TextEdit {
                    range: lsp_types::Range::new(
                        index.position(&snapshot.source, hit.range.start, snapshot.encoding),
                        index.position(&snapshot.source, hit.range.end, snapshot.encoding),
                    ),
                    new_text,
                });
            }
            Some(edits)
        }
    };
    let index = LineIndex::new(&snapshot.source);
    let mut rows = Vec::new();
    for hit in &found.hits {
        check()?;
        let (line, col) = index.char_pos(&snapshot.source, hit.range.start);
        let excerpt: String = snapshot.source[hit.range.clone()]
            .chars()
            .take(90)
            .map(|c| if c.is_whitespace() { ' ' } else { c })
            .collect();
        rows.push(format!("{}:{}  {excerpt}", line + 1, col + 1));
    }
    check()?;
    Ok(Computed {
        found,
        edits,
        rows,
        skipped,
    })
}
