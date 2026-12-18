//! The folder picker on Win32: the Common Item Dialog (`IFileOpenDialog` with `FOS_PICKFOLDERS`), which has the
//! address bar (type or paste a path), Quick access with the pinned and recent folders, the search box and the
//! remembered last folder, instead of the old `SHBrowseForFolder` tree.  The vtables are called by index, like the
//! WIC code in `canvas.rs`; the dialog is built for each call and released before it returns.

use std::ffi::c_void;

use super::ffi::*;
use super::{AppGuard, hwnd_of};
use crate::app::App;
use crate::folder_picker::{FolderDialogParams, purpose_guid};

type Obj = *mut c_void;

/// How the dialog ended.
pub(super) enum Shown {
    Chosen(Vec<String>),
    Cancelled,
    /// The dialog could not be made or shown: the caller falls back to the old one.
    Unavailable,
}

const CLSID_FILE_OPEN_DIALOG: GUID = GUID(
    0xdc1c_5a9c,
    0xe88a,
    0x4dde,
    [0xa5, 0xa1, 0x60, 0xf8, 0x2a, 0x20, 0xae, 0xf7],
);
const IID_FILE_OPEN_DIALOG: GUID = GUID(
    0xd57c_7288,
    0xd4ad,
    0x4768,
    [0xbe, 0x02, 0x9d, 0x96, 0x95, 0x32, 0xd9, 0x60],
);
const IID_SHELL_ITEM: GUID = GUID(
    0x4382_6d1e,
    0xe718,
    0x42ee,
    [0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe],
);

const FOS_NOCHANGEDIR: u32 = 0x0000_0008;
const FOS_PICKFOLDERS: u32 = 0x0000_0020;
const FOS_FORCEFILESYSTEM: u32 = 0x0000_0040;
const FOS_ALLOWMULTISELECT: u32 = 0x0000_0200;
const FOS_PATHMUSTEXIST: u32 = 0x0000_0800;
const SIGDN_FILESYSPATH: u32 = 0x8005_8000;
const FDAP_BOTTOM: i32 = 0;
/// `HRESULT_FROM_WIN32(ERROR_CANCELLED)`.
const CANCELLED: i32 = 0x8007_04C7_u32 as i32;
/// How many places are added to the navigation pane.
const MAX_PLACES: usize = 12;

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHCreateItemFromParsingName(
        path: *const u16,
        bind: Obj,
        iid: *const GUID,
        out: *mut Obj,
    ) -> i32;
}

/// A COM object, released when dropped.
struct Com(Obj);

impl Com {
    /// Method `index` of the object's vtable.
    unsafe fn method<F: Copy>(&self, index: usize) -> F {
        unsafe {
            let vtbl = *(self.0 as *const *const usize);
            std::mem::transmute_copy(&*vtbl.add(index))
        }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let release: unsafe extern "system" fn(Obj) -> u32 = self.method(2);
                release(self.0);
            }
        }
    }
}

/// The shell item of folder `path`.
fn item_of(path: &str) -> Option<Com> {
    let w = wide(&path.replace('/', "\\"));
    let mut out: Obj = std::ptr::null_mut();
    let hr = unsafe {
        SHCreateItemFromParsingName(w.as_ptr(), std::ptr::null_mut(), &IID_SHELL_ITEM, &mut out)
    };
    (hr >= 0 && !out.is_null()).then_some(Com(out))
}

/// The file system path of a shell item (any length, UNC included).
fn path_of(item: &Com) -> Option<String> {
    unsafe {
        let display: unsafe extern "system" fn(Obj, u32, *mut *mut u16) -> i32 = item.method(5);
        let mut p: *mut u16 = std::ptr::null_mut();
        if display(item.0, SIGDN_FILESYSPATH, &mut p) < 0 || p.is_null() {
            return None;
        }
        let len = (0..).take_while(|&i| *p.add(i) != 0).count();
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
        CoTaskMemFree(p.cast());
        Some(s)
    }
}

