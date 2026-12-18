//! Package C: what a native `GtkComboBoxText` with an entry needs beyond
//! the items and the selection: the text limit, the placeholder (`TextHint`),
//! read-only and the entry selection (`AutoComplete`).  GTK list boxes have
//! no columns or horizontal extent; those stay CCL-side.

use std::sync::OnceLock;

use super::*;
use crate::stdctrls::ComboBox;

struct ListApi {
    gtk_editable_select_region: unsafe extern "C" fn(P, c_int, c_int),
    _libs: Vec<libloading::Library>,
}

static LIST_API: OnceLock<Option<ListApi>> = OnceLock::new();

fn lapi() -> Option<&'static ListApi> {
    LIST_API
        .get_or_init(|| {
            let libs = super::runtime::load_libraries().ok()?;
            let f = libs.iter().find_map(|l| {
                unsafe {
                    l.get::<unsafe extern "C" fn(P, c_int, c_int)>(b"gtk_editable_select_region\0")
                }
                .ok()
                .map(|s| *s)
            })?;
            Some(ListApi {
                gtk_editable_select_region: f,
                _libs: libs,
            })
        })
        .as_ref()
}

/// Applies a combo box's entry extras after the items and selection sync.
pub(super) fn sync(app: &App, id: ComponentId, n: &Native, dirty: Dirty) {
    if n.kind != NativeKind::ComboBox {
        return;
    }
    let Some(cb) = app.get::<ComboBox>(id) else {
        return;
    };
    let api = api();
    unsafe {
        let entry = super::combo_entry(n.inner);
        if entry.is_null() {
            return;
        }
        if dirty.contains(Dirty::CONTENT) {
            (api.gtk_entry_set_max_length)(entry, cb.max_length.max(0));
            let hint = cstr(cb.text_hint());
            (api.gtk_entry_set_placeholder_text)(entry, hint.as_ptr());
            (api.gtk_editable_set_editable)(entry, (!cb.read_only) as gboolean);
        }
        if cb.sel_pending.replace(false)
            && let Some(l) = lapi()
        {
            let a = cb.sel_start() as c_int;
            (l.gtk_editable_select_region)(entry, a, a + cb.sel_length() as c_int);
        }
    }
}
