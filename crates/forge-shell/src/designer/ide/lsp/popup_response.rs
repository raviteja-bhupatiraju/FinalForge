use super::*;

impl Ide {
    pub(super) fn hover_response(
        &mut self,
        app: &mut App,
        origin: RequestOrigin,
        v: serde_json::Value,
    ) {
        let Some(editor) = self.response_editor(app, &origin) else {
            return;
        };
        if app[editor].popup_request_epochs().0 != origin.popup_epochs.0 {
            return;
        }
        let Ok(hover) = LspClient::parse::<req::HoverRequest>(v) else {
            return;
        };
        let md = hover
            .map(|h| match h.contents {
                lt::HoverContents::Scalar(m) => marked_string(&m),
                lt::HoverContents::Array(a) => a
                    .iter()
                    .map(marked_string)
                    .collect::<Vec<_>>()
                    .join("\n\n---\n\n"),
                lt::HoverContents::Markup(m) => m.value,
            })
            .unwrap_or_default();
        app[editor].show_hover(origin.pos, &md);
    }

    pub(super) fn signature_response(
        &mut self,
        app: &mut App,
        origin: RequestOrigin,
        v: serde_json::Value,
    ) {
        let Some(editor) = self.response_editor(app, &origin) else {
            return;
        };
        if app[editor].caret() != origin.pos
            || app[editor].popup_request_epochs().1 != origin.popup_epochs.1
        {
            return;
        }
        let Ok(help) = LspClient::parse::<req::SignatureHelpRequest>(v) else {
            return;
        };
        let enc = self
            .lsp
            .client
            .as_ref()
            .map_or(crate::lsp::Encoding::Utf16, |c| c.position_encoding());
        match help.filter(|h| !h.signatures.is_empty()) {
            Some(h) => {
                let active = usize::try_from(h.active_signature.unwrap_or(0))
                    .unwrap_or(usize::MAX)
                    .min(h.signatures.len() - 1);
                let sig = &h.signatures[active];
                let param = sig
                    .active_parameter
                    .or(h.active_parameter)
                    .and_then(|p| usize::try_from(p).ok());
                let range = param
                    .and_then(|p| sig.parameters.as_ref()?.get(p))
                    .and_then(|p| match &p.label {
                        lt::ParameterLabel::Simple(s) => {
                            let at = sig.label.find(s.as_str())?;
                            let a = sig.label[..at].chars().count();
                            Some((a, a + s.chars().count()))
                        }
                        lt::ParameterLabel::LabelOffsets([a, b]) => {
                            Some(label_range(&sig.label, *a, *b, enc))
                        }
                    });
                let doc = sig.documentation.as_ref().map(markup_text);
                app[editor].show_signature(
                    &sig.label,
                    doc.as_deref(),
                    range,
                    (active + 1, h.signatures.len()),
                );
            }
            None => app[editor].hide_signature(),
        }
    }
}
