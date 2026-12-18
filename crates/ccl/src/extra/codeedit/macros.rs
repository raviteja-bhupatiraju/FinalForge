//! Keyboard macros: recording editor input at the editor's own boundary, and replaying it.
//!
//! One recording at a time, bound to one editor ([`start_recording`]).  The editor reports what
//! it does at the points every route shares: a typed character (`key_press`), a built-in key
//! (`key_down`, only when no key-map action took it, so a mapped key is not recorded twice),
//! an editor action (`run_action`: native keys, the palette and the Edit menu agree) and a
//! paste (`paste_payload`: the text is captured when recorded, replay never reads the
//! clipboard).  Actions that depend on something outside the editor (undo and redo, completion
//! and signature requests, IDE commands bound in the editor) cannot be replayed: the recording
//! is marked with a [`MacroProblem`] instead of recording something else.  The recording is
//! bounded by [`MAX_EVENTS`] and [`MAX_BYTES`].
//!
//! [`CodeEdit::play_macro`] replays events in one editor as one undo step.  Nothing is
//! recorded while a replay runs, so a macro never records itself.

use std::cell::{Cell, RefCell};

use super::*;
use crate::component::ComponentId;

/// The most events one recording keeps.
pub const MAX_EVENTS: usize = 2_000;
/// The most text (typed characters and pasted text) one recording keeps, in bytes.
pub const MAX_BYTES: usize = 256 * 1024;

/// One recorded input.
#[derive(Clone, Debug, PartialEq)]
pub enum MacroEvent {
    /// A built-in key (caret movement, Backspace, Delete, Enter, Tab ...).
    Key { key: VirtualKey, shift: ShiftState },
    /// A typed character.
    Char(char),
    /// An editor action.
    Action(EditorAction),
    /// A paste, with the text it had when it was recorded.
    Paste(ClipboardPayload),
}

impl MacroEvent {
    fn bytes(&self) -> usize {
        match self {
            MacroEvent::Char(c) => c.len_utf8(),
            MacroEvent::Paste(p) => p.text.len(),
            _ => 0,
        }
    }

    /// Whether replaying it can change the text.
    pub fn edits(&self) -> bool {
        match self {
            MacroEvent::Char(_) | MacroEvent::Paste(_) => true,
            MacroEvent::Action(a) => a.edits(),
            MacroEvent::Key { key, .. } => matches!(
                *key,
                VirtualKey::BACK | VirtualKey::DELETE | VirtualKey::RETURN | VirtualKey::TAB
            ),
        }
    }
}

/// Why a recording cannot be kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MacroProblem {
    /// An action a macro cannot replay (the name of what the user did).
    Unsupported(String),
    /// More than [`MAX_EVENTS`] events.
    TooManyEvents,
    /// More than [`MAX_BYTES`] bytes of text.
    TooMuchText,
}

impl MacroProblem {
    /// What to tell the user.
    pub fn message(&self) -> String {
        match self {
            MacroProblem::Unsupported(what) => {
                format!("{what} cannot be part of a macro")
            }
            MacroProblem::TooManyEvents => {
                format!("a macro holds at most {MAX_EVENTS} events")
            }
            MacroProblem::TooMuchText => {
                format!("a macro holds at most {} KB of text", MAX_BYTES / 1024)
            }
        }
    }
}

/// Why a replay did not start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MacroPlayError {
    /// The macro edits and the editor is read-only (nothing was changed).
    ReadOnly,
}

struct Recorder {
    target: ComponentId,
    events: Vec<MacroEvent>,
    bytes: usize,
    problem: Option<MacroProblem>,
}

thread_local! {
    static RECORDER: RefCell<Option<Recorder>> = const { RefCell::new(None) };
    static PLAYING: Cell<usize> = const { Cell::new(0) };
    static MAPPED: Cell<bool> = const { Cell::new(false) };
}

