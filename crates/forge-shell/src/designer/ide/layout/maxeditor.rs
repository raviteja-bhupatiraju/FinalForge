//! Maximize Editor: double-click an editor tab (or View > Maximize Editor, Shift+Ctrl+F12) and the
//! editor takes the whole work area: the docks with their splitters and the bottom pane are hidden
//! (by the mechanism of Zen mode, `set_hidden_layout`) while the menu, the tool bar, the status
//! bar and the editor's tab strip stay, so tabs can still be switched.  With several editor groups
//! the group of the tab fills the editor area and the others are hidden until the restore.
//! Double-clicking a tab again restores the layout as it was; showing a tool window restores it.

use super::*;

/// The setting `Options > Editor > Double-click a tab to maximize the editor` ("false" = off).
pub const SET_DBLCLICK: &str = "editor.tab_dblclick_maximize";

impl Ide {
    /// Whether double-clicking an editor tab maximizes the editor (default on).
    pub fn tab_dblclick_maximizes(&self) -> bool {
        self.settings.features.get(SET_DBLCLICK) != Some("false")
    }

    /// The editor is maximized (not Zen).
    pub fn editor_maximized(&self) -> bool {
        self.layout.zen.as_ref().is_some_and(|z| z.editor_only)
    }

    /// A tab of editor group `pc` was double-clicked.
    pub fn editor_tab_double_clicked(&mut self, app: &mut App, pc: ComponentId) {
        if self.tab_dblclick_maximizes() {
            let on = !self.editor_maximized();
            self.set_editor_maximized(app, Some(pc), on);
        }
    }

    /// View > Maximize Editor: toggles, for the group that has the focus.
    pub fn toggle_editor_maximized(&mut self, app: &mut App) {
        let group = self.active_group(app).map(|g| g.id());
        let on = !self.editor_maximized();
        self.set_editor_maximized(app, group, on);
    }

    /// Maximizes the editor (with group `group` filling the editor area) or restores the layout.
    /// Does nothing while Zen mode is on.
    pub fn set_editor_maximized(&mut self, app: &mut App, group: Option<ComponentId>, on: bool) {
        if on == self.editor_maximized() || (on && self.layout.zen.is_some()) {
            return;
        }
        if on {
            // A maximized tool window gives way.
            self.restore_pane_max(app);
            self.set_hidden_layout(app, true, true);
            let saved = group
                .map(|g| self.fill_with_group(app, g))
                .unwrap_or_default();
            if let Some(z) = self.layout.zen.as_mut() {
                z.groups = saved;
            }
        } else {
            let saved = self
                .layout
                .zen
                .as_mut()
                .map(|z| std::mem::take(&mut z.groups))
                .unwrap_or_default();
            for (id, visible, align) in saved.into_iter().rev() {
                if let Some(c) = app.control_mut(id) {
                    c.ctl_mut().set_visible(visible);
                    c.ctl_mut().set_align(align);
                }
            }
            self.set_hidden_layout(app, false, true);
        }
        let on = self.editor_maximized();
        self.set_command_checked(
            app,
            IdeCommand::Ext(crate::designer::ide::features::ExtCommand(
                crate::designer::ide::features::maxeditor::MAXIMIZE,
            )),
            on,
        );
        for h in self.groups_in_order() {
            if app.exists(h.id()) {
                app[h].ctl.set_accessible_description(if on {
                    "Editor maximized: double-click a tab to restore the window layout"
                } else {
                    ""
                });
            }
        }
        self.set_status(app, if on { "Editor maximized: double-click a tab (or View > Maximize Editor, Shift+Ctrl+F12) to restore the layout." } else { "Editor layout restored." });
    }

    /// Hides everything beside group `pc` in the editor area and lets it fill the room; returns
    /// what to put back as `(control, was visible, was aligned)`.
    pub fn fill_with_group(
        &mut self,
        app: &mut App,
        pc: ComponentId,
    ) -> Vec<(ComponentId, bool, Align)> {
        let mut saved = Vec::new();
        let mut node = pc;
        while let Some(parent) = app.control(node).and_then(|c| c.ctl().parent()) {
            if !self.is_group_panel(parent) {
                break;
            }
            let siblings: Vec<ComponentId> = app
                .control(parent)
                .map(|c| c.ctl().children().to_vec())
                .unwrap_or_default();
            for s in siblings {
                if let Some(c) = app.control_mut(s) {
                    let c = c.ctl_mut();
                    if s == node {
                        saved.push((s, c.visible(), c.align()));
                        c.set_align(Align::Client);
                    } else {
                        saved.push((s, c.visible(), c.align()));
                        c.set_visible(false);
                    }
                }
            }
            node = parent;
        }
        saved
    }
}
