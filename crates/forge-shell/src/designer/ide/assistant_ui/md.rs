//! The transcript as the pane shows it: assistant messages as rendered
//! Markdown, every other line of the chat (the questions, tool cards,
//! diffs, errors) as a tinted row.  Links open in the browser or the
//! editor; code blocks offer Copy, Insert at cursor and Apply.

use super::*;
use ccl::extra::{ButtonArgs, LinkKind, MdDoc, RowGlyph, RowSpec};

/// The row a transcript line shows as.
pub fn row_spec(
    kind: LineKind,
    text: &str,
    tag: u64,
    pal: &crate::ai::palette::Palette,
) -> RowSpec {
    let tint = |c| crate::ai::palette::color(c);
    let (blue, purple, green, red, amber, gray) = (
        tint(pal.blue),
        tint(pal.purple),
        tint(pal.green),
        tint(pal.red),
        tint(pal.amber),
        tint(pal.gray),
    );
    let text_color = tint(pal.text);
    let muted = ccl::graphics::blend_colors(text_color, tint(pal.bg), 0.38);
    let mut r = RowSpec {
        text: text.replace('`', ""),
        tag: 0,
        ..Default::default()
    };
    match kind {
        LineKind::UserHead => {
            r.bg = Some(tint(pal.user));
            r.bold = true;
            r.glyph = Some((RowGlyph::Dot, blue));
            r.tip = "You".into();
        }
        LineKind::User => {
            r.bg = Some(tint(pal.user));
            r.text = text.to_string();
        }
        LineKind::AssistantHead => {
            r.bold = true;
            r.glyph = Some((RowGlyph::Diamond, purple));
            r.tip = "Assistant".into();
        }
        LineKind::Card(_, s) => {
            let (c, bg) = match s {
                ToolStatus::Ok => (green, tint(pal.card)),
                ToolStatus::Failed => (red, tint(pal.failed)),
                ToolStatus::Denied => (amber, tint(pal.failed)),
                ToolStatus::Waiting => (amber, tint(pal.retry)),
                ToolStatus::Running => (gray, tint(pal.card)),
            };
            let g = match s {
                ToolStatus::Ok | ToolStatus::Failed => RowGlyph::Char(s.glyph()),
                ToolStatus::Waiting => RowGlyph::Diamond,
                ToolStatus::Running => RowGlyph::Ring,
                ToolStatus::Denied => RowGlyph::Square,
            };
            r.bg = Some(bg);
            r.glyph = Some((g, c));
            r.mono = true;
            r.tag = tag;
            r.tip = "Click to open or close".into();
            r.text = text.to_string();
        }
        LineKind::Detail => {
            r.bg = Some(tint(pal.detail));
            r.mono = true;
            r.text = text.to_string();
        }
        LineKind::Added => {
            r.bg = Some(tint(pal.added));
            r.mono = true;
            r.glyph = Some((RowGlyph::Char('+'), green));
            r.text = text.to_string();
        }
        LineKind::Removed => {
            r.bg = Some(tint(pal.removed));
            r.mono = true;
            r.glyph = Some((RowGlyph::Char('\u{2212}'), red));
            r.text = text.to_string();
        }
        LineKind::ErrorHead => {
            r.bg = Some(tint(pal.error));
            r.bold = true;
            r.glyph = Some((RowGlyph::Char('!'), red));
            r.tip = "Error".into();
        }
        LineKind::Error => r.bg = Some(tint(pal.error)),
        LineKind::Retry => {
            r.bg = Some(tint(pal.retry));
            r.glyph = Some((RowGlyph::Run, amber));
            r.tag = tag;
            r.tip = "Try again (Ctrl+R)".into();
        }
        LineKind::Activity => {
            r.bg = Some(tint(pal.live));
            r.glyph = Some((RowGlyph::Dot, purple));
            r.tip = "Working".into();
        }
        LineKind::Suggestion(_) => {
            r.bg = Some(tint(pal.suggest));
            r.glyph = Some((RowGlyph::Run, blue));
            r.tag = tag;
            r.tip = "Click to ask".into();
            r.text = text.to_string();
        }
        LineKind::Title => {
            r.bold = true;
            r.glyph = Some((RowGlyph::Diamond, purple));
        }
        LineKind::Note => {
            r.glyph = Some((RowGlyph::Ring, gray));
            r.fg = Some(muted);
            r.italic = true;
        }
        LineKind::Muted => r.fg = Some(muted),
        LineKind::Blank => {
            r.text = String::new();
            r.spacer = 8;
        }
        LineKind::Plain | LineKind::Markdown(_) => r.text = text.to_string(),
    }
    r
}

