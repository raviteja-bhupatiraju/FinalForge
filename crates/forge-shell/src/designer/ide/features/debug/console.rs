//! The Debug Console's input: Enter evaluates (Shift+Enter adds a line:
//! several lines go as one expression or command), Up and Down recall
//! earlier entries, Ctrl+Space or Tab completes from the adapter's
//! `completions` and the paused frame's variables (CodeLLDB completes only
//! its own commands), in a list above the input.

use super::*;
use crate::debug::session::CompletionItem;
use ccl::stdctrls::Memo;

/// Entries the history keeps.
const HISTORY_MAX: usize = 200;

/// A completion offered: what replaces which characters of the input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub label: String,
    pub insert: String,
    /// The characters replaced: from `start` (0-based), `len` of them.
    pub start: usize,
    pub len: usize,
}

/// The console's history and completions.
#[derive(Default)]
pub struct ConsoleState {
    pub history: Vec<String>,
    /// Where Up/Down are in the history (`None`: past the end).
    pos: Option<usize>,
    pub offers: Vec<Offer>,
}

impl ConsoleState {
    /// Remembers `entry` (once, at the end).
    pub fn remember(&mut self, entry: &str) {
        let e = entry.trim();
        if e.is_empty() {
            return;
        }
        self.history.retain(|h| h != e);
        self.history.push(e.to_string());
        if self.history.len() > HISTORY_MAX {
            self.history.remove(0);
        }
        self.pos = None;
    }

    /// The entry before (`back`) or after the one shown.
    pub fn recall(&mut self, back: bool) -> Option<String> {
        if self.history.is_empty() {
            return None;
        }
        let n = self.history.len();
        self.pos = match (self.pos, back) {
            (None, true) => Some(n - 1),
            (None, false) => return None,
            (Some(0), true) => Some(0),
            (Some(i), true) => Some(i - 1),
            (Some(i), false) if i + 1 >= n => None,
            (Some(i), false) => Some(i + 1),
        };
        Some(
            self.pos
                .map(|i| self.history[i].clone())
                .unwrap_or_default(),
        )
    }
}

/// The word before `column` of `text` (identifier characters and `.`,
/// `:`) and where it starts.
pub fn word_before(text: &str, column: usize) -> (usize, String) {
    let chars: Vec<char> = text.chars().collect();
    let col = column.min(chars.len());
    let mut start = col;
    while start > 0 && (chars[start - 1].is_alphanumeric() || chars[start - 1] == '_') {
        start -= 1;
    }
    (start, chars[start..col].iter().collect())
}

/// The offers for `text` with the caret at `column`: the adapter's
/// `items`, then `names` (the frame's variables, the watches) that start
/// with the word before the caret; each once.
pub fn offers(text: &str, column: usize, items: &[CompletionItem], names: &[String]) -> Vec<Offer> {
    let (start, word) = word_before(text, column);
    let mut out: Vec<Offer> = Vec::new();
    for it in items {
        let insert = it.text.clone().unwrap_or_else(|| it.label.clone());
        // Adapters count `start` differently (CodeLLDB from the command
        // after the backtick): the word before the caret is replaced.
        if !out.iter().any(|o| o.insert == insert) {
            out.push(Offer {
                label: it.label.clone(),
                insert,
                start,
                len: column - start,
            });
        }
    }
    let lower = word.to_lowercase();
    for n in names {
        if n.to_lowercase().starts_with(&lower) && *n != word && !out.iter().any(|o| o.insert == *n)
        {
            out.push(Offer {
                label: n.clone(),
                insert: n.clone(),
                start,
                len: column - start,
            });
        }
    }
    out
}

/// `text` with `offer` applied: the new text and the caret.
pub fn apply_offer(text: &str, offer: &Offer) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    let start = offer.start.min(chars.len());
    let end = (offer.start + offer.len).min(chars.len());
    let mut out: String = chars[..start].iter().collect();
    out.push_str(&offer.insert);
    let caret = out.chars().count();
    out.extend(chars[end..].iter());
    (out, caret)
}

