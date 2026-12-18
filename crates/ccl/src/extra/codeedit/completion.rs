//! Completion data: [`CompletionEntry`], client-side fuzzy filtering and
//! ranking with `nucleo-matcher`, and LSP snippet parsing.

use nucleo_matcher::{Config, Matcher, Utf32Str};

use super::buffer::{TextPos, TextRange};

crate::ccl_enum! {
    /// What a completion entry is (LSP `CompletionItemKind`).
    #[derive(Default)]
    pub enum CompletionEntryKind {
        #[default]
        Text => "ckText",
        Method => "ckMethod",
        Function => "ckFunction",
        Constructor => "ckConstructor",
        Field => "ckField",
        Variable => "ckVariable",
        Class => "ckClass",
        Interface => "ckInterface",
        Module => "ckModule",
        Property => "ckProperty",
        Unit => "ckUnit",
        Value => "ckValue",
        Enum => "ckEnum",
        Keyword => "ckKeyword",
        Snippet => "ckSnippet",
        Color => "ckColor",
        File => "ckFile",
        Reference => "ckReference",
        Folder => "ckFolder",
        EnumMember => "ckEnumMember",
        Constant => "ckConstant",
        Struct => "ckStruct",
        Event => "ckEvent",
        Operator => "ckOperator",
        TypeParameter => "ckTypeParameter",
        Table => "ckTable",
        View => "ckView",
        Key => "ckKey",
    }
}

impl CompletionEntryKind {
    /// The kind for an LSP `CompletionItemKind` number (1 = Text ... 25 =
    /// TypeParameter); unknown numbers are `Text`.
    pub fn from_lsp(n: u32) -> Self {
        use CompletionEntryKind::*;
        const KINDS: [CompletionEntryKind; 25] = [
            Text,
            Method,
            Function,
            Constructor,
            Field,
            Variable,
            Class,
            Interface,
            Module,
            Property,
            Unit,
            Value,
            Enum,
            Keyword,
            Snippet,
            Color,
            File,
            Reference,
            Folder,
            EnumMember,
            Constant,
            Struct,
            Event,
            Operator,
            TypeParameter,
        ];
        KINDS
            .get((n as usize).wrapping_sub(1))
            .copied()
            .unwrap_or(Text)
    }

    /// The glyph drawn as the kind's icon.
    pub fn icon(self) -> char {
        use CompletionEntryKind::*;
        match self {
            Method => 'm',
            Function => 'f',
            Constructor => 'c',
            Field | Property => 'p',
            Variable | Value | Reference => 'v',
            Class | Struct => 'S',
            Interface => 'I',
            Module | Folder | File => 'M',
            Enum => 'E',
            EnumMember => 'e',
            Keyword => 'k',
            Snippet => 's',
            Constant => 'C',
            TypeParameter => 'T',
            Operator => 'o',
            Event => '!',
            Unit => 'u',
            Color => '#',
            Text => 't',
            Table => 'T',
            View => 'V',
            Key => 'K',
        }
    }

    /// The bundled Lucide icon drawn for the kind (`ccl::icons`).
    #[cfg(feature = "icons")]
    pub fn icon_data(self) -> &'static crate::icons::IconData {
        use crate::icons::lucide as l;
        use CompletionEntryKind::*;
        match self {
            Method => &l::BOX,
            Function => &l::SQUARE_FUNCTION,
            Constructor => &l::HAMMER,
            Field => &l::COLUMNS_3,
            Property => &l::WRENCH,
            Variable => &l::VARIABLE,
            Value => &l::HASH,
            Reference => &l::LINK,
            Class => &l::COMPONENT,
            Struct => &l::BLOCKS,
            Interface => &l::CIRCLE_DOT,
            Module => &l::PACKAGE,
            Folder => &l::FOLDER,
            File => &l::FILE,
            Enum => &l::LIST,
            EnumMember => &l::LIST_ORDERED,
            Keyword => &l::CODE,
            Snippet => &l::SQUARE_CODE,
            Constant => &l::BINARY,
            TypeParameter => &l::TYPE,
            Operator => &l::EQUAL,
            Event => &l::ZAP,
            Unit => &l::BOXES,
            Color => &l::PALETTE,
            Text => &l::TYPE,
            Table => &l::TABLE_2,
            View => &l::EYE,
            Key => &l::KEY_ROUND,
        }
    }
}

