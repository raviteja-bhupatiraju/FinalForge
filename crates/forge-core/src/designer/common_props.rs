//! The curated "Common" properties of the Object Inspector's default view: a small data table keyed by
//! class (lower case) with fallbacks by the kind of class, so the properties people reach for most come first.
//! Everything else stays one click away under the other categories, or in the "All (A-Z)" view.

/// Properties every component or control shows first, in this order.
const UNIVERSAL: &[&str] = &[
    "Name", "Caption", "Text", "Left", "Top", "Width", "Height", "Align", "Anchors", "Enabled",
    "Visible", "Color", "Font", "TabOrder", "TabStop",
];

/// Class specific additions, after the universal ones. (class name lower case, properties in order.)
const BY_CLASS: &[(&str, &[&str])] = &[
    (
        "form",
        &[
            "Position",
            "BorderStyle",
            "WindowState",
            "Icon",
            "KeyPreview",
            "FormStyle",
        ],
    ),
    ("button", &["Default", "Cancel", "ModalResult", "OnClick"]),
    ("bitbtn", &["Glyph", "ModalResult", "Default", "Cancel"]),
    ("speedbutton", &["Glyph", "GroupIndex", "Down", "Flat"]),
    (
        "label",
        &["AutoSize", "Alignment", "WordWrap", "FocusControl"],
    ),
    (
        "edit",
        &[
            "PasswordChar",
            "ReadOnly",
            "MaxLength",
            "TextHint",
            "NumbersOnly",
        ],
    ),
    (
        "memo",
        &["Lines", "ReadOnly", "WordWrap", "ScrollBars", "MaxLength"],
    ),
    ("checkbox", &["Checked", "State", "AllowGrayed"]),
    ("radiobutton", &["Checked", "GroupIndex"]),
    ("radiogroup", &["Items", "ItemIndex", "Columns"]),
    ("checkgroup", &["Items", "Columns"]),
    ("groupbox", &["Caption"]),
    ("panel", &["BevelOuter", "BorderStyle", "Alignment"]),
    ("listbox", &["Items", "ItemIndex", "MultiSelect", "Sorted"]),
    ("checklistbox", &["Items", "ItemIndex", "Sorted"]),
    (
        "combobox",
        &["Items", "ItemIndex", "Style", "DropDownCount", "Sorted"],
    ),
    (
        "trackbar",
        &["Min", "Max", "Position", "Orientation", "TickStyle"],
    ),
    (
        "progressbar",
        &["Min", "Max", "Position", "Style", "Orientation"],
    ),
    ("spinedit", &["Value", "MinValue", "MaxValue", "Increment"]),
    ("scrollbar", &["Min", "Max", "Position", "Kind", "PageSize"]),
    ("image", &["Picture", "Stretch", "Proportional", "Center"]),
    ("timer", &["Interval", "Enabled", "OnTimer"]),
    (
        "pagecontrol",
        &["ActivePage", "TabPosition", "Style", "MultiLine"],
    ),
    ("tabcontrol", &["Tabs", "TabIndex", "TabPosition", "Style"]),
    (
        "listview",
        &["Items", "Columns", "ViewStyle", "MultiSelect", "ReadOnly"],
    ),
    (
        "treeview",
        &["Items", "ReadOnly", "ShowLines", "ShowButtons"],
    ),
    (
        "stringgrid",
        &["ColCount", "RowCount", "FixedCols", "FixedRows", "Options"],
    ),
    (
        "drawgrid",
        &["ColCount", "RowCount", "FixedCols", "FixedRows", "Options"],
    ),
    ("datasource", &["DataSet", "AutoEdit"]),
    ("dbgrid", &["DataSource", "Columns", "Options", "ReadOnly"]),
    ("dbedit", &["DataSource", "DataField", "ReadOnly"]),
    ("dbtext", &["DataSource", "DataField"]),
    ("dbmemo", &["DataSource", "DataField", "ReadOnly"]),
    (
        "dbcheckbox",
        &["DataSource", "DataField", "ValueChecked", "ValueUnchecked"],
    ),
    ("dbcombobox", &["DataSource", "DataField", "Items"]),
    ("dblistbox", &["DataSource", "DataField", "Items"]),
    ("dbnavigator", &["DataSource", "VisibleButtons"]),
    (
        "statusbar",
        &["Panels", "SimplePanel", "SimpleText", "SizeGrip"],
    ),
    ("toolbar", &["Buttons", "ShowCaptions", "Flat"]),
    ("mainmenu", &["Items"]),
    ("popupmenu", &["Items"]),
    ("opendialog", &["FileName", "Filter", "InitialDir", "Title"]),
    ("savedialog", &["FileName", "Filter", "InitialDir", "Title"]),
];

/// Classes without an entry above borrow one by what their name ends with.
const FAMILIES: &[(&str, &str)] = &[
    ("edit", "edit"),
    ("box", "listbox"),
    ("memo", "memo"),
    ("grid", "stringgrid"),
    ("button", "button"),
    ("bar", "progressbar"),
    ("label", "label"),
    ("panel", "panel"),
    ("dialog", "opendialog"),
    ("view", "listview"),
];

/// The names of the common properties of `class`, in display order; may name properties the class lacks
/// (the caller keeps those it has).
pub fn common_for(class: &str) -> Vec<&'static str> {
    let key = class.to_ascii_lowercase();
    let mut out: Vec<&'static str> = UNIVERSAL.to_vec();
    let own = BY_CLASS
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(&key))
        .or_else(|| {
            FAMILIES
                .iter()
                .find(|(suffix, _)| key.ends_with(suffix))
                .and_then(|(_, base)| BY_CLASS.iter().find(|(c, _)| c.eq_ignore_ascii_case(base)))
        });
    if let Some((_, extra)) = own {
        out.extend(extra.iter().copied());
    }
    out
}

/// The display order of the other categories; unknown ones follow alphabetically, "Misc" last.
pub fn category_rank(cat: &str) -> usize {
    [
        "Layout",
        "Appearance",
        "Behavior",
        "Data",
        "Accessibility",
        "Events",
        "Input",
        "Misc",
    ]
    .iter()
    .position(|c| c.eq_ignore_ascii_case(cat))
    .map_or(7, |i| if cat == "Misc" { 99 } else { i })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn universal_first_then_class_extras() {
        let c = common_for("CheckBox");
        assert_eq!(c[0], "Name");
        assert!(c.contains(&"Checked") && c.contains(&"Height"));
        assert!(common_for("MyFancyEdit").contains(&"ReadOnly"));
        assert_eq!(common_for("Nonexistent").len(), UNIVERSAL.len());
    }
}