impl DebugFeature {
    /// The input's keys (see the module docs).
    pub(super) fn hook_console_input(app: &mut App, me: ComponentId, input: Handle<Memo>) {
        app[input].ctl.on_key_down.set(move |app, sender, a| {
            let sid = sender.base().id();
            let shift = a.shift.contains(ShiftKey::Shift);
            let ctrl = a.shift.contains(ShiftKey::Ctrl);
            let key = a.key;
            let multi = app
                .get::<Memo>(sid)
                .is_some_and(|m| m.text().trim_end_matches(['\r', '\n']).contains('\n'));
            let listing = features::with_feature::<DebugFeature, _>(app, me, |d, _, app| {
                d.completions_shown(app)
            })
            .unwrap_or(false);
            let what = match key {
                Some(VirtualKey::RETURN) if !shift => {
                    Some(if listing { "accept" } else { "evaluate" })
                }
                Some(VirtualKey::TAB) if !shift => {
                    Some(if listing { "accept" } else { "complete" })
                }
                Some(VirtualKey::SPACE) if ctrl => Some("complete"),
                Some(VirtualKey::ESCAPE) if listing => Some("hide"),
                Some(VirtualKey::UP) if listing => Some("list-up"),
                Some(VirtualKey::DOWN) if listing => Some("list-down"),
                Some(VirtualKey::UP) if !multi => Some("back"),
                Some(VirtualKey::DOWN) if !multi => Some("forward"),
                _ => None,
            };
            let Some(what) = what else {
                if key == Some(VirtualKey::RETURN) {
                    // Shift+Enter: a new line; the input grows.
                    app.defer_until_back(sid, move |app| {
                        features::with_feature::<DebugFeature, _>(app, me, |d, _, app| {
                            d.fit_console_input(app)
                        });
                    });
                }
                return;
            };
            a.key = None;
            app.defer_until_back(sid, move |app| {
                features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                    d.console_key(ide, app, what)
                });
            });
        });
    }

    /// A key of the console's input (`evaluate`, `complete`, `accept`...).
    pub fn console_key(&mut self, ide: &mut Ide, app: &mut App, what: &str) {
        let Some(input) = self.ui.console_input else {
            return;
        };
        match what {
            "evaluate" => {
                let text = app[input].text().trim_end().to_string();
                app[input].set_text("");
                self.hide_completions(app);
                self.fit_console_input(app);
                self.console.remember(&text);
                self.console_evaluate(ide, app, &text);
            }
            "complete" => self.request_completions(ide, app),
            "accept" => self.accept_completion(ide, app),
            "hide" => self.hide_completions(app),
            "list-up" | "list-down" => {
                if let Some(l) = self.ui.completion_list {
                    let n = app[l].count() as i32;
                    let i = app[l].item_index();
                    let next = if what == "list-up" {
                        (i - 1).max(0)
                    } else {
                        (i + 1).min(n - 1)
                    };
                    app[l].set_item_index(next);
                }
            }
            "back" | "forward" => {
                if let Some(t) = self.console.recall(what == "back") {
                    app[input].set_text(&t);
                    app[input].set_sel_start(t.chars().count());
                    self.fit_console_input(app);
                }
            }
            _ => {}
        }
    }

    /// The input as tall as its lines (up to five).
    pub(super) fn fit_console_input(&mut self, app: &mut App) {
        let (Some(input), Some(bottom)) = (self.ui.console_input, self.ui.console_bottom) else {
            return;
        };
        let lines = input_text(app, input).split('\n').count().clamp(1, 5) as i32;
        app[bottom].ctl.set_height(26 + (lines - 1) * 17);
    }

    fn completions_shown(&self, app: &App) -> bool {
        self.ui
            .completion_list
            .is_some_and(|l| app[l].ctl.visible() && app[l].count() > 0)
    }

    fn hide_completions(&mut self, app: &mut App) {
        if let Some(l) = self.ui.completion_list {
            app[l].ctl.set_visible(false);
        }
        self.console.offers.clear();
    }

    /// Ctrl+Space: the adapter's completions (when it has them) and the
    /// frame's names.
    pub fn request_completions(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(input) = self.ui.console_input else {
            return;
        };
        let text = input_text(app, input);
        let column = app[input].sel_start().min(text.chars().count());
        let asks = self.session.as_ref().is_some_and(|s| {
            s.supports("supportsCompletionsRequest") && s.state() != SessionState::Ended
        });
        if asks {
            let frame = self.frame_id();
            let tag = self.tag(Tag::Completions {
                text: text.clone(),
                column,
            });
            if let Some(s) = self.session.as_mut() {
                s.completions(&text, column, frame, tag);
            }
        } else {
            self.completions_arrived(ide, app, &text, column, Vec::new());
        }
    }

    /// Names the console completes without the adapter: the frame's
    /// variables and the watches.
    fn console_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.inline_vars.iter().map(|(n, _)| n.clone()).collect();
        for v in self.ui.local_vars.values() {
            if !names.contains(&v.name) && !v.name.starts_with('[') {
                names.push(v.name.clone());
            }
        }
        for w in &self.state.watches {
            if !names.contains(w) {
                names.push(w.clone());
            }
        }
        names.sort();
        names
    }

    pub(super) fn completions_arrived(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        text: &str,
        column: usize,
        items: Vec<CompletionItem>,
    ) {
        let (Some(input), Some(list)) = (self.ui.console_input, self.ui.completion_list) else {
            return;
        };
        // The input changed meanwhile: the answer is stale.
        if input_text(app, input) != text {
            return;
        }
        let offers = offers(text, column, &items, &self.console_names());
        match offers.len() {
            0 => {
                self.hide_completions(app);
                ide.set_status(app, "No completions here.");
            }
            1 => {
                self.console.offers = offers;
                self.accept_completion(ide, app);
            }
            _ => {
                app[list]
                    .items_mut()
                    .set_from_vec(offers.iter().map(|o| o.label.clone()).collect());
                app[list].set_item_index(0);
                app[list].ctl.set_visible(true);
                self.console.offers = offers;
                ide.set_status(
                    app,
                    "Completions: Up/Down choose, Enter or Tab inserts, Esc closes.",
                );
            }
        }
    }

    /// Inserts the chosen completion.
    pub(super) fn accept_completion(&mut self, _ide: &mut Ide, app: &mut App) {
        let Some(input) = self.ui.console_input else {
            return;
        };
        let i = self
            .ui
            .completion_list
            .map_or(0, |l| app[l].item_index().max(0) as usize);
        let Some(offer) = self
            .console
            .offers
            .get(i)
            .or(self.console.offers.first())
            .cloned()
        else {
            return;
        };
        let (text, caret) = apply_offer(&input_text(app, input), &offer);
        app[input].set_text(&text);
        app[input].set_sel_start(caret);
        self.hide_completions(app);
    }

    /// The completions listed (tests).
    pub fn completion_rows(&self, app: &App) -> Vec<String> {
        self.ui
            .completion_list
            .filter(|l| app[*l].ctl.visible())
            .map(|l| app[l].items().as_slice().to_vec())
            .unwrap_or_default()
    }

    /// Types `text` into the console's input (tests).
    pub fn set_console_input(&mut self, app: &mut App, text: &str) {
        if let Some(input) = self.ui.console_input {
            app[input].set_text(text);
            app[input].set_sel_start(text.chars().count());
        }
    }

    /// The console's input (tests).
    pub fn console_input_text(&self, app: &App) -> String {
        self.ui
            .console_input
            .map(|i| input_text(app, i))
            .unwrap_or_default()
    }
}

