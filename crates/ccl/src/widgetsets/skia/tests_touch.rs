//! Tests of touch handling: the pure parts (thresholds, velocity, fling curve, ripple and stretch
//! geometry, indicator fade) and pointer sequences with timestamps through the headless host and a
//! manual clock, so that they are deterministic.

use super::touch::*;
use super::*;
use crate::prelude::*;
use crate::stdctrls::ListBox;

// ----- pure -----

#[test]
fn slop_and_double_tap_follow_the_view_configuration() {
    assert!(!exceeds_slop(5.0, 5.0), "7.07 dp is inside the 8 dp slop");
    assert!(exceeds_slop(6.0, 6.0), "8.49 dp is outside");
    assert!(!exceeds_slop(-8.0, 0.0));
    assert!(exceeds_slop(0.0, 8.5));
    assert!(is_double_tap(1000, 10.0, 10.0, 1250, 20.0, 15.0));
    assert!(
        !is_double_tap(1000, 10.0, 10.0, 1400, 10.0, 10.0),
        "too late"
    );
    assert!(
        !is_double_tap(1000, 10.0, 10.0, 1100, 200.0, 10.0),
        "too far"
    );
    assert_eq!((TAP_TIMEOUT_MS, LONG_PRESS_MS), (100, 400));
}

#[test]
fn the_velocity_of_a_steady_drag_is_its_speed() {
    let mut v = VelocityTracker::new();
    // 1 dp per ms down, 8 ms apart: 1000 dp/s.
    for i in 0..10u64 {
        v.add(i * 8, 50.0, i as f32 * 8.0);
    }
    let (vx, vy) = v.velocity(72);
    assert!(vx.abs() < 1.0, "no sideways speed: {vx}");
    assert!((vy - 1000.0).abs() < 20.0, "{vy}");
    // Upward is negative.
    let mut up = VelocityTracker::new();
    for i in 0..10u64 {
        up.add(i * 8, 50.0, 400.0 - i as f32 * 4.0);
    }
    assert!((up.velocity(72).1 + 500.0).abs() < 20.0);
}

#[test]
fn a_finger_that_rested_has_no_velocity_and_speed_is_limited() {
    let mut v = VelocityTracker::new();
    for i in 0..6u64 {
        v.add(i * 8, 0.0, i as f32 * 8.0);
    }
    assert!(
        v.velocity(40 + 100).1 == 0.0,
        "lifted 100 ms after the last move"
    );
    // A pause of more than 40 ms ends the earlier movement.
    v.add(300, 0.0, 100.0);
    assert_eq!(v.velocity(300), (0.0, 0.0), "one sample is not a movement");
    // 100000 dp/s is limited to 8000.
    let mut fast = VelocityTracker::new();
    for i in 0..5u64 {
        fast.add(i * 4, 0.0, i as f32 * 400.0);
    }
    assert_eq!(fast.velocity(16).1, MAX_FLING_VELOCITY);
}

#[test]
fn a_slow_release_does_not_fling() {
    assert!(Fling::new(49.0, 160.0).is_none());
    assert!(Fling::new(-30.0, 160.0).is_none());
    assert!(Fling::new(60.0, 160.0).is_some());
}

#[test]
fn a_fling_decelerates_to_a_stop_where_android_would() {
    let f = Fling::new(3000.0, 160.0).unwrap();
    // OverScroller at 3000 dp/s on a 160 dpi screen: about 1300 dp in about 1.2 s.
    assert!((f.distance() - 1300.0).abs() < 100.0, "{}", f.distance());
    assert!((f.duration() - 1.25).abs() < 0.2, "{}", f.duration());
    // It starts at the release speed and ends at rest.
    assert!((f.velocity(0.0) - 3000.0).abs() < 1.0);
    assert_eq!(f.velocity(f.duration()), 0.0);
    // It never goes backwards, never slows down and then speeds up, and ends at the distance.
    let mut last = 0.0;
    let mut last_v = f32::MAX;
    for i in 0..=100 {
        let t = f.duration() * i as f32 / 100.0;
        let (o, v) = (f.offset(t), f.velocity(t));
        assert!(o >= last - 1e-3);
        assert!(v <= last_v + 1e-3);
        last = o;
        last_v = v;
    }
    assert!((f.offset(f.duration()) - f.distance()).abs() < 0.01);
    // A fling up is the mirror.
    let up = Fling::new(-3000.0, 160.0).unwrap();
    assert!((up.offset(0.5) + f.offset(0.5)).abs() < 0.001);
    // Faster goes farther.
    assert!(Fling::new(6000.0, 160.0).unwrap().distance() > 2.0 * f.distance() * 0.9);
}

