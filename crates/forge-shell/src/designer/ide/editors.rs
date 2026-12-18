//! Property editors opened by "..." in the Object Inspector, besides the
//! string list, collection, menu, color and picture editors: file and
//! folder names, a file dialog's `Filter`, fonts.  Design-time only, like
//! the whole designer: programs link none of it.

use std::path::Path;

use super::*;
use ccl::extctrls::Panel;
use ccl::grids::{GridOption, StringGrid};
use ccl::spin::SpinEdit;
use ccl::stdctrls::{CheckBox, Label};

/// The file types a file name property of `class` usually names.
pub fn filter_for(class: &str, prop: &str) -> &'static str {
    match (
        class.to_ascii_lowercase().as_str(),
        prop.to_ascii_lowercase().as_str(),
    ) {
        ("csvdataset", _) => {
            "CSV and TSV files (*.csv;*.tsv;*.txt)|*.csv;*.tsv;*.txt|All files (*.*)|*.*"
        }
        ("parquetdataset", _) => "Parquet files (*.parquet)|*.parquet|All files (*.*)|*.*",
        ("sqliteconnection", _) => {
            "SQLite databases (*.db;*.sqlite;*.sqlite3)|*.db;*.sqlite;*.sqlite3|All files (*.*)|*.*"
        }
        _ => "All files (*.*)|*.*",
    }
}

/// The file types a program (`editor = "exe"`) is.
const EXE_FILTER: &str = if cfg!(windows) {
    "Programs (*.exe;*.com;*.bat;*.cmd)|*.exe;*.com;*.bat;*.cmd|All files (*.*)|*.*"
} else {
    "All files (*)|*"
};

/// What the property at `path` of `target` says about its path editor
/// (`#[meta(editor = .., filter = ..)]`): the editor and the dialog's filter.
pub fn path_meta(app: &App, target: ComponentId, path: &str) -> (&'static str, &'static str) {
    let Some(c) = app.get_dyn(target) else {
        return ("", "");
    };
    let root = c.as_component() as &dyn ccl::reflect::Reflect;
    let (prefix, leaf) = path.rsplit_once('.').unwrap_or(("", path));
    let obj = if prefix.is_empty() {
        Some(root)
    } else {
        ccl::reflect::resolve_path(root, prefix)
    };
    obj.and_then(|o| o.prop_meta(leaf))
        .map_or(("", ""), |m| (m.editor, m.filter))
}

/// The dialog a text property gets: its declared editor, else a folder
/// for `InitialDir`, `Directory`, `Path` and a file for any other name.
pub fn path_editor_for(editor: &str, leaf: &str) -> ccl::reflect::PathEditor {
    use ccl::reflect::PathEditor;
    PathEditor::parse(editor).unwrap_or_else(|| {
        if ["InitialDir", "Directory", "Path"]
            .iter()
            .any(|n| leaf.eq_ignore_ascii_case(n))
        {
            PathEditor::Folder
        } else {
            PathEditor::File
        }
    })
}

