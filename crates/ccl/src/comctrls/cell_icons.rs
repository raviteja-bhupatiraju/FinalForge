//! One-cell stand-ins for the bundled (Lucide) icon names on a character canvas: plain Unicode symbols of width 1
//! that the Windows console fonts (Consolas, Cascadia) draw, no nerd font needed.

/// The symbol for `IconName` spec `spec` (`play`, `heart|clRed`); `None` for a name without one.
pub fn glyph(spec: &str) -> Option<char> {
    if let Some(kind) = crate::filekind::from_reference(spec) {
        return Some(kind.glyph());
    }
    let name = spec.split('|').next()?;
    named(name).or_else(|| super::cell_kinds::glyph(name))
}

/// `caption` led by symbol `sym` and a space, as a button of a character canvas shows its glyph.
pub fn captioned(sym: Option<char>, caption: &str) -> String {
    match sym {
        Some(g) if caption.is_empty() => g.to_string(),
        Some(g) => format!("{g} {caption}"),
        None => caption.to_string(),
    }
}

/// Draws symbol `g` in the first cell of `r`, centered vertically (a character-cell canvas).
pub(crate) fn draw(
    c: &mut dyn crate::graphics::Canvas,
    r: crate::types::Rect,
    g: char,
    color: crate::types::Color,
) {
    let font = crate::types::Font::default();
    let h = c.text_height(&font);
    c.text_out(
        crate::types::Point::new(r.left, r.top + (r.height() - h) / 2),
        &g.to_string(),
        &font,
        color,
    );
}

/// The symbol of Lucide icon `name` alone (no IDE kind names).
pub(super) fn named(name: &str) -> Option<char> {
    GLYPHS
        .iter()
        .find_map(|(names, g)| names.split(' ').any(|n| n == name).then_some(*g))
}

