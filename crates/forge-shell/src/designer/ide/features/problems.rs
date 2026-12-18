//! The Problems window as a tree: every diagnostic of the project grouped
//! by file, errors first, with severity toggles (their counts on them), a
//! text filter, "current file only", and a context menu with the language
//! server's quick fixes for the problem, Copy, and Explain (Rust's error
//! index for `E0xxx` codes).  Build messages (any language's compiler,
//! `lang/diagnostics.rs`) join the server's diagnostics, without
//! duplicates, so Nim and Zig projects get a Problems list from their
//! builds too.
//!
//! It replaces the built-in flat Problems list (whose tab it hides).

use super::*;
use crate::designer::workspace;
use crate::nav::{self as navl, SeverityFilter};
use ccl::extra::TextPos;
use ccl::stdctrls::{CheckBox, Label};

pub const PAGE: &str = "problems";
pub const SHOW: &str = "Problems.Show";
pub const QUICK_FIX: &str = "Problems.QuickFix";
pub const NEXT: &str = "Problems.Next";
pub const PREVIOUS: &str = "Problems.Previous";

const FILTER_SETTING: &str = "problems.severity";
const GLYPHS: [&str; 4] = ["\u{2716}", "\u{26A0}", "\u{2139}", "\u{00B7}"];
const NAMES: [&str; 4] = ["Errors", "Warnings", "Info", "Hints"];

#[derive(Default)]
pub struct ProblemsFeature {
    tree: Option<Handle<TreeView>>,
    checks: Vec<Handle<CheckBox>>,
    only_file: Option<Handle<CheckBox>>,
    filter: Option<Handle<ccl::searchbox::SearchBox>>,
    note: Option<Handle<Label>>,
    /// 'No problems' with a check, over the (empty) list.
    empty: Option<Handle<ccl::emptystate::EmptyState>>,
    severity: SeverityFilter,
    /// The rows: problems by tree node data.
    rows: Vec<lsp::Problem>,
    /// What the tree was made from: the problems generation, the build
    /// messages, the filter.
    seen: Option<(u64, usize, bool, String)>,
    /// The last problem stepped to (Alt+F8).
    cursor: Option<usize>,
    /// The context menu's "Restore Suppressed Problem": enabled only on a suppressed problem.
    restore_item: Option<Handle<MenuItem>>,
}

