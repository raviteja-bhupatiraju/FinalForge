//! Find in Files as a view, as in VS Code's Search: the query, the
//! replacement and the toggles (match case, whole word, regular
//! expression, preserve case) are boxes at the top of the Search Results
//! pane, the files to include and exclude behind a `...` button; the
//! project is searched as you type, on a worker thread that streams the
//! matches file by file, and the results are a tree: files (collapsible,
//! with their match counts) and under them the matches, each with its line
//! number and its context with the match highlighted.  With a replacement
//! typed, every match shows the old text struck out and the new text after
//! it.
//!
//! * Enter opens a match (Delete dismisses it, F4 / Shift+F4 step through
//!   them), the context menu replaces one match, all of a file's or all
//!   of them (Replace All asks first), previews a file's replacement as a
//!   diff, collapses and expands, and copies.
//! * *Open in Editor* turns the results into a text document that can be
//!   navigated (Enter or a double click on a result line).
//! * Up and Down in the query box walk the history of searches.
//! * Find References (and the other language server lists) show their
//!   results in the same tree, without the replace parts.
//!
//! The pane replaces the old Find in Files box and flat list; it sits in
//! the page the list was in.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::history::{Keeper, OldText};
use super::scm::ScmFeature;
use super::*;
use crate::designer::ide::notifications::{Action, Severity};
use crate::designer::workspace::{self, FileFilter, FindOptions, SearchHit, SearchScope};
use ccl::buttons::ToggleBox;
use ccl::comctrls::NodeId;
use ccl::controls::ControlBase;
use ccl::extra::{TextPos, TextRange};
use ccl::graphics::{Canvas, PenStyle};
use ccl::ownerdraw::DrawItemArgs;
use ccl::stdctrls::Label;

pub const NEXT: &str = "Search.NextResult";
pub const PREVIOUS: &str = "Search.PreviousResult";
pub const OPEN_EDITOR: &str = "Search.OpenInEditor";
pub const OPEN_RESULT_AT_CARET: &str = "Search.OpenResultAtCaret";
pub const COLLAPSE_ALL: &str = "Search.CollapseAll";
pub const EXPAND_ALL: &str = "Search.ExpandAll";
pub const CLEAR: &str = "Search.Clear";
pub const UNDO_REPLACE_ALL: &str = "Search.UndoReplaceAll";

/// The matches shown, at most (VS Code's limit): the pane says when it stopped.
pub const MAX_RESULTS: usize = 10_000;
/// Files with matches that start expanded; later ones start collapsed, so that a search with
/// thousands of files stays easy to read.
const EXPANDED_FILES: usize = 200;
/// How long after the last keystroke the search starts by itself.
const TYPE_DELAY: Duration = Duration::from_millis(350);
/// Search history kept.
const HISTORY: usize = 30;
/// The separator of the fields of a match row's text.
const SEP: char = '\u{1f}';
/// Characters of context kept before and after a match in a row.
const BEFORE: usize = 48;
const AFTER: usize = 160;

const SET_CASE: &str = "find.match_case";
const SET_WORD: &str = "find.whole_word";
const SET_REGEX: &str = "find.regex";
const SET_PRESERVE: &str = "find.preserve_case";
const SET_IGNORE: &str = "find.use_ignore_files";
const SET_HISTORY: &str = "find.history";
/// Folders skipped by name in every search (comma separated), besides `target`, `.git`, `.hg`,
/// `.svn` and `node_modules`.
const SET_EXCLUDE_DIRS: &str = "search.exclude_folders";

/// One file's results.  A dismissed or replaced match is `None` (its place keeps the numbers of
/// the others steady).
#[derive(Clone, Debug)]
struct Group {
    path: PathBuf,
    rel: String,
    hits: Vec<Option<SearchHit>>,
    node: Option<NodeId>,
}

impl Group {
    fn live(&self) -> usize {
        self.hits.iter().flatten().count()
    }
}

/// What the results are of.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Source {
    /// Nothing yet.
    None,
    /// The query box's search.
    Search,
    /// A list from the language server (references, ...): no replacing.
    List(String),
}

/// One search in progress or finished.
struct Run {
    cancel: Arc<AtomicBool>,
    searching: bool,
    truncated: bool,
}

pub struct SearchViewFeature {
    query: Option<Handle<ccl::searchbox::SearchBox>>,
    replace: Option<Handle<Edit>>,
    include: Option<Handle<Edit>>,
    exclude: Option<Handle<Edit>>,
    toggles: Vec<Handle<ToggleBox>>,
    details: Option<Handle<ToggleBox>>,
    ignore_files: Option<Handle<ToggleBox>>,
    detail_rows: Vec<Handle<Panel>>,
    top: Option<Handle<Panel>>,
    sheet: Option<ComponentId>,
    header: Option<Handle<Label>>,
    tree: Option<Handle<TreeView>>,
    /// 'No results' with a glyph, over the empty tree after a search that found nothing.
    empty: Option<Handle<ccl::emptystate::EmptyState>>,
    groups: Vec<Group>,
    source: Source,
    root: PathBuf,
    run: Option<Run>,
    generation: u64,
    /// The query box changed at this moment (the search starts after a pause).
    typed_at: Option<Instant>,
    /// The query, include and exclude boxes when the last search started (`None`: none, or it was
    /// canceled).  A change event that arrives later with the same text does not search again.
    searched: Option<[String; 3]>,
    /// Enter was pressed in the query box: when the search ends, the focus goes to the results.
    focus_results: bool,
    history: Vec<String>,
    history_at: Option<usize>,
    /// The match F4 stepped to last: (group, hit).
    cursor: Option<(usize, usize)>,
    /// What the draw handler reads: the replacement shown struck-in (kept in the node texts).
    ready: bool,
    /// How often the result rows were recomputed (tests: Replace All must do it once).
    #[doc(hidden)]
    pub refresh_count: usize,
    /// What the last Replace All changed.
    last_replace: Vec<Replaced>,
}

/// A file Replace All changed, and how to take that back.
pub struct Replaced {
    path: PathBuf,
    how: ReplacedIn,
}

enum ReplacedIn {
    /// In its editor (one undo step), which had this version then.
    Editor(Handle<CodeEdit>, u64),
    /// On disk: the old text, and a hash of the new bytes.
    Disk(OldText, u64),
}

impl Replaced {
    pub fn in_editor(app: &App, path: &Path, editor: Handle<CodeEdit>) -> Replaced {
        Replaced {
            path: path.to_path_buf(),
            how: ReplacedIn::Editor(editor, app[editor].version()),
        }
    }

    /// Called before the file is written.
    pub fn on_disk(keeper: &Keeper, path: &Path, old: &[u8], new: &[u8]) -> Replaced {
        Replaced {
            path: path.to_path_buf(),
            how: ReplacedIn::Disk(keeper.keep(path, old), bytes_hash(new)),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Takes the change back: `Ok(false)` when the file was changed since.
    fn undo(&self, ide: &mut Ide, app: &mut App) -> std::io::Result<bool> {
        let doc = ide.doc_index(&self.path);
        match &self.how {
            ReplacedIn::Editor(editor, version) => Ok(doc
                .is_some_and(|i| ide.docs[i].editor == *editor)
                && app[*editor].version() == *version
                && app
                    .with_taken_as::<CodeEdit, _>(*editor, |app, ed| ed.undo(app))
                    .is_some()),
            ReplacedIn::Disk(old, new) => {
                if doc.is_some_and(|i| app[ide.docs[i].editor].modified())
                    || bytes_hash(&std::fs::read(&self.path)?) != *new
                {
                    return Ok(false);
                }
                ccl::fsutil::write_atomic(&self.path, old.read()?)?;
                ide.reload_doc(app, &self.path);
                Ok(true)
            }
        }
    }
}

fn bytes_hash(bytes: &[u8]) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

impl Default for SearchViewFeature {
    fn default() -> Self {
        SearchViewFeature {
            query: None,
            replace: None,
            include: None,
            exclude: None,
            toggles: Vec::new(),
            details: None,
            ignore_files: None,
            detail_rows: Vec::new(),
            top: None,
            sheet: None,
            header: None,
            tree: None,
            empty: None,
            groups: Vec::new(),
            source: Source::None,
            root: PathBuf::new(),
            run: None,
            generation: 0,
            typed_at: None,
            searched: None,
            focus_results: false,
            history: Vec::new(),
            history_at: None,
            cursor: None,
            ready: false,
            refresh_count: 0,
            last_replace: Vec::new(),
        }
    }
}

/// The common part (size, alignment, hint, mouse and key events) of any control.
pub fn ctl(app: &mut App, id: ComponentId) -> &mut ControlBase {
    app.control_mut(id)
        .expect("a control of the search view")
        .ctl_mut()
}

// ---------------------------------------------------------------------------------------------
// Pure helpers (tested in the unit tests below)

/// The text of a match row: line, context before, the match, context after, and what replaces the
/// match (all `SEP` separated, so that the tree's own text holds everything the draw handler needs
/// and Copy can rebuild the plain line).
pub fn match_text(hit: &SearchHit, replacement: Option<&str>) -> String {
    let chars: Vec<char> = hit.line_text.chars().collect();
    let start = hit.column.saturating_sub(1).min(chars.len());
    let end = (start + hit.len).min(chars.len());
    let mut before: String = chars[..start].iter().collect();
    let trimmed = before.trim_start().to_string();
    before = trimmed;
    if before.chars().count() > BEFORE {
        let skip = before.chars().count() - BEFORE;
        before = format!("\u{2026}{}", before.chars().skip(skip).collect::<String>());
    }
    let matched: String = chars[start..end].iter().collect();
    let mut after: String = chars[end..].iter().collect();
    if after.chars().count() > AFTER {
        after = format!("{}\u{2026}", after.chars().take(AFTER).collect::<String>());
    }
    let clean = |s: &str| s.replace(['\t', '\r', '\n', SEP], " ");
    format!(
        "{}{SEP}{}{SEP}{}{SEP}{}{SEP}{}",
        hit.line,
        clean(&before),
        clean(&matched),
        clean(&after),
        replacement.map(clean).unwrap_or_default()
    )
}

/// The fields of a match row's text ([`match_text`]): line, before, match, after, replacement
/// (`None`: no replacement shown).
pub fn parse_match(text: &str) -> Option<(usize, &str, &str, &str, Option<&str>)> {
    let mut it = text.split(SEP);
    let line = it.next()?.parse().ok()?;
    let (b, m, a, r) = (it.next()?, it.next()?, it.next()?, it.next()?);
    Some((line, b, m, a, Some(r).filter(|r| !r.is_empty())))
}

/// The plain line a match row stands for (what Copy writes): `12: let x = run();`.
pub fn plain_match(text: &str) -> String {
    match parse_match(text) {
        Some((line, b, m, a, _)) => format!("{line}: {b}{m}{a}"),
        None => text.to_string(),
    }
}

/// The header over the results.
pub fn header_text(
    results: usize,
    files: usize,
    searching: bool,
    truncated: bool,
    what: &str,
) -> String {
    let n = |c: usize, one: &str, many: &str| format!("{c} {}", if c == 1 { one } else { many });
    let mut s = format!(
        "{} in {}",
        n(results, "result", "results"),
        n(files, "file", "files")
    );
    if !what.is_empty() {
        s = format!("{what}: {s}");
    }
    if searching {
        s.push_str(" (searching...)");
    } else if truncated {
        s.push_str(&format!(" (stopped at {MAX_RESULTS}: narrow the search)"));
    }
    s
}

/// `value` in one line of a settings file (backslash, tab and newline escaped).
pub fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
        .replace('\r', "")
}

pub fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut it = value.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some(o) => out.push(o),
            None => out.push('\\'),
        }
    }
    out
}

