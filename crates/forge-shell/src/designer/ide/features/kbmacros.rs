//! Keyboard macros: record what you type in an editor, replay it.
//!
//! Edit > Hotkey Macros (the submenu's name leaves the Edit menu's access keys free; and the command palette): **Start Recording Macro**, **Stop Recording
//! Macro**, **Replay Last Macro**, **Replay Macro Multiple Times...**, **Save Macro As...**,
//! **Replay Saved Macro...**, **Delete Saved Macro...** and **Clear Macro**.  The status bar
//! shows "Recording macro: N events" while one is being recorded.
//!
//! What is recorded is the input of one editor (the active one when recording starts): typed
//! characters, caret and selection keys, deletions, Enter and Tab, and the editor's own actions
//! (the keys, the Edit menu and the palette agree; a key is never recorded twice).  A paste is
//! recorded with the text it had at that moment, so replay does not depend on the clipboard
//! afterwards.  Undo, Redo, completion requests and IDE commands cannot be replayed: recording
//! stops and nothing is kept, with a message saying what it was.  A macro holds at most 2,000
//! events and 256 KB of text; beyond that, recording stops with a message and nothing is kept.
//!
//! The last macro is kept in memory (shared by every editor tab: record in one, replay in
//! another) until the IDE closes or it is cleared.  A recording ends by itself when its editor
//! closes, you leave it for another tab, or the project changes; what was recorded until then
//! is kept.  Replay runs in the active editor as one undo step (also "multiple times"), through
//! the editor's normal rules (smart pairs, indentation, selections, whole-line paste); a
//! read-only editor is refused before anything changes, and nothing is recorded while replaying.
//! Saved macros are stored in the user's settings (`macros.saved.<name>`), not in the project, and
//! hold only editor input: nothing in them runs a program, so Restricted Mode does not limit them.

use ccl::extra::CodeEdit;
use ccl::extra::code_macros::{self as rec, MacroEvent, MacroPlayError};

use super::super::code::{input_dialog, quick_pick_dialog};
use super::*;

pub const START: &str = "Macro.StartRecording";
pub const STOP: &str = "Macro.StopRecording";
pub const PLAY: &str = "Macro.Replay";
pub const PLAY_TIMES: &str = "Macro.ReplayTimes";
pub const SAVE: &str = "Macro.Save";
pub const PLAY_SAVED: &str = "Macro.ReplaySaved";
pub const DELETE_SAVED: &str = "Macro.DeleteSaved";
pub const CLEAR: &str = "Macro.Clear";
const STATUS: &str = "macro";
/// Settings key prefix of saved macros.
pub const SAVED_PREFIX: &str = "macros.saved.";
/// The most saved macros, and the longest name.
pub const MAX_SAVED: usize = 30;
pub const MAX_NAME: usize = 40;
/// The most repeats of one replay, and the most events one replay may play in all.
pub const MAX_TIMES: usize = 10_000;
pub const MAX_PLAYED: usize = 500_000;
/// A replay of more events than this runs in slices, so the window stays alive and Esc can stop it.
const SLICED_ABOVE: usize = 5_000;
/// The events played per idle tick of a sliced replay.
const SLICE_EVENTS: usize = 1_500;

const MENU: &str = "&Edit/Hotkey Macros";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(START, "Start Recording Macro")
        .menu(MENU)
        .group(30),
    CommandSpec::new(STOP, "Stop Recording Macro")
        .menu(MENU)
        .group(30),
    CommandSpec::new(PLAY, "Replay Last Macro")
        .menu(MENU)
        .group(31),
    CommandSpec::new(PLAY_TIMES, "Replay Macro Multiple Times...")
        .menu(MENU)
        .group(31),
    CommandSpec::new(SAVE, "Save Macro As...")
        .menu(MENU)
        .group(32),
    CommandSpec::new(PLAY_SAVED, "Replay Saved Macro...")
        .menu(MENU)
        .group(32),
    CommandSpec::new(DELETE_SAVED, "Delete Saved Macro...")
        .menu(MENU)
        .group(32),
    CommandSpec::new(CLEAR, "Clear Macro").menu(MENU).group(33),
];

#[derive(Default)]
pub struct KeyboardMacrosFeature {
    /// The last macro (empty: none).
    last: Vec<MacroEvent>,
    /// The status text now shown.
    shown: String,
    /// A replay that is played a slice per idle tick (FEATA-29).
    replay: Option<Replay>,
}

