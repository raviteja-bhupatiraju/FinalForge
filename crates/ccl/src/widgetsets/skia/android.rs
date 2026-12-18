//! The Android host: a NativeActivity (`android-activity`) whose window gets the pixels, with
//! touch, keys and the soft keyboard.  An application is a `cdylib` with an `android_main`
//! (see the Android templates).

use std::ffi::{CString, c_char, c_int};
use std::sync::Arc;
use std::time::Duration;

use android_activity::input::{InputEvent as AInput, KeyAction, Keycode, MotionAction, Source};
use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent};
use skia_safe as sk;

use super::host::*;
use crate::types::{MouseButton, ShiftKey, ShiftState, VirtualKey};

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    fn __system_property_get(name: *const c_char, value: *mut c_char) -> c_int;
}

/// Writes a line to logcat (`I`nfo).
pub fn log(tag: &str, text: &str) {
    if let (Ok(t), Ok(m)) = (CString::new(tag), CString::new(text)) {
        unsafe { __android_log_write(4, t.as_ptr(), m.as_ptr()) };
    }
}

/// Sends what the program prints to standard output and error to logcat (tag `tag`), and panic messages with it.
pub fn redirect_stdio_to_logcat(tag: &'static str) {
    unsafe {
        let mut fds = [0 as c_int; 2];
        if libc::pipe(fds.as_mut_ptr()) != 0 {
            return;
        }
        libc::dup2(fds[1], 1);
        libc::dup2(fds[1], 2);
        let read_fd = fds[0];
        std::thread::spawn(move || {
            // A line without a newline is sent in pieces of this size.
            const MAX_LINE: usize = 4096;
            let mut buf = [0u8; 2048];
            let mut line = Vec::new();
            loop {
                let n = libc::read(read_fd, buf.as_mut_ptr().cast(), buf.len());
                if n < 0
                    && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted
                {
                    continue;
                }
                if n <= 0 {
                    break;
                }
                for &b in &buf[..n as usize] {
                    if b == b'\n' {
                        log(tag, &String::from_utf8_lossy(&line));
                        line.clear();
                    } else {
                        line.push(b);
                        if line.len() >= MAX_LINE {
                            log(tag, &String::from_utf8_lossy(&line));
                            line.clear();
                        }
                    }
                }
            }
            if !line.is_empty() {
                log(tag, &String::from_utf8_lossy(&line));
            }
        });
    }
    std::panic::set_hook(Box::new(move |info| log(tag, &format!("panic: {info}"))));
}

/// The Android host.
pub struct AndroidHost {
    app: AndroidApp,
    size: (i32, i32),
    scale: f32,
    insets: Insets,
    window_ready: bool,
    created: bool,
    visible: bool,
    back_intercept: bool,
    pointer_down: bool,
    last_ptr: (f32, f32),
    pending: Vec<HostEvent>,
    touched: bool,
    /// The Java input method bridge, when the APK has the helper class.
    ime: Option<super::android_ime::Ime>,
    field: TextField,
    /// Calls into the Java helper (system bars, pickers); none without a JNI environment.
    sys: Option<super::android_sys::Sys>,
    /// The system bars are drawn over the window (the activity is a `CclActivity`).
    edge: bool,
    /// The soft keyboard's height, pixels.
    kb: i32,
    settings: Option<super::android_sys::Settings>,
    last_poll: std::time::Instant,
    frame_log: bool,
}

impl AndroidHost {
    /// Waits (briefly) for the activity's window so that the screen size is known.
    pub fn new(app: AndroidApp) -> Self {
        let mut h = AndroidHost {
            app,
            size: (360, 640),
            scale: 1.0,
            insets: Insets::default(),
            window_ready: false,
            created: false,
            visible: true,
            back_intercept: false,
            pointer_down: false,
            last_ptr: (0.0, 0.0),
            pending: Vec::new(),
            touched: false,
            ime: None,
            field: TextField::default(),
            sys: None,
            edge: false,
            kb: 0,
            settings: None,
            last_poll: std::time::Instant::now(),
            frame_log: false,
        };
        h.sys = super::android_sys::Sys::new(&h.app);
        h.edge = h.sys.as_ref().is_some_and(|s| s.helper);
        h.settings = h.sys.as_ref().and_then(|s| s.settings());
        h.frame_log = system_property("debug.ccl.frames").is_some_and(|v| v == "1");
        h.app
            .enable_motion_axis(android_activity::input::Axis::Vscroll);
        h.app
            .enable_motion_axis(android_activity::input::Axis::Hscroll);
        let started = std::time::Instant::now();
        while !h.window_ready && started.elapsed() < Duration::from_secs(10) {
            let mut out = Vec::new();
            h.pump(Some(Duration::from_millis(100)), &mut out);
            h.pending.append(&mut out);
        }
        h.refresh_geometry();
        h.ime = super::android_ime::Ime::start(&h.app);
        log(
            "ccl",
            if h.ime.is_some() {
                "input method bridge on"
            } else {
                "input method bridge off (no CclInput in the APK: key events only)"
            },
        );
        h
    }

