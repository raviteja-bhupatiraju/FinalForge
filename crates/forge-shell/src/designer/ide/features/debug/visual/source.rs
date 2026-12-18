use super::*;

impl DebugFeature {
    pub(in super::super) fn show_visual(&mut self, ide: &mut Ide, app: &mut App) {
        ide.show_page(app, PAGE_VISUAL);
        if let Some(c) = self.visual.controls {
            if self.visual.source.is_none() && self.visual.pending == 0 {
                let message = if self.phase == Phase::Paused {
                    "Enter a variable or expression, then click Load."
                } else {
                    "Pause a program, then enter a variable or expression and click Load."
                };
                app[c.info].set_caption(message);
                app[c.info].ctl.set_hint(message);
            }
            app.set_focus(c.expression.id());
        }
    }

    pub(super) fn visual_load_input(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(c) = self.visual.controls else {
            return;
        };
        let expression = app[c.expression].text().trim().to_string();
        self.visualize_expression(ide, app, &expression);
    }

    pub fn visualize_expression(&mut self, ide: &mut Ide, app: &mut App, expression: &str) {
        ide.show_page(app, PAGE_VISUAL);
        if self.phase != Phase::Paused || expression.trim().is_empty() {
            self.clear_visual(
                app,
                "Pause a program and enter a variable or expression first.",
            );
            self.show_visual(ide, app);
            return;
        }
        self.clear_visual(app, "Loading expression...");
        self.visual.source_expression = Some(expression.to_string());
        if let Some(c) = self.visual.controls {
            app[c.expression].set_text(expression);
        }
        self.visual.epoch = self.epoch;
        self.visual.start = 0;
        self.visual.count = PAGE_SIZE;
        self.visual.pending = 1;
        let tag = self.tag(Tag::VisualEvaluate {
            request: self.visual.request,
        });
        let frame = self.frame_id();
        if let Some(s) = self.session.as_mut() {
            s.evaluate(expression, frame, "watch", tag);
        }
    }

    pub(in super::super) fn visualize_selected(&mut self, ide: &mut Ide, app: &mut App) {
        let watches_front = ide
            .bottom_pages
            .zip(ide.page(PAGE_WATCHES))
            .is_some_and(|(pc, sheet)| app[pc].active_page() == Some(sheet.id()));
        let watch = || {
            self.ui
                .watches
                .and_then(|tree| app[tree].selected())
                .and_then(|node| self.ui.watch_vars.get(&node).cloned())
        };
        let variable = if watches_front {
            watch().or_else(|| self.selected_local(app))
        } else {
            self.selected_local(app).or_else(watch)
        };
        match variable {
            Some(variable) if self.phase == Phase::Paused => {
                ide.show_page(app, PAGE_VISUAL);
                self.visualize_variable(ide, app, variable);
            }
            _ => {
                let expression = selection_or_word(ide, app);
                self.visualize_expression(ide, app, &expression);
            }
        }
    }

    fn visualize_variable(&mut self, ide: &mut Ide, app: &mut App, variable: Variable) {
        self.clear_visual(app, "Loading selected variable...");
        self.visual.source_expression = variable
            .evaluate_name
            .clone()
            .filter(|v| !v.trim().is_empty());
        if let Some(c) = self.visual.controls {
            app[c.expression]
                .set_text(self.visual.source_expression.as_deref().unwrap_or_default());
            app[c.expression].set_text_hint(format!(
                "Selected {}. Enter an expression to load another value.",
                variable.name
            ));
        }
        self.visual.source = Some(variable);
        self.load_visual_page(ide, app);
    }

    pub(super) fn visual_refresh(&mut self, ide: &mut Ide, app: &mut App) {
        if self.phase == Phase::Paused
            && self.visual.epoch == self.epoch
            && self.visual.source.is_some()
        {
            if self
                .visual
                .source
                .as_ref()
                .is_some_and(|v| v.reference != 0)
            {
                self.load_visual_page(ide, app);
            } else if let Some(expression) = self.visual.source_expression.clone() {
                self.visualize_expression(ide, app, &expression);
            } else {
                self.visual.error = Some(
                    "This value has no evaluable expression. Select it again to reload.".into(),
                );
                self.render_visual(ide, app);
            }
        } else {
            self.visual_load_input(ide, app);
        }
    }
}

pub(super) fn wire_graph_navigation(app: &mut App, graph: Handle<GraphView>, me: ComponentId) {
    app[graph].on_node_dbl_click.set(move |app, sender, args| {
        let target = usize::try_from(args.index)
            .ok()
            .and_then(|index| {
                sender
                    .downcast_ref::<GraphView>()
                    .and_then(|graph| graph.nodes().get(index))
            })
            .map(|node| node.id.clone());
        let row = usize::try_from(args.row).ok();
        let id = sender.base().id();
        app.defer_until_back(id, move |app| {
            features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                if d.phase != Phase::Paused {
                    return;
                }
                let Some(target) = target else { return };
                let variable = row
                    .and_then(|row| {
                        target
                            .strip_prefix("row")
                            .and_then(|v| v.parse::<usize>().ok())
                            .and_then(|index| d.visual.fields.get(&index))
                            .and_then(|fields| fields.get(row))
                            .cloned()
                    })
                    .or_else(|| d.visual.graph_targets.get(&target).cloned());
                if let Some(variable) = variable.filter(|v| v.reference != 0) {
                    d.visualize_variable(ide, app, variable);
                }
            });
        });
    });
}
