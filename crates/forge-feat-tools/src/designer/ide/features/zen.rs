//! View > Zen Mode (VS Code's): only the editor and the menu, until it is toggled off.  The docks,
//! the bottom pane, the tool bar and the status bar are hidden and the window is maximized; the
//! layout that was there comes back as it was (and is never saved while Zen is on).

use super::*;

pub const ZEN: &str = "View.ZenMode";

const COMMANDS: &[CommandSpec] = &[CommandSpec::new(ZEN, "&Zen Mode")
    .menu("&View")
    .group(FEATURE_GROUP)
    .check()
    .key("Shift+Alt+Z")];

#[derive(Default)]
pub struct ZenFeature;

impl IdeFeature for ZenFeature {
    fn id(&self) -> &'static str {
        "zen"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        if cmd == ZEN {
            let on = !ide.zen_mode();
            ide.set_zen_mode(app, on);
            ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(ZEN)), ide.zen_mode());
            if on {
                ide.set_status(
                    app,
                    "Zen Mode: View > Zen Mode (Shift+Alt+Z) brings the windows back.",
                );
            }
        }
    }
}
