use super::*;

impl DebugFeature {
    pub(super) fn value_set(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        tag: u64,
        result: Result<Variable, String>,
    ) {
        let Some(Tag::SetValue {
            pane,
            node,
            name,
            type_name,
            old,
        }) = self.tags.remove(&tag)
        else {
            return;
        };
        let tree = match pane {
            Pane::Locals => self.ui.locals,
            Pane::Watches => self.ui.watches,
        };
        let Some(tree) = tree.filter(|t| app[*t].items().is_alive(node)) else {
            return;
        };
        match result {
            Ok(mut value) => {
                let map = match pane {
                    Pane::Locals => &mut self.ui.local_vars,
                    Pane::Watches => &mut self.ui.watch_vars,
                };
                if value.evaluate_name.is_none() {
                    value.evaluate_name = map.get(&node).and_then(|v| v.evaluate_name.clone());
                }
                value.name = name.clone();
                value.type_name = value.type_name.or(type_name);
                let children = app[tree]
                    .items()
                    .get(node)
                    .map(|n| n.children().to_vec())
                    .unwrap_or_default();
                let mut descendants = children.clone();
                while let Some(child) = descendants.pop() {
                    if let Some(row) = app[tree].items().get(child) {
                        descendants.extend_from_slice(row.children());
                    }
                    map.remove(&child);
                    self.ui.pages.remove(&(pane, child));
                    self.ui.loaded_pages.remove(&(pane, child));
                }
                for child in children {
                    app[tree].items_mut().delete(child);
                }
                map.insert(node, value.clone());
                let top = pane == Pane::Locals
                    && app[tree]
                        .items()
                        .get(node)
                        .is_some_and(|n| n.parent().is_none());
                let shown = Variable {
                    name: if top {
                        self.displayed_local(&name)
                    } else {
                        name.clone()
                    },
                    ..value.clone()
                };
                if let Some(row) = app[tree].items_mut().get_mut(node) {
                    row.text = Self::variable_text(&shown);
                    row.data = u64::try_from(value.reference).unwrap_or(0);
                    row.lazy = value.reference > 0;
                    row.expanded = false;
                    row.font_color =
                        panes::not_available(&value.value).then_some(Color::Rgb(0x80, 0x80, 0x80));
                }
                self.install_variable_pages(app, pane, node, &value);
                if let Some(iv) = self.inline_vars.iter_mut().find(|(n, _)| *n == name) {
                    iv.1 = value.value.clone();
                }
                app[tree].ctl.invalidate();
                ide.set_status(app, format!("{name} = {}", value.value));
                self.console_line(ide, app, &format!("{name} = {}  (set)", value.value));
                self.clear_visual(app, "Value changed. Refresh to load a current snapshot.");
                self.epoch = self.epoch.wrapping_add(1);
                self.evaluate_watches(ide, app);
                self.show_inline(ide, app);
            }
            Err(error) => {
                if let Some(row) = app[tree].items_mut().get_mut(node) {
                    row.text = old;
                }
                app[tree].ctl.invalidate();
                ide.set_status(app, format!("{name} was not changed: {error}"));
            }
        }
    }
}
