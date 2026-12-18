//! Files the way VS Code treats them: the status bar says how the open file
//! is indented, encoded and ended, and a click changes it (indent with
//! tabs or spaces, detect or convert the indentation, reopen or save with
//! another encoding, LF or CRLF, the language mode); text can be tidied on
//! save (trailing blanks, the final line break); files save by themselves
//! (after a delay, or when the editor loses focus); closed editors come
//! back (Ctrl+Shift+T), and the editor tabs have a menu (close the others,
//! copy the path, show the file in the file manager).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use super::super::code::quick_pick_dialog;
use super::*;
use crate::designer::ide::notifications::Severity;
use crate::designer::textfile::{self, Eol, Indent};
use ccl::extra::{CodeEdit, CodeLanguage};
use ccl::types::EnumValue;

pub(in crate::designer::ide) const SET_AUTO_SAVE: &str = "files.auto_save";
pub(in crate::designer::ide) const SET_AUTO_SAVE_DELAY: &str = "files.auto_save_delay";
pub(in crate::designer::ide) const SET_TRIM: &str = "files.trim_trailing_whitespace";
pub(in crate::designer::ide) const SET_FINAL: &str = "files.insert_final_newline";
pub(in crate::designer::ide) const SET_TRIM_FINAL: &str = "files.trim_final_newlines";
/// `false` turns the restoring of the last project and its tabs off.
const SET_RESTORE: &str = "files.restore_session";
/// `session.<project hash>`: the project's open tabs.
const SESSION: &str = "session.";

const ST_INDENT: &str = "files.indent";
const ST_ENCODING: &str = "files.encoding";
const ST_EOL: &str = "files.eol";
/// The "EditorConfig" panel: the file's `.editorconfig` properties in its tooltip, a click opens the file.
pub(in crate::designer::ide) const ST_EC: &str = "files.editorconfig";

/// How long a modified file waits before it saves itself, unless the
/// setting says another.
const DEFAULT_DELAY_MS: u64 = 1000;
/// Closed editors kept for Reopen Closed Editor.
const CLOSED_KEPT: usize = 20;

/// Which of `items` (the index), with a filter box.
pub fn quick_pick(
    app: &mut App,
    title: &str,
    items: &[String],
    _current: Option<usize>,
) -> Option<usize> {
    quick_pick_dialog(app, title, "Type to filter", items.to_vec(), false)
}

const AUTO_SAVE: &str = "&File/Save Be&havior/A&uto Save";
const SAVE_OPTIONS: &str = "&File/Save Be&havior/Tid&y on Save";
const GROUPS: &str = "&View/Editor &Groups";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("Files.ReopenClosed", "File: Reopen Closed Editor"),
    CommandSpec::new("Files.AutoSaveOff", "O&ff")
        .menu(AUTO_SAVE)
        .group(10)
        .check(),
    CommandSpec::new("Files.AutoSaveAfterDelay", "After &Delay")
        .menu(AUTO_SAVE)
        .group(10)
        .check(),
    CommandSpec::new("Files.AutoSaveOnFocus", "On &Focus Change")
        .menu(AUTO_SAVE)
        .group(10)
        .check(),
    CommandSpec::new("Files.TrimOnSave", "&Trim Trailing Whitespace")
        .menu(SAVE_OPTIONS)
        .group(10)
        .check(),
    CommandSpec::new("Files.FinalNewlineOnSave", "&Insert Final Newline")
        .menu(SAVE_OPTIONS)
        .group(10)
        .check(),
    CommandSpec::new("Files.TrimFinalNewlinesOnSave", "Trim &Final Newlines")
        .menu(SAVE_OPTIONS)
        .group(10)
        .check(),
    CommandSpec::new("Files.RestoreSession", "&Restore the Last Project on Start")
        .menu(SAVE_OPTIONS)
        .group(20)
        .check(),
    CommandSpec::new("Files.ChangeLanguage", "File: Change Language Mode..."),
    CommandSpec::new("Files.ChangeEol", "File: Change End of Line Sequence..."),
    CommandSpec::new("Files.ChangeEncoding", "File: Change File Encoding..."),
    CommandSpec::new("Files.ReopenWithEncoding", "File: Reopen with Encoding..."),
    CommandSpec::new("Files.SaveWithEncoding", "File: Save with Encoding..."),
    CommandSpec::new("Files.ChangeIndent", "Editor: Change Indentation..."),
    CommandSpec::new("Files.IndentSpaces", "Editor: Indent Using Spaces..."),
    CommandSpec::new("Files.IndentTabs", "Editor: Indent Using Tabs..."),
    CommandSpec::new("Files.TabSize", "Editor: Change Tab Display Size..."),
    CommandSpec::new(
        "Files.DetectIndent",
        "Editor: Detect Indentation from Content",
    ),
    CommandSpec::new(
        "Files.ConvertToSpaces",
        "Editor: Convert Indentation to Spaces",
    ),
    CommandSpec::new("Files.ConvertToTabs", "Editor: Convert Indentation to Tabs"),
    CommandSpec::new("Files.CloseOthers", "View: Close Other Editors"),
    CommandSpec::new("Files.CloseRight", "View: Close Editors to the Right"),
    CommandSpec::new("Files.CloseSaved", "View: Close Saved Editors"),
    CommandSpec::new("Files.SplitRight", "Split Editor &Right")
        .menu(GROUPS)
        .group(10),
    CommandSpec::new("Files.SplitDown", "Split Editor &Down")
        .menu(GROUPS)
        .group(10),
    CommandSpec::new("Files.MoveToNextGroup", "Move Editor to &Next Group")
        .menu(GROUPS)
        .group(20),
    CommandSpec::new(
        "Files.MoveToPreviousGroup",
        "Move Editor to &Previous Group",
    )
    .menu(GROUPS)
    .group(20),
    CommandSpec::new("Files.CodeBeside", "Show &Code Beside Designer")
        .menu("&View/Form &Designer")
        .group(60)
        .check(),
    CommandSpec::new("Files.FocusOtherGroup", "Focus Next &Group")
        .menu(GROUPS)
        .group(30),
    CommandSpec::new("Files.FocusPreviousGroup", "Focus Pre&vious Group")
        .menu(GROUPS)
        .group(30),
    CommandSpec::new("Files.EqualGroups", "&Equal Group Sizes")
        .menu(GROUPS)
        .group(40),
    CommandSpec::new("Files.JoinGroups", "&Join Groups")
        .menu(GROUPS)
        .group(40),
    CommandSpec::new("Files.CloseGroup", "&Close Group")
        .menu(GROUPS)
        .group(40),
    CommandSpec::new("Files.FocusGroup1", "View: Focus First Editor Group"),
    CommandSpec::new("Files.FocusGroup2", "View: Focus Second Editor Group"),
    CommandSpec::new("Files.FocusGroup3", "View: Focus Third Editor Group"),
    CommandSpec::new("Files.FocusGroup4", "View: Focus Fourth Editor Group"),
    CommandSpec::new("Files.PinTab", "View: Pin Editor"),
    CommandSpec::new("Files.UnpinTab", "View: Unpin Editor"),
    CommandSpec::new("Files.KeepOpen", "View: Keep Editor Open (not a preview)"),
    CommandSpec::new("Files.OpenSettingsFile", "Preferences: Open Settings File"),
    CommandSpec::new(
        "Files.OpenKeyboardShortcuts",
        "Preferences: Open Keyboard Shortcuts",
    ),
    CommandSpec::new("Files.CopyPath", "File: Copy Path of Active File"),
    CommandSpec::new(
        "Files.CopyRelativePath",
        "File: Copy Relative Path of Active File",
    ),
    CommandSpec::new("Files.Reveal", "File: Reveal Active File in File Manager"),
    CommandSpec::new(
        "Files.OpenEditorConfig",
        "File: Open the .editorconfig of the Active File",
    ),
];

