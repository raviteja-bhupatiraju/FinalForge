//! Everyday workflows on the terminal widgetset at 160 x 48: each is driven with the mouse and keys of a user and
//! the screen is checked for what a user would see.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ccl::prelude::*;
use ccl::widgetsets::tui::{HeadlessHandle, TuiWidgetset};
use final_forge::designer::ide::Ide;
use final_forge::designer::ide::features::{self, theme};

struct Ctx {
    app: App,
    ide: Handle<Ide>,
    term: HeadlessHandle,
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_dir(&src, &dst);
        } else {
            std::fs::copy(&src, &dst).unwrap();
        }
    }
}

/// A scratch copy of `samples/todo` (opening it leaves the repository clean).
fn sample_project(tag: &str) -> PathBuf {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/todo");
    let to = std::env::temp_dir()
        .join(format!("tui_sweep_{}_{tag}", std::process::id()))
        .join("todo");
    let _ = std::fs::remove_dir_all(&to);
    copy_dir(&from, &to);
    to
}

impl Ctx {
    /// The IDE at 160 x 48 with the sample project open and `src/main.rs` in a tab.
    fn open(tag: &str) -> Ctx {
        Ctx::open_at(tag, 160, 48)
    }
    fn open_at(tag: &str, cols: usize, rows: usize) -> Ctx {
        Ctx::open_with(tag, cols, rows, &[])
    }
    /// As `open_at`, with the extra empty-ish files `extra` in the project.
    fn open_with(tag: &str, cols: usize, rows: usize, extra: &[(&str, char)]) -> Ctx {
        features::set_extra_features(None);
        let (widgetset, term) = TuiWidgetset::headless(cols, rows);
        let mut app = App::new(Box::new(widgetset));
        // As `main` does before the window is made.
        theme::follow_terminal(&app);
        let ide = final_forge::open_ide(&mut app, None);
        app.show_form(ide);
        app.sync();
        let mut c = Ctx { app, ide, term };
        let dir = sample_project(tag);
        extra
            .iter()
            .for_each(|(name, _)| std::fs::write(dir.join(name), "x").unwrap());
        c.on_ide(|app, i| {
            i.open_project_dir(app, &dir);
        });
        c.command("edit src/main.rs");
        c
    }
    fn settle(&mut self) {
        for _ in 0..4 {
            self.app.process_messages();
            self.app.sync();
        }
    }
    fn on_ide(&mut self, f: impl FnOnce(&mut App, &mut Ide)) {
        let ide = self.ide;
        self.app.with_taken_as::<Ide, _>(ide, |app, i| f(app, i));
        self.settle();
    }
    fn command(&mut self, line: &str) {
        self.on_ide(|app, i| {
            i.command(app, line);
        });
    }
    /// Runs `line` (which opens a dialog with its own loop) and returns the screen while the dialog is open.
    fn modal_screen(&mut self, line: &str) -> String {
        let slot: Arc<Mutex<String>> = Arc::default();
        let (out, term) = (slot.clone(), self.term.clone());
        self.app
            .sender()
            .queue(move |_| *out.lock().unwrap() = term.screen());
        (0..3).for_each(|_| self.term.mouse_move(0, 0));
        (0..2).for_each(|_| self.term.key(VirtualKey::ESCAPE, ShiftState::empty()));
        self.command(line);
        for _ in 0..20 {
            if self.term.pending() == 0 {
                break;
            }
            self.settle();
        }
        let s = slot.lock().unwrap().clone();
        s
    }
    fn screen(&mut self) -> String {
        self.settle();
        self.term.screen()
    }
}

/// A dialog started from the IDE's own method (Tools > Options) shows the IDE dimmed behind it, not a blank screen.
#[test]
fn modal_dialog_keeps_the_ide_behind_it() {
    let mut c = Ctx::open("modal");
    let screen = c.modal_screen("exec Tools: Options");
    assert!(screen.contains("Options"), "{screen}");
    let top = screen.lines().next().unwrap_or("");
    assert!(
        top.contains("File") && top.contains("Help"),
        "menu bar behind the dialog:\n{screen}"
    );
    assert!(screen.contains("Projects"), "{screen}");
}

/// The visible splitters of the IDE and their screen rectangles (px, relative to the form).
fn splitters(c: &Ctx) -> Vec<(ComponentId, Rect)> {
    app_splitters(&c.app, c.ide.id())
}

