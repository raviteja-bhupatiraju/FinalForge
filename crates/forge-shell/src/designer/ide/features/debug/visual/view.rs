use super::*;

impl DebugFeature {
    pub(super) fn render_visual(&mut self, _ide: &mut Ide, app: &mut App) {
        let Some(c) = self.visual.controls else {
            return;
        };
        let mode = app[c.mode].item_index();
        app[c.grid].ctl.set_visible(mode == 0 || mode == 4);
        app[c.plot].ctl_mut().set_visible(mode == 1);
        app[c.graph].ctl_mut().set_visible(mode == 2);
        app[c.image_scroll].ctl.set_visible(mode == 3);
        app[c.image_options].ctl.set_visible(mode == 3);
        app[c.column].ctl.set_visible(mode == 1);
        let shown = self.visual.vars.len().min(PAGE_SIZE as usize);
        self.visual.table = data::table(&self.visual.vars[..shown], &self.visual.fields);
        self.update_snapshot_buttons(app);
        if mode == 4 {
            self.render_comparison(app);
            return;
        }
        let table = &self.visual.table;
        app[c.grid].set_col_count(table.columns.len().max(2));
        app[c.grid].set_row_count(table.rows.len() + 1);
        for (col, name) in table.columns.iter().enumerate() {
            app[c.grid].set_cell(col, 0, name.clone());
            app[c.grid].set_col_width(col, if col == 0 { 90 } else { 160 });
        }
        for (row, values) in table.rows.iter().enumerate() {
            for (col, value) in values.iter().enumerate() {
                app[c.grid].set_cell(col, row + 1, value.clone());
            }
        }
        app[c.column].items_mut().clear();
        for column in &table.columns {
            app[c.column].items_mut().add(column);
        }
        let column = table
            .columns
            .iter()
            .position(|v| self.visual.plot_column.as_ref() == Some(v))
            .or_else(|| {
                (1..table.columns.len())
                    .find(|&i| data::series(table, i).iter().any(Option::is_some))
            })
            .unwrap_or(1);
        app[c.column].set_item_index(column as i32);
        self.visual.render.borrow_mut().points = data::series(table, column);
        app[c.plot].ctl_mut().invalidate();
        if mode == 2 {
            self.render_visual_graph(app);
        }
        let image_error = if mode == 3
            && self.visual.pending == 0
            && self.visual.error.is_none()
            && !self.visual.vars.is_empty()
        {
            let pixels = self
                .image_dimensions(app)
                .and_then(|(w, h)| data::pixels(&self.visual.vars, w, h, self.image_format(app)));
            match pixels {
                Ok(pixels) => {
                    let zoom = match app[c.zoom].item_index() {
                        1 => 1,
                        2 => 2,
                        3 => 4,
                        4 => 8,
                        5 => 16,
                        _ => 0,
                    };
                    app[c.image].ctl_mut().set_align(if zoom == 0 {
                        Align::Client
                    } else {
                        Align::None
                    });
                    if zoom != 0 {
                        app[c.image]
                            .ctl_mut()
                            .set_size(pixels.width * zoom, pixels.height * zoom);
                    }
                    app.with_taken_as::<ScrollBox, _>(c.image_scroll, |app, scroll| {
                        scroll.update_range(app);
                    });
                    let mut drawing = self.visual.render.borrow_mut();
                    drawing.image = Some(pixels);
                    drawing.fit = zoom == 0;
                    None
                }
                Err(message) => {
                    self.visual.render.borrow_mut().image = None;
                    Some(message)
                }
            }
        } else {
            self.visual.render.borrow_mut().image = None;
            None
        };
        app[c.image].ctl_mut().invalidate();
        let text = if let Some(error) = &self.visual.error {
            error.clone()
        } else if let Some(error) = image_error {
            error
        } else if self.visual.pending > 0 {
            format!("Loading... {} request(s) remaining.", self.visual.pending)
        } else if self.visual.vars.is_empty()
            && let Some(source) = &self.visual.source
        {
            format!("{} | no rows | 0 loaded", source.name)
        } else if let Some(source) = &self.visual.source {
            format!(
                "{} | rows {}-{} | {} loaded | up to {MAX_FIELDS} fields per row",
                source.name,
                self.visual.start,
                self.visual
                    .start
                    .saturating_add(self.visual.vars.len() as u64)
                    .saturating_sub(1),
                self.visual.vars.len()
            )
        } else {
            "Pause a program and load a variable or expression. Graphs show only the loaded page."
                .into()
        };
        let text = self.snapshot_message(text);
        app[c.info].set_caption(&text);
        app[c.info].ctl.set_hint(text);
        app[c.info].ctl.set_show_hint(true);
    }

    fn render_visual_graph(&mut self, app: &mut App) {
        let Some(c) = self.visual.controls else {
            return;
        };
        app[c.graph].clear();
        self.visual.graph_targets.clear();
        let Some(source) = &self.visual.source else {
            return;
        };
        let mut root = GraphNode::new("root", &source.name);
        root.subtitle = source.value.clone();
        app[c.graph].add_node(root);
        self.visual
            .graph_targets
            .insert("root".into(), source.clone());
        let mut references = HashMap::new();
        if source.reference != 0 {
            references.insert(source.reference, "root".to_string());
        }
        for (index, variable) in self.visual.vars.iter().take(PAGE_SIZE as usize).enumerate() {
            let id = if variable.reference != 0 {
                references.get(&variable.reference).cloned()
            } else {
                None
            };
            let id = match id {
                Some(id) => id,
                None => {
                    let id = format!("row{index}");
                    let mut node = GraphNode::new(&id, &variable.name);
                    node.subtitle = variable.value.clone();
                    if let Some(fields) = self.visual.fields.get(&index) {
                        node.rows = fields
                            .iter()
                            .map(|v| GraphRow::new(&v.name).with_detail(&v.value))
                            .collect();
                    }
                    app[c.graph].add_node(node);
                    self.visual
                        .graph_targets
                        .insert(id.clone(), variable.clone());
                    if variable.reference != 0 {
                        references.insert(variable.reference, id.clone());
                    }
                    id
                }
            };
            app[c.graph].add_edge(
                GraphEdge::new("root", &id, GraphEdgeKind::Association).with_label(&variable.name),
            );
        }
        for (index, fields) in &self.visual.fields {
            let Some(parent) = self.visual.vars.get(*index) else {
                continue;
            };
            let parent_id = references
                .get(&parent.reference)
                .cloned()
                .unwrap_or_else(|| format!("row{index}"));
            for (field_index, field) in fields.iter().enumerate().filter(|(_, f)| f.reference != 0)
            {
                let target = if let Some(id) = references.get(&field.reference) {
                    id.clone()
                } else {
                    if self.visual.graph_targets.len() > PAGE_SIZE as usize {
                        continue;
                    }
                    let id = format!("field{index}_{field_index}");
                    let mut node = GraphNode::new(&id, &field.name);
                    node.subtitle = field.value.clone();
                    app[c.graph].add_node(node);
                    self.visual.graph_targets.insert(id.clone(), field.clone());
                    references.insert(field.reference, id.clone());
                    id
                };
                app[c.graph].add_edge(
                    GraphEdge::new(&parent_id, &target, GraphEdgeKind::Association)
                        .with_label(&field.name),
                );
            }
        }
        app.with_taken_as::<GraphView, _>(c.graph, |app, graph| graph.auto_layout(app, true));
    }
}
