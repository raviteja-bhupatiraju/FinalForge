//! The designed forms of the Android templates (Android App, Android List App, Android Gallery): `.rfm` text, the
//! unit of each (written by the same machinery as the Rust "Application with a Form": `forms/MainForm.rfm` beside
//! `forms/MainForm.rs`, which holds the handlers) and the "All controls" page made from the class registry.
//!
//! The Gallery's forms are the sample's (`samples/android/gallery/forms`), so the sample and the template stay the
//! same project; only `All.rfm` is made again when a project is created, from the classes the IDE has registered.

use std::collections::HashSet;
use std::path::Path;

use ccl::prelude::*;

use super::codegen;
use super::wizards::unit_files;

/// A form of the project: `forms/<stem>.rfm`, its unit `forms/<stem>.rs`, and what the handlers do.
pub struct FormSpec {
    pub stem: &'static str,
    pub rfm: String,
    /// `(handler, body)`: the bodies of the handlers the form's `.rfm` names.
    pub bodies: Vec<(&'static str, &'static str)>,
    /// Code after the handlers (state of the unit).
    pub helpers: &'static str,
}

/// `text` with `line` (`OnClick = Handler`) added to the object `name` (the form itself when `name` is the form's)
/// unless it is already there.
pub fn with_property(text: &str, name: &str, line: &str) -> String {
    let (key, _) = line.split_once('=').unwrap_or((line, ""));
    let mut out = String::new();
    let mut lines = text.lines().peekable();
    while let Some(l) = lines.next() {
        out.push_str(l);
        out.push('\n');
        let t = l.trim_start();
        let is_target = t
            .strip_prefix("object ")
            .is_some_and(|r| r.split(':').next().is_some_and(|n| n.trim() == name));
        if is_target {
            let indent = l.len() - t.len() + 2;
            // Already set in this object's own properties?
            let mut set = false;
            for p in lines.clone() {
                let pt = p.trim_start();
                let pi = p.len() - pt.len();
                if pi < indent || pt.starts_with("object ") || pt == "end" {
                    break;
                }
                if pi == indent && pt.split('=').next().is_some_and(|k| k.trim() == key.trim()) {
                    set = true;
                    break;
                }
            }
            if !set {
                out.push_str(&format!("{}{line}\n", " ".repeat(indent)));
            }
        }
    }
    out
}

/// The text of a `.rfm` with the project's names.
fn fill(text: &str, label: &str) -> String {
    text.replace("$LABEL", &label.replace('\'', "''"))
}

// ---- Android App (blank) -----------------------------------------------------------------------------------------

const BLANK_RFM: &str = "object MainForm: Form
  Caption = '$LABEL'
  StyleName = 'Material Light'
  ClientWidth = 411
  ClientHeight = 891
  object AppBar: MdAppBar
    Left = 0
    Top = 0
    Width = 411
    Height = 64
    Align = alTop
    Caption = 'Home'
    NavIcon = 'menu'
    Actions = 'moon'
    OnAction = AppBarAction
  end
  object NavBar: MdNavBar
    Left = 0
    Top = 811
    Width = 411
    Height = 80
    Align = alBottom
    Items = 'house:Home|search:Search|settings:Settings'
    OnSelect = NavBarSelect
  end
  object Content: Panel
    Left = 0
    Top = 64
    Width = 411
    Height = 747
    Align = alClient
    BevelOuter = bvNone
    Caption = ''
    object Title: MdText
      Left = 16
      Top = 24
      Width = 379
      Height = 32
      Anchors = [akLeft, akTop, akRight]
      Caption = '$LABEL'
      Role = mtrHeadline
    end
    object Message: MdText
      Left = 16
      Top = 68
      Width = 379
      Height = 44
      Anchors = [akLeft, akTop, akRight]
      Caption = 'Open forms/MainForm.rfm in the Form Designer and change anything.'
      Role = mtrBody
      Secondary = True
    end
    object TapButton: MdButton
      Left = 16
      Top = 128
      Width = 379
      Height = 48
      Anchors = [akLeft, akTop, akRight]
      Caption = 'Tap me'
      Kind = mbkFilled
      IconName = 'plus'
      OnClick = TapButtonClick
    end
    object SettingsCard: MdCard
      Left = 16
      Top = 200
      Width = 379
      Height = 176
      Anchors = [akLeft, akTop, akRight]
      Kind = mckOutlined
      object NotifySwitch: MdSwitch
        Left = 16
        Top = 12
        Width = 347
        Height = 56
        Anchors = [akLeft, akTop, akRight]
        Caption = 'Notifications'
        On = True
      end
      object SizeSlider: MdSlider
        Left = 16
        Top = 76
        Width = 347
        Height = 40
        Anchors = [akLeft, akTop, akRight]
        Min = 0
        Max = 100
        Value = 40
        OnChange = SizeSliderChange
      end
      object Meter: MdProgress
        Left = 16
        Top = 132
        Width = 347
        Height = 8
        Anchors = [akLeft, akTop, akRight]
        Value = 0.4
      end
    end
  end
