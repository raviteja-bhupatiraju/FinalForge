//! `MediaPlayer` (feature `media-player`): audio and video through the
//! operating system's media stack, with a transport bar CCL paints.
//!
//! * **Backends.**  The control keeps the state machine (opening,
//!   stopped, playing, paused, ended, error) and talks to a
//!   [`MediaBackend`]: Media Foundation on Windows (MFPlay, loaded at run
//!   time, video in a child window of the form; see `win32.rs`), GStreamer
//!   on Linux (`playbin`, loaded with `dlopen` when it is installed; see
//!   `gst.rs`).  Without one, the control shows why ("Video playback needs
//!   GStreamer 1.x ...") in `ErrorText` and fires `OnError`.  Tests and
//!   programs with a media engine of their own install a backend factory
//!   ([`set_backend_factory`]) or hand a control its backend
//!   ([`MediaPlayer::set_backend`]).
//! * **Low CPU.**  The backend is polled from the idle cycle only while a
//!   file opens or plays, four times a second while the control is on
//!   screen (once a second when hidden, to notice the end), and not at all
//!   while paused, stopped or ended.
//! * **The transport bar** (`ShowControls`): play/pause, a position slider,
//!   the time and a mute button, themed (light, dark, high contrast), with
//!   hover and a focus ring.  Keys: Space or K plays and pauses, Left and
//!   Right seek 5 seconds, Home and End go to the start and the end, Up and
//!   Down change the volume, M mutes.

#[cfg(unix)]
mod gst;
#[cfg(windows)]
mod win32;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, FillRule, PointF, TextMetrics, ellipse_path, round_rect_path};
use crate::messages::*;
use crate::types::*;

crate::ccl_enum! {
    /// `TMediaState`: where the player is.
    pub enum MediaState {
        Closed => "msClosed",
        Opening => "msOpening",
        Stopped => "msStopped",
        Playing => "msPlaying",
        Paused => "msPaused",
        Ended => "msEnded",
        Error => "msError",
    }
}

/// What a backend reports from [`MediaBackend::poll`].
#[derive(Clone, Debug, PartialEq)]
pub enum BackendEvent {
    /// The file is open: its length (milliseconds, 0 when unknown, as for
    /// a live stream) and whether it has a picture.
    Opened { duration_ms: i64, has_video: bool },
    /// Playback reached the end.
    Ended,
    /// It failed (the file cannot be read or decoded...).
    Error(String),
    /// The engine changed state by itself (a device went away...).
    StateChanged(MediaState),
}

/// A media engine for [`MediaPlayer`].  Commands are asynchronous: the
/// engine reports what happened through [`MediaBackend::poll`], which the
/// control calls from the idle cycle while a file opens or plays.
pub trait MediaBackend {
    /// Starts opening `url` (a file path or a URL); [`BackendEvent::Opened`]
    /// or [`BackendEvent::Error`] follows.  `Err`: it cannot even start.
    fn open(&mut self, url: &str) -> Result<(), String>;
    fn play(&mut self);
    fn pause(&mut self);
    /// Stops and goes back to the start.
    fn stop(&mut self);
    /// Goes to `ms` milliseconds.
    fn seek(&mut self, ms: i64);
    /// The position now, in milliseconds.
    fn position(&mut self) -> i64;
    /// The length, in milliseconds (0: unknown).
    fn duration(&mut self) -> i64;
    /// 0.0 (silent) to 1.0 (full).
    fn set_volume(&mut self, volume: f64);
    fn set_muted(&mut self, muted: bool);
    /// Whether the picture fills its rectangle (`true`) or keeps its aspect.
    fn set_stretch(&mut self, _stretch: bool) {}
    /// Where the picture goes: `parent` is the native window of the form
    /// (an `HWND` on Windows), `rect` the picture's rectangle and `clip`
    /// the part of it its parents show, both in the form's client
    /// coordinates (logical pixels); hidden unless `visible`.
    fn set_video_window(
        &mut self,
        _parent: Option<usize>,
        _rect: Rect,
        _clip: Rect,
        _visible: bool,
    ) {
    }
    /// What happened since the last call.
    fn poll(&mut self) -> Vec<BackendEvent>;
    /// Closes the file (and the picture's window).
    fn close(&mut self);
}

/// Makes the backend of a [`MediaPlayer`] that has none.
pub type BackendFactory = Rc<dyn Fn() -> Result<Box<dyn MediaBackend>, String>>;

thread_local! {
    static FACTORY: RefCell<Option<BackendFactory>> = const { RefCell::new(None) };
}

/// Installs the factory media players get their backend from (`None`:
/// the platform's).
pub fn set_backend_factory(f: Option<BackendFactory>) {
    FACTORY.with(|c| *c.borrow_mut() = f);
}

/// The platform's backend: Media Foundation on Windows, GStreamer on
/// Linux (when installed).
pub fn platform_backend() -> Result<Box<dyn MediaBackend>, String> {
    #[cfg(windows)]
    {
        win32::MfBackend::new().map(|b| Box::new(b) as Box<dyn MediaBackend>)
    }
    #[cfg(unix)]
    {
        gst::GstBackend::new().map(|b| Box::new(b) as Box<dyn MediaBackend>)
    }
    #[cfg(not(any(windows, unix)))]
    {
        Err("Media playback is not available on this platform.".to_string())
    }
}

fn make_backend() -> Result<Box<dyn MediaBackend>, String> {
    match FACTORY.with(|c| c.borrow().clone()) {
        Some(f) => f(),
        None => platform_backend(),
    }
}

/// `OnError`: what went wrong.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaErrorArgs {
    pub message: String,
}

/// The transport bar's height (logical pixels).
pub const BAR_HEIGHT: i32 = 40;
/// How far Left and Right seek.
pub const SEEK_STEP_MS: i64 = 5000;
/// How often a playing file's position is read while on screen.
pub const POLL_MS: u64 = 250;