/// One completion proposal.  `insert_text` replaces `replace_range` (or
/// the text from the anchor to the caret); `additional_edits` (an `use`
/// import, say) are applied in the same undo step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompletionEntry {
    pub label: String,
    pub kind: CompletionEntryKind,
    pub detail: Option<String>,
    /// Shown right after the label, dimmed (`(…)`, `as Trait`).
    pub label_detail: Option<String>,
    /// Markdown.
    pub documentation: Option<String>,
    pub insert_text: String,
    /// `insert_text` is an LSP snippet (`$1`, `${1:x}`, `$0`).
    pub is_snippet: bool,
    pub replace_range: Option<TextRange>,
    pub additional_edits: Vec<(TextRange, String)>,
    /// Matched against the typed text instead of the label.
    pub filter_text: Option<String>,
    /// Breaks ranking ties (and orders an unfiltered list).
    pub sort_text: Option<String>,
    pub preselect: bool,
    pub deprecated: bool,
    /// The IDE's handle for the entry (passed back in the events).
    pub tag: usize,
}

impl CompletionEntry {
    /// A plain entry inserting its label.
    pub fn new(label: impl Into<String>, kind: CompletionEntryKind) -> Self {
        let label = label.into();
        CompletionEntry {
            insert_text: label.clone(),
            label,
            kind,
            ..Default::default()
        }
    }
}

/// The completion list being shown.
#[derive(Debug)]
pub(crate) struct CompletionState {
    /// The start of the word being completed.
    pub anchor: TextPos,
    pub entries: Vec<CompletionEntry>,
    /// Entries passing the filter, best first, with the matched label
    /// characters.
    pub filtered: Vec<(usize, Vec<u32>)>,
    pub selected: usize,
    /// The first row shown.
    pub top: usize,
    /// The tag last announced through `on_completion_selected`.
    pub announced: Option<usize>,
    /// Layout results reused between paints and mouse moves (EDITOR-08).
    pub cache: CompletionCache,
}

/// What `completion_box` and `completion_doc` compute from the entries.
#[derive(Clone, Debug, Default)]
pub(crate) struct CompletionCache {
    /// (label columns, detail columns) of the filtered list; reset when it changes.
    pub widths: std::cell::Cell<Option<(usize, usize)>>,
    /// (entry index, hash of its detail, documentation and the fence tag, laid-out lines).
    pub doc: std::cell::RefCell<Option<(usize, u64, Vec<super::markdown::MdLine>)>>,
}

/// The rows a completion list shows at most.
pub(crate) const COMPLETION_ROWS: usize = 12;

fn new_matcher() -> Matcher {
    let mut cfg = Config::DEFAULT;
    cfg.prefer_prefix = true;
    cfg.ignore_case = true;
    Matcher::new(cfg)
}

/// Filters and ranks `entries` against the typed `prefix`.
/// With `keep_order` the entries that pass the filter stay in the order of their sort text (the
/// caller grouped them), not the order of how well they match.
pub(crate) fn filter_entries(
    entries: &[CompletionEntry],
    prefix: &str,
    matcher: &mut Option<Matcher>,
    keep_order: bool,
) -> Vec<(usize, Vec<u32>)> {
    // Borrowed: the sorts below compare keys O(n log n) times per keystroke.
    fn key(e: &CompletionEntry) -> &str {
        e.sort_text.as_deref().unwrap_or(&e.label)
    }
    if prefix.is_empty() {
        let mut v: Vec<usize> = (0..entries.len()).collect();
        v.sort_by(|a, b| {
            key(&entries[*a])
                .cmp(key(&entries[*b]))
                .then(entries[*a].label.cmp(&entries[*b].label))
        });
        return v.into_iter().map(|i| (i, Vec::new())).collect();
    }
    let m = matcher.get_or_insert_with(new_matcher);
    let needle: String = prefix.to_lowercase();
    let mut nbuf = Vec::new();
    let mut hbuf = Vec::new();
    let mut scored: Vec<(u16, usize, Vec<u32>)> = Vec::new();
    let first_needle: Vec<char> = needle
        .chars()
        .take(1)
        .flat_map(char::to_lowercase)
        .collect();
    for (i, e) in entries.iter().enumerate() {
        let hay = e.filter_text.as_deref().unwrap_or(&e.label);
        let mut idx = Vec::new();
        let score = m.fuzzy_indices(
            Utf32Str::new(hay, &mut hbuf),
            Utf32Str::new(&needle, &mut nbuf),
            &mut idx,
        );
        let Some(mut score) = score else { continue };
        // The first typed character should match the first character of
        // the word (VS Code's rule): otherwise rank far down.
        let first_ok = hay
            .chars()
            .next()
            .is_some_and(|c| c.to_lowercase().eq(first_needle.iter().copied()));
        if !first_ok {
            score /= 4;
        }
        if e.filter_text.is_some() && e.filter_text.as_deref() != Some(e.label.as_str()) {
            idx.clear();
            let _ = m.fuzzy_indices(
                Utf32Str::new(&e.label, &mut hbuf),
                Utf32Str::new(&needle, &mut nbuf),
                &mut idx,
            );
        }
        idx.sort_unstable();
        idx.dedup();
        scored.push((score, i, idx));
    }
    if keep_order {
        scored.sort_by(|a, b| {
            key(&entries[a.1])
                .cmp(key(&entries[b.1]))
                .then_with(|| entries[a.1].label.cmp(&entries[b.1].label))
        });
    } else {
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| key(&entries[a.1]).cmp(key(&entries[b.1])))
                .then_with(|| entries[a.1].label.cmp(&entries[b.1].label))
        });
    }
    scored.into_iter().map(|(_, i, idx)| (i, idx)).collect()
}

