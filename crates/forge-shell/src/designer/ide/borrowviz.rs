//! The borrow visualization in the IDE: its toggles, the borrow-error explainer and the ownership view.
//!
//! The explainer puts a `?` marker on each line with a borrow-checker error rust-analyzer reported; clicking it (or
//! View > Explain Borrow Error at Caret) draws the error's story: the borrow region, rustc's related locations and the
//! conflicting use as range marks, and rows above with the explanation, a tip and jumps to the related locations.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;
use crate::borrowviz::codes::code_info;
use crate::borrowviz::facts::TypeFacts;
use crate::borrowviz::ownership::{
    BindingView, FnOwnership, Limits, Outcome, OwnKind, analyze_function, binding_at,
};
use crate::borrowviz::story::{BorrowStory, DiagInput, RelatedInput, build_story, explainable};
use crate::designer::workspace;
use crate::lsp::{CharPos, CharRange, DecodedTokens};
use ccl::extra::CodeEdit;
use ccl::extra::codeedit::{
    Decorations, GutterGlyph, GutterMark, MarkRole, MarkStyle, RangeMark, VirtualLine,
};
use ccl::extra::{DiagnosticSeverity, EditorDiagnostic, TextPos, TextRange};
use ccl::par::{Generation, spawn_ui};

/// The `?` markers on lines with an explainable error.
pub(crate) const BORROW_MARKERS_LAYER: &str = "borrow.markers";
/// The story being shown.
pub(crate) const BORROW_STORY_LAYER: &str = "borrow.story";

/// The ownership view's marks of the variable under the caret.
pub(crate) const OWNERSHIP_LAYER: &str = "borrow.ownership";
/// The last line of every ownership hover.
pub(crate) const APPROX_FOOTER: &str =
    "Approximate: from the syntax and rust-analyzer's types, not the borrow checker.";

/// The ownership view's scheduling and cache.
#[derive(Default)]
pub struct OwnershipState {
    /// Results of older jobs are dropped (a toggle or a newer job advanced it).
    pub generation: Generation,
    pub jobs_started: u64,
    /// Requests for the open Rust files' type facts (sent when the view is switched on).
    pub facts_asked: u64,
    /// The file, its version and the caret last seen: the analysis waits until they rest.
    pub seen: Option<(PathBuf, u64, TextPos)>,
    pub due: Option<Instant>,
    /// The last analysis: file, version, the function's range.
    pub cache: Option<(PathBuf, u64, TextRange, Arc<FnOwnership>)>,
}

/// The story being shown: its file and line, the diagnostic it explains (code, message), where its jump parts go.
pub struct OpenStory {
    pub path: PathBuf,
    pub line: usize,
    pub key: (String, String),
    pub targets: Vec<(PathBuf, TextPos)>,
}

/// The borrow visualization's state.
#[derive(Default)]
pub struct BorrowVizState {
    pub story: Option<OpenStory>,
    /// The story's marks are on screen (an edit hides them until the next diagnostics).
    pub story_drawn: bool,
    /// rust-analyzer's type facts of each open Rust file (only while the ownership view is on).
    pub facts: Vec<(PathBuf, TypeFacts)>,
    pub ownership: OwnershipState,
}

/// The marks of one binding; `confirmed(range)` names the compiler's code when an explainable error overlaps it.
pub fn ownership_decorations(
    view: &BindingView,
    confirmed: &dyn Fn(TextRange) -> Option<String>,
) -> Decorations {
    let marks = view
        .marks
        .iter()
        .map(|m| {
            let range = text_range(m.range);
            let (role, style, priority, note) = match m.kind {
                OwnKind::Live => (MarkRole::Live, MarkStyle::Dotted, 0, m.note.clone()),
                OwnKind::BorrowShared => {
                    (MarkRole::BorrowShared, MarkStyle::Solid, 1, m.note.clone())
                }
                OwnKind::BorrowMut => (MarkRole::BorrowMut, MarkStyle::Solid, 2, m.note.clone()),
                OwnKind::Moved => (MarkRole::Moved, MarkStyle::Solid, 3, m.note.clone()),
                OwnKind::PossibleConflict => match confirmed(range) {
                    Some(code) => (
                        MarkRole::Conflict,
                        MarkStyle::Wavy,
                        4,
                        format!(
                            "{} (the compiler reports {code} here)",
                            m.note.replacen("possible ", "", 1)
                        ),
                    ),
                    None => (MarkRole::Conflict, MarkStyle::Dotted, 4, m.note.clone()),
                },
            };
            RangeMark::new(range, role, style)
                .with_priority(priority)
                .with_hover(format!("{note}\n{APPROX_FOOTER}"))
        })
        .collect();
    Decorations {
        marks,
        ..Default::default()
    }
}

