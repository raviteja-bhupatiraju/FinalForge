use super::engine::{Error, Found, Hit, MAX_QUERY};

const MAX_OUTPUT: usize = 8 * 1024 * 1024;

enum Part<'a> {
    Text(&'a str),
    Capture(&'a str),
}

fn parse<'a>(template: &'a str, names: &[String]) -> Result<Vec<Part<'a>>, Error> {
    if template.len() > MAX_QUERY {
        return Err(Error::Limit("8 KiB replacement template"));
    }
    let mut parts = Vec::new();
    let mut remaining = template;
    while let Some(at) = remaining.find('$') {
        parts.push(Part::Text(&remaining[..at]));
        remaining = &remaining[at + 1..];
        if let Some(rest) = remaining.strip_prefix('$') {
            parts.push(Part::Text("$"));
            remaining = rest;
        } else if let Some(rest) = remaining.strip_prefix('{') {
            let end = rest
                .find('}')
                .ok_or_else(|| Error::Template("Close the replacement capture with }.".into()))?;
            let name = &rest[..end];
            if !names.iter().any(|n| n == name) {
                return Err(Error::Template(format!(
                    "Unknown capture ${{{name}}}. Use a name declared by the query."
                )));
            }
            parts.push(Part::Capture(name));
            remaining = &rest[end + 1..];
        } else {
            return Err(Error::Template(
                "Use ${capture} for source text or $$ for a literal dollar.".into(),
            ));
        }
    }
    parts.push(Part::Text(remaining));
    Ok(parts)
}

fn expand(parts: &[Part<'_>], source: &str, hit: &Hit) -> Result<String, Error> {
    let mut text = String::new();
    for part in parts {
        let next = match part {
            Part::Text(text) => *text,
            Part::Capture(name) => {
                let range = hit.captures.get(*name).ok_or_else(|| {
                    Error::Template(format!("Capture @{} is missing from a result.", name))
                })?;
                source.get(range.clone()).ok_or(Error::Boundary)?
            }
        };
        if next.len() > MAX_OUTPUT.saturating_sub(text.len()) {
            return Err(Error::Limit("8 MiB replacement output"));
        }
        text.push_str(next);
    }
    Ok(text)
}

/// Replacement texts keyed by the index of the hit they replace, in source order.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Replacements {
    pub items: Vec<(usize, String)>,
    /// Hits left out because they were nested inside, or identical to, a kept hit.
    pub skipped: usize,
}

pub(super) fn replacements(
    found: &Found,
    source: &str,
    template: &str,
) -> Result<Replacements, Error> {
    if found.limited {
        return Err(Error::Limit(
            "search was truncated; replacement requires complete results",
        ));
    }
    let parts = parse(template, &found.names)?;
    for hit in &found.hits {
        if hit.range.is_empty() || source.get(hit.range.clone()).is_none() {
            return Err(Error::Boundary);
        }
    }
    // Outermost first: by start, then longest first, so inner and duplicate hits follow
    // the hit that contains them.
    let mut order: Vec<usize> = (0..found.hits.len()).collect();
    order.sort_by_key(|&i| {
        let r = &found.hits[i].range;
        (r.start, std::cmp::Reverse(r.end))
    });
    let mut kept: Option<std::ops::Range<usize>> = None;
    let mut skipped = 0usize;
    let mut total = 0usize;
    let mut items = Vec::new();
    for i in order {
        let hit = &found.hits[i];
        if let Some(outer) = &kept
            && hit.range.start < outer.end
        {
            if hit.range.end <= outer.end {
                skipped += 1;
                continue;
            }
            return Err(Error::Overlap);
        }
        kept = Some(hit.range.clone());
        let text = expand(&parts, source, hit)?;
        total = total
            .checked_add(text.len())
            .ok_or(Error::Limit("replacement output"))?;
        if total > MAX_OUTPUT {
            return Err(Error::Limit("8 MiB replacement output"));
        }
        items.push((i, text));
    }
    Ok(Replacements { items, skipped })
}
