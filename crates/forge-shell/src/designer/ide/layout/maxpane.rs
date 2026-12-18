//! Maximize a tool window: double-click one of its tabs (or the empty part of the tab strip, or
//! press the button at the end of the strip, or View > Maximize Tool Window, Shift+Alt+Enter) and
//! its dock fills the work area: the editor area and the other docks are hidden (not destroyed:
//! their state stays) while the menu, the tool bar, the status bar and the dock's own tab strip
//! stay, so the other tabs of the dock remain reachable.  The same gesture again restores the
//! layout exactly (visibility, alignment and bounds of every control that was changed).
//!
//! Only one tool window is maximized at a time (maximizing another switches).  Everything that
//! has to show the editor or another dock gives the layout back first: opening a file, a layout
//! mode change or reset, Maximize Editor, Zen mode, showing a tool window of another dock,
//! closing or moving the maximized window, dragging a tab.  The state is never saved: the layout
//! is written just before maximizing, and not while maximized.

use super::*;

/// The maximized tool window and what to put back.
pub(super) struct PaneMax {
    /// The strip (tab group) that fills the area.
    pub(super) strip: ComponentId,
    pub(super) place: PagePlace,
    /// Every control changed, as `(control, was visible, was aligned, bounds)`.
    saved: Vec<(ComponentId, bool, Align, Rect)>,
}

const HINT_MAXIMIZE: &str = "Maximize (double-click the tab)";
const HINT_RESTORE: &str = "Restore (double-click the tab)";

impl Ide {
    /// A tool window is maximized.
    pub fn tool_window_maximized(&self) -> bool {
        self.layout.pmax.is_some()
    }

    /// The pane maximized now (the one in front of its strip).
    pub fn maximized_pane(&self, app: &App) -> Option<String> {
        let m = self.layout.pmax.as_ref()?;
        self.pane_of_strip(app, m.strip)
    }

    /// The tab strips of the tool windows: the bottom pane's groups, the left and the right dock.
    pub fn tool_strips(&self) -> Vec<Handle<PageControl>> {
        let mut v = self.bottom_strips();
        v.extend(self.features.left_dock);
        v.extend(self.features.right_dock);
        v.extend(self.features.left_low);
        v.extend(self.features.right_low);
        v
    }

    /// The id of the pane in front in `strip`.
    pub fn pane_of_strip(&self, app: &App, strip: ComponentId) -> Option<String> {
        let sheet = app.get::<PageControl>(strip)?.active_page()?;
        self.layout
            .panes
            .iter()
            .find(|p| p.sheet == sheet)
            .map(|p| p.id.clone())
    }

    /// A tab (`page`) or the empty part (`None`) of tool window strip `pc` was double-clicked, or
    /// its button pressed: maximizes that window, or restores the layout when it is maximized.
    pub fn strip_double_clicked(
        &mut self,
        app: &mut App,
        pc: ComponentId,
        page: Option<ComponentId>,
    ) {
        if self.layout.pmax.as_ref().is_some_and(|m| m.strip == pc) {
            self.restore_pane_max(app);
            return;
        }
        let sheet = page.or_else(|| app.get::<PageControl>(pc).and_then(|p| p.active_page()));
        if let Some(id) = sheet
            .and_then(|s| self.layout.panes.iter().find(|p| p.sheet == s))
            .map(|p| p.id.clone())
        {
            self.set_pane_maximized(app, &id, true);
        }
    }

    /// The command: restores when a tool window is maximized, else maximizes the window that has
    /// the keyboard (the one in front in its strip).
    pub fn toggle_pane_maximized(&mut self, app: &mut App) {
        if self.restore_pane_max(app) {
            return;
        }
        let focus = app.focused();
        let strip = focus.and_then(|f| {
            self.tool_strips()
                .into_iter()
                .find(|s| app.is_ancestor_of(s.id(), f))
        });
        let id = strip
            .and_then(|s| self.pane_of_strip(app, s.id()))
            .or_else(|| {
                self.current_tool_pane(app)
                    .filter(|id| self.pane_visible(app, id))
            });
        match id {
            Some(id) => self.set_pane_maximized(app, &id, true),
            None => self.set_status(app, "Click a tool window first, then use View > Maximize Tool Window (Shift+Alt+Enter)."),
        }
    }

    /// Maximizes pane `id` (shown first) or, with `on` false, restores the layout when it is the
    /// maximized one.  Does nothing while Zen mode is on.
    pub fn set_pane_maximized(&mut self, app: &mut App, id: &str, on: bool) {
        if !on {
            if self.maximized_pane(app).as_deref() == Some(id) {
                self.restore_pane_max(app);
            }
            return;
        }
        let Some(k) = self.pane_index(id) else { return };
        if self.zen_mode() {
            return self.set_status(app, "Zen mode shows the editor only: View > Zen Mode (Shift+Alt+Z) brings the windows back.");
        }
        // Maximize Editor gives way (and so does another window's maximize).
        self.set_editor_maximized(app, None, false);
        let p = self.layout.panes[k].clone();
        let Some(strip) = self.strip_of_pane(app, &p) else {
            return;
        };
        if self
            .layout
            .pmax
            .as_ref()
            .is_some_and(|m| m.strip != strip.id())
        {
            self.restore_pane_max(app);
        }
        // Shown (the layout is back for a window of another dock), in front of its strip.
        self.show_pane(app, id);
        let Some(strip) = self.strip_of_pane(app, &p) else {
            return;
        };
        if self.layout.pmax.is_none() {
            self.save_layout(app);
            self.end_pane_drag(app, None);
            let (saved, place) = self.fill_with_strip(app, strip.id(), p.place);
            self.layout.pmax = Some(PaneMax {
                strip: strip.id(),
                place,
                saved,
            });
            self.relayout_after_zen(app);
        }
        self.sync_pane_max_ui(app);
        if app.control(strip.id()).is_some() {
            app.set_focus(strip.id());
        }
        let caption = p.caption.replace('&', "");
        self.set_status(
            app,
            format!("{caption} maximized: double-click its tab to restore."),
        );
    }