/// A part of the transport bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportPart {
    Play,
    Slider,
    Mute,
}

impl TransportPart {
    fn index(self) -> i32 {
        match self {
            TransportPart::Play => 0,
            TransportPart::Slider => 1,
            TransportPart::Mute => 2,
        }
    }
}

/// Where the transport bar's parts are (client coordinates).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TransportLayout {
    pub bar: Rect,
    pub play: Rect,
    /// The slider's track (its hit area is taller).
    pub track: Rect,
    /// Empty when the bar is too narrow for the time.
    pub time: Rect,
    pub mute: Rect,
}

/// `MediaPlayer`: plays `FileName` (a path or a URL).
pub struct MediaPlayer {
    pub ctl: ControlBase,
    file_name: String,
    pub(crate) auto_play: bool,
    pub(crate) looped: bool,
    volume: i32,
    muted: bool,
    show_controls: bool,
    stretch: bool,
    state: MediaState,
    position: i64,
    duration: i64,
    error_text: String,
    has_video: bool,
    backend: Option<Box<dyn MediaBackend>>,
    /// Play once the file is open.
    want_play: bool,
    /// `FileName` changed: open it at the next idle cycle.
    pending_open: bool,
    next_poll: Option<Instant>,
    /// The picture's window as last told to the backend.
    video_sent: Option<(Option<usize>, Rect, Rect, bool)>,
    hover: crate::visuals::HoverFade,
    dragging: bool,
    pub on_ended: Event<()>,
    pub on_error: Event<MediaErrorArgs>,
    pub on_position_changed: Event<()>,
    pub on_state_change: Event<()>,
}

impl std::fmt::Debug for MediaPlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "MediaPlayer({:?}, {:?}, {:?})",
            self.ctl.bounds(),
            self.file_name,
            self.state
        )
    }
}

impl Default for MediaPlayer {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(320, 220);
        ctl.tab_stop = true;
        MediaPlayer {
            ctl,
            file_name: String::new(),
            auto_play: false,
            looped: false,
            volume: 100,
            muted: false,
            show_controls: true,
            stretch: false,
            state: MediaState::Closed,
            position: 0,
            duration: 0,
            error_text: String::new(),
            has_video: false,
            backend: None,
            want_play: false,
            pending_open: false,
            next_poll: None,
            video_sent: None,
            hover: crate::visuals::HoverFade::new(),
            dragging: false,
            on_ended: Event::new(),
            on_error: Event::new(),
            on_position_changed: Event::new(),
            on_state_change: Event::new(),
        }
    }
}