fn is_rust(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "rs")
}

fn overlaps(a: TextRange, b: TextRange) -> bool {
    a.start < b.end && b.start < a.end
}

fn char_range(r: TextRange) -> CharRange {
    CharRange::new(
        CharPos::new(r.start.line as u32, r.start.col as u32),
        CharPos::new(r.end.line as u32, r.end.col as u32),
    )
}

fn text_range(r: CharRange) -> TextRange {
    TextRange::new(
        TextPos::new(r.start.line as usize, r.start.col as usize),
        TextPos::new(r.end.line as usize, r.end.col as usize),
    )
}

/// A diagnostic as the story builder reads it.
pub fn diag_input(d: &EditorDiagnostic) -> DiagInput {
    DiagInput {
        code: d.code.clone(),
        is_error: d.severity == DiagnosticSeverity::Error,
        message: d.message.clone(),
        range: char_range(d.range),
        related: d
            .related
            .iter()
            .map(|r| RelatedInput {
                file: r.file.clone(),
                range: char_range(r.range),
                message: r.message.clone(),
            })
            .collect(),
    }
}

/// `r` inside a text of `line_count` lines (`None` when it starts past the end).
fn clamp(r: TextRange, line_count: usize, line_len: &dyn Fn(usize) -> usize) -> Option<TextRange> {
    if line_count == 0 || r.start.line >= line_count {
        return None;
    }
    let fit = |p: TextPos| {
        if p.line >= line_count {
            let last = line_count - 1;
            TextPos::new(last, line_len(last))
        } else {
            TextPos::new(p.line, p.col.min(line_len(p.line)))
        }
    };
    Some(TextRange::new(fit(r.start), fit(r.end)))
}

/// The fewest characters a story row is given (an editor not laid out yet has no width).
const MIN_STORY_ROOM: usize = 40;

/// `text` in rows of at most `room` characters, broken between words (a longer word is cut).
fn wrap_words(text: &str, room: usize) -> Vec<String> {
    let room = room.max(1);
    let mut rows: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let chars: Vec<char> = word.chars().collect();
        for piece in chars.chunks(room) {
            match rows.last_mut() {
                Some(r) if r.chars().count() + 1 + piece.len() <= room => {
                    r.push(' ');
                    r.extend(piece);
                }
                _ => rows.push(piece.iter().collect()),
            }
        }
    }
    rows
}

/// The story's parts in rows of at most `room` characters (` | ` between the parts of a row, as
/// [`VirtualLine::from_parts`] joins them): whole parts while they fit, a part longer than a row word-wrapped over
/// rows of its own, every piece keeping its tag.  A virtual line is one row that is never wrapped, so one long line
/// was cut at the editor's edge.
pub fn story_rows(parts: &[(String, u64)], room: usize) -> Vec<Vec<(String, u64)>> {
    let room = room.max(MIN_STORY_ROOM);
    let mut rows: Vec<Vec<(String, u64)>> = Vec::new();
    for (text, tag) in parts {
        let len = text.chars().count();
        match rows.last_mut() {
            Some(r)
                if r.iter().map(|(t, _)| t.chars().count() + 3).sum::<usize>() + len <= room =>
            {
                r.push((text.clone(), *tag))
            }
            _ => rows.extend(wrap_words(text, room).into_iter().map(|t| vec![(t, *tag)])),
        }
    }
    rows
}