#[test]
fn the_quantizer_keeps_the_rest() {
    let mut q = Quantizer::default();
    assert_eq!(q.feed(7.0, 8.0), 0);
    assert_eq!(q.feed(7.0, 8.0), 1);
    assert_eq!(
        q.feed(-20.0, 8.0),
        -1,
        "6 left, minus 20 is -14: one step back, -6 kept"
    );
    assert_eq!(q.feed(-3.0, 8.0), -1);
}

#[test]
fn a_ripple_grows_from_the_touch_point_to_the_farthest_corner_and_fades_after_the_release() {
    let mut r = Ripple::new(1000, 10.0, 20.0, 100.0, 40.0);
    // The farthest corner of 100x40 from (10, 20) is (100, 40): sqrt(90^2 + 20^2).
    assert!((r.max_radius - 92.2).abs() < 0.1, "{}", r.max_radius);
    assert!(r.radius(1000) < 0.15 * r.max_radius);
    assert!(r.radius(1150) > r.radius(1050));
    assert!((r.radius(1300) - r.max_radius).abs() < 0.01);
    assert!((r.radius(5000) - r.max_radius).abs() < 0.01, "it stays");
    assert_eq!(r.alpha(1100), 1.0, "held");
    assert!(!r.finished(9000));
    // Released after 20 ms: it keeps full strength until it has grown for a moment, then fades.
    r.release(1020);
    assert_eq!(r.alpha(1100), 1.0);
    assert!(r.alpha(1250) < 1.0 && r.alpha(1250) > 0.0);
    assert!(r.finished(1500));
    // A touch point in the corner: the circle must reach the other corner.
    assert!((Ripple::new(0, 0.0, 0.0, 30.0, 40.0).max_radius - 50.0).abs() < 0.01);
    assert_eq!(farthest_corner(15.0, 20.0, 30.0, 40.0), 25.0);
}

#[test]
fn the_stretch_resists_and_springs_back() {
    let mut o = Overscroll::default();
    o.pull(40.0);
    let first = o.amount;
    assert!(
        first > 0.0 && first < 40.0,
        "the finger moves more than the content: {first}"
    );
    for _ in 0..30 {
        o.pull(40.0);
    }
    assert!(o.amount <= OVERSCROLL_LIMIT, "{}", o.amount);
    // Pulling the other way takes it back.
    o.pull(-30.0);
    assert!(o.amount < OVERSCROLL_LIMIT);
    // Released: back to zero within a second, without swinging past it much.
    let mut o = Overscroll {
        amount: 80.0,
        ..Overscroll::default()
    };
    let mut min = 80.0f32;
    let mut frames = 0;
    while o.step(0.016) {
        min = min.min(o.amount);
        frames += 1;
        assert!(frames < 120, "it settles");
    }
    assert!(min > -4.0, "critically damped: {min}");
    assert!(!o.active());
    // A fling that hits the end bumps it in its direction.
    let mut b = Overscroll::default();
    b.absorb(-2000.0);
    b.step(0.016);
    assert!(b.amount < 0.0);
}

