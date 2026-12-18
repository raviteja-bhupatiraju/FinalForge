//! W2-S and N4 on Win32: dark title bars and dark common controls for a
//! dark style, dark menus, and the desktop's theme settings (accent color,
//! high contrast, text scale, the system colors).
//!
//! Linked only when a program uses `ccl::styles` (or the N4 functions in
//! `ccl::utils`): the window procedure and `create_handle` reach the code
//! here through [`HOOKS`], set on first use.
//!
//! # What is documented and what is not
//!
//! * Title bars: `DwmSetWindowAttribute(DWMWA_USE_IMMERSIVE_DARK_MODE)`
//!   (20; documented, Windows 11 and Windows 10 20H1 and later; 19 on
//!   earlier Windows 10 builds).
//! * Common controls: `SetWindowTheme` with the `DarkMode_Explorer` and
//!   `DarkMode_CFD` theme classes Explorer and the file dialogs use (scroll
//!   bars, list boxes, buttons, edits, combo boxes).  The classes are not
//!   documented but have been stable since Windows 10 1809; an unknown class
//!   just leaves the light theme.
//! * Menus: `uxtheme.dll` ordinals 135 (`SetPreferredAppMode`), 133
//!   (`AllowDarkModeForWindow`) and 136 (`FlushMenuThemes`), which every
//!   dark-mode Win32 program (Notepad++, the Windows Terminal's host, ...)
//!   uses.  They are called only on Windows 10 1903 (build 18362) or later,
//!   where their signatures are known; elsewhere menus stay light.  The menu
//!   bar itself is drawn here on the undocumented-but-stable
//!   `WM_UAHDRAWMENU`/`WM_UAHDRAWMENUITEM` messages; without them it stays
//!   light.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;

/// The theme hooks the window procedure and `create_handle` call (set by
/// [`install`]).
pub(super) struct Hooks {
    /// A form's or control window's message first.
    pub wnd_proc: unsafe fn(HWND, bool, UINT, WPARAM, LPARAM) -> Option<LRESULT>,
    /// A window was made.
    pub created: fn(&App, ComponentId, HWND, NativeKind, bool),
    /// A native control's message first (its subclass procedure).
    pub subclass: unsafe fn(HWND, UINT, WPARAM, LPARAM) -> Option<LRESULT>,
}

pub(super) static HOOKS: OnceLock<Hooks> = OnceLock::new();

static DARK: AtomicBool = AtomicBool::new(false);

const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const DWMWA_USE_IMMERSIVE_DARK_MODE_OLD: u32 = 19;
const WM_UAHDRAWMENU: UINT = 0x0091;
const WM_UAHDRAWMENUITEM: UINT = 0x0092;
const WM_NCPAINT: UINT = 0x0085;
const WM_NCACTIVATE: UINT = 0x0086;
const WM_THEMECHANGED: UINT = 0x031A;
const OBJID_MENU: i32 = -3;
const ODS_SELECTED: u32 = 0x0001;
const ODS_GRAYED: u32 = 0x0002;
const ODS_DISABLED: u32 = 0x0004;
const ODS_HOTLIGHT: u32 = 0x0040;
const ODS_INACTIVE: u32 = 0x0080;
const ODS_NOACCEL: u32 = 0x0100;
const DT_CENTER: u32 = 0x0001;
const DT_VCENTER: u32 = 0x0004;
const DT_SINGLELINE: u32 = 0x0020;
const DT_HIDEPREFIX: u32 = 0x0010_0000;
const MIIM_STRING: u32 = 0x0040;
const RDW_INVALIDATE: u32 = 0x0001;
const RDW_ERASE: u32 = 0x0004;
const RDW_ALLCHILDREN: u32 = 0x0080;
const RDW_FRAME: u32 = 0x0400;
const SWP_FRAMECHANGED_: u32 = 0x0020;

#[repr(C)]
struct MenuBarInfo {
    cb_size: DWORD,
    rc_bar: RECT,
    h_menu: HMENU,
    hwnd_menu: HWND,
    flags: DWORD,
}

#[repr(C)]
struct MenuItemInfoW {
    cb_size: UINT,
    f_mask: UINT,
    f_type: UINT,
    f_state: UINT,
    w_id: UINT,
    h_sub_menu: HMENU,
    hbmp_checked: *mut std::ffi::c_void,
    hbmp_unchecked: *mut std::ffi::c_void,
    dw_item_data: usize,
    dw_type_data: *mut u16,
    cch: UINT,
    hbmp_item: *mut std::ffi::c_void,
}

#[repr(C)]
struct DrawItem {
    ctl_type: UINT,
    ctl_id: UINT,
    item_id: UINT,
    item_action: UINT,
    item_state: UINT,
    hwnd_item: HWND,
    hdc: HDC,
    rc_item: RECT,
    item_data: usize,
}

/// `UAHMENU`.
#[repr(C)]
struct UahMenu {
    hmenu: HMENU,
    hdc: HDC,
    flags: DWORD,
}

/// `UAHDRAWMENUITEM`: the item's position follows the two structures.
#[repr(C)]
struct UahDrawMenuItem {
    dis: DrawItem,
    um: UahMenu,
    position: i32,
}

#[repr(C)]
struct HighContrastW {
    cb_size: UINT,
    flags: DWORD,
    scheme: *mut u16,
}

#[repr(C)]
struct OsVersionInfoW {
    size: DWORD,
    major: DWORD,
    minor: DWORD,
    build: DWORD,
    platform: DWORD,
    csd: [u16; 128],
}

