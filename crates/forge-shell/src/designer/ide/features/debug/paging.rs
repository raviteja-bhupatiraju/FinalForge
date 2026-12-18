use super::*;

pub(super) const PAGE_SIZE: u64 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Page {
    pub reference: i64,
    pub filter: Option<&'static str>,
    pub start: u64,
    pub total: Option<u64>,
    pub range_node: bool,
}

impl Page {
    pub(super) fn count(self) -> u64 {
        self.total
            .map_or(PAGE_SIZE, |n| n.saturating_sub(self.start).min(PAGE_SIZE))
            .max(1)
    }

    fn next(self, received: usize) -> Option<Self> {
        let received = u64::try_from(received).ok()?;
        let end = self.start.checked_add(received)?;
        (received > 0
            && match self.total {
                Some(total) => end < total,
                None => received == self.count(),
            })
        .then_some(Self { start: end, ..self })
    }
}

impl DebugFeature {
    pub(super) fn install_variable_pages(
        &mut self,
        app: &mut App,
        pane: Pane,
        node: NodeId,
        v: &Variable,
    ) {
        self.tags.retain(
            |_, tag| !matches!(tag, Tag::Page { pane: p, node: n, .. } if *p == pane && *n == node),
        );
        self.ui.pages.remove(&(pane, node));
        self.ui.loaded_pages.remove(&(pane, node));
        if v.reference <= 0 {
            return;
        }
        let total = v
            .named_variables
            .zip(v.indexed_variables)
            .map(|(n, i)| n.saturating_add(i));
        if v.named_variables
            .unwrap_or(0)
            .saturating_add(v.indexed_variables.unwrap_or(0))
            > PAGE_SIZE
        {
            for (filter, count) in [
                ("named", v.named_variables),
                ("indexed", v.indexed_variables),
            ] {
                if count == Some(0) {
                    continue;
                }
                self.add_page_node(
                    app,
                    pane,
                    Some(node),
                    Page {
                        reference: v.reference,
                        filter: Some(filter),
                        start: 0,
                        total: count,
                        range_node: true,
                    },
                );
            }
            self.ui.loaded_pages.insert((pane, node));
        } else {
            self.ui.pages.insert(
                (pane, node),
                Page {
                    reference: v.reference,
                    filter: None,
                    start: 0,
                    total,
                    range_node: false,
                },
            );
        }
    }

    pub(super) fn add_page_node(
        &mut self,
        app: &mut App,
        pane: Pane,
        parent: Option<NodeId>,
        page: Page,
    ) {
        let tree = match pane {
            Pane::Locals => self.ui.locals,
            Pane::Watches => self.ui.watches,
        };
        let Some(tree) = tree else {
            return;
        };
        let kind = page.filter.unwrap_or("children");
        let end = page.start.saturating_add(page.count()).saturating_sub(1);
        let suffix = if page.total.is_none() {
            " (total unknown)"
        } else {
            ""
        };
        let node = app[tree]
            .items_mut()
            .add(parent, format!("{kind} [{}..{end}]{suffix}", page.start));
        if let Some(row) = app[tree].items_mut().get_mut(node) {
            row.data = u64::try_from(page.reference).unwrap_or(0);
            row.lazy = true;
        }
        self.ui.pages.insert(
            (pane, node),
            Page {
                range_node: true,
                ..page
            },
        );
    }

    pub(super) fn page_arrived(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        pane: Pane,
        node: NodeId,
        page: Page,
        vars: &[Variable],
    ) {
        let tree = match pane {
            Pane::Locals => self.ui.locals,
            Pane::Watches => self.ui.watches,
        };
        let Some(tree) = tree else {
            return;
        };
        if !app[tree]
            .items()
            .get(node)
            .is_some_and(|n| n.children().is_empty())
        {
            return;
        }
        if u64::try_from(vars.len()).unwrap_or(u64::MAX) > page.count() {
            if let Some(row) = app[tree].items_mut().get_mut(node) {
                row.lazy = true;
                row.expanded = false;
            }
            app[tree].ctl.invalidate();
            ide.set_status(
                app,
                "The adapter ignored the variable page limit. Expand again to retry.",
            );
            return;
        }
        let parent = app[tree].items().get(node).and_then(|n| n.parent());
        self.children_arrived(ide, app, pane, node, vars);
        self.ui.loaded_pages.insert((pane, node));
        if let Some(next) = page.next(vars.len()) {
            self.add_page_node(
                app,
                pane,
                if page.range_node { parent } else { Some(node) },
                next,
            );
        }
    }
}
