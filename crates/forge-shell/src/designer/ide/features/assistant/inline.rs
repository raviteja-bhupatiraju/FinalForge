//! Inline completions: after a pause in typing, the text before and after
//! the caret goes to the model (a fill-in-the-middle prompt, `ai::inline`)
//! and its suggestion shows as ghost text at the caret (the first line
//! at the caret, before the rest of the line, which moves right; the
//! others as dimmed rows below).  Tab accepts it, Esc
//! dismisses it, Alt+] asks for another, Alt+\ asks at once; moving the
//! caret or typing on dismisses it.  Off by default (A&I > Inline
//! Completions, Tools > Options > AI Completions), per language.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use super::*;
use crate::ai::inline as fim;
use crate::designer::assistant;
use ccl::extra::{CodeEdit, TextPos};

/// The decorations layer.
pub const LAYER: &str = "ai";

/// Settings.
pub const SET_ON: &str = "ai.inline";
pub const SET_DELAY: &str = "ai.inline_delay";
pub const SET_TOKENS: &str = "ai.inline_max_tokens";
pub const SET_LANGS: &str = "ai.inline_langs";
pub const SET_MODEL: &str = "ai.inline_model";

const GHOST: Color = Color::Rgb(0x8a, 0x8a, 0x8a);

/// What the editors' key handlers share with the feature.
#[derive(Default)]
pub struct Shared {
    /// The suggestion shown: its editor, where, the text.
    pub shown: Option<(ComponentId, TextPos, String)>,
    /// The last edit: its editor and when.
    pub changed: Option<(ComponentId, Instant)>,
    /// A suggestion was accepted (Tab) or dismissed (Esc) by a key.
    pub accepted: usize,
    pub dismissed: usize,
}

struct Pending {
    editor: ComponentId,
    pos: TextPos,
    /// The editor's text version it was asked for.
    version: u64,
    stop: Arc<AtomicBool>,
    rx: Receiver<Result<String, String>>,
    /// Another suggestion than these (Alt+]).
    more: bool,
}

/// The inline completion state of the assistant feature.
#[derive(Default)]
pub struct Inline {
    pub shared: Rc<RefCell<Shared>>,
    pending: Option<Pending>,
    /// The suggestions for the caret where they were asked, and the one
    /// shown.
    suggestions: Vec<String>,
    index: usize,
    /// Where the suggestions are for (editor, caret, text version).
    at: Option<(ComponentId, TextPos, u64)>,
    /// The caret the last request was for (no repeat while it stays).
    asked_for: Option<(ComponentId, TextPos, u64)>,
    pub requests: usize,
    pub last_error: Option<String>,
}

impl Inline {
    pub fn enabled(ide: &Ide) -> bool {
        ide.feature_setting(SET_ON) == Some("true")
    }

    /// Hooks a new editor's keys and edits.
    pub fn attach(&self, editor: Handle<CodeEdit>, app: &mut App) {
        let shared = self.shared.clone();
        app[editor].on_change.add(move |_app, sender, _| {
            shared.borrow_mut().changed = Some((sender.base().id(), Instant::now()));
        });
        let shared = self.shared.clone();
        app[editor].ctl.on_key_down.add(move |app, sender, a| {
            let id = sender.base().id();
            let Some(key) = a.key else { return };
            let shown = shared.borrow().shown.clone();
            let Some((ed, pos, text)) = shown.filter(|(ed, _, _)| *ed == id) else {
                return;
            };
            let _ = ed;
            let Some(e) = sender.downcast_mut::<CodeEdit>() else {
                return;
            };
            if e.caret() != pos || !e.selected_text().is_empty() {
                return;
            }
            if key == VirtualKey::TAB && a.shift.is_empty() {
                a.key = None;
                e.set_decorations(LAYER, Decorations::default());
                e.insert_text(app, &text);
                let mut s = shared.borrow_mut();
                s.shown = None;
                s.accepted += 1;
            } else if key == VirtualKey::ESCAPE {
                a.key = None;
                e.set_decorations(LAYER, Decorations::default());
                let mut s = shared.borrow_mut();
                s.shown = None;
                s.dismissed += 1;
            }
        });
    }

    fn clear(&mut self, ide: &mut Ide, app: &mut App) {
        if let Some((ed, _, _)) = self.shared.borrow_mut().shown.take()
            && let Some(e) = app.get_mut::<CodeEdit>(ed)
        {
            e.set_decorations(LAYER, Decorations::default());
        }
        self.suggestions.clear();
        self.index = 0;
        self.at = None;
        let _ = ide;
    }