    /// Gives the layout back; whether a tool window was maximized.
    pub fn restore_pane_max(&mut self, app: &mut App) -> bool {
        let Some(m) = self.layout.pmax.take() else {
            return false;
        };
        let caption = self.pane_of_strip(app, m.strip).and_then(|id| {
            self.layout
                .panes
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.caption.replace('&', ""))
        });
        for (id, visible, align, _) in &m.saved {
            if let Some(c) = app.control_mut(*id) {
                c.ctl_mut().set_visible(*visible);
                c.ctl_mut().set_align(*align);
            }
        }
        // (A hidden splitter that was laid out in between sorts after its neighbors: the bounds too.)
        for (id, _, _, r) in &m.saved {
            if let Some(c) = app.control_mut(*id)
                && c.ctl().bounds() != *r
            {
                c.ctl_mut().set_bounds_rect(*r);
            }
        }
        self.relayout_after_zen(app);
        self.sync_pane_max_ui(app);
        self.set_status(
            app,
            format!(
                "{} restored: the window layout is back.",
                caption.unwrap_or_else(|| "Tool window".to_string())
            ),
        );
        true
    }

    /// Restores when the maximized window is not in the bottom pane (the bottom pane is about to
    /// show something).
    pub fn restore_pane_max_unless_bottom(&mut self, app: &mut App) {
        if self
            .layout
            .pmax
            .as_ref()
            .is_some_and(|m| m.place != PagePlace::Bottom)
        {
            self.restore_pane_max(app);
        }
    }

    /// The buttons at the end of the strips (Maximize, or Restore on the maximized one), their
    /// hints, and what a screen reader says of the strip.
    pub fn sync_pane_max_ui(&mut self, app: &mut App) {
        let max = self.layout.pmax.as_ref().map(|m| m.strip);
        for h in self.tool_strips() {
            if !app.exists(h.id()) {
                continue;
            }
            let on = max == Some(h.id());
            let several = self.bottom_strips().contains(&h) && self.tool_group_count() > 1;
            let base = if several {
                "Tool window group"
            } else {
                "Tool windows"
            };
            let p = &mut app[h];
            p.set_extra_button(Some(on));
            p.set_extra_hint(if on { HINT_RESTORE } else { HINT_MAXIMIZE });
            p.ctl.set_accessible_name(if on {
                format!("{base} (maximized)")
            } else {
                base.to_string()
            });
            p.ctl.set_accessible_description(if on {
                "Maximized: double-click a tab to restore the window layout"
            } else {
                "Double-click a tab to maximize this tool window"
            });
        }
    }

    /// Fills the work area with strip `strip`: up the controls it is in, the siblings are hidden
    /// and each level fills its parent; at the form the other docks and the editor area go.
    /// Returns what to put back.
    pub fn fill_with_strip(
        &mut self,
        app: &mut App,
        strip: ComponentId,
        place: PagePlace,
    ) -> (Vec<(ComponentId, bool, Align, Rect)>, PagePlace) {
        let me = self.me();
        let mut saved: Vec<(ComponentId, bool, Align, Rect)> = Vec::new();
        let note =
            |app: &App, saved: &mut Vec<(ComponentId, bool, Align, Rect)>, id: ComponentId| {
                if !saved.iter().any(|s| s.0 == id)
                    && let Some(c) = app.control(id)
                {
                    let c = c.ctl();
                    saved.push((id, c.visible(), c.align(), c.bounds()));
                }
            };
        let centre = self
            .messages_pane
            .and_then(|p| app.control(p.id()))
            .and_then(|c| c.ctl().parent());
        let mut node = strip;
        while let Some(parent) = app.control(node).and_then(|c| c.ctl().parent()) {
            let siblings: Vec<ComponentId> = if parent == me {
                let mut all = self.dock_controls(app);
                all.extend(centre);
                all
            } else {
                app.control(parent)
                    .map(|c| c.ctl().children().to_vec())
                    .unwrap_or_default()
            };
            for s in siblings {
                note(app, &mut saved, s);
                if s != node
                    && let Some(c) = app.control_mut(s)
                {
                    c.ctl_mut().set_visible(false);
                }
            }
            note(app, &mut saved, node);
            if let Some(c) = app.control_mut(node) {
                c.ctl_mut().set_visible(true);
                c.ctl_mut().set_align(Align::Client);
            }
            if parent == me {
                break;
            }
            node = parent;
        }
        (saved, place)
    }
}