end
";

const BLANK_BODIES: &[(&str, &str)] = &[
    (
        "AppBarAction",
        "// The app bar's action: switch between the Material light and dark styles.\nlet dark = !ccl::styles::StyleManager::is_dark();\nccl::material::install(self, dark);\nself.AppBar().set_actions(&[if dark { \"sun\" } else { \"moon\" }]);",
    ),
    (
        "NavBarSelect",
        "// The number of the destination that was tapped.\nlet name = [\"Home\", \"Search\", \"Settings\"].get(*args).copied().unwrap_or(\"Home\");\nself.AppBar().ctl.set_text(name);\nself.Title().ctl.set_text(name);",
    ),
    (
        "TapButtonClick",
        "let n = TAPS.with(|t| {\n    t.set(t.get() + 1);\n    t.get()\n});\nself.Message().ctl.set_text(format!(\"Tapped {n} times\"));",
    ),
    (
        "SizeSliderChange",
        "let v = sender.value();\nself.Meter().set_value(v / 100.0);",
    ),
];

const BLANK_HELPERS: &str = "
thread_local! {
    static TAPS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}
";

pub fn blank(label: &str) -> Vec<FormSpec> {
    vec![FormSpec {
        stem: "MainForm",
        rfm: fill(BLANK_RFM, label),
        bodies: BLANK_BODIES.to_vec(),
        helpers: BLANK_HELPERS,
    }]
}

// ---- Android List App --------------------------------------------------------------------------------------------

const CONTACTS: [(&str, &str, &str, &str); 5] = [
    ("Ada Lovelace", "Mathematician", "AL", "2 min"),
    ("Grace Hopper", "Computer scientist", "GH", "1 h"),
    ("Alan Turing", "Logician", "AT", "Yesterday"),
    ("Margaret Hamilton", "Software engineer", "MH", "Monday"),
    ("Edsger Dijkstra", "Theorist", "ED", "Last week"),
];

fn list_rfm(label: &str) -> String {
    let mut tiles = String::new();
    for (i, (name, role, initials, when)) in CONTACTS.iter().enumerate() {
        tiles.push_str(&format!(
            "    object Contact{}: MdListTile
      Left = 0
      Top = {}
      Width = 411
      Height = 72
      Align = alTop
      Caption = '{name}'
      Subtitle = '{role}'
      Leading = '{initials}'
      Trailing = '{when}'
      OnClick = ContactClick
    end
",
            i + 1,
            i * 72
        ));
    }
    format!(
        "object MainForm: Form
  Caption = '{}'
  StyleName = 'Material Light'
  ClientWidth = 411
  ClientHeight = 891
  object AppBar: MdAppBar
    Left = 0
    Top = 0
    Width = 411
    Height = 64
    Align = alTop
    Caption = 'Contacts'
    NavIcon = 'menu'
    Actions = 'search|moon'
    OnAction = AppBarAction
  end
  object NavBar: MdNavBar
    Left = 0
    Top = 811
    Width = 411
    Height = 80
    Align = alBottom
    Items = 'users:Contacts|star:Favorites|settings:Settings'
  end
  object NameField: MdTextField
    Left = 0
    Top = 64
    Width = 411
    Height = 76
    Align = alTop
    Label = 'Name of a new contact'
    LeadingIcon = 'user'
    BorderSpacing.Left = 16
    BorderSpacing.Right = 16
    BorderSpacing.Top = 4
  end
  object StatusText: MdText
    Left = 0
    Top = 140
    Width = 411
    Height = 24
    Align = alTop
    Caption = '5 contacts'
    Role = mtrLabel
    Secondary = True
    BorderSpacing.Left = 16
    BorderSpacing.Top = 4
  end
  object ContactList: ScrollBox
    Left = 0
    Top = 164
    Width = 411
    Height = 647
    Align = alClient
    BorderStyle = bsNone
{tiles}  end
  object AddFab: MdFab
    Left = 331
    Top = 731
    Width = 64
    Height = 64
    Anchors = [akRight, akBottom]
    IconName = 'plus'
    OnClick = AddFabClick
  end
end
",
        label.replace('\'', "''")
    )
}