/// A long replay in progress.
struct Replay {
    events: Vec<MacroEvent>,
    total: usize,
    left: usize,
    editor: ComponentId,
    /// The undo state before the replay (its slices are merged into one step at the end).
    before: u64,
}

impl IdeFeature for KeyboardMacrosFeature {
    fn id(&self) -> &'static str {
        "kbmacros"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: STATUS,
            width: 120,
        }]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        if self.replay.is_some() && cmd.starts_with("Macro.") {
            ide.set_status(app, "A macro is being replayed: Esc stops it.");
            return;
        }
        match cmd {
            START => self.start(ide, app),
            STOP => self.stop(ide, app, ""),
            PLAY => self.play(ide, app, 1),
            PLAY_TIMES => {
                let Some(text) =
                    input_dialog(app, "Replay Macro Multiple Times", "How many times?", "2")
                else {
                    return;
                };
                match text.trim().parse::<usize>() {
                    Ok(n) if n >= 1 => self.play(ide, app, n),
                    _ => ide.set_status(app, "Type a whole number of 1 or more."),
                }
            }
            SAVE => {
                let Some(name) = input_dialog(app, "Save Macro", "Name of the macro:", "") else {
                    return;
                };
                self.save_as(ide, app, &name);
            }
            PLAY_SAVED | DELETE_SAVED => {
                let names = saved_names(ide);
                if names.is_empty() {
                    ide.set_status(
                        app,
                        "No saved macros: Edit > Hotkey Macros > Save Macro As.",
                    );
                    return;
                }
                let title = if cmd == PLAY_SAVED {
                    "Replay Saved Macro"
                } else {
                    "Delete Saved Macro"
                };
                let Some(i) = quick_pick_dialog(app, title, "Type to filter", names.clone(), false)
                else {
                    return;
                };
                if cmd == PLAY_SAVED {
                    self.play_saved(ide, app, &names[i], 1);
                } else {
                    self.delete_saved(ide, app, &names[i]);
                }
            }
            CLEAR => {
                if rec::recording_target().is_some() {
                    ide.set_status(app, "Stop recording first.");
                    return;
                }
                self.last.clear();
                ide.set_status(app, "Macro cleared.");
            }
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        self.replay_slice(ide, app);
        self.poll(ide, app);
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ProjectOpened(_) | IdeEvent::ProjectClosed(_) => {
                self.stop(ide, app, "the project changed");
            }
            IdeEvent::FileClosed(_) | IdeEvent::ActiveFileChanged(_) => self.poll(ide, app),
            _ => {}
        }
    }

    fn project_closed(&mut self, ide: &mut Ide, app: &mut App, _: ProjectChange) {
        self.stop(ide, app, "the project changed");
    }
}

impl KeyboardMacrosFeature {
    /// The events of the last macro.
    pub fn last_macro(&self) -> &[MacroEvent] {
        &self.last
    }

    /// Whether a recording is on.
    pub fn recording(&self) -> bool {
        rec::recording_target().is_some()
    }

    /// Start Recording Macro.
    pub fn start(&mut self, ide: &mut Ide, app: &mut App) {
        if rec::is_playing() {
            return;
        }
        if self.recording() {
            ide.set_status(app, "A macro is being recorded already: stop it first.");
            return;
        }
        let Some(e) = ide.active_editor(app) else {
            ide.set_status(app, "Open a code editor to record a macro in.");
            return;
        };
        if app[e].read_only() {
            ide.set_status(
                app,
                "This editor is read-only: a macro cannot be recorded in it.",
            );
            return;
        }
        rec::start_recording(e.id());
        app.set_focus(e.id());
        self.show(ide, app);
        ide.set_status(app, "Recording macro: type, then Stop Recording Macro.");
    }