/// `m:ss`, or `h:mm:ss` from an hour.
pub fn format_time(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

impl MediaPlayer {
    crate::property! {
        /// `AutoPlay`: plays as soon as the file is open.
        auto_play, set_auto_play: bool;
        /// `Loop`: starts over at the end (no `OnEnded`).
        looped, set_looped: bool;
    }
    /// `FileName`: the file or URL; changing it opens it at the next idle
    /// cycle (not while designing).
    pub fn file_name(&self) -> &str {
        &self.file_name
    }
    pub fn set_file_name(&mut self, name: impl Into<String>) {
        let name = name.into();
        if name != self.file_name {
            self.file_name = name;
            self.pending_open = true;
            self.ctl.invalidate();
        }
    }
    /// `Volume`: 0 to 100.
    pub fn volume(&self) -> i32 {
        self.volume
    }
    pub fn set_volume(&mut self, v: i32) {
        let v = v.clamp(0, 100);
        if v != self.volume {
            self.volume = v;
            if let Some(b) = &mut self.backend {
                b.set_volume(f64::from(v) / 100.0);
            }
            self.ctl.invalidate();
        }
    }
    /// `Muted`.
    pub fn muted(&self) -> bool {
        self.muted
    }
    pub fn set_muted(&mut self, m: bool) {
        if m != self.muted {
            self.muted = m;
            if let Some(b) = &mut self.backend {
                b.set_muted(m);
            }
            self.ctl.invalidate();
        }
    }
    /// `ShowControls`: the transport bar.
    pub fn show_controls(&self) -> bool {
        self.show_controls
    }
    pub fn set_show_controls(&mut self, v: bool) {
        if v != self.show_controls {
            self.show_controls = v;
            self.ctl.invalidate();
        }
    }
    /// `Stretch`: the picture fills the control (else it keeps its aspect).
    pub fn stretch(&self) -> bool {
        self.stretch
    }
    pub fn set_stretch(&mut self, v: bool) {
        if v != self.stretch {
            self.stretch = v;
            if let Some(b) = &mut self.backend {
                b.set_stretch(v);
            }
        }
    }
    /// `State`.
    pub fn state(&self) -> MediaState {
        self.state
    }
    /// `Position` in milliseconds.
    pub fn position(&self) -> i64 {
        self.position
    }
    /// `Position` from code: seeks, no events.
    pub fn set_position(&mut self, ms: i64) {
        let ms = self.clamp_pos(ms);
        let open = self.is_open();
        if let Some(b) = &mut self.backend
            && open
        {
            b.seek(ms);
        }
        self.position = ms;
        self.ctl.invalidate();
    }
    /// `Duration` in milliseconds (0: unknown).
    pub fn duration(&self) -> i64 {
        self.duration
    }
    /// `ErrorText`: why the last file failed.
    pub fn error_text(&self) -> &str {
        &self.error_text
    }
    /// Whether the open file has a picture.
    pub fn has_video(&self) -> bool {
        self.has_video
    }
    /// Uses `b` as this player's backend (the next `open` uses it).
    pub fn set_backend(&mut self, b: Box<dyn MediaBackend>) {
        if let Some(mut old) = self.backend.take() {
            old.close();
        }
        self.backend = Some(b);
        self.video_sent = None;
    }
    fn is_open(&self) -> bool {
        matches!(
            self.state,
            MediaState::Stopped | MediaState::Playing | MediaState::Paused | MediaState::Ended
        )
    }
    fn clamp_pos(&self, ms: i64) -> i64 {
        if self.duration > 0 {
            ms.clamp(0, self.duration)
        } else {
            ms.max(0)
        }
    }
    fn set_state_ev(&mut self, app: &mut App, s: MediaState) {
        if s != self.state {
            self.state = s;
            self.ctl.invalidate();
            crate::fire!(self.on_state_change, app, self, &mut ());
        }
    }
    fn fail(&mut self, app: &mut App, message: String) {
        self.error_text = message.clone();
        self.want_play = false;
        self.set_state_ev(app, MediaState::Error);
        crate::fire!(self.on_error, app, self, &mut MediaErrorArgs { message });
    }
    /// `Open`: opens `FileName` (`AutoPlay` plays it once open).
    pub fn open(&mut self, app: &mut App) {
        self.pending_open = false;
        if let Some(b) = &mut self.backend {
            b.close();
        }
        self.position = 0;
        self.duration = 0;
        self.has_video = false;
        self.error_text.clear();
        self.next_poll = None;
        self.video_sent = None;
        if self.file_name.is_empty() {
            self.want_play = false;
            self.set_state_ev(app, MediaState::Closed);
            return;
        }
        if self.backend.is_none() {
            match make_backend() {
                Ok(b) => self.backend = Some(b),
                Err(e) => return self.fail(app, e),
            }
        }
        // The picture's window first: an engine that draws into a window
        // gets it as it opens.
        self.sync_video(app);
        let (vol, muted, stretch) = (f64::from(self.volume) / 100.0, self.muted, self.stretch);
        let b = self.backend.as_mut().unwrap();
        b.set_volume(vol);
        b.set_muted(muted);
        b.set_stretch(stretch);
        match b.open(&self.file_name) {
            Ok(()) => {
                self.want_play = self.auto_play;
                self.set_state_ev(app, MediaState::Opening);
                // Most engines know at once: no need to wait for the idle cycle.
                self.poll(app);
            }
            Err(e) => self.fail(app, e),
        }
    }
    /// `Play`.
    pub fn play(&mut self, app: &mut App) {
        match self.state {
            MediaState::Closed => {
                if !self.file_name.is_empty() {
                    let auto = std::mem::replace(&mut self.auto_play, true);
                    self.open(app);
                    self.auto_play = auto;
                }
            }
            MediaState::Opening => self.want_play = true,
            MediaState::Stopped | MediaState::Paused | MediaState::Ended => {
                let Some(b) = &mut self.backend else { return };
                if self.state == MediaState::Ended
                    || (self.duration > 0 && self.position >= self.duration)
                {
                    b.seek(0);
                    self.position = 0;
                }
                b.play();
                self.next_poll = None;
                self.set_state_ev(app, MediaState::Playing);
                crate::motion::request_frame(Duration::from_millis(POLL_MS));
            }
            MediaState::Playing | MediaState::Error => {}
        }
    }
    /// `Pause`.
    pub fn pause(&mut self, app: &mut App) {
        match self.state {
            MediaState::Playing => {
                if let Some(b) = &mut self.backend {
                    b.pause();
                    self.position = b.position();
                }
                self.set_state_ev(app, MediaState::Paused);
            }
            MediaState::Opening => self.want_play = false,
            _ => {}
        }
    }
    /// Plays when paused, pauses when playing.
    pub fn toggle_play(&mut self, app: &mut App) {
        if self.state == MediaState::Playing
            || (self.state == MediaState::Opening && self.want_play)
        {
            self.pause(app)
        } else {
            self.play(app)
        }
    }
    /// `Stop`: stops and goes back to the start.
    pub fn stop(&mut self, app: &mut App) {
        if matches!(
            self.state,
            MediaState::Playing | MediaState::Paused | MediaState::Ended
        ) {
            if let Some(b) = &mut self.backend {
                b.stop();
            }
            self.set_pos_ev(app, 0);
            self.set_state_ev(app, MediaState::Stopped);
        }
        self.want_play = false;
    }
    /// `Seek`: goes to `ms` (an ended file is then paused there).
    pub fn seek(&mut self, app: &mut App, ms: i64) {
        if !self.is_open() {
            return;
        }
        let ms = self.clamp_pos(ms);
        if let Some(b) = &mut self.backend {
            b.seek(ms);
        }
        self.set_pos_ev(app, ms);
        if self.state == MediaState::Ended && (self.duration == 0 || ms < self.duration) {
            self.set_state_ev(app, MediaState::Paused);
        }
    }
    /// `Close`: closes the file.
    pub fn close(&mut self, app: &mut App) {
        if let Some(b) = &mut self.backend {
            b.close();
        }
        self.want_play = false;
        self.position = 0;
        self.duration = 0;
        self.has_video = false;
        self.video_sent = None;
        self.set_state_ev(app, MediaState::Closed);
    }
    fn set_pos_ev(&mut self, app: &mut App, ms: i64) {
        if ms != self.position {
            self.position = ms;
            self.ctl.invalidate();
            crate::fire!(self.on_position_changed, app, self, &mut ());
        }
    }
    /// Reads what the backend reports (the idle cycle does, while a file
    /// opens or plays).
    pub fn poll(&mut self, app: &mut App) {
        let Some(b) = &mut self.backend else { return };
        let events = b.poll();
        for e in events {
            match e {
                BackendEvent::Opened {
                    duration_ms,
                    has_video,
                } => {
                    if self.state != MediaState::Opening {
                        continue;
                    }
                    self.duration = duration_ms.max(0);
                    self.has_video = has_video;
                    self.video_sent = None;
                    self.set_state_ev(app, MediaState::Stopped);
                    if std::mem::take(&mut self.want_play) {
                        self.play(app);
                    }
                }
                BackendEvent::Ended => {
                    if self.state != MediaState::Playing {
                        continue;
                    }
                    if self.looped {
                        if let Some(b) = &mut self.backend {
                            b.seek(0);
                            b.play();
                        }
                        self.set_pos_ev(app, 0);
                    } else {
                        let end = if self.duration > 0 {
                            self.duration
                        } else {
                            self.position
                        };
                        self.set_pos_ev(app, end);
                        self.set_state_ev(app, MediaState::Ended);
                        crate::fire!(self.on_ended, app, self, &mut ());
                    }
                }
                BackendEvent::Error(m) => self.fail(app, m),
                BackendEvent::StateChanged(s) => self.set_state_ev(app, s),
            }
        }
        if self.state == MediaState::Playing
            && let Some(b) = &mut self.backend
        {
            let p = b.position();
            if self.duration == 0 {
                self.duration = b.duration().max(0);
            }
            let p = self.clamp_pos(p);
            self.set_pos_ev(app, p);
        }
    }

    // ---- the picture's window ----------------------------------------------

    /// The control's rectangle and the part its parents show, in its
    /// form's client coordinates.
    fn rect_in_form(&self, app: &App) -> Option<(ComponentId, Rect, Rect)> {
        let form = self.ctl.parent().and_then(|p| app.parent_form(p))?;
        let mut r = self.ctl.bounds();
        let mut clip = r;
        let mut parent = self.ctl.parent();
        while let Some(pid) = parent {
            let pc = app.control(pid)?;
            clip = clip.intersect(&pc.client_rect());
            if pid == form {
                break;
            }
            let o = pc.client_origin();
            let pb = pc.ctl().bounds();
            let (dx, dy) = (pb.left + o.x, pb.top + o.y);
            r = r.offset(dx, dy);
            clip = clip.offset(dx, dy);
            parent = pc.ctl().parent();
        }
        Some((form, r, clip))
    }

    /// Tells the backend where the picture goes, when that changed.
    fn sync_video(&mut self, app: &App) {
        if self.backend.is_none() || self.ctl.base.is_designing() {
            return;
        }
        let want = match self.rect_in_form(app) {
            Some((form, r, clip)) => {
                let v = self.video_rect();
                let vr = Rect::bounds(r.left + v.left, r.top + v.top, v.width(), v.height());
                let vclip = vr.intersect(&clip);
                let visible = self.has_video
                    && self.is_open()
                    && crate::motion::on_screen(app, &self.ctl)
                    && !vclip.is_empty();
                (app.native_window(form), vr, vclip, visible)
            }
            None => (None, Rect::default(), Rect::default(), false),
        };
        if self.video_sent != Some(want) {
            self.video_sent = Some(want);
            if let Some(b) = &mut self.backend {
                b.set_video_window(want.0, want.1, want.2, want.3);
            }
        }
    }

    // ---- layout ------------------------------------------------------------

    /// The picture's area (client coordinates): above the transport bar.
    pub fn video_rect(&self) -> Rect {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let bar = if self.show_controls {
            BAR_HEIGHT.min(h)
        } else {
            0
        };
        Rect::new(0, 0, w, (h - bar).max(0))
    }

    fn time_text(&self) -> String {
        format!(
            "{} / {}",
            format_time(self.position),
            format_time(self.duration)
        )
    }

    /// The transport bar's parts (`None` without `ShowControls`).
    pub fn transport_layout(&self, m: &dyn TextMetrics, font: &Font) -> Option<TransportLayout> {
        if !self.show_controls {
            return None;
        }
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let bh = BAR_HEIGHT.min(h);
        let bar = Rect::new(0, h - bh, w, h);
        let cy = bar.top + bh / 2;
        let b = 28;
        let play = Rect::bounds(bar.left + 8, cy - b / 2, b, b);
        let mute = Rect::bounds(bar.right - 8 - b, cy - b / 2, b, b);
        // The time as wide as its longest form, so that it does not jitter.
        let sample = format!(
            "{} / {}",
            format_time(self.duration.max(self.position))
                .replace(|c: char| c.is_ascii_digit(), "0"),
            format_time(self.duration).replace(|c: char| c.is_ascii_digit(), "0")
        );
        let tw = m.text_width(&sample, font) + 4;
        let mut time = Rect::new(mute.left - 8 - tw, bar.top, mute.left - 8, bar.bottom);
        let mut track = Rect::new(play.right + 14, cy - 2, time.left - 14, cy + 2);
        if track.width() < 40 {
            time = Rect::default();
            track = Rect::new(play.right + 14, cy - 2, mute.left - 14, cy + 2);
        }
        Some(TransportLayout {
            bar,
            play,
            track,
            time,
            mute,
        })
    }

    /// The part of the transport bar at `p`.
    pub fn part_at(&self, m: &dyn TextMetrics, font: &Font, p: Point) -> Option<TransportPart> {
        let l = self.transport_layout(m, font)?;
        if l.play.inflate(2, 2).contains(p) {
            Some(TransportPart::Play)
        } else if l.mute.inflate(2, 2).contains(p) {
            Some(TransportPart::Mute)
        } else if Rect::new(
            l.track.left - 8,
            l.bar.top + 6,
            l.track.right + 8,
            l.bar.bottom - 6,
        )
        .contains(p)
        {
            Some(TransportPart::Slider)
        } else {
            None
        }
    }

    /// The thumb's center on the track for the position.
    fn thumb_x(&self, track: Rect) -> i32 {
        let f = if self.duration > 0 {
            self.position as f64 / self.duration as f64
        } else {
            0.0
        };
        track.left + (f.clamp(0.0, 1.0) * f64::from(track.width())).round() as i32
    }

    /// The position at `x` on the track.
    pub fn position_at(&self, track: Rect, x: i32) -> i64 {
        if self.duration <= 0 || track.width() <= 0 {
            return 0;
        }
        let f = (f64::from(x - track.left) / f64::from(track.width())).clamp(0.0, 1.0);
        (f * self.duration as f64).round() as i64
    }

    fn state_text(&self) -> String {
        let s = match self.state {
            MediaState::Closed => return "No media".into(),
            MediaState::Opening => return "Opening".into(),
            MediaState::Error => return format!("Error: {}", self.error_text),
            MediaState::Stopped => "Stopped",
            MediaState::Playing => "Playing",
            MediaState::Paused => "Paused",
            MediaState::Ended => "Ended",
        };
        format!(
            "{s}, {} of {}",
            format_time(self.position),
            format_time(self.duration)
        )
    }
}

crate::impl_component!(MediaPlayer, class = "MediaPlayer", control = ctl);

impl Component for MediaPlayer {
    fn wants_idle(&self) -> bool {
        !self.ctl.base.is_designing()
            && (self.pending_open
                || (self.backend.is_some()
                    && (matches!(self.state, MediaState::Opening | MediaState::Playing)
                        || self.has_video)))
    }
    fn idle(&mut self, app: &mut App) {
        if self.pending_open {
            self.open(app);
            return;
        }
        self.sync_video(app);
        if !matches!(self.state, MediaState::Opening | MediaState::Playing) {
            return;
        }
        let now = crate::motion::now();
        if self.next_poll.is_some_and(|t| now < t) {
            return;
        }
        self.poll(app);
        let showing = crate::motion::on_screen(app, &self.ctl);
        let every = match (self.state, showing) {
            (MediaState::Opening, _) => 50,
            (_, true) => POLL_MS,
            (_, false) => 1000,
        };
        self.next_poll = Some(now + Duration::from_millis(every));
        if showing && matches!(self.state, MediaState::Opening | MediaState::Playing) {
            crate::motion::request_frame(Duration::from_millis(every));
        }
    }
    fn loaded(&mut self, _app: &mut App) {
        self.pending_open = !self.file_name.is_empty();
    }
    fn before_destruction(&mut self, _app: &mut App) {
        if let Some(mut b) = self.backend.take() {
            b.close();
        }
    }
}

/// The colors of the transport bar and the picture's area.
struct Palette {
    video: Color,
    video_text: Color,
    bar: Color,
    text: Color,
    accent: Color,
    on_accent: Color,
    track: Color,
    thumb: Color,
    thumb_edge: Color,
}

fn palette(info: &PaintInfo) -> Palette {
    use crate::visuals::{hc, mix};
    if hc() {
        let text = if info.enabled {
            Color::BTN_TEXT
        } else {
            Color::GRAY_TEXT
        };
        return Palette {
            video: Color::WINDOW,
            video_text: Color::WINDOW_TEXT,
            bar: Color::BTN_FACE,
            text,
            accent: if info.enabled {
                Color::HIGHLIGHT
            } else {
                Color::GRAY_TEXT
            },
            on_accent: Color::HIGHLIGHT_TEXT,
            track: text,
            thumb: Color::BTN_FACE,
            thumb_edge: text,
        };
    }
    let dark = crate::styles::is_dark();
    let bar = mix(
        info.color,
        Color::WINDOW_TEXT,
        if dark { 0.06 } else { 0.035 },
    );
    let text = if info.enabled {
        Color::WINDOW_TEXT
    } else {
        Color::GRAY_TEXT
    };
    let accent = if !info.enabled {
        Color::GRAY_TEXT
    } else {
        crate::visuals::focus_ring_color()
    };
    Palette {
        video: Color::Rgb(14, 14, 16),
        video_text: Color::Rgb(232, 232, 232),
        bar,
        text,
        accent,
        on_accent: if dark {
            Color::Rgb(20, 20, 20)
        } else {
            Color::WHITE
        },
        track: mix(bar, Color::WINDOW_TEXT, 0.22),
        thumb: if dark {
            Color::Rgb(69, 69, 69)
        } else {
            Color::WHITE
        },
        thumb_edge: mix(bar, Color::WINDOW_TEXT, if dark { 0.3 } else { 0.25 }),
    }
}

/// Points of a 24-unit icon box placed in `r`.
fn icon_pt(r: Rect, x: f64, y: f64) -> PointF {
    let s = f64::from(r.width().min(r.height()));
    let ox = f64::from(r.left) + (f64::from(r.width()) - s) / 2.0;
    let oy = f64::from(r.top) + (f64::from(r.height()) - s) / 2.0;
    (ox + x * s / 24.0, oy + y * s / 24.0)
}

fn stroke(c: &mut dyn Canvas, pts: &[PointF], width: i32, color: Color) {
    let pen = crate::graphics::Pen::new(color, width);
    let outline = crate::graphics::stroke_outline(pts, false, &pen);
    c.fill_path(&outline, color, FillRule::NonZero);
}

fn draw_play_glyph(c: &mut dyn Canvas, r: Rect, playing: bool, color: Color) {
    let p = |x, y| icon_pt(r, x, y);
    if playing {
        c.fill_path(
            &[round_rect_path(
                p(7.0, 5.5).0,
                p(7.0, 5.5).1,
                p(10.5, 18.5).0,
                p(10.5, 18.5).1,
                1.0,
                1.0,
            )],
            color,
            FillRule::NonZero,
        );
        c.fill_path(
            &[round_rect_path(
                p(13.5, 5.5).0,
                p(13.5, 5.5).1,
                p(17.0, 18.5).0,
                p(17.0, 18.5).1,
                1.0,
                1.0,
            )],
            color,
            FillRule::NonZero,
        );
    } else {
        c.fill_path(
            &[vec![p(8.5, 5.5), p(18.5, 12.0), p(8.5, 18.5)]],
            color,
            FillRule::NonZero,
        );
    }
}

fn draw_speaker(c: &mut dyn Canvas, r: Rect, muted: bool, level: i32, color: Color) {
    let p = |x, y| icon_pt(r, x, y);
    c.fill_path(
        &[vec![
            p(3.5, 9.0),
            p(7.5, 9.0),
            p(12.5, 4.5),
            p(12.5, 19.5),
            p(7.5, 15.0),
            p(3.5, 15.0),
        ]],
        color,
        FillRule::NonZero,
    );
    let w = (f64::from(r.width()) / 14.0).round().max(1.0) as i32;
    if muted {
        stroke(c, &[p(15.5, 9.0), p(21.0, 15.0)], w, color);
        stroke(c, &[p(21.0, 9.0), p(15.5, 15.0)], w, color);
        return;
    }
    let (cx, cy) = p(12.5, 12.0);
    let unit = f64::from(r.width().min(r.height())) / 24.0;
    let a = std::f64::consts::FRAC_PI_4;
    if level > 0 {
        stroke(
            c,
            &crate::graphics::arc_points((cx, cy), (4.0 * unit, 4.0 * unit), -a, a),
            w,
            color,
        );
    }
    if level > 50 {
        stroke(
            c,
            &crate::graphics::arc_points((cx, cy), (7.5 * unit, 7.5 * unit), -a, a),
            w,
            color,
        );
    }
}

impl Control for MediaPlayer {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, shift: ShiftState) -> bool {
        shift.is_empty()
            && matches!(
                key,
                VirtualKey::LEFT
                    | VirtualKey::RIGHT
                    | VirtualKey::UP
                    | VirtualKey::DOWN
                    | VirtualKey::HOME
                    | VirtualKey::END
            )
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        if !args.shift.is_empty() {
            return;
        }
        let handled = match key {
            VirtualKey::SPACE | VirtualKey(0x4B) => {
                self.toggle_play(app);
                true
            }
            VirtualKey::LEFT => {
                self.seek(app, self.position - SEEK_STEP_MS);
                true
            }
            VirtualKey::RIGHT => {
                self.seek(app, self.position + SEEK_STEP_MS);
                true
            }
            VirtualKey::HOME => {
                self.seek(app, 0);
                true
            }
            VirtualKey::END => {
                self.seek(app, self.duration);
                true
            }
            VirtualKey::UP => {
                self.set_volume(self.volume + 5);
                true
            }
            VirtualKey::DOWN => {
                self.set_volume(self.volume - 5);
                true
            }
            VirtualKey(0x4D) => {
                self.set_muted(!self.muted);
                true
            }
            _ => false,
        };
        if handled {
            args.key = None;
        }
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left || !self.ctl.enabled() {
            return;
        }
        let font = app.effective_font(self.ctl.base.id());
        let p = Point::new(args.x, args.y);
        match self.part_at(app.metrics(), &font, p) {
            Some(TransportPart::Play) => self.toggle_play(app),
            Some(TransportPart::Mute) => self.set_muted(!self.muted),
            Some(TransportPart::Slider) => {
                if let Some(l) = self.transport_layout(app.metrics(), &font) {
                    self.dragging = true;
                    let ms = self.position_at(l.track, args.x);
                    self.seek(app, ms);
                }
            }
            None => {}
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let font = app.effective_font(self.ctl.base.id());
        if self.dragging {
            if let Some(l) = self.transport_layout(app.metrics(), &font) {
                let ms = self.position_at(l.track, args.x);
                self.seek(app, ms);
            }
            return;
        }
        let hot = self
            .part_at(app.metrics(), &font, Point::new(args.x, args.y))
            .map(TransportPart::index);
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, hot);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.dragging = false;
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, None);
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled && args.delta != 0 {
            self.set_volume(self.volume + if args.delta > 0 { 5 } else { -5 });
            args.handled = true;
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        let pal = palette(info);
        let font = &info.font;
        if c.character_cell().is_some() {
            c.fill_rect(r, info.color);
            let top = match self.state {
                MediaState::Error => self.error_text.clone(),
                MediaState::Closed if self.file_name.is_empty() => "(no media)".into(),
                _ => self
                    .file_name
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or_default()
                    .to_string(),
            };
            c.text_out(Point::new(0, 0), &top, font, pal.text);
            if self.show_controls {
                let cell = c.character_cell().unwrap_or(Size::new(1, 1));
                let play = if self.state == MediaState::Playing {
                    "[||]"
                } else {
                    "[>]"
                };
                let mute = if self.muted { "[x]" } else { "[)]" };
                c.text_out(
                    Point::new(0, r.bottom - cell.cy),
                    &format!("{play} {} {mute}", self.time_text()),
                    font,
                    pal.text,
                );
            }
            return;
        }
        let old_aa = c.set_antialias(true);
        // The picture's area: the video window covers it while there is
        // a picture; otherwise what the player is doing.
        let v = self.video_rect();
        if !v.is_empty() {
            c.fill_rect(v, pal.video);
            let (cx, cy) = (v.left + v.width() / 2, v.top + v.height() / 2);
            match self.state {
                MediaState::Error => {
                    let s = 32.min(v.height() / 3).max(12);
                    let text_h = c.text_height(font);
                    let icon = Rect::bounds(cx - s / 2, cy - s / 2 - text_h, s, s);
                    crate::iconhook::draw_icon(c, "warning", icon, pal.video_text);
                    let tr = Rect::new(v.left + 16, icon.bottom + 8, v.right - 16, v.bottom - 4);
                    let style = crate::graphics::TextStyle {
                        alignment: Alignment::Center,
                        word_break: true,
                        ..Default::default()
                    };
                    crate::graphics::draw_text(
                        c,
                        tr,
                        &self.error_text,
                        font,
                        pal.video_text,
                        &style,
                        false,
                    );
                }
                MediaState::Opening => {
                    c.text_rect(
                        v,
                        "Opening\u{2026}",
                        font,
                        pal.video_text,
                        Alignment::Center,
                        TextLayout::Center,
                    );
                }
                MediaState::Closed if self.file_name.is_empty() => {
                    let msg = if self.ctl.base.is_designing() {
                        "MediaPlayer: set FileName"
                    } else {
                        "No media"
                    };
                    c.text_rect(
                        v,
                        msg,
                        font,
                        crate::visuals::mix(pal.video, pal.video_text, 0.7),
                        Alignment::Center,
                        TextLayout::Center,
                    );
                }
                MediaState::Playing => {
                    if !self.has_video {
                        let name = self
                            .file_name
                            .rsplit(['/', '\\'])
                            .next()
                            .unwrap_or_default();
                        c.text_rect(
                            v,
                            name,
                            font,
                            pal.video_text,
                            Alignment::Center,
                            TextLayout::Center,
                        );
                    }
                }
                _ => {
                    // A big round play sign.
                    let d = 56.min(v.height() - 16).min(v.width() - 16);
                    if d >= 20 {
                        let hot = self.hover.level(TransportPart::Play.index());
                        let ring = Rect::bounds(cx - d / 2, cy - d / 2, d, d);
                        let fill = if crate::visuals::hc() {
                            pal.video
                        } else {
                            crate::visuals::mix(pal.video, Color::WHITE, 0.16 + 0.06 * hot)
                        };
                        c.fill_path(
                            &[ellipse_path(
                                f64::from(ring.left),
                                f64::from(ring.top),
                                f64::from(ring.right),
                                f64::from(ring.bottom),
                            )],
                            fill,
                            FillRule::NonZero,
                        );
                        if crate::visuals::hc() {
                            c.ellipse(ring, pal.video_text);
                        }
                        let g = ring.inflate(-d / 5, -d / 5);
                        draw_play_glyph(c, g.offset(d / 28, 0), false, pal.video_text);
                    }
                }
            }
        }
        if let Some(l) = self.transport_layout(c, font) {
            c.fill_rect(l.bar, pal.bar);
            if crate::visuals::hc() {
                c.fill_rect(
                    Rect::new(l.bar.left, l.bar.top, l.bar.right, l.bar.top + 1),
                    pal.text,
                );
            }
            // Nothing to play (no file, an error): play, slider and time
            // grayed; mute still works.
            let live = info.enabled && (self.is_open() || self.state == MediaState::Opening);
            let pal = if live {
                palette(info)
            } else {
                palette(&PaintInfo {
                    enabled: false,
                    ..info.clone()
                })
            };
            let hot = |p: TransportPart| {
                if live || (p == TransportPart::Mute && info.enabled) {
                    self.hover.level(p.index())
                } else {
                    0.0
                }
            };
            // Play/pause: an accent disc.
            let ph = hot(TransportPart::Play);
            let fill = if crate::visuals::hc() {
                if ph >= 0.5 { Color::HIGHLIGHT } else { pal.bar }
            } else {
                crate::visuals::mix(pal.accent, Color::WINDOW_TEXT, 0.15 * ph)
            };
            let pr = l.play;
            c.fill_path(
                &[ellipse_path(
                    f64::from(pr.left),
                    f64::from(pr.top),
                    f64::from(pr.right),
                    f64::from(pr.bottom),
                )],
                fill,
                FillRule::NonZero,
            );
            let glyph_color = if crate::visuals::hc() {
                if ph >= 0.5 {
                    Color::HIGHLIGHT_TEXT
                } else {
                    pal.text
                }
            } else {
                pal.on_accent
            };
            if crate::visuals::hc() && ph < 0.5 {
                c.ellipse(pr, pal.text);
            }
            let playing = self.state == MediaState::Playing
                || (self.state == MediaState::Opening && self.want_play);
            let g = pr.inflate(-6, -6);
            draw_play_glyph(
                c,
                if playing { g } else { g.offset(1, 0) },
                playing,
                glyph_color,
            );
            // The slider.
            let t = l.track;
            if t.width() > 0 {
                let sh = hot(TransportPart::Slider);
                let (l0, t0, r0, b0) = (
                    f64::from(t.left),
                    f64::from(t.top),
                    f64::from(t.right),
                    f64::from(t.bottom),
                );
                c.fill_path(
                    &[round_rect_path(l0, t0, r0, b0, 2.0, 2.0)],
                    pal.track,
                    FillRule::NonZero,
                );
                let x = self.thumb_x(t);
                if x > t.left {
                    c.fill_path(
                        &[round_rect_path(l0, t0, f64::from(x), b0, 2.0, 2.0)],
                        pal.accent,
                        FillRule::NonZero,
                    );
                }
                let cy = f64::from(t.top + t.bottom) / 2.0;
                let xf = f64::from(x);
                let disc = |c: &mut dyn Canvas, rad: f64, color: Color| {
                    c.fill_path(
                        &[ellipse_path(xf - rad, cy - rad, xf + rad, cy + rad)],
                        color,
                        FillRule::NonZero,
                    )
                };
                disc(c, 8.0, pal.thumb_edge);
                disc(c, 7.0, pal.thumb);
                disc(
                    c,
                    if self.dragging { 3.0 } else { 3.5 + 1.0 * sh },
                    pal.accent,
                );
            }
            if !l.time.is_empty() {
                c.text_rect(
                    l.time,
                    &self.time_text(),
                    font,
                    pal.text,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
            // Mute: a speaker, a rounded square behind it when hot.
            let mh = hot(TransportPart::Mute);
            let mr = l.mute;
            if crate::visuals::hc() {
                if mh >= 0.5 {
                    c.frame_rect(mr, Color::HIGHLIGHT);
                }
            } else if mh > 0.0 {
                let back = crate::visuals::mix(pal.bar, Color::WINDOW_TEXT, 0.09 * mh);
                c.fill_path(
                    &[round_rect_path(
                        f64::from(mr.left),
                        f64::from(mr.top),
                        f64::from(mr.right),
                        f64::from(mr.bottom),
                        4.0,
                        4.0,
                    )],
                    back,
                    FillRule::NonZero,
                );
            }
            draw_speaker(
                c,
                mr.inflate(-5, -5),
                self.muted,
                self.volume,
                palette(info).text,
            );
            crate::visuals::focus_ring(c, info, l.bar, 0);
        } else {
            crate::visuals::focus_ring(c, info, r, 0);
        }
        // High contrast: every boundary visible.
        if crate::visuals::hc() {
            c.frame_rect(r, Color::WINDOW_TEXT);
        }
        c.set_antialias(old_aa);
    }
}

crate::published! {
    impl MediaPlayer {
        @base ctl;
        #[meta(editor = "file", filter = "Media files (*.mp3;*.wav;*.ogg;*.flac;*.mp4;*.mkv;*.avi;*.webm)|*.mp3;*.wav;*.ogg;*.flac;*.mp4;*.mkv;*.avi;*.webm|All files (*.*)|*.*")] FileName: Str { get(s) s.file_name.clone(); set(s, v) s.set_file_name(v); }
        AutoPlay: Bool (auto_play, set_auto_play);
        Loop: Bool (looped, set_looped);
        Volume: Int { get(s) s.volume; set(s, v) { let v: i64 = v; s.set_volume(v.clamp(0, 100) as i32) }; }
        Muted: Bool { get(s) s.muted; set(s, v) s.set_muted(v); }
        ShowControls: Bool { get(s) s.show_controls; set(s, v) s.set_show_controls(v); }
        Stretch: Bool { get(s) s.stretch; set(s, v) s.set_stretch(v); }
        #[nostore] State: Ident { get(s) s.state; set(s, v) { let _: MediaState = v; }; }
        #[nostore] Position: Int { get(s) s.position; set(s, v) s.set_position(v); }
        #[nostore] Duration: Int { get(s) s.duration; set(s, v) { let _: i64 = v; }; }
        #[nostore] ErrorText: Str { get(s) s.error_text.clone(); set(s, v) { let _: String = v; }; }
        OnEnded: Event (on_ended);
        OnError: Event (on_error);
        OnPositionChanged: Event (on_position_changed);
        OnStateChange: Event (on_state_change);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    crate::event::register_args_type::<MediaErrorArgs>("ccl::media::MediaErrorArgs");
    classes.register::<MediaPlayer>();
}

/// What screen readers get: the player is a pane whose value is its
/// state and time; its items are the play/pause button, the position
/// slider (seconds) and the mute toggle.
#[cfg(feature = "accessibility")]
pub(crate) fn register_accessibility() {
    use crate::access::tree::{
        AccessAction, AccessActions, AccessibleItem, NumericValue, set_class_accessible_action,
        set_class_accessible_items,
    };
    use crate::access::{AccessibleRole as R, set_class_accessible_info};
    set_class_accessible_info::<MediaPlayer>(|m, _app, info| {
        if info.name.is_empty() {
            info.name = "Media player".into();
        }
        info.value = Some(m.state_text());
    });
    set_class_accessible_items::<MediaPlayer>(|m, app, out| {
        let font = app.effective_font(m.ctl.base.id());
        let Some(l) = m.transport_layout(app.metrics(), &font) else {
            return;
        };
        let playing = m.state == MediaState::Playing;
        out.push(
            AccessibleItem::new(0, R::PushButton, if playing { "Pause" } else { "Play" })
                .with_bounds(l.play)
                .with_actions(AccessActions::CLICK),
        );
        let mut slider = AccessibleItem::new(1, R::Slider, "Position")
            .with_bounds(l.track.inflate(0, 8))
            .with_actions(AccessActions(
                AccessActions::SET_VALUE.0
                    | AccessActions::INCREMENT.0
                    | AccessActions::DECREMENT.0,
            ));
        slider.value = Some(format!(
            "{} of {}",
            format_time(m.position),
            format_time(m.duration)
        ));
        slider.numeric = Some(NumericValue {
            value: m.position as f64 / 1000.0,
            min: 0.0,
            max: m.duration as f64 / 1000.0,
            step: SEEK_STEP_MS as f64 / 1000.0,
        });
        out.push(slider);
        let mut mute = AccessibleItem::new(2, R::CheckButton, "Mute")
            .with_bounds(l.mute)
            .with_actions(AccessActions::CLICK);
        mute.states.checked = Some(m.muted);
        out.push(mute);
    });
    set_class_accessible_action::<MediaPlayer>(|m, app, item, a| match (item?, a) {
        (0, AccessAction::Click) => {
            m.toggle_play(app);
            Some(true)
        }
        (1, AccessAction::SetNumericValue(v)) => {
            m.seek(app, (v * 1000.0).round() as i64);
            Some(true)
        }
        (1, AccessAction::Increment) => {
            m.seek(app, m.position + SEEK_STEP_MS);
            Some(true)
        }
        (1, AccessAction::Decrement) => {
            m.seek(app, m.position - SEEK_STEP_MS);
            Some(true)
        }
        (2, AccessAction::Click) => {
            m.set_muted(!m.muted);
            Some(true)
        }
        _ => Some(false),
    });
}