/// The history as a settings value, and back.
pub fn history_to_setting(history: &[String]) -> String {
    history
        .iter()
        .map(|h| escape(h))
        .collect::<Vec<_>>()
        .join("\t")
}

pub fn history_from_setting(value: &str) -> Vec<String> {
    value
        .split('\t')
        .filter(|s| !s.is_empty())
        .map(unescape)
        .collect()
}

/// FEATA-34: deletes `.search` files older than 30 days and all but the newest 100.
fn prune_search_files(dir: &std::path::Path, now: std::time::SystemTime) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "search"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let limit = std::time::Duration::from_secs(30 * 24 * 3600);
    for (i, (t, p)) in files.iter().enumerate() {
        if i >= 100 || now.duration_since(*t).is_ok_and(|age| age > limit) {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// `query` at the front of `history` (once), at most [`HISTORY`] long.
pub fn remember(history: &mut Vec<String>, query: &str) {
    if query.trim().is_empty() {
        return;
    }
    // FEATA-26: a longer (or shorter) edit of the newest entry replaces it.
    if history
        .first()
        .is_some_and(|h| query.starts_with(h.as_str()) || h.starts_with(query))
    {
        history.remove(0);
    }
    history.retain(|h| h != query);
    history.insert(0, query.to_string());
    history.truncate(HISTORY);
}

/// The results as a text document (VS Code's search editor): a header with the query and flags,
/// then each file with its matches by line number, then the totals.  [`target_at_line`] reads it
/// back.
pub fn search_editor_text(
    query: &str,
    opts: FindOptions,
    include: &str,
    exclude: &str,
    groups: &[(String, Vec<SearchHit>)],
) -> String {
    let mut s = format!("# Query: {query}\n");
    let mut flags = Vec::new();
    if opts.match_case {
        flags.push("CaseSensitive");
    }
    if opts.whole_word {
        flags.push("WordMatch");
    }
    if opts.regex {
        flags.push("RegExp");
    }
    if !flags.is_empty() {
        s.push_str(&format!("# Flags: {}\n", flags.join(" ")));
    }
    if !include.trim().is_empty() {
        s.push_str(&format!("# Including: {include}\n"));
    }
    if !exclude.trim().is_empty() {
        s.push_str(&format!("# Excluding: {exclude}\n"));
    }
    s.push('\n');
    let total: usize = groups.iter().map(|(_, h)| h.len()).sum();
    for (rel, hits) in groups {
        s.push_str(&format!("{rel}:\n"));
        let width = hits
            .iter()
            .map(|h| h.line.to_string().len())
            .max()
            .unwrap_or(1);
        for h in hits {
            s.push_str(&format!(
                "  {:>width$}: {}\n",
                h.line,
                h.line_text.trim_end()
            ));
        }
        s.push('\n');
    }
    s.push_str(&format!(
        "{} result{} - {} file{}\n",
        total,
        if total == 1 { "" } else { "s" },
        groups.len(),
        if groups.len() == 1 { "" } else { "s" }
    ));
    s
}

/// The place a line of a search editor text leads to: the file (relative to the project) and the
/// 1-based line of a result line (`  12: text`), found from the file heading above it; `None`
/// for any other line.
pub fn target_at_line(text: &str, line: usize) -> Option<(String, usize)> {
    let lines: Vec<&str> = text.lines().collect();
    let this = lines.get(line)?;
    let body = this.strip_prefix("  ")?.trim_start();
    let (num, _) = body.split_once(':')?;
    let n: usize = num.trim().parse().ok()?;
    let file = lines[..line]
        .iter()
        .rev()
        .find(|l| !l.starts_with(' ') && l.ends_with(':') && !l.starts_with('#'))?;
    Some((file.trim_end_matches(':').to_string(), n))
}

// ---------------------------------------------------------------------------------------------

impl IdeFeature for SearchViewFeature {
    fn id(&self) -> &'static str {
        "searchview"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(NEXT, "&Next Search Result")
                .menu("&Search/More Search Tools")
                .group(3)
                .key("Ctrl+Alt+F3"),
            CommandSpec::new(PREVIOUS, "&Previous Search Result")
                .menu("&Search/More Search Tools")
                .group(3)
                .key("Shift+Ctrl+Alt+F3"),
            CommandSpec::new(OPEN_EDITOR, "Open Search Results in &Editor")
                .menu("&Search/More Search Tools")
                .group(3),
            // No key of its own: Enter on a result line (and a double click) does it in a search editor.
            CommandSpec::new(
                OPEN_RESULT_AT_CARET,
                "Search Editor: Open the Result at the Caret",
            ),
            CommandSpec::new(COLLAPSE_ALL, "Search: Collapse All Results"),
            CommandSpec::new(EXPAND_ALL, "Search: Expand All Results"),
            CommandSpec::new(CLEAR, "Search: Clear Results"),
            CommandSpec::new(UNDO_REPLACE_ALL, "Search: Undo the Last Replace All"),
        ]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        let me = ide.component_id();
        let Some(sheet_id) = ide.search_page else {
            return;
        };
        // The flat list stays (the tests and the clipboard keep using it) but is not shown.
        if let Some(lb) = ide.search_results {
            ctl(app, lb.id()).set_visible(false);
        }
        let sheet = sheet_id;
        // The rows at the top: query, replace, include, exclude, then the header line.
        let top = app.create_control::<Panel>(Some(me), sheet);
        {
            let p = &mut app[top];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(26 * 2 + 28);
            p.bevel_outer = BevelKind::None;
        }
        let row = |app: &mut App, parent: ComponentId| -> Handle<Panel> {
            let r = app.create_control::<Panel>(Some(me), parent);
            let p = &mut app[r];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(26);
            p.bevel_outer = BevelKind::None;
            r
        };
        let edit_in = |app: &mut App, parent: ComponentId, hint: &str| -> Handle<Edit> {
            let e = app.create_control::<Edit>(Some(me), parent);
            app[e].set_text_hint(hint);
            ctl(app, e.id()).set_align(Align::Client);
            // A text hint is no name for a screen reader: the hint's first words are.
            let name = hint.split(" (").next().unwrap_or(hint).to_string();
            ctl(app, e.id()).set_accessible_name(name);
            e
        };
        let button = |app: &mut App,
                      parent: ComponentId,
                      caption: &str,
                      hint: &str,
                      w: i32|
         -> Handle<Button> {
            let b = app.create_control::<Button>(Some(me), parent);
            app[b].set_caption(caption);
            let c = ctl(app, b.id());
            c.set_width(w);
            c.set_tab_stop(false);
            c.set_align(Align::Right);
            c.set_hint(hint);
            c.set_show_hint(true);
            b
        };
        let toggle = |app: &mut App,
                      parent: ComponentId,
                      caption: &str,
                      hint: &str,
                      on: bool|
         -> Handle<ToggleBox> {
            let t = app.create_control::<ToggleBox>(Some(me), parent);
            app[t].set_caption(caption);
            app[t].set_checked(on);
            let c = ctl(app, t.id());
            c.set_width(30);
            c.set_tab_stop(false);
            c.set_align(Align::Right);
            c.set_hint(hint);
            c.set_show_hint(true);
            // The caption is a symbol ("Aa", ".*"): the hint's first words name it.
            c.set_accessible_name(hint.split(':').next().unwrap_or(hint).to_string());
            t
        };
        let on = |s: &Ide, key: &str, default: bool| s.settings.features.get_bool(key, default);
        let r1 = row(app, top.id());
        let r2 = row(app, top.id());
        // Row 1: the query and its toggles (added right to left).
        let regex = toggle(
            app,
            r1.id(),
            ".*",
            "Use Regular Expression",
            on(ide, SET_REGEX, false),
        );
        let word = toggle(
            app,
            r1.id(),
            "ab",
            "Match Whole Word",
            on(ide, SET_WORD, false),
        );
        let case = toggle(app, r1.id(), "Aa", "Match Case", on(ide, SET_CASE, false));
        let details = toggle(
            app,
            r1.id(),
            "\u{2026}",
            "Toggle Search Details: files to include and exclude",
            false,
        );
        let query = crate::designer::filterbox::filter_box(
            app,
            me,
            r1.id(),
            "Search (Enter searches now; Up and Down walk the history)",
        );
        ctl(app, query.id()).set_align(Align::Client);
        ctl(app, query.id()).set_accessible_name("Search");
        // Row 2: the replacement, its Replace All and preserve case.
        let replace_all = button(
            app,
            r2.id(),
            "Replace All",
            "Replace every match shown (asks first)",
            84,
        );
        let preserve = toggle(
            app,
            r2.id(),
            "AB",
            "Preserve Case: each replacement takes the case of the text it replaces",
            on(ide, SET_PRESERVE, false),
        );
        let replace = edit_in(
            app,
            r2.id(),
            "Replace (the matches show the new text; leave empty to delete them)",
        );
        // The details rows (hidden until the button is down).
        let d1 = row(app, top.id());
        let d2 = row(app, top.id());
        let include = edit_in(app, d1.id(), "Files to include (e.g. *.rs, src/**)");
        let ignore_files = toggle(
            app,
            d2.id(),
            "\u{1F4C4}",
            "Use Exclude Settings and Ignore Files (.gitignore): off searches everything not in a skipped folder",
            on(ide, SET_IGNORE, true),
        );
        let exclude = edit_in(app, d2.id(), "Files to exclude (e.g. tests/**, *.md)");
        app[include].set_text(
            ide.feature_setting("find.include")
                .unwrap_or_default()
                .to_string(),
        );
        app[exclude].set_text(
            ide.feature_setting("find.exclude")
                .unwrap_or_default()
                .to_string(),
        );
        app[replace].set_text(
            ide.feature_setting("find.replace")
                .unwrap_or_default()
                .to_string(),
        );
        for d in [d1, d2] {
            ctl(app, d.id()).set_visible(false);
        }
        // The header line: counts, and the tool buttons at its right.
        let bar = app.create_control::<Panel>(Some(me), top.id());
        {
            let p = &mut app[bar];
            p.ctl.set_align(Align::Top);
            p.ctl.set_height(28);
            p.bevel_outer = BevelKind::None;
        }
        use crate::designer::ide::iconbar::{self, tool};
        let tools = iconbar::icon_bar(
            app,
            me,
            bar.id(),
            "Search",
            vec![
                tool(
                    "editor",
                    "square-pen",
                    "Open Results in an Editor",
                    "",
                    "show the matches as a text file you can edit and save",
                ),
                tool(
                    "expand",
                    "chevrons-up-down",
                    "Expand All",
                    "",
                    "open every file of the results",
                ),
                tool(
                    "collapse",
                    "chevrons-down-up",
                    "Collapse All",
                    "",
                    "close every file of the results",
                ),
                tool(
                    "clear",
                    "trash-2",
                    "Clear Search Results",
                    "",
                    "remove the results from the view",
                ),
                tool("refresh", "refresh-cw", "Refresh", "", "search again"),
            ],
        );
        {
            let t = &mut app[tools.bar.typed::<ccl::comctrls::ToolBar>()];
            t.ctl.set_align(Align::Right);
            t.ctl.set_width(tools.width);
        }
        let header = app.create_control::<Label>(Some(me), bar.id());
        app[header].set_align(Align::Client);
        app[header].set_caption("  Type above to search the project (Search > Find in Files).");
        let tree = app.create_control::<TreeView>(Some(me), sheet);
        {
            let t = &mut app[tree];
            t.set_align(Align::Client);
            t.set_read_only(true);
            t.set_border_style(BorderStyle::None);
            t.set_row_select(true);
            t.set_show_lines(false);
        }
        // Events.
        let queue = move |app: &mut App,
                          sid: ComponentId,
                          f: fn(&mut SearchViewFeature, &mut Ide, &mut App)| {
            app.defer_until_back(sid, move |app| {
                with_feature::<SearchViewFeature, _>(app, me, f);
            });
        };
        app[query]
            .on_change
            .set(move |app, sender, _| queue(app, sender.base().id(), |s, _ide, app| s.typed(app)));
        app[replace].on_change.set(move |app, sender, _| {
            queue(app, sender.base().id(), |s, ide, app| {
                s.replacement_changed(ide, app)
            })
        });
        for e in [include, exclude] {
            app[e].on_change.set(move |app, sender, _| {
                queue(app, sender.base().id(), |s, _ide, app| s.typed(app))
            });
        }
        for t in [regex, word, case, preserve, ignore_files] {
            ctl(app, t.id()).on_click.set(move |app, sender, _| {
                queue(app, sender.base().id(), |s, ide, app| {
                    s.options_changed(ide, app)
                })
            });
        }
        ctl(app, details.id()).on_click.set(move |app, sender, _| {
            queue(app, sender.base().id(), |s, _ide, app| s.show_details(app))
        });
        ctl(app, replace_all.id())
            .on_click
            .set(move |app, sender, _| {
                queue(app, sender.base().id(), |s, ide, app| {
                    s.replace_all(ide, app)
                })
            });
        for (name, cmd) in [
            ("editor", OPEN_EDITOR),
            ("expand", EXPAND_ALL),
            ("collapse", COLLAPSE_ALL),
            ("clear", CLEAR),
            ("refresh", "refresh"),
        ] {
            let Some(bid) = tools.button(app, name) else {
                continue;
            };
            tools.on(app, name, move |app| {
                app.defer_until_back(bid, move |app| {
                    with_feature::<SearchViewFeature, _>(app, me, |s, ide, app| match cmd {
                        "refresh" => s.start_search(ide, app),
                        c => s.execute(ide, app, c),
                    });
                });
            });
        }
        // Keys in the query box: Enter searches at once, Up and Down walk the history.
        ctl(app, query.id()).on_key_down.set(move |app, sender, a| {
            let key = a.key;
            let act: Option<fn(&mut SearchViewFeature, &mut Ide, &mut App)> = match key {
                Some(VirtualKey::RETURN) => Some(|s, ide, app| s.enter_in_query(ide, app)),
                Some(VirtualKey::UP) => Some(|s, ide, app| s.walk_history(ide, app, true)),
                Some(VirtualKey::DOWN) => Some(|s, ide, app| s.walk_history(ide, app, false)),
                Some(VirtualKey::ESCAPE) => Some(|s, ide, app| s.stop_or_leave(ide, app)),
                _ => None,
            };
            if let Some(f) = act {
                a.key = None;
                queue(app, sender.base().id(), f);
            }
        });
        // The tree: Enter / double click open, Delete dismisses, Ctrl+C copies.
        ctl(app, tree.id()).on_dbl_click.set(move |app, sender, _| {
            queue(app, sender.base().id(), |s, ide, app| {
                s.open_selected(ide, app)
            })
        });
        ctl(app, tree.id()).on_key_down.set(move |app, sender, a| {
            let act: Option<fn(&mut SearchViewFeature, &mut Ide, &mut App)> = match a.key {
                Some(VirtualKey::RETURN) => Some(|s, ide, app| s.open_selected(ide, app)),
                Some(VirtualKey::DELETE) => Some(|s, ide, app| s.dismiss_selected(ide, app)),
                _ => None,
            };
            if let Some(f) = act {
                a.key = None;
                queue(app, sender.base().id(), f);
            }
        });
        // How a match row is drawn: its line number, the context, the match highlighted (struck
        // out with the new text after it when there is a replacement).
        app[tree]
            .on_custom_draw_item
            .set(move |_app, sender, c, a| {
                let Some(t) = sender.downcast_ref::<TreeView>() else {
                    return;
                };
                let Some(node) = t.items().get(a.index as usize) else {
                    return;
                };
                let Some((line, before, matched, after, replacement)) = parse_match(&node.text)
                else {
                    return;
                };
                draw_match(c, a, line, before, matched, after, replacement);
            });
        // The context menu.
        let popup = app.create::<PopupMenu>(Some(me));
        for (caption, what) in [
            ("&Open\tEnter", 0),
            ("&Replace\t", 1),
            ("Pre&view the Replacement in the File...", 2),
            ("&Dismiss\tDelete", 3),
            ("&Copy", 4),
            ("Copy &Path", 5),
            ("Copy &All", 6),
            ("Collapse A&ll", 7),
            ("E&xpand All", 8),
            ("Open Results in an &Editor", 9),
        ] {
            let mi = app.create_menu_item(Some(me), popup.id(), caption.trim_end_matches('\t'));
            app[mi].on_click.set(move |app, _, _| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.with_feature::<SearchViewFeature, _>(app, |s, ide, app| {
                        s.menu(ide, app, what)
                    });
                });
            });
        }
        app[tree].popup_menu = Some(popup.id());
        self.query = Some(query);
        self.replace = Some(replace);
        self.include = Some(include);
        self.exclude = Some(exclude);
        self.toggles = vec![case, word, regex, preserve];
        self.details = Some(details);
        self.ignore_files = Some(ignore_files);
        self.detail_rows = vec![d1, d2];
        self.top = Some(top);
        self.sheet = Some(sheet);
        self.header = Some(header);
        self.tree = Some(tree);
        let empty = empty_state::empty_state(app, me, sheet, "search-x", "No results", None);
        app[empty].ctl.set_visible(false);
        self.empty = Some(empty);
        self.history = ide
            .feature_setting(SET_HISTORY)
            .map(history_from_setting)
            .unwrap_or_default();
        self.ready = true;
        self.fit_top(app);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            NEXT | PREVIOUS => self.step(ide, app, cmd == NEXT),
            OPEN_EDITOR => self.open_in_editor(ide, app),
            OPEN_RESULT_AT_CARET => self.open_result_at_caret(ide, app),
            COLLAPSE_ALL => self.set_all_expanded(app, false),
            EXPAND_ALL => self.set_all_expanded(app, true),
            CLEAR => self.clear(ide, app),
            UNDO_REPLACE_ALL => self.undo_replace_all(ide, app),
            _ => {}
        }
    }

    fn claim_command(&mut self, ide: &mut Ide, app: &mut App, cmd: IdeCommand) -> bool {
        if !self.ready || cmd != IdeCommand::FindInFiles {
            return false;
        }
        self.focus_query(ide, app);
        true
    }

    /// The hits are places in the old project's files (a Find usages or References list too).
    fn project_closed(&mut self, ide: &mut Ide, app: &mut App, change: ProjectChange) {
        if change == ProjectChange::Switched {
            self.clear(ide, app);
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        if self.typed_at.is_some_and(|t| t.elapsed() >= TYPE_DELAY) {
            self.typed_at = None;
            self.run_search(ide, app, false);
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ProjectOpened(root) => {
                if self.root != *root && self.source == Source::Search {
                    self.clear(ide, app);
                }
            }
            // A search editor saved earlier: its result lines open their files too.
            IdeEvent::FileOpened { path, editor }
                if path.extension().is_some_and(|e| e == "search") =>
            {
                self.wire_search_editor(ide, app, *editor);
            }
            _ => {}
        }
    }
}