impl Ide {
    /// "..." of a file or folder name: the dialog; a file in the project
    /// is named relative to it (programs run from the project's folder).
    pub fn file_name_editor(&mut self, app: &mut App, target: ComponentId, path: &str) {
        // A server connection's database: one of the server's.
        match crate::designer::data_editors::database_picker(app, target, path) {
            Some(Ok(db)) => return self.property_edited(app, path, &db),
            Some(Err(e)) => return self.set_status(app, format!("{path}: {e}")),
            None if app.get_dyn(target).is_some_and(|c| {
                crate::designer::data_editors::is_server_connection(c.class_name())
            }) =>
            {
                return;
            }
            None => {}
        }
        let class = app
            .get_dyn(target)
            .map(|c| c.class_name())
            .unwrap_or_default();
        let leaf = path.rsplit('.').next().unwrap_or(path).to_string();
        let current = app
            .get_dyn(target)
            .and_then(|c| c.get_path(path))
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        let project = self.current_project(app);
        let (editor, meta_filter) = path_meta(app, target, path);
        let mut kind = path_editor_for(editor, &leaf);
        if kind == ccl::reflect::PathEditor::FileOrFolder {
            use ccl::types::{ModalResult, MsgDlgBtn, MsgDlgButtons, MsgDlgType};
            let r = ccl::dialogs::message_dlg_def(
                app,
                &format!("{leaf} of {class}"),
                "Pick a file?\n\nYes: choose a file.  No: choose the folder that holds it.",
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel]),
                MsgDlgBtn::Yes,
            );
            kind = match r {
                ModalResult::Yes => ccl::reflect::PathEditor::File,
                ModalResult::No => ccl::reflect::PathEditor::Folder,
                _ => return,
            };
        }
        let folder = kind == ccl::reflect::PathEditor::Folder;
        let filter = if !meta_filter.is_empty() {
            meta_filter
        } else if kind == ccl::reflect::PathEditor::Exe {
            EXE_FILTER
        } else {
            filter_for(class, &leaf)
        };
        let chosen = if folder {
            let title = format!(
                "{leaf} of {}",
                app.get_dyn(target)
                    .map(|c| c.name().to_string())
                    .unwrap_or_default()
            );
            let dlg = self.folder_dialog(app, "property-folder", &title);
            let r = app
                .with_taken_as::<ccl::dialogs::SelectDirectoryDialog, _>(dlg, |app, d| {
                    d.execute(app).then(|| d.file_name.clone())
                })
                .flatten();
            app.destroy(dlg);
            r
        } else {
            let dlg = app.create::<OpenDialog>(Some(self.me()));
            {
                let d = &mut app[dlg].dlg;
                d.title = format!("{leaf} of {}", class);
                d.filter = filter.into();
                // A database or a data file need not exist yet.
                d.options = Default::default();
                if let Some(p) = &project {
                    d.initial_dir = p.to_string_lossy().to_string();
                }
                d.file_name = current.clone();
            }
            let r = app
                .with_taken_as::<OpenDialog, _>(dlg, |app, d| {
                    d.execute(app).then(|| d.dlg.file_name.clone())
                })
                .flatten();
            app.destroy(dlg);
            r
        };
        let Some(chosen) = chosen else { return };
        let shown = match &project {
            Some(p) => Path::new(&chosen)
                .strip_prefix(p)
                .map_or(chosen.clone(), |r| r.to_string_lossy().replace('\\', "/")),
            None => chosen,
        };
        self.property_edited(app, path, &shown);
    }

    /// "..." of a `Filter`: the Filter Editor.
    pub fn filter_editor(&mut self, app: &mut App, target: ComponentId, path: &str) {
        let current = app
            .get_dyn(target)
            .and_then(|c| c.get_path(path))
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        if let Some(new) = filter_editor_dialog(app, &current) {
            self.property_edited(app, path, &new);
        }
    }

    /// "..." of a `Font`: the Font dialog, its choices set as one change.
    pub fn font_editor(&mut self, app: &mut App, target: ComponentId, path: &str) {
        let Some(font) = app
            .get_dyn(target)
            .and_then(|c| {
                ccl::reflect::resolve_path(c.as_component() as &dyn ccl::reflect::Reflect, path)
            })
            .map(read_font)
        else {
            return;
        };
        let Some(new) = font_dialog(app, &font) else {
            return;
        };
        let props = [
            ("Name", Value::Str(new.name.clone())),
            ("Size", Value::Int(i64::from(new.size))),
            (
                "Style",
                Value::Set(
                    FontStyle::ALL
                        .iter()
                        .filter(|s| new.style.contains(**s))
                        .map(|s| s.ident().to_string())
                        .collect(),
                ),
            ),
            ("Color", Value::Color(new.color)),
        ];
        let texts: Vec<(String, String)> = props
            .iter()
            .map(|(n, v)| {
                (
                    format!("{path}.{n}"),
                    ccl::rfm::value_text(v).trim_matches('\'').to_string(),
                )
            })
            .collect();
        let r = self.with_surface(app, |app, s| s.set_properties(app, target, &texts));
        match r {
            Some(Err(e)) => self.set_status(app, format!("{path}: {e}")),
            _ => self.set_status(app, format!("{path} = {} {}", new.name, new.size)),
        }
    }
}

pub fn read_font(r: &dyn ccl::reflect::Reflect) -> Font {
    let mut f = Font::default();
    if let Some(Value::Str(n)) = r.get_prop("Name") {
        f.name = n;
    }
    if let Some(Value::Int(s)) = r.get_prop("Size") {
        f.size = s as i32;
    }
    if let Some(Value::Set(s)) = r.get_prop("Style") {
        for st in FontStyle::ALL {
            if s.iter().any(|x| x == st.ident()) {
                f.style.include(*st);
            }
        }
    }
    if let Some(Value::Color(c)) = r.get_prop("Color") {
        f.color = c;
    }
    f
}