impl IdeFeature for ProblemsFeature {
    fn id(&self) -> &'static str {
        "problems"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(SHOW, "&Problems")
                .menu("&View/Tool &Windows")
                .group(10)
                .key("Shift+Ctrl+M"),
            CommandSpec::new(NEXT, "Next &Problem")
                .menu("&Search")
                .group(3)
                .key("Alt+F8"),
            CommandSpec::new(PREVIOUS, "Previous Pro&blem")
                .menu("&Search")
                .group(3)
                .key("Shift+Alt+F8"),
            CommandSpec::new(QUICK_FIX, "Problems: Quick Fix the Selected Problem"),
        ]
    }

    fn pages(&self) -> Vec<PageSpec> {
        vec![PageSpec {
            id: PAGE,
            caption: "Problems",
            place: PagePlace::Bottom,
        }]
    }

    fn page_mode(&self, _page: &PageSpec) -> PaneMode {
        PaneMode::Always
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        let me = ide.component_id();
        // This page takes the built-in flat list's place.
        if let Some(old) = ide.problems_page.and_then(|p| app.get_mut::<TabSheet>(p)) {
            old.set_tab_visible(false);
        }
        // Put it where the old one was (after Messages).
        if let (Some(pages), Some(sheet), Some(old)) =
            (ide.bottom_pages, ide.page(PAGE), ide.problems_page)
        {
            app.with_taken_as::<PageControl, _>(pages, |app, pc| {
                if let Some(at) = pc.pages(app).iter().position(|p| *p == old) {
                    pc.move_page(app, sheet.id(), at + 1);
                }
            });
        }
        let Some(sheet) = ide.page(PAGE) else { return };
        let bar = app.create_control::<Panel>(Some(me), sheet.id());
        {
            let p = &mut app[bar];
            p.ctl.set_bounds(0, 0, 600, 26);
            p.ctl.set_align(Align::Top);
            p.bevel_outer = BevelKind::None;
        }
        self.severity = SeverityFilter::default();
        let mut x = 6;
        // Each is as wide as its text ("Warnings (12)" is the longest), so no check box covers the next.
        const WIDTHS: [i32; 4] = [96, 124, 84, 88];
        // (A terminal's cells are wider than the designed widths: a box takes at least its caption and its mark.)
        let fit = |app: &App, caption: &str, designed: i32| {
            designed.max(app.metrics().text_width(caption, &Font::default()) + 40)
        };
        let widths: Vec<i32> = NAMES
            .iter()
            .enumerate()
            .map(|(i, n)| fit(app, &format!("{} {n} (99)", GLYPHS[i]), WIDTHS[i]))
            .collect();
        let only_w = fit(app, "Current file", 112);
        for (i, name) in NAMES.iter().enumerate() {
            let c = app.create_control::<CheckBox>(Some(me), bar.id());
            app[c].set_caption(format!("{} {name}", GLYPHS[i]));
            app[c].set_checked(self.severity.shows(i as u8));
            app[c].ctl.set_bounds(x, 4, widths[i], 18);
            app[c]
                .ctl
                .set_hint(format!("Show the {}", name.to_lowercase()));
            app[c].ctl.set_show_hint(true);
            app[c].ctl.on_click.set(move |app, sender, _| {
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    with_feature::<ProblemsFeature, _>(app, me, |f, ide, app| {
                        f.filters_changed(ide, app)
                    });
                });
            });
            x += widths[i] + 4;
            self.checks.push(c);
        }
        let only = app.create_control::<CheckBox>(Some(me), bar.id());
        app[only].set_caption("Current file");
        app[only].ctl.set_bounds(x + 4, 4, only_w, 18);
        app[only]
            .ctl
            .set_hint("Show only the problems of the file in the editor");
        app[only].ctl.set_show_hint(true);
        app[only].ctl.on_click.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<ProblemsFeature, _>(app, me, |f, ide, app| {
                    f.filters_changed(ide, app)
                });
            });
        });
        let filter =
            crate::designer::filterbox::filter_box(app, me, bar.id(), "Filter (text, code, file)");
        app[filter].ctl.set_bounds(x + only_w + 12, 2, 220, 22);
        app[filter].on_change.set(move |app, sender, _| {
            let sid = sender.base().id();
            app.defer_until_back(sid, move |app| {
                with_feature::<ProblemsFeature, _>(app, me, |f, ide, app| {
                    f.filters_changed(ide, app)
                });
            });
        });
        // A narrow pane: what does not fit goes (the filter box takes what is left, and goes when
        // nothing is), instead of painting over the next control or running off the pane.
        let (only_id, filter_id, only_left, filter_left) =
            (only.id(), filter.id(), x + 4, x + only_w + 12);
        app[bar].ctl.on_resize.add(move |app, sender, _| {
            let w = sender.downcast_ref::<Panel>().map_or(0, |p| p.ctl.width());
            let only_fits = w >= crate::a11y::scale::px(only_left + only_w + 4);
            if let Some(c) = app.control_mut(only_id) {
                c.ctl_mut().set_visible(only_fits);
            }
            let from = if only_fits { filter_left } else { only_left };
            let room = w - crate::a11y::scale::px(from) - 6;
            if let Some(f) = app.get_mut::<ccl::searchbox::SearchBox>(filter_id) {
                f.ctl.set_left(crate::a11y::scale::px(from));
                f.ctl.set_visible(room >= 60);
                f.ctl.set_width(room.clamp(60, 260));
            }
        });
        let note = app.create_control::<Label>(Some(me), sheet.id());
        app[note].set_align(Align::Bottom);
        app[note].set_caption("");
        let tree = app.create_control::<TreeView>(Some(me), sheet.id());
        app[tree].set_align(Align::Client);
        app[tree].set_read_only(true);
        app[tree].set_border_style(BorderStyle::None);
        let open = move |app: &mut App, sid: ComponentId| {
            app.defer_until_back(sid, move |app| {
                with_feature::<ProblemsFeature, _>(app, me, |f, ide, app| {
                    f.open_selected(ide, app)
                });
            });
        };
        app[tree]
            .on_dbl_click
            .set(move |app, sender, _| open(app, sender.base().id()));
        app[tree].on_key_down.set(move |app, sender, a| {
            if a.key == Some(VirtualKey::RETURN) {
                a.key = None;
                open(app, sender.base().id());
            }
        });
        // The context menu: the problem's fixes and more.
        let popup = app.create::<PopupMenu>(Some(me));
        for (caption, what) in [
            ("&Quick Fix...\tAlt+Enter", 0),
            ("&Go to Problem\tEnter", 1),
            ("&Copy", 2),
            ("&Explain the Error Code or Lint", 3),
            ("Copy &All", 4),
            ("Fix with &AI", 5),
            ("Ignore All of This C&ode", 6),
            ("Ignore This Code in This &File", 7),
            ("Ignore This &Line", 8),
            ("&Restore Suppressed Problem", 9),
            ("Show &Suppressed Problems", 10),
        ] {
            let mi = app.create_menu_item(Some(me), popup.id(), caption);
            if what == 9 {
                self.restore_item = Some(mi);
            }
            app[mi].on_click.set(move |app, _, _| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    ide.with_feature::<ProblemsFeature, _>(app, |f, ide, app| {
                        f.menu(ide, app, what)
                    });
                });
            });
        }
        app[tree].popup_menu = Some(popup.id());
        app[popup].on_popup.set(move |app, _, _| {
            app.with_taken_as::<Ide, _>(me, |app, ide| {
                ide.with_feature::<ProblemsFeature, _>(app, |f, ide, app| f.update_menu(ide, app));
            });
        });
        // Alt+Enter in the tree fixes the selected problem.
        app[tree].on_key_down.add(move |app, sender, a| {
            if a.key == Some(VirtualKey::RETURN) && a.shift.contains(ShiftKey::Alt) {
                a.key = None;
                let sid = sender.base().id();
                app.defer_until_back(sid, move |app| {
                    with_feature::<ProblemsFeature, _>(app, me, |f, ide, app| f.menu(ide, app, 0));
                });
            }
        });
        self.tree = Some(tree);
        self.only_file = Some(only);
        self.filter = Some(filter);
        self.note = Some(note);
        let empty =
            empty_state::empty_state(app, me, sheet.id(), "circle-check", "No problems", None);
        app[empty].ctl.set_visible(false);
        self.empty = Some(empty);
        self.rebuild(ide, app);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            SHOW => {
                ide.show_page(app, PAGE);
                if let Some(t) = self.tree {
                    app.set_focus(t.id());
                }
            }
            QUICK_FIX => self.menu(ide, app, 0),
            NEXT | PREVIOUS => self.step(ide, app, cmd == NEXT),
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        let key = self.key(ide, app);
        if self.seen.as_ref() != Some(&key) {
            self.rebuild(ide, app);
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::SettingsChanged | IdeEvent::BuildFinished { .. } => self.rebuild(ide, app),
            IdeEvent::ActiveFileChanged(_) if self.only_file.is_some_and(|c| app[c].checked()) => {
                self.rebuild(ide, app)
            }
            _ => {}
        }
    }
}

