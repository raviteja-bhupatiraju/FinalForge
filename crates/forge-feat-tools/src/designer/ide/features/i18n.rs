//! Localization in the designer (CCL feature `i18n`):
//!
//! * **Tools > Localize Form...**: a grid of the designed form's
//!   translatable strings (component, property, original, translation)
//!   for a culture chosen in a combo box; Save writes the culture delta
//!   beside the form (`unit1.de.rfm`: only what changes, like a `.resx`),
//!   Preview shows the form translated.
//! * **Tools > Preview Form in Culture...**: a combo of the cultures the
//!   form has deltas for; the form opens translated (and mirrored for a
//!   right-to-left culture) in a window of its own.
//! * **Tools > Extract Strings...**: the strings of the project's forms
//!   and of `tr!`/`tr_n!`/`resourcestring!` in its sources, as a gettext
//!   template (`.pot`), a culture's `.po` (translations already there are
//!   kept) or a Fluent `.ftl`.
//!
//! A project with deltas builds with `i18n` (`codegen::project_features`)
//! and its `main.rs` gets `ccl::i18n_setup!(app)`, which loads them.  The
//! designer itself never applies cultures to the form it edits
//! ([`ccl::i18n::set_auto_apply`] is off in the IDE).
//!
//! The logic is in plain functions ([`rows_for`], [`delta_from_rows`],
//! [`preview_form`], [`catalog_text`]); the commands only add dialogs.

use std::path::{Path, PathBuf};

use super::*;
use ccl::grids::{GridOption, StringGrid};
use ccl::i18n::extract::{self, Message};
use ccl::i18n::{Delta, PoCatalog};
use ccl::reflect::Value;
use ccl::stdctrls::{Button, ComboBox, ComboBoxStyle, Label};

pub const LOCALIZE: &str = "I18n.LocalizeForm";
pub const PREVIEW: &str = "I18n.PreviewCulture";
pub const EXTRACT: &str = "I18n.ExtractStrings";

/// Cultures offered besides the ones the form has deltas for.
pub const COMMON_CULTURES: &[&str] = &[
    "de", "fr", "es", "it", "pt-BR", "nl", "pl", "sv", "cs", "ru", "uk", "tr", "ja", "zh-CN", "ko",
    "ar", "he",
];

/// A row of the localize grid.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The component (empty: the form).
    pub component: String,
    pub class: String,
    pub property: String,
    pub original: String,
    /// Empty: not translated.
    pub translation: String,
}

/// The rows of form `root` (as designed), the translations from
/// `existing` (a delta read from disk).
pub fn rows_for(app: &App, root: ComponentId, existing: Option<&Delta>) -> Vec<Row> {
    ccl::i18n::localizable_strings(app, root)
        .into_iter()
        .map(|s| {
            let translation = existing
                .and_then(|d| d.get(&s.component, &s.property))
                .map(|v| match v {
                    Value::Str(t) => t.clone(),
                    Value::List(l) => l.join("\n"),
                    _ => String::new(),
                })
                .unwrap_or_default();
            Row {
                component: s.component,
                class: s.class,
                property: s.property,
                original: s.text,
                translation,
            }
        })
        .collect()
}

/// The delta of form `form` (class `class`) with the rows' translations:
/// what `existing` sets that the grid does not show (sizes, positions) is
/// kept; an emptied translation is dropped.
pub fn delta_from_rows(form: &str, class: &str, rows: &[Row], existing: Option<Delta>) -> Delta {
    let mut d = existing.unwrap_or_else(|| Delta::new(form, class));
    d.form = form.to_string();
    if d.class.is_empty() {
        d.class = class.to_string();
    }
    for r in rows {
        let t = r.translation.trim_end_matches(['\r', '\n']);
        if t.is_empty() || t == r.original {
            d.remove(&r.component, &r.property);
            continue;
        }
        // `Items`/`Lines` are lists: one line each.
        let value = if r.original.contains('\n') || matches!(r.property.as_str(), "Items" | "Lines")
        {
            Value::List(t.lines().map(str::to_string).collect())
        } else {
            Value::Str(t.to_string())
        };
        d.set(&r.component, &r.class, &r.property, value);
    }
    d
}

