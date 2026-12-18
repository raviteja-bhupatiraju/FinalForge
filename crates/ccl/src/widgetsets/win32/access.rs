//! Screen readers on Win32 (N7, feature `accessibility`).
//!
//! * Native controls (`BUTTON`, `EDIT`, `LISTBOX`, `COMBOBOX`...) keep the
//!   MSAA/UI Automation providers Windows gives them.  CCL only adds what
//!   it knows better: the name from `AccessibleName` or from the `Label`
//!   whose `FocusControl` they are, and the description (the hint), through
//!   Dynamic Annotation (`IAccPropServices::SetHwndPropStr`, declared by
//!   hand like `taskbar.rs`).
//! * Every window of a control CCL paints (`CCLCtrl`: grids, tree and list
//!   views, tab bars, toggle switches, charts, labels, panels...) answers
//!   `WM_GETOBJECT` with an AccessKit adapter whose tree is the control and
//!   its items (`access::tree::build_control_tree`): role, name, value,
//!   states, bounds and actions.  Actions come back on any thread and are
//!   queued to the UI thread (`AppSender`), where
//!   `access::tree::perform_action` runs them.
//! * Updates are cheap: a repaint, focus change or `notify_accessibility`
//!   marks the window dirty; `flush` (once per `poll_events`) rebuilds the
//!   dirty windows' trees, and only for windows a client has asked for
//!   (`Adapter::update_if_active`).  Nothing is built while no screen
//!   reader, Narrator or UIA client is looking.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;

use accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
use accesskit_windows::Adapter;

use super::ffi::*;
use super::{id_of, metrics_for, with_app};
use crate::access::tree::{
    build_control_tree, item_of, perform_action, request_from_accesskit, to_accesskit,
};
use crate::app::{App, AppSender};
use crate::component::ComponentId;
use crate::controls::NativeKind;
use crate::types::Point;

const WM_GETOBJECT: u32 = 0x003D;

struct Entry {
    id: ComponentId,
    adapter: Adapter,
}

thread_local! {
    /// The adapters of painted controls' windows, by `HWND`.
    static ADAPTERS: RefCell<HashMap<usize, Entry>> = RefCell::new(HashMap::new());
    /// Windows whose tree changed since the last `flush`.
    static DIRTY: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    /// Native windows to annotate on the next `flush` (their labels may
    /// not exist yet when they are made).
    static ANNOTATE: RefCell<Vec<(usize, ComponentId)>> = const { RefCell::new(Vec::new()) };
    /// WIN32-20: windows with a name/description set through `IAccPropServices`.
    static ANNOTATED: RefCell<std::collections::HashSet<usize>> = RefCell::new(std::collections::HashSet::new());
}

/// Builds the tree of the control behind a window when UI Automation first
/// asks for it.
struct Activation {
    id: ComponentId,
    hwnd: usize,
}

impl ActivationHandler for Activation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        let tree = with_app(|app| tree_update(app, self.id, self.hwnd as HWND)).flatten();
        if tree.is_none() {
            // Asked outside a call holding the application: the next flush
            // sends the tree.
            mark_hwnd(self.hwnd);
        }
        tree
    }
}

/// Queues the actions of assistive technologies to the UI thread.
struct Actions {
    id: ComponentId,
    sender: AppSender,
}

impl ActionHandler for Actions {
    fn do_action(&mut self, request: ActionRequest) {
        let Some((node, action)) = request_from_accesskit(&request) else {
            return;
        };
        let id = self.id;
        self.sender.queue(move |app: &mut App| {
            perform_action(app, id, item_of(node), &action);
        });
    }
}

