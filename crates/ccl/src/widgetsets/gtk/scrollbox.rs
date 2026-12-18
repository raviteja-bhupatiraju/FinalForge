use crate::app::App;
use crate::component::ComponentId;
use crate::controls::{NativeKind, OverlayMark};
use crate::forms::ScrollBox;
use crate::types::Color;

pub(super) fn overlay_parent(app: &App, id: ComponentId) -> Option<ComponentId> {
    let mut current = id;
    for _ in 0..crate::app::MAX_PARENT_DEPTH {
        let control = app.control(current)?;
        if control.native_kind() == NativeKind::ScrollBox {
            return control.ctl().parent();
        }
        current = control.ctl().parent()?;
    }
    None
}

pub(super) fn marks(app: &App, id: ComponentId) -> Vec<OverlayMark> {
    let Some(scroll) = app.get::<ScrollBox>(id) else {
        return Vec::new();
    };
    if !app.is_showing(id) {
        return Vec::new();
    }
    let mut marks = Vec::new();
    for horizontal in [false, true] {
        if let Some((track, thumb)) = scroll.bar_rects(horizontal) {
            marks.push(OverlayMark::fill(track, app.effective_color(id)));
            marks.push(OverlayMark::fill(thumb, Color::GRAY));
        }
    }
    marks
}
