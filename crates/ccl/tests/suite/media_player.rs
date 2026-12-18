//! `MediaPlayer` (feature `media-player`): the state machine over a fake
//! backend (opening, auto play, pause, stop, seek, the end, looping,
//! errors, volume and mute), polling only while playing and on screen
//! (with the fake clock of `ccl::motion`), the transport bar's hit testing
//! and keys, streaming and accessibility; on Windows the Media Foundation
//! backend opens the tiny fixture clip headless.
//!
//! `media_player_render` (ignored) paints the player at 192 DPI in light,
//! dark and high contrast: `cargo test -p ccl --test suite --features
//! media-player media_player_render -- --ignored`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use ccl::access::AccessibleRole as R;
use ccl::access::tree::{AccessAction, build_control_tree, perform_action};
use ccl::media::{BackendEvent, MediaBackend, MediaPlayer, MediaState, TransportPart};
use ccl::prelude::*;

// ---------------------------------------------------------------------------
// A fake engine
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Fake {
    log: Vec<String>,
    events: Vec<BackendEvent>,
    position: i64,
    duration: i64,
    has_video: bool,
    volume: f64,
    muted: bool,
    open_error: Option<String>,
    polls: usize,
    video: Option<(Option<usize>, Rect, Rect, bool)>,
}

struct FakeBackend(Rc<RefCell<Fake>>);

impl MediaBackend for FakeBackend {
    fn open(&mut self, url: &str) -> Result<(), String> {
        let mut f = self.0.borrow_mut();
        if let Some(e) = f.open_error.clone() {
            return Err(e);
        }
        f.log.push(format!("open {url}"));
        let (d, v) = (f.duration, f.has_video);
        f.events.push(BackendEvent::Opened {
            duration_ms: d,
            has_video: v,
        });
        Ok(())
    }
    fn play(&mut self) {
        self.0.borrow_mut().log.push("play".into());
    }
    fn pause(&mut self) {
        self.0.borrow_mut().log.push("pause".into());
    }
    fn stop(&mut self) {
        let mut f = self.0.borrow_mut();
        f.log.push("stop".into());
        f.position = 0;
    }
    fn seek(&mut self, ms: i64) {
        let mut f = self.0.borrow_mut();
        f.log.push(format!("seek {ms}"));
        f.position = ms;
    }
    fn position(&mut self) -> i64 {
        self.0.borrow().position
    }
    fn duration(&mut self) -> i64 {
        self.0.borrow().duration
    }
    fn set_volume(&mut self, v: f64) {
        self.0.borrow_mut().volume = v;
    }
    fn set_muted(&mut self, m: bool) {
        self.0.borrow_mut().muted = m;
    }
    fn set_video_window(&mut self, parent: Option<usize>, rect: Rect, clip: Rect, visible: bool) {
        self.0.borrow_mut().video = Some((parent, rect, clip, visible));
    }
    fn poll(&mut self) -> Vec<BackendEvent> {
        let mut f = self.0.borrow_mut();
        f.polls += 1;
        std::mem::take(&mut f.events)
    }
    fn close(&mut self) {
        self.0.borrow_mut().log.push("close".into());
    }
}

struct Rig {
    app: App,
    form: ComponentId,
    p: Handle<MediaPlayer>,
    fake: Rc<RefCell<Fake>>,
}

fn rig() -> Rig {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    app.control_mut(f).unwrap().ctl_mut().set_size(400, 300);
    let p = app.create_control::<MediaPlayer>(Some(f.id()), f.id());
    app.control_mut(p)
        .unwrap()
        .ctl_mut()
        .set_bounds(10, 10, 320, 220);
    app.control_mut(p).unwrap().ctl_mut().set_name("Player1");
    let fake = Rc::new(RefCell::new(Fake {
        duration: 10_000,
        volume: -1.0,
        ..Default::default()
    }));
    app[p].set_backend(Box::new(FakeBackend(fake.clone())));
    app.show_form(f.id());
    Rig {
        app,
        form: f.id(),
        p,
        fake,
    }
}

