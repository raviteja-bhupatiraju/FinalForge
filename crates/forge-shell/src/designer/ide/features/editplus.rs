//! Text-editing extras (docs/src/guides/editor-features.markdown, "Text
//! editing"): Toggle Case, Cycle Expand Word (Alt+/), Auto-Indent Lines
//! (Ctrl+I in the Eclipse profile, Ctrl+Alt+I in IntelliJ's), Overwrite
//! Mode (Insert), CamelHump word stops and Smart Paste.  The editing is
//! the code editor's own (`ccl::extra::EditorAction`, one module per
//! feature in `codeedit`); this feature gives them menu items, palette
//! entries and keys, and applies the two settings (`editor.camel_humps`,
//! off by default, and `editor.smart_paste`, on) to every editor.

use super::*;

const SET_CAMEL: &str = "editor.camel_humps";
const SET_SMART_PASTE: &str = "editor.smart_paste";

const VIEW: &str = "&View/&Editor";
const CASE: &str = "&Edit/Transform Ca&se";
const SELECTION: &str = "&Edit/Text Selection";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new("Editor.ToggleCase", "To&ggle Case")
        .menu(CASE)
        .group(10),
    CommandSpec::new("Editor.AutoIndent", "Auto-&Indent Lines")
        .menu(SELECTION)
        .group(112),
    CommandSpec::new("Editor.CycleExpandWord", "Cycle E&xpand Word")
        .menu(SELECTION)
        .group(113)
        .key("Alt+/"),
    CommandSpec::new("Editor.CycleExpandWordBack", "Cycle Expand Word &Back")
        .menu(SELECTION)
        .group(113)
        .key("Shift+Alt+/"),
    CommandSpec::new("Editor.ToggleOverwrite", "&Overwrite Mode")
        .menu(VIEW)
        .group(110)
        .key("Ins")
        .check(),
    CommandSpec::new("Editor.CamelHumps", "&CamelHump Word Stops")
        .menu(VIEW)
        .group(122)
        .check(),
    CommandSpec::new("Editor.SmartPaste", "Smart Paste (&Indent Block)")
        .menu(VIEW)
        .group(122)
        .check(),
];

#[derive(Default)]
pub struct EditPlusFeature;

impl EditPlusFeature {
    fn flag(ide: &Ide, key: &str, default: bool) -> bool {
        ide.feature_setting(key).map_or(default, |v| v == "true")
    }

    fn apply_to(ide: &Ide, app: &mut App, e: Handle<CodeEdit>) {
        app[e].set_camel_humps(Self::flag(ide, SET_CAMEL, false));
        app[e].set_smart_paste(Self::flag(ide, SET_SMART_PASTE, true));
    }

    fn apply_all(&self, ide: &mut Ide, app: &mut App) {
        let editors: Vec<Handle<CodeEdit>> = ide.docs.iter().map(|d| d.editor).collect();
        for e in editors {
            Self::apply_to(ide, app, e);
        }
        self.update_checks(ide, app);
    }

    fn update_checks(&self, ide: &mut Ide, app: &mut App) {
        let overwrite = ide.active_editor(app).is_some_and(|e| app[e].overwrite());
        for (id, on) in [
            ("Editor.CamelHumps", Self::flag(ide, SET_CAMEL, false)),
            ("Editor.SmartPaste", Self::flag(ide, SET_SMART_PASTE, true)),
            ("Editor.ToggleOverwrite", overwrite),
        ] {
            ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(id)), on);
        }
    }

    fn toggle(&self, ide: &mut Ide, app: &mut App, key: &str, default: bool, what: &str) {
        let on = !Self::flag(ide, key, default);
        ide.set_feature_setting(app, key, if on { "true" } else { "false" });
        self.apply_all(ide, app);
        ide.set_status(app, format!("{what} {}.", if on { "on" } else { "off" }));
    }
}

impl IdeFeature for EditPlusFeature {
    fn id(&self) -> &'static str {
        "editplus"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            "Editor.CamelHumps" => {
                return self.toggle(ide, app, SET_CAMEL, false, "CamelHump word stops");
            }
            "Editor.SmartPaste" => {
                return self.toggle(ide, app, SET_SMART_PASTE, true, "Smart paste");
            }
            _ => {}
        }
        let Some(action) = crate::keys::editor_action(cmd) else {
            return;
        };
        let Some(e) = ide.active_editor(app) else {
            return ide.set_status(app, "Open a code file first.");
        };
        let action = ccl::extra::EditorAction::from_name(action);
        app.with_taken_as::<CodeEdit, _>(e.id(), |app, ed| ed.run_action(app, &action));
        app.set_focus(e.id());
        self.update_checks(ide, app);
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::FileOpened { editor, .. } => Self::apply_to(ide, app, *editor),
            IdeEvent::SettingsChanged => self.apply_all(ide, app),
            IdeEvent::ActiveFileChanged(_) => self.update_checks(ide, app),
            _ => {}
        }
    }
}