impl ProblemsFeature {
    fn key(&self, ide: &Ide, app: &App) -> (u64, usize, bool, String) {
        let only = self.only_file.is_some_and(|c| app[c].checked());
        let active = if only {
            ide.active_path(app)
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        } else {
            String::new()
        };
        (
            ide.problems_generation()
                .wrapping_add(inspect::revision(ide))
                .wrapping_add(manifest_lint::revision(ide)),
            ide.build_messages.len() + usize::from(ide.building),
            only,
            active,
        )
    }

    fn filters_changed(&mut self, ide: &mut Ide, app: &mut App) {
        for (i, c) in self.checks.iter().enumerate() {
            self.severity.0[i] = app[*c].checked();
        }
        ide.settings
            .features
            .set(FILTER_SETTING, self.severity.to_setting());
        self.rebuild(ide, app);
    }

    /// Every problem: the servers' and the build's (not both for one).
    fn all_problems(ide: &Ide) -> (Vec<lsp::Problem>, Vec<lsp::Problem>) {
        let mut all = ide.problem_list();
        for m in ide.build_messages.iter().flatten() {
            let Some(file) = &m.file else { continue };
            let level = m.level.split('[').next().unwrap_or("").to_ascii_lowercase();
            let rank = match level.as_str() {
                "error" => 0,
                "warning" => 1,
                "note" | "help" | "info" => 2,
                _ => continue,
            };
            let pos = TextPos::new(m.line.saturating_sub(1), m.column.saturating_sub(1));
            let first = m.text.lines().next().unwrap_or_default().to_string();
            if all.iter().any(|p| {
                workspace::same_path(&p.path, file)
                    && p.pos.line == pos.line
                    && (p.message.starts_with(&first)
                        || first.starts_with(p.message.lines().next().unwrap_or_default()))
            }) {
                continue;
            }
            let code = m
                .level
                .split_once('[')
                .map(|(_, c)| c.trim_end_matches(']').to_string());
            all.push(lsp::Problem {
                path: file.clone(),
                pos,
                rank,
                message: m.text.clone(),
                code,
                source: "build".into(),
                lsp: None,
                detail: None,
            });
        }
        all.extend(manifest_lint::problems(ide));
        // The whole-project analysis' findings (features/inspect.rs), then the suppressed ones apart.
        for a in inspect::analysis_problems(ide) {
            let first = a.message.lines().next().unwrap_or_default().to_string();
            if !all.iter().any(|p| {
                workspace::same_path(&p.path, &a.path)
                    && p.pos.line == a.pos.line
                    && (p.message.starts_with(&first)
                        || first.starts_with(p.message.lines().next().unwrap_or_default()))
            }) {
                all.push(a);
            }
        }
        inspect::partition(ide, all)
    }