fn app_splitters(app: &App, root: ComponentId) -> Vec<(ComponentId, Rect)> {
    app.descendants(root)
        .into_iter()
        .filter(|id| {
            app.control(*id)
                .is_some_and(|c| c.class_name() == "Splitter" && c.ctl().visible())
        })
        .filter_map(|id| Some((id, ccl::notifier::screen_rect_of(app, id)?)))
        .filter(|(_, r)| r.width() > 0 && r.height() > 0)
        // Not under another pane (a splitter of a tab that is not shown).
        .filter(|(id, r)| {
            app.control_at_pos(
                root,
                Point::new((r.left + r.right) / 2, (r.top + r.bottom) / 2),
            )
            .is_some_and(|(top, _)| top == *id)
        })
        .collect()
}

/// The cell a splitter is drawn in (its middle; the form's client starts below the menu bar).
fn cell_of(r: Rect) -> (i32, i32) {
    ((r.left + r.right) / 2 / 8, (r.top + r.bottom) / 2 / 24 + 1)
}

/// Every splitter can be grabbed on the line the terminal shows and dragged, as the mouse of a terminal reports it.
#[test]
fn splitters_drag_with_the_terminal_mouse() {
    let mut c = Ctx::open("split");
    c.command("exec Terminal: New Terminal");
    c.settle();
    let all = splitters(&c);
    assert!(all.len() >= 3, "splitters: {all:?}");
    let mut stuck = Vec::new();
    for (id, r) in all {
        let (col, row) = cell_of(r);
        let vertical = r.width() < r.height();
        let before = app_splitters(&c.app, c.ide.id())
            .into_iter()
            .find(|(i, _)| *i == id)
            .map(|(_, r)| r);
        let moved = [4, -4].into_iter().any(|d| {
            let (dc, dr) = if vertical { (d, 0) } else { (0, d) };
            c.term.mouse_down(col, row);
            c.settle();
            c.term.mouse_drag(col + dc, row + dr);
            c.settle();
            c.term.mouse_up(col + dc, row + dr);
            c.settle();
            app_splitters(&c.app, c.ide.id())
                .into_iter()
                .find(|(i, _)| *i == id)
                .map(|(_, r)| r)
                != before
        });
        if !moved {
            stuck.push(format!("{id:?} at {r:?} (cell {col},{row})"));
        }
    }
    assert!(
        stuck.is_empty(),
        "splitters that did not move: {stuck:?}\n{}",
        c.screen()
    );
}

/// View > Command Palette opens the command bar over the IDE and typing filters the commands.
#[test]
fn command_palette_stays_open_and_filters() {
    let mut c = Ctx::open("palette");
    c.command("exec View: Command Palette");
    c.term.type_text("build");
    while c.term.pending() > 0 {
        c.settle();
    }
    let s = c.screen();
    assert!(s.contains("Build"), "{s}");
    assert!(
        c.app.screen.forms().len() >= 3,
        "the bar is a window of its own"
    );
}

/// The find bar keeps the whole caption of each option (Aa, ab, .*, AB) beside its box.
#[test]
fn find_bar_options_are_whole() {
    let mut c = Ctx::open("find");
    c.term.ctrl('f');
    let s = c.screen();
    let row = s
        .lines()
        .find(|l| l.contains("Aa"))
        .unwrap_or_else(|| panic!("no find bar:\n{s}"));
    for want in ["Aa", "ab", ".*", "AB"] {
        assert!(row.contains(want), "{want} in {row:?}");
    }
}

/// On a terminal the IDE's own light panel colors (the breadcrumb bar, the terminal pane) follow its dark colors:
/// only the designed form is left white.
#[test]
fn ide_panels_follow_the_dark_terminal() {
    let mut c = Ctx::open("dark");
    c.command("exec Terminal: New Terminal");
    let grid = c.term.grid().expect("a frame");
    let light = |x: usize, y: usize| grid.at(x, y).bg.lum() > 200;
    // The designed form is the editor column's top part (down to the bottom pane); outside it and the bars, nothing is light.
    let bottom = (0..grid.rows)
        .find(|&y| c.term.row(y).contains("New Terminal") || c.term.row(y).contains("fish"))
        .unwrap_or_else(|| panic!("the terminal pane:\n{}", c.term.screen()));
    let stray: Vec<(usize, usize)> = (bottom..grid.rows - 2)
        .flat_map(|y| (0..grid.cols).map(move |x| (x, y)))
        .filter(|&(x, y)| light(x, y))
        .collect();
    assert!(
        stray.len() < 40,
        "{} light cells in the bottom pane, from {:?}",
        stray.len(),
        stray.first()
    );
}

