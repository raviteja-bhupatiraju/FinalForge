//! The Windows backend: Media Foundation through MFPlay
//! (`IMFPMediaPlayer`).  `mfplay.dll` is loaded at run time, and its COM
//! interfaces are declared by hand (their vtable slots), as the task bar
//! and WIC code are: no dependency, nothing in the link line.
//!
//! The player reports to a callback object (`IMFPMediaPlayerCallback`,
//! also declared by hand) that queues its events; MFPlay calls it from the
//! thread's message loop, and the control reads the queue when it polls
//! (with the position) from the idle cycle while a file plays.  The end is
//! `PLAYBACK_ENDED` (or, should the loop be busy, the player back at
//! "stopped" after it was seen playing); failures become `OnError` with
//! Media Foundation's error code.  The media item is made synchronously (a
//! local file opens at once; a URL can take a moment), so the length and
//! whether there is a picture are known when `open` returns.  MFPlay's
//! session needs a sound device even for a silent picture: without one
//! (a remote session, a server) the player says so in `OnError`.
//!
//! The picture goes into a child window of the form (made on first use,
//! sized in device pixels at the form's DPI, clipped to what the
//! control's parents show, transparent to the mouse so that clicks reach
//! the control).  MFPlay takes its video window when the player is made:
//! a player made before the control had a window (opened while hidden) is
//! made again, at the same position, once it has one.

use std::ffi::c_void;
use std::ptr::null_mut;

use super::{BackendEvent, MediaBackend};
use crate::types::Rect;
use crate::widgetsets::win32::ffi::*;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

type CreatePlayer = unsafe extern "system" fn(
    url: *const u16,
    start: i32,
    options: u32,
    callback: *mut c_void,
    hwnd: HWND,
    out: *mut *mut c_void,
) -> i32;

// `IMFPMediaPlayer` vtable slots (after IUnknown's 0-2).
const PLAY: usize = 3;
const PAUSE: usize = 4;
const STOP: usize = 5;
const SET_POSITION: usize = 7;
const GET_POSITION: usize = 8;
const GET_STATE: usize = 13;
const CREATE_ITEM_FROM_URL: usize = 14;
const SET_MEDIA_ITEM: usize = 16;
const SET_VOLUME: usize = 20;
const SET_MUTE: usize = 24;
const SET_ASPECT_RATIO_MODE: usize = 29;
const UPDATE_VIDEO: usize = 32;
const SHUTDOWN: usize = 38;
// `IMFPMediaItem`.
const ITEM_HAS_VIDEO: usize = 10;
const ITEM_GET_DURATION: usize = 13;
const ITEM_GET_NUMBER_OF_STREAMS: usize = 14;
const ITEM_SET_STREAM_SELECTION: usize = 16;
const ITEM_GET_STREAM_ATTRIBUTE: usize = 17;

/// `MF_MT_MAJOR_TYPE` and `MFMediaType_Video`.
static MT_MAJOR_TYPE: GUID = GUID(
    0x48eb_a18e,
    0xf8c9,
    0x4687,
    [0xbf, 0x11, 0x0a, 0x74, 0xc9, 0xf9, 0x6a, 0x8f],
);
static MEDIA_TYPE_VIDEO: GUID = GUID(
    0x7364_6976,
    0x0000,
    0x0010,
    [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71],
);
/// `MF_E_NO_AUDIO_PLAYBACK_DEVICE`.
const NO_AUDIO_DEVICE: i32 = 0xC00D_36FAu32 as i32;
const VT_CLSID: u16 = 72;
const RELEASE: usize = 2;

// `MFP_MEDIAPLAYER_STATE`.
const STATE_STOPPED: u32 = 1;
const STATE_PLAYING: u32 = 2;

/// `MFP_POSITIONTYPE_100NS` is `GUID_NULL`.
static POSITION_100NS: GUID = GUID(0, 0, 0, [0; 8]);

/// `PROPVARIANT` holding a `VT_I8` or `VT_UI8` (MFPlay gives lengths as
/// unsigned); 24 bytes on 64-bit Windows.
#[repr(C)]
#[derive(Default)]
struct PropVariant {
    vt: u16,
    reserved: [u16; 3],
    value: i64,
    pad: u64,
}