/// The culture typed or picked in a combo (`de - German` -> `de`).
pub fn culture_of(text: &str) -> String {
    text.split_whitespace().next().unwrap_or("").to_string()
}

/// Opens `rfm_text` (a form's `.rfm`) in a window of its own with
/// `delta` applied and, for a right-to-left culture, mirrored: a preview,
/// not the designed form.  The new form, shown.
pub fn preview_form(
    app: &mut App,
    rfm_text: &str,
    culture: &str,
    delta: Option<&Delta>,
) -> Option<ComponentId> {
    let report = ccl::rfm::load(app, rfm_text).ok()?;
    let root = report.root?;
    if let Some(d) = delta {
        ccl::i18n::apply_delta(app, root, d);
    }
    if ccl::i18n::is_rtl_culture(culture)
        && let Some(c) = app.control_mut(root)
    {
        c.ctl_mut()
            .set_bidi_mode(ccl::ctlext::BiDiMode::RightToLeft);
    }
    ccl::i18n::apply_bidi(app, root);
    if let Some(f) = app.form_mut(root) {
        let caption = f.form().caption().to_string();
        f.form_mut().set_caption(format!(
            "{caption} - preview ({})",
            if culture.is_empty() {
                "as designed"
            } else {
                culture
            }
        ));
    }
    app.show_form(root);
    Some(root)
}

/// The strings of the project in `dir` (its forms and sources).
pub fn extract_project(dir: &Path) -> Vec<Message> {
    extract::extract_dir(dir)
}

/// The catalog file `path` for `msgs`, by its extension: `.pot` a
/// template, `.ftl` Fluent, else `.po` (the culture from the file name,
/// `de.po`; the translations of `existing`, the file's text before, kept).
pub fn catalog_text(path: &Path, msgs: &[Message], existing: Option<&str>) -> String {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let culture = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.rsplit('.').next().unwrap_or(s).to_string())
        .filter(|c| ccl::i18n::delta::is_culture_name(c))
        .unwrap_or_default();
    let old = existing.map(PoCatalog::parse);
    let translate = |ctx: Option<&str>, id: &str| {
        use ccl::i18n::Catalog;
        old.as_ref().and_then(|c| c.get(ctx, id))
    };
    match ext.as_str() {
        "pot" => extract::to_pot(msgs),
        "ftl" => extract::to_ftl(msgs, |_, _| None),
        _ => extract::to_po(msgs, &culture, translate),
    }
}

#[derive(Default)]
pub struct I18nFeature {
    /// The last delta written (tests read it).
    pub last_saved: Option<PathBuf>,
}

impl I18nFeature {
    /// The designed form's file and root, or a message why not.
    fn designed(ide: &mut Ide, app: &mut App) -> Option<(PathBuf, ComponentId)> {
        let root = ide.design_root?;
        let file = ide
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten();
        match file {
            Some(f) => Some((PathBuf::from(f), root)),
            None => {
                ide.set_status(
                    app,
                    "Save the form first: its culture deltas go beside its .rfm file.",
                );
                None
            }
        }
    }