#[derive(Default)]
pub struct FilesFeature {
    /// The files of closed editors, the latest last.
    closed: Vec<PathBuf>,
    /// Each modified file's text version and when it last changed (auto
    /// save after a delay).
    dirty: HashMap<PathBuf, (u64, Instant)>,
    /// The files Auto Save could not save, as they were then.
    not_saved: HashMap<PathBuf, SaveState>,
    /// The file that was active before the current one (auto save on
    /// focus change).
    previous: Option<PathBuf>,
    /// The IDE is closing: its tabs closing are not the user's.
    closing: bool,
    /// When the `.editorconfig` files of the file in front were last looked at.
    ec_checked: Option<Instant>,
}

impl IdeFeature for FilesFeature {
    fn id(&self) -> &'static str {
        "files"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![
            StatusSpec {
                id: ST_INDENT,
                width: 90,
            },
            StatusSpec {
                id: ST_ENCODING,
                width: 70,
            },
            StatusSpec {
                id: ST_EOL,
                width: 40,
            },
            StatusSpec {
                id: ST_EC,
                width: 20,
            },
        ]
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        self.update_checks(ide, app);
    }

    fn status_clicked(&mut self, ide: &mut Ide, app: &mut App, id: &str) {
        match id {
            ST_INDENT => self.execute(ide, app, "Files.ChangeIndent"),
            ST_ENCODING => self.execute(ide, app, "Files.ChangeEncoding"),
            ST_EOL => self.execute(ide, app, "Files.ChangeEol"),
            ST_EC => self.execute(ide, app, "Files.OpenEditorConfig"),
            _ => {}
        }
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            "Files.ReopenClosed" => self.reopen_closed(ide, app),
            "Files.OpenEditorConfig" => ide.ec_open_governing(app),
            "Files.AutoSaveOff" => self.set_auto_save(ide, app, ""),
            "Files.AutoSaveAfterDelay" => self.set_auto_save(ide, app, "afterDelay"),
            "Files.AutoSaveOnFocus" => self.set_auto_save(ide, app, "onFocusChange"),
            "Files.TrimOnSave" => self.toggle(ide, app, SET_TRIM, "Trim trailing whitespace on save"),
            "Files.FinalNewlineOnSave" => self.toggle(ide, app, SET_FINAL, "Insert a final newline on save"),
            "Files.TrimFinalNewlinesOnSave" => self.toggle(ide, app, SET_TRIM_FINAL, "Trim final newlines on save"),
            "Files.RestoreSession" => {
                let on = ide.restores_on_start();
                ide.set_feature_setting(app, SET_RESTORE, if on { "false" } else { "true" });
                self.update_checks(ide, app);
                ide.set_status(app, if on { "The last project is not reopened on start." } else { "The last project reopens on start." });
            }
            "Files.CloseOthers" | "Files.CloseRight" | "Files.CloseSaved" => self.close_group(ide, app, cmd),
            "Files.CodeBeside" => {
                let on = !ide.code_beside;
                ide.show_code_beside_designer(app, on);
                self.update_checks(ide, app);
            }
            "Files.SplitRight" | "Files.SplitDown" => match (ide.active_doc(app), ide.movable_active_page(app)) {
                (Some(i), _) => ide.split_editor(app, i, cmd == "Files.SplitDown"),
                (None, Some(page)) => ide.split_page_off(app, page, cmd == "Files.SplitDown"),
                _ => ide.set_status(app, "Open a code file first."),
            },
            "Files.MoveToNextGroup" | "Files.MoveToPreviousGroup" => match (ide.active_doc(app), ide.movable_active_page(app)) {
                (Some(i), _) => ide.move_doc_to_neighbour_group(app, i, cmd == "Files.MoveToNextGroup"),
                (None, Some(page)) => ide.move_page_to_neighbour_group(app, page, cmd == "Files.MoveToNextGroup"),
                _ => ide.set_status(app, "Open a code file first."),
            },
            "Files.JoinGroups" => ide.join_editor_groups(app),
            "Files.EqualGroups" => ide.equalize_groups(app),
            "Files.CloseGroup" => ide.close_editor_group(app),
            "Files.FocusOtherGroup" => ide.focus_group_step(app, 1),
            "Files.FocusPreviousGroup" => ide.focus_group_step(app, -1),
            "Files.FocusGroup1" => ide.focus_group(app, 1),
            "Files.FocusGroup2" => ide.focus_group(app, 2),
            "Files.FocusGroup3" => ide.focus_group(app, 3),
            "Files.FocusGroup4" => ide.focus_group(app, 4),
            "Files.PinTab" | "Files.UnpinTab" | "Files.KeepOpen" => {
                let Some(i) = ide.active_doc(app) else { return ide.set_status(app, "Open a code file first.") };
                match cmd {
                    "Files.KeepOpen" => ide.keep_doc_open(app, i),
                    _ => ide.set_doc_pinned(app, i, cmd == "Files.PinTab"),
                }
            }
            "Files.OpenSettingsFile" => match ide.settings_file.clone() {
                Some(p) if p.is_file() => {
                    ide.open_file(app, &p, None);
                }
                _ => ide.set_status(app, "The settings file is made when the first setting is saved (Tools > Options > OK)."),
            },
            "Files.OpenKeyboardShortcuts" => {
                super::super::options::set_start_page(Some("Key Mappings".into()));
                ide.execute(app, IdeCommand::Options);
                super::super::options::set_start_page(None);
            }
            "Files.CopyPath" | "Files.CopyRelativePath" => {
                let Some(path) = ide.active_path(app) else { return ide.set_status(app, "Open a file first.") };
                let text = if cmd == "Files.CopyPath" { path.display().to_string() } else { ide.project_root.as_deref().map_or_else(|| path.display().to_string(), |r| crate::designer::workspace::relative(r, &path)) };
                app.set_clipboard_text(&text);
                ide.set_status(app, format!("Copied {text}"));
            }
            "Files.Reveal" => match ide.active_path(app) {
                Some(p) => match reveal_in_file_manager(&p) {
                    Ok(()) => ide.set_status(app, format!("Showing {} in the file manager.", p.display())),
                    Err(e) => ide.set_status(app, format!("Could not open the file manager: {e}")),
                },
                None => ide.set_status(app, "Open a file first."),
            },
            _ => {
                // The rest act on the active code file.
                let Some(i) = ide.active_doc(app) else { return ide.set_status(app, "Open a code file first.") };
                self.document_command(ide, app, i, cmd);
            }
        }
        self.update_status(ide, app);
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        self.auto_save_after_delay(ide, app);
        // An .editorconfig of the file in front changed on disk: its properties apply again.
        if self
            .ec_checked
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(750))
        {
            self.ec_checked = Some(Instant::now());
            if let Some(i) = ide.active_doc(app) {
                ide.ec_recheck(app, i);
            }
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ActiveFileChanged(path) => {
                // Auto save on focus change: the file that lost the focus.
                if ide.feature_setting(SET_AUTO_SAVE) == Some("onFocusChange")
                    && let Some(prev) = self
                        .previous
                        .take()
                        .filter(|p| path.is_none_or(|n| n != p.as_path()))
                    && let Some(i) = ide.doc_index(&prev)
                    && app[ide.docs[i].editor].modified()
                {
                    self.auto_save(ide, app, i);
                }
                self.previous = path.map(Path::to_path_buf);
                if let Some(i) = ide.active_doc(app) {
                    ide.ec_recheck(app, i);
                }
                self.update_status(ide, app);
                // The tab in front is part of the session.
                if !self.closing {
                    save_session(ide, app);
                }
            }
            IdeEvent::FileOpened { .. } | IdeEvent::FileSaved(_) | IdeEvent::SettingsChanged => {
                // The setting changed, or an .editorconfig was saved: every open file again.
                match ev {
                    IdeEvent::SettingsChanged => ide.ec_apply_all(app),
                    IdeEvent::FileSaved(p)
                        if p.file_name()
                            .is_some_and(|n| n == crate::editorconfig::FILE_NAME) =>
                    {
                        ide.ec_apply_all(app)
                    }
                    _ => {}
                }
                self.update_status(ide, app);
                // Tools > Options changes the same settings as the File menu's checks.
                if matches!(ev, IdeEvent::SettingsChanged) {
                    self.update_checks(ide, app);
                }
                if matches!(ev, IdeEvent::FileOpened { .. }) {
                    save_session(ide, app);
                }
            }
            IdeEvent::Shutdown => {
                save_session(ide, app);
                self.closing = true;
            }
            IdeEvent::FileClosed(path) => {
                if !self.closing {
                    // The tab is still there when this arrives: the session
                    // is the others.
                    save_session_without(ide, app, path);
                }
                self.note_closed(path);
                self.dirty.remove(*path);
                self.not_saved.remove(*path);
            }
            // Another project: its closed editors are not this one's.
            IdeEvent::ProjectOpened(_) => self.closed.clear(),
            _ => {}
        }
    }
}