#[repr(C)]
struct ComboBoxInfo {
    cb_size: DWORD,
    rc_item: RECT,
    rc_button: RECT,
    state_button: DWORD,
    hwnd_combo: HWND,
    hwnd_item: HWND,
    hwnd_list: HWND,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetMenuBarInfo(hwnd: HWND, object: i32, item: i32, info: *mut MenuBarInfo) -> BOOL;
    fn GetMenuItemInfoW(
        menu: HMENU,
        item: UINT,
        by_position: BOOL,
        info: *mut MenuItemInfoW,
    ) -> BOOL;
    fn DrawTextW(hdc: HDC, text: *const u16, len: i32, rect: *mut RECT, format: UINT) -> i32;
    fn GetWindowDC(hwnd: HWND) -> HDC;
    fn RedrawWindow(
        hwnd: HWND,
        update: *const RECT,
        rgn: *mut std::ffi::c_void,
        flags: UINT,
    ) -> BOOL;
    fn GetComboBoxInfo(combo: HWND, info: *mut ComboBoxInfo) -> BOOL;
    fn SystemParametersInfoW(
        action: UINT,
        param: UINT,
        pv: *mut std::ffi::c_void,
        win_ini: UINT,
    ) -> BOOL;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(
        hwnd: HWND,
        attr: DWORD,
        value: *const std::ffi::c_void,
        size: DWORD,
    ) -> i32;
    fn DwmGetColorizationColor(color: *mut DWORD, opaque: *mut BOOL) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(
        name: *const u16,
        file: *mut std::ffi::c_void,
        flags: DWORD,
    ) -> *mut std::ffi::c_void;
    fn GetProcAddress(module: *mut std::ffi::c_void, name: *const u8) -> *mut std::ffi::c_void;
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn RtlGetVersion(info: *mut OsVersionInfoW) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        key: isize,
        sub_key: *const u16,
        value: *const u16,
        flags: DWORD,
        kind: *mut DWORD,
        data: *mut std::ffi::c_void,
        size: *mut DWORD,
    ) -> i32;
}

type SetWindowThemeFn = unsafe extern "system" fn(HWND, *const u16, *const u16) -> i32;
type SetPreferredAppModeFn = unsafe extern "system" fn(i32) -> i32;
type AllowDarkModeForWindowFn = unsafe extern "system" fn(HWND, BOOL) -> BOOL;
type FlushMenuThemesFn = unsafe extern "system" fn();

struct UxTheme {
    set_window_theme: Option<SetWindowThemeFn>,
    /// The ordinals: only on build 18362 and later.
    set_preferred_app_mode: Option<SetPreferredAppModeFn>,
    allow_dark_mode_for_window: Option<AllowDarkModeForWindowFn>,
    flush_menu_themes: Option<FlushMenuThemesFn>,
}

pub(super) fn build_number() -> u32 {
    let mut v = OsVersionInfoW {
        size: std::mem::size_of::<OsVersionInfoW>() as DWORD,
        major: 0,
        minor: 0,
        build: 0,
        platform: 0,
        csd: [0; 128],
    };
    // SAFETY: `v` is a valid OSVERSIONINFOW with its size set.
    if unsafe { RtlGetVersion(&mut v) } == 0 {
        v.build
    } else {
        0
    }
}

