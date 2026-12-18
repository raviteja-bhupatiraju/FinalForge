//! Tools > Style Designer...: makes and edits CCL styles (see
//! `crate::designer::style_designer`).  It starts on the open project's
//! application style (its own style file, or a copy of the bundled style
//! it sets), else on a copy of the IDE's style or Windows11 Light; Use in
//! Project puts the result into the project as its application style.

use super::*;
use crate::designer::style_designer::{self as sd, StyleDoc, ui::Outcome};

pub const STYLE_DESIGNER: &str = "Tools.StyleDesigner";

#[derive(Default)]
pub struct StyleDesignerFeature;

/// The document the designer opens on.
pub fn start_doc(ide: &Ide) -> StyleDoc {
    // The project's own style file.
    if let Some(file) = ide.project_root.as_deref().and_then(sd::project_style_file)
        && let Ok(d) = StyleDoc::open(&file)
    {
        return d;
    }
    // A copy of the bundled style the project sets, or of the IDE's.
    let name = super::theme::project_style_of(ide);
    let from = ccl::styles::bundled::style(&name)
        .or_else(|| ccl::styles::StyleManager::active_style().map(|s| (*s).clone()))
        .or_else(|| ccl::styles::bundled::style("Windows11 Light"));
    StyleDoc::new(sd::new_from(from.as_ref()))
}

impl IdeFeature for StyleDesignerFeature {
    fn id(&self) -> &'static str {
        "style-designer"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(STYLE_DESIGNER, "St&yle Designer...")
                .menu("&Tools")
                .group(30),
        ]
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        if cmd != STYLE_DESIGNER {
            return;
        }
        let doc = start_doc(ide);
        let has_project = ide.current_project(app).is_some();
        match sd::style_designer_dialog(app, doc, has_project) {
            Outcome::UseInProject(st) => match ide.use_style_in_project(app, &st) {
                Ok(file) => {
                    let msg = format!(
                        "The program starts with the {} style ({}; src/main.rs compiles it in).",
                        st.name,
                        file.display()
                    );
                    ide.set_status(app, msg);
                }
                Err(e) => ide.set_status(app, e),
            },
            Outcome::Closed => {}
        }
    }
}