/// What decides whether a save can go another way than the last: the text's version, the file's
/// time, whether it is read-only, and whether the changed-on-disk bar is shown.
type SaveState = (u64, Option<SystemTime>, bool, bool);

fn save_state(ide: &Ide, app: &App, i: usize) -> SaveState {
    let d = &ide.docs[i];
    let meta = std::fs::metadata(&d.path).ok();
    (
        app[d.editor].version(),
        meta.as_ref().and_then(|m| m.modified().ok()),
        meta.is_some_and(|m| m.permissions().readonly()),
        d.disk_bar.is_some(),
    )
}

impl FilesFeature {
    fn update_checks(&self, ide: &mut Ide, app: &mut App) {
        let mode = ide.feature_setting(SET_AUTO_SAVE).unwrap_or("").to_string();
        for (id, on) in [
            ("Files.AutoSaveOff", mode.is_empty()),
            ("Files.AutoSaveAfterDelay", mode == "afterDelay"),
            ("Files.AutoSaveOnFocus", mode == "onFocusChange"),
        ] {
            ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(id)), on);
        }
        for (id, key) in [
            ("Files.TrimOnSave", SET_TRIM),
            ("Files.FinalNewlineOnSave", SET_FINAL),
            ("Files.TrimFinalNewlinesOnSave", SET_TRIM_FINAL),
        ] {
            let on = ide.feature_setting(key) == Some("true");
            ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(id)), on);
        }
        ide.set_command_checked(
            app,
            IdeCommand::Ext(ExtCommand("Files.CodeBeside")),
            ide.code_beside,
        );
        let restore = ide.restores_on_start();
        ide.set_command_checked(
            app,
            IdeCommand::Ext(ExtCommand("Files.RestoreSession")),
            restore,
        );
    }

    fn toggle(&self, ide: &mut Ide, app: &mut App, key: &str, what: &str) {
        let on = ide.feature_setting(key) != Some("true");
        ide.set_feature_setting(app, key, if on { "true" } else { "" });
        self.update_checks(ide, app);
        ide.set_status(app, format!("{what}: {}.", if on { "on" } else { "off" }));
    }

    fn set_auto_save(&mut self, ide: &mut Ide, app: &mut App, mode: &str) {
        ide.set_feature_setting(app, SET_AUTO_SAVE, mode);
        self.dirty.clear();
        self.update_checks(ide, app);
        let what = match mode {
            "afterDelay" => "after a delay",
            "onFocusChange" => "when the editor loses the focus",
            _ => "off",
        };
        ide.set_status(app, format!("Auto save: {what}."));
    }

    /// Saves each modified file once it has been still for the delay.
    fn auto_save_after_delay(&mut self, ide: &mut Ide, app: &mut App) {
        if ide.feature_setting(SET_AUTO_SAVE) != Some("afterDelay") {
            if !self.dirty.is_empty() {
                self.dirty.clear();
            }
            return;
        }
        let delay = Duration::from_millis(
            ide.feature_setting(SET_AUTO_SAVE_DELAY)
                .and_then(|v| v.parse().ok())
                .unwrap_or(DEFAULT_DELAY_MS)
                .max(200),
        );
        let now = Instant::now();
        let mut due = Vec::new();
        let mut live = Vec::new();
        for (i, d) in ide.docs.iter().enumerate() {
            let e = &app[d.editor];
            if !e.modified() {
                continue;
            }
            live.push(d.path.clone());
            let version = e.version();
            match self.dirty.get_mut(&d.path) {
                Some((v, t)) if *v == version => {
                    if now.duration_since(*t) >= delay {
                        due.push(i);
                    }
                }
                Some(entry) => *entry = (version, now),
                None => {
                    self.dirty.insert(d.path.clone(), (version, now));
                }
            }
        }
        self.dirty.retain(|p, _| live.contains(p));
        // From the last: saving does not change the indexes before it.
        for i in due.into_iter().rev() {
            // (A second tab of a file is saved with the first.)
            if i < ide.docs.len() && app[ide.docs[i].editor].modified() {
                self.auto_save(ide, app, i);
            }
        }
    }

    /// Saves document `i` without asking anything.  What cannot be saved like that is told once,
    /// and tried again when the text or the file is another.
    fn auto_save(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let path = ide.docs[i].path.clone();
        if self.not_saved.get(&path) == Some(&save_state(ide, app, i)) {
            return;
        }
        match ide.save_doc_quietly(app, i) {
            Ok(()) => {
                self.not_saved.remove(&path);
            }
            Err(why) => {
                self.not_saved.insert(path, save_state(ide, app, i));
                ide.set_status_as(
                    app,
                    Severity::Warning,
                    "Auto Save",
                    None,
                    format!("Not saved automatically: {why}"),
                );
            }
        }
    }

    /// `path`'s editor closed: Reopen Closed Editor can bring it back.
    fn note_closed(&mut self, path: &Path) {
        self.closed.retain(|p| p.as_path() != path);
        self.closed.push(path.to_path_buf());
        if self.closed.len() > CLOSED_KEPT {
            self.closed.remove(0);
        }
    }

    fn reopen_closed(&mut self, ide: &mut Ide, app: &mut App) {
        while let Some(p) = self.closed.pop() {
            if ide.doc_index(&p).is_none() && p.exists() {
                ide.open_file(app, &p, None);
                return;
            }
        }
        ide.set_status(app, "No closed editor to reopen.");
    }

    /// Close Others / to the Right / Saved, from the active tab.
    fn close_group(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        let Some(active) = ide.active_doc(app) else {
            return ide.set_status(app, "Open a code file first.");
        };
        let keep = ide.docs[active].path.clone();
        // The tab order, not the opening order.
        let order: Vec<ComponentId> = ide
            .editor_pages
            .map(|p| app[p].pages(app))
            .unwrap_or_default();
        let pos = |ide: &Ide, i: usize| {
            order
                .iter()
                .position(|id| *id == ide.docs[i].page.id())
                .unwrap_or(usize::MAX)
        };
        let here = pos(ide, active);
        let mut victims: Vec<PathBuf> = Vec::new();
        for i in 0..ide.docs.len() {
            let modified = app[ide.docs[i].editor].modified();
            let wanted = !ide.docs[i].pinned
                && match cmd {
                    "Files.CloseOthers" => i != active,
                    "Files.CloseRight" => pos(ide, i) > here,
                    _ => !modified,
                };
            if wanted {
                victims.push(ide.docs[i].path.clone());
            }
        }
        // One question for all the unsaved ones.
        if !ide.confirm_close_paths(app, &victims) {
            return;
        }
        for p in victims {
            if let Some(i) = ide.doc_index(&p) {
                if !ide.close_doc(app, i, false) {
                    // Cancel keeps the rest as they are.
                    break;
                }
                // This feature is busy running the command: it does not hear
                // the files closing.
                self.note_closed(&p);
            }
        }
        if let Some(i) = ide.doc_index(&keep) {
            let page = ide.docs[i].page.id();
            if let Some(pc) = ide.editor_pages {
                app.with_taken_as::<PageControl, _>(pc, |app, pc| pc.select_page(app, Some(page)));
            }
        }
    }

    /// The commands about the active file's own format.
    fn document_command(&mut self, ide: &mut Ide, app: &mut App, i: usize, cmd: &str) {
        match cmd {
            "Files.ChangeLanguage" => self.change_language(ide, app, i),
            "Files.ChangeEol" => {
                let items: Vec<String> = Eol::ALL
                    .iter()
                    .map(|e| {
                        format!(
                            "{}  ({})",
                            e.label(),
                            match e {
                                Eol::Lf => "\\n",
                                Eol::CrLf => "\\r\\n",
                                Eol::Cr => "\\r",
                            }
                        )
                    })
                    .collect();
                let current = Eol::ALL.iter().position(|e| *e == ide.docs[i].format.eol);
                if let Some(k) = quick_pick(app, "Select End of Line Sequence", &items, current) {
                    set_eol(ide, app, i, Eol::ALL[k]);
                }
            }
            "Files.ChangeEncoding" => {
                let items = vec![
                    "Reopen with Encoding".to_string(),
                    "Save with Encoding".to_string(),
                ];
                match quick_pick(app, "Select Action", &items, None) {
                    Some(0) => self.reopen_with_encoding(ide, app, i),
                    Some(_) => self.save_with_encoding(ide, app, i),
                    None => {}
                }
            }
            "Files.ReopenWithEncoding" => self.reopen_with_encoding(ide, app, i),
            "Files.SaveWithEncoding" => self.save_with_encoding(ide, app, i),
            "Files.ChangeIndent" => {
                let items: Vec<String> = [
                    "Indent Using Spaces",
                    "Indent Using Tabs",
                    "Change Tab Display Size",
                    "Detect Indentation from Content",
                    "Convert Indentation to Spaces",
                    "Convert Indentation to Tabs",
                ]
                .iter()
                .map(|s| s.to_string())
                .collect();
                let id = match quick_pick(app, "Select Action", &items, None) {
                    Some(0) => "Files.IndentSpaces",
                    Some(1) => "Files.IndentTabs",
                    Some(2) => "Files.TabSize",
                    Some(3) => "Files.DetectIndent",
                    Some(4) => "Files.ConvertToSpaces",
                    Some(_) => "Files.ConvertToTabs",
                    None => return,
                };
                self.document_command(ide, app, i, id);
            }
            "Files.IndentSpaces" => {
                if let Some(n) = pick_size(
                    app,
                    "Select Tab Size for Spaces",
                    ide.docs[i]
                        .indent
                        .map_or(4, |d| if d.tabs { 4 } else { d.size }),
                ) {
                    set_indent(
                        ide,
                        app,
                        i,
                        Indent {
                            tabs: false,
                            size: n,
                        },
                    );
                }
            }
            "Files.IndentTabs" => {
                let shown = app[ide.docs[i].editor].tab_width();
                if let Some(n) = pick_size(app, "Select Tab Display Size for Tabs", shown) {
                    set_indent(
                        ide,
                        app,
                        i,
                        Indent {
                            tabs: true,
                            size: n,
                        },
                    );
                }
            }
            "Files.TabSize" => {
                let cur = app[ide.docs[i].editor].tab_width();
                if let Some(n) = pick_size(app, "Select Tab Size", cur) {
                    let tabs = ide.docs[i].indent.is_some_and(|d| d.tabs);
                    set_indent(ide, app, i, Indent { tabs, size: n });
                }
            }
            "Files.DetectIndent" => {
                let text = app[ide.docs[i].editor].text();
                match textfile::detect_indent(&text) {
                    Some(d) => {
                        set_indent(ide, app, i, d);
                        let what = if d.tabs {
                            "tabs".to_string()
                        } else {
                            format!("{} spaces", d.size)
                        };
                        ide.set_status(app, format!("Indentation detected: {what}."));
                    }
                    None => ide.set_status(
                        app,
                        "The text has no indented lines: the indentation stays.",
                    ),
                }
            }
            "Files.ConvertToSpaces" | "Files.ConvertToTabs" => {
                let to_tabs = cmd == "Files.ConvertToTabs";
                let editor = ide.docs[i].editor;
                let size = app[editor].tab_width();
                let new = textfile::convert_indent(&app[editor].text(), to_tabs, size);
                app.with_taken_as::<CodeEdit, _>(editor, |app, ed| {
                    super::super::code::replace_text_undoably(ed, app, &new)
                });
                set_indent(
                    ide,
                    app,
                    i,
                    Indent {
                        tabs: to_tabs,
                        size,
                    },
                );
                ide.set_status(
                    app,
                    if to_tabs {
                        "Indentation converted to tabs."
                    } else {
                        "Indentation converted to spaces."
                    },
                );
            }
            _ => {}
        }
    }

    fn change_language(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let all = CodeLanguage::ALL;
        let items: Vec<String> = all.iter().map(|l| l.name().to_string()).collect();
        let editor = ide.docs[i].editor;
        let current = all.iter().position(|l| *l == app[editor].language());
        if let Some(k) = quick_pick(app, "Select Language Mode", &items, current) {
            app[editor].set_language(all[k]);
            ide.set_status(app, format!("Language mode: {}.", all[k].name()));
            ide.update_code_status(app);
        }
    }

    fn reopen_with_encoding(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let path = ide.docs[i].path.clone();
        if app[ide.docs[i].editor].modified() {
            let r = app.message_dlg("Final Forge", &format!("{} has unsaved changes: reopening it with another encoding discards them. Reopen anyway?", ide.docs[i].name()), MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]));
            if r != ModalResult::Yes {
                return;
            }
        }
        let items: Vec<String> = textfile::CHOICES
            .iter()
            .map(|(n, _)| n.to_string())
            .collect();
        let current = textfile::CHOICES
            .iter()
            .position(|(n, _)| *n == ide.docs[i].format.encoding_label());
        let Some(k) = quick_pick(app, "Select Encoding to Reopen with", &items, current) else {
            return;
        };
        let Some(enc) = textfile::encoding_named(textfile::CHOICES[k].0) else {
            return;
        };
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                return ide.set_status(app, format!("Could not read {}: {e}", path.display()));
            }
        };
        let d = textfile::decode_as(&bytes, enc);
        let editor = ide.docs[i].editor;
        app.with_taken_as::<CodeEdit, _>(editor, |app, ed| {
            super::super::code::replace_text_undoably(ed, app, &d.text)
        });
        app[editor].set_modified(false);
        ide.docs[i].format = d.format;
        ide.docs[i].lossy = d.lossy;
        ide.docs[i].mixed_eol = d.mixed_eol;
        // The encoding was chosen here; the file's own line end is the base again.
        ide.docs[i].ec.rebase_format(d.format);
        ide.ec_user_chose(i, false, false, true);
        ide.ec_apply_doc(app, i);
        ide.share_doc_state(i);
        ide.update_doc_caption(app, i);
        let note = if d.lossy {
            " Some bytes are not valid in it."
        } else {
            ""
        };
        ide.set_status(
            app,
            format!(
                "Reopened {} as {}.{note}",
                ide.docs[i].name(),
                d.format.encoding_label()
            ),
        );
    }

    fn save_with_encoding(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let items: Vec<String> = textfile::CHOICES
            .iter()
            .map(|(n, _)| n.to_string())
            .collect();
        let current = textfile::CHOICES
            .iter()
            .position(|(n, _)| *n == ide.docs[i].format.encoding_label());
        let Some(k) = quick_pick(app, "Select Encoding to Save with", &items, current) else {
            return;
        };
        let Some(enc) = textfile::encoding_named(textfile::CHOICES[k].0) else {
            return;
        };
        let (old_enc, old_bom, old_lossy) = (
            ide.docs[i].format.encoding,
            ide.docs[i].format.bom,
            ide.docs[i].lossy,
        );
        ide.docs[i].format.encoding = enc;
        ide.docs[i].format.bom = old_bom && enc == encoding_rs::UTF_8;
        ide.share_doc_state(i);
        // Characters the encoding cannot hold: say so before they go.
        let text = app[ide.docs[i].editor].text();
        let (_, _, unmappable) = enc.encode(&text);
        if unmappable && enc != encoding_rs::UTF_16LE && enc != encoding_rs::UTF_16BE {
            let r = app.message_dlg("Final Forge", &format!("{} cannot hold every character of this file: they would be written as numeric escapes. Save anyway?", textfile::label_of(enc, false)), MsgDlgType::Warning, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]));
            if r != ModalResult::Yes {
                ide.docs[i].format.encoding = old_enc;
                ide.docs[i].format.bom = old_bom;
                ide.share_doc_state(i);
                return;
            }
        }
        ide.docs[i].lossy = false;
        ide.share_doc_state(i);
        if !ide.save_doc(app, i) {
            ide.docs[i].format.encoding = old_enc;
            ide.docs[i].format.bom = old_bom;
            ide.docs[i].lossy = old_lossy;
            ide.share_doc_state(i);
        } else {
            // Chosen for this file: the properties no longer decide its encoding.
            ide.ec_user_chose(i, false, false, true);
        }
    }

    /// The status bar's indentation, encoding and line end of the active
    /// code file (blank without one).
    fn update_status(&self, ide: &mut Ide, app: &mut App) {
        let (indent, encoding, eol) = match ide.active_doc(app) {
            Some(i) => {
                let d = &ide.docs[i];
                let width = app[d.editor].tab_width();
                let indent = if d.indent.is_some_and(|x| x.tabs) {
                    format!("Tab Size: {width}")
                } else {
                    format!("Spaces: {width}")
                };
                (
                    indent,
                    d.format.encoding_label(),
                    d.format.eol.label().to_string(),
                )
            }
            None => (String::new(), String::new(), String::new()),
        };
        ide.set_status_item(app, ST_INDENT, indent);
        ide.set_status_item(app, ST_ENCODING, encoding);
        ide.set_status_item(app, ST_EOL, eol);
        ide.ec_update_status(app);
    }
}

