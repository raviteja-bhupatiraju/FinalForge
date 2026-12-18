//! Screen readers on GTK (N7, feature `accessibility`).
//!
//! GTK 3 exposes its widgets through ATK and its own AT-SPI bridge (Orca
//! reads them).  CCL keeps that bridge and tells ATK what it knows: the
//! role of the widgets it paints itself (a `GtkDrawingArea` would be an
//! anonymous "drawing area"), and every control's name (`AccessibleName`,
//! the caption, or the `Label` whose `FocusControl` it is) and description
//! (the hint), through `atk_object_set_role/name/description` on
//! `gtk_widget_get_accessible`.
//!
//! AccessKit's AT-SPI adapter (`accesskit_unix`) is not used: it registers
//! an AT-SPI application of its own beside GTK's bridge, so Orca would see
//! the program twice and lose focus tracking between them.  The cost is
//! that each painted control needs a native representation for its items.
//! ListView shares its row model with a GTK list in a pass-through overlay.
//!
//! The libraries are found again by name (GTK loaded them, ATK came with
//! GTK); without ATK nothing happens.

use std::cell::{Cell, RefCell};
use std::ffi::{CStr, CString, c_char, c_int};
use std::sync::OnceLock;

use super::ffi::P;
use super::native;
use crate::access::AccessibleRole as R;
use crate::app::App;
use crate::component::ComponentId;

struct Atk {
    get_accessible: unsafe extern "C" fn(P) -> P,
    get_name: unsafe extern "C" fn(P) -> *const c_char,
    set_name: unsafe extern "C" fn(P, *const c_char),
    set_description: unsafe extern "C" fn(P, *const c_char),
    set_role: unsafe extern "C" fn(P, c_int),
    role_for_name: unsafe extern "C" fn(*const c_char) -> c_int,
    _libs: Vec<libloading::Library>,
}

fn open(names: &[&str]) -> Option<libloading::Library> {
    names
        .iter()
        .find_map(|n| unsafe { libloading::Library::new(*n) }.ok())
}

fn atk() -> Option<&'static Atk> {
    static ATK: OnceLock<Option<Atk>> = OnceLock::new();
    ATK.get_or_init(|| {
        let (gtk_names, atk_names): (&[&str], &[&str]) = if cfg!(windows) {
            (
                &[
                    "gtk-3-vs17.dll",
                    "gtk-3-vs16.dll",
                    "libgtk-3-0.dll",
                    "gtk-3.dll",
                ],
                &["atk-1.0-0.dll", "libatk-1.0-0.dll", "atk-1.0.dll"],
            )
        } else if cfg!(target_os = "macos") {
            (&["libgtk-3.0.dylib"], &["libatk-1.0.0.dylib"])
        } else {
            (&["libgtk-3.so.0"], &["libatk-1.0.so.0"])
        };
        let gtk = open(gtk_names)?;
        let atk = open(atk_names)?;
        unsafe {
            Some(Atk {
                get_accessible: *gtk.get(b"gtk_widget_get_accessible\0").ok()?,
                get_name: *atk.get(b"atk_object_get_name\0").ok()?,
                set_name: *atk.get(b"atk_object_set_name\0").ok()?,
                set_description: *atk.get(b"atk_object_set_description\0").ok()?,
                set_role: *atk.get(b"atk_object_set_role\0").ok()?,
                role_for_name: *atk.get(b"atk_role_for_name\0").ok()?,
                _libs: vec![gtk, atk],
            })
        }
    })
    .as_ref()
}