fn uxtheme() -> &'static UxTheme {
    static UX: OnceLock<UxTheme> = OnceLock::new();
    UX.get_or_init(|| unsafe {
        // LOAD_LIBRARY_SEARCH_SYSTEM32: the system's uxtheme only.
        let h = LoadLibraryExW(wide("uxtheme.dll").as_ptr(), std::ptr::null_mut(), 0x800);
        if h.is_null() {
            return UxTheme {
                set_window_theme: None,
                set_preferred_app_mode: None,
                allow_dark_mode_for_window: None,
                flush_menu_themes: None,
            };
        }
        let named = |n: &[u8]| GetProcAddress(h, n.as_ptr());
        let ordinal = |o: usize| GetProcAddress(h, o as *const u8);
        let swt = named(b"SetWindowTheme\0");
        let known = build_number() >= 18362;
        let (spam, adm, fmt) = if known {
            (ordinal(135), ordinal(133), ordinal(136))
        } else {
            (
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        UxTheme {
            set_window_theme: (!swt.is_null())
                .then(|| std::mem::transmute::<*mut std::ffi::c_void, SetWindowThemeFn>(swt)),
            set_preferred_app_mode: (!spam.is_null())
                .then(|| std::mem::transmute::<*mut std::ffi::c_void, SetPreferredAppModeFn>(spam)),
            allow_dark_mode_for_window: (!adm.is_null()).then(|| {
                std::mem::transmute::<*mut std::ffi::c_void, AllowDarkModeForWindowFn>(adm)
            }),
            flush_menu_themes: (!fmt.is_null())
                .then(|| std::mem::transmute::<*mut std::ffi::c_void, FlushMenuThemesFn>(fmt)),
        }
    })
}

/// Sets the hooks (idempotent).  The first call also turns on the themed
/// (version 6) common controls for the windows made from then on, which
/// the dark classes need (a program with a manifest asking for them has
/// them already).
pub(crate) fn install() {
    if HOOKS
        .set(Hooks {
            wnd_proc: theme_wnd_proc,
            created,
            subclass: theme_subclass,
        })
        .is_ok()
    {
        enable_visual_styles();
        #[cfg(target_pointer_width = "64")]
        dark_scroll_bars::install();
    }
}

#[repr(C)]
struct ActCtxW {
    cb_size: DWORD,
    flags: DWORD,
    source: *const u16,
    processor_architecture: u16,
    lang_id: u16,
    assembly_directory: *const u16,
    resource_name: *const u16,
    application_name: *const u16,
    module: *mut std::ffi::c_void,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateActCtxW(ctx: *const ActCtxW) -> *mut std::ffi::c_void;
    fn ActivateActCtx(ctx: *mut std::ffi::c_void, cookie: *mut usize) -> BOOL;
    fn GetSystemDirectoryW(buf: *mut u16, len: UINT) -> UINT;
}

/// Activates an activation context naming Common Controls 6 (the manifest
/// `shell32.dll` carries as resource 124, as programs without a manifest
/// of their own do): the process default when it has none, else this
/// thread's (the UI thread's) for good.
fn enable_visual_styles() {
    const ACTCTX_FLAG_RESOURCE_NAME_VALID: DWORD = 0x8;
    const ACTCTX_FLAG_SET_PROCESS_DEFAULT: DWORD = 0x10;
    let mut dir = [0u16; 260];
    // SAFETY: the buffer's length is passed.
    let n = unsafe { GetSystemDirectoryW(dir.as_mut_ptr(), dir.len() as UINT) } as usize;
    if n == 0 || n >= dir.len() {
        return;
    }
    let src = wide(&(String::from_utf16_lossy(&dir[..n]) + r"\shell32.dll"));
    let mut ctx = ActCtxW {
        cb_size: std::mem::size_of::<ActCtxW>() as DWORD,
        flags: ACTCTX_FLAG_RESOURCE_NAME_VALID | ACTCTX_FLAG_SET_PROCESS_DEFAULT,
        source: src.as_ptr(),
        processor_architecture: 0,
        lang_id: 0,
        assembly_directory: std::ptr::null(),
        resource_name: 124 as *const u16,
        application_name: std::ptr::null(),
        module: std::ptr::null_mut(),
    };
    unsafe {
        let h = CreateActCtxW(&ctx);
        if h as isize != -1 {
            return;
        }
        // The process has a default context already (its manifest):
        // activate one for the UI thread.
        ctx.flags = ACTCTX_FLAG_RESOURCE_NAME_VALID;
        let h = CreateActCtxW(&ctx);
        if h as isize != -1 {
            let mut cookie = 0usize;
            ActivateActCtx(h, &mut cookie);
        }
    }
}

/// Whether the dark native look is on.
pub(crate) fn dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

/// Applies the light or dark native look to every window: title bars,
/// common controls, menus; then repaints them all.
pub(crate) fn apply(app: &App, dark: bool) {
    install();
    DARK.store(dark, Ordering::Relaxed);
    let ux = uxtheme();
    unsafe {
        if let Some(f) = ux.set_preferred_app_mode {
            // ForceDark / Default (Default: menus follow the per-window
            // permission, which is off).
            f(if dark { 2 } else { 0 });
        }
        if let Some(f) = ux.flush_menu_themes {
            f();
        }
    }
    let windows: Vec<(usize, ComponentId, bool)> = STATE.with(|s| {
        let s = s.borrow();
        s.hwnd_to_id
            .iter()
            .map(|(h, id)| (*h, *id, s.forms.get(id).copied().unwrap_or(false)))
            .collect()
    });
    for (h, id, top) in &windows {
        if own_title_bar(app, *id, *top) {
            continue;
        }
        let kind = app
            .control(*id)
            .map_or(NativeKind::Custom, |c| c.native_kind());
        apply_window(*h as HWND, kind, *top, window_dark(app, *id, *top, dark));
    }
    for (h, _, top) in &windows {
        if *top {
            unsafe {
                RedrawWindow(
                    *h as HWND,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME,
                );
                DrawMenuBar(*h as HWND);
            }
        }
    }
}

/// Whether top-level form `id` sets its title bar's light or dark look
/// itself (`TitleBarTheme`; see `chrome`).
fn own_title_bar(app: &App, id: ComponentId, top: bool) -> bool {
    top && app
        .form(id)
        .is_some_and(|f| f.form().title_bar_theme() != crate::forms::TitleBarTheme::Default)
}

fn created(app: &App, id: ComponentId, hwnd: HWND, kind: NativeKind, top: bool) {
    if own_title_bar(app, id, top) {
        return;
    }
    if dark() || crate::styles::per_control_active() {
        let d = window_dark(app, id, top, dark());
        if d {
            apply_window(hwnd, kind, top, true);
        }
    }
}

/// Whether window `id` gets the dark look: the application's style, or
/// for a control under a `StyleName` of its own, that style's (a designer
/// showing a light form inside a dark IDE).
fn window_dark(app: &App, id: ComponentId, top: bool, global: bool) -> bool {
    if top || !crate::styles::per_control_active() {
        return global;
    }
    crate::styles::StyleManager::palette_for(app, id).is_some_and(|p| {
        p.get(SystemColor::Window)
            .is_some_and(|c| crate::styles::luminance(c) < 128)
    })
}

/// Whether the control behind native window `h` has the dark look.
fn control_dark(h: HWND) -> bool {
    match id_of(h) {
        Some(id) => with_app(|app| window_dark(app, id, false, dark())).unwrap_or_else(dark),
        None => dark(),
    }
}

fn apply_window(hwnd: HWND, kind: NativeKind, top: bool, dark: bool) {
    let ux = uxtheme();
    unsafe {
        if let Some(f) = ux.allow_dark_mode_for_window {
            f(hwnd, dark as BOOL);
        }
        if top {
            let v: BOOL = dark as BOOL;
            let p = &v as *const BOOL as *const std::ffi::c_void;
            if DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, p, 4) != 0 {
                DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE_OLD, p, 4);
            }
            // The frame repaints with the new color.
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED_,
            );
            return;
        }
        let Some(swt) = ux.set_window_theme else {
            return;
        };
        // Edits and combo boxes: the file dialog's dark class (dark field
        // and border); everything else Explorer's (scroll bars, buttons,
        // list boxes).
        let class = match kind {
            NativeKind::Edit | NativeKind::ComboBox => "DarkMode_CFD",
            _ => "DarkMode_Explorer",
        };
        let name = wide(class);
        swt(
            hwnd,
            if dark {
                name.as_ptr()
            } else {
                std::ptr::null()
            },
            std::ptr::null(),
        );
        if kind == NativeKind::ComboBox {
            let mut info: ComboBoxInfo = std::mem::zeroed();
            info.cb_size = std::mem::size_of::<ComboBoxInfo>() as DWORD;
            if GetComboBoxInfo(hwnd, &mut info) != 0 && !info.hwnd_list.is_null() {
                let ex = wide("DarkMode_Explorer");
                if let Some(f) = ux.allow_dark_mode_for_window {
                    f(info.hwnd_list, dark as BOOL);
                }
                swt(
                    info.hwnd_list,
                    if dark { ex.as_ptr() } else { std::ptr::null() },
                    std::ptr::null(),
                );
            }
        }
        SendMessageW(hwnd, WM_THEMECHANGED, 0, 0);
    }
}