    /// Ends the recording (`reason`: why it ended by itself, empty: the user stopped it).  A usable,
    /// non-empty recording becomes the last macro.
    pub fn stop(&mut self, ide: &mut Ide, app: &mut App, reason: &str) {
        let Some(result) = rec::finish_recording() else {
            if reason.is_empty() {
                ide.set_status(app, "No macro is being recorded.");
            }
            return;
        };
        let why = if reason.is_empty() {
            String::new()
        } else {
            format!(" ({reason})")
        };
        match result {
            Err(p) => ide.set_status(
                app,
                format!("Macro recording stopped, nothing kept: {}.", p.message()),
            ),
            Ok(events) if events.is_empty() => ide.set_status(
                app,
                format!("Nothing was recorded; the last macro is unchanged{why}."),
            ),
            Ok(events) => {
                let n = events.len();
                self.last = events;
                ide.set_status(
                    app,
                    format!(
                        "Macro recorded: {n} event{}{why}.",
                        if n == 1 { "" } else { "s" }
                    ),
                );
            }
        }
        self.show(ide, app);
    }

    /// The editor of a recording closed, or the recording became unusable: end it.  Called on idle
    /// and by the events that can cause it.
    pub fn poll(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some(target) = rec::recording_target() {
            if !app.exists(target) {
                self.stop(ide, app, "its editor closed");
                return;
            }
            if let Some(p) = rec::recording_problem() {
                rec::cancel_recording();
                ide.set_status(
                    app,
                    format!("Macro recording stopped, nothing kept: {}.", p.message()),
                );
            } else if ide.active_editor(app).map(|e| e.id()) != Some(target) {
                self.stop(ide, app, "you left its editor");
                return;
            }
        }
        self.show(ide, app);
    }

    fn show(&mut self, ide: &mut Ide, app: &mut App) {
        if self.replay.is_some() {
            return;
        }
        let text = match rec::recording_len() {
            Some(n) => format!(
                "Recording macro: {n} event{}",
                if n == 1 { "" } else { "s" }
            ),
            None => String::new(),
        };
        if text != self.shown {
            ide.set_status_item(app, STATUS, text.clone());
            self.shown = text;
        }
    }

    /// Replays the last macro `times` times in the active editor, as one undo step.
    pub fn play(&mut self, ide: &mut Ide, app: &mut App, times: usize) {
        let events = self.last.clone();
        self.play_events(ide, app, &events, times);
    }

    fn play_events(&mut self, ide: &mut Ide, app: &mut App, events: &[MacroEvent], times: usize) {
        if rec::is_playing() {
            return;
        }
        if self.recording() {
            ide.set_status(app, "Stop recording before replaying a macro.");
            return;
        }
        if events.is_empty() {
            ide.set_status(
                app,
                "No macro to replay: record one with Start Recording Macro.",
            );
            return;
        }
        if times > MAX_TIMES || events.len().saturating_mul(times) > MAX_PLAYED {
            ide.set_status(
                app,
                format!(
                    "That is too much to replay at once (at most {MAX_TIMES} times and {MAX_PLAYED} events)."
                ),
            );
            return;
        }
        let Some(e) = ide.active_editor(app) else {
            ide.set_status(app, "Open a code editor to replay the macro in.");
            return;
        };
        if events.len().saturating_mul(times) > SLICED_ABOVE {
            let begun =
                app.with_taken_as::<CodeEdit, _>(e.id(), |_, ed| ed.macro_replay_begin(events));
            match begun {
                Some(Ok(before)) => {
                    app.set_focus(e.id());
                    self.replay = Some(Replay {
                        events: events.to_vec(),
                        total: times,
                        left: times,
                        editor: e.id(),
                        before,
                    });
                    self.show_replay(ide, app);
                }
                Some(Err(MacroPlayError::ReadOnly)) => ide.set_status(
                    app,
                    "This editor is read-only and the macro edits text: nothing was changed.",
                ),
                None => ide.set_status(app, "The editor is gone: nothing was replayed."),
            }
            return;
        }
        let result =
            app.with_taken_as::<CodeEdit, _>(e.id(), |app, ed| ed.play_macro(app, events, times));
        match result {
            Some(Ok(())) => {
                app.set_focus(e.id());
                ide.set_status(
                    app,
                    if times == 1 {
                        "Macro replayed.".to_string()
                    } else {
                        format!("Macro replayed {times} times.")
                    },
                );
            }
            Some(Err(MacroPlayError::ReadOnly)) => ide.set_status(
                app,
                "This editor is read-only and the macro edits text: nothing was changed.",
            ),
            None => ide.set_status(app, "The editor is gone: nothing was replayed."),
        }
    }