/// The file name part of a settings value: `|`, `%` and tabs escaped.
pub fn escape_field(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\t', "%09")
        .replace('|', "%7C")
}

pub fn unescape_field(s: &str) -> String {
    s.replace("%7C", "|")
        .replace("%09", "\t")
        .replace("%25", "%")
}

/// The key of the project's session in the settings.
pub fn session_key(root: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in root
        .to_string_lossy()
        .replace('\\', "/")
        .to_lowercase()
        .bytes()
    {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{SESSION}{h:016x}")
}

/// The open tabs of the project, in tab order, with the caret of each and
/// which one is active (`path|line|col|active` per tab, tab separated).
pub fn save_session(ide: &mut Ide, app: &mut App) {
    save_session_without(ide, app, Path::new(""));
}

pub fn save_session_without(ide: &mut Ide, app: &mut App, leaving: &Path) {
    let Some(root) = ide.session_root() else {
        return;
    };
    let active = ide.active_doc(app);
    // The tabs by group (reading order), then by their place in the group's strip.
    let groups = ide.groups_in_order();
    let orders: Vec<Vec<ComponentId>> = groups.iter().map(|g| app[*g].pages(app)).collect();
    let fronts: Vec<Option<ComponentId>> = groups.iter().map(|g| app[*g].active_page()).collect();
    let mut tabs: Vec<(usize, usize, usize)> = (0..ide.docs.len())
        .filter(|i| ide.docs[*i].path.as_path() != leaving)
        .map(|i| {
            let page = ide.docs[i].page.id();
            let g = orders.iter().position(|o| o.contains(&page)).unwrap_or(0);
            (
                g,
                orders[g]
                    .iter()
                    .position(|id| *id == page)
                    .unwrap_or(usize::MAX),
                i,
            )
        })
        .collect();
    tabs.sort_unstable();
    let entries: Vec<String> = tabs
        .into_iter()
        .map(|(g, _, i)| {
            let d = &ide.docs[i];
            let at = app[d.editor].caret();
            // path|line|col|active|pinned|group|front of its group
            format!(
                "{}|{}|{}|{}|{}|{}|{}",
                escape_field(&d.path.to_string_lossy()),
                at.line,
                at.col,
                u8::from(active == Some(i)),
                u8::from(d.pinned),
                g,
                u8::from(fronts[g] == Some(d.page.id()))
            )
        })
        .collect();
    let value = entries.join("\t");
    let key = session_key(&root);
    if ide.feature_setting(&key).unwrap_or_default() != value {
        ide.set_feature_setting(app, &key, value);
    }
    // Where the designer's pages and the code beside them are (reading-order group numbers).
    let order = ide.groups_in_order();
    let place = |g: Option<Handle<PageControl>>| {
        g.and_then(|g| order.iter().position(|o| *o == g))
            .unwrap_or(0)
    };
    let designer = format!(
        "{}|{}|{}",
        place(ide.design_group(app)),
        place(ide.rfm_group(app)),
        u8::from(ide.code_beside)
    );
    let designer = if designer == "0|0|0" {
        String::new()
    } else {
        designer
    };
    let designer_key = format!("{key}.designer");
    if ide.feature_setting(&designer_key).unwrap_or_default() != designer {
        ide.set_feature_setting(app, &designer_key, designer);
    }
    // How the groups are arranged (empty with one group).
    let layout = ide.groups_layout_text(app);
    let layout_key = format!("{key}.groups");
    if ide.feature_setting(&layout_key).unwrap_or_default() != layout {
        ide.set_feature_setting(app, &layout_key, layout);
    }
}

/// Whether `dir` is a sample, a language tour or the scratch project: not an app of the user's.
pub fn is_sample_project(dir: &Path) -> bool {
    let norm = |p: &Path| {
        p.to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    };
    let d = norm(dir);
    let under = |root: &Path| {
        let r = norm(root);
        !r.is_empty() && (d == r || d.starts_with(&format!("{r}/")))
    };
    if crate::lang::tours::load(dir).is_some() || under(&Ide::scratch_dir()) {
        return true;
    }
    if crate::lang::tours::tutorials_dir().is_some_and(|t| under(&t)) {
        return true;
    }
    // REL-13: the folder this IDE was compiled in only counts where it exists (a shipped build has no such folder).
    let mut samples: Vec<PathBuf> = Vec::new();
    if Path::new(ccl::SOURCE_DIR).is_dir() {
        samples.push(PathBuf::from(ccl::SOURCE_DIR).join("samples"));
    }
    samples.extend(crate::designer::codegen::bundled_ccl_dir().map(|r| r.join("samples")));
    samples.iter().any(|s| under(s))
}

impl Ide {
    /// Whether a start reopens the last project: off unless the user turned it on (Files > Restore Session), so
    /// the IDE starts empty, on the Start page.
    pub fn restores_on_start(&self) -> bool {
        self.feature_setting(SET_RESTORE) == Some("true")
    }

    /// At start: opens the project that was open last, with the tabs it
    /// had (VS Code's restore).  `false` when there is nothing to restore
    /// or the setting is off.
    pub fn restore_session(&mut self, app: &mut App) -> bool {
        self.restoring_session = true;
        let r = self.restore_session_inner(app);
        self.restoring_session = false;
        r
    }

    pub fn restore_session_inner(&mut self, app: &mut App) -> bool {
        if self.feature_setting(SET_RESTORE) == Some("false") {
            return false;
        }
        // The last window: a workspace (several folders) when that is what was open, else the last project,
        // unless it is a sample or a tutorial (those are for learning, not work): then the empty application, as
        // Delphi starts.
        let workspace = self
            .feature_setting("workspace.last")
            .map(str::to_string)
            .and_then(|t| crate::designer::roots::Workspace::from_last_session_text(&t))
            .filter(|w| w.startup_root().is_some());
        let dir = match &workspace {
            // (The session of a workspace is kept under its first root, whichever root is active.)
            Some(w) => w.roots[0].path.clone(),
            None => {
                // A fresh installation (no project was ever opened): nothing is open, the Start page shows.
                let recent = self.recent_projects();
                if recent.is_empty() {
                    return false;
                }
                let Some(dir) = recent
                    .first()
                    .cloned()
                    .filter(|d| d.is_dir() && !is_sample_project(d))
                else {
                    return self.open_empty_application(app);
                };
                dir
            }
        };
        // The tabs are read BEFORE the project opens: opening it opens its main file, which saves the session
        // as it is meanwhile (a project without a form would come back with that one tab).
        let session = self
            .feature_setting(&session_key(&dir))
            .map(str::to_string)
            .unwrap_or_default();
        // The groups as they were (empty ones: the tabs come next).
        let layout = self
            .feature_setting(&format!("{}.groups", session_key(&dir)))
            .map(str::to_string)
            .unwrap_or_default();
        let designer = self
            .feature_setting(&format!("{}.designer", session_key(&dir)))
            .map(str::to_string)
            .unwrap_or_default();
        match workspace {
            Some(w) => {
                self.open_workspace(app, w);
            }
            None => {
                self.open_project_dir(app, &dir);
            }
        }
        self.restore_groups_layout(app, &layout);
        let groups = self.groups_in_order();
        let mut active: Option<(usize, PathBuf, ccl::extra::TextPos)> = None;
        let mut fronts: Vec<(usize, PathBuf)> = Vec::new();
        let mut carets: Vec<(Handle<ccl::extra::CodeEdit>, ccl::extra::TextPos)> = Vec::new();
        for entry in session.split('\t').filter(|e| !e.is_empty()).take(30) {
            let mut f = entry.split('|');
            let (Some(path), line, col, is_active, pinned) = (
                f.next().map(unescape_field),
                f.next(),
                f.next(),
                f.next(),
                f.next(),
            ) else {
                continue;
            };
            let group = f
                .next()
                .and_then(|g| g.parse::<usize>().ok())
                .filter(|g| *g < groups.len())
                .unwrap_or(0);
            let front = f.next().map_or(is_active == Some("1"), |v| v == "1");
            let path = PathBuf::from(path);
            if !path.is_file() {
                continue;
            }
            let at = ccl::extra::TextPos::new(
                line.and_then(|l| l.parse().ok()).unwrap_or(0),
                col.and_then(|c| c.parse().ok()).unwrap_or(0),
            );
            // New tabs open in the active group: the entry's group is it now.
            self.activate_group_number(group + 1);
            let i = match self.doc_index(&path) {
                // Open already (in an earlier group): another tab of the same file.
                Some(src) => self.open_view(app, src, groups[group]),
                None => {
                    self.open_file(app, &path, None);
                    self.doc_index(&path)
                }
            };
            if let Some(i) = i {
                carets.push((self.docs[i].editor, at));
                if pinned == Some("1") && !self.docs[i].view {
                    self.set_doc_pinned(app, i, true);
                }
            }
            if front {
                fronts.push((group, path.clone()));
            }
            if is_active == Some("1") {
                active = Some((group, path, at));
            }
        }
        // The designer's pages in their groups, and the code-beside mode.
        let parts: Vec<usize> = designer.split('|').filter_map(|v| v.parse().ok()).collect();
        if parts.len() == 3 && self.form_closed {
            // The form is not open (yet): the place waits for it.
            self.pending_designer = Some((parts[0], parts[1]));
            self.code_beside = parts[2] == 1;
        } else if parts.len() == 3 {
            self.apply_designer_placement(app, parts[0], parts[1]);
            self.code_beside = parts[2] == 1;
            self.set_command_checked(
                app,
                IdeCommand::Ext(ExtCommand("Files.CodeBeside")),
                self.code_beside,
            );
        }
        // A group only the designer was in stays empty until the form opens: not shown meanwhile.
        for g in self.groups_in_order() {
            if app.exists(g.id()) && g != groups[0] && Self::tabbed_pages_of(app, g).is_empty() {
                self.remove_group_if_empty(app, g);
            }
        }
        // The carets go in once the window has its size (a caret set in a tiny editor scrolls it sideways).
        self.groups_restore_carets_later(app, carets);
        // The tab in front in each group.
        for (group, path) in fronts {
            if let Some(i) = self.doc_index_in_group(app, &path, groups[group]) {
                let page = self.docs[i].page.id();
                app.with_taken_as::<PageControl, _>(groups[group], |app, pc| {
                    pc.select_page(app, Some(page))
                });
            }
        }
        if let Some((group, path, _)) = active {
            // Back to the tab that was in front (its caret is set with the others).
            self.activate_group_number(group + 1);
            if let Some(i) = self.doc_index_in_group(app, &path, groups[group]) {
                let page = self.docs[i].page.id();
                app.with_taken_as::<PageControl, _>(groups[group], |app, pc| {
                    pc.select_page(app, Some(page))
                });
                app.set_focus(self.docs[i].editor.id());
            }
            self.features_active_changed(app);
        }
        true
    }
}

pub fn set_eol(ide: &mut Ide, app: &mut App, i: usize, eol: Eol) {
    if ide.docs[i].format.eol == eol {
        return;
    }
    ide.docs[i].format.eol = eol;
    // Chosen: the line ends are one kind from now on.
    ide.docs[i].mixed_eol = false;
    ide.share_doc_state(i);
    ide.ec_user_chose(i, false, true, false);
    // The file differs from the disk now: it is a change to save.
    let editor = ide.docs[i].editor;
    app[editor].set_modified(true);
    ide.update_doc_caption(app, i);
    ide.set_status(app, format!("End of line sequence: {}.", eol.label()));
}

pub fn set_indent(ide: &mut Ide, app: &mut App, i: usize, indent: Indent) {
    ide.docs[i].indent = Some(indent);
    ide.ec_user_chose(i, true, false, false);
    let editor = ide.docs[i].editor.id();
    ide.apply_indent_to(app, editor, Some(indent));
}

/// Which indent size: 2, 3, 4, 6 or 8.
pub fn pick_size(app: &mut App, title: &str, current: usize) -> Option<usize> {
    const SIZES: [usize; 7] = [1, 2, 3, 4, 6, 8, 16];
    let items: Vec<String> = SIZES.iter().map(|n| n.to_string()).collect();
    quick_pick(app, title, &items, SIZES.iter().position(|n| *n == current)).map(|k| SIZES[k])
}

/// Shows `path` in the system's file manager (selected where the system can).
pub fn reveal_in_file_manager(path: &Path) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(path);
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("explorer");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.raw_arg(format!("/select,\"{}\"", path.display()));
        }
        #[cfg(not(windows))]
        c.arg(format!("/select,{}", path.display()));
        return c.spawn().map(|_| ());
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg("-R").arg(path);
        return reap(c.spawn()?);
    } else {
        std::process::Command::new("xdg-open")
    };
    reap(cmd.arg(dir).spawn()?)
}