/// The form and control window messages the dark look handles: the menu
/// bar (`WM_UAHDRAWMENU*`, the line under it) and the colors of native
/// windows CCL does not know (a combo box's list and edit).
unsafe fn theme_wnd_proc(
    hwnd: HWND,
    top: bool,
    msg: UINT,
    w: WPARAM,
    l: LPARAM,
) -> Option<LRESULT> {
    if !dark() && !crate::styles::per_control_active() {
        return None;
    }
    unsafe {
        match msg {
            WM_UAHDRAWMENU if top && dark() => {
                let um = &*(l as *const UahMenu);
                let mut mbi: MenuBarInfo = std::mem::zeroed();
                mbi.cb_size = std::mem::size_of::<MenuBarInfo>() as DWORD;
                if GetMenuBarInfo(hwnd, OBJID_MENU, 0, &mut mbi) == 0 {
                    return None;
                }
                let mut wr = RECT::default();
                GetWindowRect(hwnd, &mut wr);
                let r = RECT {
                    left: mbi.rc_bar.left - wr.left,
                    top: mbi.rc_bar.top - wr.top,
                    right: mbi.rc_bar.right - wr.left,
                    bottom: mbi.rc_bar.bottom - wr.top,
                };
                FillRect(
                    um.hdc,
                    &r,
                    brush_for(colorref(Color::System(SystemColor::MenuBar))),
                );
                Some(0)
            }
            WM_UAHDRAWMENUITEM if top && dark() => {
                let d = &mut *(l as *mut UahDrawMenuItem);
                let mut buf = [0u16; 256];
                let mut mii: MenuItemInfoW = std::mem::zeroed();
                mii.cb_size = std::mem::size_of::<MenuItemInfoW>() as UINT;
                mii.f_mask = MIIM_STRING;
                mii.dw_type_data = buf.as_mut_ptr();
                mii.cch = 255;
                let len = if GetMenuItemInfoW(d.um.hmenu, d.position as UINT, 1, &mut mii) != 0 {
                    mii.cch as i32
                } else {
                    0
                };
                let st = d.dis.item_state;
                let hot = st & (ODS_HOTLIGHT | ODS_SELECTED) != 0;
                let gray = st & (ODS_GRAYED | ODS_DISABLED) != 0;
                let bg = if hot {
                    SystemColor::MenuHighlight
                } else {
                    SystemColor::MenuBar
                };
                let fg = if gray || st & ODS_INACTIVE != 0 {
                    SystemColor::GrayText
                } else {
                    SystemColor::MenuText
                };
                FillRect(
                    d.dis.hdc,
                    &d.dis.rc_item,
                    brush_for(colorref(Color::System(bg))),
                );
                SetBkMode(d.dis.hdc, 1);
                SetTextColor(d.dis.hdc, colorref(Color::System(fg)));
                let mut flags = DT_CENTER | DT_SINGLELINE | DT_VCENTER;
                if st & ODS_NOACCEL != 0 {
                    flags |= DT_HIDEPREFIX;
                }
                let mut r = d.dis.rc_item;
                DrawTextW(d.dis.hdc, buf.as_ptr(), len, &mut r, flags);
                Some(0)
            }
            WM_NCPAINT | WM_NCACTIVATE if top && dark() && !GetMenu(hwnd).is_null() => {
                let r = DefWindowProcW(hwnd, msg, w, l);
                paint_menu_line(hwnd);
                Some(r)
            }
            WM_NOTIFY_ => {
                // Every notification starts with an `NMHDR`; only a custom
                // draw one is the larger `NMCUSTOMDRAW`.
                let hdr = &*(l as *const NmHdr);
                if hdr.code != NM_CUSTOMDRAW {
                    return None;
                }
                let nm = &*(l as *const NmCustomDraw);
                if nm.stage != CDDS_PREPAINT
                    || !is_check_or_radio(hdr.hwnd_from)
                    || !control_dark(hdr.hwnd_from)
                {
                    return None;
                }
                paint_check(nm);
                Some(CDRF_SKIPDEFAULT)
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX if dark() && id_of(l as HWND).is_none() => {
                let hdc = w as HDC;
                let bg = colorref(Color::WINDOW);
                SetBkColor(hdc, bg);
                SetTextColor(hdc, colorref(Color::WINDOW_TEXT));
                Some(brush_for(bg) as LRESULT)
            }
            _ => None,
        }
    }
}

const WM_NOTIFY_: UINT = 0x004E;
const NM_CUSTOMDRAW: u32 = -12i32 as u32;
const CDDS_PREPAINT: u32 = 0x0001;
const CDRF_SKIPDEFAULT: LRESULT = 0x0004;
const CDIS_SELECTED: u32 = 0x0001;
const CDIS_DISABLED: u32 = 0x0004;
const CDIS_FOCUS: u32 = 0x0010;
const CDIS_HOT: u32 = 0x0040;
const CDIS_SHOWKEYBOARDCUES: u32 = 0x0200;
const DT_LEFT_: u32 = 0x0000;
const DT_WORDBREAK: u32 = 0x0010;
const DT_CALCRECT: u32 = 0x0400;
const BS_MULTILINE: i32 = 0x2000;
const BS_PUSHLIKE: i32 = 0x1000;

/// `NMHDR`.
#[repr(C)]
struct NmHdr {
    hwnd_from: HWND,
    id_from: usize,
    code: u32,
}

/// `NMCUSTOMDRAW` (`repr(C)` pads the header as Windows does on either
/// pointer width).
#[repr(C)]
struct NmCustomDraw {
    hdr: NmHdr,
    stage: u32,
    hdc: HDC,
    rc: RECT,
    item_spec: usize,
    item_state: u32,
    item_lparam: isize,
}

#[link(name = "uxtheme")]
unsafe extern "system" {
    fn OpenThemeData(hwnd: HWND, classes: *const u16) -> *mut std::ffi::c_void;
    fn CloseThemeData(theme: *mut std::ffi::c_void) -> i32;
    fn DrawThemeBackground(
        theme: *mut std::ffi::c_void,
        hdc: HDC,
        part: i32,
        state: i32,
        rect: *const RECT,
        clip: *const RECT,
    ) -> i32;
    fn GetThemePartSize(
        theme: *mut std::ffi::c_void,
        hdc: HDC,
        part: i32,
        state: i32,
        rect: *const RECT,
        size_kind: i32,
        size: *mut SIZE,
    ) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn DrawFocusRect(hdc: HDC, rect: *const RECT) -> BOOL;
    fn DrawFrameControl(hdc: HDC, rect: *mut RECT, kind: UINT, state: UINT) -> BOOL;
    fn FrameRect(hdc: HDC, rect: *const RECT, brush: HBRUSH) -> i32;
}

fn is_check_or_radio(h: HWND) -> bool {
    let style = unsafe { GetWindowLongW(h, GWL_STYLE) };
    style & BS_PUSHLIKE == 0 && matches!(style & 0xF, 2 | 3 | 4 | 5 | 6 | 9)
}

/// Draws a check box or radio button (the themed glyph, the caption in the
/// style's text color): the dark theme's own caption stays black.
unsafe fn paint_check(nm: &NmCustomDraw) {
    unsafe {
        let h = nm.hdr.hwnd_from;
        let hdc = nm.hdc;
        let rc = nm.rc;
        let style = GetWindowLongW(h, GWL_STYLE);
        let radio = matches!(style & 0xF, 4 | 9);
        let st = nm.item_state;
        let disabled = st & CDIS_DISABLED != 0 || IsWindowEnabled(h) == 0;
        let id = id_of(h);
        // The control's palette is selected for its colors only.
        let _end = EndPaintGuard;
        let (bg, fg) = with_app(|app| {
            let id = id?;
            crate::styles::select_for(app, id);
            let fg = app.effective_font(id).color;
            Some((app.effective_color(id), fg))
        })
        .flatten()
        .unwrap_or((Color::BTN_FACE, Color::DEFAULT));
        let fg = if disabled {
            Color::GRAY_TEXT
        } else if fg == Color::DEFAULT {
            Color::WINDOW_TEXT
        } else {
            fg
        };
        // Over a backdrop: the matte it is being painted on.
        let back = id
            .and_then(super::chrome::matte_for)
            .unwrap_or_else(|| colorref(bg));
        FillRect(hdc, &rc, brush_for(back));
        let check = SendMessageW(h, BM_GETCHECK, 0, 0);
        // BP_RADIOBUTTON 2 / BP_CHECKBOX 3; states 1-4 unchecked, 5-8
        // checked, 9-12 mixed (normal, hot, pressed, disabled).
        let base = match check {
            1 => 4,
            2 if !radio => 8,
            _ => 0,
        };
        let state = base
            + if disabled {
                4
            } else if st & CDIS_SELECTED != 0 {
                3
            } else if st & CDIS_HOT != 0 {
                2
            } else {
                1
            };
        let part = if radio { 2 } else { 3 };
        let theme = OpenThemeData(h, wide("Button").as_ptr());
        let mut size = SIZE { cx: 13, cy: 13 };
        if !theme.is_null() {
            GetThemePartSize(theme, hdc, part, state, std::ptr::null(), 1, &mut size);
        }
        let top = rc.top + (rc.bottom - rc.top - size.cy) / 2;
        let glyph = RECT {
            left: rc.left,
            top,
            right: rc.left + size.cx,
            bottom: top + size.cy,
        };
        if !theme.is_null() {
            DrawThemeBackground(theme, hdc, part, state, &glyph, std::ptr::null());
            CloseThemeData(theme);
        } else {
            // No visual styles: the classic glyph (the default drawing is
            // skipped).  DFC_BUTTON; DFCS_BUTTONCHECK/RADIO/3STATE,
            // DFCS_CHECKED, DFCS_INACTIVE.
            let mut g = glyph;
            let kind = if radio {
                0x0004
            } else if check == 2 {
                0x0008
            } else {
                0x0000
            };
            let checked = if check != 0 { 0x0400 } else { 0 };
            let inactive = if disabled { 0x0100 } else { 0 };
            DrawFrameControl(hdc, &mut g, 4, kind | checked | inactive);
        }
        let len = GetWindowTextLengthW(h);
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(h, buf.as_mut_ptr(), len + 1);
        let font = SendMessageW(h, WM_GETFONT, 0, 0) as HGDIOBJ;
        let old = if font.is_null() {
            std::ptr::null_mut()
        } else {
            SelectObject(hdc, font)
        };
        SetBkMode(hdc, 1);
        SetTextColor(hdc, colorref(fg));
        let gap = size.cx / 3 + 1;
        let mut tr = RECT {
            left: glyph.right + gap,
            top: rc.top,
            right: rc.right,
            bottom: rc.bottom,
        };
        let mut flags = DT_LEFT_
            | if style & BS_MULTILINE != 0 {
                DT_WORDBREAK
            } else {
                DT_SINGLELINE | DT_VCENTER
            };
        if st & CDIS_SHOWKEYBOARDCUES == 0 {
            flags |= DT_HIDEPREFIX;
        }
        if style & BS_MULTILINE != 0 {
            // Center the wrapped text vertically.
            let mut calc = tr;
            DrawTextW(hdc, buf.as_ptr(), n, &mut calc, flags | DT_CALCRECT);
            let off = ((tr.bottom - tr.top) - (calc.bottom - calc.top)) / 2;
            tr.top += off.max(0);
        }
        DrawTextW(hdc, buf.as_ptr(), n, &mut tr, flags);
        if st & CDIS_FOCUS != 0 && st & CDIS_SHOWKEYBOARDCUES != 0 && n > 0 {
            let mut fr = tr;
            DrawTextW(hdc, buf.as_ptr(), n, &mut fr, flags | DT_CALCRECT);
            let fr = RECT {
                left: fr.left - 1,
                top: fr.top,
                right: fr.right + 1,
                bottom: fr.bottom,
            };
            DrawFocusRect(hdc, &fr);
        }
        if !old.is_null() {
            SelectObject(hdc, old);
        }
    }
}

/// A native control's messages: in the dark look, a sunken client edge
/// (edits, memos, list boxes) becomes a flat border in the style's
/// shadow color (the system draws it white).
unsafe fn theme_subclass(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    if msg != WM_NCPAINT || !control_dark(hwnd) {
        return None;
    }
    unsafe {
        if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_CLIENTEDGE == 0 {
            return None;
        }
        let r = DefSubclassProc(hwnd, msg, w, l);
        let mut wr = RECT::default();
        GetWindowRect(hwnd, &mut wr);
        let outer = RECT {
            left: 0,
            top: 0,
            right: wr.right - wr.left,
            bottom: wr.bottom - wr.top,
        };
        let inner = RECT {
            left: 1,
            top: 1,
            right: outer.right - 1,
            bottom: outer.bottom - 1,
        };
        let hdc = GetWindowDC(hwnd);
        if !hdc.is_null() {
            FrameRect(
                hdc,
                &outer,
                brush_for(colorref(Color::System(SystemColor::BtnShadow))),
            );
            let id = id_of(hwnd);
            let bg = with_app(|app| id.map(|id| app.effective_color(id)))
                .flatten()
                .unwrap_or(Color::WINDOW);
            FrameRect(hdc, &inner, brush_for(colorref(bg)));
            ReleaseDC(hwnd, hdc);
        }
        Some(r)
    }
}

/// The light line Windows draws between the menu bar and the client area.
unsafe fn paint_menu_line(hwnd: HWND) {
    unsafe {
        let mut cr = RECT::default();
        GetClientRect(hwnd, &mut cr);
        MapWindowPoints(
            hwnd,
            std::ptr::null_mut(),
            &mut cr as *mut RECT as *mut POINT,
            2,
        );
        let mut wr = RECT::default();
        GetWindowRect(hwnd, &mut wr);
        let top = cr.top - wr.top;
        let line = RECT {
            left: cr.left - wr.left,
            top: top - 1,
            right: cr.right - wr.left,
            bottom: top,
        };
        let hdc = GetWindowDC(hwnd);
        if !hdc.is_null() {
            FillRect(
                hdc,
                &line,
                brush_for(colorref(Color::System(SystemColor::MenuBar))),
            );
            ReleaseDC(hwnd, hdc);
        }
    }
}

// ---- N4: the desktop's theme settings ---------------------------------------

fn reg_dword(key: &str, value: &str) -> Option<u32> {
    const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    let (k, v) = (wide(key), wide(value));
    let mut data: u32 = 0;
    let mut size = 4 as DWORD;
    // RRF_RT_REG_DWORD
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            k.as_ptr(),
            v.as_ptr(),
            0x10,
            std::ptr::null_mut(),
            &mut data as *mut u32 as *mut std::ffi::c_void,
            &mut size,
        )
    };
    (r == 0).then_some(data)
}