    fn refresh_geometry(&mut self) {
        if let Some(w) = self.app.native_window() {
            // The window starts as RGB565 on some devices; Skia draws RGBA.
            let _ = w.set_buffers_geometry(
                0,
                0,
                Some(ndk::hardware_buffer_format::HardwareBufferFormat::R8G8B8A8_UNORM),
            );
            self.size = (w.width(), w.height());
            self.window_ready = true;
        }
        if let Some(d) = self.app.config().density()
            && d > 0
            && d < 0xFFFE
        {
            self.scale = d as f32 / 160.0;
        }
        let r = self.app.content_rect();
        let (w, h) = self.size;
        if self.edge {
            self.refresh_surroundings();
        } else if r.right > r.left && r.bottom > r.top {
            // A rect that is empty or all zero means "no information".
            self.insets = Insets {
                left: r.left.clamp(0, w),
                top: r.top.clamp(0, h),
                right: (w - r.right).clamp(0, w),
                bottom: (h - r.bottom).clamp(0, h),
            };
        }
    }

    /// Reads the system bars, cutouts and keyboard from the activity's window insets.
    fn refresh_surroundings(&mut self) {
        if let Some(s) = self.sys.as_ref().and_then(|s| s.surroundings()) {
            self.insets = s.insets;
            self.kb = s.ime;
        }
    }

    /// Looks at the system settings (dark mode, text size, direction) and reports what changed.
    fn refresh_settings(&mut self, out: &mut Vec<HostEvent>) {
        let Some(now) = self.sys.as_ref().and_then(|s| s.settings()) else {
            return;
        };
        log(
            "ccl",
            &format!("system settings {:?} (before {:?})", now, self.settings),
        );
        if let Some(old) = self.settings {
            if old.night != now.night {
                out.push(HostEvent::Setting("Theme".into()));
            }
            if (old.font_scale - now.font_scale).abs() > 0.001 {
                out.push(HostEvent::Setting("FontScale".into()));
            }
            if old.rtl != now.rtl {
                out.push(HostEvent::Setting("Locale".into()));
            }
        }
        self.settings = Some(now);
    }

    fn key_text(&self, key: &android_activity::input::KeyEvent<'_>, shift: bool) -> Option<String> {
        use android_activity::input::KeyMapChar;
        if key.device_id() > 0
            && let Ok(map) = self.app.device_key_character_map(key.device_id())
            && let Ok(KeyMapChar::Unicode(c)) = map.get(key.key_code(), key.meta_state())
        {
            return Some(c.to_string());
        }
        let code: u32 = key.key_code().into();
        let c = match code {
            29..=54 => {
                let c = (b'a' + (code - 29) as u8) as char;
                if shift { c.to_ascii_uppercase() } else { c }
            }
            7..=16 => {
                let d = (b'0' + (code - 7) as u8) as char;
                if shift {
                    b")!@#$%^&*("
                        .get((code - 7) as usize)
                        .map(|b| *b as char)
                        .unwrap_or(d)
                } else {
                    d
                }
            }
            62 => ' ',
            55 => {
                if shift {
                    '<'
                } else {
                    ','
                }
            }
            56 => {
                if shift {
                    '>'
                } else {
                    '.'
                }
            }
            69 => {
                if shift {
                    '_'
                } else {
                    '-'
                }
            }
            70 => {
                if shift {
                    '+'
                } else {
                    '='
                }
            }
            71 => {
                if shift {
                    '{'
                } else {
                    '['
                }
            }
            72 => {
                if shift {
                    '}'
                } else {
                    ']'
                }
            }
            73 => {
                if shift {
                    '|'
                } else {
                    '\\'
                }
            }
            74 => {
                if shift {
                    ':'
                } else {
                    ';'
                }
            }
            75 => {
                if shift {
                    '"'
                } else {
                    '\''
                }
            }
            76 => {
                if shift {
                    '?'
                } else {
                    '/'
                }
            }
            68 => {
                if shift {
                    '~'
                } else {
                    '`'
                }
            }
            _ => return None,
        };
        Some(c.to_string())
    }