const LIST_BODIES: &[(&str, &str)] = &[
    (
        "AppBarAction",
        "// The second action is the style switch (the first, search, is yours to write).\nif *args == 1 {\n    let dark = !ccl::styles::StyleManager::is_dark();\n    ccl::material::install(self, dark);\n    self.AppBar().set_actions(&[\"search\", if dark { \"sun\" } else { \"moon\" }]);\n}",
    ),
    (
        "ContactClick",
        "let who = sender.ctl.text().to_string();\nself.StatusText().ctl.set_text(format!(\"{who} selected\"));",
    ),
    (
        "AddFabClick",
        "// Adds a contact: the text of the field, or a numbered one.\nlet list = self.controls().ContactList.id();\nlet n = self.control(list).map_or(0, |c| c.ctl().children().len()) + 1;\nlet typed = self.NameField().ctl.text().to_string();\nlet name = if typed.trim().is_empty() { format!(\"New contact {n}\") } else { typed };\nlet tile = self.create::<ccl::material::MdListTile>(Some(list));\nself.set_parent(tile.id(), Some(list));\n{\n    let c = self.control_mut(tile).unwrap().ctl_mut();\n    c.set_align(Align::Top);\n    c.set_height(72);\n}\nlet initials: String = name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();\n{\n    let t = self.get_mut::<ccl::material::MdListTile>(tile).unwrap();\n    t.ctl.set_text(name);\n    t.set_leading(&initials);\n    t.set_trailing(\"now\");\n}\nself.NameField().ctl.set_text(\"\");\nself.StatusText().ctl.set_text(format!(\"{n} contacts\"));",
    ),
];

pub fn list(label: &str) -> Vec<FormSpec> {
    vec![FormSpec {
        stem: "MainForm",
        rfm: list_rfm(label),
        bodies: LIST_BODIES.to_vec(),
        helpers: "",
    }]
}

// ---- Android Gallery ----------------------------------------------------------------------------------------------

macro_rules! gallery_form {
    ($name:literal) => {
        include_str!(concat!("../../../../samples/android/gallery/forms/", $name))
    };
}

/// The forms of the sample gallery, by file stem: the shell, then the pages.
pub const GALLERY_STEMS: [&str; 7] = [
    "Shell", "Material", "Modern", "Classic", "Data", "Dialogs", "All",
];

/// The sample's `.rfm` text of a gallery form.
pub fn gallery_text(stem: &str) -> &'static str {
    match stem {
        "Shell" => gallery_form!("Shell.rfm"),
        "Material" => gallery_form!("Material.rfm"),
        "Modern" => gallery_form!("Modern.rfm"),
        "Classic" => gallery_form!("Classic.rfm"),
        "Data" => gallery_form!("Data.rfm"),
        "Dialogs" => gallery_form!("Dialogs.rfm"),
        _ => gallery_form!("All.rfm"),
    }
}

/// The sample's `All.rs`, whose hand-written part (what the page hides, its sample values and `arrange`, which `lib.rs` calls)
/// follows the generated unit.
const ALL_SAMPLE: &str = include_str!("../../../../samples/android/gallery/forms/All.rs");

/// The code a gallery form's unit has after the generated part (the `All` page's `arrange`, which `lib.rs` calls).
pub fn gallery_helpers(stem: &str) -> &'static str {
    if stem == "All" {
        ALL_SAMPLE
            .find("/// Parts that mean nothing on their own")
            .map_or("", |i| &ALL_SAMPLE[i..])
    } else {
        ""
    }
}