/// Draws the context of a match row.
pub fn draw_match(
    c: &mut dyn Canvas,
    a: &mut DrawItemArgs,
    line: usize,
    before: &str,
    matched: &str,
    after: &str,
    replacement: Option<&str>,
) {
    let font = Font::default();
    let r = a.rect;
    let on_selection = a.state.selected && a.state.focused;
    let fg = if on_selection {
        Color::HIGHLIGHT_TEXT
    } else {
        Color::WINDOW_TEXT
    };
    let dim = if on_selection {
        Color::HIGHLIGHT_TEXT
    } else {
        Color::GRAY_TEXT
    };
    let mut x = r.left + 2;
    let mut put =
        |c: &mut dyn Canvas, text: &str, color: Color, bg: Option<Color>, strike: bool| {
            if text.is_empty() {
                return;
            }
            let w = c.text_width(text, &font);
            let cell = Rect::new(x, r.top, (x + w).min(r.right), r.bottom);
            if let Some(bg) = bg {
                c.fill_rect(
                    Rect::new(cell.left, r.top + 1, cell.right, r.bottom - 1),
                    bg,
                );
            }
            c.text_rect(
                cell,
                text,
                &font,
                color,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            if strike {
                let y = (r.top + r.bottom) / 2;
                c.line(
                    Point::new(cell.left, y),
                    Point::new(cell.right, y),
                    color,
                    PenStyle::Solid,
                );
            }
            x += w;
        };
    put(c, &format!("{line}  "), dim, None, false);
    put(c, before, fg, None, false);
    // Find highlights are light with dark text, replacements red and green, as in VS Code.
    let ink = Color::Rgb(0x20, 0x20, 0x20);
    match replacement {
        Some(rep) => {
            put(c, matched, ink, Some(Color::Rgb(0xF4, 0xB8, 0xB8)), true);
            put(c, rep, ink, Some(Color::Rgb(0xB6, 0xE3, 0xB0)), false);
        }
        None => put(c, matched, ink, Some(Color::Rgb(0xF2, 0xD0, 0x6B)), false),
    }
    put(c, after, fg, None, false);
    a.handled = true;
}

impl SearchViewFeature {
    // ---- the boxes ---------------------------------------------------------------------

    fn options(&self, app: &App) -> FindOptions {
        let on = |i: usize| self.toggles.get(i).is_some_and(|t| app[*t].checked());
        FindOptions {
            match_case: on(0),
            whole_word: on(1),
            regex: on(2),
            preserve_case: on(3),
        }
    }

    fn query_text(&self, app: &App) -> String {
        self.query.map(|q| app[q].text()).unwrap_or_default()
    }

    fn text_of(&self, app: &App, e: Option<Handle<Edit>>) -> String {
        e.map(|e| app[e].text().to_string()).unwrap_or_default()
    }

    fn inputs(&self, app: &App) -> [String; 3] {
        [
            self.query_text(app),
            self.text_of(app, self.include),
            self.text_of(app, self.exclude),
        ]
    }

    /// The query, include or exclude box changed: the search starts after a pause.  The change
    /// events come after the code that set the text (a history step, a search from a command or a
    /// test): when that already searched for what the boxes hold, it is not searched again.
    fn typed(&mut self, app: &App) {
        if self.searched.as_ref() != Some(&self.inputs(app)) {
            self.typed_at = Some(Instant::now());
        }
    }

    fn fit_top(&mut self, app: &mut App) {
        let open = self.details.is_some_and(|d| app[d].checked());
        for r in self.detail_rows.clone() {
            ctl(app, r.id()).set_visible(open);
        }
        if let Some(t) = self.top {
            ctl(app, t.id()).set_height(26 * if open { 4 } else { 2 } + 28);
        }
    }

    fn show_details(&mut self, app: &mut App) {
        self.fit_top(app);
    }

    fn focus_query(&mut self, ide: &mut Ide, app: &mut App) {
        ide.show_bottom_page(app, ide.search_page);
        let Some(q) = self.query else { return };
        // The selection (or the word at the caret) in the editor is the query.
        let sel = ide
            .active_editor(app)
            .map(|e| app[e].selected_text())
            .filter(|t| !t.is_empty() && !t.contains('\n'));
        if let Some(sel) = sel {
            app[q].set_text(sel);
            self.typed_at = None;
        } else if app[q].text().is_empty() {
            app[q].set_text(ide.last_search.clone());
        }
        app.set_focus(q.id());
        app[q].select_all();
        if !app[q].text().is_empty() && self.source != Source::Search {
            self.start_search(ide, app);
        }
    }

    fn options_changed(&mut self, ide: &mut Ide, app: &mut App) {
        let o = self.options(app);
        for (k, v) in [
            (SET_CASE, o.match_case),
            (SET_WORD, o.whole_word),
            (SET_REGEX, o.regex),
            (SET_PRESERVE, o.preserve_case),
        ] {
            ide.settings
                .features
                .set(k, if v { "true" } else { "false" });
        }
        let ignore = self.ignore_files.is_none_or(|t| app[t].checked());
        ide.settings
            .features
            .set(SET_IGNORE, if ignore { "true" } else { "false" });
        ide.last_find_options = o;
        // A toggle changes what matches (and, for preserve case, what the replacements are).
        self.start_search(ide, app);
    }

    fn replacement_changed(&mut self, ide: &mut Ide, app: &mut App) {
        ide.settings
            .features
            .set("find.replace", self.text_of(app, self.replace));
        self.refresh_rows(app);
    }

    fn stop_or_leave(&mut self, ide: &mut Ide, app: &mut App) {
        if self.run.as_ref().is_some_and(|r| r.searching) {
            self.cancel_search();
            self.update_header(app);
        } else if let Some(e) = ide.active_editor(app) {
            app.set_focus(e.id());
        }
    }

    fn walk_history(&mut self, ide: &mut Ide, app: &mut App, older: bool) {
        let Some(q) = self.query else { return };
        if self.history.is_empty() {
            return;
        }
        let at = match (self.history_at, older) {
            (None, true) => 0,
            (None, false) => return,
            (Some(i), true) => (i + 1).min(self.history.len() - 1),
            (Some(0), false) => {
                self.history_at = None;
                app[q].set_text("");
                return;
            }
            (Some(i), false) => i - 1,
        };
        self.history_at = Some(at);
        app[q].set_text(self.history[at].clone());
        app[q].select_all();
        self.typed_at = None;
        self.start_search(ide, app);
    }

    // ---- searching ---------------------------------------------------------------------

    fn cancel_search(&mut self) {
        self.searched = None;
        if let Some(r) = &mut self.run {
            r.cancel.store(true, Ordering::Relaxed);
            r.searching = false;
        }
    }

    /// Enter in the query box: searches at once, and when the results are in the focus goes to them (the first
    /// match selected), so the arrow keys walk the matches and Enter opens one.
    /// The query box and the results tree (for tests and automation).
    pub fn boxes(
        &self,
    ) -> (
        Option<Handle<ccl::searchbox::SearchBox>>,
        Option<Handle<TreeView>>,
    ) {
        (self.query, self.tree)
    }

    fn enter_in_query(&mut self, ide: &mut Ide, app: &mut App) {
        self.start_search(ide, app);
        self.focus_results = self.run.as_ref().is_some_and(|r| r.searching);
        if !self.focus_results && !self.groups.is_empty() {
            self.focus_the_results(app);
        }
    }

    /// The results tree gets the keyboard, with the first match selected unless something is.
    fn focus_the_results(&mut self, app: &mut App) {
        let Some(t) = self.tree else { return };
        if self.selected(app).is_none() {
            let first = self
                .groups
                .iter()
                .enumerate()
                .find_map(|(gi, g)| g.hits.iter().position(Option::is_some).map(|hi| (gi, hi)));
            if let Some((gi, hi)) = first
                && let Some(n) = self.node_of(app, gi, Some(hi))
            {
                app[t].set_selected(Some(n));
                let f = self.groups[gi].node;
                app.with_taken_as::<TreeView, _>(t, |app, tv| {
                    if let Some(f) = f {
                        tv.set_expanded(app, f, true);
                    }
                    tv.make_visible(app.metrics(), n);
                });
            }
        }
        app.set_focus(t.id());
    }

    /// Starts the search of the boxes' query (the previous one stops).
    pub fn start_search(&mut self, ide: &mut Ide, app: &mut App) {
        self.run_search(ide, app, true);
    }

    /// FEATA-26: `committed` is false for search-as-you-type: nothing is remembered or saved.
    fn run_search(&mut self, ide: &mut Ide, app: &mut App, committed: bool) {
        self.typed_at = None;
        self.cancel_search();
        self.searched = Some(self.inputs(app));
        let query = self.query_text(app);
        let opts = self.options(app);
        if query.is_empty() {
            self.clear(ide, app);
            return;
        }
        let Some(root) = ide.project_root.clone() else {
            self.set_header(
                app,
                "  Search needs a project folder (File > Open Folder, or a form in a project).",
            );
            return;
        };
        let re = match workspace::search_regex(&query, opts) {
            Ok(r) => r,
            Err(e) => {
                self.clear_results(app);
                self.set_header(app, &format!("  Bad regular expression: {e}"));
                return;
            }
        };
        let (include, exclude) = (
            self.text_of(app, self.include),
            self.text_of(app, self.exclude),
        );
        let filter = match FileFilter::new(&include, &exclude) {
            Ok(f) => f,
            Err(e) => {
                self.clear_results(app);
                self.set_header(app, &format!("  Bad file pattern: {e}"));
                return;
            }
        };
        let use_ignore_files = self.ignore_files.is_none_or(|t| app[t].checked());
        let scope = SearchScope {
            skip_dirs: if use_ignore_files {
                ide.feature_setting(SET_EXCLUDE_DIRS)
                    .unwrap_or_default()
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            } else {
                Vec::new()
            },
            use_ignore_files,
        };
        // What the user searched for becomes the next default and part of the history.
        ide.last_search = query.clone();
        ide.last_find_options = opts;
        if committed {
            for (k, v) in [("find.include", include), ("find.exclude", exclude)] {
                ide.settings.features.set(k, v);
            }
            remember(&mut self.history, &query);
            self.history_at = None;
            ide.settings
                .features
                .set(SET_HISTORY, history_to_setting(&self.history));
            ide.save_settings(app);
        }

        self.generation += 1;
        let generation = self.generation;
        let cancel = Arc::new(AtomicBool::new(false));
        self.run = Some(Run {
            cancel: cancel.clone(),
            searching: true,
            truncated: false,
        });
        self.clear_results(app);
        self.source = Source::Search;
        self.root = root.clone();
        self.update_header(app);
        // Open documents are searched as they are in the editor.
        let open: Vec<(PathBuf, String)> = ide
            .docs
            .iter()
            .filter(|d| !super::largefile::is_large(&d.path))
            .map(|d| (d.path.clone(), app[d.editor].text()))
            .collect();
        let sender = app.sender();
        let me = ide.component_id();
        // A workspace searches every root (one root: the project, as always).
        let roots: Vec<PathBuf> = if ide.workspace().is_multi() {
            ide.roots()
                .iter()
                .filter(|r| !r.is_missing())
                .map(|r| r.path.clone())
                .collect()
        } else {
            vec![root.clone()]
        };
        std::thread::spawn(move || {
            let lookup = |p: &Path| {
                open.iter()
                    .find(|(q, _)| workspace::same_path(q, p))
                    .map(|(_, t)| t.clone())
            };
            let mut batch: Vec<Vec<SearchHit>> = Vec::new();
            let mut last = Instant::now();
            let mut files_seen = 0usize;
            let flush = |batch: &mut Vec<Vec<SearchHit>>, files: usize| {
                if batch.is_empty() {
                    return;
                }
                let b = std::mem::take(batch);
                sender.queue(move |app| {
                    with_feature::<SearchViewFeature, _>(app, me, |s, ide, app| {
                        s.add_batch(ide, app, generation, b, files)
                    });
                });
            };
            let (mut found, mut files_before) = (0usize, 0usize);
            let mut end = workspace::StreamEnd {
                files: 0,
                truncated: false,
                cancelled: false,
            };
            for root in &roots {
                let left = MAX_RESULTS.saturating_sub(found);
                if left == 0 {
                    end.truncated = true;
                    break;
                }
                let this = workspace::find_in_files_stream(
                    root,
                    &re,
                    left,
                    &lookup,
                    (&filter, &scope),
                    &cancel,
                    &mut |hits, files| {
                        files_seen = files_before + files;
                        found += hits.len();
                        batch.push(hits);
                        if batch.len() >= 40 || last.elapsed() >= Duration::from_millis(80) {
                            flush(&mut batch, files_before + files);
                            last = Instant::now();
                        }
                    },
                );
                files_before += this.files;
                end = workspace::StreamEnd {
                    files: files_before,
                    truncated: this.truncated || end.truncated,
                    cancelled: this.cancelled,
                };
                if this.cancelled {
                    break;
                }
            }
            flush(&mut batch, files_seen);
            if !end.cancelled {
                sender.queue(move |app| {
                    with_feature::<SearchViewFeature, _>(app, me, |s, ide, app| {
                        s.finished(ide, app, generation, end.truncated, end.files)
                    });
                });
            }
        });
    }

    fn add_batch(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        generation: u64,
        batch: Vec<Vec<SearchHit>>,
        files: usize,
    ) {
        if generation != self.generation {
            return;
        }
        let _ = files;
        let replacement = self.replacement_shown(app);
        let re = self.regex(app);
        self.use_file_icons(ide, app);
        for hits in batch {
            let rel = ide
                .root_qualified(&hits[0].path)
                .unwrap_or_else(|| workspace::relative(&self.root, &hits[0].path));
            let image = ide.name_image(&hits[0].path);
            self.add_group(
                app,
                image,
                Group {
                    path: hits[0].path.clone(),
                    rel,
                    hits: hits.into_iter().map(Some).collect(),
                    node: None,
                },
                replacement.as_deref(),
                re.as_ref(),
            );
        }
        self.update_header(app);
    }

    fn finished(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        generation: u64,
        truncated: bool,
        files: usize,
    ) {
        if generation != self.generation {
            return;
        }
        if let Some(r) = &mut self.run {
            r.searching = false;
            r.truncated = truncated;
        }
        self.update_header(app);
        let (n, f) = self.counts();
        let query = self.query_text(app);
        if std::mem::take(&mut self.focus_results) && n > 0 {
            self.focus_the_results(app);
        }
        let text = if n == 0 {
            format!("No results for \"{query}\" in {files} file(s).")
        } else {
            header_text(n, f, false, truncated, &format!("Found \"{query}\""))
        };
        ide.set_status(app, text);
    }

    // ---- the model and the tree ----------------------------------------------------------

    fn regex(&self, app: &App) -> Option<regex::Regex> {
        let q = self.query_text(app);
        (!q.is_empty())
            .then(|| workspace::search_regex(&q, self.options(app)).ok())
            .flatten()
    }

    /// The replacement to show on the matches: `None` while the box is empty, and in lists.
    fn replacement_shown(&self, app: &App) -> Option<String> {
        let r = self.text_of(app, self.replace);
        (self.source == Source::Search && !r.is_empty()).then_some(r)
    }

    fn counts(&self) -> (usize, usize) {
        let files = self.groups.iter().filter(|g| g.live() > 0).count();
        (self.groups.iter().map(Group::live).sum(), files)
    }

    fn row_text(
        &self,
        hit: &SearchHit,
        replacement: Option<&str>,
        re: Option<&regex::Regex>,
        opts: FindOptions,
    ) -> String {
        let new = replacement.and_then(|rep| {
            let re = re?;
            // The match's own replacement (captures expanded, case kept) from its line.
            let e = workspace::hit_edits(&hit.line_text, re, rep, opts, &|_, c| c == hit.column);
            e.into_iter().next().map(|e| e.new_text)
        });
        match_text(hit, new.as_deref().or(replacement))
    }

    /// The result tree draws the file icons of the IDE.
    fn use_file_icons(&self, ide: &Ide, app: &mut App) {
        if let Some(t) = self.tree {
            app[t].images = ide.file_icons;
        }
    }

    fn add_group(
        &mut self,
        app: &mut App,
        image: i32,
        mut g: Group,
        replacement: Option<&str>,
        re: Option<&regex::Regex>,
    ) {
        let Some(tree) = self.tree else { return };
        let opts = self.options(app);
        let gi = self.groups.len();
        let expanded = gi < EXPANDED_FILES;
        let rows: Vec<String> = g
            .hits
            .iter()
            .flatten()
            .map(|h| self.row_text(h, replacement, re, opts))
            .collect();
        let t = &mut app[tree];
        let f = t
            .items_mut()
            .add(None, format!("{}   ({})", g.rel, g.live()));
        if let Some(n) = t.items_mut().get_mut(f) {
            n.expanded = expanded;
            n.image_index = image;
            n.selected_index = image;
            n.bold = true;
            n.data = (gi as u64) << 32;
        }
        g.node = Some(f);
        for (hi, text) in rows.into_iter().enumerate() {
            let m = t.items_mut().add(Some(f), text);
            if let Some(n) = t.items_mut().get_mut(m) {
                n.data = ((gi as u64) << 32) | (hi as u64 + 1);
            }
        }
        self.groups.push(g);
    }

    /// Rewrites every match row's text (the replacement shown changed).
    fn refresh_rows(&mut self, app: &mut App) {
        self.refresh_count += 1;
        let Some(tree) = self.tree else { return };
        let replacement = self.replacement_shown(app);
        let re = self.regex(app);
        let opts = self.options(app);
        let mut updates: Vec<(NodeId, String)> = Vec::new();
        for (gi, g) in self.groups.iter().enumerate() {
            let Some(f) = g.node else { continue };
            let kids: Vec<NodeId> = app[tree]
                .items()
                .get(f)
                .map(|n| n.children().to_vec())
                .unwrap_or_default();
            for k in kids {
                let d = app[tree].items().get(k).map_or(0, |n| n.data);
                let hi = (d & 0xffff_ffff) as usize;
                if d >> 32 != gi as u64 || hi == 0 {
                    continue;
                }
                if let Some(Some(h)) = g.hits.get(hi - 1) {
                    updates.push((
                        k,
                        self.row_text(h, replacement.as_deref(), re.as_ref(), opts),
                    ));
                }
            }
        }
        for (k, text) in updates {
            if let Some(n) = app[tree].items_mut().get_mut(k) {
                n.text = text;
            }
        }
        ctl(app, tree.id()).invalidate();
    }

    fn clear_results(&mut self, app: &mut App) {
        self.groups.clear();
        self.cursor = None;
        if let Some(t) = self.tree {
            app[t].items_mut().clear();
        }
    }

    fn clear(&mut self, ide: &mut Ide, app: &mut App) {
        self.cancel_search();
        self.generation += 1;
        self.clear_results(app);
        self.source = Source::None;
        self.run = None;
        self.set_header(
            app,
            "  Type above to search the project (Search > Find in Files).",
        );
        let _ = ide;
    }

    fn set_header(&mut self, app: &mut App, text: &str) {
        if let Some(h) = self.header {
            app[h].set_caption(text.to_string());
        }
    }

    fn update_header(&mut self, app: &mut App) {
        let (n, f) = self.counts();
        let (searching, truncated) = self
            .run
            .as_ref()
            .map_or((false, false), |r| (r.searching, r.truncated));
        let what = match &self.source {
            Source::List(t) => t.clone(),
            _ => String::new(),
        };
        let text = if n == 0 && !searching {
            format!(
                "  No results found. {}",
                if self.source == Source::Search {
                    "Review your include and exclude settings, or try other toggles."
                } else {
                    ""
                }
            )
        } else {
            format!("  {}", header_text(n, f, searching, truncated, &what))
        };
        self.set_header(app, &text);
        let none = n == 0 && !searching;
        if let (Some(e), Some(t)) = (self.empty, self.tree)
            && app[e].ctl.visible() != none
        {
            app[e].ctl.set_visible(none);
            app[t].ctl.set_visible(!none);
        }
        if let Some(sheet) = self.sheet.and_then(|s| app.get_mut::<TabSheet>(s)) {
            sheet.set_caption(if n == 0 {
                "Search Results".to_string()
            } else {
                format!("Search Results ({n})")
            });
        }
    }

    /// Shows a list of `hits` (references and the like) in the tree, without the replace parts.
    pub fn show_list(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        title: &str,
        root: &Path,
        hits: Vec<SearchHit>,
    ) {
        self.cancel_search();
        self.generation += 1;
        self.run = None;
        self.clear_results(app);
        self.source = Source::List(title.to_string());
        self.root = root.to_path_buf();
        let mut by_file: Vec<(PathBuf, Vec<SearchHit>)> = Vec::new();
        for h in hits {
            match by_file.last_mut() {
                Some((p, v)) if *p == h.path => v.push(h),
                _ => by_file.push((h.path.clone(), vec![h])),
            }
        }
        self.use_file_icons(ide, app);
        for (path, hs) in by_file {
            let rel = workspace::relative(root, &path);
            let image = ide.name_image(&path);
            self.add_group(
                app,
                image,
                Group {
                    path,
                    rel,
                    hits: hs.into_iter().map(Some).collect(),
                    node: None,
                },
                None,
                None,
            );
        }
        self.update_header(app);
        ide.show_bottom_page(app, ide.search_page);
        let (n, _) = self.counts();
        ide.set_status(app, format!("{title}: {n} place(s)."));
    }

    // ---- selection and navigation ---------------------------------------------------------

    /// `(group, hit)` of the selected node; `hit` is `None` on a file row.
    fn selected(&self, app: &App) -> Option<(usize, Option<usize>)> {
        let t = self.tree?;
        let n = app[t].selected()?;
        let d = app[t].items().get(n)?.data;
        let gi = (d >> 32) as usize;
        let hi = (d & 0xffff_ffff) as usize;
        (gi < self.groups.len()).then_some((gi, hi.checked_sub(1)))
    }

    fn node_of(&self, app: &App, gi: usize, hi: Option<usize>) -> Option<NodeId> {
        let t = self.tree?;
        let want = ((gi as u64) << 32) | hi.map_or(0, |h| h as u64 + 1);
        app[t].items().find_data(want)
    }

    fn open_hit(&mut self, ide: &mut Ide, app: &mut App, gi: usize, hi: usize) {
        let Some(Some(h)) = self.groups.get(gi).and_then(|g| g.hits.get(hi)).cloned() else {
            return;
        };
        let from = ide.current_location(app);
        ide.open_file(app, &h.path, Some(TextPos::new(h.line - 1, h.column - 1)));
        if let Some(f) = from {
            ide.push_location(f);
        }
    }

    fn open_selected(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((gi, hi)) = self.selected(app) else {
            return;
        };
        match hi {
            Some(hi) => self.open_hit(ide, app, gi, hi),
            None => {
                if let Some(first) = self.groups[gi].hits.iter().position(Option::is_some) {
                    self.open_hit(ide, app, gi, first);
                }
            }
        }
    }

    /// F4 / Shift+F4: the next or previous match, selected in the tree and opened.
    fn step(&mut self, ide: &mut Ide, app: &mut App, forward: bool) {
        let all: Vec<(usize, usize)> = self
            .groups
            .iter()
            .enumerate()
            .flat_map(|(gi, g)| {
                g.hits
                    .iter()
                    .enumerate()
                    .filter(|(_, h)| h.is_some())
                    .map(move |(hi, _)| (gi, hi))
            })
            .collect();
        if all.is_empty() {
            ide.set_status(app, "No search results.");
            return;
        }
        let from = self
            .cursor
            .or_else(|| self.selected(app).and_then(|(g, h)| h.map(|h| (g, h))));
        let at = from.and_then(|c| all.iter().position(|x| *x == c));
        let next = match (at, forward) {
            (None, true) => 0,
            (None, false) => all.len() - 1,
            (Some(a), true) => (a + 1) % all.len(),
            (Some(a), false) => (a + all.len() - 1) % all.len(),
        };
        let (gi, hi) = all[next];
        self.cursor = Some((gi, hi));
        if let (Some(t), Some(n)) = (self.tree, self.node_of(app, gi, Some(hi))) {
            app[t].set_selected(Some(n));
            let f = self.groups[gi].node;
            app.with_taken_as::<TreeView, _>(t, |app, tv| {
                if let Some(f) = f {
                    tv.set_expanded(app, f, true);
                }
                tv.make_visible(app.metrics(), n);
            });
        }
        self.open_hit(ide, app, gi, hi);
        ide.set_status(app, format!("Result {} of {}", next + 1, all.len()));
    }

    fn set_all_expanded(&mut self, app: &mut App, open: bool) {
        if let Some(t) = self.tree {
            if open {
                app[t].full_expand();
            } else {
                app[t].full_collapse();
            }
            ctl(app, t.id()).invalidate();
        }
    }

    // ---- dismissing and replacing ------------------------------------------------------------

    /// Removes the match (or the whole file's matches) from the results.
    fn dismiss(&mut self, app: &mut App, gi: usize, hi: Option<usize>) {
        let Some(g) = self.groups.get_mut(gi) else {
            return;
        };
        match hi {
            Some(hi) => {
                if let Some(slot) = g.hits.get_mut(hi) {
                    *slot = None;
                }
            }
            None => g.hits.iter_mut().for_each(|h| *h = None),
        }
        self.sync_group(app, gi);
        self.update_header(app);
    }

    /// The group's node and children again from the live matches (a group left empty goes).
    fn sync_group(&mut self, app: &mut App, gi: usize) {
        let Some(tree) = self.tree else { return };
        let live = self.groups[gi].live();
        let Some(f) = self.groups[gi].node else {
            return;
        };
        // The nodes of dismissed matches.
        let kids: Vec<NodeId> = app[tree]
            .items()
            .get(f)
            .map(|n| n.children().to_vec())
            .unwrap_or_default();
        for k in kids {
            let d = app[tree].items().get(k).map_or(0, |n| n.data);
            let hi = (d & 0xffff_ffff) as usize;
            if hi > 0
                && self.groups[gi]
                    .hits
                    .get(hi - 1)
                    .is_some_and(Option::is_none)
            {
                app[tree].items_mut().delete(k);
            }
        }
        if live == 0 {
            app[tree].items_mut().delete(f);
            self.groups[gi].node = None;
        } else if let Some(n) = app[tree].items_mut().get_mut(f) {
            n.text = format!("{}   ({live})", self.groups[gi].rel);
        }
        ctl(app, tree.id()).invalidate();
    }

    fn dismiss_selected(&mut self, _ide: &mut Ide, app: &mut App) {
        let Some((gi, hi)) = self.selected(app) else {
            return;
        };
        // The next row takes the selection.
        let next = self.tree.and_then(|t| {
            app[t]
                .selected()
                .and_then(|n| app[t].items().get_next_visible(n))
        });
        self.dismiss(app, gi, hi);
        if let (Some(t), Some(n)) = (self.tree, next)
            && app[t].items().is_alive(n)
        {
            app[t].set_selected(Some(n));
        }
    }

    /// The text of `path` as the replace works on it: the editor's when it is open, else the disk's
    /// (`None`: binary or not valid in its encoding, which are never rewritten).
    fn text_for(&self, ide: &Ide, app: &App, path: &Path) -> Option<(String, Option<usize>)> {
        if let Some(i) = ide.doc_index(path) {
            return Some((app[ide.docs[i].editor].text(), Some(i)));
        }
        let bytes = std::fs::read(path).ok()?;
        let d = crate::designer::textfile::decode(&bytes);
        (!d.lossy).then_some((d.text, None))
    }

    /// The edits that replace the live matches `which` of group `gi` (all of them: `None`).
    fn edits_for(
        &self,
        app: &App,
        gi: usize,
        which: Option<usize>,
        text: &str,
    ) -> Vec<workspace::HitEdit> {
        let Some(re) = self.regex(app) else {
            return Vec::new();
        };
        let rep = self.text_of(app, self.replace);
        let g = &self.groups[gi];
        let wanted: HashSet<(usize, usize)> = g
            .hits
            .iter()
            .enumerate()
            .filter(|(i, h)| h.is_some() && which.is_none_or(|w| w == *i))
            .filter_map(|(_, h)| h.as_ref().map(|h| (h.line, h.column)))
            .collect();
        workspace::hit_edits(text, &re, &rep, self.options(app), &|l, c| {
            wanted.contains(&(l, c))
        })
    }

    /// Replaces the matches `which` of group `gi` (all live ones: `None`) in the file: in its editor
    /// as one undo step when it is open, else on disk (its old text goes to the local history).
    /// Returns how many were replaced, and how to take it back.
    fn replace_in_group(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        gi: usize,
        which: Option<usize>,
        refresh: bool,
    ) -> Result<(usize, Option<Replaced>), String> {
        let path = self.groups[gi].path.clone();
        let Some((text, doc)) = self.text_for(ide, app, &path) else {
            return Err(format!(
                "{} cannot be changed here (binary, or not valid in its encoding).",
                workspace::relative(&self.root, &path)
            ));
        };
        let edits = self.edits_for(app, gi, which, &text);
        if edits.is_empty() {
            return Ok((0, None));
        }
        let replaced = match doc {
            Some(i) => {
                let editor = ide.docs[i].editor;
                let ranges: Vec<(TextRange, String)> = edits
                    .iter()
                    .map(|e| {
                        (
                            TextRange::new(
                                TextPos::new(e.line, e.col),
                                TextPos::new(e.line, e.col + e.len),
                            ),
                            e.new_text.clone(),
                        )
                    })
                    .collect();
                let ok = app
                    .with_taken_as::<CodeEdit, _>(editor, |app, ed| ed.apply_edits(app, &ranges))
                    .unwrap_or(false);
                if !ok {
                    return Err("The edits overlap; nothing was changed.".to_string());
                }
                Replaced::in_editor(app, &path, editor)
            }
            None => {
                let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                let d = crate::designer::textfile::decode(&bytes);
                // The edits were computed from the text read a moment ago; a file that changed
                // since (or is no longer valid in its encoding) must not take them.
                if d.lossy || d.text != text {
                    return Err(format!(
                        "{} changed on disk; search again.",
                        workspace::relative(&self.root, &path)
                    ));
                }
                let new = workspace::apply_hit_edits(&d.text, &edits);
                let new = crate::designer::textfile::encode(&new, &d.format);
                let replaced = Replaced::on_disk(&Keeper::new(ide), &path, &bytes, &new);
                ccl::fsutil::write_atomic(&path, new)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                replaced
            }
        };
        self.after_replace(app, gi, which, &edits, &text, refresh);
        Ok((edits.len(), Some(replaced)))
    }

    /// The model after `edits` were applied to `old_text`: the replaced matches go; the others on
    /// the same lines move by what the earlier edits changed.
    fn after_replace(
        &mut self,
        app: &mut App,
        gi: usize,
        which: Option<usize>,
        edits: &[workspace::HitEdit],
        old_text: &str,
        refresh: bool,
    ) {
        let lines: Vec<&str> = old_text.lines().collect();
        let g = &mut self.groups[gi];
        for (hi, slot) in g.hits.iter_mut().enumerate() {
            let Some(h) = slot.as_mut() else { continue };
            let replaced = edits
                .iter()
                .any(|e| e.line + 1 == h.line && e.col + 1 == h.column)
                && which.is_none_or(|w| w == hi);
            if replaced {
                *slot = None;
                continue;
            }
            // Edits before this match on its line shift it.
            let delta: isize = edits
                .iter()
                .filter(|e| e.line + 1 == h.line && e.col + e.len < h.column)
                .map(|e| e.new_text.chars().count() as isize - e.len as isize)
                .sum();
            if delta != 0 {
                h.column = (h.column as isize + delta).max(1) as usize;
                // The line as it reads now.
                if let Some(old) = lines.get(h.line - 1) {
                    let mut chars: Vec<char> = old.chars().collect();
                    for e in edits.iter().filter(|e| e.line + 1 == h.line).rev() {
                        let end = (e.col + e.len).min(chars.len());
                        chars.splice(e.col.min(chars.len())..end, e.new_text.chars());
                    }
                    h.line_text = chars.into_iter().collect::<String>().trim_end().to_string();
                }
            }
        }
        // Replace All redraws once at the end, not once per file.
        if refresh {
            self.sync_group(app, gi);
            self.refresh_rows(app);
            self.update_header(app);
        }
    }

    fn replace_selected(&mut self, ide: &mut Ide, app: &mut App) {
        if self.source != Source::Search {
            ide.set_status(
                app,
                "Replace works on the results of a search in this pane.",
            );
            return;
        }
        let Some((gi, hi)) = self.selected(app) else {
            return;
        };
        match self.replace_in_group(ide, app, gi, hi, true) {
            Ok((0, _)) => ide.set_status(
                app,
                "Nothing to replace there: the text changed since the search (search again).",
            ),
            Ok((n, _)) => ide.set_status(
                app,
                format!("Replaced {n} occurrence(s) in {}.", self.groups[gi].rel),
            ),
            Err(e) => ide.set_status(app, e),
        }
    }

    /// The Replace All button: after asking, every live match.
    pub fn replace_all(&mut self, ide: &mut Ide, app: &mut App) {
        if self.source != Source::Search {
            ide.set_status(
                app,
                "Replace All works on the results of a search in this pane.",
            );
            return;
        }
        let (n, f) = self.counts();
        if n == 0 {
            ide.set_status(app, "Nothing to replace.");
            return;
        }
        let open_here = self
            .groups
            .iter()
            .filter(|g| g.live() > 0 && ide.doc_index(&g.path).is_some())
            .count();
        let rep = self.text_of(app, self.replace);
        let text = format!(
            "Replace {n} match(es) in {f} file(s) with \u{201C}{rep}\u{201D}?\n\n{open_here} of the files are open in editors (Ctrl+Z undoes the change there); the others are written to disk. Search: Undo the Last Replace All takes it back in the files not changed since."
        );
        if app.message_dlg(
            "Final Forge",
            &text,
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        ) != ModalResult::Yes
        {
            return;
        }
        let (total, files, errors) = self.replace_everywhere(ide, app);
        let mut msg = format!("Replaced {total} occurrence(s) in {files} file(s).");
        if let Some(e) = errors.first() {
            msg.push_str(&format!(" {} file(s) were not changed: {e}", errors.len()));
        }
        self.tell_replaced(ide, app, msg);
    }

    /// The result of a Replace All, with its undo when it changed something.
    fn tell_replaced(&self, ide: &mut Ide, app: &mut App, msg: String) {
        if self.last_replace.is_empty() {
            return ide.set_status(app, msg);
        }
        let undo = Action::run("Undo", IdeCommand::Ext(ExtCommand(UNDO_REPLACE_ALL)));
        ide.set_status_as(app, Severity::classify(&msg), "Search", Some(undo), msg);
    }

    /// Takes the last Replace All back in every file that was not changed since.
    fn undo_replace_all(&mut self, ide: &mut Ide, app: &mut App) {
        let files = std::mem::take(&mut self.last_replace);
        if files.is_empty() {
            return ide.set_status(app, "There is no Replace All to undo.");
        }
        let (mut done, mut changed, mut failed) = (0usize, Vec::new(), Vec::new());
        for f in files {
            let name = workspace::relative(&self.root, &f.path);
            match f.undo(ide, app) {
                Ok(true) => done += 1,
                Ok(false) => changed.push(name),
                Err(e) => {
                    failed.push(format!("{name} ({e})"));
                    // It can be tried again.
                    self.last_replace.push(f);
                }
            }
        }
        let mut msg = format!("Undid the last Replace All in {done} file(s).");
        if !changed.is_empty() {
            msg.push_str(&format!(
                " Left as they are, changed since: {}.",
                super::super::code::modified_list(&changed)
            ));
        }
        if !failed.is_empty() {
            msg.push_str(&format!(
                " Could not be written: {}.",
                super::super::code::modified_list(&failed)
            ));
        }
        ide.set_status(app, msg);
    }

    /// Replaces every live match of every file; the rows are redrawn once at the end.
    fn replace_everywhere(&mut self, ide: &mut Ide, app: &mut App) -> (usize, usize, Vec<String>) {
        let (mut total, mut files, mut errors) = (0usize, 0usize, Vec::new());
        let mut changed: Vec<usize> = Vec::new();
        let mut replaced = Vec::new();
        for gi in 0..self.groups.len() {
            if self.groups[gi].live() == 0 {
                continue;
            }
            match self.replace_in_group(ide, app, gi, None, false) {
                Ok((0, _)) => {}
                Ok((k, r)) => {
                    total += k;
                    files += 1;
                    changed.push(gi);
                    replaced.extend(r);
                }
                Err(e) => errors.push(e),
            }
        }
        if !changed.is_empty() {
            self.last_replace = replaced;
            for gi in changed {
                self.sync_group(app, gi);
            }
            self.refresh_rows(app);
            self.update_header(app);
        }
        (total, files, errors)
    }

    /// A diff of the file as it is and as it would be after the replacement of the selected match
    /// (or of all of the file's matches).
    fn preview(&mut self, ide: &mut Ide, app: &mut App) {
        if self.source != Source::Search {
            return;
        }
        let Some((gi, hi)) = self.selected(app) else {
            return;
        };
        let path = self.groups[gi].path.clone();
        let Some((text, _)) = self.text_for(ide, app, &path) else {
            ide.set_status(
                app,
                "That file cannot be previewed (binary, or not valid in its encoding).",
            );
            return;
        };
        let edits = self.edits_for(app, gi, hi, &text);
        if edits.is_empty() {
            ide.set_status(
                app,
                "Nothing to preview: the text changed since the search (search again).",
            );
            return;
        }
        let new = workspace::apply_hit_edits(&text, &edits);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let title = format!(
            "{name} (replace preview, {} change{})",
            edits.len(),
            if edits.len() == 1 { "" } else { "s" }
        );
        ide.with_feature::<ScmFeature, _>(app, |f, ide, app| {
            f.open_diff(ide, app, &path, &title, text, new)
        });
    }

    fn menu(&mut self, ide: &mut Ide, app: &mut App, what: usize) {
        let sel = self.selected(app);
        match what {
            0 => self.open_selected(ide, app),
            1 => self.replace_selected(ide, app),
            2 => self.preview(ide, app),
            3 => self.dismiss_selected(ide, app),
            4 => {
                let Some((gi, hi)) = sel else { return };
                let text = match hi {
                    Some(hi) => self.groups[gi].hits[hi]
                        .as_ref()
                        .map(|h| {
                            format!("{}:{}: {}", self.groups[gi].rel, h.line, h.line_text.trim())
                        })
                        .unwrap_or_default(),
                    None => self.groups[gi].rel.clone(),
                };
                app.set_clipboard_text(&text);
            }
            5 => {
                if let Some((gi, _)) = sel {
                    app.set_clipboard_text(&self.groups[gi].path.display().to_string());
                }
            }
            6 => {
                let all: Vec<String> =
                    self.groups
                        .iter()
                        .flat_map(|g| {
                            g.hits.iter().flatten().map(move |h| {
                                format!("{}:{}: {}", g.rel, h.line, h.line_text.trim())
                            })
                        })
                        .collect();
                app.set_clipboard_text(&all.join("\n"));
            }
            7 => self.set_all_expanded(app, false),
            8 => self.set_all_expanded(app, true),
            _ => self.open_in_editor(ide, app),
        }
    }

    // ---- the search editor ------------------------------------------------------------------

    fn open_in_editor(&mut self, ide: &mut Ide, app: &mut App) {
        let groups: Vec<(String, Vec<SearchHit>)> = self
            .groups
            .iter()
            .filter(|g| g.live() > 0)
            .map(|g| (g.rel.clone(), g.hits.iter().flatten().cloned().collect()))
            .collect();
        if groups.is_empty() {
            ide.set_status(app, "No search results to open.");
            return;
        }
        let query = match &self.source {
            Source::List(t) => t.clone(),
            _ => self.query_text(app),
        };
        let text = search_editor_text(
            &query,
            self.options(app),
            &self.text_of(app, self.include),
            &self.text_of(app, self.exclude),
            &groups,
        );
        let dir = ide
            .settings_file
            .clone()
            .or_else(super::super::settings::default_settings_file)
            .and_then(|f| f.parent().map(|p| p.join("searches")))
            .unwrap_or_else(|| crate::tempdirs::private_subdir("searches"));
        if let Err(e) = std::fs::create_dir_all(&dir) {
            ide.set_status(app, format!("Could not make {}: {e}", dir.display()));
            return;
        }
        prune_search_files(&dir, std::time::SystemTime::now());
        // A name nobody has yet (made at once).
        let stem: String = query
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '_')
            .take(24)
            .collect();
        let stem = if stem.trim().is_empty() {
            "Search".to_string()
        } else {
            format!("Search {}", stem.trim())
        };
        let mut path = dir.join(format!("{stem}.search"));
        let mut n = 2;
        while path.exists() {
            path = dir.join(format!("{stem} {n}.search"));
            n += 1;
        }
        if let Err(e) = std::fs::write(&path, &text) {
            ide.set_status(app, format!("Could not write {}: {e}", path.display()));
            return;
        }
        ide.open_file(app, &path, None);
        ide.set_status(
            app,
            "Search editor: Enter or a double click on a result line opens it.",
        );
    }

    fn wire_search_editor(&mut self, ide: &Ide, app: &mut App, editor: Handle<CodeEdit>) {
        let me = ide.component_id();
        let open = move |app: &mut App, sid: ComponentId| {
            app.defer_until_back(sid, move |app| {
                with_feature::<SearchViewFeature, _>(app, me, |s, ide, app| {
                    s.open_result_at_caret(ide, app)
                });
            });
        };
        ctl(app, editor.id())
            .on_dbl_click
            .set(move |app, sender, _| open(app, sender.base().id()));
        // Enter on a result line opens it (on any other line it types as usual).
        ctl(app, editor.id())
            .on_key_down
            .set(move |app, sender, a| {
                if a.key != Some(VirtualKey::RETURN) || !a.shift.is_empty() {
                    return;
                }
                let on_result = sender
                    .downcast_ref::<CodeEdit>()
                    .is_some_and(|e| target_at_line(&e.text(), e.caret().line).is_some());
                if on_result {
                    a.key = None;
                    open(app, sender.base().id());
                }
            });
    }

    /// In a search editor: the result line at the caret opens its file at that line.
    fn open_result_at_caret(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(editor) = ide.active_editor(app) else {
            return;
        };
        let Some(i) = ide.docs.iter().position(|d| d.editor == editor) else {
            return;
        };
        if ide.docs[i].path.extension().is_none_or(|e| e != "search") {
            ide.set_status(
                app,
                "This command works in a search editor (Open Results in an Editor).",
            );
            return;
        }
        let (text, caret) = (app[editor].text(), app[editor].caret());
        let root = self.root.clone();
        let Some((rel, line)) = target_at_line(&text, caret.line) else {
            ide.set_status(app, "Put the caret on a result line.");
            return;
        };
        let path = if Path::new(&rel).is_absolute() {
            PathBuf::from(&rel)
        } else {
            ide.resolve_qualified(&rel)
                .unwrap_or_else(|| root.join(&rel))
        };
        ide.open_file(app, &path, Some(TextPos::new(line.saturating_sub(1), 0)));
    }
}

