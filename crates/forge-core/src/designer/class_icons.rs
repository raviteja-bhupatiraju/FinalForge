//! One icon family for the tool palette: component classes drawn as Lucide outline icons (2 px stroke at 24,
//! scaled) in the token text color, so the palette no longer mixes pixel-art weights.  A class without an
//! entry keeps its built-in 16 x 16 glyph.

use ccl::graphics::Image;
use std::rc::Rc;

/// (class lower case, Lucide icon name).
pub const LUCIDE_FOR_CLASS: &[(&str, &str)] = &[
    ("mainmenu", "menu"),
    ("popupmenu", "list"),
    ("menuitem", "list"),
    ("button", "square-mouse-pointer"),
    ("bitbtn", "square-mouse-pointer"),
    ("speedbutton", "mouse-pointer-click"),
    ("togglebox", "toggle-left"),
    ("toggleswitch", "toggle-right"),
    ("label", "type"),
    ("statictext", "type"),
    ("linklabel", "link"),
    ("markuplabel", "heading"),
    ("edit", "text-cursor-input"),
    ("labeledit", "text-cursor-input"),
    ("labelededit", "text-cursor-input"),
    ("maskedit", "asterisk"),
    ("numberbox", "hash"),
    ("searchbox", "search"),
    ("memo", "align-left"),
    ("richedit", "file-text"),
    ("richview", "file-type"),
    ("markdownview", "file-code"),
    ("codeedit", "code"),
    ("checkbox", "square-check"),
    ("radiobutton", "circle-dot"),
    ("listbox", "list"),
    ("checklistbox", "list-checks"),
    ("combobox", "chevrons-up-down"),
    ("scrollbar", "gallery-vertical"),
    ("groupbox", "square-dashed"),
    ("radiogroup", "circle-dot"),
    ("checkgroup", "list-checks"),
    ("panel", "panel-top"),
    ("actionlist", "list-todo"),
    ("action", "zap"),
    ("image", "image"),
    ("shape", "shapes"),
    ("bevel", "minus"),
    ("paintbox", "paintbrush"),
    ("splitter", "grip-vertical"),
    ("scrollbox", "scroll"),
    ("flowpanel", "layout-template"),
    ("gridpanel", "layout-grid"),
    ("stringgrid", "table"),
    ("drawgrid", "grid-3x3"),
    ("valuelisteditor", "table-properties"),
    ("propertygrid", "table-properties"),
    ("colorbox", "palette"),
    ("colorbutton", "palette"),
    ("colorlistbox", "palette"),
    ("activityindicator", "loader"),
    ("imagelist", "images"),
    ("trackbar", "sliders-horizontal"),
    ("progressbar", "loader-circle"),
    ("treeview", "list-tree"),
    ("listview", "list"),
    ("statusbar", "panel-bottom"),
    ("toolbar", "panel-top"),
    ("toolbutton", "wrench"),
    ("updown", "chevrons-up-down"),
    ("pagecontrol", "folders"),
    ("tabsheet", "file"),
    ("tabcontrol", "app-window"),
    ("headercontrol", "table-columns-split"),
    ("datetimepicker", "calendar"),
    ("dateedit", "calendar"),
    ("timeedit", "clock"),
    ("monthcalendar", "calendar-days"),
    ("webview", "globe"),
    ("logview", "scroll-text"),
    ("stackpanel", "layers"),
    ("pairsplitter", "columns-2"),
    ("splitview", "panel-left"),
    ("cardpanel", "layers"),
    ("card", "id-card"),
    ("notebook", "notebook"),
    ("captionpanel", "panel-top"),
    ("viewbox", "scaling"),
    ("uniformgrid", "layout-grid"),
    ("kpicard", "gauge"),
    ("sparkline", "activity"),
    ("radialgauge", "gauge"),
    ("lineargauge", "ruler"),
    ("heatmap", "grid-3x3"),
    ("gantt", "chart-gantt"),
    ("flamegraph", "flame"),
    ("dockhost", "panels-top-left"),
    ("graphview", "workflow"),
    ("mdbutton", "rectangle-horizontal"),
    ("mdfab", "circle-plus"),
    ("mdswitch", "toggle-right"),
    ("mdcheck", "square-check"),
    ("mdradio", "circle-dot"),
    ("mdslider", "sliders-horizontal"),
    ("mdprogress", "loader-circle"),
    ("mdtextfield", "text-cursor-input"),
    ("mdcard", "layout-panel-top"),
    ("mdlisttile", "rows-3"),
    ("mdappbar", "panel-top"),
    ("mdnavbar", "panel-bottom"),
    ("mdsegmented", "layout-panel-left"),
    ("mdtext", "type"),
    ("mddivider", "minus"),
    ("chip", "tag"),
    ("badge", "badge-check"),
    ("avatar", "circle-user"),
    ("rating", "star"),
    ("stepper", "footprints"),
    ("breadcrumb", "chevrons-right"),
    ("skeleton", "square-dashed"),
    ("emptystate", "inbox"),
    ("commandpalette", "command"),
    ("lottieview", "play"),
    ("mediaplayer", "circle-play"),
    ("tabbar", "panel-top"),
    ("navigationpane", "panel-left"),
    ("wizard", "wand-sparkles"),
    ("opendialog", "folder-open"),
    ("savedialog", "save"),
    ("selectdirectorydialog", "folder-search"),
    ("colordialog", "palette"),
    ("fontdialog", "a-large-small"),
    ("finddialog", "search"),
    ("replacedialog", "replace"),
    ("printdialog", "printer"),
    ("printdocument", "printer"),
    ("taskdialog", "message-square"),
    ("calendardialog", "calendar"),
    ("calculatordialog", "calculator"),
    ("progressdialog", "loader-circle"),
    ("logindialog", "log-in"),
    ("timer", "timer"),
    ("idletimer", "hourglass"),
    ("trayicon", "bell"),
    ("balloonhint", "message-circle"),
    ("thread", "workflow"),
    ("process", "cpu"),
    ("toast", "bell-ring"),
    ("animator", "wand-sparkles"),
    ("mrumanager", "history"),
    ("searchfiles", "file-search"),
    ("undostack", "undo-2"),
    ("appsettings", "settings"),
    ("helpprovider", "circle-help"),
    ("datasource", "database"),
    ("sqliteconnection", "database"),
    ("postgresqlconnection", "database"),
    ("mysqlconnection", "database"),
    ("odbcconnection", "database"),
    ("sqlitetable", "table"),
    ("postgresqltable", "table"),
    ("mysqltable", "table"),
    ("odbctable", "table"),
    ("sqlitequery", "database-zap"),
    ("postgresqlquery", "database-zap"),
    ("mysqlquery", "database-zap"),
    ("odbcquery", "database-zap"),
    ("memdataset", "table-2"),
    ("csvdataset", "file-spreadsheet"),
    ("parquetdataset", "table"),
    ("dbgrid", "table"),
    ("dbnavigator", "chevrons-left-right"),
    ("spinedit", "hash"),
    ("floatspinedit", "hash"),
    ("filenameedit", "file-search"),
    ("directoryedit", "folder-search"),
    ("hotkey", "keyboard"),
    ("appstorage", "hard-drive"),
    ("inifilestorage", "hard-drive"),
    ("xmlstorage", "file-code"),
    ("jsonstorage", "braces"),
    ("errorindicator", "circle-alert"),
    ("validationsummary", "list-checks"),
    // The rest of the palette (data, validators, app services, composite panels): the Lucide family too.
    ("page", "file"),
    ("categorypanelgroup", "panels-top-left"),
    ("categorypanel", "panel-top"),
    ("dividerbevel", "separator-horizontal"),
    ("controllist", "list-collapse"),
    ("chipgroup", "tags"),
    ("avatargroup", "users"),
    ("skeletonpanel", "square-dashed"),
    ("tabset", "app-window"),
    ("buttongroup", "grip-horizontal"),
    ("categorybuttons", "layout-list"),
    ("pagelist", "gallery-horizontal"),
    ("pagelisttreeview", "list-tree"),
    ("buttonpanel", "panel-bottom"),
    ("embeddedformpanel", "picture-in-picture-2"),
    ("printersetupdialog", "printer-check"),
    ("pagesetupdialog", "file-cog"),
    ("printpreview", "scan-eye"),
    ("dsadialog", "bell-off"),
    ("duallistdialog", "arrow-left-right"),
    ("desktopalert", "bell-ring"),
    ("popupnotifier", "message-square-text"),
    ("applicationevents", "zap"),
    ("applicationproperties", "settings-2"),
    ("clipboardmonitor", "clipboard-list"),
    ("changenotify", "folder-sync"),
    ("applifecycle", "power"),
    ("appinstances", "copy"),
    ("strholder", "text-quote"),
    ("multistringholder", "align-justify"),
    ("bindingsource", "link-2"),
    ("binding", "link"),
    ("listbinding", "waypoints"),
    ("objectdataset", "box"),
    ("sqltransaction", "database-backup"),
    ("sqlscript", "file-code"),
    ("storedproc", "square-function"),
    ("metainfoquery", "search-code"),
    ("eventalerter", "siren"),
    ("tracefile", "file-clock"),
    ("updatesql", "pencil"),
    ("schemaadapter", "network"),
    ("batchmove", "arrow-right-left"),
    ("datasetexporter", "file-output"),
    ("dblookupcombobox", "text-search"),
    ("dblookuplistbox", "list-filter"),
    ("dbradiogroup", "circle-dot-dashed"),
    ("editbutton", "ellipsis"),
    ("calcedit", "calculator"),
    ("validateedit", "shield-check"),
    ("domainupdown", "chevrons-up-down"),
    ("comboboxex", "chevrons-up-down"),
    ("checkcombobox", "list-checks"),
    ("imagelistbox", "gallery-vertical-end"),
    ("listfilteredit", "list-filter"),
    ("listviewfilteredit", "list-filter"),
    ("treefilteredit", "filter"),
    ("formstorage", "save-all"),
    ("validators", "shield-check"),
    ("requiredfieldvalidator", "badge-alert"),
    ("rangevalidator", "ruler"),
    ("comparevalidator", "diff"),
    ("controlscomparevalidator", "git-compare"),
    ("regularexpressionvalidator", "regex"),
    ("customvalidator", "shield-ellipsis"),
    ("validationsummarylist", "list-checks"),
];

