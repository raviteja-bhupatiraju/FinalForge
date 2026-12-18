//! The desktop host: winit windows (Windows, Linux with X11 or Wayland, macOS) and
//! softbuffer to put the pixels on screen.

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{
    ElementState, Modifiers, MouseButton as WButton, MouseScrollDelta, TouchPhase, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, KeyCode, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};
use winit::window::{CursorIcon, Theme, Window, WindowAttributes, WindowId, WindowLevel};

use super::host::*;
use crate::types::{Cursor, MouseButton, ShiftKey, ShiftState, VirtualKey};

struct WinData {
    window: Arc<Window>,
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    id: WindowId,
    last_cursor: Cursor,
}

struct State {
    windows: Vec<Option<WinData>>,
    requests: Vec<(WinId, WindowSpec)>,
    events: Vec<HostEvent>,
    ctx: Option<softbuffer::Context<Arc<Window>>>,
    mods: ShiftState,
    screen: HostScreen,
    touch_id: Option<u64>,
    cursor_pos: (f32, f32),
    /// The window `cursor_pos` is relative to (XPLAT-22).
    cursor_win: Option<WinId>,
    errors: Vec<String>,
    clipboard: Option<arboard::Clipboard>,
}

impl State {
    fn win_of(&self, id: WindowId) -> Option<WinId> {
        self.windows
            .iter()
            .position(|w| w.as_ref().is_some_and(|w| w.id == id))
    }

    fn create(&mut self, el: &ActiveEventLoop, win: WinId, spec: &WindowSpec) {
        let mut attrs = WindowAttributes::default()
            .with_title(spec.title.clone())
            .with_inner_size(PhysicalSize::new(
                spec.width.max(1) as u32,
                spec.height.max(1) as u32,
            ))
            .with_resizable(spec.resizable)
            .with_decorations(spec.decorated)
            .with_visible(false);
        if spec.always_on_top {
            attrs = attrs.with_window_level(WindowLevel::AlwaysOnTop);
        }
        if let Some((x, y)) = spec.position {
            attrs = attrs.with_position(PhysicalPosition::new(x, y));
        }
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.errors.push(format!("window: {e}"));
                return;
            }
        };
        if self.ctx.is_none() {
            match softbuffer::Context::new(window.clone()) {
                Ok(c) => self.ctx = Some(c),
                Err(e) => {
                    self.errors.push(format!("display: {e}"));
                    return;
                }
            }
        }
        let surface = match softbuffer::Surface::new(self.ctx.as_ref().unwrap(), window.clone()) {
            Ok(s) => s,
            Err(e) => {
                self.errors.push(format!("surface: {e}"));
                return;
            }
        };
        let id = window.id();
        while self.windows.len() <= win {
            self.windows.push(None);
        }
        self.windows[win] = Some(WinData {
            window,
            surface,
            id,
            last_cursor: Cursor::Default,
        });
    }

    fn shift_of(m: &Modifiers) -> ShiftState {
        let s = m.state();
        let mut out = ShiftState::empty();
        if s.shift_key() {
            out.include(ShiftKey::Shift);
        }
        if s.control_key() {
            out.include(ShiftKey::Ctrl);
        }
        if s.alt_key() {
            out.include(ShiftKey::Alt);
        }
        if s.super_key() {
            out.include(ShiftKey::Meta);
        }
        out
    }
}

struct Handler<'a>(&'a mut State);