/// The handlers the gallery's forms get (their `.rfm` lines are added by [`gallery_rfm`]).
pub fn gallery_bodies(stem: &str) -> Vec<(&'static str, &'static str)> {
    match stem {
        "Material" => vec![("DarkSwitchChange", "// The page's theme switch (the app bar's moon does the same).\ncrate::toggle_dark_theme(self);")],
        "Classic" => vec![(
            "ClassicCreate",
            "// OnCreate runs once, when the form is made: fills the lists of this page.\nfor s in [\"Alpha\", \"Beta\", \"Gamma\"] {\n    self.ClassicCombo().items_mut().add(s);\n}\nself.ClassicCombo().set_item_index(0);\nfor s in [\"Mercury\", \"Venus\", \"Earth\", \"Mars\", \"Jupiter\", \"Saturn\"] {\n    self.ClassicList().items_mut().add(s);\n}\nlet grid = self.ClassicGrid();\nfor (c, t) in [\"Name\", \"Role\", \"Year\"].iter().enumerate() {\n    grid.set_cell(c, 0, *t);\n}\nfor (r, row) in [[\"Ada\", \"Programmer\", \"1843\"], [\"Grace\", \"Admiral\", \"1952\"], [\"Alan\", \"Logician\", \"1936\"], [\"Edsger\", \"Theorist\", \"1968\"]].iter().enumerate() {\n    for (c, t) in row.iter().enumerate() {\n        grid.set_cell(c, r + 1, *t);\n    }\n}\nlet nodes = self.ClassicTree().items_mut();\nlet src = nodes.add(None, \"src\");\nnodes.add(Some(src), \"lib.rs\");\nnodes.add(Some(src), \"main.rs\");\nlet docs = nodes.add(None, \"docs\");\nnodes.add(Some(docs), \"guide.md\");\nnodes.add(None, \"Cargo.toml\");",
        )],
        "Dialogs" => vec![
            ("DlgInfoClick", "let r = self.message_dlg(\"CCL Gallery\", \"Your changes were saved.\", MsgDlgType::Information, MsgDlgButtons::of(&[MsgDlgBtn::Ok]));\nself.DlgResult().ctl.set_text(format!(\"You chose {r:?}\"));"),
            ("DlgAskClick", "let r = self.message_dlg(\"CCL Gallery\", \"Delete this conversation?\", MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]));\nself.DlgResult().ctl.set_text(format!(\"You chose {r:?}\"));"),
            ("DlgWarnClick", "let r = self.message_dlg(\"CCL Gallery\", \"The battery is low. Continue anyway?\", MsgDlgType::Warning, MsgDlgButtons::of(&[MsgDlgBtn::Cancel, MsgDlgBtn::Ok]));\nself.DlgResult().ctl.set_text(format!(\"You chose {r:?}\"));"),
            ("DlgCopyClick", "self.set_clipboard_text(\"Copied from the CCL gallery\");\nself.DlgResult().ctl.set_text(\"Copied to the clipboard\");"),
            ("DlgPasteClick", "let text = self.clipboard_text();\nself.DlgResult().ctl.set_text(if text.is_empty() { \"The clipboard is empty\".to_string() } else { format!(\"Clipboard: {text}\") });"),
            ("DlgOpenClick", "let dlg = self.create::<ccl::dialogs::OpenDialog>(None);\nlet chosen = self.with_taken_as::<ccl::dialogs::OpenDialog, _>(dlg, |app, d| d.execute(app).then(|| d.file_name().to_string())).flatten();\nself.destroy(dlg);\nself.DlgResult().ctl.set_text(match chosen {\n    Some(f) if !f.is_empty() => format!(\"File: {}\", f.rsplit(['/', '\\\\']).next().unwrap_or(&f)),\n    _ => \"No file chosen\".to_string(),\n});"),
            ("DlgMenuClick", "let menu = self.create::<ccl::menus::PopupMenu>(None);\nlet mid = menu.id();\nlet mut items = Vec::new();\nfor t in [\"Open\", \"Rename\", \"Share\", \"-\", \"Delete\"] {\n    items.push((t, self.create_menu_item(None, mid, t).id()));\n}\nlet at = self.cursor_pos();
let picked = self.popup_menu(mid, at);\nlet text = match picked.and_then(|p| items.iter().find(|(_, id)| *id == p)) {\n    Some((t, _)) => format!(\"Menu: {t}\"),\n    None => \"Menu dismissed\".to_string(),\n};\nself.destroy(mid);\nself.DlgResult().ctl.set_text(text);"),
            ("DlgSnackClick", "// A snackbar with an action, above the navigation bar.\nccl::widgetsets::skia::snackbar(self, \"Conversation archived\", Some(\"Undo\"), Some(Box::new(|| println!(\"gallery: undo\"))));\nself.DlgResult().ctl.set_text(\"Snackbar shown\");"),
        ],
        _ => Vec::new(),
    }
}

/// The `.rfm` of a gallery form as the template has it: the handlers its unit writes are named in it.
pub fn gallery_rfm(stem: &str, text: &str) -> String {
    let mut t = text.to_string();
    match stem {
        "Material" => t = with_property(&t, "DarkSwitch", "OnChange = DarkSwitchChange"),
        "Classic" => t = with_property(&t, "ClassicPage", "OnCreate = ClassicCreate"),
        "Dialogs" => {
            for (n, h) in [
                ("DlgInfo", "DlgInfoClick"),
                ("DlgAsk", "DlgAskClick"),
                ("DlgWarn", "DlgWarnClick"),
                ("DlgSnack", "DlgSnackClick"),
                ("DlgCopy", "DlgCopyClick"),
                ("DlgPaste", "DlgPasteClick"),
                ("DlgOpen", "DlgOpenClick"),
                ("DlgMenu", "DlgMenuClick"),
            ] {
                t = with_property(&t, n, &format!("OnClick = {h}"));
            }
        }
        _ => {}
    }
    t
}

/// The gallery's forms: the sample's, with `All` made from the classes registered in `app`.
pub fn gallery(app: &App) -> Vec<FormSpec> {
    let mut out = Vec::new();
    let mut used = HashSet::new();
    for stem in GALLERY_STEMS {
        if stem != "All" && stem != "Shell" {
            classes_used(gallery_text(stem), &mut used);
        }
    }
    for stem in GALLERY_STEMS {
        let rfm = if stem == "All" {
            all_controls_rfm(app, &used)
        } else {
            gallery_rfm(stem, gallery_text(stem))
        };
        out.push(FormSpec {
            stem,
            rfm,
            bodies: gallery_bodies(stem),
            helpers: gallery_helpers(stem),
        });
    }
    out
}

// ---- the All controls page ---------------------------------------------------------------------------------------

/// The class names `.rfm` text uses.
pub fn classes_used(text: &str, into: &mut HashSet<String>) {
    for line in text.lines() {
        if let Some(rest) = line.trim_start().strip_prefix("object ")
            && let Some((_, class)) = rest.split_once(": ")
        {
            into.insert(class.trim().to_string());
        }
    }
}

/// Classes that are not shown on the page: not controls that draw, or needing a service (a database, an editor
/// grammar, a web engine) the gallery's project does not have.
/// (`DockHost` and `OverlayPanel` are not public types of CCL: a form cannot name them.)
const SKIP: &[&str] = &[
    "Form",
    "Frame",
    "WebView",
    "Terminal",
    "CodeEdit",
    "Chart",
    "PrintPreview",
    "MarkdownView",
    "RichView",
    "Wizard",
    "LottieView",
    "MediaPlayer",
    "DockHost",
    "OverlayPanel",
];

/// Whether the project of the gallery can have the control `class`.
pub fn shown_on_all_page(app: &App, class: &str) -> bool {
    if SKIP.contains(&class) || class.starts_with("Md") {
        return false;
    }
    let Some(c) = app.classes.construct(class) else {
        return false;
    };
    // (An old name of a class is the class: `RollOut` is a `CategoryPanel`.)
    if c.as_control().is_none() || c.as_form().is_some() || c.class_name() != class {
        return false;
    }
    // From CCL itself, and needing none of the optional engines.
    if !app
        .classes
        .type_path(class)
        .is_some_and(|p| p.starts_with("ccl::"))
    {
        return false;
    }
    codegen::features_for_form(&format!("object X: {class}\nend\n"))
        .iter()
        .all(|f| {
            !(f.starts_with("db")
                || f.starts_with("code-editor")
                || *f == "webview"
                || f.starts_with("terminal")
                || f.starts_with("media")
                || f.starts_with("lottie"))
        })
}

/// The page that lists every other visible control class of `app`, each under its name at its default size, five a
/// section (the sections are what the gallery flows into columns).
pub fn all_controls_rfm(app: &App, used: &HashSet<String>) -> String {
    let mut names: Vec<String> = app.classes.names().to_vec();
    names.sort_by_key(|n| n.to_ascii_lowercase());
    let mut shown: Vec<(String, i32)> = Vec::new();
    for name in names {
        if used.contains(&name) || !shown_on_all_page(app, &name) {
            continue;
        }
        let Some(c) = app.classes.construct(&name) else {
            continue;
        };
        let h = c
            .as_control()
            .map_or(32, |c| c.ctl().height())
            .clamp(24, 160);
        shown.push((name, h));
    }
    let mut body = String::new();
    let mut top = 0;
    for (i, chunk) in shown.chunks(5).enumerate() {
        let mut y = 4;
        let mut inner = String::new();
        for (name, h) in chunk {
            inner.push_str(&format!("    object {name}Label: MdText\n      Left = 16\n      Top = {y}\n      Width = 328\n      Height = 22\n      Anchors = [akLeft, akTop, akRight]\n      Caption = '{name}'\n      Role = mtrLabel\n      Secondary = True\n    end\n"));
            y += 30;
            inner.push_str(&format!("    object {name}1: {name}\n      Left = 16\n      Top = {y}\n      Width = 328\n      Height = {h}\n      Anchors = [akLeft, akTop, akRight]\n    end\n"));
            y += h + 8;
        }
        y += 4;
        body.push_str(&format!("  object Section{}: Panel\n    Left = 0\n    Top = {top}\n    Width = 360\n    Height = {y}\n    BevelOuter = bvNone\n    Caption = ''\n{inner}  end\n", i + 1));
        top += y + 12;
    }
    format!(
        "object AllPage: Form\n  Caption = 'All'\n  StyleName = 'Material Light'\n  ClientWidth = 360\n  ClientHeight = {top}\n{body}end\n"
    )
}

// ---- writing the project -----------------------------------------------------------------------------------------

/// Writes `forms/<stem>.rfm` and `forms/<stem>.rs` of each form in `dir` (the unit is made as the designer makes it,
/// with a handler per event the form names); returns the CCL features the forms need.
pub fn write_forms(dir: &Path, specs: &[FormSpec]) -> std::io::Result<Vec<&'static str>> {
    let forms = dir.join("forms");
    std::fs::create_dir_all(&forms)?;
    let mut features: Vec<&'static str> = Vec::new();
    for spec in specs {
        let mut app = App::headless();
        let report = ccl::rfm::load(&mut app, &spec.rfm)
            .map_err(|e| std::io::Error::other(format!("{}.rfm: {e}", spec.stem)))?;
        let root = report
            .root
            .ok_or_else(|| std::io::Error::other(format!("{}.rfm has no form", spec.stem)))?;
        let mut u = unit_files(&app, root, spec.stem, "", &spec.bodies, false)?;
        u.code.push_str(spec.helpers);
        std::fs::write(forms.join(format!("{}.rfm", spec.stem)), &u.rfm)?;
        std::fs::write(forms.join(format!("{}.rs", spec.stem)), &u.code)?;
        features.extend(codegen::features_for_form(&u.rfm));
    }
    features.sort_unstable();
    features.dedup();
    Ok(features)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_property_is_added_once() {
        let t = "object F: Form\n  object B: Button\n    Caption = 'x'\n  end\nend\n";
        let a = with_property(t, "B", "OnClick = BClick");
        assert!(a.contains("    OnClick = BClick\n"), "{a}");
        assert_eq!(with_property(&a, "B", "OnClick = BClick"), a);
        let f = with_property(t, "F", "OnCreate = FCreate");
        assert!(
            f.starts_with("object F: Form\n  OnCreate = FCreate\n"),
            "{f}"
        );
    }
}

#[cfg(test)]
mod sample_tests {
    use super::*;

    /// Writes the sample gallery's units (and its `.rfm` as the designer writes them) from the forms there:
    /// `cargo test -p forge-core --lib regenerate_gallery_sample -- --ignored`.
    #[test]
    #[ignore = "tool: writes samples/android/gallery"]
    fn regenerate_gallery_sample() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/android/gallery");
        let specs: Vec<FormSpec> = GALLERY_STEMS
            .iter()
            .map(|stem| FormSpec {
                stem,
                rfm: gallery_rfm(
                    stem,
                    &std::fs::read_to_string(dir.join("forms").join(format!("{stem}.rfm")))
                        .unwrap(),
                ),
                bodies: gallery_bodies(stem),
                helpers: gallery_helpers(stem),
            })
            .collect();
        write_forms(&dir, &specs).unwrap();
    }
}