impl Ide {
    /// The documents the view shows for `r`; documents of rows and
    /// messages that did not change are the same objects as before (they
    /// keep their layout).
    pub fn build_items(&mut self, r: &Rendered, live_text: Option<&str>) -> Vec<MdDoc> {
        let pal =
            crate::ai::palette::Palette::of(crate::ai::palette::Look::current(self.dark_editors()));
        let mut out = Vec::with_capacity(r.kinds.len());
        let mut live_doc = None;
        let mut next_rows = std::collections::HashMap::new();
        for (i, kind) in r.kinds.iter().enumerate() {
            match *kind {
                LineKind::Markdown(e) => {
                    let src = if e == usize::MAX {
                        live_text.unwrap_or_default().trim_end().to_string()
                    } else {
                        match self.assistant.chat.entries.get(e) {
                            Some(Entry::Assistant { text }) => text.trim().to_string(),
                            _ => r.line_text(i).to_string(),
                        }
                    };
                    let doc = self
                        .assistant
                        .md_docs
                        .entry(e)
                        .or_insert_with(|| MdDoc::new(""))
                        .clone();
                    doc.set_text(&src);
                    if e == usize::MAX {
                        live_doc = Some(doc.clone());
                    }
                    out.push(doc);
                }
                k => {
                    let spec = row_spec(k, r.line_text(i), i as u64 + 1, &pal);
                    let doc = match self.assistant.row_docs.remove(&i) {
                        Some((old, d)) if old == spec => d,
                        _ => MdDoc::row(spec.clone()),
                    };
                    next_rows.insert(i, (spec, doc.clone()));
                    out.push(doc);
                }
            }
        }
        self.assistant.row_docs = next_rows;
        if live_doc.is_none() {
            self.assistant.md_docs.remove(&usize::MAX);
        }
        // Messages of a chat that is gone.
        let n = self.assistant.chat.entries.len();
        self.assistant
            .md_docs
            .retain(|e, _| *e == usize::MAX || *e < n);
        self.assistant.live_doc = live_doc;
        out
    }

    /// Opens a link of a reply: web links in the browser, files (with
    /// `path:line`) in the editor.
    pub fn assistant_open_link(&mut self, app: &mut App, url: &str, kind: LinkKind) {
        match kind {
            LinkKind::Web => {
                open_external(url);
                self.set_status(app, format!("Opening {url} in the browser."));
            }
            LinkKind::File { path, line, col } => {
                let p = std::path::PathBuf::from(&path);
                let full = if p.is_absolute() {
                    p
                } else {
                    match self.tool_path(&path) {
                        Ok(f) => f,
                        Err(_) => self.project_root.clone().unwrap_or_default().join(&path),
                    }
                };
                if full.is_file() {
                    let at = line.map(|l| {
                        ccl::extra::TextPos::new(
                            l.saturating_sub(1),
                            col.unwrap_or(1).saturating_sub(1),
                        )
                    });
                    self.open_file(app, &full, at);
                } else {
                    self.set_status(app, format!("{path} was not found in the project."));
                }
            }
            LinkKind::Anchor => {}
            LinkKind::Blocked => self.set_status(
                app,
                format!("The link {url} is not opened: only web addresses and project files are."),
            ),
        }
    }

    /// A button of a code block: Insert at the cursor, Apply to a file.
    pub fn assistant_code_button(&mut self, app: &mut App, a: ButtonArgs) {
        use ccl::extra::markdownview::Action;
        match a.action {
            Action::Copy => self.set_status(app, "Copied the code."),
            Action::Insert => match self.active_editor(app) {
                Some(ed) => {
                    let code = a.code.clone();
                    app.with_taken_as::<CodeEdit, _>(ed.id(), |app, e| e.insert_text(app, &code));
                    self.set_status(app, "Inserted the code at the cursor.");
                }
                None => self.set_status(
                    app,
                    "Open a file in the editor first: the code is inserted at its cursor.",
                ),
            },
            Action::Apply => {
                let Some(path) = a.path.clone() else { return };
                let mut code = a.code.clone();
                if !code.ends_with('\n') {
                    code.push('\n');
                }
                let args = json!({ "path": path, "content": code });
                let me = self.me();
                self.call_tool_guarded(
                    app,
                    super::Caller::Assistant,
                    "write_file",
                    &args,
                    Box::new(move |app, r| {
                        let msg = match r {
                            Ok(m) => m,
                            Err(e) => e,
                        };
                        app.with_taken_as::<Ide, _>(me, |app, ide| ide.set_status(app, msg));
                    }),
                );
            }
            Action::ShowMore => {}
        }
    }