impl Rig {
    fn with(&mut self, f: impl FnOnce(&mut App, &mut MediaPlayer)) {
        self.app.with_taken_as::<MediaPlayer, _>(self.p.id(), f);
    }
    fn open(&mut self, file: &str) {
        self.app[self.p].set_file_name(file);
        self.with(|app, m| m.open(app));
    }
    fn log(&self) -> Vec<String> {
        self.fake.borrow().log.clone()
    }
    fn count(&mut self, which: &str) -> Rc<Cell<usize>> {
        let n = Rc::new(Cell::new(0));
        let c = n.clone();
        let h = move |_: &mut App, _: &mut dyn ccl::component::Component, _: &mut ()| {
            c.set(c.get() + 1)
        };
        match which {
            "state" => {
                self.app[self.p].on_state_change.set(h);
            }
            "position" => {
                self.app[self.p].on_position_changed.set(h);
            }
            "ended" => {
                self.app[self.p].on_ended.set(h);
            }
            _ => unreachable!(),
        }
        n
    }
}

/// Runs the tests that move the fake clock with it frozen, and lets it go after.
struct FakeClock;
impl FakeClock {
    fn start() -> Self {
        let t = Instant::now();
        ccl::motion::set_fake_now(Some(t));
        FakeClock
    }
    fn advance(&self, ms: u64) {
        ccl::motion::advance_fake(Duration::from_millis(ms));
    }
}
impl Drop for FakeClock {
    fn drop(&mut self) {
        ccl::motion::set_fake_now(None);
    }
}

// ---------------------------------------------------------------------------
// The state machine
// ---------------------------------------------------------------------------

#[test]
fn media_player_opens_and_auto_plays() {
    let mut r = rig();
    let states = r.count("state");
    assert_eq!(r.app[r.p].state(), MediaState::Closed);
    r.app[r.p].set_auto_play(true);
    r.open("clip.mp4");
    assert_eq!(r.app[r.p].state(), MediaState::Playing);
    assert_eq!(r.app[r.p].duration(), 10_000);
    assert_eq!(r.log(), ["close", "open clip.mp4", "play"]);
    // Opening, stopped (open), playing.
    assert_eq!(states.get(), 3);
    // Settings reach the engine as it opens.
    assert_eq!(r.fake.borrow().volume, 1.0);
}

#[test]
fn media_player_plays_pauses_seeks_and_stops() {
    let mut r = rig();
    let positions = r.count("position");
    r.open("clip.mp4");
    assert_eq!(
        r.app[r.p].state(),
        MediaState::Stopped,
        "no AutoPlay: stopped once open"
    );
    r.with(|app, m| m.play(app));
    assert_eq!(r.app[r.p].state(), MediaState::Playing);
    r.with(|app, m| m.pause(app));
    assert_eq!(r.app[r.p].state(), MediaState::Paused);
    r.with(|app, m| m.seek(app, 1500));
    assert_eq!((r.app[r.p].position(), positions.get()), (1500, 1));
    r.with(|app, m| m.seek(app, 99_000));
    assert_eq!(r.app[r.p].position(), 10_000, "clamped to the length");
    r.with(|app, m| m.toggle_play(app));
    assert_eq!(r.app[r.p].state(), MediaState::Playing);
    r.with(|app, m| m.stop(app));
    assert_eq!(
        (r.app[r.p].state(), r.app[r.p].position()),
        (MediaState::Stopped, 0)
    );
    assert!(
        r.log().ends_with(&[
            "play".into(),
            "pause".into(),
            "seek 1500".into(),
            "seek 10000".into(),
            "seek 0".into(),
            "play".into(),
            "stop".into()
        ]),
        "{:?}",
        r.log()
    );
    r.with(|app, m| m.close(app));
    assert_eq!(r.app[r.p].state(), MediaState::Closed);
}

