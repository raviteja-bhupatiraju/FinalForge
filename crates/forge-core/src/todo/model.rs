//! The list as the window shows it: filtered by the filter box and the tag toggles, grouped, and
//! sorted; and its export to Markdown.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use super::{Config, Todo};

/// How the rows are grouped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Group {
    None,
    #[default]
    File,
    Tag,
    Folder,
    Author,
}

impl Group {
    pub const ALL: [Group; 5] = [
        Group::None,
        Group::File,
        Group::Tag,
        Group::Folder,
        Group::Author,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Group::None => "No grouping",
            Group::File => "By file",
            Group::Tag => "By tag",
            Group::Folder => "By folder",
            Group::Author => "By author",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Group::None => "none",
            Group::File => "file",
            Group::Tag => "tag",
            Group::Folder => "folder",
            Group::Author => "author",
        }
    }
    pub fn parse(s: &str) -> Group {
        Group::ALL
            .into_iter()
            .find(|g| g.id() == s)
            .unwrap_or_default()
    }
}

/// What the rows are sorted by (inside their groups).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    /// The tags' order (FIXME first), then `!` priority, then file and line.
    #[default]
    Tag,
    File,
    Line,
    Message,
    /// The `!` priority, most urgent first.
    Priority,
}

impl Sort {
    pub const ALL: [Sort; 5] = [
        Sort::Tag,
        Sort::File,
        Sort::Line,
        Sort::Message,
        Sort::Priority,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Sort::Tag => "Sort by tag",
            Sort::File => "Sort by file",
            Sort::Line => "Sort by line",
            Sort::Message => "Sort by message",
            Sort::Priority => "Sort by priority",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Sort::Tag => "tag",
            Sort::File => "file",
            Sort::Line => "line",
            Sort::Message => "message",
            Sort::Priority => "priority",
        }
    }
    pub fn parse(s: &str) -> Sort {
        Sort::ALL
            .into_iter()
            .find(|g| g.id() == s)
            .unwrap_or_default()
    }
}

/// The filter box: free words plus `tag:`, `file:`, `author:` and `prio:` terms.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub words: Vec<String>,
    pub tags: Vec<String>,
    pub files: Vec<String>,
    pub authors: Vec<String>,
    /// `prio:` minimum number of `!`.
    pub min_priority: u8,
}

impl Query {
    pub fn parse(text: &str) -> Query {
        let mut q = Query::default();
        for term in text.split_whitespace() {
            let lower = term.to_lowercase();
            let list = |v: &str| {
                v.split(',')
                    .filter(|x| !x.is_empty())
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            };
            if let Some(v) = lower.strip_prefix("tag:") {
                q.tags.extend(list(v));
            } else if let Some(v) = lower.strip_prefix("file:") {
                q.files.extend(list(v));
            } else if let Some(v) = lower.strip_prefix("author:") {
                q.authors.extend(list(v));
            } else if let Some(v) = lower.strip_prefix("prio:") {
                q.min_priority = match v {
                    "high" | "3" => 3,
                    "medium" | "2" => 2,
                    "low" | "1" | "any" => 1,
                    _ => 0,
                };
            } else {
                q.words.push(lower);
            }
        }
        q
    }

    pub fn is_empty(&self) -> bool {
        *self == Query::default()
    }

    /// Whether `t` (shown as `rel`, by `author` -- the comment's or git blame's) passes.
    pub fn matches(&self, t: &Todo, rel: &str, author: Option<&str>) -> bool {
        let it = &t.item;
        if !self.tags.is_empty()
            && !self
                .tags
                .iter()
                .any(|x| it.tag.to_lowercase().starts_with(x.as_str()))
        {
            return false;
        }
        let rel_l = rel.to_lowercase();
        if !self.files.is_empty() && !self.files.iter().any(|x| rel_l.contains(x.as_str())) {
            return false;
        }
        let auth = author.map(str::to_lowercase).unwrap_or_default();
        if !self.authors.is_empty() && !self.authors.iter().any(|x| auth.contains(x.as_str())) {
            return false;
        }
        if it.priority < self.min_priority {
            return false;
        }
        self.words.iter().all(|w| {
            it.message.to_lowercase().contains(w.as_str())
                || rel_l.contains(w.as_str())
                || it.tag.to_lowercase().contains(w.as_str())
                || auth.contains(w.as_str())
        })
    }
}

