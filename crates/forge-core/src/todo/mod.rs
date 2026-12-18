//! TODO comments: finding the tagged comments (`TODO`, `FIXME`, `HACK`...) of a
//! project, keeping the list up to date as files change, and shaping it for the
//! TODO window (filter, group, sort), its export and the MCP tool.
//!
//! The logic is here and has no UI: `parse` finds the tags in one text (comments
//! only, by the language's grammar with a lexer as the fallback), `scan` walks
//! the project's files on the worker threads, `cache` keeps what was found in a
//! small index keyed by file size and modification time (the second open of a
//! project is instant), and `model` filters, groups and sorts the rows.  The
//! window is `designer/ide/features/todo.rs`.

pub mod cache;
pub mod model;
pub mod parse;
pub mod scan;

use std::path::PathBuf;

/// A tag the scanner looks for: its word, its color and its icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagDef {
    /// `TODO`.
    pub name: String,
    /// A severity token (`accent`, `error`, `warning`, `info`, `success`, `hint`) or `#RRGGBB`.
    pub color: String,
    /// A bundled (Lucide) icon name.
    pub icon: String,
}

impl TagDef {
    pub fn new(name: &str, color: &str, icon: &str) -> TagDef {
        TagDef {
            name: name.to_string(),
            color: color.to_string(),
            icon: icon.to_string(),
        }
    }
}

/// The tags a project starts with, most urgent first (the order is the tag priority when sorting).
pub fn default_tags() -> Vec<TagDef> {
    vec![
        TagDef::new("FIXME", "error", "wrench"),
        TagDef::new("BUG", "error", "bug"),
        TagDef::new("TODO", "accent", "list-todo"),
        TagDef::new("HACK", "warning", "triangle-alert"),
        TagDef::new("XXX", "hint", "octagon-alert"),
        TagDef::new("OPTIMIZE", "hint", "gauge"),
        TagDef::new("REVIEW", "info", "eye"),
        TagDef::new("NOTE", "info", "info"),
    ]
}

/// What to look for and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub tags: Vec<TagDef>,
    /// `todo` does not match `TODO` (the default: prose says "todo" all the time).
    pub case_sensitive: bool,
    /// Empty: find the tag words.  Else this regular expression finds the comments' tags (see
    /// [`parse::Matcher`]).
    pub regex: String,
    /// Markdown `- [ ]` task items are TODOs.
    pub markdown_tasks: bool,
    /// Files bigger than this are not scanned.
    pub max_file_bytes: u64,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            tags: default_tags(),
            case_sensitive: true,
            regex: String::new(),
            markdown_tasks: false,
            max_file_bytes: 2 * 1024 * 1024,
        }
    }
}

impl Config {
    /// The index of tag `name` (any case) in [`tags`](Self::tags).
    pub fn tag_index(&self, name: &str) -> Option<usize> {
        self.tags
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case(name))
    }

    /// The tags as the settings file keeps them: `NAME,color,icon;NAME,color,icon`.
    pub fn tags_setting(&self) -> String {
        self.tags
            .iter()
            .map(|t| format!("{},{},{}", t.name, t.color, t.icon))
            .collect::<Vec<_>>()
            .join(";")
    }

    /// Tags from [`tags_setting`](Self::tags_setting) or from lines typed in the options page
    /// (`TODO accent list-todo`, commas or spaces between the parts; the color and the icon may be
    /// left out).  Empty names and repeated ones go.
    pub fn parse_tags(text: &str) -> Vec<TagDef> {
        let mut out: Vec<TagDef> = Vec::new();
        for line in text.split(['\n', ';']) {
            let mut parts = line.split([',', ' ', '\t']).filter(|p| !p.is_empty());
            let Some(name) = parts.next() else { continue };
            if !name
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
                || out.iter().any(|t| t.name.eq_ignore_ascii_case(name))
            {
                continue;
            }
            let color = parts.next().unwrap_or("accent");
            let icon = parts.next().unwrap_or("list-todo");
            out.push(TagDef::new(name, color, icon));
        }
        out
    }

    /// A number that changes when what is found would: the cache is valid for one value.
    pub fn key(&self) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        let mut feed = |s: &str| {
            for b in s.bytes().chain(std::iter::once(0)) {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x100000001b3);
            }
        };
        for t in &self.tags {
            feed(&t.name);
        }
        feed(&self.regex);
        feed(if self.case_sensitive { "c" } else { "i" });
        feed(if self.markdown_tasks { "m" } else { "-" });
        feed(&self.max_file_bytes.to_string());
        h
    }
}

/// One TODO comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// The tag as configured (`TODO`).
    pub tag: String,
    /// The text after the tag, with the continuation lines of the comment.
    pub message: String,
    /// `TODO(name)`.
    pub author: Option<String>,
    /// The number of `!` after the tag, 0 to 3.
    pub priority: u8,
    /// 1-based line of the tag.
    pub line: u32,
    /// 1-based column (in characters) of the tag.
    pub col: u32,
    /// The last line of the message (the line when it has no continuation).
    pub end_line: u32,
}

/// A TODO with its file: a row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Todo {
    pub path: PathBuf,
    pub item: Item,
}
