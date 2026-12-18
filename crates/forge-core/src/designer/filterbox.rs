//! The IDE's one filter/search box.
//!
//! A plain [`ccl::stdctrls::Edit`] is a native EDIT window on Windows, so nothing can be painted
//! inside it and it cannot show a clear cross. [`ccl::searchbox::SearchBox`] is custom drawn and
//! has the cross built in (shown on the right while the box has text; Escape clears too), so every
//! search or filter field is made here: the magnifier is hidden (a filter box has no search
//! button; the filter runs on every change) and the cross is the only decoration.
//!
//! Use [`filter_box`] for the next filter box so it gets the cross for free. Input fields that are
//! not searches (names, values) stay `Edit`.

use ccl::app::App;
use ccl::component::{ComponentId, Handle};
use ccl::searchbox::SearchBox;

/// A filter box with a clear cross: `owner` owns it, `parent` holds it, `hint` is the placeholder.
pub fn filter_box(
    app: &mut App,
    owner: ComponentId,
    parent: ComponentId,
    hint: &str,
) -> Handle<SearchBox> {
    let b = app.create_control::<SearchBox>(Some(owner), parent);
    app[b].set_show_search_button(false);
    app[b].set_text_hint(hint);
    b
}