/// The folder of a relative path (`src/ui`), `.` for the root.
pub fn folder_of(rel: &str) -> String {
    match rel.rsplit_once('/') {
        Some((d, _)) => d.to_string(),
        None => ".".to_string(),
    }
}

/// One row of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// A group's header: its label, its number of items and the key for collapsing.
    Header {
        label: String,
        count: usize,
        key: String,
    },
    /// Index into the shown items.
    Item(usize),
}

/// Sorts `items` (indices) in place.
pub fn sort_items(items: &mut [usize], todos: &[Todo], rels: &[String], cfg: &Config, sort: Sort) {
    let tag_rank = |t: &Todo| cfg.tag_index(&t.item.tag).unwrap_or(usize::MAX);
    items.sort_by(|&a, &b| {
        let (ta, tb) = (&todos[a], &todos[b]);
        let by_pos = || {
            rels[a]
                .cmp(&rels[b])
                .then(ta.item.line.cmp(&tb.item.line))
                .then(ta.item.col.cmp(&tb.item.col))
        };
        match sort {
            Sort::Tag => tag_rank(ta)
                .cmp(&tag_rank(tb))
                .then(tb.item.priority.cmp(&ta.item.priority))
                .then_with(by_pos),
            Sort::File => by_pos(),
            Sort::Line => ta.item.line.cmp(&tb.item.line).then_with(by_pos),
            Sort::Message => ta
                .item
                .message
                .to_lowercase()
                .cmp(&tb.item.message.to_lowercase())
                .then_with(by_pos),
            Sort::Priority => tb
                .item
                .priority
                .cmp(&ta.item.priority)
                .then(tag_rank(ta).cmp(&tag_rank(tb)))
                .then_with(by_pos),
        }
    });
}

/// The rows for the (already filtered) items `shown`, grouped by `group` and sorted by `sort`, with the groups in `collapsed`
/// showing only their header.  `author_of` gives an item's author for [`Group::Author`].
pub fn arrange(
    shown: &[usize],
    todos: &[Todo],
    rels: &[String],
    cfg: &Config,
    (group, sort): (Group, Sort),
    collapsed: &dyn Fn(&str) -> bool,
    author_of: &dyn Fn(usize) -> String,
) -> Vec<Row> {
    let mut order: Vec<usize> = shown.to_vec();
    sort_items(&mut order, todos, rels, cfg, sort);
    if group == Group::None {
        return order.into_iter().map(Row::Item).collect();
    }
    let key_of = |i: usize| -> String {
        match group {
            Group::File => rels[i].clone(),
            Group::Tag => todos[i].item.tag.clone(),
            Group::Folder => folder_of(&rels[i]),
            Group::Author => author_of(i),
            Group::None => String::new(),
        }
    };
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut first_seen: HashMap<String, usize> = HashMap::new();
    for (n, &i) in order.iter().enumerate() {
        let k = key_of(i);
        first_seen.entry(k.clone()).or_insert(n);
        groups.entry(k).or_default().push(i);
    }
    // Tag groups follow the tags' order; the others are alphabetical (case-insensitive).
    let mut keys: Vec<String> = groups.keys().cloned().collect();
    match group {
        Group::Tag => keys.sort_by_key(|k| (cfg.tag_index(k).unwrap_or(usize::MAX), k.clone())),
        _ => keys.sort_by_key(|k| (k.to_lowercase(), k.clone())),
    }
    let mut rows = Vec::new();
    for k in keys {
        let items = &groups[&k];
        let label = if k.is_empty() {
            "(unknown)".to_string()
        } else {
            k.clone()
        };
        rows.push(Row::Header {
            label,
            count: items.len(),
            key: k.clone(),
        });
        if !collapsed(&k) {
            rows.extend(items.iter().map(|i| Row::Item(*i)));
        }
    }
    rows
}