/// A parsed snippet: the text to insert and its tab stops (character
/// ranges in `text`), ordered `$1, $2, ..., $0`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snippet {
    pub text: String,
    pub stops: Vec<(u32, Vec<(usize, usize)>)>,
}

struct SnippetParser {
    chars: Vec<char>,
    i: usize,
    out: String,
    len: usize,
    stops: Vec<(u32, Vec<(usize, usize)>)>,
    depth: usize,
}

/// Deepest nesting of `${n:...}` placeholders honored (EDITOR-27).
const MAX_SNIPPET_DEPTH: usize = 32;

impl SnippetParser {
    fn push(&mut self, c: char) {
        self.out.push(c);
        self.len += 1;
    }
    fn number(&mut self) -> Option<u32> {
        let s = self.i;
        while self.i < self.chars.len() && self.chars[self.i].is_ascii_digit() {
            self.i += 1;
        }
        (self.i > s).then(|| {
            self.chars[s..self.i]
                .iter()
                .collect::<String>()
                .parse()
                .unwrap_or(0)
        })
    }
    fn record(&mut self, n: u32, a: usize, b: usize) {
        match self.stops.iter_mut().find(|(k, _)| *k == n) {
            Some((_, v)) => v.push((a, b)),
            None => self.stops.push((n, vec![(a, b)])),
        }
    }
    /// A nested placeholder body; beyond the depth limit the rest is read
    /// as ordinary text up to the closing brace (EDITOR-27).
    fn parse_nested(&mut self) {
        if self.depth >= MAX_SNIPPET_DEPTH {
            while self.i < self.chars.len() && self.chars[self.i] != '}' {
                let c = self.chars[self.i];
                self.push(c);
                self.i += 1;
            }
            return;
        }
        self.depth += 1;
        self.parse(Some('}'));
        self.depth -= 1;
    }
    /// Parses until an unescaped `stop` (not consumed) or the end.
    fn parse(&mut self, stop: Option<char>) {
        while self.i < self.chars.len() {
            let c = self.chars[self.i];
            if c == '\\'
                && self.i + 1 < self.chars.len()
                && matches!(self.chars[self.i + 1], '$' | '}' | '\\' | ',' | '|')
            {
                let n = self.chars[self.i + 1];
                self.push(n);
                self.i += 2;
                continue;
            }
            if Some(c) == stop {
                return;
            }
            if c == '$' {
                let next = self.chars.get(self.i + 1).copied();
                if next.is_some_and(|d| d.is_ascii_digit()) {
                    self.i += 1;
                    let n = self.number().unwrap_or(0);
                    let p = self.len;
                    self.record(n, p, p);
                    continue;
                }
                if next == Some('{') {
                    self.i += 2;
                    if let Some(n) = self.number() {
                        match self.chars.get(self.i) {
                            Some(':') => {
                                self.i += 1;
                                let a = self.len;
                                self.parse_nested();
                                self.i += 1;
                                let b = self.len;
                                self.record(n, a, b);
                            }
                            Some('|') => {
                                self.i += 1;
                                let mut choice = String::new();
                                let mut first: Option<String> = None;
                                while self.i < self.chars.len() {
                                    let ch = self.chars[self.i];
                                    if ch == '\\' && self.i + 1 < self.chars.len() {
                                        choice.push(self.chars[self.i + 1]);
                                        self.i += 2;
                                        continue;
                                    }
                                    if ch == ',' || ch == '|' {
                                        if first.is_none() {
                                            first = Some(std::mem::take(&mut choice));
                                        }
                                        choice.clear();
                                        self.i += 1;
                                        if ch == '|' {
                                            break;
                                        }
                                        continue;
                                    }
                                    choice.push(ch);
                                    self.i += 1;
                                }
                                if self.chars.get(self.i) == Some(&'}') {
                                    self.i += 1;
                                }
                                let a = self.len;
                                for ch in first.unwrap_or_default().chars() {
                                    self.push(ch);
                                }
                                let b = self.len;
                                self.record(n, a, b);
                            }
                            _ => {
                                // `${1}`
                                if self.chars.get(self.i) == Some(&'}') {
                                    self.i += 1;
                                }
                                let p = self.len;
                                self.record(n, p, p);
                            }
                        }
                        continue;
                    }
                    // `${VAR}` / `${VAR:default}`: the default.
                    while self.i < self.chars.len()
                        && (self.chars[self.i].is_alphanumeric() || self.chars[self.i] == '_')
                    {
                        self.i += 1;
                    }
                    if self.chars.get(self.i) == Some(&':') {
                        self.i += 1;
                        self.parse_nested();
                    }
                    if self.chars.get(self.i) == Some(&'}') {
                        self.i += 1;
                    }
                    continue;
                }
                if next.is_some_and(|d| d.is_alphabetic() || d == '_') {
                    // `$VAR`: empty.
                    self.i += 1;
                    while self.i < self.chars.len()
                        && (self.chars[self.i].is_alphanumeric() || self.chars[self.i] == '_')
                    {
                        self.i += 1;
                    }
                    continue;
                }
            }
            self.push(c);
            self.i += 1;
        }
    }
}