/// Starts recording what happens in editor `target`; `false` when a recording is on already.
pub fn start_recording(target: ComponentId) -> bool {
    RECORDER.with(|r| {
        let mut r = r.borrow_mut();
        if r.is_some() {
            return false;
        }
        *r = Some(Recorder {
            target,
            events: Vec::new(),
            bytes: 0,
            problem: None,
        });
        true
    })
}

/// The editor being recorded.
pub fn recording_target() -> Option<ComponentId> {
    RECORDER.with(|r| r.borrow().as_ref().map(|r| r.target))
}

/// How many events the recording holds so far (`None`: no recording).
pub fn recording_len() -> Option<usize> {
    RECORDER.with(|r| r.borrow().as_ref().map(|r| r.events.len()))
}

/// What made the recording unusable, if anything.
pub fn recording_problem() -> Option<MacroProblem> {
    RECORDER.with(|r| r.borrow().as_ref().and_then(|r| r.problem.clone()))
}

/// Ends the recording: its events, or the problem that makes them unusable.
pub fn finish_recording() -> Option<Result<Vec<MacroEvent>, MacroProblem>> {
    RECORDER.with(|r| {
        r.borrow_mut().take().map(|r| match r.problem {
            Some(p) => Err(p),
            None => Ok(r.events),
        })
    })
}

/// Drops the recording without keeping anything.
pub fn cancel_recording() {
    RECORDER.with(|r| *r.borrow_mut() = None);
}

/// Whether a replay is running (nothing is recorded meanwhile).
pub fn is_playing() -> bool {
    PLAYING.with(|p| p.get() > 0)
}

pub(crate) struct PlayGuard;

impl PlayGuard {
    pub(crate) fn new() -> PlayGuard {
        PLAYING.with(|p| p.set(p.get() + 1));
        PlayGuard
    }
}

impl Drop for PlayGuard {
    fn drop(&mut self) {
        PLAYING.with(|p| p.set(p.get().saturating_sub(1)));
    }
}

fn with_recorder(ed: &CodeEdit, f: impl FnOnce(&mut Recorder)) {
    if is_playing() {
        return;
    }
    RECORDER.with(|r| {
        if let Some(rec) = r.borrow_mut().as_mut()
            && rec.problem.is_none()
            && rec.target == ed.ctl.base.id()
        {
            f(rec);
        }
    });
}

fn push(rec: &mut Recorder, ev: MacroEvent) {
    if rec.events.len() >= MAX_EVENTS {
        rec.problem = Some(MacroProblem::TooManyEvents);
        return;
    }
    rec.bytes += ev.bytes();
    if rec.bytes > MAX_BYTES {
        rec.problem = Some(MacroProblem::TooMuchText);
        return;
    }
    rec.events.push(ev);
}

pub(crate) fn record_char(ed: &CodeEdit, ch: char) {
    with_recorder(ed, |r| push(r, MacroEvent::Char(ch)));
}

pub(crate) fn record_action(ed: &CodeEdit, action: &EditorAction) {
    use EditorAction::*;
    match action {
        // Recorded as a payload by the paste itself.
        Paste => {}
        Undo | Redo | TriggerCompletion | TriggerParameterHints | Command(_) => {
            let what = match action {
                Undo => "Undo".to_string(),
                Redo => "Redo".to_string(),
                TriggerCompletion => "Trigger Completion".to_string(),
                TriggerParameterHints => "Trigger Parameter Hints".to_string(),
                other => format!("The command {}", other.name()),
            };
            with_recorder(ed, |r| r.problem = Some(MacroProblem::Unsupported(what)));
        }
        a => with_recorder(ed, |r| push(r, MacroEvent::Action(a.clone()))),
    }
}

pub(crate) fn record_paste(ed: &CodeEdit, payload: &ClipboardPayload) {
    with_recorder(ed, |r| push(r, MacroEvent::Paste(payload.clone())));
}

/// The key map took the key about to be reported: it is recorded as its action.
pub(crate) fn note_mapped() {
    MAPPED.with(|m| m.set(true));
}

pub(crate) fn begin_key() {
    MAPPED.with(|m| m.set(false));
}