/// The Problems pane's severity boxes show their whole captions with the counts.
#[test]
fn problems_filter_bar_is_whole() {
    let mut c = Ctx::open("problems");
    c.on_ide(|app, i| {
        i.show_pane(app, "problems");
    });
    let s = c.screen();
    let row = s
        .lines()
        .find(|l| l.contains("Errors"))
        .unwrap_or_else(|| panic!("{s}"));
    for want in ["Errors", "Warnings (0)", "Info (0)", "Hints (0)"] {
        assert!(row.contains(want), "{want} in {row:?}");
    }
}

/// Check boxes of one row look alike whatever cell their designed pixels start in.
#[test]
fn check_boxes_in_a_row_look_alike() {
    let mut c = Ctx::open("boxes");
    c.on_ide(|app, i| {
        i.show_pane(app, "problems");
    });
    let s = c.screen();
    let row = s
        .lines()
        .find(|l| l.contains("Errors"))
        .unwrap_or_else(|| panic!("{s}"));
    let row = row.split("Current file").next().unwrap_or(row);
    // (A pane beside the problems may have a check box on this line: the row starts at the first toggle.)
    let row = row.find('\u{2590}').map_or(row, |i| &row[i..]);
    let (toggles, glyphs) = (
        row.matches('\u{2590}').count(),
        row.matches(['\u{2610}', '\u{2611}']).count(),
    );
    assert!(
        toggles >= 4 && glyphs == 0,
        "{toggles} toggles and {glyphs} plain marks in {row:?}"
    );
}

/// Typing in the find box replaces the word the bar was opened on.
#[test]
fn typing_replaces_the_find_seed() {
    let mut c = Ctx::open("seed");
    let (col, row) = c.term.find("windows_subsystem").expect("line 7 of main.rs");
    c.term.click(col as i32 + 2, row as i32);
    c.settle();
    c.term.ctrl('f');
    c.settle();
    assert!(
        c.screen().contains("windows"),
        "the bar is seeded with the word at the caret"
    );
    c.term.type_text("fn");
    while c.term.pending() > 0 {
        c.settle();
    }
    let s = c.screen();
    assert!(!s.contains("windowsfn") && !s.contains("fnwindows"), "{s}");
}

/// The `ToolButton`s under `id` that a terminal would label with text, as `name (icon)`.
fn text_buttons(app: &App, id: ComponentId, out: &mut Vec<String>) {
    let Some(c) = app.control(id) else { return };
    if let Some(b) = app.get::<ToolButton>(id)
        && !b.icon_name().is_empty()
        && !b.has_cell_icon()
    {
        out.push(format!("{} ({})", app.debug_name(id), b.icon_name()));
    }
    for ch in c.ctl().children().to_vec() {
        text_buttons(app, ch, out);
    }
}

/// Every icon button of the IDE's tool bars, tool windows and find bar has a one-cell symbol, so none shows
/// a clipped caption or two letters of its hint (the Replace buttons keep their words).
#[test]
fn icon_buttons_have_symbols() {
    let mut c = Ctx::open("icons");
    c.term.ctrl('f');
    c.settle();
    let mut out = Vec::new();
    text_buttons(&c.app, c.app.main_form().unwrap(), &mut out);
    out.retain(|n| !n.starts_with("FindRep_"));
    assert!(out.is_empty(), "without a symbol: {out:?}");
}

/// Resting the pointer on an icon-only tool button shows its hint under it.
#[test]
fn icon_buttons_show_their_hint_on_hover() {
    let mut c = Ctx::open("hover");
    let (col, row) = c.term.find("▬").expect("the Open icon");
    c.term.mouse_move(col as i32, row as i32);
    let mut s = String::new();
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(150));
        c.app.idle();
        s = c.screen();
        if s.contains("Open... (Ctrl+O)") {
            return;
        }
    }
    panic!("no hint:\n{s}");
}

/// The chevron at the end of a full tool bar opens the buttons that did not fit, named by their hints.
#[test]
fn the_tool_bar_chevron_lists_the_hidden_buttons() {
    let mut c = Ctx::open_at("chevron", 100, 30);
    let bar = c.term.row(1);
    let col = bar.trim_end().chars().count() - 1;
    assert!(bar.trim_end().ends_with('>'), "{bar}");
    c.term.record();
    c.term.click(col as i32, 1);
    c.settle();
    let frames = c.term.recorded();
    assert!(
        frames.iter().any(|g| g.text().contains("Color theme")),
        "{}",
        c.term.screen()
    );
}

/// Every row of the Projects and Structure trees starts with its icon's symbol, then one space, then the label.
#[test]
fn tree_rows_show_their_icon_symbols() {
    let mut c = Ctx::open("tree_icons");
    let screen = c.screen();
    for row in [
        "® main.rs",
        "□ main_form.rfm",
        "Ç Cargo.toml",
        "▌ src",
        "© main_form.rs",
    ] {
        assert!(screen.contains(row), "{row}:\n{screen}");
    }
    assert!(
        screen
            .lines()
            .any(|l| l.contains("▬ TODO") || l.contains("▬ todo")),
        "the project root has the folder symbol:\n{screen}"
    );
}

