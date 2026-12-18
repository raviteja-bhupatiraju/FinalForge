//! The borrow visualization's events: marker clicks, story jumps, edits.

use super::*;
use crate::designer::ide::borrowviz::{BORROW_MARKERS_LAYER, BORROW_STORY_LAYER};

/// Routes the explainer's clicks and the edits that hide its story.
#[derive(Default)]
pub struct BorrowVizFeature;

impl IdeFeature for BorrowVizFeature {
    fn id(&self) -> &'static str {
        "borrowviz"
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::GutterClicked {
                path,
                line,
                button: MouseButton::Left,
                area: GutterArea::Glyph,
                marks,
            } if marks.iter().any(|(l, _)| l == BORROW_MARKERS_LAYER) => {
                ide.toggle_borrow_story(app, path, *line)
            }
            IdeEvent::VirtualLineClicked {
                path, layer, tag, ..
            } if *layer == BORROW_STORY_LAYER => ide.borrow_story_clicked(app, path, *tag),
            IdeEvent::FileEdited(path) => {
                ide.borrow_file_edited(app, path);
                ide.ownership_file_edited(app, path);
            }
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        ide.ownership_idle(app);
    }
}
