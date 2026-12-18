//! The Linux (and other Unix) backend: GStreamer's `playbin`, loaded with
//! `dlopen` when the program starts playing, so that programs neither link
//! GStreamer nor need it installed: without it a player reports why.
//!
//! Commands are `gst_element_set_state` and `gst_element_seek_simple`;
//! the end of the stream and errors come from the pipeline's bus, read
//! without blocking (`gst_bus_pop_filtered`) when the control polls.
//!
//! The picture: `playbin` implements `GstVideoOverlay`; when the control
//! hands a native window (an X11 window id) the video is drawn into it at
//! the control's rectangle (`gst_video_overlay_set_window_handle`,
//! `_set_render_rectangle`, from libgstvideo).  The GTK widgetset does not
//! hand one out today, and then the video sink opens a window of its own;
//! sound plays either way.

use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::null_mut;

use libloading::Library;

use super::{BackendEvent, MediaBackend};
use crate::types::Rect;

const NOT_INSTALLED: &str =
    "Video playback needs GStreamer 1.x (libgstreamer-1.0.so.0), which is not installed.";

// `GstState`.
const STATE_NULL: i32 = 1;
const STATE_PAUSED: i32 = 3;
const STATE_PLAYING: i32 = 4;
// `GstFormat`, `GstSeekFlags`, `GstMessageType`.
const FORMAT_TIME: i32 = 3;
const SEEK_FLUSH_KEY_UNIT: i32 = 1 | 4;
const MESSAGE_EOS: u32 = 1;
const MESSAGE_ERROR: u32 = 2;

type Ptr = *mut c_void;

/// The GStreamer functions the backend calls.
struct Api {
    _gst: Library,
    _gobject: Library,
    _glib: Option<Library>,
    video: Option<Library>,
    init_check: unsafe extern "C" fn(*mut i32, *mut c_void, *mut Ptr) -> i32,
    factory_make: unsafe extern "C" fn(*const c_char, *const c_char) -> Ptr,
    set_state: unsafe extern "C" fn(Ptr, i32) -> i32,
    get_bus: unsafe extern "C" fn(Ptr) -> Ptr,
    pop_filtered: unsafe extern "C" fn(Ptr, u32) -> Ptr,
    query_position: unsafe extern "C" fn(Ptr, i32, *mut i64) -> i32,
    query_duration: unsafe extern "C" fn(Ptr, i32, *mut i64) -> i32,
    seek_simple: unsafe extern "C" fn(Ptr, i32, i32, i64) -> i32,
    parse_error: unsafe extern "C" fn(Ptr, *mut Ptr, *mut *mut c_char),
    mini_object_unref: unsafe extern "C" fn(Ptr),
    object_unref: unsafe extern "C" fn(Ptr),
    filename_to_uri: unsafe extern "C" fn(*const c_char, *mut Ptr) -> *mut c_char,
    g_object_set: unsafe extern "C" fn(Ptr, *const c_char, ...),
    g_object_get: unsafe extern "C" fn(Ptr, *const c_char, ...),
    g_free: Option<unsafe extern "C" fn(Ptr)>,
    g_error_free: Option<unsafe extern "C" fn(Ptr)>,
}

impl Api {
    fn load() -> Result<Api, String> {
        unsafe {
            let gst =
                Library::new("libgstreamer-1.0.so.0").map_err(|_| NOT_INSTALLED.to_string())?;
            let gobject =
                Library::new("libgobject-2.0.so.0").map_err(|_| NOT_INSTALLED.to_string())?;
            let glib = Library::new("libglib-2.0.so.0").ok();
            let video = Library::new("libgstvideo-1.0.so.0").ok();
            macro_rules! sym {
                ($lib:expr, $name:literal) => {
                    *$lib
                        .get(concat!($name, "\0").as_bytes())
                        .map_err(|_| format!("GStreamer is missing {}.", $name))?
                };
            }
            let g_free = glib
                .as_ref()
                .and_then(|l| l.get(b"g_free\0").ok().map(|s| *s));
            let g_error_free = glib
                .as_ref()
                .and_then(|l| l.get(b"g_error_free\0").ok().map(|s| *s));
            Ok(Api {
                init_check: sym!(gst, "gst_init_check"),
                factory_make: sym!(gst, "gst_element_factory_make"),
                set_state: sym!(gst, "gst_element_set_state"),
                get_bus: sym!(gst, "gst_element_get_bus"),
                pop_filtered: sym!(gst, "gst_bus_pop_filtered"),
                query_position: sym!(gst, "gst_element_query_position"),
                query_duration: sym!(gst, "gst_element_query_duration"),
                seek_simple: sym!(gst, "gst_element_seek_simple"),
                parse_error: sym!(gst, "gst_message_parse_error"),
                mini_object_unref: sym!(gst, "gst_mini_object_unref"),
                object_unref: sym!(gst, "gst_object_unref"),
                filename_to_uri: sym!(gst, "gst_filename_to_uri"),
                g_object_set: sym!(gobject, "g_object_set"),
                g_object_get: sym!(gobject, "g_object_get"),
                g_free,
                g_error_free,
                _gst: gst,
                _gobject: gobject,
                _glib: glib,
                video,
            })
        }
    }
}