/// Files of many kinds get the symbol of their kind in the Projects tree.
#[test]
fn tree_rows_tell_file_kinds_apart() {
    let mut c = Ctx::open_with("tree_kinds", 160, 48, &KIND_ROWS);
    let screen = c.screen();
    for (name, symbol) in KIND_ROWS {
        let row = format!("{symbol} {name}");
        assert!(screen.contains(&row), "{row}:\n{screen}");
    }
}

const KIND_ROWS: [(&str, char); 3] = [("a.py", 'P'), ("b.md", 'M'), ("c.json", '{')];

/// Each editor tab starts with the symbol of its file's kind.
#[test]
fn tabs_show_the_symbol_of_their_file_kind() {
    let mut c = Ctx::open_with("tab_kinds", 160, 48, &KIND_ROWS);
    ["a.py", "b.md", "c.json"]
        .iter()
        .for_each(|f| c.command(&format!("edit {f}")));
    let screen = c.screen();
    let strip = screen
        .lines()
        .find(|l| l.contains("main.rs") && l.contains("a.py") && l.contains("c.json"));
    let strip = strip.unwrap_or_else(|| panic!("no tab strip:\n{screen}"));
    for tab in ["\u{00AE} main.rs", "P a.py", "M b.md", "{ c.json"] {
        assert!(strip.contains(tab), "{tab}: {strip}");
    }
}

/// View > Toolbar hides the tool bar (its row goes to the editor), flips its check mark and is saved as a setting.
#[test]
fn toolbar_toggle_hides_the_row_and_persists() {
    use final_forge::designer::ide::features::appearance::{SET_TOOLBAR, TOOLBAR};
    let mut c = Ctx::open("toolbar_toggle");
    let state = |c: &mut Ctx| {
        let mut out = None;
        c.on_ide(|app, i| {
            let bar = i.toolbar.unwrap();
            let cmd = final_forge::designer::ide::IdeCommand::Ext(
                final_forge::designer::ide::features::ExtCommand(TOOLBAR),
            );
            out = Some((
                app[bar].ctl.visible(),
                i.command_checked(app, cmd),
                i.feature_setting(SET_TOOLBAR).map(String::from),
            ));
        });
        out.unwrap()
    };
    assert_eq!(state(&mut c), (true, true, None));
    c.command("exec Toolbar");
    assert_eq!(state(&mut c), (false, false, Some("false".into())));
    c.command("exec Toolbar");
    assert_eq!(state(&mut c), (true, true, None));
}

/// The icon names written as string literals on a line about icons or glyphs in `dir`'s sources, as `file: name`.
fn icon_literals(dir: &Path, known: &std::collections::HashSet<&str>, out: &mut Vec<String>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            icon_literals(&p, known, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            let src = std::fs::read_to_string(&p).unwrap_or_default();
            for line in src.lines().filter(|l| {
                let l = l.to_ascii_lowercase();
                (l.contains("icon") || l.contains("glyph")) && !l.trim_start().starts_with("//")
            }) {
                for lit in line.split('"').skip(1).step_by(2) {
                    let name = lit.split('|').next().unwrap_or(lit);
                    if known.contains(name) && ccl::comctrls::cell_icons::glyph(lit).is_none() {
                        out.push(format!(
                            "{}: {name}",
                            p.file_name().unwrap().to_string_lossy()
                        ));
                    }
                }
            }
        }
    }
}

/// Every Lucide icon the IDE code names (on a line about icons) has a one-cell symbol on a terminal, so none shows blank.
#[test]
fn every_icon_name_in_the_ide_has_a_terminal_symbol() {
    ccl::icons::register_all();
    let names = ccl::icons::names();
    let known: std::collections::HashSet<&str> = names.into_iter().collect();
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut missing = Vec::new();
    for c in std::fs::read_dir(&crates).unwrap().flatten() {
        let n = c.file_name().to_string_lossy().into_owned();
        if n.starts_with("forge-") || n == "final-forge" {
            icon_literals(&c.path().join("src"), &known, &mut missing);
        }
    }
    icon_literals(&crates.join("ccl/src/comctrls"), &known, &mut missing);
    missing.sort();
    missing.dedup();
    assert!(
        missing.is_empty(),
        "{} without a symbol:\n{}",
        missing.len(),
        missing.join("\n")
    );
}