/// A key the editor used.  `completing`: the completion list was showing, so what the key did
/// depended on the list (a macro cannot replay that), except dismissing it.
pub(crate) fn record_key(ed: &CodeEdit, key: VirtualKey, shift: ShiftState, completing: bool) {
    if MAPPED.with(|m| m.get()) {
        return;
    }
    if completing {
        if key != VirtualKey::ESCAPE {
            with_recorder(ed, |r| {
                r.problem = Some(MacroProblem::Unsupported(
                    "Choosing from the completion list".to_string(),
                ))
            });
        }
        return;
    }
    with_recorder(ed, |r| push(r, MacroEvent::Key { key, shift }));
}

/// Records `key` (no modifiers) for editor `ed`: an application command that does what the key
/// does and has no editor action of its own (Edit > Delete).
pub fn record_command_key(ed: &CodeEdit, key: VirtualKey) {
    begin_key();
    record_key(ed, key, ShiftState::empty(), false);
}

// ---- text form (saved macros) -------------------------------------------------------------

fn shift_text(s: ShiftState) -> String {
    let mut out = String::new();
    for (k, c) in [
        (ShiftKey::Shift, 's'),
        (ShiftKey::Ctrl, 'c'),
        (ShiftKey::Alt, 'a'),
        (ShiftKey::Meta, 'm'),
    ] {
        if s.contains(k) {
            out.push(c);
        }
    }
    if out.is_empty() {
        out.push('-');
    }
    out
}