    fn drain_input(&mut self, out: &mut Vec<HostEvent>) {
        let Ok(mut it) = self.app.input_events_iter() else {
            return;
        };
        let app = self.app.clone();
        let mut events: Vec<HostEvent> = Vec::new();
        let intercept = self.back_intercept;
        let mut pointer_down = self.pointer_down;
        let mut touched_now = false;
        let mut last = self.last_ptr;
        let host_ref: &AndroidHost = self;
        loop {
            let more = it.next(|ev| match ev {
                AInput::MotionEvent(m) => {
                    let touch = !matches!(m.source(), Source::Mouse);
                    let idx = m.pointer_index();
                    if idx != 0
                        && !matches!(
                            m.action(),
                            MotionAction::PointerUp | MotionAction::PointerDown
                        )
                        && m.pointer_count() > 1
                    {
                        // Extra fingers are ignored; the first one keeps the gesture.
                    }
                    events.push(HostEvent::EventTime {
                        ms: (m.event_time() / 1_000_000) as u64,
                    });
                    let p = m.pointer_at_index(0);
                    let (x, y) = (p.x(), p.y());
                    match m.action() {
                        MotionAction::Down => {
                            touched_now = true;
                            pointer_down = true;
                            last = (x, y);
                            events.push(HostEvent::PointerDown {
                                win: 0,
                                x,
                                y,
                                button: MouseButton::Left,
                                touch,
                            });
                        }
                        MotionAction::Move => {
                            last = (x, y);
                            events.push(HostEvent::PointerMove {
                                win: 0,
                                x,
                                y,
                                touch,
                            });
                        }
                        MotionAction::Up | MotionAction::Cancel => {
                            if pointer_down {
                                events.push(HostEvent::PointerUp {
                                    win: 0,
                                    x,
                                    y,
                                    button: MouseButton::Left,
                                    touch,
                                });
                            }
                            pointer_down = false;
                        }
                        MotionAction::PointerDown | MotionAction::PointerUp => {
                            // A second finger: the gesture of the first is dropped (no pinch or two-finger scroll).
                            let q = m.pointer_at_index(idx);
                            let kind = m.action();
                            if kind == MotionAction::PointerDown {
                                events.push(HostEvent::PointerDown {
                                    win: 0,
                                    x: q.x(),
                                    y: q.y(),
                                    button: MouseButton::Left,
                                    touch,
                                });
                            } else {
                                events.push(HostEvent::PointerUp {
                                    win: 0,
                                    x: q.x(),
                                    y: q.y(),
                                    button: MouseButton::Left,
                                    touch,
                                });
                            }
                        }
                        MotionAction::HoverMove | MotionAction::HoverEnter => {
                            last = (x, y);
                            events.push(HostEvent::PointerMove {
                                win: 0,
                                x,
                                y,
                                touch: false,
                            });
                        }
                        MotionAction::Scroll => {
                            let dy = p.axis_value(android_activity::input::Axis::Vscroll);
                            let dx = p.axis_value(android_activity::input::Axis::Hscroll);
                            events.push(HostEvent::Wheel {
                                win: 0,
                                x,
                                y,
                                dx,
                                dy,
                            });
                        }
                        _ => {}
                    }
                    InputStatus::Handled
                }
                AInput::KeyEvent(k) => {
                    let down = k.action() == KeyAction::Down;
                    if k.action() != KeyAction::Down && k.action() != KeyAction::Up {
                        return InputStatus::Unhandled;
                    }
                    let meta = k.meta_state();
                    let mut shift = ShiftState::empty();
                    if meta.shift_on() {
                        shift.include(ShiftKey::Shift);
                    }
                    if meta.ctrl_on() {
                        shift.include(ShiftKey::Ctrl);
                    }
                    if meta.alt_on() {
                        shift.include(ShiftKey::Alt);
                    }
                    if k.key_code() == Keycode::Back {
                        // Back is the app's: a dialog or popup closes, a pushed form closes, the app's own
                        // navigation steps back, and only then the app ends (the widgetset decides).
                        if down {
                            events.push(HostEvent::Back);
                        }
                        let _ = intercept;
                        return InputStatus::Handled;
                    }
                    let vk = vk_of(k.key_code());
                    let text = if down {
                        host_ref.key_text(k, meta.shift_on() ^ meta.caps_lock_on())
                    } else {
                        None
                    };
                    if vk.is_none() && text.is_none() {
                        return InputStatus::Unhandled;
                    }
                    let _ = &app;
                    events.push(HostEvent::Key {
                        key: vk.unwrap_or(VirtualKey(0)),
                        down,
                        shift,
                        text,
                    });
                    InputStatus::Handled
                }
                _ => InputStatus::Unhandled,
            });
            if !more {
                break;
            }
        }
        drop(it);
        self.pointer_down = pointer_down;
        self.touched |= touched_now;
        self.last_ptr = last;
        out.append(&mut events);
    }
}