    fn rebuild(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(tree) = self.tree else { return };
        if let Some(s) = ide.feature_setting(FILTER_SETTING) {
            self.severity = SeverityFilter::from_setting(s);
            for (i, c) in self.checks.iter().enumerate() {
                if app[*c].checked() != self.severity.0[i] {
                    app[*c].set_checked(self.severity.0[i]);
                }
            }
        }
        self.seen = Some(self.key(ide, app));
        let (all, suppressed) = Self::all_problems(ide);
        let counts = navl::count_ranks(all.iter().map(|p| p.rank));
        for (i, c) in self.checks.iter().enumerate() {
            app[*c].set_caption(format!("{} {} ({})", GLYPHS[i], NAMES[i], counts[i]));
        }
        // The status bar's counter (it follows the model, not the filters).
        ide.set_problem_counts(app, counts[0], counts[1]);
        let only = self.only_file.is_some_and(|c| app[c].checked());
        let active = ide.active_path(app);
        let text = self
            .filter
            .map(|f| app[f].text().trim().to_lowercase())
            .unwrap_or_default();
        let root = ide.project_root.clone().unwrap_or_default();
        // Several roots: `root name/relative path`, so the same file name in two roots is told apart.
        let rel = |p: &Path| {
            ide.root_qualified(p).unwrap_or_else(|| {
                if root.as_os_str().is_empty() {
                    p.display().to_string()
                } else {
                    workspace::relative(&root, p)
                }
            })
        };
        let mut shown: Vec<lsp::Problem> = all
            .into_iter()
            .filter(|p| self.severity.shows(p.rank))
            .filter(|p| {
                !only
                    || active
                        .as_deref()
                        .is_some_and(|a| workspace::same_path(a, &p.path))
            })
            .filter(|p| {
                text.is_empty()
                    || p.message.to_lowercase().contains(&text)
                    || p.code
                        .as_deref()
                        .is_some_and(|c| c.to_lowercase().contains(&text))
                    || rel(&p.path).to_lowercase().contains(&text)
            })
            .collect();
        shown.sort_by(|a, b| {
            a.path
                .cmp(&b.path)
                .then(a.rank.cmp(&b.rank))
                .then(a.pos.cmp(&b.pos))
        });
        let groups = navl::group_by_file(&shown, |p| p.path.as_path(), None);
        // Files with errors first.
        let mut groups = groups;
        groups.sort_by_key(|g| g.items.iter().map(|p| p.rank).min().unwrap_or(9));
        let expanded: Vec<String> = Vec::new();
        let _ = expanded;
        self.rows.clear();
        let t = &mut app[tree];
        let top = t.top_index();
        t.items_mut().clear();
        for g in &groups {
            let c = navl::count_ranks(g.items.iter().map(|p| p.rank));
            let mut parts: Vec<String> = Vec::new();
            for (i, n) in c.iter().enumerate().take(3) {
                if *n > 0 {
                    parts.push(format!("{n} {}", GLYPHS[i]));
                }
            }
            let f = t
                .items_mut()
                .add(None, format!("{}   {}", rel(&g.path), parts.join("  ")));
            if let Some(n) = t.items_mut().get_mut(f) {
                n.expanded = true;
                n.bold = true;
                n.data = self.rows.len() as u64;
            }
            self.rows.push(g.items[0].clone());
            for p in &g.items {
                let code = p
                    .code
                    .as_deref()
                    .map(|c| format!("{c}  "))
                    .unwrap_or_default();
                let first = p.message.lines().next().unwrap_or_default();
                let row = t.items_mut().add(
                    Some(f),
                    format!(
                        "{}  {}:{}   {code}{first}   [{}]",
                        GLYPHS[p.rank as usize],
                        p.pos.line + 1,
                        p.pos.col + 1,
                        p.source
                    ),
                );
                if let Some(n) = t.items_mut().get_mut(row) {
                    n.data = self.rows.len() as u64;
                }
                self.rows.push(p.clone());
            }
        }
        // Suppressed problems (features/inspect.rs): a collapsed node, when asked for.
        let listing = inspect::show_suppressed(ide) && !suppressed.is_empty();
        if listing {
            let mut hidden = suppressed.clone();
            hidden.sort_by(|a, b| a.path.cmp(&b.path).then(a.pos.cmp(&b.pos)));
            let head = t
                .items_mut()
                .add(None, format!("Suppressed ({})", hidden.len()));
            if let Some(n) = t.items_mut().get_mut(head) {
                n.expanded = false;
                n.bold = true;
                n.data = self.rows.len() as u64;
            }
            self.rows.push(hidden[0].clone());
            for p in &hidden {
                let code = p
                    .code
                    .as_deref()
                    .map(|c| format!("{c}  "))
                    .unwrap_or_default();
                let first = p.message.lines().next().unwrap_or_default();
                let row = t.items_mut().add(
                    Some(head),
                    format!(
                        "{}  {}:{}   {code}{first}   [{}]",
                        GLYPHS[p.rank as usize],
                        rel(&p.path),
                        p.pos.line + 1,
                        p.source
                    ),
                );
                if let Some(n) = t.items_mut().get_mut(row) {
                    n.data = self.rows.len() as u64;
                }
                self.rows.push(p.clone());
            }
        }
        t.set_top_index(top);
        let caption = if counts[0] + counts[1] == 0 {
            "Problems".to_string()
        } else {
            format!(
                "Problems ({} {} {} {})",
                counts[0], GLYPHS[0], counts[1], GLYPHS[1]
            )
        };
        if let Some(sheet) = ide.page(PAGE) {
            app[sheet].set_caption(caption);
        }
        let mut note = if shown.is_empty() {
            if counts.iter().sum::<usize>() == 0 {
                "  Errors and warnings show here after a save or a build (Ctrl+F9).".to_string()
            } else {
                "  No problem matches the filters above.".to_string()
            }
        } else {
            "  Enter: go to it.  Alt+Enter: quick fixes.  Alt+F8: next problem.".to_string()
        };
        if !suppressed.is_empty() {
            note.push_str(&format!(
                "  {} suppressed ({}).",
                suppressed.len(),
                if listing {
                    "listed below"
                } else {
                    "Problems: Show Suppressed Problems"
                }
            ));
        }
        if let Some(n) = self.note {
            app[n].set_caption(note);
        }
        // Nothing at all: the glyph and 'No problems' instead of an empty list.
        let none = counts.iter().sum::<usize>() == 0 && !listing;
        if let (Some(e), Some(t)) = (self.empty, self.tree)
            && app[e].ctl.visible() != none
        {
            app[e].ctl.set_visible(none);
            app[t].ctl.set_visible(!none);
        }
    }