/// The relative path `path` has under the first of `roots` that contains it (`/` separators), else the full path.
pub fn relative_to(roots: &[PathBuf], path: &Path) -> String {
    for r in roots {
        if let Ok(p) = path.strip_prefix(r) {
            let rel = p.to_string_lossy().replace('\\', "/");
            // Several roots: the folder's name says which one (`app/src/main.rs`).
            return match (roots.len() > 1, r.file_name()) {
                (true, Some(n)) => format!("{}/{rel}", n.to_string_lossy()),
                _ => rel,
            };
        }
    }
    path.to_string_lossy().replace('\\', "/")
}

/// The second line of the export: a `TODO.md` that has it was made by the export (FEATA-27).
pub const EXPORT_MARKER: &str =
    "<!-- Generated by Final Forge (TODO: Export to Markdown). Changes are overwritten. -->";

/// The items as a Markdown checklist grouped by file.
pub fn to_markdown(todos: &[Todo], rels: &[String], cfg: &Config) -> String {
    let mut by_file: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, r) in rels.iter().enumerate() {
        by_file.entry(r.as_str()).or_default().push(i);
    }
    let mut o = format!("# TODO\n{EXPORT_MARKER}\n\n");
    if todos.is_empty() {
        o.push_str("No TODO comments found.\n");
        return o;
    }
    for (file, mut idx) in by_file {
        idx.sort_by_key(|&i| (todos[i].item.line, todos[i].item.col));
        o.push_str(&format!("## {file}\n\n"));
        for i in idx {
            let it = &todos[i].item;
            let who = it
                .author
                .as_ref()
                .map(|a| format!("({a})"))
                .unwrap_or_default();
            let bang = "!".repeat(it.priority as usize);
            let msg = if it.message.is_empty() {
                "(no message)"
            } else {
                it.message.as_str()
            };
            o.push_str(&format!(
                "- [ ] **{}**{who}{bang} {msg} ({file}:{})\n",
                it.tag, it.line
            ));
        }
        o.push('\n');
    }
    let _ = cfg;
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::todo::Item;

    fn todo(path: &str, tag: &str, line: u32, msg: &str, prio: u8, author: Option<&str>) -> Todo {
        Todo {
            path: PathBuf::from(path),
            item: Item {
                tag: tag.into(),
                message: msg.into(),
                author: author.map(str::to_string),
                priority: prio,
                line,
                col: 1,
                end_line: line,
            },
        }
    }

    fn sample() -> (Vec<Todo>, Vec<String>) {
        let t = vec![
            todo("/p/src/b.rs", "TODO", 9, "later", 0, None),
            todo("/p/src/a.rs", "FIXME", 3, "crash on empty", 1, Some("ann")),
            todo(
                "/p/src/ui/c.rs",
                "TODO",
                1,
                "Polish the dialog",
                3,
                Some("Bob"),
            ),
            todo("/p/README.md", "NOTE", 5, "docs", 0, None),
        ];
        let rels = t
            .iter()
            .map(|x| relative_to(&[PathBuf::from("/p")], &x.path))
            .collect();
        (t, rels)
    }

    #[test]
    fn the_query_understands_its_terms() {
        let q = Query::parse("tag:fixme,note file:src/ author:ann polish");
        assert_eq!(q.tags, ["fixme", "note"]);
        assert_eq!(q.files, ["src/"]);
        assert_eq!(q.authors, ["ann"]);
        assert_eq!(q.words, ["polish"]);
        let (t, rels) = sample();
        let q = Query::parse("tag:fixme");
        let hits: Vec<usize> = (0..t.len())
            .filter(|&i| q.matches(&t[i], &rels[i], t[i].item.author.as_deref()))
            .collect();
        assert_eq!(hits, [1]);
        let q = Query::parse("file:ui/ polish");
        assert!(
            (0..t.len())
                .filter(|&i| q.matches(&t[i], &rels[i], None))
                .eq([2])
        );
        let q = Query::parse("prio:high");
        assert!(
            (0..t.len())
                .filter(|&i| q.matches(&t[i], &rels[i], None))
                .eq([2])
        );
        let q = Query::parse("author:bob");
        assert!(
            (0..t.len())
                .filter(|&i| q.matches(&t[i], &rels[i], t[i].item.author.as_deref()))
                .eq([2])
        );
    }

    #[test]
    fn sorting_by_tag_puts_fixme_first_and_priority_within_a_tag() {
        let (t, rels) = sample();
        let cfg = Config::default();
        let mut idx: Vec<usize> = (0..t.len()).collect();
        sort_items(&mut idx, &t, &rels, &cfg, Sort::Tag);
        assert_eq!(idx, [1, 2, 0, 3]);
        sort_items(&mut idx, &t, &rels, &cfg, Sort::File);
        assert_eq!(
            idx,
            [3, 1, 0, 2],
            "README.md < src/a.rs < src/b.rs < src/ui/c.rs"
        );
        sort_items(&mut idx, &t, &rels, &cfg, Sort::Line);
        assert_eq!(idx, [2, 1, 3, 0]);
        sort_items(&mut idx, &t, &rels, &cfg, Sort::Priority);
        assert_eq!(idx[0], 2);
    }

    #[test]
    fn grouping_by_file_tag_folder_and_author() {
        let (t, rels) = sample();
        let cfg = Config::default();
        let all: Vec<usize> = (0..t.len()).collect();
        let none = |_: &str| false;
        let author = |i: usize| {
            t[i].item
                .author
                .clone()
                .unwrap_or_else(|| "(unknown)".into())
        };
        let headers = |g: Group| -> Vec<String> {
            arrange(&all, &t, &rels, &cfg, (g, Sort::Tag), &none, &author)
                .into_iter()
                .filter_map(|r| {
                    if let Row::Header { label, count, .. } = r {
                        Some(format!("{label}:{count}"))
                    } else {
                        None
                    }
                })
                .collect()
        };
        assert_eq!(
            headers(Group::File),
            ["README.md:1", "src/a.rs:1", "src/b.rs:1", "src/ui/c.rs:1"]
        );
        assert_eq!(headers(Group::Tag), ["FIXME:1", "TODO:2", "NOTE:1"]);
        assert_eq!(headers(Group::Folder), [".:1", "src:2", "src/ui:1"]);
        assert_eq!(headers(Group::Author), ["(unknown):2", "ann:1", "Bob:1"]);
        assert_eq!(
            arrange(
                &all,
                &t,
                &rels,
                &cfg,
                (Group::None, Sort::Tag),
                &none,
                &author
            )
            .len(),
            4
        );
        // A collapsed group shows its header only.
        let rows = arrange(
            &all,
            &t,
            &rels,
            &cfg,
            (Group::Tag, Sort::Tag),
            &|k| k == "TODO",
            &author,
        );
        assert_eq!(
            rows.len(),
            3 + 2,
            "three headers, FIXME and NOTE items; TODO is folded"
        );
    }

    #[test]
    fn the_markdown_export_is_a_checklist_by_file() {
        let (t, rels) = sample();
        let md = to_markdown(&t, &rels, &Config::default());
        assert!(md.starts_with("# TODO\n"));
        assert!(
            md.contains("## src/a.rs\n\n- [ ] **FIXME**(ann)! crash on empty (src/a.rs:3)"),
            "{md}"
        );
        let empty = to_markdown(&[], &[], &Config::default());
        assert!(empty.contains("No TODO comments found"));
        assert_eq!(
            empty.lines().nth(1),
            Some(EXPORT_MARKER),
            "the export carries its marker"
        );
    }
}