fn shift_of(text: &str) -> Option<ShiftState> {
    let mut s = ShiftState::empty();
    for c in text.chars() {
        match c {
            's' => s.include(ShiftKey::Shift),
            'c' => s.include(ShiftKey::Ctrl),
            'a' => s.include(ShiftKey::Alt),
            'm' => s.include(ShiftKey::Meta),
            '-' => {}
            _ => return None,
        }
    }
    Some(s)
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn unescape(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut it = text.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next()? {
            '\\' => out.push('\\'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            'u' => {
                if it.next()? != '{' {
                    return None;
                }
                let mut hex = String::new();
                loop {
                    match it.next()? {
                        '}' => break,
                        h => hex.push(h),
                    }
                }
                out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
            }
            _ => return None,
        }
    }
    Some(out)
}

/// The events as one line (no line breaks), for a settings value.
pub fn to_setting(events: &[MacroEvent]) -> String {
    escape(&to_text(events))
}

/// The events of [`to_setting`]; `None` for a value that is not a usable macro.
pub fn from_setting(value: &str) -> Option<Vec<MacroEvent>> {
    from_text(&unescape(value)?)
}

/// The events as lines of text (one event per line), for saving.
pub fn to_text(events: &[MacroEvent]) -> String {
    let mut out = String::new();
    for e in events {
        match e {
            MacroEvent::Key { key, shift } => {
                out.push_str(&format!("K {} {}\n", key.0, shift_text(*shift)));
            }
            MacroEvent::Char(c) => out.push_str(&format!("C {}\n", *c as u32)),
            MacroEvent::Action(a) => out.push_str(&format!("A {}\n", a.name())),
            MacroEvent::Paste(p) => {
                let kind = match p.kind {
                    ClipboardKind::WholeLines => 'l',
                    ClipboardKind::Selection => 's',
                };
                out.push_str(&format!("P {kind} {}\n", escape(&p.text)));
            }
        }
    }
    out
}

/// The events of [`to_text`]; `None` for text that is not a usable macro (damaged, or over the limits).
pub fn from_text(text: &str) -> Option<Vec<MacroEvent>> {
    let mut events = Vec::new();
    let mut bytes = 0usize;
    for line in text.lines() {
        let (tag, rest) = line.split_once(' ')?;
        let ev = match tag {
            "K" => {
                let (k, s) = rest.split_once(' ')?;
                MacroEvent::Key {
                    key: VirtualKey(k.parse().ok()?),
                    shift: shift_of(s)?,
                }
            }
            "C" => MacroEvent::Char(char::from_u32(rest.parse().ok()?)?),
            "A" => match EditorAction::from_name(rest) {
                EditorAction::Command(_) => return None,
                a => MacroEvent::Action(a),
            },
            "P" => {
                let (kind, t) = rest.split_once(' ')?;
                MacroEvent::Paste(ClipboardPayload {
                    text: unescape(t)?,
                    kind: match kind {
                        "l" => ClipboardKind::WholeLines,
                        "s" => ClipboardKind::Selection,
                        _ => return None,
                    },
                })
            }
            _ => return None,
        };
        bytes += ev.bytes();
        events.push(ev);
        if events.len() > MAX_EVENTS || bytes > MAX_BYTES {
            return None;
        }
    }
    Some(events)
}

// ---- replay -----------------------------------------------------------------------------------

impl CodeEdit {
    /// Replays `events` `times` times as one undo step (the undo and redo stacks before it are
    /// kept as they were).  Nothing is recorded meanwhile.  A read-only editor takes a macro
    /// that does not edit; one that does is refused before anything changes.
    pub fn play_macro(
        &mut self,
        app: &mut App,
        events: &[MacroEvent],
        times: usize,
    ) -> Result<(), MacroPlayError> {
        let before = self.macro_replay_begin(events)?;
        self.macro_replay_slice(app, events, times);
        self.macro_replay_end(before);
        Ok(())
    }

    /// Starts a replay that is played in slices ([`macro_replay_slice`](Self::macro_replay_slice) as
    /// often as needed, then [`macro_replay_end`](Self::macro_replay_end) with the returned state id),
    /// so the program can repaint and the user can stop it with Esc between slices (FEATA-29).  The
    /// slices become one undo step.  Keys other than Esc are ignored while it runs.
    pub fn macro_replay_begin(&mut self, events: &[MacroEvent]) -> Result<u64, MacroPlayError> {
        if self.read_only && events.iter().any(MacroEvent::edits) {
            return Err(MacroPlayError::ReadOnly);
        }
        let before = self.d().history.current();
        self.dm().history.open = false;
        // A replay of more than the undo limit's steps must not push the older ones out before its
        // own steps are merged into one.
        self.dm().history.limit_suspended = true;
        self.replay_cancelled = false;
        Ok(before)
    }

    /// Plays `events` `times` times (one slice of a replay begun with `macro_replay_begin`).
    pub fn macro_replay_slice(&mut self, app: &mut App, events: &[MacroEvent], times: usize) {
        let _guard = PlayGuard::new();
        self.measure_app(app);
        for _ in 0..times {
            for ev in events {
                match ev {
                    MacroEvent::Key { key, shift } => {
                        self.hide_completions();
                        self.handle_key(app, *key, *shift);
                    }
                    MacroEvent::Char(c) => self.type_char(app, *c),
                    MacroEvent::Action(a) => {
                        self.run_action(app, a);
                    }
                    MacroEvent::Paste(p) => self.paste_payload(app, p),
                }
            }
        }
    }

    /// Ends a replay begun with `macro_replay_begin`: its steps become one.
    pub fn macro_replay_end(&mut self, before: u64) {
        self.hide_completions();
        self.dm().history.open = false;
        self.merge_steps_since(before);
        self.dm().history.limit_suspended = false;
        self.replay_cancelled = false;
        self.dm().history.trim();
    }

    /// Whether Esc was pressed while a sliced replay ran.
    pub fn macro_replay_cancelled(&self) -> bool {
        self.replay_cancelled
    }

    /// The undo steps made after state `before` become one.
    fn merge_steps_since(&mut self, before: u64) {
        let mut d = self.dm();
        let Some(first) = d.history.undo.iter().position(|g| g.id > before) else {
            return;
        };
        if d.history.undo.len() - first < 2 {
            return;
        }
        let mut steps = d.history.undo.drain(first..);
        let mut merged = steps.next().expect("at least two steps");
        for s in steps {
            merged.edits.extend(s.edits);
            merged.after = s.after;
            merged.id = s.id;
        }
        merged.kind = EditKind::Other;
        d.history.undo.push(merged);
    }
}