const VT_I8: u16 = 20;
const VT_UI8: u16 = 21;

/// The method in slot `slot` of COM object `obj`.
unsafe fn method(obj: *mut c_void, slot: usize) -> usize {
    unsafe {
        let vtbl = *(obj as *const *const usize);
        *vtbl.add(slot)
    }
}

unsafe fn release(obj: *mut c_void) {
    if !obj.is_null() {
        unsafe {
            let f: unsafe extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(method(obj, RELEASE));
            f(obj);
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

thread_local! {
    static CREATE: std::cell::Cell<Option<Option<CreatePlayer>>> = const { std::cell::Cell::new(None) };
}

/// `MFPCreateMediaPlayer` from `mfplay.dll` (loaded once).
fn create_fn() -> Option<CreatePlayer> {
    CREATE.with(|c| {
        if let Some(f) = c.get() {
            return f;
        }
        let f = unsafe {
            CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED);
            let lib = LoadLibraryExW(wide("mfplay.dll").as_ptr(), null_mut(), 0x800);
            if lib.is_null() {
                None
            } else {
                let p = GetProcAddress(lib, c"MFPCreateMediaPlayer".as_ptr().cast());
                (!p.is_null()).then(|| std::mem::transmute::<*mut c_void, CreatePlayer>(p))
            }
        };
        c.set(Some(f));
        f
    })
}

// ---------------------------------------------------------------------------
// IMFPMediaPlayerCallback
// ---------------------------------------------------------------------------

/// `IID_IMFPMediaPlayerCallback` and `IID_IUnknown`.
static IID_CALLBACK: GUID = GUID(
    0x766c_8ffb,
    0x5fdb,
    0x4fea,
    [0xa2, 0x8d, 0xb9, 0x12, 0x99, 0x6f, 0x51, 0xbd],
);
static IID_UNKNOWN: GUID = GUID(0, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);

// `MFP_EVENT_TYPE`.
const EVENT_PLAY: u32 = 0;
const EVENT_MEDIAITEM_SET: u32 = 6;
const EVENT_ERROR: u32 = 10;
const EVENT_PLAYBACK_ENDED: u32 = 11;

/// `MFP_EVENT_HEADER`.
#[repr(C)]
struct EventHeader {
    event_type: u32,
    hr: i32,
    player: *mut c_void,
    state: u32,
    properties: *mut c_void,
}

#[repr(C)]
struct CallbackVtbl {
    query_interface: unsafe extern "system" fn(*mut Callback, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut Callback) -> u32,
    release: unsafe extern "system" fn(*mut Callback) -> u32,
    on_event: unsafe extern "system" fn(*mut Callback, *const EventHeader),
}

/// The player's events, kept for `poll`: (type, HRESULT).  MFPlay calls it
/// on the thread that made the player, from its message loop.
#[repr(C)]
struct Callback {
    vtbl: *const CallbackVtbl,
    refs: std::sync::atomic::AtomicU32,
    events: std::sync::Mutex<Vec<(u32, i32)>>,
}

static CALLBACK_VTBL: CallbackVtbl = CallbackVtbl {
    query_interface: cb_query_interface,
    add_ref: cb_add_ref,
    release: cb_release,
    on_event: cb_on_event,
};

unsafe extern "system" fn cb_query_interface(
    this: *mut Callback,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> i32 {
    unsafe {
        if *iid == IID_CALLBACK || *iid == IID_UNKNOWN {
            cb_add_ref(this);
            *out = this.cast();
            0
        } else {
            *out = null_mut();
            0x8000_4002u32 as i32 // E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn cb_add_ref(this: *mut Callback) -> u32 {
    unsafe {
        (*this)
            .refs
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel)
            + 1
    }
}

unsafe extern "system" fn cb_release(this: *mut Callback) -> u32 {
    unsafe {
        let n = (*this)
            .refs
            .fetch_sub(1, std::sync::atomic::Ordering::AcqRel)
            - 1;
        if n == 0 {
            drop(Box::from_raw(this));
        }
        n
    }
}

unsafe extern "system" fn cb_on_event(this: *mut Callback, ev: *const EventHeader) {
    unsafe {
        if let (Some(ev), Ok(mut q)) = (ev.as_ref(), (*this).events.lock()) {
            q.push((ev.event_type, ev.hr));
        }
    }
}

fn new_callback() -> *mut Callback {
    Box::into_raw(Box::new(Callback {
        vtbl: &CALLBACK_VTBL,
        refs: std::sync::atomic::AtomicU32::new(1),
        events: std::sync::Mutex::new(Vec::new()),
    }))
}

fn take_callback_events(cb: *mut Callback) -> Vec<(u32, i32)> {
    unsafe {
        (*cb)
            .events
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default()
    }
}

/// `file.mp4` -> an absolute path; URLs stay as they are.
fn resolve(url: &str) -> Result<String, String> {
    if url.contains("://") {
        return Ok(url.to_string());
    }
    let p = std::fs::canonicalize(url).map_err(|_| format!("The file {url} was not found."))?;
    // A share comes back as `\\?\UNC\server\share\..`: `plain_path` gives `\\server\share\..`.
    Ok(crate::utils::plain_path(&p))
}

/// The Media Foundation backend.
pub(crate) struct MfBackend {
    create: CreatePlayer,
    player: *mut c_void,
    /// The callback object the player reports to (one reference ours).
    callback: *mut Callback,
    /// The window the player was made with (null: none).
    player_window: HWND,
    url: String,
    duration_ms: i64,
    has_video: bool,
    events: Vec<BackendEvent>,
    /// Playing was asked for, and whether the player was seen playing since.
    expect_playing: bool,
    seen_playing: bool,
    volume: f32,
    muted: bool,
    stretch: bool,
    /// The media item is set (`MEDIAITEM_SET` came): commands work.
    item_ready: bool,
    window: HWND,
    parent: HWND,
}

impl MfBackend {
    pub(crate) fn new() -> Result<Self, String> {
        let create =
            create_fn().ok_or("Media Foundation (mfplay.dll) is not available on this system.")?;
        Ok(MfBackend {
            create,
            player: null_mut(),
            callback: new_callback(),
            player_window: null_mut(),
            url: String::new(),
            duration_ms: 0,
            has_video: false,
            events: Vec::new(),
            expect_playing: false,
            seen_playing: false,
            volume: 1.0,
            muted: false,
            stretch: false,
            item_ready: false,
            window: null_mut(),
            parent: null_mut(),
        })
    }

    fn call0(&self, slot: usize) -> i32 {
        if self.player.is_null() {
            return -1;
        }
        unsafe {
            let f: unsafe extern "system" fn(*mut c_void) -> i32 =
                std::mem::transmute(method(self.player, slot));
            f(self.player)
        }
    }

    fn state(&self) -> Option<u32> {
        if self.player.is_null() {
            return None;
        }
        let mut s = 0u32;
        let hr = unsafe {
            let f: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32 =
                std::mem::transmute(method(self.player, GET_STATE));
            f(self.player, &mut s)
        };
        (hr >= 0).then_some(s)
    }

    fn apply_settings(&self) {
        if self.player.is_null() {
            return;
        }
        unsafe {
            let vol: unsafe extern "system" fn(*mut c_void, f32) -> i32 =
                std::mem::transmute(method(self.player, SET_VOLUME));
            vol(self.player, self.volume);
            let mute: unsafe extern "system" fn(*mut c_void, i32) -> i32 =
                std::mem::transmute(method(self.player, SET_MUTE));
            mute(self.player, i32::from(self.muted));
            // `MFVideoARMode_None` (stretch) or `_PreservePicture`.
            let ar: unsafe extern "system" fn(*mut c_void, u32) -> i32 =
                std::mem::transmute(method(self.player, SET_ASPECT_RATIO_MODE));
            ar(self.player, if self.stretch { 0 } else { 1 });
        }
    }

    fn shutdown(&mut self) {
        if self.player.is_null() {
            return;
        }
        self.call0(SHUTDOWN);
        if !self.window.is_null() && unsafe { IsWindow(self.window) } != 0 {
            unsafe { SetWindowLongPtrW(self.window, GWLP_USERDATA, 0) };
        }
        unsafe { release(self.player) };
        self.player = null_mut();
        self.player_window = null_mut();
    }

    /// Makes the player for `self.url` with the video window there is.
    fn make_player(&mut self) -> Result<(), String> {
        self.shutdown();
        self.item_ready = false;
        let mut player = null_mut();
        let hr = unsafe {
            (self.create)(
                null_mut(),
                0,
                0,
                self.callback.cast(),
                self.window,
                &mut player,
            )
        };
        if hr < 0 || player.is_null() {
            return Err(format!(
                "Media Foundation could not make a player (error 0x{:08X}).",
                hr as u32
            ));
        }
        self.player = player;
        self.player_window = self.window;
        if !self.window.is_null() {
            unsafe { SetWindowLongPtrW(self.window, GWLP_USERDATA, player as isize) };
        }
        let w = wide(&self.url);
        let mut item: *mut c_void = null_mut();
        let hr = unsafe {
            let f: unsafe extern "system" fn(
                *mut c_void,
                *const u16,
                i32,
                usize,
                *mut *mut c_void,
            ) -> i32 = std::mem::transmute(method(player, CREATE_ITEM_FROM_URL));
            f(player, w.as_ptr(), 1, 0, &mut item)
        };
        if hr < 0 || item.is_null() {
            self.shutdown();
            return Err(format!(
                "{} cannot be played: Media Foundation does not read it (error 0x{:08X}).",
                self.url, hr as u32
            ));
        }
        unsafe {
            let mut pv = PropVariant::default();
            let dur: unsafe extern "system" fn(*mut c_void, *const GUID, *mut PropVariant) -> i32 =
                std::mem::transmute(method(item, ITEM_GET_DURATION));
            let hr = dur(item, &POSITION_100NS, &mut pv);
            self.duration_ms = if hr >= 0 && matches!(pv.vt, VT_I8 | VT_UI8) {
                pv.value / 10_000
            } else {
                0
            };
            let (mut has, mut selected) = (0i32, 0i32);
            let hv: unsafe extern "system" fn(*mut c_void, *mut i32, *mut i32) -> i32 =
                std::mem::transmute(method(item, ITEM_HAS_VIDEO));
            self.has_video = hv(item, &mut has, &mut selected) >= 0 && has != 0 && selected != 0;
            // Without a window the video renderer cannot be made, and the
            // whole file would fail: its picture streams are left out (the
            // sound plays), until the player is made again with a window.
            if self.window.is_null() && self.has_video {
                deselect(item, &MEDIA_TYPE_VIDEO);
            }
            let set: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32 =
                std::mem::transmute(method(player, SET_MEDIA_ITEM));
            let hr = set(player, item);
            release(item);
            if hr < 0 {
                self.shutdown();
                return Err(format!(
                    "{} cannot be played (error 0x{:08X}).",
                    self.url, hr as u32
                ));
            }
        }
        self.apply_settings();
        Ok(())
    }

    fn destroy_window(&mut self) {
        if !self.window.is_null() {
            if unsafe { IsWindow(self.window) } != 0 {
                unsafe { DestroyWindow(self.window) };
            }
            self.window = null_mut();
        }
    }
}

impl Drop for MfBackend {
    fn drop(&mut self) {
        self.shutdown();
        self.destroy_window();
        unsafe { cb_release(self.callback) };
    }
}

impl MediaBackend for MfBackend {
    fn open(&mut self, url: &str) -> Result<(), String> {
        self.url = resolve(url)?;
        self.expect_playing = false;
        self.seen_playing = false;
        self.make_player()?;
        self.events.push(BackendEvent::Opened {
            duration_ms: self.duration_ms,
            has_video: self.has_video,
        });
        Ok(())
    }
    fn play(&mut self) {
        self.expect_playing = true;
        self.seen_playing = false;
        // Until the media item is set, play is asked for when it is.
        if self.item_ready {
            self.call0(PLAY);
        }
    }
    fn pause(&mut self) {
        self.call0(PAUSE);
        self.expect_playing = false;
    }
    fn stop(&mut self) {
        self.call0(STOP);
        self.expect_playing = false;
    }
    fn seek(&mut self, ms: i64) {
        if self.player.is_null() {
            return;
        }
        let pv = PropVariant {
            vt: VT_I8,
            value: ms.max(0) * 10_000,
            ..Default::default()
        };
        unsafe {
            let f: unsafe extern "system" fn(*mut c_void, *const GUID, *const PropVariant) -> i32 =
                std::mem::transmute(method(self.player, SET_POSITION));
            f(self.player, &POSITION_100NS, &pv);
        }
    }
    fn position(&mut self) -> i64 {
        if self.player.is_null() {
            return 0;
        }
        let mut pv = PropVariant::default();
        let hr = unsafe {
            let f: unsafe extern "system" fn(*mut c_void, *const GUID, *mut PropVariant) -> i32 =
                std::mem::transmute(method(self.player, GET_POSITION));
            f(self.player, &POSITION_100NS, &mut pv)
        };
        if hr >= 0 && matches!(pv.vt, VT_I8 | VT_UI8) {
            pv.value / 10_000
        } else {
            0
        }
    }
    fn duration(&mut self) -> i64 {
        self.duration_ms
    }
    fn set_volume(&mut self, volume: f64) {
        self.volume = volume.clamp(0.0, 1.0) as f32;
        self.apply_settings();
    }
    fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.apply_settings();
    }
    fn set_stretch(&mut self, stretch: bool) {
        self.stretch = stretch;
        self.apply_settings();
    }
    fn set_video_window(&mut self, parent: Option<usize>, rect: Rect, clip: Rect, visible: bool) {
        let parent = parent.map_or(null_mut(), |p| p as HWND);
        if parent.is_null() || unsafe { IsWindow(parent) } == 0 {
            if !self.window.is_null() {
                unsafe { ShowWindow(self.window, SW_HIDE) };
            }
            return;
        }
        if parent != self.parent {
            // A new form window: a new child (and a player that draws into it).
            let was_used = !self.window.is_null() && self.player_window == self.window;
            if was_used {
                self.shutdown();
            }
            self.destroy_window();
            self.parent = parent;
        }
        if self.window.is_null() {
            self.window = make_video_window(parent);
            if self.window.is_null() {
                return;
            }
        }
        let dpi = unsafe { GetDpiForWindow(parent) }.max(96) as i32;
        let dev = |v: i32| (i64::from(v) * i64::from(dpi) / 96) as i32;
        let (x, y, w, h) = (
            dev(rect.left),
            dev(rect.top),
            dev(rect.width()).max(1),
            dev(rect.height()).max(1),
        );
        unsafe {
            SetWindowPos(
                self.window,
                HWND_TOP,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE
                    | if visible {
                        SWP_SHOWWINDOW
                    } else {
                        SWP_HIDEWINDOW
                    },
            );
            if visible && clip != rect && !clip.is_empty() {
                let rgn = CreateRectRgn(
                    dev(clip.left - rect.left),
                    dev(clip.top - rect.top),
                    dev(clip.right - rect.left),
                    dev(clip.bottom - rect.top),
                );
                SetWindowRgn(self.window, rgn, 1);
            } else {
                SetWindowRgn(self.window, null_mut(), 1);
            }
        }
        // A player made before there was a window: made again with it,
        // where it was.
        if !self.player.is_null() && self.player_window.is_null() && self.has_video && visible {
            let (pos, playing) = (self.position(), self.expect_playing);
            if self.make_player().is_ok() {
                self.seek(pos);
                if playing {
                    self.play();
                }
            } else {
                self.events.push(BackendEvent::Error(format!(
                    "{} cannot be shown.",
                    self.url
                )));
            }
        }
        self.call0(UPDATE_VIDEO);
    }
    fn poll(&mut self) -> Vec<BackendEvent> {
        for (kind, hr) in take_callback_events(self.callback) {
            match kind {
                EVENT_PLAYBACK_ENDED if self.expect_playing => {
                    self.expect_playing = false;
                    self.events.push(BackendEvent::Ended);
                }
                EVENT_PLAY if hr >= 0 => self.seen_playing = true,
                EVENT_MEDIAITEM_SET if hr == NO_AUDIO_DEVICE => {
                    self.expect_playing = false;
                    self.events.push(BackendEvent::Error(
                        "There is no sound device: Media Foundation plays nothing without one."
                            .into(),
                    ));
                }
                EVENT_MEDIAITEM_SET if hr >= 0 => {
                    self.item_ready = true;
                    self.apply_settings();
                    if self.expect_playing {
                        self.call0(PLAY);
                    }
                }
                EVENT_ERROR | EVENT_MEDIAITEM_SET | EVENT_PLAY if hr < 0 => {
                    self.expect_playing = false;
                    self.events.push(BackendEvent::Error(format!(
                        "{} cannot be played (Media Foundation error 0x{:08X}).",
                        self.url, hr as u32
                    )));
                }
                _ => {}
            }
        }
        // Without the message loop's callbacks (a busy UI thread): the
        // player back at "stopped" after it was seen playing is the end.
        if self.expect_playing {
            match self.state() {
                Some(STATE_PLAYING) => self.seen_playing = true,
                Some(STATE_STOPPED) if self.seen_playing => {
                    self.expect_playing = false;
                    self.events.push(BackendEvent::Ended);
                }
                _ => {}
            }
        }
        std::mem::take(&mut self.events)
    }
    fn close(&mut self) {
        self.shutdown();
        self.destroy_window();
        self.parent = null_mut();
        self.expect_playing = false;
        self.duration_ms = 0;
        self.has_video = false;
        self.events.clear();
    }
}

/// Leaves the streams of major type `major` of media item `item` out.
unsafe fn deselect(item: *mut c_void, major: &GUID) {
    unsafe {
        let count: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32 =
            std::mem::transmute(method(item, ITEM_GET_NUMBER_OF_STREAMS));
        let attr: unsafe extern "system" fn(
            *mut c_void,
            u32,
            *const GUID,
            *mut PropVariant,
        ) -> i32 = std::mem::transmute(method(item, ITEM_GET_STREAM_ATTRIBUTE));
        let select: unsafe extern "system" fn(*mut c_void, u32, i32) -> i32 =
            std::mem::transmute(method(item, ITEM_SET_STREAM_SELECTION));
        let mut n = 0u32;
        if count(item, &mut n) < 0 {
            return;
        }
        for i in 0..n {
            let mut pv = PropVariant::default();
            if attr(item, i, &MT_MAJOR_TYPE, &mut pv) >= 0 {
                let hit =
                    pv.vt == VT_CLSID && pv.value != 0 && *(pv.value as *const GUID) == *major;
                PropVariantClear((&mut pv as *mut PropVariant).cast());
                if hit {
                    select(item, i, 0);
                }
            }
        }
    }
}

/// The child window the picture is drawn into: black until the first
/// frame, transparent to the mouse.
fn make_video_window(parent: HWND) -> HWND {
    static CLASS: std::sync::Once = std::sync::Once::new();
    let name = wide("CclMediaVideo");
    unsafe {
        let instance = GetModuleHandleW(null_mut());
        CLASS.call_once(|| {
            let cls = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(video_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: instance,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null_mut(),
                lpszClassName: name.as_ptr(),
                hIconSm: null_mut(),
            };
            RegisterClassExW(&cls);
        });
        CreateWindowExW(
            0,
            name.as_ptr(),
            null_mut(),
            WS_CHILD | WS_CLIPSIBLINGS,
            0,
            0,
            1,
            1,
            parent,
            null_mut(),
            instance,
            null_mut(),
        )
    }
}

unsafe extern "system" fn video_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    crate::fault::callback(
        || unsafe { DefWindowProcW(hwnd, msg, w, l) },
        || unsafe { video_proc_inner(hwnd, msg, w, l) },
    )
}

unsafe fn video_proc_inner(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NCHITTEST => HTTRANSPARENT,
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                let player = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut c_void;
                // Black behind the picture (letterbox bars, before the
                // first frame); the player draws the frame.
                FillRect(dc, &ps.rcPaint, GetStockObject(4) as _);
                EndPaint(hwnd, &ps);
                if !player.is_null() {
                    let f: unsafe extern "system" fn(*mut c_void) -> i32 =
                        std::mem::transmute(method(player, UPDATE_VIDEO));
                    f(player);
                }
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn propvariant_is_24_bytes_on_64_bit() {
        if cfg!(target_pointer_width = "64") {
            assert_eq!(std::mem::size_of::<super::PropVariant>(), 24);
        }
    }
}