/// The story's marks and its explanation rows above `primary_line` (at most `room` characters wide), and where each
/// jump part goes (part tag k+1 -> targets[k]); `path` is the file of `file: None` points.
pub fn story_decorations(
    story: &BorrowStory,
    primary_line: usize,
    path: &Path,
    line_count: usize,
    line_len: &dyn Fn(usize) -> usize,
    room: usize,
) -> (Decorations, Vec<(PathBuf, TextPos)>) {
    let mut marks = Vec::new();
    let var = story.var.clone().unwrap_or_default();
    if let Some(r) = story
        .region
        .and_then(|r| clamp(text_range(r), line_count, line_len))
    {
        let role = if story.code == "E0499" {
            MarkRole::BorrowMut
        } else {
            MarkRole::BorrowShared
        };
        marks.push(
            RangeMark::new(r, role, MarkStyle::Solid)
                .with_priority(1)
                .with_hover(format!(
                    "Borrow of `{var}`: from where it starts to its last use ({})",
                    story.code
                )),
        );
    }
    let mut parts = vec![(format!("{}. Tip: {}", story.explanation, story.tip), 0u64)];
    let mut targets = Vec::new();
    for p in &story.points {
        let r = text_range(p.range);
        let n = r.start.line + 1;
        let tag = targets.len() as u64 + 1;
        match &p.file {
            None => {
                if let Some(c) = clamp(r, line_count, line_len) {
                    marks.push(
                        RangeMark::new(c, MarkRole::Related, MarkStyle::Solid)
                            .with_priority(2)
                            .with_hover(p.label.clone()),
                    );
                }
                parts.push((format!("-> line {n}: {}", p.label), tag));
                targets.push((path.to_path_buf(), r.start));
            }
            Some(f) => {
                let name = f
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                parts.push((format!("-> {name}:{n}: {}", p.label), tag));
                targets.push((f.clone(), r.start));
            }
        }
    }
    if let Some(c) = clamp(text_range(story.conflict), line_count, line_len) {
        marks.push(
            RangeMark::new(c, MarkRole::Conflict, MarkStyle::Solid)
                .with_priority(3)
                .with_hover(story.explanation.clone()),
        );
    }
    let line = primary_line.min(line_count.saturating_sub(1));
    let d = Decorations {
        marks,
        virtual_lines: story_rows(&parts, room)
            .iter()
            .map(|row| VirtualLine::from_parts(line, row))
            .collect(),
        ..Default::default()
    };
    (d, targets)
}

impl Ide {
    /// Whether the borrow-error explainer is on (it is by default).
    pub fn borrow_explainer_on(&self) -> bool {
        !self.settings.no_borrow_explainer
    }

    /// Whether the ownership view is on (it is off by default).
    pub fn ownership_view_on(&self) -> bool {
        self.settings.ownership_view
    }

    /// Menu checks and tool buttons agree with the settings.
    pub fn show_borrow_toggles(&mut self, app: &mut App) {
        let (explainer, ownership) = (self.borrow_explainer_on(), self.ownership_view_on());
        self.set_toggle(app, IdeCommand::ToggleBorrowExplainer, explainer);
        self.set_toggle(app, IdeCommand::ToggleOwnershipView, ownership);
    }

    /// A toggle changed: the menu and buttons follow, then the feature starts or stops.
    pub fn borrow_viz_changed(&mut self, app: &mut App) {
        self.show_borrow_toggles(app);
        if !self.ownership_view_on() {
            self.clear_decoration_layer(app, OWNERSHIP_LAYER);
            self.borrow.facts = Vec::new();
            // Keep the counter: a job in flight compares its number with it.
            let generation = std::mem::take(&mut self.borrow.ownership.generation);
            generation.next();
            self.borrow.ownership = OwnershipState {
                generation,
                ..Default::default()
            };
        } else if self.borrow.facts.is_empty() {
            // Switched on: the open Rust files' facts are asked for now rather than at their next edit.
            let rust: Vec<PathBuf> = self
                .docs
                .iter()
                .map(|d| d.path.clone())
                .filter(|p| is_rust(p))
                .collect();
            for path in rust {
                self.borrow_request_facts(app, &path);
            }
        }
        if self.borrow_explainer_on() {
            for i in 0..self.docs.len() {
                self.borrow_diagnostics_applied(app, i);
            }
        } else {
            self.clear_decoration_layer(app, BORROW_MARKERS_LAYER);
            self.clear_decoration_layer(app, BORROW_STORY_LAYER);
            self.borrow.story = None;
            self.borrow.story_drawn = false;
        }
    }