    pub(super) fn selected(&self, app: &App) -> Option<lsp::Problem> {
        let t = self.tree?;
        let n = app[t].selected()?;
        let d = app[t].items().get(n)?.data as usize;
        self.rows.get(d).cloned()
    }

    /// Before the context menu shows: Restore applies only to a suppressed problem.
    fn update_menu(&mut self, ide: &Ide, app: &mut App) {
        let on = self
            .selected(app)
            .is_some_and(|p| inspect::is_suppressed(ide, &p));
        if let Some(mi) = self.restore_item {
            app[mi].set_enabled(on);
        }
    }

    /// Whether the context menu's Restore entry is enabled now (tests).
    pub(super) fn restore_enabled(&self, app: &App) -> bool {
        self.restore_item.is_some_and(|mi| app[mi].enabled())
    }

    fn open_selected(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(p) = self.selected(app) {
            open_problem(ide, app, &p);
        }
    }

    fn menu(&mut self, ide: &mut Ide, app: &mut App, what: usize) {
        if what == 10 {
            ide.execute(app, IdeCommand::Ext(ExtCommand(inspect::TOGGLE_SUPPRESSED)));
            return;
        }
        let Some(p) = self.selected(app) else {
            ide.set_status(app, "Select a problem first.");
            return;
        };
        match what {
            0 => {
                // The fix applies where the problem is.
                open_problem(ide, app, &p);
                ide.quick_fix_problem(app, &p);
            }
            1 => open_problem(ide, app, &p),
            2 => {
                let text = format!(
                    "{}({},{}): {}{}",
                    p.path.display(),
                    p.pos.line + 1,
                    p.pos.col + 1,
                    p.code
                        .as_deref()
                        .map(|c| format!("{c} "))
                        .unwrap_or_default(),
                    p.message
                );
                app.set_clipboard_text(&text);
            }
            // Error codes and lints (`clippy::needless_return`) have pages.
            3 => match p
                .lsp
                .as_ref()
                .and_then(|d| d.code_description.as_ref())
                .map(|cd| cd.href.as_str().to_string())
                .or_else(|| p.code.as_deref().and_then(crate::workflow::lint::docs_url))
            {
                Some(url) => {
                    if !ccl::utils::open_url(&url) {
                        ide.set_status(app, format!("Could not open {url}"));
                    }
                }
                None => ide.set_status(app, "This problem has no error code or lint to explain."),
            },
            // The AI assistant fixes it (features/assistant.rs).
            5 => ide.assistant_fix_problem(app, &p.path, p.pos.line, &p.message, p.code.as_deref()),
            6 => inspect::ignore_problem(ide, app, &p, inspect::Scope::Code),
            7 => inspect::ignore_problem(ide, app, &p, inspect::Scope::CodeInFile),
            8 => inspect::ignore_problem(ide, app, &p, inspect::Scope::Line),
            9 if !inspect::is_suppressed(ide, &p) => {
                ide.set_status(app, "This problem is not suppressed.")
            }
            9 => inspect::restore_problem(ide, app, &p),
            _ => {
                let all: Vec<String> = self
                    .rows
                    .iter()
                    .map(|p| {
                        format!(
                            "{}({},{}): {}",
                            p.path.display(),
                            p.pos.line + 1,
                            p.pos.col + 1,
                            p.message.lines().next().unwrap_or_default()
                        )
                    })
                    .collect();
                let mut all = all;
                all.dedup();
                app.set_clipboard_text(&all.join("\n"));
            }
        }
    }

