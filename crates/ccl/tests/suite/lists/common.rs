//! Helpers shared by the list, tree and header tests: an app on a silent scripted text widgetset.

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;

pub fn text_app() -> App {
    App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ))
}

/// The text rendering of form `f` after a sync.
pub fn render(app: &mut App, f: ComponentId) -> String {
    app.sync();
    app.widgetset_as::<TextWidgetset>()
        .unwrap()
        .render_of(f)
        .unwrap()
        .to_string()
}

/// Sends a key press to the control `id` through the app.
pub fn key(app: &mut App, id: ComponentId, k: VirtualKey, shift: ShiftState) {
    app.dispatch(
        id,
        Message::KeyDown(KeyArgs {
            key: Some(k),
            shift,
        }),
    );
}
