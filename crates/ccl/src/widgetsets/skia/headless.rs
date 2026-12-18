//! A host with no screen: frames stay in memory, input is queued by the test.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use skia_safe as sk;

use super::host::*;

/// One presented frame.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub width: i32,
    pub height: i32,
    pub row_bytes: usize,
    /// BGRA, premultiplied.
    pub pixels: Vec<u8>,
    /// How many frames this window has had.
    pub count: u64,
}

#[derive(Default)]
struct Shared {
    events: VecDeque<HostEvent>,
    frames: Vec<Frame>,
    titles: Vec<String>,
    visible: Vec<bool>,
    sizes: Vec<(i32, i32)>,
    text_input: bool,
    clipboard: String,
    alive: Vec<bool>,
    /// A phone with system bars drawn over the window: the insets, the keyboard's height, the dark icon request.
    edge: bool,
    insets: Insets,
    ime: i32,
    dark_icons: Option<(bool, bool)>,
    text_scale: Option<f64>,
    /// The damage of the last frame, when it was a region.
    last_damage: Option<(i32, i32, i32, i32)>,
}

/// Feeds a [`HeadlessHost`] and reads what it showed.
#[derive(Clone)]
pub struct HeadlessHandle(Arc<Mutex<Shared>>);

impl HeadlessHandle {
    /// Queues an event for the widgetset's next poll.
    pub fn push(&self, ev: HostEvent) {
        self.0.lock().unwrap().events.push_back(ev);
    }
    /// A tap (press and release) at device pixel `(x, y)` of window 0.
    pub fn tap(&self, x: f32, y: f32, touch: bool) {
        self.push(HostEvent::PointerMove {
            win: 0,
            x,
            y,
            touch,
        });
        self.push(HostEvent::PointerDown {
            win: 0,
            x,
            y,
            button: crate::types::MouseButton::Left,
            touch,
        });
        self.push(HostEvent::PointerUp {
            win: 0,
            x,
            y,
            button: crate::types::MouseButton::Left,
            touch,
        });
    }
    /// Types `text` as key presses.
    pub fn type_text(&self, text: &str) {
        for ch in text.chars() {
            self.push(HostEvent::Key {
                key: crate::types::VirtualKey(0),
                down: true,
                shift: crate::types::ShiftState::empty(),
                text: Some(ch.to_string()),
            });
        }
    }
    /// The last frame of window `win`.
    pub fn frame(&self, win: WinId) -> Option<Frame> {
        self.0
            .lock()
            .unwrap()
            .frames
            .get(win)
            .cloned()
            .filter(|f| f.count > 0)
    }
    /// How many frames window `win` has shown.
    pub fn frame_count(&self, win: WinId) -> u64 {
        self.0
            .lock()
            .unwrap()
            .frames
            .get(win)
            .map_or(0, |f| f.count)
    }
    /// The pixel `(x, y)` of the last frame as `(r, g, b)`.
    pub fn pixel(&self, win: WinId, x: i32, y: i32) -> Option<(u8, u8, u8)> {
        let f = self.frame(win)?;
        if x < 0 || y < 0 || x >= f.width || y >= f.height {
            return None;
        }
        let i = y as usize * f.row_bytes + x as usize * 4;
        Some((f.pixels[i + 2], f.pixels[i + 1], f.pixels[i]))
    }
    /// The last frame as a PNG.
    pub fn png(&self, win: WinId) -> Option<Vec<u8>> {
        let f = self.frame(win)?;
        let info = sk::ImageInfo::new(
            (f.width, f.height),
            sk::ColorType::BGRA8888,
            sk::AlphaType::Premul,
            None,
        );
        let img = sk::images::raster_from_data(&info, sk::Data::new_copy(&f.pixels), f.row_bytes)?;
        Some(
            img.encode(None, sk::EncodedImageFormat::PNG, 100)?
                .as_bytes()
                .to_vec(),
        )
    }
    pub fn title(&self, win: WinId) -> String {
        self.0
            .lock()
            .unwrap()
            .titles
            .get(win)
            .cloned()
            .unwrap_or_default()
    }
    pub fn is_visible(&self, win: WinId) -> bool {
        self.0
            .lock()
            .unwrap()
            .visible
            .get(win)
            .copied()
            .unwrap_or(false)
    }
    /// How many windows were made.
    pub fn window_count(&self) -> usize {
        self.0.lock().unwrap().alive.iter().filter(|a| **a).count()
    }
    /// The soft keyboard was asked for.
    pub fn text_input_wanted(&self) -> bool {
        self.0.lock().unwrap().text_input
    }
    /// Simulates an edge-to-edge phone: the system bars and cutouts cover `insets` (device pixels) and the keyboard `ime`.
    pub fn set_system_bars(&self, insets: Insets, ime: i32) {
        let mut s = self.0.lock().unwrap();
        s.edge = true;
        s.insets = insets;
        s.ime = ime;
        s.events.push_back(HostEvent::Insets { win: 0, insets });
    }
    /// What the app asked for the system bar icons: (dark status bar icons, dark navigation bar icons).
    pub fn dark_icons(&self) -> Option<(bool, bool)> {
        self.0.lock().unwrap().dark_icons
    }
    /// The user's text scale.
    pub fn set_text_scale(&self, scale: f64) {
        let mut s = self.0.lock().unwrap();
        s.text_scale = Some(scale);
        s.events.push_back(HostEvent::Setting("FontScale".into()));
    }
    /// The region the last frame was presented with (`None`: the whole window).
    pub fn last_damage(&self) -> Option<(i32, i32, i32, i32)> {
        self.0.lock().unwrap().last_damage
    }
    /// Changes the size of window `win`, as a rotation or a user's resize does.
    pub fn resize(&self, win: WinId, width: i32, height: i32) {
        let mut s = self.0.lock().unwrap();
        if let Some(sz) = s.sizes.get_mut(win) {
            *sz = (width, height);
        }
        s.events
            .push_back(HostEvent::Resized { win, width, height });
    }
}