pub fn ok_cancel(app: &mut App, form: ComponentId, parent: ComponentId, y: i32, right: i32) {
    for (caption, result, x) in [
        ("OK", ModalResult::Ok, right - 182),
        ("Cancel", ModalResult::Cancel, right - 92),
    ] {
        let b = app.create_control::<Button>(Some(form), parent);
        let btn = &mut app[b];
        btn.ctl.set_caption(caption);
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl.set_bounds(x, y, 86, 26);
        btn.ctl
            .set_anchors(Anchors::of(&[AnchorKind::Right, AnchorKind::Bottom]));
    }
}

/// The Filter Editor: `Text files (*.txt)|*.txt|...` as a table of names
/// and masks.  Returns the new filter.
pub fn filter_editor_dialog(app: &mut App, filter: &str) -> Option<String> {
    let parts: Vec<&str> = filter.split('|').collect();
    let mut rows: Vec<(String, String)> = parts
        .chunks(2)
        .filter(|p| !p[0].is_empty())
        .map(|p| (p[0].to_string(), p.get(1).unwrap_or(&"").to_string()))
        .collect();
    rows.extend(std::iter::repeat_n((String::new(), String::new()), 4));
    let f = app.create_form::<Form>();
    let me = f.id();
    {
        let form = &mut app[f];
        form.form.set_caption("Filter Editor");
        form.form.ctl.set_size(520, 320);
        form.form.set_position(Position::MainFormCenter);
    }
    let grid = app.create_control::<StringGrid>(Some(me), me);
    {
        let g = &mut app[grid];
        g.ctl.set_bounds(12, 12, 496, 250);
        g.ctl.set_anchors(Anchors::of(&[
            AnchorKind::Left,
            AnchorKind::Top,
            AnchorKind::Right,
            AnchorKind::Bottom,
        ]));
        g.set_col_count(2);
        g.set_row_count(rows.len() + 1);
        g.set_fixed_cols(0);
        g.set_fixed_rows(1);
        g.set_col_width(0, 280);
        g.set_col_width(1, 190);
        let mut o = g.options();
        o.include(GridOption::Editing);
        o.include(GridOption::Tabs);
        o.include(GridOption::AlwaysShowEditor);
        g.set_options(o);
        g.set_cell(0, 0, "Filter Name");
        g.set_cell(1, 0, "Filter");
        for (i, (name, mask)) in rows.iter().enumerate() {
            g.set_cell(0, i + 1, name.clone());
            g.set_cell(1, i + 1, mask.clone());
        }
    }
    ok_cancel(app, me, me, 278, 508);
    app.sync();
    app.set_focus(grid.id());
    let r = app.show_modal(me);
    let out = (r == ModalResult::Ok).then(|| {
        app.with_taken_as::<StringGrid, _>(grid, |app, g| g.commit_editor(app));
        let g = &app[grid];
        (1..g.row_count())
            .filter(|&r| !g.cell(0, r).trim().is_empty())
            .map(|r| format!("{}|{}", g.cell(0, r).trim(), g.cell(1, r).trim()))
            .collect::<Vec<_>>()
            .join("|")
    });
    app.destroy(f);
    out
}

/// Font names the Font dialog offers (any other can be typed).
const FONT_NAMES: [&str; 16] = [
    "default",
    "Segoe UI",
    "Arial",
    "Calibri",
    "Cambria",
    "Candara",
    "Consolas",
    "Courier New",
    "Georgia",
    "Lucida Console",
    "Tahoma",
    "Times New Roman",
    "Trebuchet MS",
    "Verdana",
    "DejaVu Sans",
    "Noto Sans",
];