impl Ide {
    /// Fills the Search Results pane with `hits` (a list: references and the like) under `title`.
    pub fn show_search_view_list(
        &mut self,
        app: &mut App,
        title: &str,
        root: &Path,
        hits: Vec<SearchHit>,
    ) -> bool {
        self.with_feature::<SearchViewFeature, _>(app, |s, ide, app| {
            if !s.ready {
                return false;
            }
            s.show_list(ide, app, title, root, hits);
            true
        })
        .unwrap_or(false)
    }

    /// Searches the project for `query` in the Search Results pane as if typed there (tests, the
    /// assistant).  The results stream in as the loop runs.
    pub fn search_view_search(
        &mut self,
        app: &mut App,
        query: &str,
        opts: FindOptions,
        replace: &str,
        include: &str,
        exclude: &str,
    ) {
        self.with_feature::<SearchViewFeature, _>(app, |s, ide, app| {
            if let Some(q) = s.query {
                app[q].set_text(query);
            }
            if let Some(r) = s.replace {
                app[r].set_text(replace);
            }
            if let Some(i) = s.include {
                app[i].set_text(include);
            }
            if let Some(e) = s.exclude {
                app[e].set_text(exclude);
            }
            for (t, on) in s.toggles.clone().into_iter().zip([
                opts.match_case,
                opts.whole_word,
                opts.regex,
                opts.preserve_case,
            ]) {
                app[t].set_checked(on);
            }
            s.typed_at = None;
            s.start_search(ide, app);
        });
    }