    /// The right-click menu of the transcript at client point `pos`
    /// (-1, -1: from the keyboard).
    pub fn assistant_context_menu(&mut self, app: &mut App, pos: ccl::types::Point) {
        let Some(t) = self.assistant.transcript else {
            return;
        };
        let me = self.me();
        let (info, has_sel) = {
            let v = &app[t];
            (
                if pos.x >= 0 {
                    v.hit_info(app, pos.x, pos.y)
                } else {
                    None
                },
                v.has_selection(),
            )
        };
        let popup = app.create::<PopupMenu>(Some(me));
        let mut entries: Vec<(&str, bool)> =
            vec![("&Copy", has_sel), ("Copy as Mar&kdown", has_sel)];
        let msg = info.as_ref().is_some_and(|i| !i.is_row);
        entries.push(("Copy &Message", msg));
        if info.as_ref().is_some_and(|i| i.code.is_some()) {
            entries.push(("Copy Co&de", true));
        }
        if info.as_ref().is_some_and(|i| i.link.is_some()) {
            entries.push(("&Open Link", true));
            entries.push(("Copy &Link Address", true));
        }
        entries.push((
            "Copy C&hat as Markdown",
            !self.assistant.chat.entries.is_empty(),
        ));
        entries.push(("Select &All", true));
        let ids: Vec<ComponentId> = entries
            .iter()
            .map(|(c, on)| {
                let it = app.create_menu_item(Some(me), popup.id(), c);
                app[it].set_enabled(*on);
                it.id()
            })
            .collect();
        let at = if pos.x < 0 { Point::new(8, 8) } else { pos };
        let form_pos = app.client_to_form(t.id(), at);
        let chosen = app.popup(popup.id(), me, form_pos, None);
        app.destroy(popup.id());
        let Some(i) = chosen.and_then(|c| ids.iter().position(|x| *x == c)) else {
            return;
        };
        let label = entries[i].0;
        match label {
            "&Copy" => {
                app.with_taken_as::<MarkdownView, _>(t.id(), |app, v| v.copy(app, false));
            }
            "Copy as Mar&kdown" => {
                app.with_taken_as::<MarkdownView, _>(t.id(), |app, v| v.copy(app, true));
            }
            "Copy &Message" => {
                if let Some(info) = info {
                    let text = app[t].item_markdown(info.item);
                    app.set_clipboard_text(&text);
                    self.set_status(app, "Copied the message as Markdown.");
                }
            }
            "Copy Co&de" => {
                if let Some(code) = info.and_then(|i| i.code) {
                    app.set_clipboard_text(&code);
                    self.set_status(app, "Copied the code.");
                }
            }
            "&Open Link" => {
                if let Some(u) = info.and_then(|i| i.link) {
                    let kind = ccl::extra::markdownview::classify_link(&u);
                    self.assistant_open_link(app, &u, kind);
                }
            }
            "Copy &Link Address" => {
                if let Some(u) = info.and_then(|i| i.link) {
                    app.set_clipboard_text(&u);
                }
            }
            "Copy C&hat as Markdown" => {
                let text = self.assistant_export_markdown();
                app.set_clipboard_text(&text);
                self.set_status(app, "Copied the chat as Markdown.");
            }
            _ => {
                app.with_taken_as::<MarkdownView, _>(t.id(), |app, v| v.select_all(app));
            }
        }
    }

    /// The whole chat as a Markdown file's text (the export).
    pub fn assistant_export_markdown(&self) -> String {
        let mut out = format!(
            "# {}\n",
            if self.assistant.chat.title.is_empty() {
                "AI Assistant chat"
            } else {
                &self.assistant.chat.title
            }
        );
        for e in &self.assistant.chat.entries {
            match e {
                Entry::User { text } => out.push_str(&format!("\n## You\n\n{}\n", text.trim())),
                Entry::Assistant { text } => {
                    out.push_str(&format!("\n## Assistant\n\n{}\n", text.trim()))
                }
                Entry::Tool {
                    name, args, status, ..
                } => {
                    out.push_str(&format!(
                        "\n- {} `{}` {}\n",
                        status.glyph(),
                        name,
                        crate::ai::transcript::key_arg(name, args)
                    ));
                }
                Entry::Note { text } => out.push_str(&format!("\n> {}\n", text.trim())),
                Entry::Error { text, .. } => out.push_str(&format!("\n> Error: {}\n", text.trim())),
            }
        }
        out
    }
}

/// Opens `url` in the default browser.
pub fn open_external(url: &str) {
    if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:")) {
        return;
    }
    // The system's own opener (ShellExecute / open / xdg-open): no `explorer <url>` that drops the query (XCUT-13).
    ccl::utils::open_url(url);
}