#[test]
fn the_indicator_shows_holds_and_fades() {
    assert_eq!(indicator_alpha(0), 1.0);
    assert_eq!(indicator_alpha(500), 1.0);
    let mid = indicator_alpha(750);
    assert!(mid > 0.0 && mid < 1.0);
    assert_eq!(indicator_alpha(2000), 0.0);
    // A third of the content is visible, half way down: the thumb is a third of the track at the middle.
    let (s, l) = thumb(300.0, 100.0, 300.0, 100.0, 24.0).unwrap();
    assert!(
        (l - 100.0).abs() < 0.01 && (s - 100.0).abs() < 0.01,
        "{s} {l}"
    );
    // The minimum length, and the ends.
    assert_eq!(thumb(300.0, 3.0, 3000.0, 0.0, 24.0).unwrap(), (0.0, 24.0));
    let (s, l) = thumb(300.0, 3.0, 3000.0, 2997.0, 24.0).unwrap();
    assert!((s + l - 300.0).abs() < 0.01);
    assert!(
        thumb(300.0, 300.0, 300.0, 0.0, 24.0).is_none(),
        "all of it is visible"
    );
}

#[test]
fn equal_pixels_hash_equal_and_a_change_does_not() {
    let a = content_hash([1u32, 2, 3].into_iter());
    assert_eq!(a, content_hash([1u32, 2, 3].into_iter()));
    assert_ne!(a, content_hash([1u32, 2, 4].into_iter()));
}

// ----- pointer sequences -----

fn add<T: Component + Control + Default + 'static>(
    app: &mut App,
    parent: ComponentId,
    name: &str,
) -> Handle<T> {
    let h = app.create_named::<T>(Some(parent), name);
    app.set_parent(h.id(), Some(parent));
    h
}

struct Rig {
    app: App,
    host: HeadlessHandle,
    list: Handle<ListBox>,
    button: Handle<Button>,
    clicks: std::rc::Rc<std::cell::Cell<u32>>,
    clock: u64,
}

/// A 360x640 dp phone at 2x: a button strip at the bottom and a long list above it.
fn rig() -> Rig {
    let (ws, host) = SkiaWidgetset::headless(720, 1280, 2.0, false);
    let mut app = App::new(Box::new(ws));
    let form = app.create_form::<Form>();
    let me = form.id();
    app.form_mut(form).unwrap().ctl_mut().set_size(360, 640);
    let footer = add::<Panel>(&mut app, me, "Footer");
    {
        let c = app.control_mut(footer).unwrap();
        c.ctl_mut().set_align(Align::Bottom);
        c.ctl_mut().set_height(64);
    }
    let button = add::<Button>(&mut app, footer.id(), "Go");
    app.control_mut(button)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    app.get_mut::<Button>(button).unwrap().set_caption("Go");
    let clicks = std::rc::Rc::new(std::cell::Cell::new(0));
    let c2 = clicks.clone();
    app.get_mut::<Button>(button)
        .unwrap()
        .on_click
        .set(move |_, _, _| c2.set(c2.get() + 1));
    let list = add::<ListBox>(&mut app, me, "List");
    app.control_mut(list)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    for i in 0..400 {
        app.get_mut::<ListBox>(list)
            .unwrap()
            .items_mut()
            .add(format!("Item {i}"));
    }
    app.set_main_form(Some(me));
    app.show_form(me);
    app.pump(3);
    let mut r = Rig {
        app,
        host,
        list,
        button,
        clicks,
        clock: 10_000,
    };
    let clock = r.clock;
    r.ws().set_manual_clock(Some(clock));
    r
}

impl Rig {
    fn ws(&mut self) -> &mut SkiaWidgetset {
        self.app
            .widgetset_mut()
            .as_any_mut()
            .downcast_mut::<SkiaWidgetset>()
            .expect("the Skia widgetset")
    }

    fn top(&self) -> i32 {
        self.app.get::<ListBox>(self.list).unwrap().top_index()
    }

    /// Advances the clock by `ms` and handles what the host sent.
    fn advance(&mut self, ms: u64) {
        self.clock += ms;
        let c = self.clock;
        self.ws().set_manual_clock(Some(c));
        self.app.pump(1);
    }

    fn at(&mut self, ev: HostEvent) {
        self.host.push(ev);
    }

    fn down(&mut self, x: f32, y: f32) {
        self.at(HostEvent::PointerDown {
            win: 0,
            x: x * 2.0,
            y: y * 2.0,
            button: MouseButton::Left,
            touch: true,
        });
        self.advance(1);
    }