    fn cancel(&mut self) {
        if let Some(p) = self.pending.take() {
            p.stop.store(true, Ordering::SeqCst);
        }
    }

    /// The active editor, its path and caret, when completing makes sense
    /// there: no selection, and not inside a word (the ghost text shows at
    /// the caret, before the rest of the line).
    fn target(ide: &Ide, app: &App) -> Option<(Handle<CodeEdit>, PathBuf, TextPos)> {
        let i = ide.active_doc(app)?;
        let (path, editor) = (ide.docs[i].path.clone(), ide.docs[i].editor);
        let e = &app[editor];
        if !e.selected_text().is_empty() {
            return None;
        }
        let pos = e.caret();
        let line = e.line_text(pos.line);
        if !fim::completes_at(&line, pos.col) {
            return None;
        }
        Some((editor, path, pos))
    }

    fn language_of(path: &std::path::Path) -> String {
        crate::lang::for_path(path)
            .map(|l| l.id().to_string())
            .unwrap_or_else(|| {
                path.extension()
                    .map(|e| e.to_string_lossy().to_string())
                    .unwrap_or_default()
            })
    }

    /// Asks the model for a suggestion at the caret (`more`: another one).
    pub fn request(&mut self, ide: &mut Ide, app: &mut App, more: bool, forced: bool) {
        let Some((editor, path, pos)) = Self::target(ide, app) else {
            if forced {
                ide.set_status(
                    app,
                    "Inline completions work between words (not inside one), without a selection.",
                );
            }
            return;
        };
        let lang = Self::language_of(&path);
        if !forced && !fim::language_enabled(ide.feature_setting(SET_LANGS).unwrap_or(""), &lang) {
            return;
        }
        let config = ide.assistant.config.clone();
        if config.model.trim().is_empty() {
            return;
        }
        self.cancel();
        let text = app[editor].text();
        let lines: Vec<&str> = text.split('\n').collect();
        let mut prefix: String = lines[..pos.line.min(lines.len())]
            .iter()
            .map(|l| format!("{l}\n"))
            .collect();
        let cur = lines.get(pos.line).copied().unwrap_or_default();
        let split = cur
            .char_indices()
            .nth(pos.col)
            .map_or(cur.len(), |(b, _)| b);
        prefix.push_str(&cur[..split]);
        let mut suffix = cur[split..].to_string();
        for l in lines.iter().skip(pos.line + 1) {
            suffix.push('\n');
            suffix.push_str(l);
        }
        let file = ide
            .project_root
            .as_ref()
            .and_then(|r| path.strip_prefix(r).ok())
            .unwrap_or(&path)
            .display()
            .to_string();
        let mut messages = fim::messages(&lang, &file, &prefix, &suffix);
        if more && !self.suggestions.is_empty() {
            let shown: Vec<String> = self
                .suggestions
                .iter()
                .map(|s| format!("---\n{s}"))
                .collect();
            messages[1]["content"] = serde_json::json!(format!(
                "{}\n\nGive a different completion than these:\n{}",
                messages[1]["content"].as_str().unwrap_or_default(),
                shown.join("\n")
            ));
        }
        let max_tokens: u32 = ide
            .feature_setting(SET_TOKENS)
            .and_then(|v| v.parse().ok())
            .unwrap_or(256);
        let model = ide.feature_setting(SET_MODEL).unwrap_or("").to_string();
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let (st, pre, suf) = (stop.clone(), prefix.clone(), suffix.clone());
        let sender = app.sender();
        std::thread::spawn(move || {
            let r = assistant::stream_with(
                &config,
                &model,
                &messages,
                &[],
                max_tokens,
                &st,
                &mut |_| {},
            )
            .map(|r| fim::clean(&r.text, &pre, &suf));
            let _ = tx.send(r);
            // Wake the idle loop.
            sender.queue(|_| {});
        });
        self.requests += 1;
        let version = app[editor].version();
        self.asked_for = Some((editor.id(), pos, version));
        self.pending = Some(Pending {
            editor: editor.id(),
            pos,
            version,
            stop,
            rx,
            more,
        });
        ide.set_status_item(app, super::STATUS, "AI \u{2026}");
    }