impl ApplicationHandler for Handler<'_> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if let Some(m) = el
            .primary_monitor()
            .or_else(|| el.available_monitors().next())
        {
            let s = m.size();
            self.0.screen = HostScreen {
                width: s.width as i32,
                height: s.height as i32,
                scale: m.scale_factor() as f32,
            };
        }
        self.process_requests(el);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.process_requests(el);
    }

    fn window_event(&mut self, _el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(win) = self.0.win_of(id) else { return };
        let st = &mut *self.0;
        match event {
            WindowEvent::CloseRequested => st.events.push(HostEvent::CloseRequested { win }),
            WindowEvent::Resized(s) => st.events.push(HostEvent::Resized {
                win,
                width: s.width as i32,
                height: s.height as i32,
            }),
            WindowEvent::Moved(p) => st.events.push(HostEvent::Moved {
                win,
                x: p.x,
                y: p.y,
            }),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                st.events.push(HostEvent::ScaleChanged {
                    win,
                    scale: scale_factor as f32,
                })
            }
            WindowEvent::Focused(focused) => st.events.push(HostEvent::Focus { win, focused }),
            WindowEvent::RedrawRequested => st.events.push(HostEvent::Redraw { win }),
            WindowEvent::ModifiersChanged(m) => st.mods = State::shift_of(&m),
            WindowEvent::CursorMoved { position, .. } => {
                st.cursor_pos = (position.x as f32, position.y as f32);
                st.cursor_win = Some(win);
                st.events.push(HostEvent::PointerMove {
                    win,
                    x: position.x as f32,
                    y: position.y as f32,
                    touch: false,
                });
            }
            WindowEvent::CursorLeft { .. } => st.events.push(HostEvent::PointerLeave { win }),
            WindowEvent::MouseInput { state, button, .. } => {
                let b = match button {
                    WButton::Left => MouseButton::Left,
                    WButton::Right => MouseButton::Right,
                    WButton::Middle => MouseButton::Middle,
                    WButton::Back => MouseButton::Extra1,
                    WButton::Forward => MouseButton::Extra2,
                    WButton::Other(_) => return,
                };
                let (x, y) = st.cursor_pos;
                st.events.push(match state {
                    ElementState::Pressed => HostEvent::PointerDown {
                        win,
                        x,
                        y,
                        button: b,
                        touch: false,
                    },
                    ElementState::Released => HostEvent::PointerUp {
                        win,
                        x,
                        y,
                        button: b,
                        touch: false,
                    },
                });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x, y),
                    MouseScrollDelta::PixelDelta(p) => (p.x as f32 / 48.0, p.y as f32 / 48.0),
                };
                let (x, y) = st.cursor_pos;
                st.events.push(HostEvent::Wheel { win, x, y, dx, dy });
            }
            WindowEvent::Touch(t) => {
                // The first finger only; the rest is ignored.
                if st.touch_id.is_some_and(|id| id != t.id) {
                    return;
                }
                let (x, y) = (t.location.x as f32, t.location.y as f32);
                match t.phase {
                    TouchPhase::Started => {
                        st.touch_id = Some(t.id);
                        st.events.push(HostEvent::PointerDown {
                            win,
                            x,
                            y,
                            button: MouseButton::Left,
                            touch: true,
                        });
                    }
                    TouchPhase::Moved => st.events.push(HostEvent::PointerMove {
                        win,
                        x,
                        y,
                        touch: true,
                    }),
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        st.touch_id = None;
                        st.events.push(HostEvent::PointerUp {
                            win,
                            x,
                            y,
                            button: MouseButton::Left,
                            touch: true,
                        });
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                // Letters and digits follow the layout (VK 'Z' is the key that types z); the rest the position.
                let logical = match event.key_without_modifiers() {
                    Key::Character(s) => {
                        let mut it = s.chars();
                        it.next().filter(|_| it.next().is_none())
                    }
                    _ => None,
                };
                let key = match event.physical_key {
                    PhysicalKey::Code(code) => vk_for(logical, code),
                    PhysicalKey::Unidentified(_) => VirtualKey(0),
                };
                let text = if down {
                    event.text.as_ref().map(|t| t.to_string())
                } else {
                    None
                };
                st.events.push(HostEvent::Key {
                    key,
                    down,
                    shift: st.mods,
                    text,
                });
            }
            WindowEvent::Ime(winit::event::Ime::Commit(t)) => st.events.push(HostEvent::Text(t)),
            _ => {}
        }
    }
}

impl Handler<'_> {
    fn process_requests(&mut self, el: &ActiveEventLoop) {
        for (win, spec) in std::mem::take(&mut self.0.requests) {
            self.0.create(el, win, &spec);
        }
    }
}

/// A winit/softbuffer host.
pub struct DesktopHost {
    el: EventLoop<()>,
    st: State,
    proxy: EventLoopProxy<()>,
    next: WinId,
    exited: bool,
}