    fn borrow_doc(&self, path: &Path) -> Option<usize> {
        self.docs
            .iter()
            .position(|d| workspace::same_path(&d.path, path))
    }

    /// The diagnostics of document `i` were set: its markers, and the open story drawn again (or dropped when its
    /// error is gone).
    pub fn borrow_diagnostics_applied(&mut self, app: &mut App, i: usize) {
        if !self.borrow_explainer_on() {
            return;
        }
        let Some(doc) = self.docs.get(i) else {
            return;
        };
        let (path, editor) = (doc.path.clone(), doc.editor);
        if !is_rust(&path) {
            return;
        }
        let diags: Vec<EditorDiagnostic> = app[editor].diagnostics().to_vec();
        let color = app[editor].effective_theme().error;
        // With unsaved edits rust-analyzer may republish the last check's errors at their old places: the story
        // waits for the check after the next save.
        let stale = app[editor].modified();
        let mut by_line: BTreeMap<usize, Vec<&EditorDiagnostic>> = BTreeMap::new();
        for d in diags.iter().filter(|d| explainable(&diag_input(d))) {
            by_line.entry(d.range.start.line).or_default().push(d);
        }
        let gutter = by_line
            .iter()
            .map(|(line, ds)| {
                let codes = ds
                    .iter()
                    .filter_map(|d| d.code.clone())
                    .collect::<Vec<_>>()
                    .join(", ");
                let first = ds[0].message.lines().next().unwrap_or("");
                GutterMark::new(*line, GutterGlyph::Char('?'), color)
                    .with_tooltip(format!("{codes}: {first} (click to see why)"))
            })
            .collect();
        self.set_decorations(
            app,
            &path,
            BORROW_MARKERS_LAYER,
            Decorations {
                gutter,
                ..Default::default()
            },
        );
        let Some(key) = self
            .borrow
            .story
            .as_ref()
            .filter(|s| workspace::same_path(&s.path, &path))
            .map(|s| s.key.clone())
        else {
            return;
        };
        if stale {
            return;
        }
        let same = diags.iter().find(|d| {
            (d.code.clone().unwrap_or_default(), d.message.clone()) == key
                && explainable(&diag_input(d))
        });
        match same.cloned() {
            Some(d) => self.draw_story(app, &path, editor, &d),
            None => {
                self.set_decorations(app, &path, BORROW_STORY_LAYER, Decorations::default());
                self.borrow.story = None;
                self.borrow.story_drawn = false;
            }
        }
    }

    fn draw_story(
        &mut self,
        app: &mut App,
        path: &Path,
        editor: Handle<CodeEdit>,
        d: &EditorDiagnostic,
    ) {
        let Some(story) = build_story(&diag_input(d)) else {
            return;
        };
        let lens: Vec<usize> = {
            let e = &app[editor];
            (0..e.line_count())
                .map(|l| e.line_text(l).chars().count())
                .collect()
        };
        let room =
            app[editor].virtual_line_room(d.range.start.line.min(lens.len().saturating_sub(1)));
        let (deco, targets) = story_decorations(
            &story,
            d.range.start.line,
            path,
            lens.len(),
            &|l| lens.get(l).copied().unwrap_or(0),
            room,
        );
        self.set_decorations(app, path, BORROW_STORY_LAYER, deco);
        self.borrow.story = Some(OpenStory {
            path: path.to_path_buf(),
            line: d.range.start.line,
            key: (d.code.clone().unwrap_or_default(), d.message.clone()),
            targets,
        });
        self.borrow.story_drawn = true;
    }