/// ATK's name of the role (`atk_role_for_name` finds its number).
fn atk_role_name(role: R) -> &'static str {
    match role {
        R::Window => "frame",
        R::Dialog => "dialog",
        R::PushButton
        | R::ButtonDropDown
        | R::ButtonMenu
        | R::SplitButton
        | R::OutlineButton
        | R::ButtonDropDownGrid => "push button",
        R::CheckButton => "check box",
        R::RadioButton => "radio button",
        R::Text | R::HotkeyField | R::IpAddress => "text",
        R::StaticText | R::Character => "label",
        R::Link => "link",
        R::List => "list box",
        R::ListItem => "list item",
        R::ComboBox | R::DropList => "combo box",
        R::Outline => "tree",
        R::OutlineItem => "tree item",
        R::Table => "table",
        R::Row => "table row",
        R::Cell => "table cell",
        R::ColumnHeader => "column header",
        R::RowHeader => "row header",
        R::PageTabList => "page tab list",
        R::PageTab => "page tab",
        R::PropertyPage => "panel",
        R::ProgressBar | R::Indicator => "progress bar",
        R::Slider | R::Dial => "slider",
        R::SpinButton => "spin button",
        R::StatusBar => "statusbar",
        R::ToolBar => "tool bar",
        R::Grouping => "grouping",
        R::Separator | R::Grip | R::Border => "separator",
        R::Graphic | R::Animation | R::Sound => "image",
        R::Chart | R::Diagram | R::Equation => "chart",
        R::ScrollBar => "scroll bar",
        R::Document => "document frame",
        R::MenuBar => "menu bar",
        R::MenuPopup => "menu",
        R::MenuItem => "menu item",
        R::ToolTip | R::HelpBalloon => "tool tip",
        R::Alert => "alert",
        R::Application => "application",
        R::Clock => "timer",
        R::TitleBar => "title bar",
        R::Cursor | R::Caret | R::WhiteSpace | R::None => "filler",
        R::Default | R::Client | R::Pane | R::Column => "panel",
    }
}

thread_local! {
    /// Controls to describe on the next `flush` (their labels may not
    /// exist yet when they are made).
    static LIST_QUERIED: Cell<bool> = const { Cell::new(false) };
    static ACTIVATE_LISTS: Cell<bool> = const { Cell::new(false) };
    static PENDING: RefCell<Vec<ComponentId>> = const { RefCell::new(Vec::new()) };
}

/// Control `id` was made or changed: describe it on the next `flush`.
pub(super) fn mark(id: ComponentId) {
    PENDING.with(|p| {
        let mut p = p.borrow_mut();
        if !p.contains(&id) {
            p.push(id);
        }
    });
}

/// Tells ATK the roles, names and descriptions of the controls marked since
/// the last call.  Once per `poll_events`.
pub(super) fn flush(app: &App) {
    if ACTIVATE_LISTS.with(|a| a.replace(false)) {
        super::STATE.with(|s| {
            for (&id, n) in &s.borrow().natives {
                if !n.accessible_list.is_null() {
                    mark(id);
                }
            }
        });
    }
    let pending = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    if pending.is_empty() {
        return;
    }
    let Some(atk) = atk() else { return };
    for id in pending {
        let Some(n) = native(id) else { continue };
        let Some(info) = crate::access::accessible_info(app, id) else {
            continue;
        };
        let widget = if !n.accessible_list.is_null() {
            if !LIST_QUERIED.with(Cell::get) {
                continue;
            }
            sync_list(app, id, n.accessible_list, atk);
            n.accessible_list
        } else if n.inner.is_null() {
            n.outer
        } else {
            n.inner
        };
        if widget.is_null() {
            continue;
        }
        unsafe {
            let obj = (atk.get_accessible)(widget);
            if obj.is_null() {
                continue;
            }
            if !super::is_native_kind(n.kind) && !n.top {
                let name = CString::new(atk_role_name(info.role)).unwrap_or_default();
                let role = (atk.role_for_name)(name.as_ptr());
                if role > 0 {
                    (atk.set_role)(obj, role);
                }
            }
            if !info.name.is_empty()
                && let Ok(s) = CString::new(info.name.as_str())
            {
                (atk.set_name)(obj, s.as_ptr());
            }
            if !info.description.is_empty()
                && let Ok(s) = CString::new(info.description.as_str())
            {
                (atk.set_description)(obj, s.as_ptr());
            }
        }
    }
}

// Delay the row model until GTK actually creates the native list accessible.
unsafe extern "C" fn list_accessible_created(_instance: P, _class: P) {
    if !LIST_QUERIED.with(|active| active.replace(true)) {
        ACTIVATE_LISTS.with(|a| a.set(true));
    }
}

fn subclass(
    parent: super::ffi::GType,
    name: &CStr,
    class_init: super::ffi::GCallback,
    init: super::ffi::GCallback,
) -> super::ffi::GType {
    use super::ffi::*;
    unsafe {
        let mut q = std::mem::MaybeUninit::<GTypeQuery>::uninit();
        (api().g_type_query)(parent, q.as_mut_ptr());
        let q = q.assume_init();
        (api().g_type_register_static_simple)(
            parent,
            name.as_ptr(),
            q.class_size,
            class_init,
            q.instance_size,
            init,
            0,
        )
    }
}