    /// Whether the search in the Search Results pane has finished.
    pub fn search_view_done(&self) -> bool {
        self.feature::<SearchViewFeature>()
            .is_some_and(|s| s.run.as_ref().is_none_or(|r| !r.searching))
    }

    /// The rows of the results tree as plain text (tests): the header line first, then the files
    /// and the matches indented under them.
    pub fn search_view_rows(&self, app: &App) -> Vec<String> {
        let Some(s) = self.feature::<SearchViewFeature>() else {
            return Vec::new();
        };
        let Some(t) = s.tree else { return Vec::new() };
        let mut rows = Vec::new();
        if let Some(h) = s.header {
            rows.push(app[h].caption().trim().to_string());
        }
        for (n, d) in app[t].items().iter_depth_first() {
            if let Some(node) = app[t].items().get(n) {
                rows.push(format!("{}{}", "  ".repeat(d), plain_match(&node.text)));
            }
        }
        rows
    }

    /// The replacement each match row shows (tests): `None` for file rows and for matches without one.
    pub fn search_view_replacements(&self, app: &App) -> Vec<Option<String>> {
        let Some(t) = self.feature::<SearchViewFeature>().and_then(|s| s.tree) else {
            return Vec::new();
        };
        app[t]
            .items()
            .iter_depth_first()
            .filter_map(|(n, _)| app[t].items().get(n))
            .filter_map(|n| parse_match(&n.text))
            .map(|(_, _, _, _, r)| r.map(str::to_string))
            .collect()
    }

