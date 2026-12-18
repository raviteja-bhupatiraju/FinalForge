//! One-cell symbols for what the IDE shows beside a name that is not a Lucide icon: file types, symbol kinds (outline,
//! completion), severities and tab marks. A kind either borrows the symbol of a Lucide icon (`ALIASES`) or has its own
//! (`OWN`, distinct from every symbol of `cell_icons`).

/// Kinds drawn as the icon named after the bar.
const ALIASES: &[(&str, &str)] = &[
    ("folder dir", "folder-open"),
    ("file", "file-code"),
    ("file_form form", "maximize"),
    ("file_toml toml config", "settings-2"),
    ("file_md md markdown", "clipboard-paste"),
    ("file_json json yaml data", "table-properties"),
    ("error", "circle-x"),
    ("symbol", "circle-small"),
    ("warning", "triangle-alert"),
    ("modified breakpoint", "circle-dot"),
    ("close", "x"),
    ("branch", "git-branch"),
    ("run lens", "play"),
    // The names of `glyphs::command_glyph`.
    ("new", "file-plus"),
    ("open", "folder-open"),
    ("save_all", "save-all"),
    ("expand_all", "chevrons-up-down"),
    ("collapse_all", "chevrons-down-up"),
    ("cut", "scissors"),
    ("paste", "clipboard-paste"),
    ("delete", "trash"),
    ("undo", "undo-2"),
    ("redo", "redo-2"),
    ("align_left", "align-start-vertical"),
    ("align_top", "align-start-horizontal"),
    ("same_width", "unfold-horizontal"),
    ("same_height", "unfold-vertical"),
    ("grid", "grid-3x3"),
    ("snap", "magnet"),
    ("bring_front", "bring-to-front"),
    ("send_back", "send-to-back"),
    ("inlay_hints", "lightbulb"),
    ("live_data", "activity"),
    ("debug", "bug"),
    ("stop", "square"),
    ("restart", "rotate-ccw"),
    ("step_over", "step-forward"),
    ("step_into", "corner-down-right"),
    ("step_out", "corner-down-left"),
    ("terminal", "terminal"),
    ("open_external", "external-link"),
    ("form_preview", "eye"),
];

/// Kinds with a symbol of their own.
pub(super) const OWN: &[(&str, char)] = &[
    ("file_rust", '®'),
    ("fn function method constructor", 'λ'),
    ("struct class object", 'S'),
    ("enum", 'E'),
    ("trait interface", 'T'),
    ("impl", 'I'),
    ("mod module namespace package", 'M'),
    ("const constant static", 'K'),
    ("field property", 'f'),
    ("variable var let local param parameter", 'v'),
    ("type-alias typeparameter type", 't'),
    ("macro", '¡'),
    ("keyword", 'k'),
    ("snippet", '∫'),
    ("enum-member enummember variant", 'e'),
    ("info", 'i'),
    ("hint", '∙'),
    ("question", '¿'),
    ("pin pinned", '♣'),
    ("bell", '♫'),
];

fn has(names: &str, name: &str) -> bool {
    names.split(' ').any(|n| n == name)
}

/// The symbol of kind `name`.
pub(super) fn glyph(name: &str) -> Option<char> {
    ALIASES
        .iter()
        .find_map(|(names, icon)| {
            has(names, name)
                .then(|| super::cell_icons::named(icon))
                .flatten()
        })
        .or_else(|| {
            OWN.iter()
                .find_map(|(names, g)| has(names, name).then_some(*g))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_alias_names_an_icon_with_a_symbol() {
        for (names, icon) in ALIASES {
            assert!(
                super::super::cell_icons::named(icon).is_some(),
                "{names}: {icon}"
            );
        }
    }

    #[test]
    fn kinds_resolve() {
        assert_eq!(glyph("fn"), Some('λ'));
        assert_eq!(glyph("folder"), Some('▬'));
        assert_eq!(glyph("nothing"), None);
    }
}