impl DesktopHost {
    pub fn new() -> Result<Self, String> {
        // On X11 and Wayland the loop may be made off the main thread: the Craw interpreter runs a program's UI on a
        // worker thread (winit panics there unless asked).
        #[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
        let el = {
            use winit::platform::wayland::EventLoopBuilderExtWayland;
            use winit::platform::x11::EventLoopBuilderExtX11;
            let mut builder = EventLoop::builder();
            EventLoopBuilderExtX11::with_any_thread(&mut builder, true);
            EventLoopBuilderExtWayland::with_any_thread(&mut builder, true);
            builder.build().map_err(|e| e.to_string())?
        };
        #[cfg(not(all(unix, not(target_os = "macos"), not(target_os = "android"))))]
        let el = EventLoop::new().map_err(|e| e.to_string())?;
        let proxy = el.create_proxy();
        let st = State {
            windows: Vec::new(),
            requests: Vec::new(),
            events: Vec::new(),
            ctx: None,
            mods: ShiftState::empty(),
            screen: HostScreen {
                width: 1920,
                height: 1080,
                scale: 1.0,
            },
            touch_id: None,
            cursor_pos: (0.0, 0.0),
            cursor_win: None,
            errors: Vec::new(),
            clipboard: arboard::Clipboard::new().ok(),
        };
        let mut h = DesktopHost {
            el,
            st,
            proxy,
            next: 0,
            exited: false,
        };
        // The first pump delivers `resumed`, which is where the monitors can be asked.
        h.pump_once(Some(Duration::ZERO));
        Ok(h)
    }

    fn pump_once(&mut self, timeout: Option<Duration>) {
        let status = self.el.pump_app_events(timeout, &mut Handler(&mut self.st));
        if let PumpStatus::Exit(_) = status {
            self.exited = true;
        }
    }
}