/// The tree of control `id`, in device pixels relative to its window
/// `hwnd` (at the DPI of the window's monitor).
fn tree_update(app: &App, id: ComponentId, hwnd: HWND) -> Option<TreeUpdate> {
    let m = metrics_for(hwnd);
    let scale = f64::from(m.dev(1000)) / 1000.0;
    let tree = crate::access::tree::with_metrics(&*m, || build_control_tree(app, id))?;
    let b = tree.nodes.first()?.info.bounds;
    Some(to_accesskit(&tree, Point::new(b.left, b.top), scale))
}

fn mark_hwnd(hwnd: usize) {
    DIRTY.with(|d| {
        let mut d = d.borrow_mut();
        if !d.contains(&hwnd) {
            d.push(hwnd);
        }
    });
}

/// Control `id`'s window `hwnd` was made (`create_handle`).
pub(super) fn created(app: &App, id: ComponentId, hwnd: HWND, kind: NativeKind, is_top_form: bool) {
    if is_top_form || kind == NativeKind::Overlay {
        return;
    }
    if super::is_native_kind(kind) {
        ANNOTATE.with(|a| a.borrow_mut().push((hwnd as usize, id)));
        return;
    }
    let focused = unsafe { GetFocus() } == hwnd;
    let adapter = Adapter::new(
        accesskit_windows::HWND(hwnd),
        focused,
        Actions {
            id,
            sender: app.sender(),
        },
    );
    // A stale entry for a reused handle goes after the borrow (as in `destroyed`).
    let stale = ADAPTERS.with(|a| a.borrow_mut().insert(hwnd as usize, Entry { id, adapter }));
    drop(stale);
}

/// Window `hwnd` is being destroyed (`destroy_handle`).
pub(super) fn destroyed(hwnd: HWND) {
    // The adapter is dropped after the borrow: dropping it may reach UI
    // Automation, which may send this window a nested WM_GETOBJECT.
    let gone = ADAPTERS.with(|a| {
        a.try_borrow_mut()
            .ok()
            .and_then(|mut a| a.remove(&(hwnd as usize)))
    });
    drop(gone);
    DIRTY.with(|d| d.borrow_mut().retain(|h| *h != hwnd as usize));
    ANNOTATE.with(|a| a.borrow_mut().retain(|(h, _)| *h != hwnd as usize));
    clear_annotation(hwnd);
}

/// WIN32-20: oleacc keeps annotations in a table keyed by HWND; clear ours
/// before the window goes away.
fn clear_annotation(hwnd: HWND) {
    if !ANNOTATED.with(|s| s.borrow_mut().remove(&(hwnd as usize))) {
        return;
    }
    let Some(obj) = PROP_SERVICES.with(|p| p.get()).filter(|o| !o.is_null()) else {
        return;
    };
    type Clear = unsafe extern "system" fn(*mut c_void, HWND, u32, u32, *const GUID, i32) -> i32;
    unsafe {
        let vtbl = *(obj as *const *const usize);
        let clear: Clear = std::mem::transmute(*vtbl.add(CLEAR_HWND_PROPS));
        let all = [PROPID_ACC_NAME, PROPID_ACC_DESCRIPTION];
        clear(
            obj,
            hwnd,
            OBJID_CLIENT,
            CHILDID_SELF,
            all.as_ptr(),
            all.len() as i32,
        );
    }
}

/// Control `id` changed in a way screen readers should hear about.
pub(super) fn mark(id: ComponentId) {
    if let Some(h) = super::hwnd_of(id) {
        if ADAPTERS.with(|a| a.borrow().contains_key(&(h as usize))) {
            mark_hwnd(h as usize);
        } else {
            ANNOTATE.with(|a| {
                let mut a = a.borrow_mut();
                if !a.contains(&(h as usize, id)) {
                    a.push((h as usize, id));
                }
            });
        }
    }
}

