//! Saving the diagram as an image, copying and pasting tables, result-cell criteria.

use super::*;

impl QbeFeature {
    /// The diagram as an image: PNG or SVG by the name chosen.
    pub fn export_image(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let mut name = String::new();
        let dir = ide.project_root.clone().unwrap_or_default();
        if !ccl::dialogs::prompt_for_file_name(
            app,
            &mut name,
            "PNG image (*.png)|*.png|SVG image (*.svg)|*.svg",
            "png",
            "Save the Diagram as an Image",
            &dir.to_string_lossy(),
            true,
        ) {
            return;
        }
        self.export_image_to(ide, app, i, std::path::Path::new(&name));
    }

    pub fn export_image_to(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        i: usize,
        path: &std::path::Path,
    ) {
        let scene = app[self.builders[i].view].scene().clone();
        if scene.nodes.is_empty() {
            ide.set_status(app, "The diagram is empty: add a table first.");
            return;
        }
        let svg = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
        let bytes = if svg {
            Ok(crate::designer::uml::export::to_svg(&scene, app.metrics()).into_bytes())
        } else {
            crate::designer::uml::export::to_png(&scene)
        };
        match bytes.and_then(|b| std::fs::write(path, b).map_err(|e| e.to_string())) {
            Ok(()) => ide.set_status(app, format!("Saved the diagram as {}.", path.display())),
            Err(e) => app.show_message(&format!("The diagram could not be saved: {e}")),
        }
    }

    /// Copies the selected boxes (what they read and their alias) for Paste Tables.
    pub fn copy_tables(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        let keys = app[self.builders[i].view].selected_keys();
        let q = &self.builders[i].query;
        let picked: Vec<&QTable> = keys
            .iter()
            .filter_map(|k| k.parse::<u32>().ok())
            .filter_map(|id| q.table(id))
            .collect();
        let Some(first) = picked.first() else {
            ide.set_status(app, "Select a table on the canvas first.");
            return;
        };
        let (x0, y0) = (first.x, first.y);
        self.copied = picked
            .iter()
            .map(|t| CopiedBox {
                source: t.source.clone(),
                alias: t.alias.clone(),
                dx: t.x - x0,
                dy: t.y - y0,
            })
            .collect();
        let n = self.copied.len();
        ide.set_status(app, format!("Copied {n} table(s): Paste Tables puts them in this or another query of the same database."));
    }

    pub fn paste_tables(&mut self, ide: &mut Ide, app: &mut App, i: usize) {
        if self.copied.is_empty() {
            ide.set_status(app, "Nothing is copied: Copy the Selected Tables first.");
            return;
        }
        self.push_undo(i);
        let copied = self.copied.clone();
        let (bx, by) = self.builders[i]
            .query
            .tables
            .iter()
            .fold((20, 20), |m, t| (m.0.max(t.x + 260), m.1));
        for c in &copied {
            match &c.source {
                Source::Table(name) => {
                    let _ = self.add_table_to(ide, app, i, name, Point::new(bx + c.dx, by + c.dy));
                }
                Source::Query(sub) => {
                    let alias = if c.alias.is_empty() {
                        format!("t{}", self.builders[i].query.tables.len() + 1)
                    } else {
                        format!("{}_copy", c.alias)
                    };
                    self.builders[i].query.add_derived(
                        (**sub).clone(),
                        &alias,
                        bx + c.dx,
                        by + c.dy,
                    );
                }
            }
        }
        self.refresh(ide, app, i, true);
        ide.set_status(app, format!("Pasted {} table(s).", copied.len()));
    }
}
