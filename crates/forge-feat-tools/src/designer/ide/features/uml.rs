//! The Model menu (UML views, `uml_ui.rs`) as a feature: its commands,
//! their code-editor context items, the model's idle refresh and the
//! reset when the project changes.

use super::*;

/// The command ids keep the old `IdeCommand` names, so key mappings
/// saved before the move still apply.
const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("ClassDiagram", "&Class Diagram")
        .menu("&Model")
        .group(0)
        .key("Shift+Ctrl+D"),
    CommandSpec::new("ProjectClassDiagram", "&Project Class Diagram")
        .menu("&Model")
        .group(0),
    CommandSpec::new("ShowInDiagram", "&Show in Class Diagram")
        .menu("&Model")
        .group(0)
        .context("Show in Class &Diagram"),
    CommandSpec::new("ModuleDiagram", "&Module Dependencies")
        .menu("&Model")
        .group(0),
    CommandSpec::new("TraitImplementations", "&Trait Implementations")
        .menu("&Model")
        .group(0)
        .context("Trait &Implementations"),
    CommandSpec::new("CallHierarchy", "Call &Hierarchy")
        .menu("&Model")
        .group(0)
        .key("Shift+Alt+H")
        .context("Call &Hierarchy"),
    CommandSpec::new("OpenDiagram", "&Open Diagram...")
        .menu("&Model")
        .group(1),
    CommandSpec::new("ExportDiagram", "&Export Diagram...")
        .menu("&Model")
        .group(1),
    CommandSpec::new("RefreshModel", "&Refresh Code Model")
        .menu("&Model")
        .group(1),
];

#[derive(Default)]
pub struct UmlFeature;

impl IdeFeature for UmlFeature {
    fn id(&self) -> &'static str {
        "uml"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        ide.uml_execute(app, cmd);
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        ide.uml_idle(app);
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        if let IdeEvent::ProjectOpened(_)
        | IdeEvent::ActiveRootChanged(_)
        | IdeEvent::ProjectClosed(_) = ev
        {
            ide.uml_project_changed(app);
        }
    }
}