/// Whether high contrast mode is on (`SPI_GETHIGHCONTRAST`).
pub(crate) fn high_contrast() -> bool {
    let mut hc = HighContrastW {
        cb_size: std::mem::size_of::<HighContrastW>() as UINT,
        flags: 0,
        scheme: std::ptr::null_mut(),
    };
    // SAFETY: `hc` is a HIGHCONTRASTW with its size set.
    let ok = unsafe {
        SystemParametersInfoW(
            0x42,
            hc.cb_size,
            &mut hc as *mut HighContrastW as *mut std::ffi::c_void,
            0,
        )
    };
    ok != 0 && hc.flags & 1 != 0
}

/// The accent color: the one the Start menu and settings use
/// (`Explorer\Accent\AccentColorMenu`), else the window frame
/// colorization.
pub(crate) fn accent_color() -> Option<Color> {
    if let Some(v) = reg_dword(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent",
        "AccentColorMenu",
    ) {
        // ABGR.
        return Some(Color::Rgb(v as u8, (v >> 8) as u8, (v >> 16) as u8));
    }
    let (mut c, mut opaque) = (0u32, 0 as BOOL);
    // SAFETY: two out values.
    (unsafe { DwmGetColorizationColor(&mut c, &mut opaque) } == 0).then_some(Color::Rgb(
        (c >> 16) as u8,
        (c >> 8) as u8,
        c as u8,
    ))
}