    /// Selects the `row`th row of the tree (counting from 0 over the rows [`search_view_rows`]
    /// lists after its header) and runs menu action `what` on it (tests).
    pub fn search_view_act(&mut self, app: &mut App, row: usize, what: &str) {
        self.with_feature::<SearchViewFeature, _>(app, |s, ide, app| {
            let Some(t) = s.tree else { return };
            let nodes: Vec<NodeId> = app[t].items().iter_depth_first().map(|(n, _)| n).collect();
            let Some(n) = nodes.get(row).copied() else {
                return;
            };
            app[t].set_selected(Some(n));
            match what {
                "open" => s.open_selected(ide, app),
                "replace" => s.replace_selected(ide, app),
                "preview" => s.preview(ide, app),
                "dismiss" => s.dismiss_selected(ide, app),
                _ => {}
            }
        });
    }

    /// The Replace All of the Find in Files box is done: `replaced` can be undone.
    pub fn replace_all_done(&mut self, app: &mut App, replaced: Vec<Replaced>, msg: String) {
        let told = self.with_feature::<SearchViewFeature, _>(app, |s, ide, app| {
            if !replaced.is_empty() {
                s.last_replace = replaced;
                s.tell_replaced(ide, app, msg.clone());
            } else {
                ide.set_status(app, msg.clone());
            }
        });
        if told.is_none() {
            self.set_status(app, msg);
        }
    }