/// The accessibility part of `wnd_proc` for CCL windows: `WM_GETOBJECT`
/// through the adapter; repaints and focus changes mark the tree dirty.
pub(super) fn wnd_proc(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    let key = hwnd as usize;
    match msg {
        WM_GETOBJECT => {
            let id = ADAPTERS.with(|a| a.try_borrow().ok()?.get(&key).map(|e| e.id))?;
            let mut activation = Activation { id, hwnd: key };
            // The adapter's borrow ends before UIA is called (which may send
            // a nested WM_GETOBJECT).
            let result = ADAPTERS.with(|a| {
                // A nested WM_GETOBJECT (while the adapter is busy) gets
                // the default answer.
                let mut a = a.try_borrow_mut().ok()?;
                let e = a.get_mut(&key)?;
                e.adapter.handle_wm_getobject(
                    accesskit_windows::WPARAM(w),
                    accesskit_windows::LPARAM(l),
                    &mut activation,
                )
            });
            result.map(|r| {
                let r: accesskit_windows::LRESULT = r.into();
                r.0
            })
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            let events = ADAPTERS.with(|a| {
                a.try_borrow_mut()
                    .ok()?
                    .get_mut(&key)
                    .and_then(|e| e.adapter.update_window_focus_state(msg == WM_SETFOCUS))
            });
            if let Some(ev) = events {
                ev.raise();
            }
            mark_hwnd(key);
            None
        }
        WM_PAINT => {
            if ADAPTERS.with(|a| a.try_borrow().is_ok_and(|a| a.contains_key(&key))) {
                mark_hwnd(key);
            }
            None
        }
        _ => None,
    }
}

/// Sends the trees of the windows marked dirty (to clients that asked for
/// them) and annotates new native windows.  Once per `poll_events`.
pub(super) fn flush(app: &App) {
    let annotate = ANNOTATE.with(|a| std::mem::take(&mut *a.borrow_mut()));
    for (hwnd, id) in annotate {
        // Native controls only (as `created` chose): not forms or overlays,
        // which `mark` also reaches.
        if id_of(hwnd as HWND) == Some(id)
            && app
                .control(id)
                .is_some_and(|c| super::is_native_kind(c.native_kind()))
        {
            annotate_native(app, id, hwnd as HWND);
        }
    }
    let dirty = DIRTY.with(|d| std::mem::take(&mut *d.borrow_mut()));
    for hwnd in dirty {
        let Some(id) = ADAPTERS.with(|a| a.borrow().get(&hwnd).map(|e| e.id)) else {
            continue;
        };
        if app.control(id).is_none() {
            continue;
        }
        let events = ADAPTERS.with(|a| {
            let mut a = a.borrow_mut();
            let e = a.get_mut(&hwnd)?;
            e.adapter.update_if_active(|| {
                tree_update(app, id, hwnd as HWND).unwrap_or_else(|| empty_tree(id))
            })
        });
        if let Some(ev) = events {
            ev.raise();
        }
    }
}

fn empty_tree(id: ComponentId) -> TreeUpdate {
    let root = crate::access::tree::node_id(id, None);
    TreeUpdate {
        nodes: vec![(
            accesskit::NodeId(root),
            accesskit::Node::new(accesskit::Role::Pane),
        )],
        tree: Some(accesskit::TreeInfo::new(accesskit::NodeId(root))),
        tree_id: accesskit::TreeId::ROOT,
        focus: accesskit::NodeId(root),
    }
}

// ---- Dynamic Annotation of native controls ------------------------------