impl AndroidHost {
    /// Runs `f` with a JNI environment on this thread and the activity (the `Context` of the system services).
    fn with_activity<R>(
        &self,
        f: impl FnOnce(&mut jni::Env, &jni::objects::JObject) -> jni::errors::Result<R>,
    ) -> Option<R> {
        let vm = unsafe { jni::JavaVM::from_raw(self.app.vm_as_ptr().cast()) };
        vm.attach_current_thread(|env| {
            let activity =
                unsafe { jni::objects::JObject::from_raw(env, self.app.activity_as_ptr().cast()) };
            f(env, &activity)
        })
        .ok()
    }
}

impl AndroidHost {
    /// Copies the frame (or the damaged part of it) into the window's buffer.  With a damage rectangle the
    /// system keeps the rest of the previous frame (it copies it into the new buffer for us).
    fn blit(
        &mut self,
        pixels: &[u8],
        width: i32,
        height: i32,
        row_bytes: usize,
        damage: Option<(i32, i32, i32, i32)>,
    ) {
        let Some(win) = self.app.native_window() else {
            return;
        };
        // The buffer is the window's size: a stale frame of another size waits for the resize.
        if (win.width(), win.height()) != (width, height) {
            return;
        }
        let mut dirty = damage.map(|(l, t, r, b)| ndk::native_window::Rect {
            left: l,
            top: t,
            right: r,
            bottom: b,
        });
        let Ok(mut guard) = win.lock(dirty.as_mut()) else {
            return;
        };
        let (gw, gh, stride) = (guard.width(), guard.height(), guard.stride());
        let bpp = match guard.format() {
            ndk::hardware_buffer_format::HardwareBufferFormat::R8G8B8A8_UNORM
            | ndk::hardware_buffer_format::HardwareBufferFormat::R8G8B8X8_UNORM => 4,
            f => {
                log("ccl", &format!("unsupported window format {f:?}"));
                return;
            }
        };
        // The system may have enlarged the area to redraw.
        let (l, t, r, b) = match dirty {
            Some(d) => (
                d.left.max(0) as usize,
                d.top.max(0) as usize,
                (d.right.max(0) as usize).min(gw).min(width as usize),
                (d.bottom.max(0) as usize).min(gh).min(height as usize),
            ),
            None => (0, 0, (width as usize).min(gw), (height as usize).min(gh)),
        };
        if r <= l || b <= t {
            return;
        }
        let row = (r - l) * bpp;
        if let Some(dst) = guard.bytes() {
            for y in t..b {
                let (s0, d0) = (y * row_bytes + l * bpp, (y * stride + l) * bpp);
                if s0 + row > pixels.len() || d0 + row > dst.len() {
                    break;
                }
                let src = &pixels[s0..s0 + row];
                // (The destination is uninitialized memory by type; the bytes are written, not read.)
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        src.as_ptr(),
                        dst[d0..d0 + row].as_mut_ptr().cast::<u8>(),
                        row,
                    )
                };
            }
        }
        drop(guard);
    }
}

