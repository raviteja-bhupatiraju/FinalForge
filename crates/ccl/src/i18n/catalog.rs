//! Message catalogs: where `tr!` and the form strings find translations.
//!
//! CCL reads the two text formats itself, without plural rules beyond
//! "one and other": gettext `.po` ([`PoCatalog`]: `msgctxt`, `msgid`,
//! `msgid_plural`, `msgstr[n]`) and simple Fluent `.ftl` ([`FtlCatalog`]:
//! `key = text` with `{ $name }` placeables).  Fluent plural rules and
//! selectors come from feature `i18n-fluent`
//! ([`super::fluent::FluentCatalog`]), compiled `.mo` files with their
//! plural rule from `i18n-gettext` ([`super::gettext::MoCatalog`]); any
//! other source implements [`Catalog`].
//!
//! Message ids are the English text (gettext style).  Fluent ids are made
//! from it by [`ftl_key`] (`Save changes?` -> `save-changes`), which the
//! extractor writes too.  Form strings are looked up with a context first,
//! `Form1.Button1.Caption`, then by their text.

use std::collections::HashMap;

/// A source of translations for one culture.
pub trait Catalog {
    /// The translation of `id` (in `context`, when given).
    fn get(&self, context: Option<&str>, id: &str) -> Option<String>;
    /// The translation of `id` with `{name}` arguments filled in (the
    /// default: [`get`](Self::get), then [`fill`]).
    fn format(&self, id: &str, args: &[(&str, String)]) -> Option<String> {
        self.get(None, id).map(|s| fill(&s, args))
    }
    /// The singular or plural of `id` for `n` (the default: "one" when
    /// `n == 1`, else the plural, as English and German count).
    fn plural(&self, id: &str, plural: &str, n: i64) -> Option<String> {
        let _ = plural;
        self.get(None, id)
            .map(|s| fill(&s, &[("n", n.to_string())]))
    }
}