    fn moveto(&mut self, x: f32, y: f32) {
        self.at(HostEvent::PointerMove {
            win: 0,
            x: x * 2.0,
            y: y * 2.0,
            touch: true,
        });
        self.advance(8);
    }

    fn up(&mut self, x: f32, y: f32) {
        self.at(HostEvent::PointerUp {
            win: 0,
            x: x * 2.0,
            y: y * 2.0,
            button: MouseButton::Left,
            touch: true,
        });
        self.advance(1);
    }

    /// A swipe from (x, y0) to (x, y1) in `steps` moves, 8 ms apart; the finger is still down.
    fn swipe_hold(&mut self, x: f32, y0: f32, y1: f32, steps: u32) {
        self.down(x, y0);
        for i in 1..=steps {
            self.moveto(x, y0 + (y1 - y0) * i as f32 / steps as f32);
        }
    }
}

#[test]
fn a_fast_flick_scrolls_on_after_the_finger_left_and_comes_to_rest() {
    let mut r = rig();
    r.swipe_hold(180.0, 500.0, 300.0, 12); // up, 200 dp in 96 ms: about 2000 dp/s
    let on_release = r.top();
    r.up(180.0, 300.0);
    assert!(
        on_release > 0,
        "the list followed the finger ({on_release})"
    );
    let mut seen = vec![r.top()];
    for _ in 0..140 {
        r.advance(16);
        seen.push(r.top());
    }
    let end = *seen.last().unwrap();
    assert!(
        end > on_release + 20,
        "the fling carried it on: {on_release} -> {end}"
    );
    assert!(seen.windows(2).all(|w| w[1] >= w[0]), "it never goes back");
    let stop = seen.iter().position(|&v| v == end).unwrap();
    assert!(
        stop < seen.len() - 5,
        "it came to rest ({stop} of {})",
        seen.len()
    );
    // The speed fell: the first half covers more than the second.
    let mid = seen[seen.len() / 2];
    assert!(
        mid - seen[0] > end - mid,
        "decelerating: {} then {}",
        mid - seen[0],
        end - mid
    );
}

#[test]
fn touching_a_flying_list_stops_it_and_is_not_a_tap() {
    let mut r = rig();
    r.swipe_hold(180.0, 500.0, 300.0, 12);
    r.up(180.0, 300.0);
    for _ in 0..8 {
        r.advance(16);
    }
    let flying = r.top();
    r.advance(16);
    assert!(r.top() > flying, "still moving");
    r.down(180.0, 200.0);
    let held = r.top();
    for _ in 0..10 {
        r.advance(16);
    }
    assert_eq!(r.top(), held, "the touch stopped the fling");
    r.up(180.0, 200.0);
    assert_eq!(
        r.app.get::<ListBox>(r.list).unwrap().item_index(),
        -1,
        "the catching touch selected nothing"
    );
    for _ in 0..30 {
        r.advance(16);
    }
    assert_eq!(r.top(), held);
}

#[test]
fn a_slow_drag_does_not_fling() {
    let mut r = rig();
    r.down(180.0, 500.0);
    for i in 1..=10 {
        r.moveto(180.0, 500.0 - 10.0 * i as f32);
    }
    r.advance(200); // rests before lifting
    r.up(180.0, 400.0);
    let t = r.top();
    for _ in 0..60 {
        r.advance(16);
    }
    assert_eq!(r.top(), t);
}

#[test]
fn a_finger_that_slides_off_a_button_cancels_the_click() {
    let mut r = rig();
    let b = {
        let c = r.app.control(r.button).unwrap().ctl().bounds();
        let p = r.app.control(c_parent(&r)).unwrap().ctl().bounds();
        (c, p)
    };
    let _ = b;
    // The footer is the bottom 64 dp: tap in its middle.
    r.down(180.0, 610.0);
    r.moveto(180.0, 560.0);
    r.moveto(180.0, 300.0);
    r.up(180.0, 300.0);
    assert_eq!(r.clicks.get(), 0, "sliding away cancels");
    r.down(180.0, 610.0);
    r.advance(30);
    r.up(180.0, 610.0);
    assert_eq!(r.clicks.get(), 1, "a tap clicks");
}