impl Host for DesktopHost {
    fn name(&self) -> &'static str {
        "desktop"
    }
    fn multi_window(&self) -> bool {
        true
    }
    fn screen(&self) -> HostScreen {
        self.st.screen
    }
    fn create_window(&mut self, spec: &WindowSpec) -> Option<WinId> {
        let id = self.next;
        self.next += 1;
        self.st.requests.push((id, spec.clone()));
        for _ in 0..50 {
            self.pump_once(Some(Duration::ZERO));
            if self.st.windows.get(id).is_some_and(|w| w.is_some()) {
                break;
            }
        }
        if self.st.windows.get(id).is_none_or(|w| w.is_none()) {
            for e in self.st.errors.drain(..) {
                eprintln!("skia: {e}");
            }
            return None;
        }
        Some(id)
    }
    fn destroy_window(&mut self, win: WinId) {
        if let Some(w) = self.st.windows.get_mut(win) {
            *w = None;
        }
    }
    fn set_title(&mut self, win: WinId, title: &str) {
        if let Some(Some(w)) = self.st.windows.get(win) {
            w.window.set_title(title);
        }
    }
    fn set_frame(&mut self, win: WinId, position: Option<(i32, i32)>, size: Option<(i32, i32)>) {
        if let Some(Some(w)) = self.st.windows.get(win) {
            if let Some((x, y)) = position {
                w.window.set_outer_position(PhysicalPosition::new(x, y));
            }
            if let Some((cx, cy)) = size {
                let _ = w
                    .window
                    .request_inner_size(PhysicalSize::new(cx.max(1) as u32, cy.max(1) as u32));
            }
        }
    }
    fn set_visible(&mut self, win: WinId, visible: bool) {
        if let Some(Some(w)) = self.st.windows.get(win) {
            w.window.set_visible(visible);
            if visible {
                w.window.focus_window();
            }
        }
    }
    fn set_maximized(&mut self, win: WinId, maximized: bool) {
        if let Some(Some(w)) = self.st.windows.get(win) {
            w.window.set_maximized(maximized);
        }
    }
    fn raise(&mut self, win: WinId) {
        if let Some(Some(w)) = self.st.windows.get(win) {
            w.window.focus_window();
        }
    }
    fn is_maximized(&self, win: WinId) -> bool {
        matches!(self.st.windows.get(win), Some(Some(w)) if w.window.is_maximized() || w.window.fullscreen().is_some())
    }
    fn window_size(&self, win: WinId) -> (i32, i32) {
        match self.st.windows.get(win) {
            Some(Some(w)) => {
                let s = w.window.inner_size();
                (s.width as i32, s.height as i32)
            }
            _ => (1, 1),
        }
    }
    fn window_scale(&self, win: WinId) -> f32 {
        match self.st.windows.get(win) {
            Some(Some(w)) => w.window.scale_factor() as f32,
            _ => self.st.screen.scale,
        }
    }
    fn window_position(&self, win: WinId) -> (i32, i32) {
        match self.st.windows.get(win) {
            Some(Some(w)) => w
                .window
                .inner_position()
                .map(|p| (p.x, p.y))
                .unwrap_or((0, 0)),
            _ => (0, 0),
        }
    }
    fn present(&mut self, win: WinId, pixels: &[u8], width: i32, height: i32, row_bytes: usize) {
        let Some(Some(w)) = self.st.windows.get_mut(win) else {
            return;
        };
        let (Some(nw), Some(nh)) = (
            NonZeroU32::new(width.max(0) as u32),
            NonZeroU32::new(height.max(0) as u32),
        ) else {
            return;
        };
        if w.surface.resize(nw, nh).is_err() {
            return;
        }
        let Ok(mut buf) = w.surface.buffer_mut() else {
            return;
        };
        let row_px = width as usize;
        for y in 0..height as usize {
            let src = &pixels[y * row_bytes..y * row_bytes + row_px * 4];
            let dst = &mut buf[y * row_px..(y + 1) * row_px];
            for (d, s) in dst.iter_mut().zip(src.as_chunks::<4>().0) {
                *d = u32::from_le_bytes([s[0], s[1], s[2], 0]);
            }
        }
        let _ = buf.present();
    }
    fn pump(&mut self, timeout: Option<Duration>, out: &mut Vec<HostEvent>) {
        self.pump_once(timeout);
        if self.exited {
            out.push(HostEvent::Quit);
            self.exited = false;
        }
        out.append(&mut self.st.events);
    }
    fn waker(&self) -> Option<Arc<dyn Fn() + Send + Sync>> {
        let proxy = self.proxy.clone();
        Some(Arc::new(move || {
            let _ = proxy.send_event(());
        }))
    }
    /// The input method is allowed only while a text control has the focus (it would swallow
    /// shortcuts otherwise) (XPLAT-21).
    fn text_input(&mut self, on: bool) {
        for w in self.st.windows.iter().flatten() {
            w.window.set_ime_allowed(on);
        }
    }
    fn ime_area(&mut self, win: WinId, area: (i32, i32, i32, i32)) {
        if let Some(Some(w)) = self.st.windows.get(win) {
            w.window.set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(area.0, area.1),
                winit::dpi::LogicalSize::new(area.2, area.3),
            );
        }
    }
    fn set_cursor(&mut self, win: WinId, cursor: Cursor) {
        if let Some(Some(w)) = self.st.windows.get_mut(win) {
            if w.last_cursor == cursor {
                return;
            }
            w.last_cursor = cursor;
            w.window.set_cursor(match cursor {
                Cursor::IBeam => CursorIcon::Text,
                Cursor::HandPoint => CursorIcon::Pointer,
                Cursor::Cross => CursorIcon::Crosshair,
                Cursor::SizeNS | Cursor::VSplit => CursorIcon::NsResize,
                Cursor::SizeWE | Cursor::HSplit => CursorIcon::EwResize,
                Cursor::SizeNESW => CursorIcon::NeswResize,
                Cursor::SizeNWSE => CursorIcon::NwseResize,
                Cursor::SizeAll => CursorIcon::Move,
                Cursor::No | Cursor::NoDrop => CursorIcon::NotAllowed,
                Cursor::HourGlass | Cursor::AppStart | Cursor::SqlWait => CursorIcon::Wait,
                Cursor::Help => CursorIcon::Help,
                _ => CursorIcon::Default,
            });
        }
    }
    fn clipboard_text(&mut self) -> Option<String> {
        self.st.clipboard.as_mut()?.get_text().ok()
    }
    fn set_clipboard_text(&mut self, text: &str) -> bool {
        self.st
            .clipboard
            .as_mut()
            .is_some_and(|c| c.set_text(text.to_string()).is_ok())
    }
    fn dark_mode(&self) -> Option<bool> {
        self.st
            .windows
            .iter()
            .flatten()
            .next()
            .and_then(|w| w.window.theme())
            .map(|t| t == Theme::Dark)
    }
    fn cursor_pos(&self) -> Option<(i32, i32)> {
        // XPLAT-22: screen coordinates: the position in its window plus the window's.  Where the
        // window's position is unknown (Wayland) the caller has its own fallback.
        let Some(Some(w)) = self.st.cursor_win.and_then(|win| self.st.windows.get(win)) else {
            return None;
        };
        let origin = w.window.inner_position().ok()?;
        Some((
            self.st.cursor_pos.0 as i32 + origin.x,
            self.st.cursor_pos.1 as i32 + origin.y,
        ))
    }
}

