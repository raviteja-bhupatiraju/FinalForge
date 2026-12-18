//! The empty state every pane uses while it has nothing to show: a small glyph, one
//! sentence and (when there is something to do) one primary button.  It is the CCL
//! `EmptyState` control, compact: the label and the button are reachable by the keyboard
//! (Tab, then Enter or Space) and by screen readers (the sentence is the name, the button an item).

use super::*;
use ccl::emptystate::EmptyState;

/// The glyph's size in pixels in Compact density (Comfortable: 4 more).
pub fn glyph_size(density: ccl::styles::tokens::Density) -> i32 {
    if density == ccl::styles::tokens::Density::Compact {
        20
    } else {
        24
    }
}

/// Makes the empty state of a pane in `parent` (it fills it): `glyph` is a Lucide name, `text` the one
/// sentence, `action` the primary button's caption and the command it runs.  Show and hide it with
/// the control's visibility.
pub fn empty_state(
    app: &mut App,
    me: ComponentId,
    parent: ComponentId,
    glyph: &str,
    text: &str,
    action: Option<(&str, IdeCommand)>,
) -> Handle<EmptyState> {
    ccl::icons::register_all();
    let size = glyph_size(ccl::styles::tokens::current().density);
    let e = app.create_control::<EmptyState>(Some(me), parent);
    {
        let s = &mut app[e];
        s.ctl.set_align(Align::Client);
        s.ctl.set_color(Color::WINDOW);
        s.set_icon_name(glyph.to_string());
        s.set_icon_size(size);
        s.set_title(String::new());
        s.set_text(text.to_string());
        s.set_action_caption(
            action
                .as_ref()
                .map(|(c, _)| c.to_string())
                .unwrap_or_default(),
        );
    }
    if let Some((_, cmd)) = action {
        app[e].on_action.set(move |app, _, _| {
            app.with_taken_as::<Ide, _>(me, |app, ide| ide.execute(app, cmd));
        });
    }
    e
}

/// Changes an empty state's sentence and button (`None` hides the button).
pub fn set_empty_state(
    app: &mut App,
    e: Handle<EmptyState>,
    text: &str,
    action_caption: Option<&str>,
) {
    let s = &mut app[e];
    s.set_text(text.to_string());
    s.set_action_caption(action_caption.unwrap_or_default().to_string());
}