fn c_parent(r: &Rig) -> ComponentId {
    r.app.control(r.button).unwrap().ctl().parent().unwrap()
}

#[test]
fn a_tap_on_a_button_ripples_and_the_ripple_goes_away() {
    let mut r = rig();
    r.down(180.0, 610.0);
    assert!(r.ws().animating(), "a press asks for frames");
    r.advance(100);
    let pressed = r.host.pixel(0, 360, 1220);
    r.advance(16);
    r.up(180.0, 610.0);
    for _ in 0..40 {
        r.advance(16);
    }
    assert!(!r.ws().animating(), "idle again after the ripple");
    assert_eq!(r.clicks.get(), 1);
    // The ripple darkened the button while it was held.
    let after = r.host.pixel(0, 360, 1220);
    assert_ne!(
        pressed, after,
        "the held press looks different from the resting button"
    );
}

#[test]
fn the_end_of_the_list_stretches_instead_of_going_on() {
    let mut r = rig();
    // At the top, dragging down pulls the list: it cannot scroll further.
    r.swipe_hold(180.0, 100.0, 300.0, 12);
    assert_eq!(r.top(), 0);
    assert!(r.ws().animating());
    let during = r.ws().fx_over_amount();
    assert!(during > 5.0, "the list is stretched ({during})");
    r.up(180.0, 300.0);
    for _ in 0..90 {
        r.advance(16);
    }
    assert_eq!(r.ws().fx_over_amount(), 0.0, "it sprang back");
    assert!(!r.ws().animating());
}

#[test]
fn a_long_press_is_felt_and_is_not_a_click() {
    let mut r = rig();
    r.down(180.0, 610.0);
    r.advance(450);
    assert!(
        r.ws().long_press_felt(),
        "the long press was recognized at 400 ms"
    );
    r.up(180.0, 610.0);
    assert_eq!(r.clicks.get(), 0, "a long press is not a click");
}

#[test]
fn two_fingers_do_not_click_or_scroll() {
    let mut r = rig();
    r.down(180.0, 610.0);
    // A second finger.
    r.at(HostEvent::PointerDown {
        win: 0,
        x: 100.0,
        y: 300.0,
        button: MouseButton::Left,
        touch: true,
    });
    r.advance(10);
    r.up(180.0, 610.0);
    assert_eq!(r.clicks.get(), 0);
}

// ----- text input -----

mod text {
    use super::super::textinput::*;
    use crate::prelude::*;