/// Parses an LSP snippet (`$1`, `${1:placeholder}`, `${1|a,b|}`, `$0`,
/// `\$`, variables).
pub fn parse_snippet(src: &str) -> Snippet {
    let mut p = SnippetParser {
        chars: src.chars().collect(),
        i: 0,
        out: String::new(),
        len: 0,
        stops: Vec::new(),
        depth: 0,
    };
    p.parse(None);
    let mut stops = p.stops;
    stops.sort_by_key(|(n, _)| if *n == 0 { u32::MAX } else { *n });
    Snippet { text: p.out, stops }
}

/// An active snippet: the tab stops as character ranges in the document.
#[derive(Clone, Debug)]
pub(crate) struct SnippetSession {
    pub stops: Vec<Vec<(usize, usize)>>,
    pub current: usize,
}

impl SnippetSession {
    /// Moves the ranges through the replacement of `s..e` by `n`
    /// characters.  An insertion at an edge of the active stop grows it.
    pub fn map(&mut self, s: usize, e: usize, n: usize) {
        let delta = n as isize - (e - s) as isize;
        let mv = |p: usize| -> usize {
            if p >= e {
                (p as isize + delta) as usize
            } else if p > s {
                s + n
            } else {
                p
            }
        };
        let current = self.current;
        for (si, ranges) in self.stops.iter_mut().enumerate() {
            for r in ranges.iter_mut() {
                let (a, b) = *r;
                if si == current && s >= a && e <= b {
                    // Typing inside (or at the edges of) the active stop.
                    *r = (a, (b as isize + delta) as usize);
                } else if e <= a && !(s == e && s == a && si == current) {
                    *r = ((a as isize + delta) as usize, (b as isize + delta) as usize);
                } else if s >= b {
                    // After it: unchanged.
                } else {
                    *r = (mv(a), mv(b).max(mv(a)));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_parse() {
        let s = parse_snippet("foo(${1:a}, ${2:b})$0");
        assert_eq!(s.text, "foo(a, b)");
        assert_eq!(
            s.stops,
            vec![(1, vec![(4, 5)]), (2, vec![(7, 8)]), (0, vec![(9, 9)])]
        );
        let s = parse_snippet("${1|one,two|} \\$x $TM_SELECTED_TEXT${2}");
        assert_eq!(s.text, "one $x ");
        assert_eq!(s.stops[0], (1, vec![(0, 3)]));
        assert_eq!(s.stops[1], (2, vec![(7, 7)]));
        let s = parse_snippet("${1:outer ${2:inner}}");
        assert_eq!(s.text, "outer inner");
        assert_eq!(s.stops, vec![(1, vec![(0, 11)]), (2, vec![(6, 11)])]);
        let s = parse_snippet("$1 + $1");
        assert_eq!(s.stops, vec![(1, vec![(0, 0), (3, 3)])]);
    }

    #[test]
    fn filtering_ranks_prefixes_first() {
        let e = |l: &str, sort: &str| CompletionEntry {
            sort_text: Some(sort.into()),
            ..CompletionEntry::new(l, CompletionEntryKind::Function)
        };
        let entries = vec![
            e("set_text", "1"),
            e("text", "2"),
            e("to_string", "0"),
            e("xyz", "0"),
        ];
        let mut m = None;
        let f = filter_entries(&entries, "te", &mut m, false);
        let labels: Vec<&str> = f.iter().map(|(i, _)| entries[*i].label.as_str()).collect();
        assert_eq!(labels[0], "text");
        assert!(!labels.contains(&"xyz"));
        assert_eq!(f[0].1, vec![0, 1]);
        let all = filter_entries(&entries, "", &mut m, false);
        assert_eq!(
            entries[all[0].0].label, "to_string",
            "unfiltered: by sort text"
        );
    }
}
