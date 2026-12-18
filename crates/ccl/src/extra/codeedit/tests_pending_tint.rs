//! The caret's line tint while a completion request is pending: the delay, the fade and every way it ends.

use std::time::Duration;

use super::*;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn pending(src: &str) -> (App, CodeEdit, Instant) {
    let (app, mut e) = super::tests::rust(src);
    e.ctl.focused = true;
    e.set_caret(TextPos::new(1, 2), false);
    (app, e, Instant::now())
}

#[test]
fn state_machine_waits_fades_in_and_expires() {
    let t0 = Instant::now();
    let p = PendingTint::new(TextPos::new(3, 1), t0);
    assert_eq!(p.step(t0), 0);
    assert_eq!(p.step(t0 + PENDING_TINT_DELAY - ms(1)), 0);
    assert_eq!(p.step(t0 + PENDING_TINT_DELAY), 1);
    let mid = p.step(t0 + PENDING_TINT_DELAY + PENDING_TINT_FADE / 2);
    assert!((1..PENDING_TINT_STEPS).contains(&mid));
    assert_eq!(
        p.step(t0 + PENDING_TINT_DELAY + PENDING_TINT_FADE),
        PENDING_TINT_STEPS
    );
    assert_eq!(p.step(t0 + PENDING_TINT_LIMIT - ms(1)), PENDING_TINT_STEPS);
    assert!(p.expired(t0 + PENDING_TINT_LIMIT));
    assert_eq!(p.step(t0 + PENDING_TINT_LIMIT), 0);
}

#[test]
fn a_quick_answer_never_shows_and_the_tint_names_the_caret_line() {
    let (_app, mut e, t0) = pending("fn a() {}\nlet x = 1;\n");
    e.begin_completion_pending_at(t0);
    assert!(e.completion_pending());
    assert_eq!(
        e.completion_pending_tint_at(t0 + PENDING_TINT_DELAY - ms(1)),
        None
    );
    assert_eq!(
        e.completion_pending_tint_at(t0 + PENDING_TINT_DELAY)
            .map(|t| t.0),
        Some(1)
    );
    e.end_completion_pending();
    assert_eq!(
        e.completion_pending_tint_at(t0 + PENDING_TINT_DELAY * 2),
        None
    );
}

#[test]
fn an_answer_with_a_list_or_without_clears_it() {
    let (_app, mut e, t0) = pending("fn a() {}\nlet x = 1;\n");
    e.begin_completion_pending_at(t0);
    e.show_completions(TextPos::new(1, 0), Vec::new());
    assert!(!e.completion_pending());
}

#[test]
fn a_new_request_restarts_the_delay() {
    let (_app, mut e, t0) = pending("fn a() {}\nlet x = 1;\n");
    e.begin_completion_pending_at(t0);
    e.begin_completion_pending_at(t0 + ms(150));
    assert_eq!(e.completion_pending_tint_at(t0 + ms(250)), None);
    assert!(
        e.completion_pending_tint_at(t0 + ms(150) + PENDING_TINT_DELAY)
            .is_some()
    );
}

#[test]
fn idle_ends_it_on_line_change_focus_loss_and_the_time_limit() {
    let (_app, mut e, t0) = pending("fn a() {}\nlet x = 1;\nlet y = 2;\n");
    e.begin_completion_pending_at(t0);
    e.tick_completion_pending(t0 + ms(300));
    assert!(e.completion_pending());
    e.set_caret(TextPos::new(2, 2), false);
    e.tick_completion_pending(t0 + ms(310));
    assert!(!e.completion_pending(), "caret moved to another line");

    e.set_caret(TextPos::new(1, 2), false);
    e.begin_completion_pending_at(t0);
    e.set_caret(TextPos::new(1, 0), false);
    e.tick_completion_pending(t0 + ms(10));
    assert!(!e.completion_pending(), "caret moved before the request");

    e.set_caret(TextPos::new(1, 2), false);
    e.begin_completion_pending_at(t0);
    e.ctl.focused = false;
    e.tick_completion_pending(t0 + ms(10));
    assert!(!e.completion_pending(), "focus lost");

    e.ctl.focused = true;
    e.begin_completion_pending_at(t0);
    e.tick_completion_pending(t0 + PENDING_TINT_LIMIT);
    assert!(!e.completion_pending(), "an answer that never comes");
}

#[test]
fn escape_and_the_option_end_it_and_typing_on_keeps_it() {
    let (_app, mut e, t0) = pending("fn a() {}\nlet x = 1;\n");
    e.begin_completion_pending_at(t0);
    e.set_caret(TextPos::new(1, 3), false);
    e.tick_completion_pending(t0 + ms(10));
    assert!(e.completion_pending(), "typing on in the word keeps it");
    assert!(e.escape());
    assert!(!e.completion_pending());
    e.set_completion_pending_tint(false);
    e.begin_completion_pending_at(t0);
    assert!(!e.completion_pending(), "the option is off");
}

#[test]
fn the_tint_is_a_faint_mix_of_the_theme_s_selection_color() {
    let (_app, mut e, t0) = pending("fn a() {}\nlet x = 1;\n");
    e.begin_completion_pending_at(t0);
    let theme = e.paint_theme().clone();
    let tint = pending_tint::tint_color(&theme, theme.background, PENDING_TINT_STEPS);
    assert_ne!(tint, theme.background);
    assert_ne!(tint, theme.selection);
    assert_eq!(
        pending_tint::tint_color(&theme, theme.background, 0),
        theme.background
    );
}