    /// A marker was clicked: the story of `line`'s first explainable error, or closed when it is the one shown.
    pub fn toggle_borrow_story(&mut self, app: &mut App, path: &Path, line: usize) {
        if !self.borrow_explainer_on() {
            return;
        }
        let shown = self
            .borrow
            .story
            .as_ref()
            .is_some_and(|s| workspace::same_path(&s.path, path) && s.line == line);
        if shown && self.borrow.story_drawn {
            self.set_decorations(app, path, BORROW_STORY_LAYER, Decorations::default());
            self.borrow.story = None;
            self.borrow.story_drawn = false;
            return;
        }
        let Some(i) = self.borrow_doc(path) else {
            return;
        };
        let editor = self.docs[i].editor;
        if app[editor].modified() {
            self.set_status(
                app,
                "Save the file to see why: the borrow check runs on save.",
            );
            return;
        }
        let mut on_line: Vec<EditorDiagnostic> = app[editor]
            .diagnostics()
            .iter()
            .filter(|d| d.range.start.line == line && explainable(&diag_input(d)))
            .cloned()
            .collect();
        on_line.sort_by_key(|d| d.range.start.col);
        let Some(d) = on_line.into_iter().next() else {
            return;
        };
        if let Some(old) = self.borrow.story.take() {
            self.set_decorations(app, &old.path, BORROW_STORY_LAYER, Decorations::default());
        }
        self.draw_story(app, path, editor, &d);
    }

    /// View > Explain Borrow Error at Caret.
    pub fn explain_borrow_error_at_caret(&mut self, app: &mut App) {
        let Some(editor) = self.active_editor(app) else {
            return;
        };
        let Some(path) = self
            .docs
            .iter()
            .find(|d| d.editor == editor)
            .map(|d| d.path.clone())
        else {
            return;
        };
        let line = app[editor].caret().line;
        let has = app[editor]
            .diagnostics()
            .iter()
            .any(|d| d.range.start.line == line && explainable(&diag_input(d)));
        if !has || !self.borrow_explainer_on() {
            self.set_status(app, "No borrow-checker error on this line.");
            return;
        }
        self.toggle_borrow_story(app, &path, line);
    }

    /// A part of the story's line was clicked: part k jumps to its related location (part 0 is the explanation).
    pub fn borrow_story_clicked(&mut self, app: &mut App, _path: &Path, tag: u64) {
        let Some(k) = (tag as usize).checked_sub(1) else {
            return;
        };
        let Some((file, at)) = self
            .borrow
            .story
            .as_ref()
            .and_then(|s| s.targets.get(k).cloned())
        else {
            return;
        };
        self.open_file(app, &file, Some(at));
    }

    /// The text of `path` changed: the story's marks go (they would no longer fit); the next diagnostics draw it again.
    pub fn borrow_file_edited(&mut self, app: &mut App, path: &Path) {
        let here = self
            .borrow
            .story
            .as_ref()
            .is_some_and(|s| workspace::same_path(&s.path, path));
        if here && self.borrow.story_drawn {
            self.set_decorations(app, path, BORROW_STORY_LAYER, Decorations::default());
            self.borrow.story_drawn = false;
        }
    }
}

impl Ide {
    fn ownership_settings(&self) -> (Limits, Duration) {
        let num = |k: &str, d: usize| {
            self.feature_setting(k)
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(d)
        };
        let limits = Limits {
            max_fn_lines: num("borrow.ownership.max_fn_lines", 300),
            max_file_bytes: num("borrow.ownership.max_file_kb", 512) * 1024,
        };
        (
            limits,
            Duration::from_millis(num("borrow.ownership.delay_ms", 400) as u64),
        )
    }

    fn active_rust_file(&self, app: &App) -> Option<(PathBuf, Handle<CodeEdit>)> {
        let editor = self.active_editor(app)?;
        let path = self
            .docs
            .iter()
            .find(|d| d.editor == editor)
            .map(|d| d.path.clone())?;
        is_rust(&path).then_some((path, editor))
    }