    fn localize(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((file, root)) = Self::designed(ide, app) else {
            if ide.design_root.is_none() {
                ide.set_status(app, "Localize Form: open a form in the designer first.");
            }
            return;
        };
        let form_name = app
            .get_dyn(root)
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        let class = app
            .get_dyn(root)
            .map(|c| c.class_name().to_string())
            .unwrap_or_else(|| "Form".into());
        let rfm_text = ccl::rfm::write(app, root);
        let mut cultures = ccl::i18n::delta::delta_cultures(&file);
        for c in COMMON_CULTURES {
            if !cultures.iter().any(|x| x.eq_ignore_ascii_case(c)) {
                cultures.push(c.to_string());
            }
        }
        // The dialog.
        let f = app.create::<Form>(None);
        {
            let form = &mut app[f];
            form.form.set_caption(format!("Localize {form_name}"));
            form.form.ctl.set_size(820, 560);
            form.form.set_position(Position::MainFormCenter);
        }
        let top = app.create_control::<ccl::extctrls::Panel>(Some(f.id()), f.id());
        app[top].ctl.set_align(Align::Top);
        app[top].ctl.set_height(40);
        app[top].bevel_outer = BevelKind::None;
        let l = app.create_control::<Label>(Some(f.id()), top.id());
        app[l].set_caption("&Culture:");
        app[l].ctl.set_position(10, 12);
        let combo = app.create_control::<ComboBox>(Some(f.id()), top.id());
        app[combo].style = ComboBoxStyle::DropDown;
        app[combo].ctl.set_bounds(70, 8, 140, 23);
        for c in &cultures {
            app[combo].items_mut().add(c.clone());
        }
        app[combo].set_text(cultures.first().cloned().unwrap_or_else(|| "de".into()));
        let hint = app.create_control::<Label>(Some(f.id()), top.id());
        app[hint].set_caption("Type the translations; empty ones keep the designed text.  Sizes and positions can go into the delta file too.");
        app[hint].ctl.set_position(222, 12);
        let bottom = app.create_control::<ccl::extctrls::Panel>(Some(f.id()), f.id());
        app[bottom].ctl.set_align(Align::Bottom);
        app[bottom].ctl.set_height(44);
        app[bottom].bevel_outer = BevelKind::None;
        let grid = app.create_control::<StringGrid>(Some(f.id()), f.id());
        {
            let g = &mut app[grid];
            g.ctl.set_align(Align::Client);
            g.set_col_count(4);
            g.set_fixed_cols(0);
            g.set_fixed_rows(1);
            let mut o = g.options();
            o.include(GridOption::Editing);
            o.include(GridOption::ColSizing);
            g.set_options(o);
            for (i, (h, w)) in [
                ("Component", 150),
                ("Property", 90),
                ("Original", 260),
                ("Translation", 290),
            ]
            .into_iter()
            .enumerate()
            {
                g.set_cell(i, 0, h);
                g.set_col_width(i, w);
            }
        }
        let rows: std::rc::Rc<std::cell::RefCell<Vec<Row>>> = Default::default();
        let fill = {
            let (rows, file) = (rows.clone(), file.clone());
            move |app: &mut App, culture: &str| {
                let existing =
                    std::fs::read_to_string(ccl::i18n::delta::delta_path(&file, culture))
                        .ok()
                        .and_then(|t| Delta::parse(&t).ok());
                let r = rows_for(app, root, existing.as_ref());
                let g = &mut app[grid];
                g.set_row_count(r.len() + 1);
                for (i, row) in r.iter().enumerate() {
                    g.set_cell(
                        0,
                        i + 1,
                        if row.component.is_empty() {
                            "(form)".to_string()
                        } else {
                            row.component.clone()
                        },
                    );
                    g.set_cell(1, i + 1, row.property.clone());
                    g.set_cell(2, i + 1, row.original.replace('\n', " | "));
                    g.set_cell(3, i + 1, row.translation.replace('\n', " | "));
                }
                *rows.borrow_mut() = r;
            }
        };
        let first = culture_of(app[combo].text());
        fill(app, &first);
        {
            let fill = std::rc::Rc::new(fill);
            let f2 = fill.clone();
            app[combo].on_select.set(move |app, sender, _| {
                let c = sender
                    .downcast_ref::<ComboBox>()
                    .map(|c| culture_of(c.text()))
                    .unwrap_or_default();
                f2(app, &c);
            });
        }
        // Reads the grid's translations into rows.
        let read = {
            let rows = rows.clone();
            move |app: &App| -> Vec<Row> {
                let g = &app[grid];
                rows.borrow()
                    .iter()
                    .enumerate()
                    .map(|(i, r)| Row {
                        translation: g.cell(3, i + 1).replace(" | ", "\n"),
                        ..r.clone()
                    })
                    .collect()
            }
        };
        let buttons: [(&str, i32, ModalResult); 3] = [
            ("&Preview", 470, ModalResult::None),
            ("&Save", 600, ModalResult::Ok),
            ("Cancel", 700, ModalResult::Cancel),
        ];
        for (caption, x, result) in buttons {
            let b = app.create_control::<Button>(Some(f.id()), bottom.id());
            app[b].set_caption(caption);
            app[b].ctl.set_bounds(x, 9, 92, 26);
            app[b].modal_result = result;
            app[b].default = result == ModalResult::Ok;
            app[b].cancel = result == ModalResult::Cancel;
            if result == ModalResult::None {
                let (read, rfm_text, form_name, class) = (
                    read.clone(),
                    rfm_text.clone(),
                    form_name.clone(),
                    class.clone(),
                );
                app[b].ctl.on_click.set(move |app, _, _| {
                    let culture = culture_of(app[combo].text());
                    let d = delta_from_rows(&form_name, &class, &read(app), None);
                    preview_form(app, &rfm_text, &culture, Some(&d));
                });
            }
        }
        app.sync();
        let ok = app.show_modal(f.id()) == ModalResult::Ok;
        let culture = culture_of(app[combo].text());
        let rows_now = read(app);
        app.destroy(f);
        if !ok {
            return;
        }
        if !ccl::i18n::delta::is_culture_name(&culture) {
            ide.set_status(
                app,
                format!("'{culture}' is not a culture name (de, fr-CA, zh-Hans)."),
            );
            return;
        }
        let path = ccl::i18n::delta::delta_path(&file, &culture);
        let existing = match std::fs::read_to_string(&path) {
            Ok(t) => match Delta::parse(&t) {
                Ok(d) => Some(d),
                // A file that exists but does not parse is somebody's work: not overwritten.
                Err(e) => {
                    ide.set_status(
                        app,
                        format!(
                            "{} cannot be read ({e}); fix or remove it first.",
                            path.display()
                        ),
                    );
                    return;
                }
            },
            Err(_) => None,
        };
        let d = delta_from_rows(&form_name, &class, &rows_now, existing);
        let n = d.entries.len();
        match std::fs::write(&path, d.to_rfm()) {
            Ok(()) => {
                ide.set_status(
                    app,
                    format!(
                        "Saved {} ({n} change(s)); the project now builds with i18n.",
                        path.display()
                    ),
                );
                self.last_saved = Some(path);
            }
            Err(e) => ide.set_status(app, format!("Could not save {}: {e}", path.display())),
        }
    }

