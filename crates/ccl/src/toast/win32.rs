//! Windows toasts through WinRT, by hand-declared COM vtables:
//! `ToastNotificationManager.CreateToastNotifier(AppID)`, an `XmlDocument`
//! loaded with the toast XML, `ToastNotification` with `Activated`,
//! `Dismissed` and `Failed` handlers (a COM object of our own, called on a
//! thread-pool thread, which queues the event to the UI thread).

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::widgetsets::win32::ffi::wide;

use super::{ShownToast, ToastDismissReason, ToastEvent, post, toast_xml};
use crate::app::AppSender;
use crate::component::ComponentId;

type HRESULT = i32;
type HSTRING = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct GUID(u32, u16, u16, [u8; 8]);

const IID_IUNKNOWN: GUID = GUID(0x00000000, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
const IID_IAGILE: GUID = GUID(
    0x94EA2B94,
    0xE9CC,
    0x49E0,
    [0xC0, 0xFF, 0xEE, 0x64, 0xCA, 0x8F, 0x5B, 0x90],
);
const IID_MANAGER_STATICS: GUID = GUID(
    0x50AC103F,
    0xD235,
    0x4598,
    [0xBB, 0xEF, 0x98, 0xFE, 0x4D, 0x1A, 0x3A, 0xD4],
);
const IID_NOTIFICATION_FACTORY: GUID = GUID(
    0x04124B20,
    0x82C6,
    0x4229,
    [0xB1, 0x09, 0xFD, 0x9E, 0xD4, 0x66, 0x2B, 0x53],
);
const IID_XML_DOCUMENT: GUID = GUID(
    0xF7F3A506,
    0x1E87,
    0x42D6,
    [0xBC, 0xFB, 0xB8, 0xC8, 0x09, 0xFA, 0x54, 0x94],
);
const IID_XML_DOCUMENT_IO: GUID = GUID(
    0x6CD0E74E,
    0xEE65,
    0x4489,
    [0x9E, 0xBF, 0xCA, 0x43, 0xE8, 0x7B, 0xA6, 0x37],
);
const IID_ACTIVATED_ARGS: GUID = GUID(
    0xE3BF92F3,
    0xC197,
    0x436F,
    [0x82, 0x65, 0x06, 0x25, 0x82, 0x4F, 0x8D, 0xAC],
);
const IID_DISMISSED_ARGS: GUID = GUID(
    0x3F89D935,
    0xD9CB,
    0x4538,
    [0xA0, 0xF0, 0xFF, 0xE7, 0x65, 0x99, 0x38, 0xF8],
);
const IID_FAILED_ARGS: GUID = GUID(
    0x35176862,
    0xCFD4,
    0x44F8,
    [0xAD, 0x64, 0xF4, 0xD8, 0xD2, 0xCA, 0x9E, 0xBD],
);
// TypedEventHandler<ToastNotification, IInspectable / ToastDismissedEventArgs / ToastFailedEventArgs>.
const IID_ACTIVATED_HANDLER: GUID = GUID(
    0xAB54DE2D,
    0x97D9,
    0x5528,
    [0xB6, 0xAD, 0x10, 0x5A, 0xFE, 0x15, 0x65, 0x30],
);
const IID_DISMISSED_HANDLER: GUID = GUID(
    0x61C2402F,
    0x0ED0,
    0x5A18,
    [0xAB, 0x69, 0x59, 0xF4, 0xAA, 0x99, 0xA3, 0x68],
);
const IID_FAILED_HANDLER: GUID = GUID(
    0x95E3E803,
    0xC969,
    0x5E3A,
    [0x97, 0x53, 0xEA, 0x2A, 0xD2, 0x2A, 0x9A, 0x33],
);

const E_NOINTERFACE: HRESULT = 0x80004002u32 as i32;

#[link(name = "combase", kind = "raw-dylib")]
unsafe extern "system" {
    fn RoInitialize(kind: i32) -> HRESULT;
    fn RoGetActivationFactory(class: HSTRING, iid: *const GUID, out: *mut *mut c_void) -> HRESULT;
    fn RoActivateInstance(class: HSTRING, out: *mut *mut c_void) -> HRESULT;
    fn WindowsCreateString(s: *const u16, len: u32, out: *mut HSTRING) -> HRESULT;
    fn WindowsDeleteString(s: HSTRING) -> HRESULT;
    fn WindowsGetStringRawBuffer(s: HSTRING, len: *mut u32) -> *const u16;
}

#[link(name = "advapi32", kind = "raw-dylib")]
unsafe extern "system" {
    fn RegCreateKeyExW(
        key: isize,
        sub: *const u16,
        reserved: u32,
        class: *const u16,
        options: u32,
        sam: u32,
        sec: *const c_void,
        out: *mut isize,
        disp: *mut u32,
    ) -> i32;
    fn RegSetValueExW(
        key: isize,
        name: *const u16,
        reserved: u32,
        kind: u32,
        data: *const u8,
        len: u32,
    ) -> i32;
    fn RegCloseKey(key: isize) -> i32;
}

const HKEY_CURRENT_USER: isize = 0x80000001u32 as i32 as isize;

/// An owned `HSTRING`.
struct HString(HSTRING);

impl HString {
    fn new(s: &str) -> Result<HString, String> {
        let w: Vec<u16> = s.encode_utf16().collect();
        let mut h = std::ptr::null_mut();
        let hr = unsafe { WindowsCreateString(w.as_ptr(), w.len() as u32, &mut h) };
        check(hr, "WindowsCreateString")?;
        Ok(HString(h))
    }
}

impl Drop for HString {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WindowsDeleteString(self.0) };
        }
    }
}