/// Waits for the child on a detached thread so it does not stay a zombie
/// (FEATA-33).
fn reap(mut child: std::process::Child) -> std::io::Result<()> {
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

impl Ide {
    /// Before a file is written: the tidying of the save options (trailing
    /// blanks, the final line break).
    pub fn files_before_save(&mut self, app: &mut App, i: usize) {
        // An .editorconfig edited since the file opened counts now.
        self.ec_recheck(app, i);
        let flag = |k: &str| self.feature_setting(k) == Some("true");
        let (trim, insert, trim_final) = (flag(SET_TRIM), flag(SET_FINAL), flag(SET_TRIM_FINAL));
        // EditorConfig's say (one undoable edit) wins over the options.
        if self.ec_tidies(i) {
            self.ec_tidy(app, i, trim, insert, trim_final);
            return;
        }
        if !(trim || insert || trim_final) {
            return;
        }
        let editor = self.docs[i].editor;
        app.with_taken_as::<CodeEdit, _>(editor, |app, ed| {
            if trim {
                ed.trim_trailing_whitespace(app);
            }
            ed.fix_final_newlines(app, insert, trim_final);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_tutorials_and_the_scratch_project_are_not_the_users_apps() {
        let samples = Path::new(ccl::SOURCE_DIR).join("samples").join("todo");
        assert!(is_sample_project(&samples));
        assert!(is_sample_project(&Ide::scratch_dir()));
        if let Some(t) = crate::lang::tours::tutorials_dir() {
            assert!(is_sample_project(&t.join("Nim")));
        }
        let mine = std::env::temp_dir().join("my-app-for-the-sample-test");
        assert!(!is_sample_project(&mine));
        // A name that merely starts like a sample folder is not one.
        assert!(!is_sample_project(
            &Path::new(ccl::SOURCE_DIR).join("samples-of-mine")
        ));
    }

    #[test]
    fn sizes_are_listed_in_order() {
        assert!(COMMANDS.iter().any(|c| c.id == "Files.ChangeIndent"));
        let mut ids: Vec<&str> = COMMANDS.iter().map(|c| c.id).collect();
        ids.sort_unstable();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n, "every command has its own id");
    }
}