/// Settings > Accessibility > Text size (1.0 to 2.25).
pub(crate) fn text_scale_factor() -> Option<f64> {
    reg_dword("Software\\Microsoft\\Accessibility", "TextScaleFactor")
        .map(|v| f64::from(v.clamp(100, 225)) / 100.0)
}

/// Every system color from `GetSysColor` (the high contrast colors in
/// high contrast mode), as `0xRRGGBB`.
pub(crate) fn system_colors() -> [u32; SystemColor::COUNT] {
    let mut out = [0u32; SystemColor::COUNT];
    for s in SystemColor::ALL {
        let c = unsafe { GetSysColor(s.sys_index()) };
        out[*s as usize] = (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16) & 0xFF;
    }
    out
}

/// Dark scroll bars on ordinary windows (scroll boxes, the code editor).
///
/// A window's own (non-client) scroll bars are themed through
/// `OpenNcThemeData(hwnd, "ScrollBar")`, which comctl32 calls and which
/// ignores `SetWindowTheme`.  Like the Windows Terminal host and Notepad++,
/// CCL points comctl32's delay-load import of it (uxtheme ordinal 49) at a
/// function that asks for `DarkMode_Explorer::ScrollBar` for windows with
/// the dark look, and passes everything else through.  Every structure is
/// checked first (the PE headers, the import descriptor, the ordinal); if
/// anything is not as expected, or on Windows before 10 1903, nothing is
/// patched and scroll bars stay light.
#[cfg(target_pointer_width = "64")]
mod dark_scroll_bars {
    use super::*;