    fn preview(&mut self, ide: &mut Ide, app: &mut App) {
        let Some((file, root)) = Self::designed(ide, app) else {
            if ide.design_root.is_none() {
                ide.set_status(
                    app,
                    "Preview in Culture: open a form in the designer first.",
                );
            }
            return;
        };
        let cultures = ccl::i18n::delta::delta_cultures(&file);
        let f = app.create::<Form>(None);
        {
            let form = &mut app[f];
            form.form.set_caption("Preview Form in Culture");
            form.form.ctl.set_size(380, 150);
            form.form.set_position(Position::MainFormCenter);
            form.form.set_border_style(FormBorderStyle::Dialog);
        }
        let l = app.create_control::<Label>(Some(f.id()), f.id());
        app[l].set_caption(if cultures.is_empty() { "No culture deltas yet (Tools > Localize Form makes one).  Right-to-left cultures (ar, he) preview mirrored:" } else { "&Culture (the form's deltas, or any culture):" });
        app[l].ctl.set_bounds(12, 12, 350, 34);
        let combo = app.create_control::<ComboBox>(Some(f.id()), f.id());
        app[combo].style = ComboBoxStyle::DropDown;
        app[combo].ctl.set_bounds(12, 50, 200, 23);
        for c in cultures
            .iter()
            .map(String::as_str)
            .chain(["(as designed)", "ar", "he"])
        {
            app[combo].items_mut().add(c);
        }
        app[combo].set_text(
            cultures
                .first()
                .cloned()
                .unwrap_or_else(|| "(as designed)".into()),
        );
        for (caption, x, result) in [
            ("&Preview", 186, ModalResult::Ok),
            ("Cancel", 276, ModalResult::Cancel),
        ] {
            let b = app.create_control::<Button>(Some(f.id()), f.id());
            app[b].set_caption(caption);
            app[b].ctl.set_bounds(x, 84, 84, 26);
            app[b].modal_result = result;
            app[b].default = result == ModalResult::Ok;
            app[b].cancel = result == ModalResult::Cancel;
        }
        app.sync();
        let ok = app.show_modal(f.id()) == ModalResult::Ok;
        let text = app[combo].text().to_string();
        app.destroy(f);
        if !ok {
            return;
        }
        let culture = if text.starts_with('(') {
            String::new()
        } else {
            culture_of(&text)
        };
        let rfm_text = ccl::rfm::write(app, root);
        let delta = ccl::i18n::culture_chain(&culture)
            .iter()
            .find_map(|c| std::fs::read_to_string(ccl::i18n::delta::delta_path(&file, c)).ok())
            .and_then(|t| Delta::parse(&t).ok());
        if preview_form(app, &rfm_text, &culture, delta.as_ref()).is_none() {
            ide.set_status(app, "The form did not load for the preview.");
        }
    }