#[test]
fn media_player_play_while_opening_waits_for_the_file() {
    let mut r = rig();
    // An engine that answers later.
    struct Slow(Rc<RefCell<Fake>>);
    impl MediaBackend for Slow {
        fn open(&mut self, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn play(&mut self) {
            self.0.borrow_mut().log.push("play".into());
        }
        fn pause(&mut self) {}
        fn stop(&mut self) {}
        fn seek(&mut self, _: i64) {}
        fn position(&mut self) -> i64 {
            0
        }
        fn duration(&mut self) -> i64 {
            0
        }
        fn set_volume(&mut self, _: f64) {}
        fn set_muted(&mut self, _: bool) {}
        fn poll(&mut self) -> Vec<BackendEvent> {
            std::mem::take(&mut self.0.borrow_mut().events)
        }
        fn close(&mut self) {}
    }
    r.app[r.p].set_backend(Box::new(Slow(r.fake.clone())));
    r.open("slow.mp4");
    assert_eq!(r.app[r.p].state(), MediaState::Opening);
    r.with(|app, m| m.play(app));
    assert_eq!(r.app[r.p].state(), MediaState::Opening);
    r.fake.borrow_mut().events.push(BackendEvent::Opened {
        duration_ms: 4000,
        has_video: true,
    });
    r.with(|app, m| m.poll(app));
    assert_eq!(r.app[r.p].state(), MediaState::Playing);
    assert_eq!(r.log().iter().filter(|l| *l == "play").count(), 1);
    assert!(r.app[r.p].has_video());
}

#[test]
fn media_player_end_fires_on_ended_and_loop_starts_over() {
    let clock = FakeClock::start();
    let mut r = rig();
    let ended = r.count("ended");
    r.open("clip.mp4");
    r.with(|app, m| m.play(app));
    r.fake.borrow_mut().events.push(BackendEvent::Ended);
    r.app.idle();
    assert_eq!(r.app[r.p].state(), MediaState::Ended);
    assert_eq!((r.app[r.p].position(), ended.get()), (10_000, 1));
    // Play again: from the start.
    r.with(|app, m| m.play(app));
    assert_eq!(
        (r.app[r.p].state(), r.app[r.p].position()),
        (MediaState::Playing, 0)
    );
    assert!(r.log().ends_with(&["seek 0".into(), "play".into()]));
    // Looping: no end, back to the start, still playing.
    r.app[r.p].set_looped(true);
    r.fake.borrow_mut().events.push(BackendEvent::Ended);
    clock.advance(300);
    r.app.idle();
    assert_eq!(r.app[r.p].state(), MediaState::Playing);
    assert_eq!(ended.get(), 1);
    assert!(
        r.log().ends_with(&["seek 0".into(), "play".into()]),
        "{:?}",
        r.log()
    );
}

#[test]
fn media_player_errors_fire_on_error_with_the_text() {
    let mut r = rig();
    let msg = Rc::new(RefCell::new(String::new()));
    let m2 = msg.clone();
    r.app[r.p]
        .on_error
        .set(move |_, _, a| *m2.borrow_mut() = a.message.clone());
    r.fake.borrow_mut().open_error = Some("The file nope.mp4 was not found.".into());
    r.open("nope.mp4");
    assert_eq!(r.app[r.p].state(), MediaState::Error);
    assert_eq!(r.app[r.p].error_text(), "The file nope.mp4 was not found.");
    assert_eq!(*msg.borrow(), "The file nope.mp4 was not found.");
    // An error while playing.
    r.fake.borrow_mut().open_error = None;
    r.open("clip.mp4");
    assert!(
        r.app[r.p].error_text().is_empty(),
        "a new file clears the error"
    );
    r.with(|app, m| m.play(app));
    r.fake
        .borrow_mut()
        .events
        .push(BackendEvent::Error("decoder failed".into()));
    r.with(|app, m| m.poll(app));
    assert_eq!(
        (r.app[r.p].state(), r.app[r.p].error_text()),
        (MediaState::Error, "decoder failed")
    );
    // Play does nothing in the error state.
    r.with(|app, m| m.play(app));
    assert_eq!(r.app[r.p].state(), MediaState::Error);
}

#[test]
fn media_player_without_a_backend_says_why() {
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    let p = app.create_control::<MediaPlayer>(Some(f.id()), f.id());
    ccl::media::set_backend_factory(Some(Rc::new(|| {
        Err(
            "Video playback needs GStreamer 1.x (libgstreamer-1.0.so.0), which is not installed."
                .to_string(),
        )
    })));
    app[p].set_file_name("clip.mp4");
    // FileName opens at the next idle cycle.
    app.idle();
    ccl::media::set_backend_factory(None);
    assert_eq!(app[p].state(), MediaState::Error);
    assert!(app[p].error_text().contains("GStreamer"));
}

#[test]
fn media_player_forwards_volume_and_mute() {
    let mut r = rig();
    r.open("clip.mp4");
    r.app[r.p].set_volume(40);
    assert_eq!(r.fake.borrow().volume, 0.4);
    r.app[r.p].set_volume(250);
    assert_eq!((r.app[r.p].volume(), r.fake.borrow().volume), (100, 1.0));
    r.app[r.p].set_muted(true);
    assert!(r.fake.borrow().muted);
}

#[test]
fn media_player_polls_only_while_playing_and_on_screen() {
    let clock = FakeClock::start();
    let mut r = rig();
    let positions = r.count("position");
    r.open("clip.mp4");
    let polls = || r.fake.borrow().polls;
    let base = polls();
    // Stopped: idle cycles read nothing.
    r.app.idle();
    clock.advance(1000);
    r.app.idle();
    assert_eq!(r.fake.borrow().polls, base);
    r.with(|app, m| m.play(app));
    r.fake.borrow_mut().position = 1000;
    r.app.idle();
    assert_eq!(r.fake.borrow().polls, base + 1);
    assert_eq!((r.app[r.p].position(), positions.get()), (1000, 1));
    // Not again before the next quarter second.
    r.app.idle();
    clock.advance(100);
    r.app.idle();
    assert_eq!(r.fake.borrow().polls, base + 1);
    clock.advance(150);
    r.fake.borrow_mut().position = 1250;
    r.app.idle();
    assert_eq!((r.fake.borrow().polls, positions.get()), (base + 2, 2));
    // Hidden: once a second (to notice the end).
    r.app.control_mut(r.p).unwrap().ctl_mut().set_visible(false);
    clock.advance(250);
    r.app.idle();
    let hidden = r.fake.borrow().polls;
    clock.advance(400);
    r.app.idle();
    assert_eq!(r.fake.borrow().polls, hidden);
    clock.advance(700);
    r.app.idle();
    assert_eq!(r.fake.borrow().polls, hidden + 1);
    // Paused: nothing at all.
    r.app.control_mut(r.p).unwrap().ctl_mut().set_visible(true);
    r.with(|app, m| m.pause(app));
    let paused = r.fake.borrow().polls;
    for _ in 0..5 {
        clock.advance(1000);
        r.app.idle();
    }
    assert_eq!(r.fake.borrow().polls, paused);
}

#[test]
fn media_player_tells_the_backend_where_the_picture_goes() {
    let mut r = rig();
    r.fake.borrow_mut().has_video = true;
    r.open("clip.mp4");
    r.app.idle();
    let (_, rect, clip, visible) = r.fake.borrow().video.unwrap();
    // The control at (10, 10), the bar below the picture.
    assert_eq!(
        rect,
        Rect::bounds(10, 10, 320, 220 - ccl::media::BAR_HEIGHT)
    );
    assert_eq!(clip, rect);
    assert!(visible);
    r.app.control_mut(r.p).unwrap().ctl_mut().set_visible(false);
    r.app.idle();
    assert!(!r.fake.borrow().video.unwrap().3, "hidden with the control");
}

// ---------------------------------------------------------------------------
// The transport bar
// ---------------------------------------------------------------------------

#[test]
fn media_player_transport_bar_hit_tests_and_clicks() {
    let mut r = rig();
    r.open("clip.mp4");
    let font = Font::default();
    let l = r.app[r.p].transport_layout(r.app.metrics(), &font).unwrap();
    assert_eq!(l.bar, Rect::new(0, 220 - ccl::media::BAR_HEIGHT, 320, 220));
    assert!(
        l.play.right < l.track.left && l.track.right < l.time.left && l.time.right < l.mute.left
    );
    let centre = |r: Rect| Point::new((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    let m = r.app.metrics();
    assert_eq!(
        r.app[r.p].part_at(m, &font, centre(l.play)),
        Some(TransportPart::Play)
    );
    assert_eq!(
        r.app[r.p].part_at(m, &font, centre(l.mute)),
        Some(TransportPart::Mute)
    );
    assert_eq!(
        r.app[r.p].part_at(m, &font, centre(l.track)),
        Some(TransportPart::Slider)
    );
    assert_eq!(
        r.app[r.p].part_at(m, &font, Point::new(160, 50)),
        None,
        "the picture"
    );
    // Clicks (form coordinates: the player is at 10, 10).
    let at = |p: Point| Point::new(p.x + 10, p.y + 10);
    r.app.click_at(r.form, at(centre(l.play)));
    assert_eq!(r.app[r.p].state(), MediaState::Playing);
    r.app.click_at(
        r.form,
        at(Point::new(
            l.track.left + l.track.width() / 2,
            centre(l.track).y,
        )),
    );
    assert!(
        (r.app[r.p].position() - 5000).abs() <= 100,
        "half way: {}",
        r.app[r.p].position()
    );
    r.app.click_at(r.form, at(centre(l.mute)));
    assert!(r.app[r.p].muted());
    r.app.click_at(r.form, at(centre(l.play)));
    assert_eq!(r.app[r.p].state(), MediaState::Paused);
    // Without ShowControls there is no bar.
    r.app[r.p].set_show_controls(false);
    assert!(
        r.app[r.p]
            .transport_layout(r.app.metrics(), &font)
            .is_none()
    );
    assert_eq!(r.app[r.p].video_rect(), Rect::new(0, 0, 320, 220));
}

#[test]
fn media_player_keys_play_seek_and_change_the_volume() {
    let mut r = rig();
    r.open("clip.mp4");
    r.app.set_focus(r.p.id());
    let key = |app: &mut App, k: u16| app.key_down(VirtualKey(k), ShiftState::empty());
    key(&mut r.app, 0x20);
    assert_eq!(r.app[r.p].state(), MediaState::Playing);
    key(&mut r.app, 0x27);
    assert_eq!(r.app[r.p].position(), 5000);
    key(&mut r.app, 0x27);
    key(&mut r.app, 0x27);
    assert_eq!(r.app[r.p].position(), 10_000);
    key(&mut r.app, 0x25);
    assert_eq!(r.app[r.p].position(), 5000);
    key(&mut r.app, 0x24);
    assert_eq!(r.app[r.p].position(), 0);
    key(&mut r.app, 0x23);
    assert_eq!(r.app[r.p].position(), 10_000);
    key(&mut r.app, 0x28);
    assert_eq!(r.app[r.p].volume(), 95);
    key(&mut r.app, 0x26);
    assert_eq!(r.app[r.p].volume(), 100);
    key(&mut r.app, 0x4D);
    assert!(r.app[r.p].muted());
    key(&mut r.app, 0x4B);
    assert_eq!(r.app[r.p].state(), MediaState::Paused);
}

#[test]
fn media_player_formats_times() {
    assert_eq!(ccl::media::format_time(0), "0:00");
    assert_eq!(ccl::media::format_time(3_400), "0:03");
    assert_eq!(ccl::media::format_time(754_000), "12:34");
    assert_eq!(ccl::media::format_time(3_723_000), "1:02:03");
}

// ---------------------------------------------------------------------------
// Streaming, accessibility
// ---------------------------------------------------------------------------

#[test]
fn media_player_streams_its_settings_not_its_state() {
    let mut r = rig();
    {
        let m = &mut r.app[r.p];
        m.set_auto_play(true);
        m.set_looped(true);
        m.set_volume(70);
        m.set_muted(true);
        m.set_show_controls(false);
        m.set_stretch(true);
    }
    r.open("media/clip.mp4");
    let text = ccl::rfm::write(&r.app, r.form);
    for want in [
        "FileName = 'media/clip.mp4'",
        "AutoPlay = True",
        "Loop = True",
        "Volume = 70",
        "Muted = True",
        "ShowControls = False",
        "Stretch = True",
    ] {
        assert!(text.contains(want), "{want}\n{text}");
    }
    for runtime in ["State =", "Position =", "Duration =", "ErrorText ="] {
        assert!(!text.contains(runtime), "{runtime}\n{text}");
    }
    let f2 = r.app.create::<Form>(None);
    let res = ccl::rfm::load_into(&mut r.app, f2, &text).unwrap();
    assert!(res.warnings.is_empty(), "{:?}", res.warnings);
    let p2 = r.app.find::<MediaPlayer>(f2.id(), "Player1").unwrap();
    let m = &r.app[p2];
    assert_eq!(
        (
            m.file_name(),
            m.auto_play(),
            m.looped(),
            m.volume(),
            m.muted(),
            m.show_controls(),
            m.stretch()
        ),
        ("media/clip.mp4", true, true, 70, true, false, true)
    );
    assert_eq!(m.state(), MediaState::Closed, "loading does not open");
}

#[test]
fn media_player_is_a_pane_with_transport_items() {
    let mut r = rig();
    r.open("clip.mp4");
    r.with(|app, m| m.seek(app, 3000));
    let tree = build_control_tree(&r.app, r.p.id()).unwrap();
    let root = tree.get(tree.root).unwrap();
    assert_eq!(
        (root.info.role, root.info.name.as_str()),
        (R::Pane, "Media player")
    );
    assert_eq!(root.info.value.as_deref(), Some("Stopped, 0:03 of 0:10"));
    let items = tree.children_of(tree.root);
    let roles: Vec<_> = items
        .iter()
        .map(|n| (n.info.role, n.info.name.as_str()))
        .collect();
    assert_eq!(
        roles,
        [
            (R::PushButton, "Play"),
            (R::Slider, "Position"),
            (R::CheckButton, "Mute")
        ]
    );
    let slider = items[1];
    assert_eq!(slider.numeric.map(|n| (n.value, n.max)), Some((3.0, 10.0)));
    assert_eq!(items[2].info.states.checked, Some(false));
    // Actions: play, seek, mute.
    assert!(perform_action(
        &mut r.app,
        r.p.id(),
        Some(0),
        &AccessAction::Click
    ));
    assert_eq!(r.app[r.p].state(), MediaState::Playing);
    assert!(perform_action(
        &mut r.app,
        r.p.id(),
        Some(1),
        &AccessAction::SetNumericValue(7.0)
    ));
    assert_eq!(r.app[r.p].position(), 7000);
    assert!(perform_action(
        &mut r.app,
        r.p.id(),
        Some(1),
        &AccessAction::Decrement
    ));
    assert_eq!(r.app[r.p].position(), 2000);
    assert!(perform_action(
        &mut r.app,
        r.p.id(),
        Some(2),
        &AccessAction::Click
    ));
    assert!(r.app[r.p].muted());
    let tree = build_control_tree(&r.app, r.p.id()).unwrap();
    assert_eq!(tree.find("Pause").map(|n| n.info.role), Some(R::PushButton));
}

// ---------------------------------------------------------------------------
// Media Foundation (Windows)
// ---------------------------------------------------------------------------

#[cfg(windows)]
fn fixture() -> String {
    format!("{}/crates/ccl/tests/suite/media/clip.mp4", ccl::SOURCE_DIR)
}

/// The 2 second fixture opens headless (no window): its length and a
/// picture are known, the player is stopped at the start.
#[cfg(windows)]
#[test]
fn media_player_media_foundation_opens_the_fixture() {
    let mut b = ccl::media::platform_backend().expect("Media Foundation");
    b.open(&fixture()).unwrap();
    let ev = b.poll();
    match ev.first() {
        Some(BackendEvent::Opened {
            duration_ms,
            has_video,
        }) => {
            assert!((1900..=2100).contains(duration_ms), "{duration_ms}");
            assert!(has_video);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        b.duration(),
        *match &ev[0] {
            BackendEvent::Opened { duration_ms, .. } => duration_ms,
            _ => unreachable!(),
        }
    );
    assert!(b.position() < 100);
    b.set_volume(0.0);
    b.set_muted(true);
    b.close();
    assert!(
        b.open("C:/no/such/clip.mp4")
            .unwrap_err()
            .contains("not found")
    );
}

/// Plays the fixture to its end (sound muted), into a hidden window.
/// Needs a sound device: MFPlay's session will not run without one.
#[cfg(windows)]
#[test]
#[ignore = "external"]
fn media_player_media_foundation_plays_to_the_end() {
    let mut b = ccl::media::platform_backend().unwrap();
    // A window for the picture (never shown): with neither a window nor a
    // sound device there is nothing to play.
    {
        use ccl::widgetsets::win32::ffi::*;
        let cls: Vec<u16> = "STATIC ".encode_utf16().collect();
        let host = unsafe {
            CreateWindowExW(
                0,
                cls.as_ptr(),
                std::ptr::null(),
                0,
                0,
                0,
                200,
                200,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        b.set_video_window(
            Some(host as usize),
            Rect::bounds(0, 0, 96, 64),
            Rect::bounds(0, 0, 96, 64),
            false,
        );
    }
    b.open(&fixture()).unwrap();
    b.set_muted(true);
    b.poll();
    b.play();
    let start = Instant::now();
    let mut ended = false;
    let mut max_pos = 0;
    let mut seen = Vec::new();
    while start.elapsed() < Duration::from_secs(8) && !ended {
        std::thread::sleep(Duration::from_millis(100));
        // The application's message loop: MFPlay works through messages
        // posted to the thread that made the player.
        unsafe {
            use ccl::widgetsets::win32::ffi::*;
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        max_pos = max_pos.max(b.position());
        let ev = b.poll();
        ended = ev.contains(&BackendEvent::Ended);
        seen.extend(ev);
    }
    assert!(
        ended,
        "no end; position reached {max_pos} ms; events {seen:?}"
    );
    assert!(max_pos > 1000);
    b.close();
}

// ---------------------------------------------------------------------------
// Rendering at 192 DPI (Windows, GDI)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod render {
    use ccl::graphics::{Canvas, Image};
    use ccl::prelude::*;
    use ccl::widgetsets::win32::canvas::{GdiCanvas, GdiMetrics};
    use ccl::widgetsets::win32::ffi::*;

    /// Paints `paint` on a `lw` x `lh` (logical) bitmap at `dpi`.
    pub fn render(lw: i32, lh: i32, dpi: i32, paint: impl FnOnce(&mut dyn Canvas)) -> Image {
        let metrics = GdiMetrics::with_dpi(dpi);
        let (w, h) = (metrics.dev(lw), metrics.dev(lh));
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(std::ptr::null_mut(), screen);
            let info = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            let old = SelectObject(dc, bmp);
            {
                let mut c = GdiCanvas::new(dc, &metrics);
                paint(&mut c);
            }
            GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
            let mut img = Image::new(w, h);
            for (i, p) in px.iter().enumerate() {
                img.pixels[i] = 0xFF00_0000 | (p & 0x00FF_FFFF);
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            img
        }
    }

    /// Paints control `id` at `at`, as focused or not.
    pub fn paint_control(app: &App, id: ComponentId, c: &mut dyn Canvas, at: Point, focused: bool) {
        let Some(ctl) = app.control(id) else { return };
        let mut info = app.paint_info(id).unwrap();
        info.focused = focused;
        let b = Rect::bounds(at.x, at.y, ctl.ctl().width(), ctl.ctl().height());
        let o = c.set_origin(Point::default());
        let clip = c.set_clip(Some(b));
        c.set_origin(at);
        c.fill_rect(Rect::new(0, 0, b.width(), b.height()), info.color);
        ctl.paint_with_app(app, c, &info);
        c.set_origin(Point::default());
        c.set_clip(clip);
        c.set_origin(o);
    }
}

/// The high contrast black colors (Windows' "High Contrast Black").
#[cfg(windows)]
fn hc_black_style() -> ccl::styles::Style {
    use ccl::types::SystemColor as S;
    let mut st = ccl::styles::Style::new("HC Test Black", true);
    for s in S::ALL {
        let v: u32 = match s {
            S::Highlight | S::MenuHighlight | S::Accent => 0x1AEBFF,
            S::HighlightText => 0x000000,
            S::GrayText => 0x3FF23F,
            S::HotLight => 0xFFFF00,
            S::BtnText
            | S::WindowText
            | S::MenuText
            | S::InfoText
            | S::CaptionText
            | S::InactiveCaptionText => 0xFFFFFF,
            S::BtnShadow
            | S::BtnHighlight
            | S::WindowFrame
            | S::ActiveBorder
            | S::InactiveBorder
            | S::DkShadow3D
            | S::Light3D => 0xFFFFFF,
            _ => 0x000000,
        };
        st.set_color(
            *s,
            Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)),
        );
    }
    st
}

#[cfg(windows)]
#[test]
#[ignore = "tool: writes PNG screenshots (CCL_SHOTS or a temp folder)"]
fn media_player_render() {
    use ccl::visuals;
    let dir = std::env::var("CCL_MEDIA_PNG")
        .unwrap_or_else(|_| format!("{}/ccl-media-shots", std::env::temp_dir().display()));
    std::fs::create_dir_all(&dir).unwrap();
    visuals::set_motion_override(Some(false));
    let cases = [
        "paused 0:03",
        "playing",
        "hover play",
        "focus (Tab)",
        "error",
        "stopped, no picture",
    ];
    let (cw, ch) = (300, 190);
    for theme in ["light", "dark", "hc"] {
        let mut app = App::new(Box::new(ccl::widgetset::NoGui::pixel()));
        ccl::styles::bundled::register_all();
        match theme {
            "dark" => {
                visuals::set_high_contrast_override(Some(false));
                assert!(app.set_style("Windows11 Dark"));
            }
            "hc" => {
                app.register_style(hc_black_style());
                assert!(app.set_style("HC Test Black"));
                visuals::set_high_contrast_override(Some(true));
            }
            _ => {
                visuals::set_high_contrast_override(Some(false));
                app.set_style("Native");
            }
        }
        let f = app.create_form::<Form>();
        app.control_mut(f).unwrap().ctl_mut().set_size(800, 600);
        app.show_form(f.id());
        let font = Font::default();
        let cols = 3;
        let (lw, lh) = (cols * (cw + 16) + 16, 2 * (ch + 36) + 16);
        let img = render::render(lw, lh, 192, |c| {
            c.fill_rect(Rect::new(0, 0, lw, lh), Color::FORM);
            for (i, case) in cases.iter().enumerate() {
                let (x, y) = (
                    16 + (i as i32 % cols) * (cw + 16),
                    8 + (i as i32 / cols) * (ch + 36),
                );
                c.text_out(Point::new(x, y), case, &font, Color::WINDOW_TEXT);
                let p = app.create_control::<MediaPlayer>(Some(f.id()), f.id());
                app.control_mut(p)
                    .unwrap()
                    .ctl_mut()
                    .set_bounds(0, 0, cw, ch);
                let fake = Rc::new(RefCell::new(Fake {
                    duration: 10_000,
                    has_video: false,
                    ..Default::default()
                }));
                if *case == "error" {
                    fake.borrow_mut().open_error = Some(
                        "The file holiday.mkv cannot be played: Media Foundation does not read it."
                            .into(),
                    );
                }
                app[p].set_backend(Box::new(FakeBackend(fake)));
                if *case != "stopped, no picture" {
                    app[p].set_file_name("holiday.mp4");
                    app.with_taken_as::<MediaPlayer, _>(p.id(), |app, m| {
                        m.open(app);
                        if *case != "error" {
                            m.seek(app, 3400);
                            if *case == "playing" {
                                m.play(app);
                            }
                        }
                    });
                } else {
                    app[p].set_volume(30);
                }
                if *case == "hover play" {
                    let l = app[p].transport_layout(app.metrics(), &font).unwrap();
                    let cpt = Point::new(
                        (l.play.left + l.play.right) / 2,
                        (l.play.top + l.play.bottom) / 2,
                    );
                    app.dispatch(p.id(), Message::MouseEnter);
                    app.dispatch(
                        p.id(),
                        Message::MouseMove(MouseMoveArgs {
                            shift: ShiftState::empty(),
                            x: cpt.x,
                            y: cpt.y,
                        }),
                    );
                }
                visuals::set_focus_cues_for_paint(true);
                render::paint_control(
                    &app,
                    p.id(),
                    c,
                    Point::new(x, y + 20),
                    *case == "focus (Tab)",
                );
                app.destroy(p.id());
            }
        });
        std::fs::write(format!("{dir}/media-player-{theme}.png"), img.save_png()).unwrap();
    }
    visuals::set_high_contrast_override(None);
    visuals::set_motion_override(None);
}
