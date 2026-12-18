//! The encoder and the terminal's side: replaying the bytes, synchronized frames, color fallback, capabilities,
//! key mapping and OSC sequences.

use super::cell::*;
use super::tests::*;
use super::*;

#[test]
fn the_encoder_writes_a_difference_a_terminal_can_replay() {
    let caps = Caps {
        depth: ColorDepth::True,
        sync: true,
        unicode: true,
        osc52: true,
    };
    let mut enc = Encoder::new(caps);
    let mut screen = Grid::new(30, 8, Cell::blank(Rgb(0, 0, 0), Rgb(0, 0, 0)));
    let mut state = (0, 0, Rgb(0, 0, 0), Rgb(0, 0, 0), 0u8);
    let mut sizes = Vec::new();
    for seed in 1..6 {
        let mut next = scrambled(30, 8, seed);
        if seed > 1 {
            // A frame that differs in a few places only.
            let mut prev = scrambled(30, 8, seed - 1);
            prev.put(3, 2, 'Q', Rgb(1, 2, 3), attr::BOLD);
            prev.cells[5 * 30 + 7].bg = Rgb(9, 9, 9);
            next = prev;
        }
        let mut out = Vec::new();
        enc.frame(&next, None, &mut out);
        sizes.push(out.len());
        replay(&out, &mut screen, &mut state);
        for r in 0..8 {
            for c in 0..30 {
                let (a, b) = (screen.at(c, r), next.at(c, r));
                if b.width == 0 {
                    continue;
                }
                assert_eq!(
                    (a.ch, a.fg, a.bg, a.attrs),
                    (b.ch, b.fg, b.bg, b.attrs),
                    "cell {c},{r} of frame {seed}"
                );
            }
        }
    }
    assert!(
        sizes[1] < sizes[0] / 3,
        "a small change is a small write: {sizes:?}"
    );
    // The same frame again writes nothing.
    let mut out = Vec::new();
    let same = scrambled(30, 8, 4);
    enc.frame(&same, None, &mut out);
    let mut out2 = Vec::new();
    enc.frame(&same, None, &mut out2);
    assert!(out2.is_empty(), "{out2:?}");
}

#[test]
fn a_frame_is_synchronized_and_the_cursor_is_placed() {
    let caps = Caps {
        depth: ColorDepth::True,
        sync: true,
        unicode: true,
        osc52: true,
    };
    let mut enc = Encoder::new(caps);
    let g = scrambled(10, 3, 9);
    let mut out = Vec::new();
    enc.frame(
        &g,
        Some(CursorState {
            col: 4,
            row: 1,
            shape: CursorShape::Bar,
        }),
        &mut out,
    );
    let s = String::from_utf8_lossy(&out).to_string();
    assert!(s.starts_with("\x1b[?2026h"), "{s:?}");
    assert!(s.ends_with("\x1b[?2026l"));
    let tail = &s[s.len() - 40..];
    assert!(
        tail.contains("\x1b[5 q") && tail.contains("\x1b[2;5H") && tail.contains("\x1b[?25h"),
        "{tail:?}"
    );
    // Moving the cursor alone writes only the move.
    let mut out = Vec::new();
    enc.frame(
        &g,
        Some(CursorState {
            col: 6,
            row: 1,
            shape: CursorShape::Bar,
        }),
        &mut out,
    );
    assert_eq!(String::from_utf8_lossy(&out), "\x1b[2;7H");
    // Hiding it.
    let mut out = Vec::new();
    enc.frame(&g, None, &mut out);
    assert_eq!(String::from_utf8_lossy(&out), "\x1b[?25l");
}

#[test]
fn colors_fall_back_to_256_16_and_none() {
    let g = {
        let mut g = Grid::new(2, 1, Cell::blank(Rgb(255, 0, 0), Rgb(0, 0, 200)));
        g.cells[1].bg = Rgb(220, 220, 220);
        g
    };
    let out = |depth| {
        let mut enc = Encoder::new(Caps {
            depth,
            sync: false,
            unicode: true,
            osc52: false,
        });
        let mut v = Vec::new();
        enc.frame(&g, None, &mut v);
        String::from_utf8_lossy(&v).to_string()
    };
    assert!(
        out(ColorDepth::True).contains("38;2;255;0;0")
            && out(ColorDepth::True).contains("48;2;0;0;200")
    );
    let s = out(ColorDepth::Ansi256);
    assert!(s.contains("38;5;196") && s.contains("48;5;20"), "{s:?}");
    let s = out(ColorDepth::Ansi16);
    assert!(s.contains("91") && s.contains("44"), "{s:?}");
    // No colors: no color codes; the dark cell is reversed.
    let s = out(ColorDepth::Mono);
    assert!(
        !s.contains("38;") && !s.contains("48;") && s.contains(";7"),
        "{s:?}"
    );
    assert_eq!(nearest16(Rgb(0, 0, 0)), 0);
    assert_eq!(nearest256(Rgb(128, 128, 128)), 244);
}