/// Fills `{name}` and `{ $name }` placeables of `text`.
pub fn fill(text: &str, args: &[(&str, String)]) -> String {
    if args.is_empty() || !text.contains('{') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let name = rest[open + 1..open + close]
            .trim()
            .trim_start_matches('$')
            .trim();
        match args.iter().find(|(k, _)| *k == name) {
            Some((_, v)) => out.push_str(v),
            None => out.push_str(&rest[open..=open + close]),
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out
}

/// The Fluent message id of an English text: lower case words joined by
/// `-` (`&Save changes?` -> `save-changes`), at most eight words.
pub fn ftl_key(text: &str) -> String {
    let words: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(8)
        .map(|w| w.to_lowercase())
        .collect();
    let key = words.join("-");
    if key.is_empty() || !key.starts_with(|c: char| c.is_ascii_alphabetic()) {
        format!("msg-{key}")
    } else {
        key
    }
}

/// A gettext `.po` catalog read by CCL (no plural rule expressions:
/// `msgstr[0]` for one, `msgstr[1]` for others).
#[derive(Clone, Debug, Default)]
pub struct PoCatalog {
    /// `(context, id)` -> translations (one, or the plural forms).
    entries: HashMap<(String, String), Vec<String>>,
}

/// A `.po` string literal's text (escapes `\n`, `\t`, `\"`, `\\`).
fn po_unquote(s: &str) -> String {
    let s = s.trim();
    let s = s
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(s);
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

/// `s` as a `.po` string literal.
pub fn po_quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl PoCatalog {
    pub fn new() -> PoCatalog {
        PoCatalog::default()
    }

    /// Reads `.po` text.  Untranslated and fuzzy entries are skipped.
    pub fn parse(text: &str) -> PoCatalog {
        #[derive(Default)]
        struct Entry {
            ctx: Option<String>,
            id: Option<String>,
            strs: Vec<(usize, String)>,
            fuzzy: bool,
        }
        let mut cat = PoCatalog::default();
        let mut cur = Entry::default();
        // Which string the continuation lines extend.
        enum Field {
            None,
            Ctx,
            Id,
            Plural,
            Str(usize),
        }
        let mut field = Field::None;
        let flush = |e: &mut Entry, cat: &mut PoCatalog| {
            if let Some(id) = e.id.take()
                && !id.is_empty()
                && !e.fuzzy
            {
                // By index: a missing `msgstr[0]` stays empty rather than
                // the next form moving into its place.  No language has
                // more than six forms; a larger index is damage.
                const MAX_FORMS: usize = 16;
                let mut strs: Vec<String> = Vec::new();
                for (i, s) in std::mem::take(&mut e.strs) {
                    if i < MAX_FORMS {
                        if strs.len() <= i {
                            strs.resize(i + 1, String::new());
                        }
                        strs[i] = s;
                    }
                }
                if strs.iter().any(|s| !s.is_empty()) {
                    cat.entries
                        .insert((e.ctx.take().unwrap_or_default(), id), strs);
                }
            }
            *e = Entry::default();
        };
        for line in text.lines() {
            let l = line.trim();
            if l.is_empty() {
                continue;
            }
            if let Some(flags) = l.strip_prefix("#,") {
                if cur.id.is_some() {
                    flush(&mut cur, &mut cat);
                }
                cur.fuzzy = flags.contains("fuzzy");
                continue;
            }
            if l.starts_with('#') {
                continue;
            }
            if let Some(rest) = l.strip_prefix("msgctxt") {
                if cur.id.is_some() {
                    flush(&mut cur, &mut cat);
                }
                cur.ctx = Some(po_unquote(rest));
                field = Field::Ctx;
            } else if let Some(rest) = l.strip_prefix("msgid_plural") {
                let _ = po_unquote(rest);
                field = Field::Plural;
            } else if let Some(rest) = l.strip_prefix("msgid") {
                if cur.id.is_some() {
                    flush(&mut cur, &mut cat);
                }
                cur.id = Some(po_unquote(rest));
                field = Field::Id;
            } else if let Some(rest) = l.strip_prefix("msgstr[") {
                let (n, s) = rest.split_once(']').unwrap_or(("0", rest));
                let n = n.trim().parse().unwrap_or(0);
                cur.strs.push((n, po_unquote(s)));
                field = Field::Str(n);
            } else if let Some(rest) = l.strip_prefix("msgstr") {
                cur.strs.push((0, po_unquote(rest)));
                field = Field::Str(0);
            } else if l.starts_with('"') {
                let more = po_unquote(l);
                match field {
                    Field::Ctx => cur.ctx.get_or_insert_with(String::new).push_str(&more),
                    Field::Id => cur.id.get_or_insert_with(String::new).push_str(&more),
                    Field::Str(n) => {
                        if let Some(s) = cur.strs.iter_mut().rev().find(|(i, _)| *i == n) {
                            s.1.push_str(&more);
                        }
                    }
                    Field::Plural | Field::None => {}
                }
            }
        }
        flush(&mut cur, &mut cat);
        cat
    }

    /// Adds or replaces a translation.
    pub fn insert(&mut self, context: Option<&str>, id: &str, translation: &str) {
        self.entries.insert(
            (context.unwrap_or_default().to_string(), id.to_string()),
            vec![translation.to_string()],
        );
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Catalog for PoCatalog {
    fn get(&self, context: Option<&str>, id: &str) -> Option<String> {
        self.entries
            .get(&(context.unwrap_or_default().to_string(), id.to_string()))
            .and_then(|v| v.first())
            .filter(|s| !s.is_empty())
            .cloned()
    }
    fn plural(&self, id: &str, _plural: &str, n: i64) -> Option<String> {
        let forms = self.entries.get(&(String::new(), id.to_string()))?;
        let i = usize::from(n != 1).min(forms.len().saturating_sub(1));
        forms
            .get(i)
            .filter(|s| !s.is_empty())
            .map(|s| fill(s, &[("n", n.to_string())]))
    }
}

/// A Fluent `.ftl` file read by CCL: `key = text` messages (continuation
/// lines indented, `{ $name }` placeables, `# comments`); attributes,
/// terms and selectors need feature `i18n-fluent`.
#[derive(Clone, Debug, Default)]
pub struct FtlCatalog {
    messages: HashMap<String, String>,
}

impl FtlCatalog {
    pub fn parse(text: &str) -> FtlCatalog {
        let mut messages = HashMap::new();
        let mut cur: Option<(String, String)> = None;
        for line in text.lines() {
            if line.trim_start().starts_with('#') || line.trim().is_empty() {
                continue;
            }
            if line.starts_with([' ', '\t']) {
                if let Some((_, v)) = cur.as_mut() {
                    if !v.is_empty() {
                        v.push('\n');
                    }
                    v.push_str(line.trim());
                }
                continue;
            }
            if let Some((k, v)) = cur.take() {
                messages.insert(k, v);
            }
            if let Some((k, v)) = line.split_once('=') {
                cur = Some((k.trim().to_string(), v.trim().to_string()));
            }
        }
        if let Some((k, v)) = cur {
            messages.insert(k, v);
        }
        FtlCatalog { messages }
    }

    pub fn len(&self) -> usize {
        self.messages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }
}

impl Catalog for FtlCatalog {
    fn get(&self, context: Option<&str>, id: &str) -> Option<String> {
        if let Some(c) = context
            && let Some(m) = self.messages.get(&ftl_key(c))
        {
            return Some(m.clone());
        }
        self.messages
            .get(id)
            .or_else(|| self.messages.get(&ftl_key(id)))
            .cloned()
    }
    fn plural(&self, id: &str, _plural: &str, n: i64) -> Option<String> {
        self.get(None, id)
            .map(|s| fill(&s, &[("n", n.to_string()), ("count", n.to_string())]))
    }
}
