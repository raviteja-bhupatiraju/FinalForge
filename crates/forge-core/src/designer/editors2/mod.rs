//! Component editors of the newer components (Delphi's design-time
//! editors): the page verbs of the page stacks (`CardPanel`, `Notebook`,
//! `PageList`, `Wizard`, `NavigationPane`, `CategoryPanelGroup`) and
//! turning their pages with a click, the `ControlCollection` of a grid
//! panel, the collection editors with a live preview (`StringGrid` and
//! `ListView` columns, `ValueListEditor.ItemProps`, `ComboBoxEx.ItemsEx`
//! and every other collection), the `TaskDialog` editor, the `Chart`
//! editor and the `ImageList` editor with image names.
//!
//! Every change goes through the designer (`DesignSurface`), one undo step
//! each, and Ctrl+Z / Ctrl+Y work inside the editors.  Design-time only.

use ccl::app::App;
use ccl::component::ComponentId;

use super::DesignSurface;

pub mod binding;
pub mod chart;
pub mod collection;
pub mod containers;
pub mod gridpanel;
pub mod imagelist;
pub mod taskdialog;
pub(crate) mod ui;

/// A verb of these editors (inside [`super::Verb::Ext`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verb2 {
    /// A new page (card, category, wizard page) in the page stack the
    /// component is (in).
    AddPage,
    /// Deletes the page shown.
    DeletePage,
    NextPage,
    PreviousPage,
    /// The collection editor of a collection property.
    Collection(String),
    /// The TaskDialog editor.
    TaskDialogEditor,
    /// Runs a copy of the TaskDialog.
    TestTaskDialog,
    /// The Chart editor.
    ChartEditor,
}

impl Verb2 {
    /// Whether the verb opens a dialog (the IDE runs it once it is back).
    pub fn is_dialog(&self) -> bool {
        matches!(
            self,
            Verb2::Collection(_)
                | Verb2::TaskDialogEditor
                | Verb2::TestTaskDialog
                | Verb2::ChartEditor
        )
    }
}

/// The class name of `id`.
pub fn class_of(app: &App, id: ComponentId) -> &'static str {
    app.get_dyn(id).map_or("", |c| c.class_name())
}

/// The collection a component's "... Editor" verb edits: `(caption, property)`.
fn collection_verbs(class: &str) -> &'static [(&'static str, &'static str)] {
    match class {
        "StringGrid" | "DrawGrid" | "ListView" => &[("Columns Editor...", "Columns")],
        "ValueListEditor" => &[("ItemProps Editor...", "ItemProps")],
        "ComboBoxEx" => &[("ItemsEx Editor...", "ItemsEx")],
        "ImageListBox" => &[("Items Editor...", "Items")],
        "GridPanel" => &[
            ("ControlCollection Editor...", "ControlCollection"),
            ("Columns Editor...", "ColumnCollection"),
            ("Rows Editor...", "RowCollection"),
        ],
        "FlowPanel" => &[("ControlCollection Editor...", "ControlCollection")],
        "ChartToolset" => &[("Tools Editor...", "Tools")],
        "MultiStringHolder" => &[("MultipleStrings Editor...", "MultipleStrings")],
        "ChangeNotify" => &[("Notifications Editor...", "Notifications")],
        "FormStorage" => &[("StoredValues Editor...", "StoredValues")],
        _ => &[],
    }
}

/// The verbs of component `id`, with their menu captions.
pub fn verbs(app: &App, id: ComponentId) -> Vec<(String, Verb2)> {
    let mut out = Vec::new();
    if let Some((deck, kind)) = containers::deck_of(app, id) {
        let noun = kind.noun();
        out.push((format!("Add {noun}"), Verb2::AddPage));
        if kind.has_active() {
            if containers::active(app, deck).is_some() {
                out.push((format!("Delete {noun}"), Verb2::DeletePage));
            }
            let step = if kind == containers::DeckKind::CardPanel {
                "Card"
            } else {
                "Page"
            };
            out.push((format!("Next {step}"), Verb2::NextPage));
            out.push((format!("Previous {step}"), Verb2::PreviousPage));
        }
    }
    let class = class_of(app, id);
    for (caption, prop) in collection_verbs(class) {
        out.push((caption.to_string(), Verb2::Collection(prop.to_string())));
    }
    match class {
        "TaskDialog" => {
            out.push(("Task Dialog Editor...".into(), Verb2::TaskDialogEditor));
            out.push(("Test Task Dialog".into(), Verb2::TestTaskDialog));
        }
        "Chart" => out.push(("Chart Editor...".into(), Verb2::ChartEditor)),
        _ => {}
    }
    out
}