    /// Every idle tick: a finished request is shown, a stale suggestion
    /// dismissed, a pause in typing asks.
    pub fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        // Nothing shown, nothing asked, and off: nothing to look at.
        if self.pending.is_none()
            && self.at.is_none()
            && self.suggestions.is_empty()
            && !Self::enabled(ide)
        {
            return;
        }
        // The text's version, not the text: this runs on every idle tick.
        let cur = Self::target(ide, app).map(|(e, _, pos)| (e.id(), pos, app[e].version()));
        // A suggestion no longer at the caret goes.
        if self.at.is_some() && self.at != cur {
            self.clear(ide, app);
        }
        if self.shared.borrow().shown.is_none() && !self.suggestions.is_empty() && self.at == cur {
            // Dismissed or accepted by a key.
            self.suggestions.clear();
            self.at = None;
        }
        if let Some(p) = &self.pending {
            if cur != Some((p.editor, p.pos, p.version)) {
                self.cancel();
                ide.set_status_item(app, super::STATUS, Self::status(ide));
            } else if let Ok(r) = p.rx.try_recv() {
                let more = p.more;
                self.pending = None;
                ide.set_status_item(app, super::STATUS, Self::status(ide));
                match r {
                    Ok(s) if !s.is_empty() => {
                        if !more {
                            self.suggestions.clear();
                        }
                        if !self.suggestions.contains(&s) {
                            self.suggestions.push(s);
                        }
                        self.index = self.suggestions.len() - 1;
                        self.at = cur;
                        self.show(ide, app);
                    }
                    Ok(_) => {}
                    Err(e) => {
                        if e != "stopped" {
                            ide.set_status(app, format!("Inline completion: {e}"));
                            self.last_error = Some(e);
                        }
                    }
                }
            }
            return;
        }
        if !Self::enabled(ide) {
            return;
        }
        // A pause after typing.
        let delay = Duration::from_millis(
            ide.feature_setting(SET_DELAY)
                .and_then(|v| v.parse().ok())
                .unwrap_or(600),
        );
        let changed = self.shared.borrow().changed;
        if let (Some((ed, t)), Some(c)) = (changed, cur)
            && ed == c.0
            && t.elapsed() >= delay
            && self.asked_for != Some(c)
            && self.shared.borrow().shown.is_none()
        {
            self.shared.borrow_mut().changed = None;
            self.request(ide, app, false, false);
        }
    }

    fn show(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((ed, pos, _)) = self.at else { return };
        let Some(text) = self.suggestions.get(self.index).cloned() else {
            return;
        };
        let Some(e) = app.get_mut::<CodeEdit>(ed) else {
            return;
        };
        let mut d = Decorations::default();
        let mut lines = text.split('\n');
        let first = lines.next().unwrap_or_default();
        // The first line at the caret (the rest of the line moves right).
        let mut g = GhostText::at(pos.line, pos.col, first);
        g.color = Some(GHOST);
        d.ghost.push(g);
        if self.suggestions.len() > 1 {
            let mut n = GhostText::new(
                pos.line,
                format!("({}/{} Alt+])", self.index + 1, self.suggestions.len()),
            );
            n.color = Some(GHOST);
            d.ghost.push(n);
        }
        let rest: Vec<&str> = lines.collect();
        let below = pos.line + 1;
        if !rest.is_empty() && below < e.line_count() {
            for l in &rest {
                let mut v = VirtualLine::new(below, l.to_string());
                v.color = Some(GHOST);
                d.virtual_lines.push(v);
            }
        }
        e.set_decorations(LAYER, d);
        self.shared.borrow_mut().shown = Some((ed, pos, text));
        ide.set_status(
            app,
            "AI suggestion: Tab accepts, Esc dismisses, Alt+] shows another.",
        );
    }

    /// Alt+]: the next suggestion (asked for when there is only one).
    pub fn next(&mut self, ide: &mut Ide, app: &mut App) {
        if self.suggestions.len() > 1 && self.shared.borrow().shown.is_some() {
            self.index = (self.index + 1) % self.suggestions.len();
            self.show(ide, app);
        } else {
            self.request(ide, app, true, true);
        }
    }

    pub fn status(ide: &Ide) -> &'static str {
        if Self::enabled(ide) {
            "AI inline: on"
        } else {
            "AI inline: off"
        }
    }

    /// The suggestion shown (tests).
    pub fn shown(&self) -> Option<String> {
        self.shared
            .borrow()
            .shown
            .as_ref()
            .map(|(_, _, t)| t.clone())
    }

    pub fn is_pending(&self) -> bool {
        self.pending.is_some()
    }
}