    /// Alt+F8 / Shift+Alt+F8: the next or previous problem (errors and warnings
    /// shown), opened.
    fn step(&mut self, ide: &mut Ide, app: &mut App, forward: bool) {
        // Rows of problems (not the file rows): every second entry a file
        // row can repeat; take the distinct problems in tree order.
        let mut list: Vec<usize> = Vec::new();
        let mut last: Option<(PathBuf, TextPos, String)> = None;
        for (i, p) in self.rows.iter().enumerate() {
            let k = (p.path.clone(), p.pos, p.message.clone());
            if last.as_ref() == Some(&k) {
                list.pop();
            }
            list.push(i);
            last = Some(k);
        }
        if list.is_empty() {
            ide.set_status(app, "No problems.");
            return;
        }
        let at = self.cursor.and_then(|c| list.iter().position(|i| *i == c));
        let next = match (at, forward) {
            (None, true) => 0,
            (None, false) => list.len() - 1,
            (Some(a), true) => (a + 1) % list.len(),
            (Some(a), false) => (a + list.len() - 1) % list.len(),
        };
        self.cursor = Some(list[next]);
        let p = self.rows[list[next]].clone();
        if let Some(t) = self.tree
            && let Some(n) = app[t].items().find_data(list[next] as u64)
        {
            app[t].set_selected(Some(n));
        }
        open_problem(ide, app, &p);
        ide.set_status(
            app,
            format!(
                "{} {}",
                GLYPHS[p.rank as usize],
                p.message.lines().next().unwrap_or_default()
            ),
        );
    }
}

