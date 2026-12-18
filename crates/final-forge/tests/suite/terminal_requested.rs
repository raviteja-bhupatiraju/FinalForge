//! `final_forge::terminal_requested`: which command lines and environments ask for the terminal front end.

use final_forge::terminal_requested;

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

#[test]
fn the_terminal_front_end_is_requested_by_the_widgetset_flag_or_the_environment() {
    let cases: &[(&[&str], Option<&str>, bool)] = &[
        (&[], None, false),
        (&["--widgetset=tui"], None, true),
        (&["--widgetset", "tui"], None, true),
        (&["a.rfm", "--widgetset=tui"], None, true),
        (&["--widgetset=text"], None, false),
        (&["--widgetset", "qt"], None, false),
        (&["--widgetset"], None, false),
        (&["--script", "tui"], None, false),
        (&["tui"], None, false),
        (&["--widgetset= tui"], None, false),
        (&["-widgetset=tui"], None, false),
        (&[], Some(" tui "), false),
        (&["--widgetset=TUI"], None, true),
        (&["--widgetset"], Some("tui"), false),
        (&[], Some("tui"), true),
        (&[], Some("TUI"), true),
        (&[], Some("Tui"), true),
        (&[], Some("text"), false),
        (&[], Some(""), false),
        (&[], Some("tui2"), false),
        (&["--widgetset=text"], Some("tui"), false),
        (&["--widgetset", "text"], Some("tui"), false),
        (&["--widgetset=tui"], Some("text"), true),
        (&["--widgetset", "tui"], Some("qt"), true),
    ];
    for (a, env, want) in cases {
        assert_eq!(
            terminal_requested(&args(a), *env),
            *want,
            "{a:?} env {env:?}"
        );
    }
}