    fn extract(&mut self, ide: &mut Ide, app: &mut App) {
        let dir = ide.project_root.clone().or_else(|| {
            let file = ide
                .with_surface(app, |_, s| s.designer.file_name.clone())
                .flatten()?;
            let p = PathBuf::from(file);
            let src = p.parent()?.to_path_buf();
            Some(if src.file_name().is_some_and(|n| n == "src") {
                src.parent()?.to_path_buf()
            } else {
                src
            })
        });
        let Some(dir) = dir else {
            ide.set_status(
                app,
                "Extract Strings: open a project (or a form in one) first.",
            );
            return;
        };
        let msgs = extract_project(&dir);
        if msgs.is_empty() {
            ide.set_status(app, "No strings found: forms' captions and hints, and tr!(\"...\") in the sources, are extracted.");
            return;
        }
        let locale = dir.join("locale");
        let d = app.create::<ccl::dialogs::SaveDialog>(None);
        {
            let s = &mut app[d].dlg;
            s.title = "Extract Strings".into();
            s.filter = "gettext template (*.pot)|*.pot|gettext catalog of a culture (*.po)|*.po|Fluent (*.ftl)|*.ftl".into();
            s.default_ext = "pot".into();
            s.initial_dir = locale.to_string_lossy().into_owned();
            s.file_name = locale.join("messages.pot").to_string_lossy().into_owned();
        }
        let chosen = app
            .with_taken_as::<ccl::dialogs::SaveDialog, _>(d, |app, s| {
                s.execute(app).then(|| s.dlg.file_name.clone())
            })
            .flatten();
        app.destroy(d);
        let Some(path) = chosen.map(PathBuf::from) else {
            return;
        };
        if let Some(p) = path.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        let existing = std::fs::read_to_string(&path).ok();
        let text = catalog_text(&path, &msgs, existing.as_deref());
        match std::fs::write(&path, text) {
            Ok(()) => ide.set_status(
                app,
                format!("{} string(s) written to {}.", msgs.len(), path.display()),
            ),
            Err(e) => ide.set_status(app, format!("Could not write {}: {e}", path.display())),
        }
    }
}