const GLYPHS: &[(&str, char)] = &[
    // run and debug
    ("play circle-play", '►'),
    ("square box", '■'),
    ("pause", '‖'),
    ("step-forward chevrons-right footprints", '»'),
    ("rotate-ccw loader loader-circle", '↺'),
    ("circle-dot circle-dot-dashed", '●'),
    ("circle-off", '◦'),
    ("bug bug-play", '¤'),
    ("gauge", '∆'),
    ("activity", '~'),
    ("shield-check shield-ellipsis", '♠'),
    ("terminal square-terminal", '$'),
    // files and edit
    ("file-plus circle-plus", '+'),
    ("plus sliders-horizontal", '┼'),
    ("folder-open folders folder-search folder-sync", '▬'),
    (
        "file-code file file-text file-type file-search notebook",
        '◊',
    ),
    ("save printer printer-check picture-in-picture-2", '◘'),
    ("save-all", '◙'),
    (
        "database menu list list-collapse database-backup database-zap",
        '≡',
    ),
    ("copy square-dashed", '▫'),
    ("maximize panel-top panel-left panel-bottom app-window", '□'),
    ("scissors", '÷'),
    ("x circle-x", '×'),
    (
        "clipboard-paste align-left align-justify text-quote clipboard-list",
        '¶',
    ),
    ("trash trash-2", '▒'),
    ("eraser", '░'),
    ("undo-2", '←'),
    ("redo-2 log-in", '→'),
    ("refresh-cw", '↻'),
    ("arrow-up arrow-up-from-line", '↑'),
    (
        "arrow-down arrow-down-to-line import download file-down cloud-download",
        '↓',
    ),
    ("arrow-down-up calculator", '±'),
    ("arrow-right-left arrow-left-right replace", '«'),
    ("chevron-left", '‹'),
    ("chevron-right", '›'),
    ("chevrons-down inbox filter list-filter", '▼'),
    ("corner-down-left", '◄'),
    ("corner-down-right", '▸'),
    ("check check-check circle-check badge-check", '√'),
    ("list-checks square-check list-todo", '☑'),
    ("list-x", 'ø'),
    ("list-tree", '├'),
    ("list-video", 'Σ'),
    ("search timer text-search", '○'),
    ("locate-fixed", '▪'),
    ("route", 'π'),
    ("memory-stick cpu", 'µ'),
    ("history file-clock clock hourglass", 'θ'),
    ("git-branch", '╠'),
    ("git-commit-horizontal", '┤'),
    ("git-compare git-compare-arrows diff", '≈'),
    ("message-square-plus", '“'),
    ("sparkles wand-sparkles asterisk", '*'),
    ("settings-2 file-cog settings cog", '§'),
    ("pencil square-pen", '/'),
    ("palette paintbrush", '♦'),
    // view and designer
    ("eye focus scan-eye", '◉'),
    ("external-link file-output", '↗'),
    ("lightbulb star", '☼'),
    ("grid-3x3 hash layout-grid", '#'),
    ("magnet", '∩'),
    ("anchor", '‡'),
    ("align-start-vertical", '▌'),
    ("align-start-horizontal", '▀'),
    (
        "unfold-horizontal gallery-horizontal chevrons-left-right",
        '↔',
    ),
    (
        "unfold-vertical chevrons-up-down gallery-vertical gallery-vertical-end scaling",
        '↕',
    ),
    ("chevrons-down-up scroll scroll-text", '↨'),
    ("bring-to-front", '┬'),
    ("send-to-back", '┴'),
    (
        "zap triangle-alert octagon-alert circle-alert badge-alert",
        '!',
    ),
    // remote and misc
    ("plug", '╤'),
    ("unplug", '╧'),
    ("cable", '╫'),
    ("radio", '•'),
    ("link link-2", '∞'),
    ("server hard-drive", '╪'),
    (
        "rows-3 chart-gantt grip-horizontal layout-list layout-panel-left layout-panel-top layout-template panels-top-left",
        '═',
    ),
    ("container columns-2", '║'),
    ("house", '⌂'),
    ("key-round", '⌐'),
    (
        "table-properties file-spreadsheet table table-2 table-columns-split",
        '▦',
    ),
    ("workflow network waypoints", '╬'),
    ("coins", '¢'),
    ("chart-column chart-bar", 'Ξ'),
    ("text-cursor", '│'),
    // database columns
    ("list-ordered", '∟'),
    ("percent", '%'),
    ("calendar-clock", '‰'),
    ("binary", 'B'),
    ("fingerprint-pattern", '♥'),
    ("circle-small", '·'),
    ("ban", 'Ø'),
    ("diamond", '∂'),
    // components
    ("type heading a-large-small", 'A'),
    ("code braces regex search-code square-function", 'ƒ'),
    ("grip-vertical", '¦'),
    ("minus separator-horizontal ruler", '─'),
    ("toggle-left toggle-right", 'Θ'),
    (
        "square-mouse-pointer mouse-pointer-click rectangle-horizontal",
        '▓',
    ),
    ("text-cursor-input", '▐'),
    ("calendar calendar-days", '╓'),
    ("globe", 'Ω'),
    ("layers", '╩'),
    ("id-card", '☻'),
    ("circle-user users user", '☺'),
    ("image images", '▄'),
    ("shapes flame", '▲'),
    ("tag tags", 'ª'),
    ("wrench", '⚙'),
    ("keyboard", '¬'),
    ("command", '@'),
    ("ellipsis", '…'),
    ("power", '‼'),
    ("circle-help", '?'),
    ("bell bell-off bell-ring siren", '♪'),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// A tool button is a gear, not a currency sign.
    #[test]
    fn a_tool_button_is_a_gear() {
        assert_eq!(glyph("wrench"), Some('⚙'));
    }

    #[test]
    fn names_map_with_or_without_a_color() {
        assert_eq!(glyph("play"), Some('►'));
        assert_eq!(glyph("trash|clRed"), Some('▒'));
        assert_eq!(glyph("no-such-icon"), None);
        assert_eq!(glyph(""), None);
    }

    #[test]
    fn every_symbol_names_one_kind_of_icon() {
        let mut seen = std::collections::HashMap::new();
        for (names, g) in GLYPHS.iter().chain(super::super::cell_kinds::OWN) {
            if let Some(other) = seen.insert(*g, names) {
                panic!("{g} stands for both {other} and {names}");
            }
        }
    }
}