/// The console input's text (a memo ends its last line with a newline).
pub fn input_text(app: &App, input: Handle<Memo>) -> String {
    let t = app[input].text();
    t.strip_suffix("\r\n")
        .or_else(|| t.strip_suffix('\n'))
        .unwrap_or(&t)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_history_recalls_newest_first() {
        let mut c = ConsoleState::default();
        for e in ["x", "v.len()", "x"] {
            c.remember(e);
        }
        assert_eq!(c.history, ["v.len()", "x"]);
        assert_eq!(c.recall(true).as_deref(), Some("x"));
        assert_eq!(c.recall(true).as_deref(), Some("v.len()"));
        assert_eq!(c.recall(true).as_deref(), Some("v.len()"));
        assert_eq!(c.recall(false).as_deref(), Some("x"));
        assert_eq!(c.recall(false).as_deref(), Some(""));
    }

    #[test]
    fn console_offers_complete_members_and_apply_replaces_the_word() {
        assert_eq!(word_before("self.ite", 8), (5, "ite".to_string()));
        let names = vec!["items".to_string(), "index".to_string(), "x".to_string()];
        let o = offers("self.i", 6, &[], &names);
        assert_eq!(
            o.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(),
            ["items", "index"]
        );
        assert_eq!(
            apply_offer(
                "self.i + 1",
                &Offer {
                    start: 5,
                    len: 1,
                    ..o[0].clone()
                }
            ),
            ("self.items + 1".to_string(), 10)
        );
        // The adapter's own (1-based start), first and once.
        let items = vec![CompletionItem {
            label: "frame".into(),
            text: Some("frame".into()),
            kind: None,
            start: Some(2),
            length: Some(2),
        }];
        let o = offers("`fr", 3, &items, &names);
        assert_eq!(
            o[0],
            Offer {
                label: "frame".into(),
                insert: "frame".into(),
                start: 1,
                len: 2
            }
        );
        assert_eq!(apply_offer("`fr", &o[0]).0, "`frame");
    }
}