/// The Font dialog: name, size, style and color, with a preview.
pub fn font_dialog(app: &mut App, font: &Font) -> Option<Font> {
    let f = app.create_form::<Form>();
    let me = f.id();
    {
        let form = &mut app[f];
        form.form.set_caption("Font");
        form.form.ctl.set_size(460, 330);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Dialog);
    }
    let label = |app: &mut App, text: &str, x: i32, y: i32| {
        let l = app.create_control::<Label>(Some(me), me);
        app[l].ctl.set_bounds(x, y, 120, 18);
        app[l].set_caption(text);
    };
    label(app, "&Font:", 12, 12);
    let name = app.create_control::<ComboBox>(Some(me), me);
    {
        let c = &mut app[name];
        c.ctl.set_bounds(12, 32, 220, 24);
        for n in FONT_NAMES {
            c.items_mut().add(n);
        }
        c.set_text(if font.name.is_empty() {
            "default".to_string()
        } else {
            font.name.clone()
        });
    }
    label(app, "&Size:", 248, 12);
    let size = app.create_control::<SpinEdit>(Some(me), me);
    {
        let s = &mut app[size];
        s.ctl.set_bounds(248, 32, 80, 24);
        s.set_min_value(0);
        s.set_max_value(200);
        s.set_value(i64::from(font.size));
    }
    label(app, "Colo&r:", 344, 12);
    let color = app.create_control::<ComboBox>(Some(me), me);
    {
        let c = &mut app[color];
        c.ctl.set_bounds(344, 32, 104, 24);
        for n in crate::designer::propgrid::color_names() {
            c.items_mut().add(n);
        }
        c.set_text(font.color.to_rfm());
    }
    let styles = [
        (FontStyle::Bold, "&Bold"),
        (FontStyle::Italic, "&Italic"),
        (FontStyle::Underline, "&Underline"),
        (FontStyle::StrikeOut, "S&trikeout"),
    ];
    let mut boxes = Vec::new();
    for (i, (st, caption)) in styles.iter().enumerate() {
        let b = app.create_control::<CheckBox>(Some(me), me);
        app[b].ctl.set_bounds(12 + (i as i32) * 108, 68, 104, 22);
        app[b].set_caption(*caption);
        app[b].set_checked(font.style.contains(*st));
        boxes.push(b);
    }
    let sample = app.create_control::<Panel>(Some(me), me);
    {
        let p = &mut app[sample];
        p.ctl.set_bounds(12, 102, 436, 140);
        p.bevel_outer = BevelKind::Lowered;
        p.ctl.set_color(Color::WINDOW);
        p.ctl.set_parent_font(false);
        p.set_caption("AaBbYyZz 0123");
    }
    let checks = boxes.clone();
    let current = std::rc::Rc::new(move |app: &App| -> Font {
        let mut f = Font::default();
        let n = app[name].text().trim().to_string();
        f.name = if n.eq_ignore_ascii_case("default") {
            String::new()
        } else {
            n
        };
        f.size = app[size].value() as i32;
        f.color = Color::from_rfm(app[color].text().trim()).unwrap_or(Color::DEFAULT);
        for (b, (st, _)) in checks.iter().zip(styles.iter()) {
            if app[*b].checked() {
                f.style.include(*st);
            }
        }
        f
    });
    let read = current.clone();
    let preview = std::rc::Rc::new(move |app: &mut App| {
        let f = read(app);
        app[sample].ctl.set_font(f);
    });
    preview(app);
    // (The preview reads these controls: once the sender is back, not while its own handler runs.)
    let later = |p: std::rc::Rc<dyn Fn(&mut App)>| {
        move |app: &mut App, sender: &mut dyn Component, _: &mut ()| {
            let (p, id) = (p.clone(), sender.base().id());
            app.defer_until_back(id, move |app| p(app));
        }
    };
    for id in [name.id(), color.id()] {
        if let Some(c) = app.get_mut::<ComboBox>(id) {
            c.on_change.set(later(preview.clone()));
        }
    }
    app[size].on_change.set(later(preview.clone()));
    for b in &boxes {
        let p = preview.clone();
        app[*b].on_click.set(move |app, _, _| p(app));
    }
    ok_cancel(app, me, me, 260, 448);
    app.sync();
    let r = app.show_modal(me);
    let out = (r == ModalResult::Ok).then(|| current(app));
    app.destroy(f);
    out
}

#[cfg(test)]
mod path_editor_tests {
    use super::path_editor_for;
    use ccl::reflect::PathEditor;

    #[test]
    fn the_declared_editor_wins_over_the_name() {
        assert_eq!(path_editor_for("folder", "FileName"), PathEditor::Folder);
        assert_eq!(path_editor_for("exe", "Path"), PathEditor::Exe);
        assert_eq!(
            path_editor_for("file_or_folder", "DllPath"),
            PathEditor::FileOrFolder
        );
    }

    #[test]
    fn the_name_decides_when_nothing_is_declared() {
        assert_eq!(path_editor_for("", "InitialDir"), PathEditor::Folder);
        assert_eq!(path_editor_for("", "directory"), PathEditor::Folder);
        assert_eq!(path_editor_for("", "FileName"), PathEditor::File);
    }
}
