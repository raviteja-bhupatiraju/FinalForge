//! Hand-declared Win32 bindings: only what the widgetset uses, so the crate
//! keeps zero dependencies.  Signatures follow the Windows SDK for x86-64.

#![allow(
    non_snake_case,
    non_camel_case_types,
    dead_code,
    clippy::upper_case_acronyms
)]

use std::ffi::c_void;

pub type HANDLE = *mut c_void;
pub type HWND = HANDLE;
pub type HDC = HANDLE;
pub type HMENU = HANDLE;
pub type HFONT = HANDLE;
pub type HBRUSH = HANDLE;
pub type HPEN = HANDLE;
pub type HGDIOBJ = HANDLE;
pub type HRGN = HANDLE;
pub type HINSTANCE = HANDLE;
pub type HICON = HANDLE;
pub type HCURSOR = HANDLE;
pub type WPARAM = usize;
pub type LPARAM = isize;
pub type LRESULT = isize;
pub type UINT = u32;
pub type DWORD = u32;
pub type BOOL = i32;
pub type COLORREF = u32;
pub type ATOM = u16;
pub type WNDPROC = Option<unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT>;
pub type SUBCLASSPROC =
    Option<unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM, usize, usize) -> LRESULT>;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct BITMAPINFOHEADER {
    pub biSize: u32,
    pub biWidth: i32,
    pub biHeight: i32,
    pub biPlanes: u16,
    pub biBitCount: u16,
    pub biCompression: u32,
    pub biSizeImage: u32,
    pub biXPelsPerMeter: i32,
    pub biYPelsPerMeter: i32,
    pub biClrUsed: u32,
    pub biClrImportant: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct BLENDFUNCTION {
    pub BlendOp: u8,
    pub BlendFlags: u8,
    pub SourceConstantAlpha: u8,
    pub AlphaFormat: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SIZE {
    pub cx: i32,
    pub cy: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// `ICONINFO`.
#[repr(C)]
pub struct ICONINFO {
    pub fIcon: BOOL,
    pub xHotspot: DWORD,
    pub yHotspot: DWORD,
    pub hbmMask: HGDIOBJ,
    pub hbmColor: HGDIOBJ,
}

/// `NOTIFYICONDATAW` (Vista and later).
#[repr(C)]
pub struct NOTIFYICONDATAW {
    pub cbSize: DWORD,
    pub hWnd: HWND,
    pub uID: UINT,
    pub uFlags: UINT,
    pub uCallbackMessage: UINT,
    pub hIcon: HICON,
    pub szTip: [u16; 128],
    pub dwState: DWORD,
    pub dwStateMask: DWORD,
    pub szInfo: [u16; 256],
    pub uTimeoutOrVersion: UINT,
    pub szInfoTitle: [u16; 64],
    pub dwInfoFlags: DWORD,
    pub guidItem: [u32; 4],
    pub hBalloonIcon: HICON,
}

pub const NIM_ADD: DWORD = 0;
pub const NIM_MODIFY: DWORD = 1;
pub const NIM_DELETE: DWORD = 2;
pub const NIF_MESSAGE: UINT = 0x01;
pub const NIF_ICON: UINT = 0x02;
pub const NIF_TIP: UINT = 0x04;
pub const NIF_INFO: UINT = 0x10;
pub const NIN_BALLOONUSERCLICK: UINT = 0x0405;
pub const IMAGE_ICON: UINT = 1;
pub const IDI_APPLICATION: usize = 32512;
pub const SM_CXSMICON: i32 = 49;
pub const SM_CYSMICON: i32 = 50;

pub type HMONITOR = HANDLE;
pub type MONITORENUMPROC =
    Option<unsafe extern "system" fn(HMONITOR, HDC, *mut RECT, LPARAM) -> BOOL>;
pub const MONITORINFOF_PRIMARY: DWORD = 1;
pub const MONITOR_DEFAULTTONEAREST: DWORD = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct MONITORINFO {
    pub cbSize: DWORD,
    pub rcMonitor: RECT,
    pub rcWork: RECT,
    pub dwFlags: DWORD,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct WINDOWPLACEMENT {
    pub length: UINT,
    pub flags: UINT,
    pub showCmd: UINT,
    pub ptMinPosition: POINT,
    pub ptMaxPosition: POINT,
    pub rcNormalPosition: RECT,
}

#[repr(C)]
pub struct MSG {
    pub hwnd: HWND,
    pub message: UINT,
    pub wParam: WPARAM,
    pub lParam: LPARAM,
    pub time: DWORD,
    pub pt: POINT,
}

#[repr(C)]
pub struct WNDCLASSEXW {
    pub cbSize: UINT,
    pub style: UINT,
    pub lpfnWndProc: WNDPROC,
    pub cbClsExtra: i32,
    pub cbWndExtra: i32,
    pub hInstance: HINSTANCE,
    pub hIcon: HICON,
    pub hCursor: HCURSOR,
    pub hbrBackground: HBRUSH,
    pub lpszMenuName: *const u16,
    pub lpszClassName: *const u16,
    pub hIconSm: HICON,
}

#[repr(C)]
pub struct PAINTSTRUCT {
    pub hdc: HDC,
    pub fErase: BOOL,
    pub rcPaint: RECT,
    pub fRestore: BOOL,
    pub fIncUpdate: BOOL,
    pub rgbReserved: [u8; 32],
}

#[repr(C)]
pub struct OPENFILENAMEW {
    pub lStructSize: DWORD,
    pub hwndOwner: HWND,
    pub hInstance: HINSTANCE,
    pub lpstrFilter: *const u16,
    pub lpstrCustomFilter: *mut u16,
    pub nMaxCustFilter: DWORD,
    pub nFilterIndex: DWORD,
    pub lpstrFile: *mut u16,
    pub nMaxFile: DWORD,
    pub lpstrFileTitle: *mut u16,
    pub nMaxFileTitle: DWORD,
    pub lpstrInitialDir: *const u16,
    pub lpstrTitle: *const u16,
    pub Flags: DWORD,
    pub nFileOffset: u16,
    pub nFileExtension: u16,
    pub lpstrDefExt: *const u16,
    pub lCustData: LPARAM,
    pub lpfnHook: *const c_void,
    pub lpTemplateName: *const u16,
    pub pvReserved: *mut c_void,
    pub dwReserved: DWORD,
    pub FlagsEx: DWORD,
}

#[repr(C)]
pub struct CHOOSECOLORW {
    pub lStructSize: DWORD,
    pub hwndOwner: HWND,
    pub hInstance: HWND,
    pub rgbResult: COLORREF,
    pub lpCustColors: *mut COLORREF,
    pub Flags: DWORD,
    pub lCustData: LPARAM,
    pub lpfnHook: *const c_void,
    pub lpTemplateName: *const u16,
}

#[repr(C)]
pub struct INITCOMMONCONTROLSEX {
    pub dwSize: DWORD,
    pub dwICC: DWORD,
}

#[repr(C)]
#[derive(Default)]
pub struct SCROLLINFO {
    pub cbSize: UINT,
    pub fMask: UINT,
    pub nMin: i32,
    pub nMax: i32,
    pub nPage: UINT,
    pub nPos: i32,
    pub nTrackPos: i32,
}

pub const SB_HORZ: i32 = 0;
pub const SB_VERT: i32 = 1;
pub const SIF_RANGE: UINT = 0x1;
pub const SIF_PAGE: UINT = 0x2;
pub const SIF_POS: UINT = 0x4;
pub const SIF_TRACKPOS: UINT = 0x10;
pub const WM_HSCROLL: u32 = 0x0114;
pub const WM_VSCROLL: u32 = 0x0115;

#[repr(C)]
pub struct TRACKMOUSEEVENT {
    pub cbSize: DWORD,
    pub dwFlags: DWORD,
    pub hwndTrack: HWND,
    pub dwHoverTime: DWORD,
}

// ---- constants --------------------------------------------------------------

pub const WS_OVERLAPPED: u32 = 0x0000_0000;
pub const WS_POPUP: u32 = 0x8000_0000;
pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_DISABLED: u32 = 0x0800_0000;
pub const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
pub const WS_CLIPCHILDREN: u32 = 0x0200_0000;
pub const WS_CAPTION: u32 = 0x00C0_0000;
pub const WS_BORDER: u32 = 0x0080_0000;
pub const WS_VSCROLL: u32 = 0x0020_0000;
pub const WS_HSCROLL: u32 = 0x0010_0000;
pub const WS_SYSMENU: u32 = 0x0008_0000;
pub const WS_THICKFRAME: u32 = 0x0004_0000;
pub const WS_MINIMIZEBOX: u32 = 0x0002_0000;
pub const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
pub const WS_TABSTOP: u32 = 0x0001_0000;
pub const WS_OVERLAPPEDWINDOW: u32 =
    WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
pub const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
pub const WS_EX_TOPMOST: u32 = 0x0000_0008;
pub const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
pub const WS_EX_LAYERED: u32 = 0x0008_0000;
pub const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
pub const ULW_ALPHA: DWORD = 2;
pub const AC_SRC_OVER: u8 = 0;
pub const AC_SRC_ALPHA: u8 = 1;
pub const DIB_RGB_COLORS: UINT = 0;
pub const SW_SHOWNOACTIVATE: i32 = 4;
pub const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
pub const WS_EX_CONTROLPARENT: u32 = 0x0001_0000;

pub const CW_USEDEFAULT: i32 = -2147483648;
pub const CS_DBLCLKS: u32 = 0x0008;
pub const CS_HREDRAW: u32 = 0x0002;
pub const CS_VREDRAW: u32 = 0x0001;

pub const SW_HIDE: i32 = 0;
pub const SW_SHOWNORMAL: i32 = 1;
pub const SW_SHOWMINIMIZED: i32 = 2;
pub const SW_SHOWMAXIMIZED: i32 = 3;
pub const SW_SHOW: i32 = 5;
pub const SW_RESTORE: i32 = 9;

pub const SWP_NOZORDER: u32 = 0x0004;
pub const SWP_NOSIZE: u32 = 0x0001;
pub const HWND_TOP: HWND = std::ptr::null_mut();
pub const HWND_TOPMOST: HWND = -1isize as HWND;
pub const HWND_NOTOPMOST: HWND = -2isize as HWND;
pub const SWP_NOMOVE: u32 = 0x0002;
pub const SWP_SHOWWINDOW: u32 = 0x0040;
pub const WM_NCHITTEST: u32 = 0x0084;
pub const HTTRANSPARENT: isize = -1;
pub const SWP_NOACTIVATE: u32 = 0x0010;

pub const WM_CREATE: u32 = 0x0001;
pub const WM_DESTROY: u32 = 0x0002;
pub const WM_MOVE: u32 = 0x0003;
pub const WM_SIZE: u32 = 0x0005;
pub const WM_ACTIVATE: u32 = 0x0006;
pub const WM_SETFOCUS: u32 = 0x0007;
pub const WM_KILLFOCUS: u32 = 0x0008;
pub const WM_PAINT: u32 = 0x000F;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_NCDESTROY: u32 = 0x0082;
pub const WM_QUIT: u32 = 0x0012;
pub const WM_ERASEBKGND: u32 = 0x0014;
pub const WM_SETFONT: u32 = 0x0030;
pub const WM_GETFONT: u32 = 0x0031;
pub const WM_SETICON: u32 = 0x0080;
pub const SM_CXICON: i32 = 11;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_CHAR: u32 = 0x0102;
pub const WM_SYSKEYDOWN: u32 = 0x0104;
pub const WM_SYSKEYUP: u32 = 0x0105;
pub const WM_SYSCHAR: u32 = 0x0106;
pub const WM_SYSCOMMAND: u32 = 0x0112;
/// `SC_KEYMENU`: Alt (and a character) asks for the menu bar or the system menu.
pub const SC_KEYMENU: usize = 0xF100;
pub const WM_COMMAND: u32 = 0x0111;
pub const WM_TIMER: u32 = 0x0113;
pub const WM_CTLCOLOREDIT: u32 = 0x0133;
pub const WM_CTLCOLORLISTBOX: u32 = 0x0134;
pub const WM_CTLCOLORBTN: u32 = 0x0135;
pub const WM_CTLCOLORSTATIC: u32 = 0x0138;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_LBUTTONDBLCLK: u32 = 0x0203;
pub const WM_RBUTTONDBLCLK: u32 = 0x0206;
pub const WM_MBUTTONDBLCLK: u32 = 0x0209;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_MBUTTONDOWN: u32 = 0x0207;
pub const WM_MBUTTONUP: u32 = 0x0208;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_MOUSELEAVE: u32 = 0x02A3;
pub const WM_CAPTURECHANGED: u32 = 0x0215;
pub const WM_CONTEXTMENU: u32 = 0x007B;
pub const WM_NCRBUTTONDOWN: u32 = 0x00A4;
pub const WM_NCRBUTTONUP: u32 = 0x00A5;
pub const WM_USER: u32 = 0x0400;

pub const SIZE_RESTORED: usize = 0;
pub const SIZE_MINIMIZED: usize = 1;
pub const SIZE_MAXIMIZED: usize = 2;
pub const WA_INACTIVE: usize = 0;

pub const MK_SHIFT: usize = 0x0004;
pub const MK_CONTROL: usize = 0x0008;

pub const VK_SHIFT: i32 = 0x10;
pub const VK_CONTROL: i32 = 0x11;
pub const VK_MENU: i32 = 0x12;
pub const VK_LCONTROL: i32 = 0xA2;
pub const VK_RMENU: i32 = 0xA5;
pub const VK_LWIN: i32 = 0x5B;
pub const VK_RWIN: i32 = 0x5C;

pub const BS_PUSHBUTTON: u32 = 0x0000;
pub const BS_DEFPUSHBUTTON: u32 = 0x0001;
pub const BS_CHECKBOX: u32 = 0x0002;
pub const BS_3STATE: u32 = 0x0005;
pub const BS_RADIOBUTTON: u32 = 0x0004;
pub const BS_GROUPBOX: u32 = 0x0007;
pub const BN_CLICKED: u32 = 0;
pub const BN_DBLCLK: u32 = 5;
pub const BM_GETCHECK: u32 = 0x00F0;
pub const BM_SETCHECK: u32 = 0x00F1;
pub const BM_SETSTYLE: u32 = 0x00F4;
pub const BST_UNCHECKED: usize = 0;
pub const BST_CHECKED: usize = 1;
pub const BST_INDETERMINATE: usize = 2;

pub const ES_LEFT: u32 = 0x0000;
pub const ES_MULTILINE: u32 = 0x0004;
pub const ES_PASSWORD: u32 = 0x0020;
pub const ES_AUTOVSCROLL: u32 = 0x0040;
pub const ES_AUTOHSCROLL: u32 = 0x0080;
pub const ES_READONLY: u32 = 0x0800;
pub const ES_WANTRETURN: u32 = 0x1000;
pub const EN_CHANGE: u32 = 0x0300;
pub const EM_SETSEL: u32 = 0x00B1;
pub const EM_SETLIMITTEXT: u32 = 0x00C5;
pub const EM_SETREADONLY: u32 = 0x00CF;
pub const EM_SETPASSWORDCHAR: u32 = 0x00CC;
pub const EM_GETPASSWORDCHAR: u32 = 0x00D2;

pub const LBS_NOTIFY: u32 = 0x0001;
pub const LBS_MULTIPLESEL: u32 = 0x0008;
pub const LBS_NOINTEGRALHEIGHT: u32 = 0x0100;
pub const LBN_SELCHANGE: u32 = 1;
pub const LBN_DBLCLK: u32 = 2;
pub const LB_ADDSTRING: u32 = 0x0180;
pub const LB_RESETCONTENT: u32 = 0x0184;
pub const LB_SETSEL: u32 = 0x0185;
pub const LB_SETCURSEL: u32 = 0x0186;
pub const LB_GETCURSEL: u32 = 0x0188;
pub const LB_GETSEL: u32 = 0x0187;
pub const LB_GETCOUNT: u32 = 0x018B;
pub const LB_SETITEMHEIGHT: u32 = 0x01A0;
pub const LB_GETITEMHEIGHT: u32 = 0x01A1;
pub const LB_GETSELCOUNT: u32 = 0x0190;
pub const LB_GETSELITEMS: u32 = 0x0191;
pub const LB_GETCARETINDEX: u32 = 0x019F;
pub const LB_SETTOPINDEX: u32 = 0x0197;

pub const CBS_SIMPLE: u32 = 0x0001;
pub const CBS_DROPDOWN: u32 = 0x0002;
pub const CBS_DROPDOWNLIST: u32 = 0x0003;
pub const CBS_AUTOHSCROLL: u32 = 0x0040;
pub const CBS_HASSTRINGS: u32 = 0x0200;
pub const CBN_SELCHANGE: u32 = 1;
pub const CBN_EDITCHANGE: u32 = 5;
pub const CBN_DROPDOWN: u32 = 7;
pub const CBN_CLOSEUP: u32 = 8;
pub const CB_ADDSTRING: u32 = 0x0143;
pub const CB_GETCURSEL: u32 = 0x0147;
pub const CB_RESETCONTENT: u32 = 0x014B;
pub const CB_SETCURSEL: u32 = 0x014E;
pub const CB_SHOWDROPDOWN: u32 = 0x014F;
pub const CB_GETDROPPEDSTATE: u32 = 0x0157;

pub const PBM_SETRANGE32: u32 = WM_USER + 6;
pub const PBM_SETPOS: u32 = WM_USER + 2;
pub const PBS_VERTICAL: u32 = 0x04;
pub const PBS_SMOOTH: u32 = 0x01;
pub const ICC_PROGRESS_CLASS: u32 = 0x0020;
pub const ICC_STANDARD_CLASSES: u32 = 0x4000;

pub const MF_STRING: u32 = 0x0000;
pub const MF_POPUP: u32 = 0x0010;
pub const MF_SEPARATOR: u32 = 0x0800;
pub const MIIM_BITMAP: u32 = 0x0080;

/// `MENUITEMINFOW` (only `hbmpItem` is set here).
#[repr(C)]
pub struct MENUITEMINFOW {
    pub cbSize: UINT,
    pub fMask: UINT,
    pub fType: UINT,
    pub fState: UINT,
    pub wID: UINT,
    pub hSubMenu: HMENU,
    pub hbmpChecked: HGDIOBJ,
    pub hbmpUnchecked: HGDIOBJ,
    pub dwItemData: usize,
    pub dwTypeData: *mut u16,
    pub cch: UINT,
    pub hbmpItem: HGDIOBJ,
}
pub const MF_CHECKED: u32 = 0x0008;
pub const MF_GRAYED: u32 = 0x0001;
pub const MF_BYCOMMAND: u32 = 0x0000;
pub const TPM_LEFTALIGN: u32 = 0x0000;
pub const TPM_RETURNCMD: u32 = 0x0100;
pub const TPM_RIGHTBUTTON: u32 = 0x0002;
pub const TPM_VERTICAL: u32 = 0x0040;
pub const MIM_MAXHEIGHT: DWORD = 0x0001;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TPMPARAMS {
    pub cbSize: UINT,
    pub rcExclude: RECT,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MENUINFO {
    pub cbSize: DWORD,
    pub fMask: DWORD,
    pub dwStyle: DWORD,
    pub cyMax: UINT,
    pub hbrBack: HGDIOBJ,
    pub dwContextHelpID: DWORD,
    pub dwMenuData: usize,
}

pub const MB_OK: u32 = 0x0000;
pub const MB_OKCANCEL: u32 = 0x0001;
pub const MB_ABORTRETRYIGNORE: u32 = 0x0002;
pub const MB_YESNOCANCEL: u32 = 0x0003;
pub const MB_YESNO: u32 = 0x0004;
pub const MB_RETRYCANCEL: u32 = 0x0005;
pub const MB_ICONERROR: u32 = 0x0010;
pub const MB_ICONQUESTION: u32 = 0x0020;
pub const MB_ICONWARNING: u32 = 0x0030;
pub const MB_ICONINFORMATION: u32 = 0x0040;
pub const MB_DEFBUTTON2: u32 = 0x0100;
pub const MB_TASKMODAL: u32 = 0x2000;
pub const MB_SETFOREGROUND: u32 = 0x0001_0000;
pub const MB_DEFBUTTON3: u32 = 0x0200;
pub const IDOK: i32 = 1;
pub const IDCANCEL: i32 = 2;
pub const IDABORT: i32 = 3;
pub const IDRETRY: i32 = 4;
pub const IDIGNORE: i32 = 5;
pub const IDYES: i32 = 6;
pub const IDNO: i32 = 7;

pub const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
pub const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
pub const OFN_HIDEREADONLY: u32 = 0x0000_0004;
pub const OFN_ALLOWMULTISELECT: u32 = 0x0000_0200;
pub const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
pub const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
pub const OFN_EXPLORER: u32 = 0x0008_0000;
pub const CC_RGBINIT: u32 = 0x0000_0001;
pub const CC_FULLOPEN: u32 = 0x0000_0002;

pub const COLOR_MENU: i32 = 4;
pub const COLOR_WINDOW: i32 = 5;
pub const COLOR_MENUTEXT: i32 = 7;
pub const COLOR_WINDOWTEXT: i32 = 8;
pub const COLOR_HIGHLIGHT: i32 = 13;
pub const COLOR_HIGHLIGHTTEXT: i32 = 14;
pub const COLOR_BTNFACE: i32 = 15;
pub const COLOR_BTNSHADOW: i32 = 16;
pub const COLOR_GRAYTEXT: i32 = 17;
pub const COLOR_BTNTEXT: i32 = 18;
pub const COLOR_BTNHIGHLIGHT: i32 = 20;
pub const COLOR_INFOTEXT: i32 = 23;
pub const COLOR_INFOBK: i32 = 24;

pub const TRANSPARENT: i32 = 1;
pub const OPAQUE: i32 = 2;
pub const PS_SOLID: i32 = 0;
pub const PS_DASH: i32 = 1;
pub const PS_DOT: i32 = 2;
pub const PS_NULL: i32 = 5;
pub const FW_NORMAL: i32 = 400;
pub const FW_BOLD: i32 = 700;
pub const DEFAULT_CHARSET: u32 = 1;
pub const OUT_DEFAULT_PRECIS: u32 = 0;
pub const CLIP_DEFAULT_PRECIS: u32 = 0;
pub const CLEARTYPE_QUALITY: u32 = 5;
pub const DEFAULT_PITCH: u32 = 0;
pub const LOGPIXELSY: i32 = 90;
pub const DEFAULT_GUI_FONT: i32 = 17;
pub const NULL_BRUSH: i32 = 5;
pub const RGN_COPY: i32 = 5;

pub const GWLP_WNDPROC: i32 = -4;
pub const GWLP_USERDATA: i32 = -21;
pub const GWL_STYLE: i32 = -16;
pub const GWL_EXSTYLE: i32 = -20;

pub const QS_ALLINPUT: u32 = 0x04FF;
pub const INFINITE: u32 = 0xFFFF_FFFF;
pub const PM_NOREMOVE: u32 = 0x0000;
pub const PM_REMOVE: u32 = 0x0001;
pub const GWLP_HWNDPARENT: i32 = -8;
pub const IDC_ARROW: usize = 32512;
pub const IDC_IBEAM: usize = 32513;
pub const IDC_WAIT: usize = 32514;
pub const IDC_CROSS: usize = 32515;
pub const IDC_SIZENWSE: usize = 32642;
pub const IDC_SIZENESW: usize = 32643;
pub const IDC_SIZEWE: usize = 32644;
pub const IDC_SIZENS: usize = 32645;
pub const IDC_SIZEALL: usize = 32646;
pub const IDC_NO: usize = 32648;
pub const IDC_HAND: usize = 32649;
pub const WM_SETCURSOR: u32 = 0x0020;
pub const HTCLIENT: u32 = 1;
pub const SRCCOPY: u32 = 0x00CC_0020;
pub const TME_LEAVE: u32 = 0x0000_0002;
pub const SM_CXSCREEN: i32 = 0;
pub const SM_CYSCREEN: i32 = 1;

#[inline]
pub fn LOWORD(v: usize) -> u32 {
    (v & 0xFFFF) as u32
}
#[inline]
pub fn HIWORD(v: usize) -> u32 {
    ((v >> 16) & 0xFFFF) as u32
}
#[inline]
pub fn GET_X_LPARAM(l: isize) -> i32 {
    (l & 0xFFFF) as u16 as i16 as i32
}
#[inline]
pub fn GET_Y_LPARAM(l: isize) -> i32 {
    ((l >> 16) & 0xFFFF) as u16 as i16 as i32
}

pub const CF_UNICODETEXT: UINT = 13;
pub const GMEM_MOVEABLE: UINT = 0x0002;

#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn GlobalAlloc(flags: UINT, bytes: usize) -> HANDLE;
    pub fn GlobalLock(mem: HANDLE) -> *mut c_void;
    pub fn GlobalSize(mem: HANDLE) -> usize;
    pub fn GlobalUnlock(mem: HANDLE) -> BOOL;
    pub fn GlobalFree(mem: HANDLE) -> HANDLE;
    pub fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
    pub fn GetLastError() -> DWORD;
    pub fn GetCurrentThreadId() -> DWORD;
    pub fn Sleep(ms: DWORD);
}

/// `DPI_AWARENESS_CONTEXT_UNAWARE`.
pub const DPI_AWARENESS_CONTEXT_UNAWARE: isize = -1;
/// `DPI_AWARENESS_CONTEXT_SYSTEM_AWARE`.
pub const DPI_AWARENESS_CONTEXT_SYSTEM_AWARE: isize = -2;
/// `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE` (Windows 8.1 style).
pub const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE: isize = -3;
/// `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2` (Windows 10 1703+).
pub const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
pub const WM_DPICHANGED: u32 = 0x02E0;
pub const WM_GETDPISCALEDSIZE: u32 = 0x02E4;

#[link(name = "shcore")]
unsafe extern "system" {
    /// `MDT_EFFECTIVE_DPI` is type 0.
    pub fn GetDpiForMonitor(monitor: HMONITOR, kind: i32, x: *mut UINT, y: *mut UINT) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    pub fn SetProcessDpiAwarenessContext(value: isize) -> BOOL;
    pub fn SetProcessDPIAware() -> BOOL;
    pub fn GetDpiForWindow(hwnd: HWND) -> UINT;
    /// A system metric at `dpi` (`GetSystemMetrics` answers at the system DPI, wrong on another monitor).
    pub fn GetSystemMetricsForDpi(index: i32, dpi: UINT) -> i32;
    pub fn AdjustWindowRectExForDpi(
        rect: *mut RECT,
        style: DWORD,
        menu: BOOL,
        ex_style: DWORD,
        dpi: UINT,
    ) -> BOOL;
    pub fn GetForegroundWindow() -> HWND;
    pub fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut DWORD) -> DWORD;
    pub fn GetAncestor(hwnd: HWND, flags: UINT) -> HWND;
    pub fn SetWindowRgn(hwnd: HWND, rgn: HRGN, redraw: BOOL) -> i32;
    pub fn OpenClipboard(owner: HWND) -> BOOL;
    pub fn CloseClipboard() -> BOOL;
    pub fn EmptyClipboard() -> BOOL;
    pub fn GetClipboardData(format: UINT) -> HANDLE;
    pub fn SetClipboardData(format: UINT, mem: HANDLE) -> HANDLE;
    pub fn IsClipboardFormatAvailable(format: UINT) -> BOOL;
    pub fn RegisterClassExW(cls: *const WNDCLASSEXW) -> ATOM;
    pub fn CreateWindowExW(
        ex_style: DWORD,
        class: *const u16,
        name: *const u16,
        style: DWORD,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: HWND,
        menu: HMENU,
        instance: HINSTANCE,
        param: *const c_void,
    ) -> HWND;
    pub fn DestroyWindow(hwnd: HWND) -> BOOL;
    pub fn DefWindowProcW(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT;
    pub fn CallWindowProcW(prev: WNDPROC, hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT;
    pub fn ShowWindow(hwnd: HWND, cmd: i32) -> BOOL;
    pub fn UpdateWindow(hwnd: HWND) -> BOOL;
    pub fn IsWindow(hwnd: HWND) -> BOOL;
    pub fn IsWindowVisible(hwnd: HWND) -> BOOL;
    pub fn SetWindowTextW(hwnd: HWND, text: *const u16) -> BOOL;
    pub fn GetWindowTextW(hwnd: HWND, buf: *mut u16, max: i32) -> i32;
    pub fn GetWindowTextLengthW(hwnd: HWND) -> i32;
    pub fn SetWindowPos(
        hwnd: HWND,
        after: HWND,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: UINT,
    ) -> BOOL;
    pub fn EnableWindow(hwnd: HWND, enable: BOOL) -> BOOL;
    pub fn IsWindowEnabled(hwnd: HWND) -> BOOL;
    pub fn SetFocus(hwnd: HWND) -> HWND;
    pub fn GetFocus() -> HWND;
    pub fn SetActiveWindow(hwnd: HWND) -> HWND;
    pub fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: UINT, max: UINT) -> BOOL;
    pub fn PeekMessageW(msg: *mut MSG, hwnd: HWND, min: UINT, max: UINT, remove: UINT) -> BOOL;
    pub fn TranslateMessage(msg: *const MSG) -> BOOL;
    pub fn DispatchMessageW(msg: *const MSG) -> LRESULT;
    pub fn PostQuitMessage(code: i32);
    pub fn PostMessageW(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> BOOL;
    pub fn PostThreadMessageW(thread: DWORD, msg: UINT, w: WPARAM, l: LPARAM) -> BOOL;
    pub fn SendMessageW(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT;
    pub fn MsgWaitForMultipleObjects(
        count: DWORD,
        handles: *const HANDLE,
        wait_all: BOOL,
        ms: DWORD,
        mask: DWORD,
    ) -> DWORD;
    pub fn InvalidateRect(hwnd: HWND, rect: *const RECT, erase: BOOL) -> BOOL;
    pub fn GetClientRect(hwnd: HWND, rect: *mut RECT) -> BOOL;
    pub fn GetWindowRect(hwnd: HWND, rect: *mut RECT) -> BOOL;
    pub fn ScreenToClient(hwnd: HWND, pt: *mut POINT) -> BOOL;
    pub fn ClientToScreen(hwnd: HWND, pt: *mut POINT) -> BOOL;
    pub fn MapWindowPoints(from: HWND, to: HWND, pts: *mut POINT, count: UINT) -> i32;
    pub fn RedrawWindow(hwnd: HWND, update: *const RECT, rgn: HRGN, flags: UINT) -> BOOL;
    pub fn AdjustWindowRectEx(rect: *mut RECT, style: DWORD, menu: BOOL, ex_style: DWORD) -> BOOL;
    pub fn SetWindowLongPtrW(hwnd: HWND, index: i32, value: isize) -> isize;
    pub fn GetWindowLongPtrW(hwnd: HWND, index: i32) -> isize;
    pub fn BeginPaint(hwnd: HWND, ps: *mut PAINTSTRUCT) -> HDC;
    pub fn EndPaint(hwnd: HWND, ps: *const PAINTSTRUCT) -> BOOL;
    pub fn FillRect(hdc: HDC, rect: *const RECT, brush: HBRUSH) -> i32;
    pub fn FrameRect(hdc: HDC, rect: *const RECT, brush: HBRUSH) -> i32;
    pub fn GetDC(hwnd: HWND) -> HDC;
    pub fn ReleaseDC(hwnd: HWND, hdc: HDC) -> i32;
    pub fn GetSystemMetrics(index: i32) -> i32;
    pub fn GetSysColor(index: i32) -> DWORD;
    pub fn GetSysColorBrush(index: i32) -> HBRUSH;
    pub fn MessageBoxW(hwnd: HWND, text: *const u16, caption: *const u16, flags: UINT) -> i32;
    pub fn CreateMenu() -> HMENU;
    pub fn CreatePopupMenu() -> HMENU;
    pub fn AppendMenuW(menu: HMENU, flags: UINT, id: usize, text: *const u16) -> BOOL;
    pub fn SetMenuItemInfoW(
        menu: HMENU,
        item: UINT,
        by_position: BOOL,
        info: *const MENUITEMINFOW,
    ) -> BOOL;
    pub fn GetMenuItemCount(menu: HMENU) -> i32;
    pub fn EnableMenuItem(menu: HMENU, item: UINT, flags: UINT) -> i32;
    pub fn CheckMenuItem(menu: HMENU, item: UINT, flags: UINT) -> u32;
    pub fn ShutdownBlockReasonCreate(hwnd: HWND, reason: *const u16) -> BOOL;
    pub fn ShutdownBlockReasonDestroy(hwnd: HWND) -> BOOL;
    pub fn DestroyMenu(menu: HMENU) -> BOOL;
    pub fn SetMenu(hwnd: HWND, menu: HMENU) -> BOOL;
    pub fn GetMenu(hwnd: HWND) -> HMENU;
    pub fn DrawMenuBar(hwnd: HWND) -> BOOL;
    pub fn TrackPopupMenuEx(
        menu: HMENU,
        flags: UINT,
        x: i32,
        y: i32,
        hwnd: HWND,
        params: *const TPMPARAMS,
    ) -> BOOL;
    pub fn SetMenuInfo(menu: HMENU, info: *const MENUINFO) -> BOOL;
    pub fn TrackPopupMenu(
        menu: HMENU,
        flags: UINT,
        x: i32,
        y: i32,
        reserved: i32,
        hwnd: HWND,
        rect: *const RECT,
    ) -> BOOL;
    pub fn GetKeyState(key: i32) -> i16;
    pub fn LoadCursorW(instance: HINSTANCE, name: *const u16) -> HCURSOR;
    pub fn LoadImageW(
        instance: HINSTANCE,
        name: *const u16,
        kind: UINT,
        cx: i32,
        cy: i32,
        flags: UINT,
    ) -> HANDLE;
    pub fn LoadIconW(instance: HINSTANCE, name: *const u16) -> HICON;
    pub fn CreateIconIndirect(info: *const ICONINFO) -> HICON;
    pub fn DestroyIcon(icon: HICON) -> BOOL;
    pub fn RegisterWindowMessageW(name: *const u16) -> UINT;
    pub fn SetForegroundWindow(hwnd: HWND) -> BOOL;
    pub fn SetCursor(cursor: HCURSOR) -> HCURSOR;
    pub fn GetParent(hwnd: HWND) -> HWND;
    pub fn SetCapture(hwnd: HWND) -> HWND;
    pub fn ReleaseCapture() -> BOOL;
    pub fn GetCursorPos(pt: *mut POINT) -> BOOL;
    pub fn CheckMenuRadioItem(
        menu: HMENU,
        first: UINT,
        last: UINT,
        check: UINT,
        flags: UINT,
    ) -> BOOL;
    pub fn SetMenuDefaultItem(menu: HMENU, item: UINT, by_pos: UINT) -> BOOL;
    pub fn UpdateLayeredWindow(
        hwnd: HWND,
        dst: HDC,
        pos: *const POINT,
        size: *const SIZE,
        src: HDC,
        src_pos: *const POINT,
        key: COLORREF,
        blend: *const BLENDFUNCTION,
        flags: DWORD,
    ) -> BOOL;
    pub fn TrackMouseEvent(tme: *mut TRACKMOUSEEVENT) -> BOOL;
    pub fn GetWindowLongW(hwnd: HWND, index: i32) -> i32;
    pub fn WindowFromPoint(pt: POINT) -> HWND;
    pub fn SetScrollInfo(hwnd: HWND, bar: i32, si: *const SCROLLINFO, redraw: BOOL) -> i32;
    pub fn GetScrollInfo(hwnd: HWND, bar: i32, si: *mut SCROLLINFO) -> BOOL;
    pub fn ShowScrollBar(hwnd: HWND, bar: i32, show: BOOL) -> BOOL;
    pub fn EnumDisplayMonitors(
        hdc: HDC,
        clip: *const RECT,
        proc: MONITORENUMPROC,
        data: LPARAM,
    ) -> BOOL;
    pub fn GetMonitorInfoW(monitor: HMONITOR, info: *mut MONITORINFO) -> BOOL;
    pub fn MonitorFromWindow(hwnd: HWND, flags: DWORD) -> HMONITOR;
    pub fn GetWindowPlacement(hwnd: HWND, placement: *mut WINDOWPLACEMENT) -> BOOL;
    pub fn SetWindowPlacement(hwnd: HWND, placement: *const WINDOWPLACEMENT) -> BOOL;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    pub fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: DWORD,
        underline: DWORD,
        strikeout: DWORD,
        charset: DWORD,
        out_precision: DWORD,
        clip_precision: DWORD,
        quality: DWORD,
        pitch_and_family: DWORD,
        face: *const u16,
    ) -> HFONT;
    pub fn DeleteObject(obj: HGDIOBJ) -> BOOL;
    pub fn SelectObject(hdc: HDC, obj: HGDIOBJ) -> HGDIOBJ;
    pub fn GetStockObject(index: i32) -> HGDIOBJ;
    pub fn CreateSolidBrush(color: COLORREF) -> HBRUSH;
    pub fn CreatePen(style: i32, width: i32, color: COLORREF) -> HPEN;
    pub fn MoveToEx(hdc: HDC, x: i32, y: i32, prev: *mut POINT) -> BOOL;
    pub fn LineTo(hdc: HDC, x: i32, y: i32) -> BOOL;
    pub fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    pub fn SetBkColor(hdc: HDC, color: COLORREF) -> COLORREF;
    pub fn SetTextColor(hdc: HDC, color: COLORREF) -> COLORREF;
    pub fn TextOutW(hdc: HDC, x: i32, y: i32, text: *const u16, len: i32) -> BOOL;
    pub fn GetTextExtentPoint32W(hdc: HDC, text: *const u16, len: i32, size: *mut SIZE) -> BOOL;
    pub fn IntersectClipRect(hdc: HDC, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    pub fn SelectClipRgn(hdc: HDC, rgn: HRGN) -> i32;
    pub fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> HRGN;
    pub fn GetDeviceCaps(hdc: HDC, index: i32) -> i32;
    pub fn SaveDC(hdc: HDC) -> i32;
    pub fn RestoreDC(hdc: HDC, saved: i32) -> BOOL;
    pub fn CreateCompatibleDC(hdc: HDC) -> HDC;
    pub fn CreateCompatibleBitmap(hdc: HDC, cx: i32, cy: i32) -> HGDIOBJ;
    pub fn DeleteDC(hdc: HDC) -> BOOL;
    pub fn CreateDIBSection(
        hdc: HDC,
        info: *const BITMAPINFOHEADER,
        usage: UINT,
        bits: *mut *mut c_void,
        section: HANDLE,
        offset: DWORD,
    ) -> HGDIOBJ;
    pub fn CreateBitmap(
        width: i32,
        height: i32,
        planes: UINT,
        bits_per_pixel: UINT,
        bits: *const c_void,
    ) -> HGDIOBJ;
    pub fn BitBlt(
        dst: HDC,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        src: HDC,
        x1: i32,
        y1: i32,
        rop: DWORD,
    ) -> BOOL;
    pub fn GetClipBox(hdc: HDC, rect: *mut RECT) -> i32;
    pub fn GetClipRgn(hdc: HDC, rgn: HRGN) -> i32;
    pub fn GetRandomRgn(hdc: HDC, rgn: HRGN, which: i32) -> i32;
    pub fn OffsetRgn(rgn: HRGN, x: i32, y: i32) -> i32;
    pub fn CreatePatternBrush(bitmap: HGDIOBJ) -> HBRUSH;
    pub fn SetBrushOrgEx(hdc: HDC, x: i32, y: i32, old: *mut POINT) -> BOOL;
    pub fn LPtoDP(hdc: HDC, pts: *mut POINT, count: i32) -> BOOL;
    pub fn SetViewportOrgEx(hdc: HDC, x: i32, y: i32, old: *mut POINT) -> BOOL;
}

// Canvas: paths, alpha blending, text metrics, regions (package A).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TEXTMETRICW {
    pub tmHeight: i32,
    pub tmAscent: i32,
    pub tmDescent: i32,
    pub tmInternalLeading: i32,
    pub tmExternalLeading: i32,
    pub tmAveCharWidth: i32,
    pub tmMaxCharWidth: i32,
    pub tmWeight: i32,
    pub tmOverhang: i32,
    pub tmDigitizedAspectX: i32,
    pub tmDigitizedAspectY: i32,
    pub tmFirstChar: u16,
    pub tmLastChar: u16,
    pub tmDefaultChar: u16,
    pub tmBreakChar: u16,
    pub tmItalic: u8,
    pub tmUnderlined: u8,
    pub tmStruckOut: u8,
    pub tmPitchAndFamily: u8,
    pub tmCharSet: u8,
}

pub const NULL_PEN: i32 = 8;
pub const ALTERNATE: i32 = 1;
pub const WINDING: i32 = 2;
pub const RGN_AND: i32 = 1;
pub const RGN_OR: i32 = 2;
pub const ANTIALIASED_QUALITY: u32 = 4;
pub const CLR_INVALID: u32 = 0xFFFF_FFFF;

#[link(name = "gdi32")]
unsafe extern "system" {
    pub fn GetTextMetricsW(hdc: HDC, tm: *mut TEXTMETRICW) -> BOOL;
    pub fn PolyPolygon(hdc: HDC, pts: *const POINT, counts: *const i32, n: i32) -> BOOL;
    pub fn SetPolyFillMode(hdc: HDC, mode: i32) -> i32;
    pub fn GetPixel(hdc: HDC, x: i32, y: i32) -> COLORREF;
    pub fn CombineRgn(dst: HRGN, a: HRGN, b: HRGN, mode: i32) -> i32;
    pub fn ExtSelectClipRgn(hdc: HDC, rgn: HRGN, mode: i32) -> i32;
    pub fn GdiFlush() -> BOOL;
    pub fn CreateRoundRectRgn(left: i32, top: i32, right: i32, bottom: i32, w: i32, h: i32)
    -> HRGN;
}

pub const SWP_NOOWNERZORDER: u32 = 0x0200;
pub const SWP_HIDEWINDOW: u32 = 0x0080;
pub const SWP_NOCOPYBITS: u32 = 0x0100;
pub const RDW_INVALIDATE: u32 = 0x0001;
pub const RDW_ERASE: u32 = 0x0004;
pub const RDW_ALLCHILDREN: u32 = 0x0080;
pub const RDW_UPDATENOW: u32 = 0x0100;

#[link(name = "user32")]
unsafe extern "system" {
    pub fn BeginDeferWindowPos(n: i32) -> isize;
    pub fn DeferWindowPos(
        info: isize,
        hwnd: HWND,
        after: HWND,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: UINT,
    ) -> isize;
    pub fn EndDeferWindowPos(info: isize) -> BOOL;
}

#[link(name = "msimg32")]
unsafe extern "system" {
    pub fn AlphaBlend(
        dst: HDC,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: HDC,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        f: BLENDFUNCTION,
    ) -> BOOL;
}

/// A COM interface identifier.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GUID(pub u32, pub u16, pub u16, pub [u8; 8]);

pub const CLSCTX_INPROC_SERVER: DWORD = 1;
pub const COINIT_APARTMENTTHREADED: DWORD = 2;

#[link(name = "ole32")]
unsafe extern "system" {
    pub fn CoCreateInstance(
        clsid: *const GUID,
        outer: *mut c_void,
        ctx: DWORD,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> i32;
    pub fn PropVariantClear(pv: *mut c_void) -> i32;
}

/// `GetClipBox`: nothing of the window is to be painted.
pub const NULLREGION: i32 = 1;
/// `GetRandomRgn`: the window's visible region, in screen coordinates.
pub const SYSRGN: i32 = 4;

#[repr(C)]
pub struct BROWSEINFOW {
    pub hwndOwner: HWND,
    pub pidlRoot: *const std::ffi::c_void,
    pub pszDisplayName: *mut u16,
    pub lpszTitle: *const u16,
    pub ulFlags: UINT,
    pub lpfn: *const std::ffi::c_void,
    pub lParam: LPARAM,
    pub iImage: i32,
}

pub const BIF_RETURNONLYFSDIRS: UINT = 0x0001;
pub const BIF_NEWDIALOGSTYLE: UINT = 0x0040;

#[link(name = "shell32")]
unsafe extern "system" {
    pub fn SHBrowseForFolderW(bi: *mut BROWSEINFOW) -> *mut std::ffi::c_void;
    pub fn Shell_NotifyIconW(message: DWORD, data: *mut NOTIFYICONDATAW) -> BOOL;
    pub fn SHGetPathFromIDListW(pidl: *const std::ffi::c_void, path: *mut u16) -> BOOL;
}

#[link(name = "ole32")]
unsafe extern "system" {
    pub fn CoTaskMemFree(p: *mut std::ffi::c_void);
    pub fn CoInitializeEx(reserved: *mut std::ffi::c_void, coinit: DWORD) -> i32;
    pub fn CoUninitialize();
}

/// COM (apartment threaded) for a scope: uninitialized on drop only when
/// this call's `CoInitializeEx` succeeded (`S_OK`/`S_FALSE`, not
/// `RPC_E_CHANGED_MODE`). Declare it before any interface pointer made
/// under it, so they are released first.
pub struct ComInit {
    owned: bool,
    // COM initialization is per thread.
    _thread: std::marker::PhantomData<*mut c_void>,
}

impl ComInit {
    #[allow(clippy::new_without_default)]
    pub fn new() -> ComInit {
        let hr = unsafe { CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED) };
        ComInit {
            owned: hr >= 0,
            _thread: std::marker::PhantomData,
        }
    }

    /// Initializes COM once for the calling thread, for objects it keeps
    /// for its life (the UI thread's cached interfaces).
    pub fn thread() {
        thread_local! {
            static GUARD: ComInit = ComInit::new();
        }
        GUARD.with(|_| ());
    }
}

impl Drop for ComInit {
    fn drop(&mut self) {
        if self.owned {
            unsafe { CoUninitialize() };
        }
    }
}

#[link(name = "comdlg32")]
unsafe extern "system" {
    pub fn GetOpenFileNameW(ofn: *mut OPENFILENAMEW) -> BOOL;
    pub fn GetSaveFileNameW(ofn: *mut OPENFILENAMEW) -> BOOL;
    pub fn ChooseColorW(cc: *mut CHOOSECOLORW) -> BOOL;
    pub fn CommDlgExtendedError() -> DWORD;
}

#[link(name = "comctl32")]
unsafe extern "system" {
    pub fn InitCommonControlsEx(icc: *const INITCOMMONCONTROLSEX) -> BOOL;
    pub fn SetWindowSubclass(hwnd: HWND, proc_: SUBCLASSPROC, id: usize, data: usize) -> BOOL;
    pub fn RemoveWindowSubclass(hwnd: HWND, proc_: SUBCLASSPROC, id: usize) -> BOOL;
    pub fn DefSubclassProc(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT;
}

/// Null-terminated UTF-16.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// UTF-16 without terminator (for `TextOutW`).
pub fn wide_raw(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}