/// The GStreamer backend.
pub(crate) struct GstBackend {
    api: Api,
    playbin: Ptr,
    bus: Ptr,
    playing: bool,
    duration_ms: i64,
    opened: bool,
    events: Vec<BackendEvent>,
    volume: f64,
    muted: bool,
}

impl GstBackend {
    pub(crate) fn new() -> Result<Self, String> {
        let api = Api::load()?;
        let mut err: Ptr = null_mut();
        if unsafe { (api.init_check)(null_mut(), null_mut(), &mut err) } == 0 {
            return Err("GStreamer could not be initialized.".into());
        }
        Ok(GstBackend {
            api,
            playbin: null_mut(),
            bus: null_mut(),
            playing: false,
            duration_ms: 0,
            opened: false,
            events: Vec::new(),
            volume: 1.0,
            muted: false,
        })
    }

    fn release(&mut self) {
        unsafe {
            if !self.playbin.is_null() {
                (self.api.set_state)(self.playbin, STATE_NULL);
                (self.api.object_unref)(self.playbin);
                self.playbin = null_mut();
            }
            if !self.bus.is_null() {
                (self.api.object_unref)(self.bus);
                self.bus = null_mut();
            }
        }
    }

    fn apply(&self) {
        if self.playbin.is_null() {
            return;
        }
        unsafe {
            (self.api.g_object_set)(
                self.playbin,
                c"volume".as_ptr(),
                self.volume,
                null_mut::<c_void>(),
            );
            (self.api.g_object_set)(
                self.playbin,
                c"mute".as_ptr(),
                i32::from(self.muted),
                null_mut::<c_void>(),
            );
        }
    }

    fn query(&self, f: unsafe extern "C" fn(Ptr, i32, *mut i64) -> i32) -> Option<i64> {
        if self.playbin.is_null() {
            return None;
        }
        let mut v = 0i64;
        (unsafe { f(self.playbin, FORMAT_TIME, &mut v) } != 0 && v >= 0).then_some(v / 1_000_000)
    }
}

impl Drop for GstBackend {
    fn drop(&mut self) {
        self.release();
    }
}

