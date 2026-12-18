//! Window menu: the bottom pane's tool window groups (`layout/dockgroups.rs`) and the layout
//! reset.  Move the active tool window to the next or previous group or to a new one, focus the
//! next or previous group, maximize a group, equalize the groups, close a group.  Dragging a tab
//! and the tab's menu do the same with the mouse.

use super::*;
use crate::dock::zones::Side;

pub const RESET: &str = "Window.ResetLayout";
pub const MOVE_NEXT: &str = "Window.MoveToolWindowNextGroup";
pub const MOVE_PREV: &str = "Window.MoveToolWindowPreviousGroup";
pub const NEW_RIGHT: &str = "Window.MoveToolWindowNewGroupRight";
pub const NEW_DOWN: &str = "Window.MoveToolWindowNewGroupDown";
pub const FOCUS_NEXT: &str = "Window.FocusNextToolGroup";
pub const FOCUS_PREV: &str = "Window.FocusPreviousToolGroup";
pub const MAXIMIZE: &str = "Window.MaximizeToolGroup";
pub const EQUALIZE: &str = "Window.EqualizeToolGroups";
pub const CLOSE_GROUP: &str = "Window.CloseToolGroup";

const W: &str = "&Window";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(RESET, "&Reset Layout").menu(W).group(10),
    CommandSpec::new(MOVE_NEXT, "Move Tool Window to &Next Group")
        .menu(W)
        .group(20)
        .key("Shift+Ctrl+Alt+Right"),
    CommandSpec::new(MOVE_PREV, "Move Tool Window to &Previous Group")
        .menu(W)
        .group(20)
        .key("Shift+Ctrl+Alt+Left"),
    CommandSpec::new(NEW_RIGHT, "Move Tool Window to New Group &Right")
        .menu(W)
        .group(20),
    CommandSpec::new(NEW_DOWN, "Move Tool Window to New Group &Down")
        .menu(W)
        .group(20),
    CommandSpec::new(FOCUS_NEXT, "&Focus Next Tool Window Group")
        .menu(W)
        .group(30)
        .key("Shift+Ctrl+Alt+PgDn"),
    CommandSpec::new(FOCUS_PREV, "Focus Pre&vious Tool Window Group")
        .menu(W)
        .group(30)
        .key("Shift+Ctrl+Alt+PgUp"),
    CommandSpec::new(MAXIMIZE, "Ma&ximize Tool Window Group")
        .menu(W)
        .group(30)
        .check()
        .key("Shift+Ctrl+Alt+M"),
    CommandSpec::new(EQUALIZE, "&Equalize Tool Window Groups")
        .menu(W)
        .group(30),
    CommandSpec::new(CLOSE_GROUP, "&Close Tool Window Group")
        .menu(W)
        .group(30),
];

#[derive(Default)]
pub struct ToolGroupsFeature;

impl IdeFeature for ToolGroupsFeature {
    fn id(&self) -> &'static str {
        "toolgroups"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            RESET => ide.reset_layout(app),
            MOVE_NEXT => ide.tool_move_current(app, 1),
            MOVE_PREV => ide.tool_move_current(app, -1),
            NEW_RIGHT => ide.tool_move_current_new_group(app, Side::Right),
            NEW_DOWN => ide.tool_move_current_new_group(app, Side::Bottom),
            FOCUS_NEXT => ide.tool_focus_step(app, 1),
            FOCUS_PREV => ide.tool_focus_step(app, -1),
            MAXIMIZE => {
                ide.tool_toggle_maximised(app);
                let on = ide.tool_group_maximised();
                ide.set_command_checked(app, IdeCommand::Ext(ExtCommand(MAXIMIZE)), on);
            }
            EQUALIZE => ide.tool_equalize(app),
            CLOSE_GROUP => ide.tool_close_group(app),
            _ => {}
        }
    }
}