unsafe extern "C" fn list_class_init(class: P, _data: P) {
    use super::ffi::*;
    unsafe {
        let accessible = subclass(
            (api().gtk_list_box_accessible_get_type)(),
            c"CclListViewAccessible",
            std::ptr::null(),
            list_accessible_created as GCallback,
        );
        (api().gtk_widget_class_set_accessible_type)(class, accessible);
    }
}

/// GTK supplies the ATK selection interface and stable row objects. CCL retains
/// the drawing surface, focus and pointer handling.
pub(super) unsafe fn list_overlay(surface: P) -> (P, P) {
    use super::ffi::*;
    let api = api();
    unsafe {
        let overlay = (api.gtk_overlay_new)();
        (api.gtk_container_add)(overlay, surface);
        (api.gtk_widget_show)(surface);
        static LIST: OnceLock<GType> = OnceLock::new();
        let ty = *LIST.get_or_init(|| {
            subclass(
                (api.gtk_list_box_get_type)(),
                c"CclAccessibleListView",
                list_class_init as GCallback,
                std::ptr::null(),
            )
        });
        let list =
            (api.g_object_new_with_properties)(ty, 0, std::ptr::null_mut(), std::ptr::null_mut());
        (api.gtk_widget_set_can_focus)(list, 0);
        let scroll = (api.gtk_scrolled_window_new)(std::ptr::null_mut(), std::ptr::null_mut());
        (api.gtk_widget_set_can_focus)(scroll, 0);
        (api.gtk_scrolled_window_set_policy)(scroll, GTK_POLICY_EXTERNAL, GTK_POLICY_EXTERNAL);
        (api.gtk_container_add)(scroll, list);
        (api.gtk_overlay_add_overlay)(overlay, scroll);
        (api.gtk_overlay_set_overlay_pass_through)(overlay, scroll, 1);
        (api.gtk_widget_set_opacity)(scroll, 0.0);
        (api.gtk_widget_show_all)(scroll);
        connect(list, "row-selected", select_row as GCallback);
        (overlay, list)
    }
}

unsafe extern "C" fn select_row(list: P, row: P, _: P) {
    crate::fault::callback(Default::default, || {
        if super::syncing() || row.is_null() {
            return;
        }
        let key =
            unsafe { (super::ffi::api().g_object_get_data)(row, c"ccl-row-key".as_ptr()) } as usize;
        if let Some(id) = super::id_of(list)
            && let Some(index) = key.checked_sub(1).and_then(|k| i32::try_from(k).ok())
        {
            super::push(crate::widgetset::InputEvent::Message(
                id,
                crate::messages::Message::NativeSelectionChanged(index),
            ));
        }
    });
}

fn sync_list(app: &App, id: ComponentId, list: P, atk: &Atk) {
    use super::ffi::*;
    let Some(items) = crate::access::tree::list_view_items(app, id) else {
        return;
    };
    let api = api();
    super::quietly(|| unsafe {
        let multi = app
            .get::<crate::comctrls::ListView>(id)
            .is_some_and(|list| list.multi_select());
        (api.gtk_list_box_set_selection_mode)(
            list,
            if multi {
                GTK_SELECTION_MULTIPLE
            } else {
                GTK_SELECTION_SINGLE
            },
        );
        for (index, item) in items.iter().enumerate() {
            let mut row = (api.gtk_list_box_get_row_at_index)(list, index as c_int);
            if row.is_null() {
                row = (api.gtk_list_box_row_new)();
                (api.gtk_widget_set_can_focus)(row, 0);
                (api.gtk_list_box_insert)(list, row, -1);
                (api.gtk_widget_show)(row);
            }
            (api.g_object_set_data)(row, c"ccl-row-key".as_ptr(), (item.key as usize + 1) as P);
            (api.gtk_widget_set_size_request)(row, -1, item.bounds.height().max(1));
            let obj = (atk.get_accessible)(row);
            if !obj.is_null() {
                let name = super::cstr(&item.name);
                let old = (atk.get_name)(obj);
                if old.is_null() || CStr::from_ptr(old) != name.as_c_str() {
                    (atk.set_name)(obj, name.as_ptr());
                }
            }
            if ((api.gtk_list_box_row_is_selected)(row) != 0) != item.states.selected {
                if item.states.selected {
                    (api.gtk_list_box_select_row)(list, row);
                } else {
                    (api.gtk_list_box_unselect_row)(list, row);
                }
            }
        }
        loop {
            let row = (api.gtk_list_box_get_row_at_index)(list, items.len() as c_int);
            if row.is_null() {
                break;
            }
            (api.gtk_widget_destroy)(row);
        }
    });
}
