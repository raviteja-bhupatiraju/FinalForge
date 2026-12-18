use super::{paging::Page, *};

impl DebugFeature {
    pub(super) fn retry_page(&self, app: &mut App, pane: Pane, node: NodeId, page: Page) {
        if self.phase != Phase::Paused
            || self.ui.pages.get(&(pane, node)) != Some(&page)
            || self.ui.loaded_pages.contains(&(pane, node))
            || self.tags.values().any(|tag| matches!(tag, Tag::Page { pane: p, node: n, epoch, .. } if *p == pane && *n == node && *epoch == self.epoch)) {
            return;
        }
        let tree = match pane {
            Pane::Locals => self.ui.locals,
            Pane::Watches => self.ui.watches,
        };
        if let Some(tree) = tree
            && let Some(row) = app[tree].items_mut().get_mut(node).filter(|row| {
                row.children().is_empty() && i64::try_from(row.data).ok() == Some(page.reference)
            })
        {
            row.lazy = true;
            row.expanded = false;
            app[tree].ctl.invalidate();
        }
    }

    pub fn expand(&mut self, pane: Pane, node: NodeId, reference: i64) {
        if self.phase != Phase::Paused || self.session.is_none()
            || self.ui.loaded_pages.contains(&(pane, node))
            || self.tags.values().any(|tag| matches!(tag, Tag::Page { pane: p, node: n, epoch, .. } if *p == pane && *n == node && *epoch == self.epoch)) {
            return;
        }
        let page = self.ui.pages.get(&(pane, node)).copied().unwrap_or(Page {
            reference,
            filter: None,
            start: 0,
            total: None,
            range_node: false,
        });
        let tag = self.tag(Tag::Page {
            pane,
            epoch: self.epoch,
            node,
            page,
        });
        if let Some(s) = self.session.as_mut() {
            s.variables_page(page.reference, page.filter, page.start, page.count(), tag);
        }
    }

    pub(super) fn paging_variables_failed(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        tag: u64,
        message: &str,
    ) {
        match self.tags.remove(&tag) {
            Some(Tag::MemoryProbe { var, queue, asked }) => {
                self.memory_probe_arrived(ide, app, var, queue, asked, &[]);
            }
            Some(Tag::Scope { epoch, node }) if epoch == self.epoch => {
                self.add_page_node(
                    app,
                    Pane::Locals,
                    node,
                    Page {
                        reference: self.ui.locals_scope_ref,
                        filter: None,
                        start: 0,
                        total: None,
                        range_node: true,
                    },
                );
                ide.set_status(
                    app,
                    format!("Loading variables failed: {message}. Expand the range to retry."),
                );
            }
            Some(Tag::Page {
                epoch,
                pane,
                node,
                page,
            }) => {
                self.retry_page(app, pane, node, page);
                if epoch == self.epoch {
                    ide.set_status(
                        app,
                        format!("Loading variables failed: {message}. Expand again to retry."),
                    );
                }
            }
            _ => {}
        }
    }
}