    /// Asks rust-analyzer (in the session already serving `path`, none is started) for its tokens and type hints.
    fn borrow_request_facts(&mut self, app: &mut App, path: &Path) {
        self.borrow.ownership.facts_asked += 1;
        match self.other_session(path) {
            None => self.request_decorations(app, path),
            Some(l) => {
                let running = self
                    .parked_index(path, l.id())
                    .is_some_and(|i| self.lsp_parked[i].client.is_some());
                if running {
                    self.with_session(app, l, path, |ide, app| ide.request_decorations(app, path));
                }
            }
        }
    }

    /// Changes the stored facts of the open Rust file `path` (only while the ownership view is on); new facts make
    /// the next idle analyze that file again (a job started with the old ones is stale).
    fn borrow_update_facts(&mut self, path: &Path, update: impl FnOnce(&mut TypeFacts)) {
        if !self.ownership_view_on() || !is_rust(path) || self.borrow_doc(path).is_none() {
            return;
        }
        let docs = &self.docs;
        self.borrow
            .facts
            .retain(|(p, _)| docs.iter().any(|d| workspace::same_path(&d.path, p)));
        let i = match self
            .borrow
            .facts
            .iter()
            .position(|(p, _)| workspace::same_path(p, path))
        {
            Some(i) => i,
            None => {
                self.borrow
                    .facts
                    .push((path.to_path_buf(), TypeFacts::default()));
                self.borrow.facts.len() - 1
            }
        };
        let old = self.borrow.facts[i].1.clone();
        update(&mut self.borrow.facts[i].1);
        if self.borrow.facts[i].1 == old {
            return;
        }
        let own = &mut self.borrow.ownership;
        if own
            .cache
            .as_ref()
            .is_some_and(|(p, ..)| workspace::same_path(p, path))
        {
            own.cache = None;
        }
        if own
            .seen
            .as_ref()
            .is_some_and(|(p, ..)| workspace::same_path(p, path))
        {
            own.seen = None;
            own.generation.next();
        }
    }

    /// rust-analyzer's semantic tokens of `path` (kept only while the ownership view is on).
    pub fn borrow_capture_tokens(&mut self, path: &Path, tokens: &DecodedTokens) {
        let tokens = TypeFacts::from_tokens(tokens).tokens;
        self.borrow_update_facts(path, |f| f.tokens = tokens);
    }

    /// rust-analyzer's type hints of `path` (kept only while the ownership view is on; an empty set replaces the last).
    pub fn borrow_capture_type_hints(&mut self, path: &Path, hints: Vec<(TextPos, String)>) {
        let type_hints = hints
            .into_iter()
            .map(|(p, h)| (CharPos::new(p.line as u32, p.col as u32), h))
            .collect();
        self.borrow_update_facts(path, |f| f.type_hints = type_hints);
    }