fn hstring_to_string(h: HSTRING) -> String {
    if h.is_null() {
        return String::new();
    }
    let mut len = 0u32;
    let p = unsafe { WindowsGetStringRawBuffer(h, &mut len) };
    if p.is_null() {
        return String::new();
    }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len as usize) })
}

fn check(hr: HRESULT, what: &str) -> Result<(), String> {
    if hr < 0 {
        Err(format!("{what} failed (HRESULT 0x{:08X})", hr as u32))
    } else {
        Ok(())
    }
}

/// An owned COM interface pointer.
struct Com(*mut c_void);

impl Com {
    /// Vtable slot `i` as a function of type `F`.
    unsafe fn slot<F: Copy>(&self, i: usize) -> F {
        unsafe { raw_slot(self.0, i) }
    }
    fn query(&self, iid: &GUID) -> Result<Com, String> {
        let mut out = std::ptr::null_mut();
        let qi: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT =
            unsafe { self.slot(0) };
        check(unsafe { qi(self.0, iid, &mut out) }, "QueryInterface")?;
        Ok(Com(out))
    }
}

unsafe fn raw_slot<F: Copy>(obj: *mut c_void, i: usize) -> F {
    unsafe {
        let vtbl = *(obj as *const *const usize);
        std::mem::transmute_copy::<usize, F>(&*vtbl.add(i))
    }
}

unsafe fn release(obj: *mut c_void) {
    if !obj.is_null() {
        unsafe {
            let f: unsafe extern "system" fn(*mut c_void) -> u32 = raw_slot(obj, 2);
            f(obj);
        }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { release(self.0) };
    }
}

fn factory(class: &str, iid: &GUID) -> Result<Com, String> {
    let name = HString::new(class)?;
    let mut out = std::ptr::null_mut();
    check(
        unsafe { RoGetActivationFactory(name.0, iid, &mut out) },
        class,
    )?;
    Ok(Com(out))
}

/// Registers `id` for unpackaged toasts (`DisplayName`, and `IconUri` when
/// the toast has an image).
fn register_app_id(id: &str, display: &str, icon: &str) {
    let sub = wide(&format!(r"Software\Classes\AppUserModelId\{id}"));
    let mut key = 0isize;
    unsafe {
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            sub.as_ptr(),
            0,
            std::ptr::null(),
            0,
            0x20006,
            std::ptr::null(),
            &mut key,
            std::ptr::null_mut(),
        ) != 0
        {
            return;
        }
        let set = |name: &str, value: &str| {
            let (n, v) = (wide(name), wide(value));
            RegSetValueExW(
                key,
                n.as_ptr(),
                0,
                1,
                v.as_ptr() as *const u8,
                (v.len() * 2) as u32,
            );
        };
        set("DisplayName", display);
        if !icon.is_empty() {
            set("IconUri", icon);
        }
        RegCloseKey(key);
    }
}