pub fn open_problem(ide: &mut Ide, app: &mut App, p: &lsp::Problem) {
    let from = ide.current_location(app);
    ide.open_file(app, &p.path, Some(p.pos));
    if let Some(f) = from {
        ide.push_location(f);
    }
}

impl Ide {
    /// Selects the first Problems row whose text contains `text` (tests); whether there was one.
    pub fn select_problem_row(&mut self, app: &mut App, text: &str) -> bool {
        let Some(t) = self.feature::<ProblemsFeature>().and_then(|f| f.tree) else {
            return false;
        };
        let found = app[t]
            .items()
            .iter_depth_first()
            .find(|(n, _)| {
                app[t]
                    .items()
                    .get(*n)
                    .is_some_and(|n| n.text.contains(text))
            })
            .map(|(n, _)| n);
        if found.is_some() {
            app[t].set_selected(found);
        }
        found.is_some()
    }

    /// What the Problems context menu's Restore entry is when the menu opens on the selected row (tests).
    pub fn problem_restore_enabled(&mut self, app: &mut App) -> bool {
        self.with_feature::<ProblemsFeature, _>(app, |f, ide, app| {
            f.update_menu(ide, app);
            f.restore_enabled(app)
        })
        .unwrap_or(false)
    }

    /// The Problems window's note line (tests).
    pub fn problem_note(&self, app: &App) -> String {
        self.feature::<ProblemsFeature>()
            .and_then(|f| f.note)
            .map(|n| app[n].caption().to_string())
            .unwrap_or_default()
    }

    /// The Problems tree's rows (tests).
    pub fn problem_rows(&self, app: &App) -> Vec<String> {
        let Some(t) = self.feature::<ProblemsFeature>().and_then(|f| f.tree) else {
            return Vec::new();
        };
        app[t]
            .items()
            .iter_depth_first()
            .filter_map(|(n, d)| {
                app[t]
                    .items()
                    .get(n)
                    .map(|n| format!("{}{}", "  ".repeat(d), n.text))
            })
            .collect()
    }
}