impl MediaBackend for GstBackend {
    fn open(&mut self, url: &str) -> Result<(), String> {
        self.release();
        let uri = if url.contains("://") {
            url.to_string()
        } else {
            let c = CString::new(url).map_err(|_| "Bad file name.".to_string())?;
            let mut err: Ptr = null_mut();
            let p = unsafe { (self.api.filename_to_uri)(c.as_ptr(), &mut err) };
            if p.is_null() {
                return Err(format!("The file {url} was not found."));
            }
            let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
            if let Some(free) = self.api.g_free {
                unsafe { free(p.cast()) };
            }
            s
        };
        unsafe {
            self.playbin = (self.api.factory_make)(c"playbin".as_ptr(), null_mut());
            if self.playbin.is_null() {
                return Err("GStreamer has no playbin (gst-plugins-base is not installed).".into());
            }
            let c = CString::new(uri).map_err(|_| "Bad URL.".to_string())?;
            (self.api.g_object_set)(
                self.playbin,
                c"uri".as_ptr(),
                c.as_ptr(),
                null_mut::<c_void>(),
            );
            self.bus = (self.api.get_bus)(self.playbin);
            // Paused: the pipeline prerolls, and then knows the length.
            (self.api.set_state)(self.playbin, STATE_PAUSED);
        }
        self.apply();
        self.playing = false;
        self.opened = false;
        self.duration_ms = 0;
        Ok(())
    }
    fn play(&mut self) {
        if !self.playbin.is_null() {
            unsafe { (self.api.set_state)(self.playbin, STATE_PLAYING) };
            self.playing = true;
        }
    }
    fn pause(&mut self) {
        if !self.playbin.is_null() {
            unsafe { (self.api.set_state)(self.playbin, STATE_PAUSED) };
            self.playing = false;
        }
    }
    fn stop(&mut self) {
        self.pause();
        self.seek(0);
    }
    fn seek(&mut self, ms: i64) {
        if !self.playbin.is_null() {
            unsafe {
                (self.api.seek_simple)(
                    self.playbin,
                    FORMAT_TIME,
                    SEEK_FLUSH_KEY_UNIT,
                    ms.max(0) * 1_000_000,
                )
            };
        }
    }
    fn position(&mut self) -> i64 {
        self.query(self.api.query_position).unwrap_or(0)
    }
    fn duration(&mut self) -> i64 {
        if self.duration_ms == 0 {
            self.duration_ms = self.query(self.api.query_duration).unwrap_or(0);
        }
        self.duration_ms
    }
    fn set_volume(&mut self, volume: f64) {
        self.volume = volume.clamp(0.0, 1.0);
        self.apply();
    }
    fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.apply();
    }
    fn set_video_window(&mut self, parent: Option<usize>, rect: Rect, _clip: Rect, visible: bool) {
        let (Some(xid), Some(video)) = (parent, &self.api.video) else {
            return;
        };
        if self.playbin.is_null() || !visible {
            return;
        }
        unsafe {
            type SetHandle = unsafe extern "C" fn(Ptr, usize);
            type SetRect = unsafe extern "C" fn(Ptr, i32, i32, i32, i32) -> i32;
            if let Ok(f) = video.get::<SetHandle>(b"gst_video_overlay_set_window_handle\0") {
                f(self.playbin, xid);
            }
            if let Ok(f) = video.get::<SetRect>(b"gst_video_overlay_set_render_rectangle\0") {
                f(
                    self.playbin,
                    rect.left,
                    rect.top,
                    rect.width(),
                    rect.height(),
                );
            }
        }
    }
    fn poll(&mut self) -> Vec<BackendEvent> {
        if self.bus.is_null() {
            return std::mem::take(&mut self.events);
        }
        unsafe {
            let msg = (self.api.pop_filtered)(self.bus, MESSAGE_ERROR);
            if !msg.is_null() {
                let mut err: Ptr = null_mut();
                let mut debug: *mut c_char = null_mut();
                (self.api.parse_error)(msg, &mut err, &mut debug);
                // `GError`: domain (u32), code (i32), message.
                let text = if err.is_null() {
                    "GStreamer could not play the file.".to_string()
                } else {
                    let m = *(err as *const u8).add(8).cast::<*const c_char>();
                    if m.is_null() {
                        "GStreamer could not play the file.".into()
                    } else {
                        CStr::from_ptr(m).to_string_lossy().into_owned()
                    }
                };
                if let Some(f) = self.api.g_error_free
                    && !err.is_null()
                {
                    f(err);
                }
                if let Some(f) = self.api.g_free
                    && !debug.is_null()
                {
                    f(debug.cast());
                }
                (self.api.mini_object_unref)(msg);
                self.playing = false;
                self.events.push(BackendEvent::Error(text));
            }
            let msg = (self.api.pop_filtered)(self.bus, MESSAGE_EOS);
            if !msg.is_null() {
                (self.api.mini_object_unref)(msg);
                if self.playing {
                    self.playing = false;
                    self.events.push(BackendEvent::Ended);
                }
            }
        }
        if !self.opened
            && let Some(d) = self.query(self.api.query_duration)
        {
            self.opened = true;
            self.duration_ms = d;
            let mut n_video = 0i32;
            unsafe {
                (self.api.g_object_get)(
                    self.playbin,
                    c"n-video".as_ptr(),
                    &mut n_video as *mut i32,
                    null_mut::<c_void>(),
                )
            };
            self.events.push(BackendEvent::Opened {
                duration_ms: d,
                has_video: n_video > 0,
            });
        }
        std::mem::take(&mut self.events)
    }
    fn close(&mut self) {
        self.release();
        self.playing = false;
        self.opened = false;
        self.events.clear();
    }
}
