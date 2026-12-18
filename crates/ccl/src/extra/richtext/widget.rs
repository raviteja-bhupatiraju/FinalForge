//! The component face of [`RichView`]: properties, methods, events.

#[cfg(feature = "reflect-methods")]
use std::path::Path;

use crate::component::ClassRegistry;

use super::view::{RichLinkArgs, RichView};

crate::reflect_args! {
    "RichViewLinkArgs" => RichLinkArgs {
        url: Str (url);
        handled: Bool (handled);
    }
}

crate::published! {
    impl RichView {
        @base ctl;
        // The document as RTF (what the .rfm stores).
        Rtf: Str { get(s) s.rtf().replace('\n', ""); set(s, v) s.load_rtf(&v); }
        // The text without formatting (setting it drops the formatting).
        #[nostore] Text: Str { get(s) s.text(); set(s, v) s.set_text(&v); }
        Zoom: Int { get(s) s.zoom(); set(s, v) s.set_zoom(v); }
        WordWrap: Bool { get(s) s.word_wrap(); set(s, v) s.set_word_wrap(v); }
        OnLinkClick: Event (on_link_click);
        OnSelectionChange: Event (on_selection_change);
    }
}

crate::reflect_methods! {
    impl RichView : crate::methods::CONTROL {
        /// Shows RTF (text that is not RTF shows as plain text).
        fn LoadRtf(s, app, rtf: Str) { s.load_rtf(&rtf) }
        /// The document as RTF.
        fn Rtf(s, app) -> Str { s.rtf() }
        fn SetText(s, app, text: Str) { s.set_text(&text) }
        fn Text(s, app) -> Str { s.text() }
        /// Reads an RTF (or plain text) file.
        fn LoadFromFile(s, app, path: Str) -> Bool { s.load_from_file(Path::new(&path)).map(|_| true).map_err(|e| crate::methods::fail(e.to_string()))? }
        /// Writes RTF (plain text for a `.txt` name).
        fn SaveToFile(s, app, path: Str) -> Bool { s.save_to_file(Path::new(&path)).map(|_| true).map_err(|e| crate::methods::fail(e.to_string()))? }
        fn Clear(s, app) { s.set_text("") }
        fn LinkCount(s, app) -> Int { s.links().len() }
        /// The shown text of link `index`.
        fn LinkText(s, app, index: Int) -> Str { s.links().get(index.max(0) as usize).map(|l| l.0.clone()).unwrap_or_default() }
        /// The target of link `index`.
        fn LinkUrl(s, app, index: Int) -> Str { s.links().get(index.max(0) as usize).map(|l| l.1.clone()).unwrap_or_default() }
        fn SelectedText(s, app) -> Str { s.selected_text(app) }
        fn HasSelection(s, app) -> Bool { s.has_selection() }
        fn SelectAll(s, app) { s.select_all(app) }
        fn ClearSelection(s, app) { s.clear_selection() }
        /// Copies the selection (plain text and RTF); `False`: nothing selected.
        fn CopyToClipboard(s, app) -> Bool { s.copy(app) }
        fn ScrollToTop(s, app) { s.scroll_to(app, 0) }
        fn ScrollToEnd(s, app) { s.scroll_to(app, i32::MAX / 2) }
        fn ScrollBy(s, app, dy: Int) { s.scroll_by(app, dy as i32) }
        /// The character offset of the first match of `text` (-1: none).
        fn Find(s, app, text: Str) -> Int { s.find_text(app, &text).map_or(-1, |v| v as i64) }
        fn SelectRange(s, app, start: Int, length: Int) { s.select(start.max(0) as usize, (start + length).max(0) as usize) }
    }
}

/// Registers `RichView` and its event argument type.
pub fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<RichView>();
    crate::event::register_args_type::<RichLinkArgs>("ccl::extra::richtext::RichLinkArgs");
    #[cfg(feature = "accessibility")]
    crate::access::set_class_accessible_info::<RichView>(|_v, _app, info| {
        info.role = crate::access::AccessibleRole::Document;
    });
}
