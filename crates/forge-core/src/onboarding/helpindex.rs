//! Full-text search of the help from inside the IDE.  The help build
//! (`docs/gen`) writes an inverted index of every page to
//! `assets/search-index.js` (`window.RS_SEARCH={"docs":[[title, url,
//! section, summary]...],"terms":{"word":[doc, score, ...]}}`); this reads
//! it and ranks pages by the same rules as the help's own search page, so
//! Help > Search Help and Search Everywhere find what the browser would.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// A page of the help.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub title: String,
    /// Relative to the help folder (`guides/debugging.html`).
    pub url: String,
    /// The part of the help it is in (`Guides`, `Components`).
    pub section: String,
    pub summary: String,
}

/// The index.
#[derive(Clone, Debug, Default)]
pub struct FullText {
    pub pages: Vec<Page>,
    terms: BTreeMap<String, Vec<(usize, u32)>>,
}

const STOP: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "for", "from", "has", "in", "is", "it", "its",
    "of", "on", "or", "that", "the", "this", "to", "was", "with", "you", "your", "can", "when",
    "which", "not", "but", "into",
];

/// The words of `text` as the generator indexes them.
pub fn tokenize(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| w.chars().count() >= 2)
        .map(|w| w.to_lowercase())
        .filter(|w| !STOP.contains(&w.as_str()))
        .collect()
}

impl FullText {
    /// Reads the text of `search-index.js`.
    pub fn parse(js: &str) -> Option<FullText> {
        let start = js.find('{')?;
        let end = js.rfind('}')?;
        let v: serde_json::Value = serde_json::from_str(js.get(start..=end)?).ok()?;
        let docs = v.get("docs")?.as_array()?;
        let mut pages = Vec::with_capacity(docs.len());
        for d in docs {
            let f = |i: usize| d.get(i).and_then(|x| x.as_str()).unwrap_or("").to_string();
            pages.push(Page {
                title: f(0),
                url: f(1),
                section: f(2),
                summary: f(3),
            });
        }
        let mut terms = BTreeMap::new();
        for (term, list) in v.get("terms")?.as_object()? {
            let nums: Vec<u64> = list.as_array()?.iter().filter_map(|n| n.as_u64()).collect();
            let postings = nums
                .as_chunks::<2>()
                .0
                .iter()
                .map(|[d, n]| (*d as usize, *n as u32))
                .filter(|(d, _)| *d < pages.len())
                .collect();
            terms.insert(term.clone(), postings);
        }
        Some(FullText { pages, terms })
    }

    /// The index of the help in `dir` (`None`: no help built there).
    pub fn load(dir: &Path) -> Option<FullText> {
        let text = std::fs::read_to_string(dir.join("assets").join("search-index.js")).ok()?;
        FullText::parse(&text)
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    /// The pages matching every word of `q` (a word matches the terms it
    /// begins), best first.
    pub fn search(&self, q: &str, limit: usize) -> Vec<&Page> {
        let words = tokenize(q);
        if words.is_empty() {
            return Vec::new();
        }
        let mut total: HashMap<usize, u32> = HashMap::new();
        for (i, w) in words.iter().enumerate() {
            let mut this: HashMap<usize, u32> = HashMap::new();
            for (term, list) in self.terms.range(w.clone()..) {
                if !term.starts_with(w.as_str()) {
                    break;
                }
                let mul = if term == w { 2 } else { 1 };
                for &(d, s) in list {
                    let e = this.entry(d).or_default();
                    *e = (*e).max(s * mul);
                }
            }
            if i == 0 {
                total = this;
            } else {
                total = total
                    .into_iter()
                    .filter_map(|(d, s)| this.get(&d).map(|t| (d, s + t)))
                    .collect();
            }
        }
        let mut hits: Vec<(usize, u32)> = total.into_iter().collect();
        hits.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        hits.into_iter()
            .take(limit)
            .map(|(d, _)| &self.pages[d])
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JS: &str = r#"window.RS_SEARCH={"docs":[["Debugging","guides/debugging.html","Guides","Breakpoints"],["Button","components/Button.html","Components","A push button"],["Terminal","guides/terminal.html","Guides",""]],"terms":{"breakpoint":[0,25],"breakpoints":[0,5],"button":[1,40,2,1],"debugging":[0,20],"terminal":[2,20]}};
"#;

    #[test]
    fn the_generators_index_is_read_and_ranked() {
        let ix = FullText::parse(JS).unwrap();
        assert_eq!(ix.pages.len(), 3);
        let hits = ix.search("breakp", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].url, "guides/debugging.html");
        assert_eq!(
            ix.search("button", 10)[0].title,
            "Button",
            "the better score first"
        );
        assert_eq!(
            ix.search("button terminal", 10).len(),
            1,
            "every word must match"
        );
        assert_eq!(ix.search("button terminal", 10)[0].title, "Terminal");
        assert!(ix.search("the", 10).is_empty(), "a stop word is nothing");
        assert!(FullText::parse("garbage").is_none());
    }
}