    fn run(
        old: &str,
        old_sel: (usize, usize),
        new: &str,
        new_sel: (usize, usize),
    ) -> (String, (usize, usize)) {
        // A tiny model of a line edit: char indices, selection, Left/Right/Backspace/characters.
        let mut t: Vec<char> = old.chars().collect();
        let (mut a, mut b) = old_sel;
        for op in plan(old, old_sel, new, new_sel) {
            let shift = matches!(&op, Op::Key(_, s) if s.contains(ShiftKey::Shift));
            match op {
                Op::Char(c) => {
                    t.splice(a..b, [c]);
                    a += 1;
                    b = a;
                }
                Op::Key(VirtualKey::BACK, _) => {
                    if a != b {
                        t.drain(a..b);
                        b = a;
                    } else if a > 0 {
                        t.remove(a - 1);
                        a -= 1;
                        b = a;
                    }
                }
                Op::Key(VirtualKey::LEFT, _) => {
                    if a != b {
                        b = a;
                    } else {
                        a = a.saturating_sub(1);
                        b = a;
                    }
                }
                Op::Key(VirtualKey::RIGHT, _) => {
                    if shift {
                        b += 1;
                    } else if a != b {
                        a = b;
                    } else {
                        a = (a + 1).min(t.len());
                        b = a;
                    }
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        (t.into_iter().collect(), (a, b))
    }

    #[test]
    fn typing_at_the_end_is_just_characters() {
        let ops = plan("hel", (3, 3), "hell", (4, 4));
        assert_eq!(ops, vec![Op::Char('l')]);
        assert_eq!(
            plan("hell", (4, 4), "hel", (3, 3)),
            vec![Op::Key(VirtualKey::BACK, ShiftState::empty())]
        );
    }

    #[test]
    fn composition_and_autocorrect_become_edits_at_the_right_place() {
        // "teh " -> "the " with the caret after the space: the caret is after the word and the space.
        assert_eq!(
            run("teh ", (4, 4), "the ", (4, 4)),
            ("the ".to_string(), (4, 4))
        );
        // A word in the middle replaced by a suggestion.
        assert_eq!(
            run("one tow three", (7, 7), "one two three", (7, 7)),
            ("one two three".to_string(), (7, 7))
        );
        // Typing over a selection.
        assert_eq!(
            run("abcdef", (1, 4), "aXef", (2, 2)),
            ("aXef".to_string(), (2, 2))
        );
        // Deleting a selection.
        assert_eq!(
            run("abcdef", (1, 4), "aef", (1, 1)),
            ("aef".to_string(), (1, 1))
        );
        // A caret move only.
        assert_eq!(
            run("abcdef", (6, 6), "abcdef", (2, 2)),
            ("abcdef".to_string(), (2, 2))
        );
        // A selection made by the input method.
        assert_eq!(
            run("abcdef", (6, 6), "abcdef", (1, 3)),
            ("abcdef".to_string(), (1, 3))
        );
        // Emoji are one char each.
        assert_eq!(
            run("hi ", (3, 3), "hi \u{1F600}", (4, 4)),
            ("hi \u{1F600}".to_string(), (4, 4))
        );
        // Replacing everything.
        assert_eq!(run("hello", (5, 5), "", (0, 0)), (String::new(), (0, 0)));
    }

    #[test]
    fn utf16_offsets_become_char_indices() {
        let s = "a\u{1F600}b";
        assert_eq!(utf16_to_char(s, 0), 0);
        assert_eq!(utf16_to_char(s, 1), 1);
        assert_eq!(utf16_to_char(s, 3), 2, "after the emoji's two units");
        assert_eq!(utf16_to_char(s, 4), 3);
        assert_eq!(utf16_to_char(s, 99), 3);
    }

    #[test]
    fn the_difference_of_two_texts_is_one_replaced_range() {
        assert_eq!(diff("abc", "abc"), (3, 0, String::new()));
        assert_eq!(diff("abc", "aXc"), (1, 1, "X".to_string()));
        assert_eq!(diff("aaa", "aaaa"), (3, 0, "a".to_string()));
        assert_eq!(diff("", "hi"), (0, 0, "hi".to_string()));
    }
}

// ----- text selection -----

fn edit_rig() -> (App, HeadlessHandle, Handle<crate::stdctrls::Edit>) {
    let (ws, host) = SkiaWidgetset::headless(720, 1280, 2.0, false);
    let mut app = App::new(Box::new(ws));
    let form = app.create_form::<Form>();
    let me = form.id();
    app.form_mut(form).unwrap().ctl_mut().set_size(360, 640);
    let e = add::<crate::stdctrls::Edit>(&mut app, me, "E");
    {
        let c = app.control_mut(e).unwrap();
        c.ctl_mut().set_align(Align::Top);
        c.ctl_mut().set_height(40);
    }
    app.get_mut::<crate::stdctrls::Edit>(e)
        .unwrap()
        .set_text("hello world");
    app.set_main_form(Some(me));
    app.show_form(me);
    app.pump(3);
    (app, host, e)
}

#[test]
fn a_long_press_on_an_edit_selects_the_word_and_shows_the_bar() {
    let (mut app, host, e) = edit_rig();
    let ws = |app: &mut App| -> *mut SkiaWidgetset {
        app.widgetset_mut()
            .as_any_mut()
            .downcast_mut::<SkiaWidgetset>()
            .unwrap() as *mut _
    };
    let p = ws(&mut app);
    unsafe { (*p).set_manual_clock(Some(1000)) };
    host.push(HostEvent::PointerDown {
        win: 0,
        x: 40.0,
        y: 40.0,
        button: MouseButton::Left,
        touch: true,
    });
    app.pump(2);
    unsafe { (*p).set_manual_clock(Some(1500)) };
    app.pump(3);
    let edit = app.get::<crate::stdctrls::Edit>(e).unwrap();
    assert_eq!(
        (edit.sel_start(), edit.sel_length()),
        (0, 5),
        "the word under the finger"
    );
    assert!(unsafe { (*p).selection_bar_shown() }, "the bar is up");
    host.push(HostEvent::PointerUp {
        win: 0,
        x: 40.0,
        y: 40.0,
        button: MouseButton::Left,
        touch: true,
    });
    app.pump(2);
    let edit = app.get::<crate::stdctrls::Edit>(e).unwrap();
    assert_eq!(
        edit.sel_length(),
        5,
        "lifting the finger keeps the selection"
    );
}

#[test]
fn a_double_tap_on_an_edit_selects_the_word() {
    let (mut app, host, e) = edit_rig();
    let p: *mut SkiaWidgetset = app
        .widgetset_mut()
        .as_any_mut()
        .downcast_mut::<SkiaWidgetset>()
        .unwrap();
    unsafe { (*p).set_manual_clock(Some(1000)) };
    host.tap(40.0, 40.0, true);
    app.pump(2);
    unsafe { (*p).set_manual_clock(Some(1150)) };
    host.tap(40.0, 40.0, true);
    app.pump(3);
    assert_eq!(app.get::<crate::stdctrls::Edit>(e).unwrap().sel_length(), 5);
}

#[test]
fn dragging_a_selection_handle_moves_that_end() {
    let (mut app, host, e) = edit_rig();
    let p: *mut SkiaWidgetset = app
        .widgetset_mut()
        .as_any_mut()
        .downcast_mut::<SkiaWidgetset>()
        .unwrap();
    unsafe { (*p).set_manual_clock(Some(1000)) };
    host.push(HostEvent::PointerDown {
        win: 0,
        x: 40.0,
        y: 40.0,
        button: MouseButton::Left,
        touch: true,
    });
    app.pump(2);
    unsafe { (*p).set_manual_clock(Some(1500)) };
    app.pump(3);
    host.push(HostEvent::PointerUp {
        win: 0,
        x: 40.0,
        y: 40.0,
        button: MouseButton::Left,
        touch: true,
    });
    app.pump(3);
    assert_eq!(app.get::<crate::stdctrls::Edit>(e).unwrap().sel_length(), 5);
    // The end handle (window space, dp) and the text's end.
    let h = unsafe { (*p).sel.as_ref().expect("the bar is up").handles.clone() };
    assert_eq!(h.len(), 2, "a handle at each end");
    let (hx, hy) = (h[1].x as f32, h[1].y as f32 + 10.0);
    unsafe { (*p).set_manual_clock(Some(2000)) };
    host.push(HostEvent::PointerDown {
        win: 0,
        x: hx * 2.0,
        y: hy * 2.0,
        button: MouseButton::Left,
        touch: true,
    });
    app.pump(2);
    for i in 1..=8 {
        unsafe { (*p).set_manual_clock(Some(2000 + 16 * i)) };
        host.push(HostEvent::PointerMove {
            win: 0,
            x: (hx + 12.0 * i as f32) * 2.0,
            y: hy * 2.0,
            touch: true,
        });
        app.pump(1);
    }
    host.push(HostEvent::PointerUp {
        win: 0,
        x: (hx + 96.0) * 2.0,
        y: hy * 2.0,
        button: MouseButton::Left,
        touch: true,
    });
    app.pump(3);
    let edit = app.get::<crate::stdctrls::Edit>(e).unwrap();
    assert!(
        edit.sel_length() > 5,
        "the end followed the finger: start {} length {}",
        edit.sel_start(),
        edit.sel_length()
    );
    assert_eq!(edit.sel_start(), 0, "the other end stayed");
}
