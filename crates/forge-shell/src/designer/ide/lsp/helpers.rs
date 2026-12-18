//! Conversions between the editor's and the server's types, and the small free functions of the sessions.

use super::*;

pub(in super::super) fn cp(p: TextPos) -> CharPos {
    CharPos::new(p.line as u32, p.col as u32)
}

pub(in super::super) fn tp(c: CharPos) -> TextPos {
    TextPos::new(c.line as usize, c.col as usize)
}

pub(in super::super) fn tr(r: CharRange) -> TextRange {
    TextRange::new(tp(r.start), tp(r.end))
}

/// Hover and documentation text as markdown.
pub fn markup_text(d: &lt::Documentation) -> String {
    match d {
        lt::Documentation::String(s) => s.clone(),
        lt::Documentation::MarkupContent(m) => m.value.clone(),
    }
}

pub fn marked_string(m: &lt::MarkedString) -> String {
    match m {
        lt::MarkedString::String(s) => s.clone(),
        lt::MarkedString::LanguageString(l) => format!("```{}\n{}\n```", l.language, l.value),
    }
}

pub fn severity(s: Option<lt::DiagnosticSeverity>) -> DiagnosticSeverity {
    match s {
        Some(lt::DiagnosticSeverity::WARNING) => DiagnosticSeverity::Warning,
        Some(lt::DiagnosticSeverity::INFORMATION) => DiagnosticSeverity::Info,
        Some(lt::DiagnosticSeverity::HINT) => DiagnosticSeverity::Hint,
        _ => DiagnosticSeverity::Error,
    }
}

pub fn severity_name(s: Option<lt::DiagnosticSeverity>) -> &'static str {
    match s {
        Some(lt::DiagnosticSeverity::WARNING) => "Warning",
        Some(lt::DiagnosticSeverity::INFORMATION) => "Info",
        Some(lt::DiagnosticSeverity::HINT) => "Hint",
        _ => "Error",
    }
}

pub fn code_text(c: &Option<lt::NumberOrString>) -> Option<String> {
    c.as_ref().map(|c| match c {
        lt::NumberOrString::Number(n) => n.to_string(),
        lt::NumberOrString::String(s) => s.clone(),
    })
}

/// The kind number of an LSP enum-like value.
pub fn kind_number<T: serde::Serialize>(k: &T) -> u32 {
    serde_json::to_value(k)
        .ok()
        .and_then(|v| v.as_u64())
        .unwrap_or(1) as u32
}

/// The char range `[a, b)` of a signature label from offsets in the
/// server's encoding.
pub fn label_range(label: &str, a: u32, b: u32, enc: crate::lsp::Encoding) -> (usize, usize) {
    use crate::lsp::Encoding;
    if enc == Encoding::Utf32 {
        return (a as usize, (b as usize).max(a as usize));
    }
    let mut units = 0u32;
    let (mut ca, mut cb) = (label.chars().count(), label.chars().count());
    for (i, c) in label.chars().enumerate() {
        if units == a {
            ca = i;
        }
        if units == b {
            cb = i;
            break;
        }
        units += (if enc == Encoding::Utf16 {
            c.len_utf16()
        } else {
            c.len_utf8()
        }) as u32;
    }
    (ca, cb.max(ca))
}

/// Forwards an editor event to the IDE once the editor is back in the
/// registry.
pub fn hook<A: Clone + 'static>(
    ev: &mut ccl::event::Event<A>,
    me: ComponentId,
    f: fn(&mut Ide, &mut App, ComponentId, A),
) {
    ev.set(move |app, sender, a| {
        let sid = sender.base().id();
        let a = a.clone();
        app.defer_until_back(sid, move |app| {
            // A file of another language (Python, ...) goes to its server.
            app.with_taken_as::<Ide, _>(me, |app, ide| {
                let path = ide.doc_of_editor(sid).map(|i| ide.docs[i].path.clone());
                match path.and_then(|p| ide.other_session(&p).map(|l| (p, l))) {
                    Some((p, l)) => ide.with_session(app, l, &p, |ide, app| f(ide, app, sid, a)),
                    None => f(ide, app, sid, a),
                }
            });
        });
    });
}

pub fn comp_name(c: &Option<Companion>) -> &'static str {
    c.as_ref().map_or("the companion server", |c| c.name)
}

/// Every location of a definition-style answer.
pub(in super::super) fn definition_locations(r: lt::GotoDefinitionResponse) -> Vec<lt::Location> {
    match r {
        lt::GotoDefinitionResponse::Scalar(l) => vec![l],
        lt::GotoDefinitionResponse::Array(a) => a,
        lt::GotoDefinitionResponse::Link(links) => links
            .into_iter()
            .map(|l| lt::Location {
                uri: l.target_uri,
                range: l.target_selection_range,
            })
            .collect(),
    }
}

/// A short word for a symbol's kind, as VS Code's outline labels it.
pub(in super::super) fn symbol_kind_name(k: lt::SymbolKind) -> &'static str {
    match k {
        lt::SymbolKind::FUNCTION => "fn",
        lt::SymbolKind::METHOD => "method",
        lt::SymbolKind::STRUCT => "struct",
        lt::SymbolKind::ENUM => "enum",
        lt::SymbolKind::ENUM_MEMBER => "variant",
        lt::SymbolKind::INTERFACE => "trait",
        lt::SymbolKind::MODULE | lt::SymbolKind::NAMESPACE => "mod",
        lt::SymbolKind::CONSTANT => "const",
        lt::SymbolKind::FIELD | lt::SymbolKind::PROPERTY => "field",
        lt::SymbolKind::TYPE_PARAMETER => "type",
        lt::SymbolKind::VARIABLE => "let",
        lt::SymbolKind::OBJECT => "impl",
        lt::SymbolKind::CLASS => "type",
        _ => "symbol",
    }
}

/// The characters that make a server format as they are typed: its `documentOnTypeFormattingProvider`'s
/// first trigger character and the more ones.
pub(in super::super) fn on_type_triggers(caps: Option<&lt::ServerCapabilities>) -> Vec<char> {
    let Some(p) = caps.and_then(|k| k.document_on_type_formatting_provider.as_ref()) else {
        return Vec::new();
    };
    std::iter::once(p.first_trigger_character.as_str())
        .chain(
            p.more_trigger_character
                .iter()
                .flatten()
                .map(String::as_str),
        )
        .filter_map(|t| t.chars().next())
        .collect()
}

/// Whether a language server's status text says it is busy (the dot pulses).
pub fn lsp_working(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    ![
        "crashed",
        "not found",
        "no answer",
        "could not",
        "wrong version",
    ]
    .iter()
    .any(|k| t.contains(k))
        && !t.contains(": ready")
        && ["starting", "loading", "indexing", "%"]
            .iter()
            .any(|k| t.contains(k))
}

/// The status dot of a language-server panel, from what its text says: ready green, working amber, a failure
/// red, off or paused gray (the text always stays beside it).  Colors are the design tokens' severity icons.
pub fn lsp_dot(text: &str) -> Color {
    let t = text.to_ascii_lowercase();
    let sev = ccl::styles::tokens::current().severity;
    if [
        "crashed",
        "not found",
        "no answer",
        "could not",
        "wrong version",
    ]
    .iter()
    .any(|k| t.contains(k))
    {
        sev.error.icon
    } else if t.contains(": ready") {
        sev.success.icon
    } else if ["starting", "loading", "indexing", "%"]
        .iter()
        .any(|k| t.contains(k))
    {
        sev.warning.icon
    } else {
        Color::GRAY
    }
}