#[test]
fn capabilities_come_from_the_environment() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |k: &str| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        }
    };
    assert_eq!(
        Caps::from_env(
            env(&[("COLORTERM", "truecolor"), ("TERM", "xterm-256color")]),
            false
        )
        .depth,
        ColorDepth::True
    );
    assert_eq!(
        Caps::from_env(env(&[("TERM", "xterm-256color")]), false).depth,
        ColorDepth::Ansi256
    );
    assert_eq!(
        Caps::from_env(env(&[("TERM", "linux")]), false).depth,
        ColorDepth::Ansi16
    );
    assert_eq!(
        Caps::from_env(env(&[("WT_SESSION", "x")]), true).depth,
        ColorDepth::True
    );
    assert_eq!(
        Caps::from_env(env(&[]), true).depth,
        ColorDepth::True,
        "a Windows console"
    );
    assert_eq!(
        Caps::from_env(env(&[("NO_COLOR", "1"), ("COLORTERM", "truecolor")]), false).depth,
        ColorDepth::Mono
    );
    assert_eq!(
        Caps::from_env(env(&[("TERM", "dumb")]), false).depth,
        ColorDepth::Mono
    );
    assert!(!Caps::from_env(env(&[("TERM", "linux")]), false).sync);
    assert!(Caps::from_env(env(&[("TERM", "xterm-kitty")]), false).sync);
    assert_eq!(
        Caps::from_env(
            env(&[("CCL_TUI_COLORS", "16"), ("COLORTERM", "truecolor")]),
            false
        )
        .depth,
        ColorDepth::Ansi16
    );
    assert!(!Caps::from_env(env(&[("CCL_TUI_ASCII", "1")]), false).unicode);
}

#[test]
fn keys_map_to_virtual_keys() {
    use crossterm::event::{KeyCode, KeyModifiers};
    let none = KeyModifiers::NONE;
    let (k, s, ch) = map_key(KeyCode::Char('a'), none).unwrap();
    assert_eq!((k, ch), (VirtualKey::from_char('A'), Some('a')));
    assert!(s.is_empty());
    let (k, s, _) = map_key(KeyCode::Char('c'), KeyModifiers::CONTROL).unwrap();
    assert_eq!(k, VirtualKey::from_char('C'));
    assert!(s.contains(ShiftKey::Ctrl));
    assert_eq!(
        map_key(KeyCode::Char('!'), KeyModifiers::SHIFT).unwrap().0,
        VirtualKey(0),
        "typed text, not a key"
    );
    assert_eq!(
        map_key(KeyCode::Char(','), KeyModifiers::CONTROL)
            .unwrap()
            .0,
        VirtualKey::OEM_COMMA
    );
    let (k, s, ch) = map_key(
        KeyCode::Char('@'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    )
    .unwrap();
    assert_eq!(
        (k, ch, s.is_empty()),
        (VirtualKey(0), Some('@'), true),
        "AltGr is plain typing"
    );
    let (k, s, _) = map_key(
        KeyCode::Char('b'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    )
    .unwrap();
    assert_eq!(k, VirtualKey::from_char('B'));
    assert!(
        s.contains(ShiftKey::Ctrl) && s.contains(ShiftKey::Alt),
        "Ctrl+Alt+B is a shortcut"
    );
    assert_eq!(map_key(KeyCode::F(5), none).unwrap().0, VirtualKey(0x74));
    let (k, s, _) = map_key(KeyCode::BackTab, none).unwrap();
    assert_eq!(k, VirtualKey::TAB);
    assert!(s.contains(ShiftKey::Shift));
    assert_eq!(
        map_key(KeyCode::PageDown, none).unwrap().0,
        VirtualKey::NEXT
    );
    assert_eq!(map_key(KeyCode::Enter, none).unwrap().2, None);
    assert!(map_key(KeyCode::CapsLock, none).is_none());
}

#[test]
fn osc_sequences() {
    assert_eq!(base64(b"copy me"), "Y29weSBtZQ==");
    assert_eq!(
        String::from_utf8(osc52_set("hi")).unwrap(),
        "\x1b]52;c;aGk=\x1b\\"
    );
    assert_eq!(
        String::from_utf8(osc_title("A\nB")).unwrap(),
        "\x1b]2;AB\x1b\\"
    );
}

#[test]
fn the_screen_is_sent_to_the_terminal_as_escape_sequences() {
    let r = rig(80, 25, false);
    let ansi = r.h.take_ansi();
    let s = String::from_utf8_lossy(&ansi);
    assert!(
        s.contains("\x1b[2J") && s.contains("\x1b[?2026h") && s.contains("OK"),
        "{} bytes",
        ansi.len()
    );
    // Replayed, it is the screen.
    let mut g = Grid::new(80, 25, Cell::blank(Rgb(0, 0, 0), Rgb(0, 0, 0)));
    replay(&ansi, &mut g, &mut (0, 0, Rgb(0, 0, 0), Rgb(0, 0, 0), 0));
    assert_eq!(g.text(), r.h.screen());
}
