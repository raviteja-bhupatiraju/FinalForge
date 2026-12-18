//! Moving the keyboard between the main window's panes: View > Focus
//! (Ctrl+1 the editor, Shift+Ctrl+E Projects, Shift+Alt+F11 Structure,
//! Ctrl+Alt+P the Tool Palette, Shift+Alt+M Messages, Shift+Ctrl+U
//! Output) and F6 / Shift+F6 to the next or previous pane, as in other
//! Windows programs.

use super::*;

/// A pane F6 visits: what holds it, and where the keyboard goes in it.
pub struct PaneStop {
    root: ComponentId,
    target: Option<ComponentId>,
}

impl Ide {
    /// What the editor area's keyboard goes to: the code tab's editor, the
    /// form's text, or the designer.
    pub fn editor_target(&self, app: &App) -> Option<ComponentId> {
        self.group_target(app, self.active_group(app)?)
    }

    /// What the keyboard of editor group `pc` goes to (see [`editor_target`](Self::editor_target)).
    pub fn group_target(&self, app: &App, pc: Handle<PageControl>) -> Option<ComponentId> {
        let active = app.get::<PageControl>(pc).and_then(|p| p.active_page());
        if let Some(d) = self.docs.iter().find(|d| Some(d.page.id()) == active) {
            return Some(d.editor.id());
        }
        let text_tab = self
            .rfm_memo
            .filter(|_| active.is_some() && active == self.rfm_page.map(|p| p.id()));
        if let Some(e) = text_tab {
            return Some(e.id());
        }
        let designer = active.is_some() && active == self.design_page.map(|p| p.id());
        match (designer, self.surface) {
            (true, Some(s)) => Some(s.id()),
            // A diagram, the start page...: the first control on it.
            _ => active.and_then(|p| app.tab_order_list(p).first().copied()),
        }
    }

    /// The panes in F6 order, those showing.
    pub fn pane_stops(&self, app: &App) -> Vec<PaneStop> {
        let mut out = Vec::new();
        // Each editor group is a stop of its own.
        for pc in self.groups_in_order() {
            out.push(PaneStop {
                root: pc.id(),
                target: self.group_target(app, pc),
            });
        }
        // Each group of the bottom pane is a stop of its own.
        for pc in self.bottom_strips() {
            let page = app[pc].active_page();
            out.push(PaneStop {
                root: pc.id(),
                target: page.and_then(|p| app.tab_order_list(p).first().copied()),
            });
        }
        for c in [
            self.explorer.map(|e| e.id()),
            self.palette.map(|p| p.id()),
            self.structure.map(|s| s.id()),
        ]
        .into_iter()
        .flatten()
        {
            out.push(PaneStop {
                root: c,
                target: Some(c),
            });
        }
        if let (Some(pc), Some(grid)) = (self.inspector_pages, self.inspector) {
            let page = app[pc].active_page();
            let target = page
                .and_then(|p| app.tab_order_list(p).first().copied())
                .or(Some(grid.id()));
            out.push(PaneStop {
                root: pc.id(),
                target,
            });
        }
        out.retain(|s| s.target.is_some_and(|t| app.can_focus(t)));
        out
    }

    /// F6 / Shift+F6: the keyboard to the next (previous) pane.
    pub fn cycle_panes(&mut self, app: &mut App, forward: bool) {
        let stops = self.pane_stops(app);
        if stops.is_empty() {
            return;
        }
        let n = stops.len();
        let cur = app
            .focused()
            .and_then(|f| stops.iter().position(|s| app.is_ancestor_of(s.root, f)));
        let next = match cur {
            Some(i) if forward => (i + 1) % n,
            Some(i) => (i + n - 1) % n,
            None => 0,
        };
        if let Some(t) = stops[next].target {
            app.set_focus(t);
        }
    }

    /// View > Focus: the keyboard to one pane, shown first if hidden.
    pub fn focus_pane(&mut self, app: &mut App, cmd: IdeCommand) {
        if matches!(cmd, IdeCommand::FocusEditor | IdeCommand::FocusPalette) {
            self.restore_pane_max(app);
        }
        let target = match cmd {
            // With several editor groups, Ctrl+1 is the first one (Ctrl+2.. the others, in the VS Code profile).
            IdeCommand::FocusEditor if self.group_count() > 1 => return self.focus_group(app, 1),
            IdeCommand::FocusEditor => self.editor_target(app),
            IdeCommand::FocusProjects => {
                self.show_pane(app, "projects");
                self.explorer.map(|e| e.id())
            }
            IdeCommand::FocusStructure => {
                self.show_pane(app, "structure");
                self.structure.map(|s| s.id())
            }
            IdeCommand::FocusPalette => {
                self.show_pane(app, "palette");
                self.palette.map(|p| p.id())
            }
            IdeCommand::FocusMessages | IdeCommand::FocusOutput => {
                let (page, list) = if cmd == IdeCommand::FocusMessages {
                    (self.messages_page, self.messages)
                } else {
                    (self.output_page, self.output)
                };
                self.show_bottom_page(app, page);
                list.map(|l| l.id())
            }
            _ => None,
        };
        // Shown just now: laid out before it can take the keyboard.
        app.sync();
        if let Some(t) = target {
            app.set_focus(t);
        }
    }
}