/// What the handlers need: where to send the events.
struct Sink {
    sender: Mutex<AppSender>,
    id: ComponentId,
    serial: u64,
}

/// The `TypedEventHandler` COM object (one per event).
#[repr(C)]
struct Handler {
    vtbl: *const HandlerVtbl,
    refs: AtomicU32,
    iid: GUID,
    kind: u8,
    sink: std::sync::Arc<Sink>,
}

#[repr(C)]
struct HandlerVtbl {
    query: unsafe extern "system" fn(*mut Handler, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut Handler) -> u32,
    release: unsafe extern "system" fn(*mut Handler) -> u32,
    invoke: unsafe extern "system" fn(*mut Handler, *mut c_void, *mut c_void) -> HRESULT,
}

static HANDLER_VTBL: HandlerVtbl = HandlerVtbl {
    query: h_query,
    add_ref: h_add_ref,
    release: h_release,
    invoke: h_invoke,
};

unsafe extern "system" fn h_query(
    this: *mut Handler,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    unsafe {
        let iid = *iid;
        if iid == IID_IUNKNOWN || iid == IID_IAGILE || iid == (*this).iid {
            h_add_ref(this);
            *out = this as *mut c_void;
            0
        } else {
            *out = std::ptr::null_mut();
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn h_add_ref(this: *mut Handler) -> u32 {
    unsafe { (*this).refs.fetch_add(1, Ordering::AcqRel) + 1 }
}

unsafe extern "system" fn h_release(this: *mut Handler) -> u32 {
    unsafe {
        let n = (*this).refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if n == 0 {
            drop(Box::from_raw(this));
        }
        n
    }
}

unsafe extern "system" fn h_invoke(
    this: *mut Handler,
    sender: *mut c_void,
    args: *mut c_void,
) -> HRESULT {
    crate::fault::callback(|| 0, || unsafe { invoke(this, sender, args) })
}

unsafe fn invoke(this: *mut Handler, _sender: *mut c_void, args: *mut c_void) -> HRESULT {
    let ev = unsafe {
        let h = &*this;
        // Borrowed, not owned: AddRef so that `Com`'s release balances.
        let args = if args.is_null() {
            None
        } else {
            let f: unsafe extern "system" fn(*mut c_void) -> u32 = raw_slot(args, 1);
            f(args);
            Some(Com(args))
        };
        match h.kind {
            0 => {
                let mut button = -1;
                if let Some(a) = args
                    .as_ref()
                    .and_then(|a| a.query(&IID_ACTIVATED_ARGS).ok())
                {
                    let mut s: HSTRING = std::ptr::null_mut();
                    let get: unsafe extern "system" fn(*mut c_void, *mut HSTRING) -> HRESULT =
                        a.slot(6);
                    if get(a.0, &mut s) >= 0 {
                        button = super::parse_argument(&hstring_to_string(s));
                        WindowsDeleteString(s);
                    }
                }
                ToastEvent::Activated(button)
            }
            1 => {
                let mut reason = 0i32;
                if let Some(a) = args
                    .as_ref()
                    .and_then(|a| a.query(&IID_DISMISSED_ARGS).ok())
                {
                    let get: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT =
                        a.slot(6);
                    get(a.0, &mut reason);
                }
                ToastEvent::Dismissed(match reason {
                    1 => ToastDismissReason::ApplicationHidden,
                    2 => ToastDismissReason::TimedOut,
                    _ => ToastDismissReason::UserCanceled,
                })
            }
            _ => {
                let mut code = 0i32;
                if let Some(a) = args.as_ref().and_then(|a| a.query(&IID_FAILED_ARGS).ok()) {
                    let get: unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT =
                        a.slot(6);
                    get(a.0, &mut code);
                }
                ToastEvent::Failed(format!("the toast failed (HRESULT 0x{:08X})", code as u32))
            }
        }
    };
    let h = unsafe { &*this };
    if let Ok(s) = h.sink.sender.lock() {
        post(&s, h.sink.id, h.sink.serial, ev);
    }
    0
}

fn handler(kind: u8, iid: GUID, sink: &std::sync::Arc<Sink>) -> *mut Handler {
    Box::into_raw(Box::new(Handler {
        vtbl: &HANDLER_VTBL,
        refs: AtomicU32::new(1),
        iid,
        kind,
        sink: sink.clone(),
    }))
}

/// A toast on screen: its notifier and notification.
pub(crate) struct Shown {
    notifier: Com,
    notification: Com,
}

impl Shown {
    /// `IToastNotifier.Hide`.
    pub(crate) fn hide(self) {
        unsafe {
            let hide: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT =
                self.notifier.slot(7);
            hide(self.notifier.0, self.notification.0);
        }
    }
}

/// Shows `t` as a WinRT toast.
pub(crate) fn show(
    t: &ShownToast,
    app_title: &str,
    register: bool,
    sender: AppSender,
    id: ComponentId,
    serial: u64,
) -> Result<Shown, String> {
    thread_local! {
        static RO_INITIALIZED: Cell<bool> = const { Cell::new(false) };
        /// The AppIDs registered by this thread (once each).
        static REGISTERED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }
    if !RO_INITIALIZED.with(|r| r.replace(true)) {
        // Once per thread, kept for its life (the UI thread is usually an
        // STA already; that answer is fine).
        unsafe {
            RoInitialize(0);
        }
    }
    if register && !REGISTERED.with(|r| r.borrow().contains(&t.app_id)) {
        let display = if app_title.is_empty() {
            crate::extra::appstorage::application_name()
        } else {
            app_title.to_string()
        };
        let icon = std::fs::canonicalize(&t.image)
            .map(|p| super::plain_path(&p))
            .unwrap_or_default();
        register_app_id(&t.app_id, &display, &icon);
        REGISTERED.with(|r| r.borrow_mut().push(t.app_id.clone()));
    }
    unsafe {
        // The XML document.
        let class = HString::new("Windows.Data.Xml.Dom.XmlDocument")?;
        let mut doc = std::ptr::null_mut();
        check(RoActivateInstance(class.0, &mut doc), "XmlDocument")?;
        let doc = Com(doc);
        let io = doc.query(&IID_XML_DOCUMENT_IO)?;
        let xml = HString::new(&toast_xml(t))?;
        let load: unsafe extern "system" fn(*mut c_void, HSTRING) -> HRESULT = io.slot(6);
        check(load(io.0, xml.0), "LoadXml")?;
        let xdoc = doc.query(&IID_XML_DOCUMENT)?;
        // The notification.
        let f = factory(
            "Windows.UI.Notifications.ToastNotification",
            &IID_NOTIFICATION_FACTORY,
        )?;
        let mut n = std::ptr::null_mut();
        let create: unsafe extern "system" fn(
            *mut c_void,
            *mut c_void,
            *mut *mut c_void,
        ) -> HRESULT = f.slot(6);
        check(create(f.0, xdoc.0, &mut n), "CreateToastNotification")?;
        let notification = Com(n);
        // Its events (vtable: Content, put/get ExpirationTime, then add/remove
        // Dismissed, Activated, Failed).
        let sink = std::sync::Arc::new(Sink {
            sender: Mutex::new(sender),
            id,
            serial,
        });
        for (slot, kind, iid) in [
            (9, 1u8, IID_DISMISSED_HANDLER),
            (11, 0, IID_ACTIVATED_HANDLER),
            (13, 2, IID_FAILED_HANDLER),
        ] {
            let h = handler(kind, iid, &sink);
            let add: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> HRESULT =
                notification.slot(slot);
            let mut token = 0i64;
            add(notification.0, h as *mut c_void, &mut token);
            h_release(h);
        }
        // The notifier for the AppID, and show.
        let m = factory(
            "Windows.UI.Notifications.ToastNotificationManager",
            &IID_MANAGER_STATICS,
        )?;
        let aumid = HString::new(&t.app_id)?;
        let mut notifier = std::ptr::null_mut();
        let with_id: unsafe extern "system" fn(*mut c_void, HSTRING, *mut *mut c_void) -> HRESULT =
            m.slot(7);
        check(with_id(m.0, aumid.0, &mut notifier), "CreateToastNotifier")?;
        let notifier = Com(notifier);
        let show: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT = notifier.slot(6);
        check(show(notifier.0, notification.0), "IToastNotifier.Show")?;
        Ok(Shown {
            notifier,
            notification,
        })
    }
}