/// The virtual key of a key press: the letter or digit it types on the current layout when that is ASCII, else the
/// key's position (named keys, numpad, punctuation and non-Latin layouts) (XPLAT-19).
pub fn vk_for(logical: Option<char>, code: KeyCode) -> VirtualKey {
    let numpad = format!("{code:?}").starts_with("Numpad");
    if let Some(c) = logical
        && c.is_ascii_alphanumeric()
        && !numpad
    {
        return VirtualKey::from_char(c.to_ascii_uppercase());
    }
    vk_of(code).unwrap_or(VirtualKey(0))
}

/// The Windows virtual key of a physical key.
fn vk_of(code: KeyCode) -> Option<VirtualKey> {
    use KeyCode::*;
    let v = match code {
        Backspace => 0x08,
        Tab => 0x09,
        Enter | NumpadEnter => 0x0D,
        ShiftLeft | ShiftRight => 0x10,
        ControlLeft | ControlRight => 0x11,
        AltLeft | AltRight => 0x12,
        Pause => 0x13,
        CapsLock => 0x14,
        Escape => 0x1B,
        Space => 0x20,
        PageUp => 0x21,
        PageDown => 0x22,
        End => 0x23,
        Home => 0x24,
        ArrowLeft => 0x25,
        ArrowUp => 0x26,
        ArrowRight => 0x27,
        ArrowDown => 0x28,
        Insert => 0x2D,
        Delete => 0x2E,
        Digit0 => 0x30,
        Digit1 => 0x31,
        Digit2 => 0x32,
        Digit3 => 0x33,
        Digit4 => 0x34,
        Digit5 => 0x35,
        Digit6 => 0x36,
        Digit7 => 0x37,
        Digit8 => 0x38,
        Digit9 => 0x39,
        KeyA => 0x41,
        KeyB => 0x42,
        KeyC => 0x43,
        KeyD => 0x44,
        KeyE => 0x45,
        KeyF => 0x46,
        KeyG => 0x47,
        KeyH => 0x48,
        KeyI => 0x49,
        KeyJ => 0x4A,
        KeyK => 0x4B,
        KeyL => 0x4C,
        KeyM => 0x4D,
        KeyN => 0x4E,
        KeyO => 0x4F,
        KeyP => 0x50,
        KeyQ => 0x51,
        KeyR => 0x52,
        KeyS => 0x53,
        KeyT => 0x54,
        KeyU => 0x55,
        KeyV => 0x56,
        KeyW => 0x57,
        KeyX => 0x58,
        KeyY => 0x59,
        KeyZ => 0x5A,
        Numpad0 => 0x60,
        Numpad1 => 0x61,
        Numpad2 => 0x62,
        Numpad3 => 0x63,
        Numpad4 => 0x64,
        Numpad5 => 0x65,
        Numpad6 => 0x66,
        Numpad7 => 0x67,
        Numpad8 => 0x68,
        Numpad9 => 0x69,
        NumpadMultiply => 0x6A,
        NumpadAdd => 0x6B,
        NumpadSubtract => 0x6D,
        NumpadDecimal => 0x6E,
        NumpadDivide => 0x6F,
        F1 => 0x70,
        F2 => 0x71,
        F3 => 0x72,
        F4 => 0x73,
        F5 => 0x74,
        F6 => 0x75,
        F7 => 0x76,
        F8 => 0x77,
        F9 => 0x78,
        F10 => 0x79,
        F11 => 0x7A,
        F12 => 0x7B,
        Semicolon => 0xBA,
        Equal => 0xBB,
        Comma => 0xBC,
        Minus => 0xBD,
        Period => 0xBE,
        Slash => 0xBF,
        Backquote => 0xC0,
        BracketLeft => 0xDB,
        Backslash => 0xDC,
        BracketRight => 0xDD,
        Quote => 0xDE,
        _ => return None,
    };
    Some(VirtualKey(v))
}

#[allow(dead_code)]
fn _unused(_: LogicalSize<f64>) {}