const CLSID_ACC_PROP_SERVICES: GUID = GUID(
    0xb5f8_350b,
    0x0548,
    0x48b1,
    [0xa6, 0xee, 0x88, 0xbd, 0x00, 0xb4, 0xa5, 0xe7],
);
const IID_IACC_PROP_SERVICES: GUID = GUID(
    0x6e26_e776,
    0x04f0,
    0x495d,
    [0x80, 0xe4, 0x33, 0x30, 0x35, 0x2e, 0x31, 0x69],
);
const PROPID_ACC_NAME: GUID = GUID(
    0x608d_3df8,
    0x8128,
    0x4aa7,
    [0xa4, 0x28, 0xf5, 0x5e, 0x49, 0x26, 0x72, 0x91],
);
const PROPID_ACC_DESCRIPTION: GUID = GUID(
    0x4d48_dfe4,
    0xbd3f,
    0x491f,
    [0xa6, 0x48, 0x49, 0x2d, 0x6f, 0x20, 0xc5, 0x88],
);
/// `IAccPropServices` vtable slots: IUnknown (0-2), SetPropValue 3,
/// SetPropServer 4, ClearProps 5, SetHwndProp 6, SetHwndPropStr 7,
/// SetHwndPropServer 8, ClearHwndProps 9.
const SET_HWND_PROP_STR: usize = 7;
const CLEAR_HWND_PROPS: usize = 9;
const OBJID_CLIENT: u32 = 0xFFFF_FFFC;
const CHILDID_SELF: u32 = 0;

thread_local! {
    static PROP_SERVICES: std::cell::Cell<Option<*mut c_void>> = const { std::cell::Cell::new(None) };
}

fn prop_services() -> Option<*mut c_void> {
    PROP_SERVICES.with(|p| {
        if let Some(o) = p.get() {
            return (!o.is_null()).then_some(o);
        }
        let mut obj: *mut c_void = std::ptr::null_mut();
        // The object is kept for the thread's life, so COM is too.
        ComInit::thread();
        unsafe {
            if CoCreateInstance(
                &CLSID_ACC_PROP_SERVICES,
                std::ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_IACC_PROP_SERVICES,
                &mut obj,
            ) < 0
            {
                obj = std::ptr::null_mut();
            }
        }
        p.set(Some(obj));
        (!obj.is_null()).then_some(obj)
    })
}

/// Gives native window `hwnd` the name and description CCL knows for
/// control `id` where they differ from what Windows derives (its text).
fn annotate_native(app: &App, id: ComponentId, hwnd: HWND) {
    let Some(info) = crate::access::accessible_info(app, id) else {
        return;
    };
    let text = super::window_text(hwnd);
    let mut props: Vec<(GUID, &str)> = Vec::new();
    if !info.name.is_empty() && info.name != text {
        props.push((PROPID_ACC_NAME, &info.name));
    }
    if !info.description.is_empty() {
        props.push((PROPID_ACC_DESCRIPTION, &info.description));
    }
    // Nothing was ever annotated before the service exists: without
    // values there is nothing to set or clear.
    let created = PROP_SERVICES.with(|p| p.get().is_some_and(|o| !o.is_null()));
    if props.is_empty() && !created {
        return;
    }
    let Some(obj) = prop_services() else { return };
    type SetStr = unsafe extern "system" fn(*mut c_void, HWND, u32, u32, GUID, *const u16) -> i32;
    type Clear = unsafe extern "system" fn(*mut c_void, HWND, u32, u32, *const GUID, i32) -> i32;
    unsafe {
        let vtbl = *(obj as *const *const usize);
        // Values set before (a name or hint since cleared) go first.
        let clear: Clear = std::mem::transmute(*vtbl.add(CLEAR_HWND_PROPS));
        let all = [PROPID_ACC_NAME, PROPID_ACC_DESCRIPTION];
        clear(
            obj,
            hwnd,
            OBJID_CLIENT,
            CHILDID_SELF,
            all.as_ptr(),
            all.len() as i32,
        );
        let set: SetStr = std::mem::transmute(*vtbl.add(SET_HWND_PROP_STR));
        ANNOTATED.with(|s| {
            let mut s = s.borrow_mut();
            if props.is_empty() {
                s.remove(&(hwnd as usize));
            } else {
                s.insert(hwnd as usize);
            }
        });
        for (prop, value) in props {
            let w: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
            set(obj, hwnd, OBJID_CLIENT, CHILDID_SELF, prop, w.as_ptr());
        }
    }
}