/// The Lucide icon name of `class`, if it has one.
pub fn lucide_name(class: &str) -> Option<&'static str> {
    let k = class.to_ascii_lowercase();
    LUCIDE_FOR_CLASS
        .iter()
        .find(|(c, _)| *c == k)
        .map(|(_, n)| *n)
}

/// The one-cell symbol a character-cell palette draws before `class` on `page`: that of its Lucide icon, else one for
/// the page, else a plain box, so no component is ever blank.
pub fn cell_symbol(class: &str, page: &str) -> char {
    lucide_name(class)
        .and_then(ccl::comctrls::cell_icons::glyph)
        .unwrap_or(match page {
            "Data Access" => '≡',
            "Data Controls" => '▦',
            "Dialogs and Printing" => '▪',
            "System" => '§',
            "Services" => '¤',
            "Storage" => '◘',
            "Validation" => '√',
            "Dashboard" => '∆',
            "Navigation" => '►',
            _ => '▫',
        })
}

/// The palette image of `class` at `px`: its Lucide icon in `color`, else `None`.
pub fn lucide_glyph(class: &str, px: i32, color: ccl::types::Color) -> Option<Rc<Image>> {
    let d = ccl::icons::find(lucide_name(class)?)?;
    Some(ccl::icons::render_data(d.data(), px, color))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Palette classes that deliberately keep their pixel glyph (none so far).
    const EXCLUDED: &[&str] = &[];

    #[test]
    fn every_palette_class_has_a_lucide_icon_or_is_excluded() {
        ccl::icons::register_all();
        let missing: Vec<String> = crate::designer::palette::standard_categories()
            .iter()
            .flat_map(|c| c.classes.iter().cloned())
            .filter(|k| {
                lucide_name(k).is_none() && !EXCLUDED.contains(&k.to_ascii_lowercase().as_str())
            })
            .collect();
        assert!(
            missing.is_empty(),
            "palette classes without a Lucide icon: {missing:?}"
        );
    }

    #[test]
    fn every_palette_class_has_a_cell_symbol_and_the_fallbacks_are_never_blank() {
        for c in crate::designer::palette::standard_categories() {
            for k in &c.classes {
                let g = cell_symbol(k, &c.name);
                assert!(!g.is_whitespace() && !g.is_control(), "{k}");
            }
        }
        assert_eq!(cell_symbol("NoSuchClass", "Nowhere"), '▫');
        assert_eq!(cell_symbol("NoSuchClass", "Data Access"), '≡');
        assert_eq!(cell_symbol("Button", "Standard"), '▓');
    }

    #[test]
    fn every_mapped_icon_exists_in_the_bundled_set() {
        ccl::icons::register_all();
        let missing: Vec<_> = LUCIDE_FOR_CLASS
            .iter()
            .filter(|(_, n)| ccl::icons::find(n).is_none())
            .map(|(c, n)| format!("{c}={n}"))
            .collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
}
