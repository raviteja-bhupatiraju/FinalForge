//! The find/replace engine behind [`super::CodeEdit::set_search`]: the
//! `regex` crate for plain, whole-word and regular-expression searches.
//! The search (its query, matches and the current one) belongs to the
//! document; the views select and reveal the matches.

use std::cell::Ref;

use regex::{Regex, RegexBuilder};

use super::buffer::*;
use super::*;

/// How [`super::CodeEdit::set_search`] matches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions {
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// Replacements take the case of what they replace (`foo` -> `bar`,
    /// `Foo` -> `Bar`, `FOO` -> `BAR`).
    pub preserve_case: bool,
}

/// The most matches a search collects.
pub(crate) const MAX_MATCHES: usize = if cfg!(test) { 1_000 } else { 100_000 };

/// A compiled search: the text sought and how it matches.
#[derive(Clone, Debug)]
pub struct SearchQuery {
    text: String,
    opts: SearchOptions,
    re: Regex,
}

impl SearchQuery {
    /// `text` sought with `opts`; the error message of a bad regular expression.
    pub fn new(text: &str, opts: SearchOptions) -> Result<SearchQuery, String> {
        Ok(SearchQuery {
            text: text.to_string(),
            opts,
            re: build_regex(text, opts)?,
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn options(&self) -> SearchOptions {
        self.opts
    }
}

/// An active search.
#[derive(Clone, Debug)]
pub(crate) struct SearchState {
    pub query: SearchQuery,
    /// Character ranges of the matches, in order.
    pub spans: Vec<(usize, usize)>,
    pub matches: Vec<super::TextRange>,
    /// More matches exist than `spans` holds (the highlighting cap, `MAX_MATCHES`).
    pub truncated: bool,
    pub current: Option<usize>,
}

/// Compiles `query` with `opts`; the error message for a bad expression.
pub(crate) fn build_regex(query: &str, opts: SearchOptions) -> Result<Regex, String> {
    let pat = if opts.regex {
        query.to_string()
    } else {
        regex::escape(query)
    };
    let pat = if opts.whole_word {
        format!(r"\b(?:{pat})\b")
    } else {
        pat
    };
    RegexBuilder::new(&pat)
        .case_insensitive(!opts.match_case)
        .multi_line(true)
        .build()
        .map_err(|e| e.to_string())
}

/// The non-empty matches of `re` in `text`, as character ranges (at most
/// `limit`).
pub(crate) fn find_all(re: &Regex, text: &str, limit: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let (mut byte, mut chars) = (0usize, 0usize);
    for m in re.find_iter(text) {
        if m.start() == m.end() {
            continue;
        }
        chars += text[byte..m.start()].chars().count();
        let start = chars;
        chars += text[m.start()..m.end()].chars().count();
        byte = m.end();
        out.push((start, chars));
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Turns `\n`, `\t` and `\\` in a regex replacement into the characters.
fn unescape(rep: &str) -> String {
    let mut out = String::with_capacity(rep.len());
    let mut it = rep.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some('$') => out.push_str("$$"),
                Some(o) => {
                    out.push('\\');
                    out.push(o);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// `rep` with every `$<digits>` written `${<digits>}`, so `$1Id` is group 1 followed
/// by `Id` (as in VS Code) and not the group named `1Id`. `$$`, `${...}` and
/// `$name` stay as they are.
fn brace_numeric_groups(rep: &str) -> String {
    let mut out = String::with_capacity(rep.len() + 4);
    let mut it = rep.chars().peekable();
    while let Some(c) = it.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        match it.peek().copied() {
            Some('$') => {
                it.next();
                out.push_str("$$");
            }
            Some('{') => {
                out.push('$');
                for d in it.by_ref() {
                    out.push(d);
                    if d == '}' {
                        break;
                    }
                }
            }
            Some(d) if d.is_ascii_digit() => {
                out.push_str("${");
                while let Some(d) = it.next_if(char::is_ascii_digit) {
                    out.push(d);
                }
                out.push('}');
            }
            _ => out.push('$'),
        }
    }
    out
}

/// `replacement` written in the case of `matched`: all capitals, all
/// small, or a capital first letter; any other mix leaves it alone.
pub(crate) fn preserve_case(matched: &str, replacement: &str) -> String {
    let letters: Vec<char> = matched.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() {
        return replacement.to_string();
    }
    if letters.iter().all(|c| c.is_uppercase()) && letters.len() > 1 {
        return replacement.to_uppercase();
    }
    if letters.iter().all(|c| c.is_lowercase()) {
        return replacement.to_lowercase();
    }
    let mut it = letters.iter();
    if it.next().is_some_and(|c| c.is_uppercase()) && it.all(|c| c.is_lowercase()) {
        let mut cs = replacement.chars();
        return cs
            .next()
            .map_or_else(String::new, |f| f.to_uppercase().chain(cs).collect());
    }
    replacement.to_string()
}

/// The replacement for the match starting at byte `start` of `text`
/// (`$1`, `${name}` expanded in regex mode).
pub(crate) fn expand(
    re: &Regex,
    opts: SearchOptions,
    text: &str,
    start: usize,
    replacement: &str,
) -> String {
    if !opts.regex {
        return replacement.to_string();
    }
    let rep = brace_numeric_groups(&unescape(replacement));
    match re.captures_at(text, start) {
        Some(caps) if caps.get(0).is_some_and(|m| m.start() == start) => {
            let mut out = String::new();
            caps.expand(&rep, &mut out);
            out
        }
        _ => rep,
    }
}

impl CodeDoc {
    /// Every match of `query` in the text, in order (empty matches left out).
    pub fn find_all(&self, query: &SearchQuery) -> Vec<TextRange> {
        let text = String::from(&self.rope);
        find_all(&query.re, &text, usize::MAX)
            .into_iter()
            .map(|(a, b)| TextRange::new(self.to_pos(a), self.to_pos(b)))
            .collect()
    }

    /// Starts (or changes) the search; the number of matches. The current
    /// match is the first at or after the focused selection.
    pub(super) fn start_search(&mut self, query: SearchQuery) -> usize {
        self.search = Some(SearchState {
            query,
            spans: Vec::new(),
            matches: Vec::new(),
            truncated: false,
            current: None,
        });
        self.refresh_search();
        let from = self.to_char(self.primary_selection().range().start);
        if let Some(s) = &mut self.search {
            s.current = s
                .spans
                .iter()
                .position(|(a, _)| *a >= from)
                .or(if s.spans.is_empty() { None } else { Some(0) });
        }
        self.search.as_ref().map_or(0, |s| s.spans.len())
    }

    /// Recomputes the matches after a change.
    pub(super) fn refresh_search(&mut self) {
        self.touch();
        self.search_stale = false;
        let Some(s) = &mut self.search else { return };
        let text = String::from(&self.rope);
        s.spans = find_all(&s.query.re, &text, MAX_MATCHES + 1);
        s.truncated = s.spans.len() > MAX_MATCHES;
        s.spans.truncate(MAX_MATCHES);
        if let Some(r) = self.search_scope {
            let (a, b) = (
                pos_to_char(&self.rope, r.start),
                pos_to_char(&self.rope, r.end),
            );
            s.spans.retain(|(x, y)| *x >= a && *y <= b);
        }
        s.matches = s
            .spans
            .iter()
            .map(|(a, b)| TextRange::new(char_to_pos(&self.rope, *a), char_to_pos(&self.rope, *b)))
            .collect();
        if let Some(c) = s.current
            && c >= s.spans.len()
        {
            s.current = if s.spans.is_empty() { None } else { Some(0) };
        }
    }

    pub(super) fn clear_search(&mut self) {
        self.touch();
        self.search = None;
        self.search_scope = None;
    }

    /// Limits the matches to `range`; whether a search is active (its
    /// matches were recomputed).
    pub(super) fn set_search_scope(&mut self, range: Option<TextRange>) -> bool {
        self.search_scope = range.map(|r| r.ordered());
        if self.search.is_none() {
            return false;
        }
        self.refresh_search();
        true
    }

    /// The matches of the current search.
    pub(super) fn search_matches(&self) -> &[TextRange] {
        self.search.as_ref().map_or(&[], |s| s.matches.as_slice())
    }

    /// A cursor selecting every match (the current one primary); `false`
    /// without matches.
    pub(super) fn select_all_matches(&mut self) -> bool {
        self.refresh_stale();
        let Some(s) = &self.search else { return false };
        if s.matches.is_empty() {
            return false;
        }
        let current = s.current.unwrap_or(0).min(s.matches.len() - 1);
        self.sels = s
            .matches
            .iter()
            .map(|m| Selection::new(m.start, m.end))
            .collect();
        self.primary = current;
        true
    }

    /// Selects the next (or previous) match around the focused selection,
    /// wrapping around; its ends, `None` when there is none.
    pub(super) fn find_next(&mut self, forward: bool) -> Option<(TextPos, TextPos)> {
        self.refresh_stale();
        let s = self.search.as_ref()?;
        if s.spans.is_empty() {
            return None;
        }
        let sr = self.primary_selection().range();
        let (a, b) = (self.to_char(sr.start), self.to_char(sr.end));
        let n = s.spans.len();
        let idx = if forward {
            s.spans.iter().position(|(x, _)| *x >= b).unwrap_or(0)
        } else {
            s.spans.iter().rposition(|(_, y)| *y <= a).unwrap_or(n - 1)
        };
        let (x, y) = s.spans[idx];
        if let Some(s) = &mut self.search {
            s.current = Some(idx);
        }
        self.touch();
        let (px, py) = (self.to_pos(x), self.to_pos(y));
        self.sels = vec![Selection::new(px, py)];
        self.primary = 0;
        Some((px, py))
    }

    /// The replacement of the match the focused selection is (`$1`,
    /// `${name}` expanded, the case kept when asked): its characters and
    /// text. `None` without a search, `Some(None)` when the selection is no
    /// match.
    pub(super) fn replacement_here(
        &self,
        replacement: &str,
    ) -> Option<Option<(usize, usize, String)>> {
        let s = self.search.as_ref()?;
        let sr = self.primary_selection().range();
        let (a, b) = (self.to_char(sr.start), self.to_char(sr.end));
        let Some(idx) = s.spans.iter().position(|sp| *sp == (a, b)) else {
            return Some(None);
        };
        let text = String::from(&self.rope);
        let byte = self.rope.char_to_byte(s.spans[idx].0);
        let rep = expand(&s.query.re, s.query.opts, &text, byte, replacement);
        let rep = if s.query.opts.preserve_case {
            preserve_case(
                &self.text_in(TextRange::new(self.to_pos(a), self.to_pos(b))),
                &rep,
            )
        } else {
            rep
        };
        Some(Some((a, b, normalize_newlines(&rep).into_owned())))
    }

    /// After a replacement ending at character `end`: the current match is
    /// the next one.
    pub(super) fn search_current_from(&mut self, end: usize) {
        self.touch();
        if let Some(s) = &mut self.search {
            s.current = s
                .spans
                .iter()
                .position(|(x, _)| *x >= end)
                .or(if s.spans.is_empty() { None } else { Some(0) });
        }
    }

    /// Whether the search has matches to replace.
    pub(super) fn has_matches(&self) -> bool {
        self.search.as_ref().is_some_and(|s| !s.spans.is_empty())
    }

    /// The edits replacing every match (all of them, not only the ones
    /// highlighted); the matches go.
    pub(super) fn replace_all_edits(&mut self, replacement: &str) -> Vec<(usize, usize, String)> {
        let Some(s) = &self.search else {
            return Vec::new();
        };
        let text = String::from(&self.rope);
        // Not `s.spans`: that list stops at the highlighting cap (EDITOR-06).
        let mut spans = find_all(&s.query.re, &text, usize::MAX);
        if let Some(r) = self.search_scope {
            let (a, b) = (
                pos_to_char(&self.rope, r.start),
                pos_to_char(&self.rope, r.end),
            );
            spans.retain(|(x, y)| *x >= a && *y <= b);
        }
        let edits: Vec<(usize, usize, String)> = spans
            .iter()
            .map(|(a, b)| {
                let byte = self.rope.char_to_byte(*a);
                let mut rep = expand(&s.query.re, s.query.opts, &text, byte, replacement);
                if s.query.opts.preserve_case {
                    rep = preserve_case(&text[byte..self.rope.char_to_byte(*b)], &rep);
                }
                (*a, *b, normalize_newlines(&rep).into_owned())
            })
            .collect();
        // Every match goes: none to shift through each replacement.
        if let Some(s) = &mut self.search {
            s.spans.clear();
            s.matches.clear();
        }
        self.touch();
        edits
    }
}

impl CodeEdit {
    /// Starts (or changes) a search, highlighting every match.  Returns the
    /// number of matches, or the error of a bad regular expression.
    pub fn set_search(&mut self, query: &str, opts: SearchOptions) -> Result<usize, String> {
        if query.is_empty() {
            self.clear_search();
            return Ok(0);
        }
        let q = SearchQuery::new(query, opts)?;
        let n = self.dm().start_search(q);
        self.ctl.invalidate();
        Ok(n)
    }

    /// Whether the active search has more matches than it lists (the list is
    /// capped at 100,000: a find bar can show "100000+").
    pub fn search_truncated(&self) -> bool {
        self.d().search.as_ref().is_some_and(|s| s.truncated)
    }

    /// The text being searched for.
    pub fn search_query(&self) -> Option<String> {
        self.d().search.as_ref().map(|s| s.query.text.clone())
    }

    pub fn clear_search(&mut self) {
        self.dm().clear_search();
        self.ctl.invalidate();
    }

    /// Limits the matches to `range` (find in selection); `None` lifts it.
    /// Set it before [`set_search`](Self::set_search).
    pub fn set_search_scope(&mut self, range: Option<TextRange>) {
        if self.dm().set_search_scope(range) {
            self.ctl.invalidate();
        }
    }

    /// The range find in selection is limited to.
    pub fn search_scope(&self) -> Option<TextRange> {
        self.d().search_scope
    }

    /// A cursor selecting every match of the search (Alt+Enter in the find
    /// widget).  `false` without matches.
    pub fn select_all_matches(&mut self) -> bool {
        if !self.dm().select_all_matches() {
            return false;
        }
        self.cursor_moved();
        self.reveal_caret();
        true
    }

    /// The matches of the current search.
    pub fn search_matches(&self) -> Ref<'_, [TextRange]> {
        Ref::map(self.d(), |d| d.search_matches())
    }

    /// The match selected by the last `find_next` (or the first one after
    /// the caret when the search started).
    pub fn current_match_index(&self) -> Option<usize> {
        self.d().search.as_ref()?.current
    }

    /// Selects the next (or previous) match, wrapping around.  `false`
    /// when there is none.
    pub fn find_next(&mut self, forward: bool) -> bool {
        let Some((px, py)) = self.dm().find_next(forward) else {
            return false;
        };
        self.cursor_moved();
        self.reveal(px, false);
        self.reveal(py, false);
        true
    }

    /// Replaces the current match when it is selected (`$1`, `${name}`
    /// expanded in regex mode; `$1Id` is group 1 and `Id`; `\$` or `$$` is a
    /// literal dollar) and selects the next one.  `false` when the selection
    /// is not a match.
    pub fn replace_current(&mut self, app: &mut App, replacement: &str) -> bool {
        if self.read_only {
            return false;
        }
        let here = {
            let mut d = self.dm();
            d.refresh_stale();
            d.replacement_here(replacement)
        };
        let Some(here) = here else { return false };
        let Some((a, b, rep)) = here else {
            self.find_next(true);
            return false;
        };
        let n = rep.chars().count();
        {
            let mut d = self.dm();
            let sel = Selection::new(d.to_pos(a), d.to_pos(b));
            d.sels = vec![sel];
            d.primary = 0;
            d.history.open = false;
        }
        self.begin(EditKind::Other);
        self.raw_edit(&[(a, b, rep)]);
        {
            let mut d = self.dm();
            let end = d.to_pos(a + n);
            d.sels = vec![Selection::at(end)];
        }
        self.commit(app);
        {
            let mut d = self.dm();
            d.refresh_stale();
            d.search_current_from(a + n);
        }
        self.find_next(true);
        true
    }

    /// Replaces every match as one undo step; the number replaced.
    pub fn replace_all(&mut self, app: &mut App, replacement: &str) -> usize {
        let ro = self.read_only;
        let edits = {
            let mut d = self.dm();
            d.refresh_stale();
            if !d.has_matches() || ro {
                return 0;
            }
            let edits = d.replace_all_edits(replacement);
            d.history.open = false;
            edits
        };
        let n = edits.len();
        self.edit_mapped(app, EditKind::Other, edits, false);
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_whole_word_and_regex() {
        let o = SearchOptions::default();
        let re = build_regex("a.b", o).unwrap();
        assert_eq!(
            find_all(&re, "a.b axb A.B", MAX_MATCHES),
            vec![(0, 3), (8, 11)]
        );
        let re = build_regex(
            "a.b",
            SearchOptions {
                regex: true,
                match_case: true,
                ..o
            },
        )
        .unwrap();
        assert_eq!(find_all(&re, "a.b axb A.B", MAX_MATCHES).len(), 2);
        let re = build_regex(
            "foo",
            SearchOptions {
                whole_word: true,
                ..o
            },
        )
        .unwrap();
        assert_eq!(
            find_all(&re, "foo foobar _foo foo", MAX_MATCHES),
            vec![(0, 3), (16, 19)]
        );
        assert!(build_regex("(", SearchOptions { regex: true, ..o }).is_err());
        let re = build_regex(r"(\w+)=(\d)", SearchOptions { regex: true, ..o }).unwrap();
        assert_eq!(
            expand(&re, SearchOptions { regex: true, ..o }, "x a=1", 2, "$2:$1"),
            "1:a"
        );
        // EDITOR-07: `$1abc` is group 1 and `abc`.
        let ro = SearchOptions { regex: true, ..o };
        let re = build_regex(r"(\w+)_id", ro).unwrap();
        assert_eq!(expand(&re, ro, "x user_id", 2, "$1Id"), "userId");
        assert_eq!(expand(&re, ro, "x user_id", 2, "$1_x"), "user_x");
        assert_eq!(expand(&re, ro, "x user_id", 2, "\\$1"), "$1");
        assert_eq!(expand(&re, ro, "x user_id", 2, "$$"), "$");
        assert_eq!(expand(&re, ro, "x user_id", 2, "${1}a"), "usera");
        assert_eq!(preserve_case("foo", "Bar"), "bar");
        assert_eq!(preserve_case("FOO", "bar"), "BAR");
        assert_eq!(preserve_case("Foo", "bAR"), "BAR");
        assert_eq!(preserve_case("fOo", "bar"), "bar");
        assert_eq!(preserve_case("1", "bar"), "bar");
        assert_eq!(preserve_case("A", "bar"), "Bar");
        // Character offsets past multi-byte text.
        let re = build_regex("b", o).unwrap();
        assert_eq!(find_all(&re, "ää b", MAX_MATCHES), vec![(3, 4)]);
    }
}