    type OpenNcThemeDataFn = unsafe extern "system" fn(HWND, *const u16) -> *mut std::ffi::c_void;

    static ORIGINAL: OnceLock<OpenNcThemeDataFn> = OnceLock::new();

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut std::ffi::c_void;
        fn GetModuleHandleExW(
            flags: DWORD,
            name: *const u16,
            module: *mut *mut std::ffi::c_void,
        ) -> BOOL;
        fn GetCurrentProcess() -> HANDLE;
        fn WriteProcessMemory(
            process: HANDLE,
            addr: *mut std::ffi::c_void,
            buf: *const std::ffi::c_void,
            size: usize,
            written: *mut usize,
        ) -> BOOL;
    }

    const GET_MODULE_HANDLE_EX_FLAG_PIN: DWORD = 0x1;
    const GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS: DWORD = 0x4;

    /// comctl32 calls this for every themed scroll bar (any thread): in
    /// the callback guard, falling back to the original function.
    unsafe extern "system" fn open_nc_theme_data(
        hwnd: HWND,
        classes: *const u16,
    ) -> *mut std::ffi::c_void {
        let Some(orig) = ORIGINAL.get() else {
            return std::ptr::null_mut();
        };
        crate::fault::callback(
            || unsafe { orig(hwnd, classes) } as usize,
            || unsafe { nc_theme_data(*orig, hwnd, classes) } as usize,
        ) as *mut std::ffi::c_void
    }

    unsafe fn nc_theme_data(
        orig: OpenNcThemeDataFn,
        hwnd: HWND,
        classes: *const u16,
    ) -> *mut std::ffi::c_void {
        unsafe {
            if !classes.is_null() && !hwnd.is_null() && dark() {
                const SCROLLBAR: &[u16] = &[83, 99, 114, 111, 108, 108, 66, 97, 114, 0]; // "ScrollBar"
                let mut same = true;
                for (i, ch) in SCROLLBAR.iter().enumerate() {
                    if *classes.add(i) != *ch {
                        same = false;
                        break;
                    }
                }
                if same && control_dark(hwnd) {
                    let dark_class = wide("DarkMode_Explorer::ScrollBar");
                    return orig(std::ptr::null_mut(), dark_class.as_ptr());
                }
            }
            orig(hwnd, classes)
        }
    }

    unsafe fn u16_at(base: *const u8, off: usize) -> u16 {
        unsafe { std::ptr::read_unaligned(base.add(off) as *const u16) }
    }
    unsafe fn u32_at(base: *const u8, off: usize) -> u32 {
        unsafe { std::ptr::read_unaligned(base.add(off) as *const u32) }
    }
    unsafe fn u64_at(base: *const u8, off: usize) -> u64 {
        unsafe { std::ptr::read_unaligned(base.add(off) as *const u64) }
    }

    /// The import address table slot of uxtheme ordinal `ordinal` among
    /// the delay-load imports of the module at `base`.
    unsafe fn delay_import_slot(base: *const u8, dll: &str, ordinal: u64) -> Option<*mut u64> {
        unsafe {
            if u16_at(base, 0) != 0x5A4D {
                return None; // "MZ"
            }
            let nt = u32_at(base, 0x3C) as usize;
            // The PE header is in the first page (read before SizeOfImage
            // is known).
            if nt + 24 + 112 > 0x1000 {
                return None;
            }
            if u32_at(base, nt) != 0x0000_4550 || u16_at(base, nt + 24) != 0x20B {
                return None; // "PE\0\0", PE32+
            }
            let opt = nt + 24;
            // Every later read stays inside the mapped image (SizeOfImage).
            let image = u32_at(base, opt + 56) as usize;
            let inside = |rva: usize, n: usize| rva.checked_add(n).is_some_and(|end| end <= image);
            if !inside(opt, 112 + 16 * 8) {
                return None;
            }
            let count = u32_at(base, opt + 108) as usize; // NumberOfRvaAndSizes
            if count <= 13 {
                return None;
            }
            // DataDirectory[13]: the delay-load import descriptors.
            let dir = opt + 112 + 13 * 8;
            let (rva, size) = (u32_at(base, dir) as usize, u32_at(base, dir + 4) as usize);
            if rva == 0 || size < 32 || !inside(rva, size) {
                return None;
            }
            let mut d = rva;
            while d + 32 <= rva + size {
                let name_rva = u32_at(base, d + 4) as usize;
                if name_rva == 0 {
                    break;
                }
                // Attributes bit 0: the fields are RVAs (not the old VAs).
                if u32_at(base, d) & 1 == 0 || !inside(name_rva, dll.len() + 1) {
                    return None;
                }
                // The name compared in place (no unbounded C string scan).
                let name = std::slice::from_raw_parts(base.add(name_rva), dll.len() + 1);
                if name[..dll.len()].eq_ignore_ascii_case(dll.as_bytes()) && name[dll.len()] == 0 {
                    let (iat, int) = (u32_at(base, d + 12) as usize, u32_at(base, d + 16) as usize);
                    if iat == 0 || int == 0 {
                        return None;
                    }
                    for i in 0..=4096 {
                        if !inside(int + i * 8, 8) || !inside(iat + i * 8, 8) {
                            return None;
                        }
                        let entry = u64_at(base, int + i * 8);
                        if entry == 0 {
                            return None;
                        }
                        if entry & 0x8000_0000_0000_0000 != 0 && entry & 0xFFFF == ordinal {
                            let slot = base.add(iat + i * 8) as *mut u64;
                            return (slot as usize).is_multiple_of(8).then_some(slot);
                        }
                    }
                    return None;
                }
                d += 32;
            }
            None
        }
    }

    pub(super) fn install() {
        if build_number() < 18362 {
            return;
        }
        unsafe {
            let ux = LoadLibraryExW(wide("uxtheme.dll").as_ptr(), std::ptr::null_mut(), 0x800);
            if ux.is_null() {
                return;
            }
            let real = GetProcAddress(ux, 49 as *const u8);
            if real.is_null() {
                return;
            }
            // The Common Controls 6 the activation context loads.
            let mut cc = GetModuleHandleW(wide("comctl32.dll").as_ptr());
            if cc.is_null() {
                cc = LoadLibraryExW(wide("comctl32.dll").as_ptr(), std::ptr::null_mut(), 0x800);
            }
            if cc.is_null() {
                return;
            }
            let Some(slot) = delay_import_slot(cc as *const u8, "uxtheme.dll", 49) else {
                return;
            };
            // comctl32 keeps calling the hook for the life of the process:
            // the module holding it (CCL may be in a DLL) is never unloaded.
            let mut me = std::ptr::null_mut();
            if GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                open_nc_theme_data as *const () as *const u16,
                &mut me,
            ) == 0
            {
                return;
            }
            let _ = ORIGINAL.set(std::mem::transmute::<
                *mut std::ffi::c_void,
                OpenNcThemeDataFn,
            >(real));
            // The loader write-protects delay-load tables and unprotects them
            // while it resolves an import on another thread; WriteProcessMemory
            // makes the slot writable itself and fails (instead of faulting)
            // when that races.  A failure leaves the scroll bars light.
            let hook = open_nc_theme_data as *const () as usize as u64;
            WriteProcessMemory(
                GetCurrentProcess(),
                slot as *mut std::ffi::c_void,
                &hook as *const u64 as *const std::ffi::c_void,
                8,
                std::ptr::null_mut(),
            );
        }
    }
}