impl IdeFeature for I18nFeature {
    fn id(&self) -> &'static str {
        "i18n"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(LOCALIZE, "&Localize Form...")
                .menu("&Tools")
                .group(40),
            CommandSpec::new(PREVIEW, "Pre&view Form in Culture...")
                .menu("&Tools")
                .group(40),
            CommandSpec::new(EXTRACT, "E&xtract Strings...")
                .menu("&Tools")
                .group(40),
        ]
    }

    fn setup(&mut self, _ide: &mut Ide, _app: &mut App) {
        // The designer edits forms as designed: no culture, no mirroring.
        ccl::i18n::set_auto_apply(false);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            LOCALIZE => self.localize(ide, app),
            PREVIEW => self.preview(ide, app),
            EXTRACT => self.extract(ide, app),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORM: &str = "object Form1: Form
  Caption = 'Customers'
  object Button1: Button
    Caption = '&Save'
  end
  object ListBox1: ListBox
    Items.Strings = (
      'One'
      'Two')
  end
end
";

    #[test]
    fn extracted_strings_become_rows_a_delta_and_a_live_preview() {
        let mut app = App::headless();
        ccl::i18n::set_auto_apply(false);
        let root = ccl::rfm::load(&mut app, FORM).unwrap().root.unwrap();
        let mut existing = Delta::new("Form1", "Form");
        existing.set(
            "Button1",
            "Button",
            "Caption",
            Value::Str("&Speichern".into()),
        );
        existing.set("Button1", "Button", "Width", Value::Int(96));
        let mut rows = rows_for(&app, root, Some(&existing));
        let summary: Vec<(&str, &str, &str, &str)> = rows
            .iter()
            .map(|r| {
                (
                    r.component.as_str(),
                    r.property.as_str(),
                    r.original.as_str(),
                    r.translation.as_str(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                ("", "Caption", "Customers", ""),
                ("Button1", "Caption", "&Save", "&Speichern"),
                ("ListBox1", "Items", "One\nTwo", "")
            ]
        );
        rows[0].translation = "Kunden".into();
        rows[1].translation = String::new();
        rows[2].translation = "Eins\nZwei".into();
        let d = delta_from_rows("Form1", "Form", &rows, Some(existing));
        assert_eq!(d.get("", "Caption"), Some(&Value::Str("Kunden".into())));
        assert_eq!(d.get("Button1", "Caption"), None, "emptied: dropped");
        assert_eq!(d.get("Button1", "Width"), Some(&Value::Int(96)), "kept");
        assert_eq!(
            d.get("ListBox1", "Items"),
            Some(&Value::List(vec!["Eins".into(), "Zwei".into()]))
        );
        let p = preview_form(&mut app, FORM, "ar", Some(&d)).unwrap();
        assert_ne!(p, root);
        assert!(
            app.form(p)
                .unwrap()
                .form()
                .caption()
                .starts_with("Kunden - preview (ar)")
        );
        assert_eq!(
            app.control(p).unwrap().ctl().bidi_mode(),
            ccl::ctlext::BiDiMode::RightToLeft
        );
        assert_eq!(
            app.get_dyn(root).unwrap().get_prop("Caption"),
            Some(Value::Str("Customers".into())),
            "the designed form is untouched"
        );
        assert_eq!(culture_of("de - German"), "de");
    }

    #[test]
    fn catalog_text_is_pot_for_pot_files_and_merged_po_for_po_files() {
        let msgs = extract::from_rfm(FORM, "src/unit1.rfm");
        let pot = catalog_text(Path::new("locale/messages.pot"), &msgs, None);
        assert!(pot.contains("msgctxt \"Form1.Button1.Caption\""), "{pot}");
        let old = "msgctxt \"Form1.Caption\"\nmsgid \"Customers\"\nmsgstr \"Kunden\"\n";
        let po = catalog_text(Path::new("locale/de.po"), &msgs, Some(old));
        assert!(
            po.contains("\"Language: de\\n\"") && po.contains("msgstr \"Kunden\""),
            "{po}"
        );
        let ftl = catalog_text(Path::new("locale/fr.ftl"), &msgs, None);
        assert!(ftl.contains("form1-caption = Customers"), "{ftl}");
    }
}
