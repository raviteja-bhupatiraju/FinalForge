//! View > Maximize Editor: the docks and the bottom pane hidden, the editor (and its tab strip)
//! filling the window; the tool bar and status bar stay (Zen mode hides those too).  Double-click
//! an editor tab does the same (`layout/maxeditor.rs`).  Maximize Tool Window is the same for the
//! tool windows (`layout/maxpane.rs`).

use super::*;

pub const MAXIMIZE: &str = "View.MaximizeEditor";
/// Palette only (the View menu has no letter to spare): maximizes the tool window that has the
/// keyboard, or restores the layout.  Double-clicking a tool window's tab does the same.
pub const MAXIMIZE_TOOL: &str = "View.MaximizeToolWindow";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(MAXIMIZE, "Ma&ximize Editor")
        .menu("&View")
        .group(FEATURE_GROUP)
        .check()
        .key("Shift+Ctrl+F12"),
    CommandSpec::new(MAXIMIZE_TOOL, "View: Maximize Tool Window").key("Shift+Alt+Enter"),
];

#[derive(Default)]
pub struct MaxEditorFeature;

impl IdeFeature for MaxEditorFeature {
    fn id(&self) -> &'static str {
        "maxeditor"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        if cmd == MAXIMIZE {
            ide.toggle_editor_maximized(app);
        } else if cmd == MAXIMIZE_TOOL {
            ide.toggle_pane_maximized(app);
        }
    }
}