/// What a double click on `id` opens, when it is one of these editors.
pub fn default_verb(app: &App, id: ComponentId) -> Option<Verb2> {
    match class_of(app, id) {
        "TaskDialog" => Some(Verb2::TaskDialogEditor),
        "Chart" => Some(Verb2::ChartEditor),
        "ComboBoxEx" => Some(Verb2::Collection("ItemsEx".into())),
        "ChartToolset" | "MultiStringHolder" | "ChangeNotify" | "FormStorage" => {
            collection_verbs(class_of(app, id))
                .first()
                .map(|(_, p)| Verb2::Collection(p.to_string()))
        }
        _ => None,
    }
}

/// The editor the "..." of collection property `path` of `id` opens.
pub fn collection_verb(app: &App, id: ComponentId, path: &str) -> Verb2 {
    match (class_of(app, id), path) {
        ("Chart", p) if p.eq_ignore_ascii_case("Series") => Verb2::ChartEditor,
        ("TaskDialog", p)
            if p.eq_ignore_ascii_case("Buttons") || p.eq_ignore_ascii_case("RadioButtons") =>
        {
            Verb2::TaskDialogEditor
        }
        _ => Verb2::Collection(path.to_string()),
    }
}

/// Runs a verb that needs no dialog (the page verbs).
pub fn execute(
    s: &mut DesignSurface,
    app: &mut App,
    id: ComponentId,
    verb: &Verb2,
) -> Result<(), String> {
    let (deck, kind) = containers::deck_of(app, id).ok_or("not in a page container")?;
    match verb {
        Verb2::AddPage => {
            let page = containers::add_page(s, app, deck, kind)?;
            s.designer.selection = vec![page];
        }
        Verb2::DeletePage => {
            let page = containers::active(app, deck).ok_or("no page shown")?;
            s.checkpoint(app);
            app.destroy(page);
            s.designer.selection = vec![deck];
        }
        Verb2::NextPage | Verb2::PreviousPage => {
            let page =
                containers::step(app, deck, *verb == Verb2::NextPage).ok_or("no other page")?;
            s.designer.selection = vec![page];
        }
        _ => return Err("this verb opens a dialog".into()),
    }
    s.after_change(app);
    ccl::fire!(s.on_selection_change, app, s, &mut ());
    Ok(())
}

/// Runs a dialog verb on `target`: the editors go through the designer
/// `surface` (of the designed form `root`).
pub fn run_dialog(
    app: &mut App,
    surface: ComponentId,
    root: ComponentId,
    target: ComponentId,
    verb: &Verb2,
) -> Option<String> {
    let name = app
        .get_dyn(target)
        .map(|c| c.name().to_string())
        .unwrap_or_default();
    match verb {
        Verb2::Collection(path) => {
            collection::open(app, surface, root, target, path);
            Some(format!("{name}.{path} edited."))
        }
        Verb2::TaskDialogEditor => {
            taskdialog::editor_dialog(app, surface, root, target);
            Some(format!("{name} edited."))
        }
        Verb2::TestTaskDialog => Some(match taskdialog::test(app, target) {
            Some(r) => format!("The dialog returned {r}."),
            None => "This dialog cannot be tested here.".into(),
        }),
        Verb2::ChartEditor => {
            chart::editor_dialog(app, surface, root, target);
            Some(format!("{name} edited."))
        }
        _ => None,
    }
}