impl Host for AndroidHost {
    fn name(&self) -> &'static str {
        "android"
    }
    fn multi_window(&self) -> bool {
        false
    }
    fn color_type(&self) -> sk::ColorType {
        sk::ColorType::RGBA8888
    }
    fn screen(&self) -> HostScreen {
        HostScreen {
            width: self.size.0,
            height: self.size.1,
            scale: self.scale,
        }
    }
    fn create_window(&mut self, _spec: &WindowSpec) -> Option<WinId> {
        if self.created {
            return Some(0);
        }
        self.created = true;
        Some(0)
    }
    fn destroy_window(&mut self, _win: WinId) {}
    fn window_size(&self, _win: WinId) -> (i32, i32) {
        self.size
    }
    fn window_scale(&self, _win: WinId) -> f32 {
        self.scale
    }
    fn insets(&self, _win: WinId) -> Insets {
        self.insets
    }
    fn present(&mut self, _win: WinId, pixels: &[u8], width: i32, height: i32, row_bytes: usize) {
        self.blit(pixels, width, height, row_bytes, None);
    }
    fn present_region(
        &mut self,
        _win: WinId,
        pixels: &[u8],
        width: i32,
        height: i32,
        row_bytes: usize,
        damage: (i32, i32, i32, i32),
    ) {
        self.blit(pixels, width, height, row_bytes, Some(damage));
    }
    fn pump(&mut self, timeout: Option<Duration>, out: &mut Vec<HostEvent>) {
        out.append(&mut self.pending);
        let mut flags: Vec<&'static str> = Vec::new();
        self.app.poll_events(timeout, |ev| {
            if let PollEvent::Main(m) = ev {
                flags.push(match m {
                    MainEvent::InputAvailable => "input",
                    MainEvent::InitWindow { .. } => "init",
                    MainEvent::TerminateWindow { .. } => "term",
                    MainEvent::WindowResized { .. } => "resize",
                    MainEvent::RedrawNeeded { .. } => "redraw",
                    MainEvent::ContentRectChanged { .. } => "content",
                    MainEvent::ConfigChanged { .. } => "config",
                    MainEvent::GainedFocus => "focus",
                    MainEvent::LostFocus => "blur",
                    MainEvent::Pause | MainEvent::Stop => "hide",
                    MainEvent::Resume { .. } | MainEvent::Start => "show",
                    MainEvent::Destroy => "destroy",
                    _ => "",
                });
            }
        });
        let before = (self.size, self.insets, self.scale, self.kb);
        let mut redraw = false;
        // The keyboard and the bars change without an event of the activity glue: look now and then.
        if self.edge && self.last_poll.elapsed() >= Duration::from_millis(60) {
            self.last_poll = std::time::Instant::now();
            self.refresh_surroundings();
        }
        for f in flags {
            match f {
                "input" => {}
                "init" | "resize" | "content" => {
                    self.refresh_geometry();
                    redraw = true;
                }
                "config" => {
                    self.refresh_geometry();
                    self.refresh_settings(out);
                    redraw = true;
                }
                "redraw" => redraw = true,
                "term" => {
                    self.window_ready = false;
                }
                "focus" => out.push(HostEvent::Focus {
                    win: 0,
                    focused: true,
                }),
                "blur" => out.push(HostEvent::Focus {
                    win: 0,
                    focused: false,
                }),
                "hide" => {
                    if self.visible {
                        self.visible = false;
                        out.push(HostEvent::Visibility { visible: false });
                    }
                }
                "show" => {
                    if !self.visible {
                        self.visible = true;
                        out.push(HostEvent::Visibility { visible: true });
                    }
                }
                "destroy" => out.push(HostEvent::Quit),
                _ => {}
            }
        }
        // Input is always drained: the event arrives once per batch.
        self.drain_input(out);
        if let Some(ime) = &self.ime {
            for ev in ime
                .events
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .drain(..)
            {
                match ev {
                    HostEvent::ImeKey { code, meta } => {
                        if let Some(k) = vk_of_code(code) {
                            let mut shift = ShiftState::empty();
                            if meta & 1 != 0 {
                                shift.include(ShiftKey::Shift);
                            }
                            if meta & 2 != 0 {
                                shift.include(ShiftKey::Ctrl);
                            }
                            if meta & 4 != 0 {
                                shift.include(ShiftKey::Alt);
                            }
                            out.push(HostEvent::Key {
                                key: k,
                                down: true,
                                shift,
                                text: None,
                            });
                            out.push(HostEvent::Key {
                                key: k,
                                down: false,
                                shift,
                                text: None,
                            });
                        }
                    }
                    other => out.push(other),
                }
            }
        }
        let after = (self.size, self.insets, self.scale, self.kb);
        if before.0 != after.0 {
            out.push(HostEvent::Resized {
                win: 0,
                width: after.0.0,
                height: after.0.1,
            });
        }
        if before.2 != after.2 {
            out.push(HostEvent::ScaleChanged {
                win: 0,
                scale: after.2,
            });
        }
        if before.1 != after.1 || before.3 != after.3 {
            out.push(HostEvent::Insets {
                win: 0,
                insets: after.1,
            });
        }
        if redraw {
            out.push(HostEvent::Redraw { win: 0 });
        }
    }
    fn waker(&self) -> Option<Arc<dyn Fn() + Send + Sync>> {
        let w = self.app.create_waker();
        Some(Arc::new(move || w.wake()))
    }
    fn text_input(&mut self, on: bool) {
        // The first focus (the form's first control at start-up) is not the user's: no keyboard until they touch the screen.
        if on && !self.touched {
            return;
        }
        if let Some(ime) = &self.ime {
            if on {
                ime.show(&self.field);
            } else {
                ime.hide();
            }
            return;
        }
        if on {
            self.app.show_soft_input(true);
        } else {
            self.app.hide_soft_input(true);
        }
    }
    fn text_field(&mut self, field: &TextField) {
        self.field = field.clone();
    }
    fn ime_sync(&mut self, text: &str, sel: (usize, usize)) {
        if let Some(ime) = &self.ime {
            ime.set_state(text, sel);
        }
    }
    fn haptic(&mut self) {
        // View.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS = 0) on the decor view.
        self.with_activity(|env, activity| {
            let window = super::android_jni::call(
                env,
                activity,
                "getWindow",
                "()Landroid/view/Window;",
                &[],
            )?
            .l()?;
            let decor = super::android_jni::call(
                env,
                &window,
                "getDecorView",
                "()Landroid/view/View;",
                &[],
            )?
            .l()?;
            super::android_jni::call(env, &decor, "performHapticFeedback", "(I)Z", &[0.into()])?;
            Ok(())
        });
    }
    fn clipboard_text(&mut self) -> Option<String> {
        self.with_activity(|env, activity| {
            let name = env.new_string("clipboard")?;
            let cm = super::android_jni::call(
                env,
                activity,
                "getSystemService",
                "(Ljava/lang/String;)Ljava/lang/Object;",
                &[(&name).into()],
            )?
            .l()?;
            let clip = super::android_jni::call(
                env,
                &cm,
                "getPrimaryClip",
                "()Landroid/content/ClipData;",
                &[],
            )?
            .l()?;
            if clip.is_null()
                || super::android_jni::call(env, &clip, "getItemCount", "()I", &[])?.i()? < 1
            {
                return Ok(String::new());
            }
            let item = super::android_jni::call(
                env,
                &clip,
                "getItemAt",
                "(I)Landroid/content/ClipData$Item;",
                &[0.into()],
            )?
            .l()?;
            let text = super::android_jni::call(
                env,
                &item,
                "coerceToText",
                "(Landroid/content/Context;)Ljava/lang/CharSequence;",
                &[(activity).into()],
            )?
            .l()?;
            if text.is_null() {
                return Ok(String::new());
            }
            let s = super::android_jni::call(env, &text, "toString", "()Ljava/lang/String;", &[])?
                .l()?;
            super::android_jni::string_of(env, s)
        })
    }
    fn set_clipboard_text(&mut self, text: &str) -> bool {
        self.with_activity(|env, activity| {
            let name = env.new_string("clipboard")?;
            let cm = super::android_jni::call(
                env,
                activity,
                "getSystemService",
                "(Ljava/lang/String;)Ljava/lang/Object;",
                &[(&name).into()],
            )?
            .l()?;
            let label = env.new_string("CCL")?;
            let value = env.new_string(text)?;
            let class = super::android_jni::class_named(env, "android/content/ClipData")?;
            let clip = super::android_jni::call_static(
                env,
                &class,
                "newPlainText",
                "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;",
                &[(&label).into(), (&value).into()],
            )?
            .l()?;
            super::android_jni::call(
                env,
                &cm,
                "setPrimaryClip",
                "(Landroid/content/ClipData;)V",
                &[(&clip).into()],
            )?;
            Ok(())
        })
        .is_some()
    }
    fn intercept_back(&mut self, on: bool) {
        self.back_intercept = on;
    }
    fn edge_to_edge(&self) -> bool {
        self.edge
    }
    fn ime_height(&self, _win: WinId) -> i32 {
        self.kb
    }
    fn set_system_bar_icons(&mut self, dark_status: bool, dark_nav: bool) {
        if let Some(s) = &self.sys {
            s.set_bar_icons(dark_status, dark_nav);
        }
    }
    fn set_backdrop(&mut self, argb: u32) {
        if let Some(s) = &self.sys {
            s.set_backdrop(argb);
        }
    }
    fn text_scale(&self) -> Option<f64> {
        self.settings.map(|s| s.font_scale as f64)
    }
    fn rtl(&self) -> bool {
        self.settings.is_some_and(|s| s.rtl)
    }
    fn debug_frames(&self) -> bool {
        self.frame_log
    }
    fn terminate(&mut self) {
        if let Some(s) = &self.sys {
            s.finish();
        }
    }
    fn open_url(&mut self, url: &str) -> bool {
        self.sys.as_ref().is_some_and(|s| s.open_url(url))
    }
    fn share_text(&mut self, text: &str) -> bool {
        self.sys.as_ref().is_some_and(|s| s.share_text(text))
    }
    fn pick_documents(
        &mut self,
        mode: u8,
        mime: &str,
        name: &str,
        multiple: bool,
    ) -> Option<Vec<String>> {
        let mut sys = self.sys.take()?;
        let r = sys.pick(mode, mime, name, multiple, &mut || {
            // The activity is paused behind the picker; keep the glue's loop turning (and the quit request).
            let mut evs = Vec::new();
            self.pump(Some(Duration::from_millis(50)), &mut evs);
            let quit = evs.iter().any(|e| matches!(e, HostEvent::Quit));
            self.pending.append(&mut evs);
            !quit
        });
        self.sys = Some(sys);
        r
    }
    fn dark_mode(&self) -> Option<bool> {
        // The activity's resources are what the system just changed; the glue's copy of the configuration lags.
        if let Some(st) = self.settings {
            return Some(st.night);
        }
        use ndk::configuration::UiModeNight;
        match self.app.config().ui_mode_night() {
            UiModeNight::Yes => Some(true),
            UiModeNight::No => Some(false),
            _ => None,
        }
    }
}

