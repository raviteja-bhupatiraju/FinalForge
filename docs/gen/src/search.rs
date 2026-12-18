//! The full-text search index: an inverted index of every page, written
//! as a script (`search-index.js`) so that search works from `file://`
//! with no server.  `query` here is the same algorithm as the page's
//! `app.js`, so the tests check what readers get.

use std::collections::{BTreeMap, HashMap};

/// One page as the index sees it.
pub struct Doc {
    pub title: String,
    pub url: String,
    pub section: String,
    /// The first words of the page, shown under a result.
    pub summary: String,
}

#[derive(Default)]
pub struct SearchIndex {
    pub docs: Vec<Doc>,
    /// term -> (doc, score), best first.
    pub terms: BTreeMap<String, Vec<(usize, u32)>>,
}

const STOP: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "for", "from", "has", "in", "is", "it", "its",
    "of", "on", "or", "that", "the", "this", "to", "was", "with", "you", "your", "can", "when",
    "which", "not", "but", "into",
];

/// Lower-case words of letters, digits and `_`; `OnClick` and `on_click`
/// are words as written.  One-letter words and stop words are dropped.
pub fn tokenize(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| w.chars().count() >= 2)
        .map(|w| w.to_lowercase())
        .filter(|w| !STOP.contains(&w.as_str()))
        .collect()
}

/// Most entries a term keeps (the best scoring pages).
const MAX_PER_TERM: usize = 60;

impl SearchIndex {
    /// Adds a page: title words weigh 20, heading words 5, body words 1
    /// each (a word's body count is capped at 10).
    pub fn add(&mut self, doc: Doc, headings: &str, body: &str) {
        let id = self.docs.len();
        let mut score: HashMap<String, u32> = HashMap::new();
        for w in tokenize(&doc.title) {
            *score.entry(w).or_default() += 20;
        }
        for w in tokenize(headings) {
            *score.entry(w).or_default() += 5;
        }
        let mut body_count: HashMap<String, u32> = HashMap::new();
        for w in tokenize(body) {
            *body_count.entry(w).or_default() += 1;
        }
        for (w, n) in body_count {
            *score.entry(w).or_default() += n.min(10);
        }
        for (w, s) in score {
            self.terms.entry(w).or_default().push((id, s));
        }
        self.docs.push(doc);
    }

    /// Sorts and trims the postings; call once every page is added.
    pub fn finish(&mut self) {
        for list in self.terms.values_mut() {
            list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            list.truncate(MAX_PER_TERM);
        }
    }

    /// The pages matching every word of `q`, best first.  A word matches
    /// the terms it begins; a page scores its best matching term for each
    /// word (an exact match counts double), summed over the words.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn query(&self, q: &str) -> Vec<usize> {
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
        hits.into_iter().map(|(d, _)| d).collect()
    }

    /// `window.RS_SEARCH = {...}`: docs as [title, url, section, summary],
    /// terms as {term: [doc, score, doc, score, ...]}.
    pub fn to_js(&self) -> String {
        let mut s = String::with_capacity(1 << 20);
        s.push_str("window.RS_SEARCH={\"docs\":[");
        for (i, d) in self.docs.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push('[');
            for (j, f) in [&d.title, &d.url, &d.section, &d.summary]
                .iter()
                .enumerate()
            {
                if j > 0 {
                    s.push(',');
                }
                json_str(&mut s, f);
            }
            s.push(']');
        }
        s.push_str("],\"terms\":{");
        for (i, (t, list)) in self.terms.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            json_str(&mut s, t);
            s.push_str(":[");
            for (j, (d, sc)) in list.iter().enumerate() {
                if j > 0 {
                    s.push(',');
                }
                s.push_str(&format!("{d},{sc}"));
            }
            s.push(']');
        }
        s.push_str("}};\n");
        s
    }
}

pub fn json_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push(' '),
            '<' => out.push_str("\\u003c"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(title: &str) -> Doc {
        Doc {
            title: title.into(),
            url: format!("{}.html", title.replace(' ', "-")),
            section: "Guides".into(),
            summary: String::new(),
        }
    }

    fn index() -> SearchIndex {
        let mut ix = SearchIndex::default();
        ix.add(
            doc("Button"),
            "Properties Events",
            "Caption OnClick the button runs code when clicked",
        );
        ix.add(
            doc("The form designer"),
            "Anchors Guides",
            "Drag a control; anchors keep it in place when the form resizes. Button",
        );
        ix.add(
            doc("Keyboard shortcuts"),
            "",
            "F9 runs the project; Ctrl+F9 compiles it",
        );
        ix.finish();
        ix
    }

    #[test]
    fn tokenizes_words_and_drops_stop_words() {
        assert_eq!(
            tokenize("The OnClick event, of a Button_1!"),
            vec!["onclick", "event", "button_1"]
        );
        assert_eq!(tokenize("Ctrl+F9"), vec!["ctrl", "f9"]);
    }

    #[test]
    fn titles_rank_first_and_prefixes_match() {
        let ix = index();
        assert_eq!(ix.query("button"), vec![0, 1]);
        assert_eq!(ix.query("anch"), vec![1]);
        assert_eq!(ix.query("onclick"), vec![0]);
        assert_eq!(ix.query("f9"), vec![2]);
    }

    #[test]
    fn every_word_must_match() {
        let ix = index();
        assert_eq!(ix.query("button anchors"), vec![1]);
        assert!(ix.query("button debugger").is_empty());
        assert!(ix.query("   ").is_empty());
    }

    #[test]
    fn writes_a_script() {
        let js = index().to_js();
        assert!(js.starts_with("window.RS_SEARCH={\"docs\":[[\"Button\",\"Button.html\""));
        assert!(js.contains("\"onclick\":[0,"));
        assert!(!js.contains("</"), "no closing tags in the script");
    }
}
