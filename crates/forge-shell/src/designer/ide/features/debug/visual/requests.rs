use super::*;

impl DebugFeature {
    fn visual_range(variable: &Variable) -> (Option<&'static str>, Option<u64>) {
        if variable.indexed_variables.is_some_and(|n| n > 0) {
            (Some("indexed"), variable.indexed_variables)
        } else if variable.named_variables.is_some_and(|n| n > 0) {
            (Some("named"), variable.named_variables)
        } else {
            (
                None,
                variable
                    .named_variables
                    .zip(variable.indexed_variables)
                    .and_then(|(named, indexed)| named.checked_add(indexed)),
            )
        }
    }

    pub(in super::super) fn visual_evaluated(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        tag: u64,
        result: Result<Variable, String>,
    ) {
        let Some(Tag::VisualEvaluate { request }) = self.tags.remove(&tag) else {
            return;
        };
        if !self.visual_current(request) {
            return;
        }
        self.visual.pending = 0;
        match result {
            Ok(mut var) => {
                if var.name.is_empty() {
                    var.name = self.visual.source_expression.clone().unwrap_or_default();
                }
                self.visual.source = Some(var);
                self.load_visual_page(ide, app);
            }
            Err(message) => {
                self.visual.error = Some(message);
                self.render_visual(ide, app);
            }
        }
    }

    fn visual_current(&self, request: u64) -> bool {
        self.phase == Phase::Paused
            && self.visual.epoch == self.epoch
            && self.visual.request == request
    }

    pub(super) fn load_visual_page(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(var) = self.visual.source.clone() else {
            return;
        };
        self.invalidate_comparison(app);
        self.visual.request = self.visual.request.wrapping_add(1);
        self.visual.epoch = self.epoch;
        self.visual.vars.clear();
        self.visual.fields.clear();
        *self.visual.render.borrow_mut() = render::Drawing::default();
        self.visual.error = None;
        self.visual.pending = 0;
        if var.reference == 0 {
            self.visual.vars.push(var);
        } else {
            let (filter, _) = Self::visual_range(&var);
            let tag = self.tag(Tag::Visual {
                request: self.visual.request,
                row: None,
            });
            self.visual.pending = 1;
            if let Some(s) = self.session.as_mut() {
                s.variables_page(
                    var.reference,
                    filter,
                    self.visual.start,
                    self.visual.count,
                    tag,
                );
            }
        }
        self.render_visual(ide, app);
    }

    pub(in super::super) fn visual_variables(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        tag: u64,
        vars: Vec<Variable>,
    ) {
        let Some(Tag::Visual { request, row }) = self.tags.remove(&tag) else {
            return;
        };
        if !self.visual_current(request) {
            return;
        }
        self.visual.pending = self.visual.pending.saturating_sub(1);
        let limit = if row.is_some() {
            // One extra field is requested so rows beyond MAX_FIELDS are detected.
            MAX_FIELDS + 1
        } else {
            self.visual.count
        };
        if u64::try_from(vars.len()).unwrap_or(u64::MAX) > limit {
            self.visual.request = self.visual.request.wrapping_add(1);
            self.visual.pending = 0;
            self.visual.vars.clear();
            self.visual.fields.clear();
            self.visual.error = Some(format!(
                "Adapter exceeded the requested limit of {limit} values (returned {}). Paging cannot be displayed reliably. Refresh to retry.",
                vars.len()
            ));
            self.render_visual(ide, app);
            return;
        }
        match row {
            Some(row) => {
                self.visual.fields.insert(row, vars);
            }
            None => {
                self.visual.vars = vars;
                if self.visual.count <= PAGE_SIZE {
                    let children: Vec<_> = self
                        .visual
                        .vars
                        .iter()
                        .enumerate()
                        .filter(|(_, v)| v.reference > 0)
                        .map(|(row, v)| {
                            (
                                row,
                                v.reference,
                                if v.named_variables.is_some_and(|n| n > 0) {
                                    Some("named")
                                } else if v.indexed_variables.is_some_and(|n| n > 0) {
                                    Some("indexed")
                                } else {
                                    None
                                },
                            )
                        })
                        .collect();
                    for (row, reference, filter) in children {
                        let tag = self.tag(Tag::Visual {
                            request,
                            row: Some(row),
                        });
                        self.visual.pending += 1;
                        if let Some(s) = self.session.as_mut() {
                            s.variables_page(reference, filter, 0, MAX_FIELDS + 1, tag);
                        }
                    }
                }
            }
        }
        self.render_visual(ide, app);
    }

    pub(in super::super) fn visual_failed(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        tag: u64,
        message: &str,
    ) {
        let Some(Tag::Visual { request, .. }) = self.tags.remove(&tag) else {
            return;
        };
        if !self.visual_current(request) {
            return;
        }
        self.visual.pending = self.visual.pending.saturating_sub(1);
        self.visual.error = Some(format!("{message}. Use Refresh to retry."));
        self.render_visual(ide, app);
    }

    pub(super) fn visual_page(&mut self, ide: &mut Ide, app: &mut App, next: bool) {
        if self.page_comparison(ide, app, next) {
            return;
        }
        if self.phase != Phase::Paused || self.visual.source.is_none() || self.visual.pending != 0 {
            return;
        }
        if next {
            let total = self
                .visual
                .source
                .as_ref()
                .and_then(|v| Self::visual_range(v).1);
            if self.visual.vars.len() < self.visual.count as usize
                || total.is_some_and(|total| {
                    self.visual.start.saturating_add(self.visual.count) >= total
                })
            {
                return;
            }
        }
        self.visual.start = if next {
            self.visual.start.saturating_add(self.visual.count)
        } else {
            self.visual.start.saturating_sub(self.visual.count)
        };
        self.load_visual_page(ide, app);
    }
}