/// An Android system property (`getprop`).
fn system_property(name: &str) -> Option<String> {
    let key = CString::new(name).ok()?;
    let mut buf = [0u8; 92];
    let n = unsafe { __system_property_get(key.as_ptr(), buf.as_mut_ptr().cast()) };
    (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}

/// The Windows virtual key of an Android key code.
fn vk_of(k: Keycode) -> Option<VirtualKey> {
    vk_of_code(k.into())
}

fn vk_of_code(code: u32) -> Option<VirtualKey> {
    let v = match code {
        67 => 0x08,       // DEL: backspace
        61 => 0x09,       // TAB
        66 | 160 => 0x0D, // ENTER
        111 => 0x1B,      // ESCAPE
        62 => 0x20,       // SPACE
        92 => 0x21,       // PAGE_UP
        93 => 0x22,       // PAGE_DOWN
        123 => 0x23,      // MOVE_END
        122 => 0x24,      // MOVE_HOME
        21 => 0x25,       // DPAD_LEFT
        19 => 0x26,       // DPAD_UP
        22 => 0x27,       // DPAD_RIGHT
        20 => 0x28,       // DPAD_DOWN
        124 => 0x2D,      // INSERT
        112 => 0x2E,      // FORWARD_DEL
        7..=16 => 0x30 + (code - 7),
        29..=54 => 0x41 + (code - 29),
        131..=142 => 0x70 + (code - 131),
        _ => return None,
    };
    Some(VirtualKey(v as u16))
}
