//! The find/replace bar over the code tabs (VS Code's find widget):
//! Ctrl+F finds as you type, Ctrl+H adds the replace row, F3 and Shift+F3
//! step through the matches, Esc closes the bar.

use super::*;
use ccl::extra::{CodeEdit, SearchOptions};
use ccl::stdctrls::{CheckBox, Label};

/// The controls of the bar.
#[derive(Default)]
pub struct FindBar {
    pub panel: Option<Handle<Panel>>,
    pub find: Option<Handle<ccl::searchbox::SearchBox>>,
    pub replace: Option<Handle<Edit>>,
    replace_row: Option<Handle<Panel>>,
    count: Option<Handle<Label>>,
    /// Match case, whole word, regular expression, preserve case, in
    /// selection.
    options: Vec<Handle<CheckBox>>,
    /// The queries searched for (Up and Down in the box walk them).
    history: Vec<String>,
    history_at: Option<usize>,
}

impl Ide {
    /// Builds the (hidden) bar at the top of `parent`, above the pages.
    pub fn build_find_bar(&mut self, app: &mut App, parent: ComponentId) {
        let me = self.me();
        let panel = app.create_control::<Panel>(Some(me), parent);
        {
            let p = &mut app[panel];
            p.set_bounds(0, 0, 600, 30);
            p.set_align(Align::Top);
            p.bevel_outer = BevelKind::None;
            p.set_visible(false);
        }
        // Each row: an edit on the left, buttons after it.
        let row = |app: &mut App, top: i32| {
            let r = app.create_control::<Panel>(Some(me), panel.id());
            let p = &mut app[r];
            p.set_bounds(0, top, 600, 28);
            p.set_align(Align::Top);
            p.bevel_outer = BevelKind::None;
            r
        };
        let find_row = row(app, 0);
        let replace_row = row(app, 30);
        app[replace_row].set_visible(false);
        let edit = |app: &mut App, parent: ComponentId, hint: &str| {
            let e = app.create_control::<Edit>(Some(me), parent);
            app[e].set_bounds(4, 3, 260, 22);
            app[e].set_text_hint(hint);
            e
        };
        let find = crate::designer::filterbox::filter_box(
            app,
            me,
            find_row.id(),
            "Find (Enter: next, Shift+Enter: previous, Esc: close)",
        );
        app[find].ctl.set_bounds(4, 3, 260, 22);
        let replace = edit(app, replace_row.id(), "Replace");
        app[replace].ctl.set_accessible_name("Replace with");
        app[find].ctl.set_accessible_name("Find");
        app[find].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.find_changed(app));
            });
        });
        macro_rules! bar_keys {
            ($is_find:expr) => {{
                let is_find: bool = $is_find;
                move |app, sender, a| {
                    let Some(key) = a.key else { return };
                    let back = a.shift.contains(ShiftKey::Shift);
                    let alt = a.shift.contains(ShiftKey::Alt);
                    if key == VirtualKey::RETURN
                        || key == VirtualKey::ESCAPE
                        || (is_find && matches!(key, VirtualKey::UP | VirtualKey::DOWN))
                    {
                        a.key = None;
                        let sid = sender.base().id();
                        app.defer_until_back(sid, move |app| {
                            app.with_taken_as::<Ide, _>(me, |app, ide| match key {
                                VirtualKey::ESCAPE => ide.close_find_bar(app),
                                VirtualKey::UP | VirtualKey::DOWN => {
                                    ide.find_history_step(app, key == VirtualKey::UP)
                                }
                                // Alt+Enter: a cursor on every match.
                                VirtualKey::RETURN if alt && is_find => ide.find_select_all(app),
                                _ if is_find => ide.find_step(app, !back),
                                _ => ide.replace_one(app),
                            });
                        });
                    }
                }
            }};
        }
        app[find].ctl.on_key_down.set(bar_keys!(true));
        app[replace].on_key_down.set(bar_keys!(false));
        // Cell-aligned (8 px) and 6 cells wide: the terminal's `▐X▌ ab` needs them.
        let mut x = 264;
        let mut options = Vec::new();
        for (caption, hint) in [
            ("Aa", "Match case"),
            ("ab", "Whole word"),
            (".*", "Regular expression"),
            ("AB", "Preserve case (when replacing)"),
            ("\u{2261}", "Find in selection"),
        ] {
            let c = app.create_control::<CheckBox>(Some(me), find_row.id());
            app[c].set_caption(caption);
            app[c].set_hint(hint);
            app[c].set_show_hint(true);
            // The caption ("Aa", ".*") means nothing to a screen reader.
            app[c].ctl.set_accessible_name(hint);
            app[c].set_bounds(x, 5, 48, 20);
            app[c].on_click.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.find_changed(app));
                });
            });
            options.push(c);
            x += 48;
        }
        use super::iconbar::{self, tool};
        let nav = iconbar::icon_bar(
            app,
            me,
            find_row.id(),
            "FindNav",
            vec![
                tool(
                    "prev",
                    "arrow-up",
                    "Previous Match",
                    "Shift+F3",
                    "select the previous match",
                ),
                tool(
                    "next",
                    "arrow-down",
                    "Next Match",
                    "F3",
                    "select the next match",
                ),
                tool("close", "x", "Close", "Esc", "close the find bar"),
            ],
        );
        nav.place(app, Rect::bounds(x + 2, 0, nav.width, 28));
        nav.on(app, "prev", move |app| {
            app.with_taken_as::<Ide, _>(me, |app, ide| ide.find_step(app, false));
        });
        nav.on(app, "next", move |app| {
            app.with_taken_as::<Ide, _>(me, |app, ide| ide.find_step(app, true));
        });
        nav.on(app, "close", move |app| {
            app.with_taken_as::<Ide, _>(me, |app, ide| ide.close_find_bar(app));
        });
        x += nav.width;
        let count = app.create_control::<Label>(Some(me), find_row.id());
        app[count].set_bounds(x + 8, 7, 140, 18);
        let rep = iconbar::icon_bar(
            app,
            me,
            replace_row.id(),
            "FindRep",
            vec![
                tool(
                    "one",
                    "replace",
                    "Replace",
                    "Enter",
                    "replace this match and select the next",
                ),
                tool(
                    "all",
                    "replace-all",
                    "Replace All",
                    "",
                    "replace every match in the file",
                ),
            ],
        );
        rep.place(app, Rect::bounds(266, 0, rep.width, 28));
        rep.on(app, "one", move |app| {
            app.with_taken_as::<Ide, _>(me, |app, ide| ide.replace_one(app));
        });
        rep.on(app, "all", move |app| {
            app.with_taken_as::<Ide, _>(me, |app, ide| ide.replace_every(app));
        });
        self.find_bar = FindBar {
            panel: Some(panel),
            find: Some(find),
            replace: Some(replace),
            replace_row: Some(replace_row),
            count: Some(count),
            options,
            history: Vec::new(),
            history_at: None,
        };
    }

    /// The find and replace boxes.
    pub fn find_bar_edits(&self) -> Option<(Handle<ccl::searchbox::SearchBox>, Handle<Edit>)> {
        Some((self.find_bar.find?, self.find_bar.replace?))
    }

    pub fn find_options(&self, app: &App) -> SearchOptions {
        let on = |i: usize| {
            self.find_bar
                .options
                .get(i)
                .is_some_and(|c| app[*c].checked())
        };
        SearchOptions {
            match_case: on(0),
            whole_word: on(1),
            regex: on(2),
            preserve_case: on(3),
        }
    }

    /// The range find in selection limits the search to: the selection when
    /// the option is on (it turns on by itself when the selection is
    /// several lines, as in VS Code).
    pub fn find_scope(&self, app: &App, editor: Handle<CodeEdit>) -> Option<ccl::extra::TextRange> {
        let on = self
            .find_bar
            .options
            .get(4)
            .is_some_and(|c| app[*c].checked());
        let e = &app[editor];
        if on {
            e.search_scope()
                .or_else(|| Some(e.selection()).filter(|r| r.start != r.end))
        } else {
            None
        }
    }

    /// Ctrl+F / Ctrl+H: shows the bar (with the replace row for Ctrl+H),
    /// seeded with the selection or the word at the caret.
    pub fn open_find_bar(&mut self, app: &mut App, replace: bool) {
        if !replace && self.bindings_find(app) {
            return;
        }
        let Some(editor) = self.active_editor(app) else {
            let key = self.shortcut_of(IdeCommand::FindInFiles);
            let hint = if key.key.is_some() {
                format!("{key} searches the whole project")
            } else {
                "Search > Find in Files searches the whole project".to_string()
            };
            self.set_status(app, format!("Find works in a code tab; {hint}."));
            return;
        };
        let (Some(panel), Some(find), Some(row)) = (
            self.find_bar.panel,
            self.find_bar.find,
            self.find_bar.replace_row,
        ) else {
            return;
        };
        let e = &app[editor];
        let seed = match e.selected_text() {
            t if !t.is_empty() && !t.contains('\n') => Some(t),
            t if t.is_empty() => e.word_range_at(e.caret()).map(|r| e.text_in(r)),
            _ => None,
        };
        // Several lines selected: search in them (the scope is the selection).
        let multi = e.selected_text().contains('\n');
        let scope = multi.then(|| e.selection());
        app[panel].set_height(if replace { 60 } else { 30 });
        app[row].set_visible(replace);
        app[panel].set_visible(true);
        if let Some(c) = self.find_bar.options.get(4).copied() {
            app[c].set_checked(multi);
        }
        app[editor].set_search_scope(scope);
        if let Some(t) = seed {
            app[find].set_text(t);
        }
        app.set_focus(find.id());
        // (Typing replaces the seed whatever the widgetset does with the focus.)
        app[find].select_all();
        self.find_changed(app);
    }

    pub fn close_find_bar(&mut self, app: &mut App) {
        if let Some(p) = self.find_bar.panel {
            app[p].set_visible(false);
        }
        for d in &self.docs {
            app[d.editor].clear_search();
        }
        if let Some(e) = self.active_editor(app) {
            app.set_focus(e.id());
        }
    }

    pub fn find_bar_visible(&self, app: &App) -> bool {
        self.find_bar.panel.is_some_and(|p| app[p].visible())
    }

    /// The query or an option changed: every match is highlighted and the
    /// first one from the caret selected, as VS Code finds as you type.
    pub fn find_changed(&mut self, app: &mut App) {
        let Some(editor) = self.active_editor(app) else {
            return;
        };
        let query = self
            .find_bar
            .find
            .map(|f| app[f].text().to_string())
            .unwrap_or_default();
        let opts = self.find_options(app);
        // Find in selection: the range is kept as long as the option is on.
        let scope = self.find_scope(app, editor);
        app[editor].set_search_scope(scope);
        let text = if query.is_empty() {
            app[editor].clear_search();
            String::new()
        } else {
            match app[editor].set_search(&query, opts) {
                Ok(0) => "No results".to_string(),
                Ok(_) => {
                    app[editor].find_next(true);
                    self.match_count_text(app, editor)
                }
                Err(e) => format!("Bad expression: {}", e.lines().last().unwrap_or_default()),
            }
        };
        if let Some(c) = self.find_bar.count {
            app[c].set_caption(text);
        }
    }

    pub fn match_count_text(&self, app: &App, editor: Handle<CodeEdit>) -> String {
        let e = &app[editor];
        match (e.current_match_index(), e.search_matches().len()) {
            (_, 0) => "No results".to_string(),
            (Some(i), n) => format!("{} of {n}", i + 1),
            (None, n) => format!("{n} matches"),
        }
    }

    /// F3 / Shift+F3 (and Enter in the bar): the next or previous match.
    pub fn find_step(&mut self, app: &mut App, forward: bool) {
        let Some(editor) = self.active_editor(app) else {
            return;
        };
        if let Some(q) = self.find_bar.find.map(|f| app[f].text().to_string()) {
            self.find_remember(&q);
        }
        let mut stepped = false;
        if !self.find_bar_visible(app) || app[editor].search_matches().is_empty() {
            // F3 with the bar closed searches for the last query again.
            if self.find_bar.find.is_some_and(|f| app[f].text().is_empty()) {
                self.open_find_bar(app, false);
                return;
            }
            self.find_changed(app);
            // That already selected the first match after the caret.
            stepped = forward && !app[editor].search_matches().is_empty();
        }
        if !stepped && !app[editor].find_next(forward) {
            self.set_status(app, "No matches.");
        }
        let text = self.match_count_text(app, editor);
        if let Some(c) = self.find_bar.count {
            app[c].set_caption(text);
        }
    }

    /// Alt+Enter in the find box: every match gets a cursor, and the bar
    /// closes (the editor has the focus to type in).
    pub fn find_select_all(&mut self, app: &mut App) {
        let Some(editor) = self.active_editor(app) else {
            return;
        };
        let n = app[editor].search_matches().len();
        if app[editor].select_all_matches() {
            self.set_status(app, format!("{n} cursors, one on each match."));
            app.set_focus(editor.id());
        } else {
            self.set_status(app, "No matches.");
        }
    }

    /// Up and Down in the find box: the queries searched before.
    pub fn find_history_step(&mut self, app: &mut App, older: bool) {
        let Some(find) = self.find_bar.find else {
            return;
        };
        let n = self.find_bar.history.len();
        if n == 0 {
            return;
        }
        let at = match (self.find_bar.history_at, older) {
            (None, true) => n - 1,
            (None, false) => return,
            (Some(i), true) => i.saturating_sub(1),
            (Some(i), false) if i + 1 < n => i + 1,
            (Some(_), false) => {
                self.find_bar.history_at = None;
                app[find].set_text("");
                self.find_changed(app);
                return;
            }
        };
        self.find_bar.history_at = Some(at);
        app[find].set_text(self.find_bar.history[at].clone());
        self.find_changed(app);
    }

    /// Remembers `query` for the history (the latest last, no repeats).
    pub fn find_remember(&mut self, query: &str) {
        if query.is_empty() {
            return;
        }
        let h = &mut self.find_bar.history;
        h.retain(|q| q != query);
        h.push(query.to_string());
        if h.len() > 30 {
            h.remove(0);
        }
        self.find_bar.history_at = None;
    }

    pub fn replace_one(&mut self, app: &mut App) {
        let Some(editor) = self.active_editor(app) else {
            return;
        };
        let with = self
            .find_bar
            .replace
            .map(|r| app[r].text().to_string())
            .unwrap_or_default();
        app.with_taken_as::<CodeEdit, _>(editor, |app, ed| ed.replace_current(app, &with));
        let text = self.match_count_text(app, editor);
        if let Some(c) = self.find_bar.count {
            app[c].set_caption(text);
        }
    }

    pub fn replace_every(&mut self, app: &mut App) {
        let Some(editor) = self.active_editor(app) else {
            return;
        };
        let with = self
            .find_bar
            .replace
            .map(|r| app[r].text().to_string())
            .unwrap_or_default();
        let n = app
            .with_taken_as::<CodeEdit, _>(editor, |app, ed| ed.replace_all(app, &with))
            .unwrap_or(0);
        self.set_status(app, format!("Replaced {n} occurrence(s)."));
        self.find_changed(app);
    }
}