/// A host that keeps frames in memory.
pub struct HeadlessHost {
    shared: Arc<Mutex<Shared>>,
    screen: HostScreen,
    multi: bool,
}

impl HeadlessHost {
    pub fn new(
        width: i32,
        height: i32,
        scale: f32,
        multi_window: bool,
    ) -> (HeadlessHost, HeadlessHandle) {
        let shared = Arc::new(Mutex::new(Shared::default()));
        (
            HeadlessHost {
                shared: shared.clone(),
                screen: HostScreen {
                    width,
                    height,
                    scale,
                },
                multi: multi_window,
            },
            HeadlessHandle(shared),
        )
    }
}

impl Host for HeadlessHost {
    fn name(&self) -> &'static str {
        "headless"
    }
    fn multi_window(&self) -> bool {
        self.multi
    }
    fn screen(&self) -> HostScreen {
        self.screen
    }
    fn create_window(&mut self, spec: &WindowSpec) -> Option<WinId> {
        let mut s = self.shared.lock().unwrap();
        let (w, h) = if self.multi {
            (spec.width.max(1), spec.height.max(1))
        } else {
            (self.screen.width, self.screen.height)
        };
        s.frames.push(Frame::default());
        s.titles.push(spec.title.clone());
        s.visible.push(spec.visible);
        s.sizes.push((w, h));
        s.alive.push(true);
        Some(s.frames.len() - 1)
    }
    fn destroy_window(&mut self, win: WinId) {
        if let Some(a) = self.shared.lock().unwrap().alive.get_mut(win) {
            *a = false;
        }
    }
    fn set_title(&mut self, win: WinId, title: &str) {
        if let Some(t) = self.shared.lock().unwrap().titles.get_mut(win) {
            *t = title.to_string();
        }
    }
    fn set_frame(&mut self, win: WinId, _position: Option<(i32, i32)>, size: Option<(i32, i32)>) {
        if let (Some(sz), Some(slot)) = (size, self.shared.lock().unwrap().sizes.get_mut(win)) {
            *slot = sz;
        }
    }
    fn set_visible(&mut self, win: WinId, visible: bool) {
        if let Some(v) = self.shared.lock().unwrap().visible.get_mut(win) {
            *v = visible;
        }
    }
    fn window_size(&self, win: WinId) -> (i32, i32) {
        self.shared
            .lock()
            .unwrap()
            .sizes
            .get(win)
            .copied()
            .unwrap_or((self.screen.width, self.screen.height))
    }
    fn window_scale(&self, _win: WinId) -> f32 {
        self.screen.scale
    }
    fn edge_to_edge(&self) -> bool {
        self.shared.lock().unwrap().edge
    }
    fn insets(&self, _win: WinId) -> Insets {
        self.shared.lock().unwrap().insets
    }
    fn ime_height(&self, _win: WinId) -> i32 {
        self.shared.lock().unwrap().ime
    }
    fn set_system_bar_icons(&mut self, dark_status: bool, dark_nav: bool) {
        self.shared.lock().unwrap().dark_icons = Some((dark_status, dark_nav));
    }
    fn text_scale(&self) -> Option<f64> {
        self.shared.lock().unwrap().text_scale
    }
    fn present_region(
        &mut self,
        win: WinId,
        pixels: &[u8],
        width: i32,
        height: i32,
        row_bytes: usize,
        damage: (i32, i32, i32, i32),
    ) {
        self.present(win, pixels, width, height, row_bytes);
        self.shared.lock().unwrap().last_damage = Some(damage);
    }
    fn present(&mut self, win: WinId, pixels: &[u8], width: i32, height: i32, row_bytes: usize) {
        self.shared.lock().unwrap().last_damage = None;
        let mut s = self.shared.lock().unwrap();
        if let Some(f) = s.frames.get_mut(win) {
            f.width = width;
            f.height = height;
            f.row_bytes = row_bytes;
            f.pixels.clear();
            f.pixels
                .extend_from_slice(&pixels[..(row_bytes * height as usize).min(pixels.len())]);
            f.count += 1;
        }
    }
    fn pump(&mut self, _timeout: Option<Duration>, out: &mut Vec<HostEvent>) {
        out.extend(self.shared.lock().unwrap().events.drain(..));
    }
    fn text_input(&mut self, on: bool) {
        self.shared.lock().unwrap().text_input = on;
    }
    fn clipboard_text(&mut self) -> Option<String> {
        Some(self.shared.lock().unwrap().clipboard.clone())
    }
    fn set_clipboard_text(&mut self, text: &str) -> bool {
        self.shared.lock().unwrap().clipboard = text.to_string();
        true
    }
    fn unattended(&self) -> bool {
        true
    }
}
