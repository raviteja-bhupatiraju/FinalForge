use super::*;
use ccl::extra::codeedit::{ClipboardKind, ClipboardPayload};
use std::collections::VecDeque;
use std::rc::Rc;

const MAX_ENTRIES: usize = 20;
const MAX_BYTES: usize = 1 << 20;

#[derive(Default)]
struct History {
    entries: VecDeque<ClipboardPayload>,
    bytes: usize,
}

impl History {
    fn record(&mut self, payload: &ClipboardPayload) {
        if payload.text.is_empty() || payload.text.len() > MAX_BYTES {
            return;
        }
        if let Some(index) = self.entries.iter().position(|entry| entry == payload)
            && let Some(old) = self.entries.remove(index)
        {
            self.bytes -= old.text.len();
        }
        while self.entries.len() >= MAX_ENTRIES || self.bytes + payload.text.len() > MAX_BYTES {
            if let Some(old) = self.entries.pop_back() {
                self.bytes -= old.text.len();
            }
        }
        self.bytes += payload.text.len();
        self.entries.push_front(payload.clone());
    }
}

#[derive(Default)]
pub struct ClipboardHistoryFeature {
    history: Rc<RefCell<History>>,
}

pub(crate) fn connect(ide: &Ide, app: &mut App, editor: Handle<CodeEdit>) {
    let Some(feature) = ide.feature::<ClipboardHistoryFeature>() else {
        return;
    };
    let history = feature.history.clone();
    app[editor]
        .on_copy
        .add(move |_, _, payload| history.borrow_mut().record(payload));
}

impl IdeFeature for ClipboardHistoryFeature {
    fn id(&self) -> &'static str {
        "clipboardhistory"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new("Clipboard.Show", "Clipboard History...")
                .menu("&Edit/Clipboard")
                .group(20)
                .key("Shift+Ctrl+Alt+Y"),
            CommandSpec::new("Clipboard.Clear", "Clear Clipboard History")
                .menu("&Edit/Clipboard")
                .group(20),
        ]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            "Clipboard.Clear" => {
                *self.history.borrow_mut() = History::default();
                ide.set_status(app, "Clipboard history cleared.");
            }
            "Clipboard.Show" => self.show(ide, app),
            _ => {}
        }
    }
}

impl ClipboardHistoryFeature {
    fn show(&self, ide: &mut Ide, app: &mut App) {
        let entries: Vec<_> = self.history.borrow().entries.iter().cloned().collect();
        if entries.is_empty() {
            return ide.set_status(
                app,
                "Clipboard history is empty. Copy or cut text in an editor first.",
            );
        }
        let Some(destination) = ide.active_editor(app) else {
            return ide.set_status(app, "Open a code editor to paste from clipboard history.");
        };
        let rows = entries
            .iter()
            .map(|entry| {
                let kind = match entry.kind {
                    ClipboardKind::Selection => "Selection",
                    ClipboardKind::WholeLines => "Whole lines",
                };
                let preview: String = entry
                    .text
                    .chars()
                    .take(120)
                    .map(|c| match c {
                        '\n' | '\r' => '↵',
                        c if c.is_control() => ' ',
                        c => c,
                    })
                    .collect();
                format!("{kind} · {} bytes  {preview}", entry.text.len())
            })
            .collect();
        let focus = app.focused();
        let chosen = super::super::code::quick_pick_dialog(
            app,
            "Clipboard History",
            "Filter copied text; Enter pastes; Esc cancels",
            rows,
            false,
        );
        let present = ide.docs.iter().any(|doc| doc.editor == destination)
            && app.get::<CodeEdit>(destination).is_some();
        let Some(payload) = chosen.and_then(|index| entries.get(index)) else {
            if let Some(focus) = focus.filter(|id| app.exists(*id)) {
                app.set_focus(focus);
            }
            return;
        };
        if !present {
            return ide.set_status(
                app,
                "The destination editor was closed. Nothing was pasted.",
            );
        }
        app.set_focus(destination.id());
        if app[destination].read_only() {
            return ide.set_status(
                app,
                "The destination editor is read-only. Nothing was pasted.",
            );
        }
        app.with_taken_as::<CodeEdit, _>(destination, |app, editor| {
            editor.paste_payload(app, payload)
        });
    }
}

#[cfg(test)]
mod tests;