/// The chosen folders of the dialog.
unsafe fn results(dialog: &Com, multi: bool) -> Option<Vec<String>> {
    unsafe {
        if !multi {
            let get: unsafe extern "system" fn(Obj, *mut Obj) -> i32 = dialog.method(20);
            let mut item: Obj = std::ptr::null_mut();
            if get(dialog.0, &mut item) < 0 || item.is_null() {
                return None;
            }
            return path_of(&Com(item)).map(|p| vec![p]);
        }
        let get: unsafe extern "system" fn(Obj, *mut Obj) -> i32 = dialog.method(27);
        let mut arr: Obj = std::ptr::null_mut();
        if get(dialog.0, &mut arr) < 0 || arr.is_null() {
            return None;
        }
        let arr = Com(arr);
        let count: unsafe extern "system" fn(Obj, *mut u32) -> i32 = arr.method(7);
        let at: unsafe extern "system" fn(Obj, u32, *mut Obj) -> i32 = arr.method(8);
        let mut n = 0u32;
        if count(arr.0, &mut n) < 0 {
            return None;
        }
        let paths: Vec<String> = (0..n)
            .filter_map(|i| {
                let mut item: Obj = std::ptr::null_mut();
                (at(arr.0, i, &mut item) >= 0 && !item.is_null())
                    .then(|| path_of(&Com(item)))
                    .flatten()
            })
            .collect();
        (!paths.is_empty()).then_some(paths)
    }
}

/// Shows the dialog for `params`.
pub(super) fn select_folder(app: &App, params: &FolderDialogParams) -> Shown {
    let _g = AppGuard::set(app);
    let owner = app
        .screen
        .active_form()
        .and_then(hwnd_of)
        .unwrap_or(std::ptr::null_mut());
    // Declared first: the dialog is released before COM goes.
    let _com = ComInit::new();
    unsafe {
        let mut obj: Obj = std::ptr::null_mut();
        let hr = CoCreateInstance(
            &CLSID_FILE_OPEN_DIALOG,
            std::ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_FILE_OPEN_DIALOG,
            &mut obj,
        );
        if hr < 0 || obj.is_null() {
            return Shown::Unavailable;
        }
        let dialog = Com(obj);
        let get_options: unsafe extern "system" fn(Obj, *mut u32) -> i32 = dialog.method(10);
        let set_options: unsafe extern "system" fn(Obj, u32) -> i32 = dialog.method(9);
        let mut options = 0u32;
        if get_options(dialog.0, &mut options) < 0 {
            return Shown::Unavailable;
        }
        options |= FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR;
        if params.multi {
            options |= FOS_ALLOWMULTISELECT;
        }
        set_options(dialog.0, options);
        if !params.title.is_empty() {
            let set_title: unsafe extern "system" fn(Obj, *const u16) -> i32 = dialog.method(17);
            set_title(dialog.0, wide(&params.title).as_ptr());
        }
        // One client GUID per purpose: Windows remembers the last folder of each.  With one, the start folder is
        // only the default (the remembered one wins); without a purpose it is where the dialog opens.
        let purposed = !params.purpose.is_empty();
        if purposed {
            let set_guid: unsafe extern "system" fn(Obj, *const GUID) -> i32 = dialog.method(24);
            let (a, b, c, d) = purpose_guid(&params.purpose);
            let guid = GUID(a, b, c, d);
            set_guid(dialog.0, &guid);
        }
        if let Some(start) = Some(&params.initial)
            .filter(|p| !p.is_empty())
            .and_then(|p| item_of(p))
        {
            let set_folder: unsafe extern "system" fn(Obj, Obj) -> i32 =
                dialog.method(if purposed { 11 } else { 12 });
            set_folder(dialog.0, start.0);
        }
        let add_place: unsafe extern "system" fn(Obj, Obj, i32) -> i32 = dialog.method(21);
        for place in params
            .places
            .iter()
            .filter(|p| std::path::Path::new(p.as_str()).is_dir())
            .take(MAX_PLACES)
        {
            if let Some(item) = item_of(place) {
                add_place(dialog.0, item.0, FDAP_BOTTOM);
            }
        }
        let show: unsafe extern "system" fn(Obj, HWND) -> i32 = dialog.method(3);
        match show(dialog.0, owner) {
            CANCELLED => Shown::Cancelled,
            hr if hr < 0 => Shown::Unavailable,
            _ => results(&dialog, params.multi).map_or(Shown::Unavailable, Shown::Chosen),
        }
    }
}