    /// Replace All without the question (tests).
    pub fn search_view_replace_all_unasked(&mut self, app: &mut App) -> (usize, usize) {
        self.with_feature::<SearchViewFeature, _>(app, |s, ide, app| {
            let (total, files, _) = s.replace_everywhere(ide, app);
            (total, files)
        })
        .unwrap_or((0, 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(line: usize, column: usize, len: usize, text: &str) -> SearchHit {
        SearchHit {
            path: PathBuf::from("a.rs"),
            line,
            column,
            len,
            line_text: text.to_string(),
        }
    }

    #[test]
    fn a_match_row_keeps_everything_the_draw_handler_needs() {
        let h = hit(12, 17, 3, "        let x = run();");
        let t = match_text(&h, None);
        let (line, before, m, after, rep) = parse_match(&t).unwrap();
        assert_eq!(
            (line, before, m, after, rep),
            (12, "let x = ", "run", "();", None)
        );
        assert_eq!(plain_match(&t), "12: let x = run();");
        // With a replacement.
        let t = match_text(&h, Some("go"));
        assert_eq!(parse_match(&t).unwrap().4, Some("go"));
        // A file row is not a match row.
        assert!(parse_match("src/main.rs   (3)").is_none());
    }

    #[test]
    fn long_context_is_cut_with_an_ellipsis_and_tabs_do_not_break_the_row() {
        let long = format!("{}run{}", "x".repeat(100), "y".repeat(300));
        let h = hit(1, 101, 3, &long);
        let t = match_text(&h, None);
        let (_, before, m, after, _) = parse_match(&t).unwrap();
        assert!(
            before.starts_with('\u{2026}') && before.chars().count() <= BEFORE + 1,
            "{before}"
        );
        assert_eq!(m, "run");
        assert!(after.ends_with('\u{2026}') && after.chars().count() <= AFTER + 1);
        let tabbed = hit(1, 2, 1, "\tx\ty");
        let row = match_text(&tabbed, None);
        let (_, b, m, a, _) = parse_match(&row).unwrap();
        assert_eq!((b, m, a), ("", "x", " y"));
    }

    #[test]
    fn the_header_counts_and_says_when_it_stopped() {
        assert_eq!(header_text(1, 1, false, false, ""), "1 result in 1 file");
        assert_eq!(
            header_text(14, 3, false, false, ""),
            "14 results in 3 files"
        );
        assert!(header_text(5, 2, true, false, "").ends_with("(searching...)"));
        assert!(header_text(MAX_RESULTS, 400, false, true, "").contains("stopped at 10000"));
        assert!(header_text(2, 1, false, false, "References").starts_with("References: "));
    }

    // Ticket id of the original fix: feat a34
    #[test]
    fn search_files_older_than_the_limit_are_pruned() {
        let tmp = crate::designer::ide::test_dirs::TempDir::new("searches");
        let d = tmp.path().to_path_buf();
        let (old, new) = (d.join("old.search"), d.join("new.search"));
        std::fs::write(&old, "x").unwrap();
        std::fs::write(&new, "x").unwrap();
        let past = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 24 * 3600);
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(past)
            .unwrap();
        prune_search_files(&d, std::time::SystemTime::now());
        assert!(!old.exists());
        assert!(new.exists());
    }

    #[test]
    fn the_history_keeps_distinct_recent_searches_and_survives_a_settings_line() {
        let mut h = Vec::new();
        for q in ["a", "b", "a", "", "  ", "c\td\\e"] {
            remember(&mut h, q);
        }
        // "  " is blank, so it is not kept; "a" moved to the front once.
        assert_eq!(h, vec!["c\td\\e", "a", "b"]);
        let mut p = Vec::new();
        remember(&mut p, "con");
        remember(&mut p, "config");
        assert_eq!(p, vec!["config"]);
        let line = history_to_setting(&h);
        assert!(!line.contains('\n'));
        assert_eq!(history_from_setting(&line), h);
        let mut many = Vec::new();
        for i in 0..100 {
            remember(&mut many, &format!("q{i}"));
        }
        assert_eq!(many.len(), HISTORY);
        assert_eq!(many[0], "q99");
    }

    #[test]
    fn the_search_editor_text_reads_back_to_the_result_lines() {
        let hits = vec![hit(3, 1, 3, "run it"), hit(12, 5, 3, "fn run()")];
        let text = search_editor_text(
            "run",
            FindOptions {
                match_case: true,
                regex: true,
                ..Default::default()
            },
            "*.rs",
            "",
            &[
                ("src/a.rs".to_string(), hits),
                ("b.rs".to_string(), vec![hit(1, 1, 3, "run")]),
            ],
        );
        assert!(
            text.starts_with("# Query: run\n# Flags: CaseSensitive RegExp\n# Including: *.rs\n")
        );
        assert!(text.contains("src/a.rs:\n   3: run it\n  12: fn run()\n"));
        assert!(text.trim_end().ends_with("3 results - 2 files"));
        let lines: Vec<&str> = text.lines().collect();
        let at = |needle: &str| lines.iter().position(|l| l.contains(needle)).unwrap();
        assert_eq!(
            target_at_line(&text, at("fn run()")),
            Some(("src/a.rs".to_string(), 12))
        );
        assert_eq!(
            target_at_line(&text, at("   3: run it")),
            Some(("src/a.rs".to_string(), 3))
        );
        assert_eq!(
            target_at_line(
                &text,
                lines
                    .iter()
                    .rposition(|l| l.starts_with("  ") && l.contains("run"))
                    .unwrap()
            ),
            Some(("b.rs".to_string(), 1))
        );
        // Headings, flags and the totals lead nowhere.
        assert_eq!(target_at_line(&text, at("src/a.rs:")), None);
        assert_eq!(target_at_line(&text, 0), None);
        assert_eq!(target_at_line(&text, lines.len() - 1), None);
    }
}