    /// The IDE is idle: once the caret rested, the function around it is analyzed in the background (or the cached
    /// analysis of that function is used) and the variable under the caret is marked.
    pub fn ownership_idle(&mut self, app: &mut App) {
        if !self.ownership_view_on() {
            return;
        }
        let Some((path, editor)) = self.active_rust_file(app) else {
            return;
        };
        let (version, caret) = (app[editor].version(), app[editor].caret());
        let (limits, delay) = self.ownership_settings();
        let now = (path.clone(), version, caret);
        if self.borrow.ownership.seen.as_ref() != Some(&now) {
            if let Some((p, v, _)) = self.borrow.ownership.seen.clone()
                && (!workspace::same_path(&p, &path) || v != version)
            {
                self.set_decorations(app, &p, OWNERSHIP_LAYER, Decorations::default());
                self.borrow.ownership.cache = None;
            }
            self.borrow.ownership.seen = Some(now);
            self.borrow.ownership.due = Some(Instant::now() + delay);
            return;
        }
        match self.borrow.ownership.due {
            Some(due) if Instant::now() >= due => self.borrow.ownership.due = None,
            _ => return,
        }
        if let Some((p, v, range, f)) = self.borrow.ownership.cache.clone()
            && workspace::same_path(&p, &path)
            && v == version
            && range.start <= caret
            && caret <= range.end
        {
            self.render_ownership(app, &path, editor, &f, caret);
            return;
        }
        let text = app[editor].text();
        if text.len() > limits.max_file_bytes {
            self.set_decorations(app, &path, OWNERSHIP_LAYER, Decorations::default());
            let msg = format!(
                "Ownership view skipped: the file has {} KB (limit {}; setting borrow.ownership.max_file_kb).",
                text.len() / 1024,
                limits.max_file_bytes / 1024
            );
            self.set_status(app, msg);
            return;
        }
        let generation = self.borrow.ownership.generation.next();
        self.borrow.ownership.jobs_started += 1;
        let facts = self
            .borrow
            .facts
            .iter()
            .find(|(p, _)| workspace::same_path(p, &path))
            .map(|(_, f)| f.clone())
            .unwrap_or_default();
        let at = CharPos::new(caret.line as u32, caret.col as u32);
        let me = self.me();
        spawn_ui(
            app,
            "ownership-view",
            move || analyze_function(&text, at, &facts, limits),
            move |app, outcome| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.ownership_result(app, generation, path, version, caret, outcome)
                });
            },
        );
    }

    /// A background analysis finished: shown unless it is stale (a newer job, the view off, another file or version).
    pub fn ownership_result(
        &mut self,
        app: &mut App,
        generation: u64,
        path: PathBuf,
        version: u64,
        caret: TextPos,
        outcome: Outcome,
    ) {
        if !self.borrow.ownership.generation.is_current(generation) || !self.ownership_view_on() {
            return;
        }
        let Some((active, editor)) = self.active_rust_file(app) else {
            return;
        };
        if !workspace::same_path(&active, &path) || app[editor].version() != version {
            return;
        }
        match outcome {
            Outcome::NotInFunction => {
                self.set_decorations(app, &path, OWNERSHIP_LAYER, Decorations::default())
            }
            Outcome::TooLarge { what, size, limit } => {
                self.set_decorations(app, &path, OWNERSHIP_LAYER, Decorations::default());
                let (size, limit, unit, key) = if what == "file" {
                    (size / 1024, limit / 1024, "KB", "file_kb")
                } else {
                    (size, limit, "lines", "fn_lines")
                };
                self.set_status(
                    app,
                    format!("Ownership view skipped: the {what} has {size} {unit} (limit {limit}; setting borrow.ownership.max_{key})."),
                );
            }
            Outcome::Analyzed(f) => {
                let range = text_range(f.fn_range);
                let f = Arc::new(f);
                self.borrow.ownership.cache = Some((path.clone(), version, range, f.clone()));
                self.render_ownership(app, &path, editor, &f, caret);
            }
        }
    }

    fn render_ownership(
        &mut self,
        app: &mut App,
        path: &Path,
        editor: Handle<CodeEdit>,
        f: &FnOwnership,
        caret: TextPos,
    ) {
        let at = CharPos::new(caret.line as u32, caret.col as u32);
        let Some(b) = binding_at(f, at) else {
            self.set_decorations(app, path, OWNERSHIP_LAYER, Decorations::default());
            return;
        };
        let diags: Vec<EditorDiagnostic> = app[editor].diagnostics().to_vec();
        let confirmed = |r: TextRange| {
            diags
                .iter()
                .find(|d| {
                    d.severity == DiagnosticSeverity::Error
                        && d.code.as_deref().and_then(code_info).is_some()
                        && overlaps(d.range, r)
                })
                .and_then(|d| d.code.clone())
        };
        let deco = ownership_decorations(b, &confirmed);
        let name = b.name.clone();
        self.set_decorations(app, path, OWNERSHIP_LAYER, deco);
        self.set_status(app, format!("Ownership of `{name}` (approximate)"));
    }

    /// The text of `path` changed: the ownership marks go (they would no longer fit).
    pub fn ownership_file_edited(&mut self, app: &mut App, path: &Path) {
        if self.decorations_of(app, path, OWNERSHIP_LAYER).is_some() {
            self.set_decorations(app, path, OWNERSHIP_LAYER, Decorations::default());
        }
    }
}