    /// Plays one slice of the long replay, or ends it (finished, Esc, the editor closed or left).
    fn replay_slice(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(r) = self.replay.as_mut() else {
            return;
        };
        let editor = r.editor;
        let active = ide.active_editor(app).map(|e| e.id()) == Some(editor);
        let per = (SLICE_EVENTS / r.events.len().max(1)).max(1).min(r.left);
        let events = std::mem::take(&mut r.events);
        let before = r.before;
        let run = active && app.exists(editor);
        let outcome = if run {
            app.with_taken_as::<CodeEdit, _>(editor, |app, ed| {
                if ed.macro_replay_cancelled() {
                    return false;
                }
                ed.macro_replay_slice(app, &events, per);
                !ed.macro_replay_cancelled()
            })
        } else {
            Some(false)
        };
        let Some(r) = self.replay.as_mut() else {
            return;
        };
        r.events = events;
        let cont = outcome == Some(true);
        if cont {
            r.left -= per;
        }
        if cont && r.left > 0 {
            self.show_replay(ide, app);
            return;
        }
        let (total, left) = (r.total, r.left);
        self.replay = None;
        if app.exists(editor) {
            app.with_taken_as::<CodeEdit, _>(editor, |_, ed| ed.macro_replay_end(before));
        }
        if let Some(h) = app.exists(editor).then_some(editor) {
            app.set_focus(h);
        }
        let done = total - left;
        ide.set_status(
            app,
            if left == 0 {
                format!("Macro replayed {total} times.")
            } else {
                format!(
                    "Macro replay stopped after {done} of {total} times; one Undo takes it back."
                )
            },
        );
        ide.set_status_item(app, STATUS, String::new());
        self.shown = String::new();
    }

    fn show_replay(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(r) = &self.replay else { return };
        let text = format!(
            "Replaying macro: {} of {} (Esc stops)",
            r.total - r.left,
            r.total
        );
        if text != self.shown {
            ide.set_status_item(app, STATUS, text.clone());
            self.shown = text;
        }
    }

    /// Saves the last macro under `name` (replacing a saved one of that name).
    pub fn save_as(&mut self, ide: &mut Ide, app: &mut App, name: &str) {
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > MAX_NAME
            || name.chars().any(|c| c.is_control() || c == '=')
            || name.starts_with('#')
        {
            ide.set_status(
                app,
                format!(
                    "A macro name is 1 to {MAX_NAME} characters without '=' or control characters."
                ),
            );
            return;
        }
        if self.last.is_empty() {
            ide.set_status(app, "No macro to save: record one first.");
            return;
        }
        let names = saved_names(ide);
        if !names.iter().any(|n| n == name) && names.len() >= MAX_SAVED {
            ide.set_status(
                app,
                format!("At most {MAX_SAVED} macros can be saved: delete one first."),
            );
            return;
        }
        let value = rec::to_setting(&self.last);
        ide.set_feature_setting(app, &format!("{SAVED_PREFIX}{name}"), value);
        ide.set_status(app, format!("Macro saved as \"{name}\"."));
    }

    /// Replays the saved macro `name` `times` times (it becomes the last macro).
    pub fn play_saved(&mut self, ide: &mut Ide, app: &mut App, name: &str, times: usize) {
        let Some(events) = ide
            .feature_setting(&format!("{SAVED_PREFIX}{name}"))
            .and_then(rec::from_setting)
        else {
            ide.set_status(
                app,
                format!("There is no usable saved macro named \"{name}\"."),
            );
            return;
        };
        if self.recording() {
            ide.set_status(app, "Stop recording before replaying a macro.");
            return;
        }
        self.last = events.clone();
        self.play_events(ide, app, &events, times);
    }

    /// Deletes the saved macro `name`.
    pub fn delete_saved(&mut self, ide: &mut Ide, app: &mut App, name: &str) {
        let key = format!("{SAVED_PREFIX}{name}");
        if ide.feature_setting(&key).is_none() {
            ide.set_status(app, format!("There is no saved macro named \"{name}\"."));
            return;
        }
        ide.set_feature_setting(app, &key, "");
        ide.set_status(app, format!("Saved macro \"{name}\" deleted."));
    }
}

/// The names of the saved macros, sorted.
pub fn saved_names(ide: &Ide) -> Vec<String> {
    let mut v: Vec<String> = ide
        .settings
        .features
        .0
        .iter()
        .filter_map(|(k, _)| k.strip_prefix(SAVED_PREFIX).map(str::to_string))
        .collect();
    v.sort();
    v
}
