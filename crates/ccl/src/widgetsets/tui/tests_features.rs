//! Terminal features: the table of known terminals, probes and replies, images (kitty, sixel, iTerm2), links and
//! notifications.

use super::canvas::CellCanvas;
use super::cell::*;
use super::features::{self, Features, ImageRung, Notify, Terminal};
use super::probe;
use super::tests::*;
use super::*;
use crate::graphics::Canvas;
use crate::prelude::*;

#[test]
fn features_come_from_a_table_of_known_terminals() {
    let wt = Features::from_env(env_of(&[("WT_SESSION", "x")]), true);
    assert_eq!(wt.terminal, Terminal::WindowsTerminal);
    assert!(wt.sync && wt.hyperlinks && wt.sixel && wt.progress && wt.win32_input);
    assert_eq!(wt.notify, Notify::Osc9);
    assert!(
        !wt.kitty_graphics && !wt.pointer,
        "Windows Terminal has no kitty graphics or pointer shapes"
    );
    assert_eq!(wt.image_rung(), ImageRung::Sixel);
    let k = Features::from_env(
        env_of(&[("KITTY_WINDOW_ID", "1"), ("TERM", "xterm-kitty")]),
        false,
    );
    assert_eq!(k.terminal, Terminal::Kitty);
    assert!(k.kitty_graphics && k.kitty_keyboard && k.pointer && k.clipboard_read && k.text_sizing);
    assert_eq!(
        (k.image_rung(), k.notify),
        (ImageRung::Kitty, Notify::Osc99)
    );
    assert_eq!(
        Features::from_env(env_of(&[("TERM_PROGRAM", "WezTerm")]), false).rungs()[..3],
        [ImageRung::Kitty, ImageRung::Iterm2, ImageRung::Sixel]
    );
    assert_eq!(
        Features::from_env(env_of(&[("TERM", "foot")]), false).notify,
        Notify::Osc777
    );
    // A terminal nobody knows gets nothing optional.
    let u = Features::from_env(env_of(&[("TERM", "xterm-256color")]), false);
    assert_eq!(u.terminal, Terminal::Unknown);
    assert!(!u.hyperlinks && !u.sixel && !u.progress && u.notify == Notify::None && !u.pointer);
    assert_eq!(u.image_rung(), ImageRung::Blocks);
    assert!(!Features::from_env(env_of(&[("TERM", "dumb")]), false).osc52);
}

#[test]
fn features_can_be_forced_and_the_image_rung_chosen() {
    let mut f = Features::from_env(env_of(&[("WT_SESSION", "x")]), true);
    f.apply_overrides("+kitty_graphics, -hyperlinks,+pointer");
    assert!(f.kitty_graphics && !f.hyperlinks && f.pointer);
    assert_eq!(f.image_rung(), ImageRung::Kitty);
    let choose = |value: &'static str| {
        let v = value.to_string();
        Features::from_env(
            move |k| match k {
                "WT_SESSION" => Some("x".into()),
                "CCL_TUI_IMAGES" => Some(v.clone()),
                _ => None,
            },
            true,
        )
        .image_rung()
    };
    assert_eq!(choose("kitty"), ImageRung::Kitty);
    assert_eq!(choose("iterm2"), ImageRung::Iterm2);
    assert_eq!(choose("sixel"), ImageRung::Sixel);
    assert_eq!(choose("blocks"), ImageRung::Blocks);
    assert_eq!(choose("none"), ImageRung::None);
    assert!(
        f.table()
            .iter()
            .any(|(n, on)| n.contains("sixel") && *on == f.sixel)
    );
}

#[test]
fn the_terminals_replies_correct_the_table() {
    let mut f = Features::none();
    // DA1 with the sixel attribute, DECRPM for synchronized output (set) and grapheme clusters (not recognized).
    f.apply_replies(b"\x1b[?62;4;22c\x1b[?2026;2$y\x1b[?2027;0$y");
    assert!(f.sixel && f.sync && !f.grapheme && f.queried);
    f.apply_replies(b"\x1b[?62;22c");
    assert!(!f.sixel, "a DA1 without 4 is no sixel");
    let mut f = Features::none();
    f.apply_replies(b"\x1bP>|kitty(0.35.2)\x1b\\");
    assert_eq!(f.terminal, Terminal::Kitty);
    assert!(f.kitty_graphics && f.hyperlinks);
    f.apply_replies(b"\x1b[?0u");
    assert!(f.kitty_keyboard);
    let mut g = Features::none();
    g.apply_replies(b"\x1b_Gi=31;OK\x1b\\");
    assert!(g.kitty_graphics);
    // As a terminal answers the probes: the mode reports come before the keyboard flags.
    let mut k = Features::none();
    k.apply_replies(b"\x1b[?2026;2$y\x1b[?2027;0$y\x1b[?1u\x1b[?62;22c");
    assert!(k.kitty_keyboard && k.sync);
    let mut h = Features::none();
    h.apply_replies(b"noise");
    assert_eq!(h, Features::none());
}

#[test]
fn escape_sequences_of_the_features() {
    assert_eq!(
        features::osc8(Some("https://x.y/z")),
        b"\x1b]8;;https://x.y/z\x1b\\"
    );
    assert_eq!(features::osc8(None), b"\x1b]8;;\x1b\\");
    assert_eq!(features::osc_progress(Some(42)), b"\x1b]9;4;1;42\x07");
    assert_eq!(features::osc_progress(Some(250)), b"\x1b]9;4;1;100\x07");
    assert_eq!(features::osc_progress(None), b"\x1b]9;4;0;0\x07");
    assert_eq!(
        features::osc_notify(Notify::Osc9, "T", "body"),
        b"\x1b]9;T: body\x07"
    );
    assert_eq!(
        features::osc_notify(Notify::Osc777, "T", "b;ody"),
        b"\x1b]777;notify;T;body\x1b\\"
    );
    assert!(
        String::from_utf8(features::osc_notify(Notify::Osc99, "T", "b"))
            .unwrap()
            .contains("p=title;T")
    );
    assert!(features::osc_notify(Notify::None, "T", "b").is_empty());
    assert_eq!(features::osc_pointer("text"), b"\x1b]22;text\x1b\\");
    assert!(
        features::queries().ends_with(b"\x1b[c"),
        "DA1 last: its answer ends the replies"
    );
}

#[test]
fn kitty_images_are_chunked_base64() {
    let img = crate::graphics::Image::filled(64, 64, 0xFF336699);
    let s = String::from_utf8(features::kitty_image(&img, 8, 3, 7)).unwrap();
    let chunks: Vec<&str> = s.split("\x1b\\").filter(|c| !c.is_empty()).collect();
    assert!(
        chunks.len() > 1,
        "64 x 64 x 4 bytes do not fit one 4096 chunk: {}",
        chunks.len()
    );
    assert!(
        chunks[0].starts_with("\x1b_Ga=T,f=32,s=64,v=64,c=8,r=3,i=7,q=2,m=1;"),
        "{}",
        &chunks[0][..40]
    );
    assert!(
        chunks[1].starts_with("\x1b_Gm=1;") && chunks.last().unwrap().starts_with("\x1b_Gm=0;")
    );
    let payload: String = chunks
        .iter()
        .map(|c| c.split_once(';').unwrap().1)
        .collect();
    assert_eq!(
        payload.len(),
        (64 * 64 * 4_usize).div_ceil(3) * 4,
        "base64 of the pixels"
    );
    assert!(
        payload.starts_with("M2aZ/"),
        "RGBA of #336699: {}",
        &payload[..8]
    );
    assert!(
        chunks[..chunks.len() - 1]
            .iter()
            .all(|c| c.len() <= 4096 + 64)
    );
    assert_eq!(features::kitty_delete_all(), b"\x1b_Ga=d,d=A,q=2\x1b\\");
}

#[test]
fn sixel_images_have_a_palette_and_bands() {
    let mut img = crate::graphics::Image::filled(4, 12, 0xFFFF0000);
    for x in 0..4 {
        img.pixels[x] = 0x00000000;
    }
    let s = String::from_utf8(features::sixel_image(&img)).unwrap();
    assert!(s.starts_with("\x1bP0;1;0q\"1;1;4;12"), "{s:?}");
    assert!(s.contains("#180;2;100;0;0"), "red is cube entry 180: {s:?}");
    assert!(s.ends_with("-\x1b\\"), "{s:?}");
    assert_eq!(
        s.matches('-').count(),
        2,
        "twelve rows are two bands of six"
    );
}

#[test]
fn hyperlinks_and_curly_underlines_are_written_only_when_the_terminal_has_them() {
    let mut g = canvas_grid(30, 2);
    {
        let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
        c.links = true;
        c.curly = true;
        c.text_out(
            Point::new(0, 0),
            "see https://example.com/a, ok",
            &Font::default(),
            Color::BLACK,
        );
        let red = Font {
            style: EnumSet::empty().with(FontStyle::Underline),
            ..Font::default()
        };
        c.text_out(Point::new(0, 24), "oops", &red, Color::Rgb(220, 40, 40));
    }
    assert_eq!(g.links, vec!["https://example.com/a".to_string()]);
    let (a, b) = (g.at(4, 0), g.at(25, 0));
    assert!(a.link == 1 && b.link == 0, "{a:?} {b:?}");
    assert_eq!(
        g.at(0, 1).attrs & attr::CURLY,
        attr::CURLY,
        "a red underlined word is a squiggle"
    );
    let caps = Caps {
        depth: ColorDepth::True,
        sync: false,
        unicode: true,
        osc52: false,
    };
    let mut full = Features::none();
    full.hyperlinks = true;
    full.styled_underline = true;
    let mut enc = Encoder::new(caps.clone());
    enc.set_features(full);
    let mut out = Vec::new();
    enc.frame(&g, None, &mut out);
    assert_eq!(
        links_in(&out),
        vec!["https://example.com/a".to_string(), String::new()],
        "opened and closed"
    );
    let s = String::from_utf8_lossy(&out).to_string();
    assert!(s.contains("4:3") && s.contains("58:2::220:40:40"), "{s:?}");
    // A terminal without them gets neither.
    let mut enc = Encoder::new(caps);
    let mut out = Vec::new();
    enc.frame(&g, None, &mut out);
    let s = String::from_utf8_lossy(&out).to_string();
    assert!(
        !s.contains("]8;;") && !s.contains("4:3") && !s.contains("58:"),
        "{s:?}"
    );
}

#[test]
fn a_label_with_an_address_is_a_link_on_the_screen() {
    let mut r = rig(80, 25, false);
    r.h.take_ansi();
    let l = add::<Label>(&mut r.app, r.form, "Docs", Rect::bounds(300, 16, 300, 24));
    r.app
        .get_mut::<Label>(l)
        .unwrap()
        .set_caption("https://ccl.dev/docs");
    r.app.pump(3);
    let ansi = String::from_utf8_lossy(&r.h.take_ansi()).to_string();
    assert!(ansi.contains("]8;;https://ccl.dev/docs"), "{ansi:?}");
}

#[test]
fn the_progress_bar_is_the_taskbar_progress_and_notifications_reach_the_terminal() {
    let mut r = rig(80, 25, false);
    assert_eq!(r.h.progress(), None);
    let pb = add::<ProgressBar>(&mut r.app, r.form, "Bar", Rect::bounds(300, 64, 200, 24));
    r.app.get_mut::<ProgressBar>(pb).unwrap().set_position(40);
    r.app.pump(3);
    assert_eq!(r.h.progress(), Some(40));
    r.app.get_mut::<ProgressBar>(pb).unwrap().set_position(75);
    r.app.pump(3);
    assert_eq!(r.h.progress(), Some(75));
    r.app.destroy(pb.id());
    r.app.pump(3);
    assert_eq!(r.h.progress(), None);
    r.app
        .widgetset_as::<TuiWidgetset>()
        .unwrap()
        .notify("Title", "Body");
    assert_eq!(
        r.h.notifications(),
        vec![("Title".to_string(), "Body".to_string())]
    );
}

#[test]
fn images_take_the_best_rung_the_terminal_has() {
    let img = crate::graphics::Image::filled(16, 48, 0xFF2080C0);
    let caps = Caps {
        depth: ColorDepth::True,
        sync: true,
        unicode: true,
        osc52: false,
    };
    for (rung, marker) in [
        (ImageRung::Kitty, "_Ga=T"),
        (ImageRung::Sixel, "\x1bP0;1;0q"),
        (ImageRung::Blocks, ""),
        (ImageRung::None, ""),
    ] {
        let mut g = canvas_grid(10, 4);
        {
            let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
            c.rung = rung;
            c.draw_image(Point::new(8, 24), &img);
        }
        let pixel = matches!(rung, ImageRung::Kitty | ImageRung::Sixel);
        assert_eq!(g.images.len(), pixel as usize, "{rung:?}");
        assert_eq!(
            g.at(1, 1).ch,
            '\u{2580}',
            "the block art is under it for every rung"
        );
        let mut f = Features::none();
        f.images_override = Some(rung);
        let mut enc = Encoder::new(caps.clone());
        enc.set_features(f);
        let mut out = Vec::new();
        enc.frame(&g, None, &mut out);
        let s = String::from_utf8_lossy(&out).to_string();
        assert_eq!(
            !marker.is_empty() && s.contains(marker),
            pixel,
            "{rung:?}: {s:?}"
        );
        if rung == ImageRung::Kitty {
            // Unchanged: not sent again; changed: deleted and sent.
            let mut again = Vec::new();
            enc.frame(&g, None, &mut again);
            assert!(again.is_empty(), "{again:?}");
            g.images[0].col += 1;
            enc.frame(&g, None, &mut again);
            assert!(String::from_utf8_lossy(&again).contains("a=d,d=A"));
        }
    }
}

#[test]
fn the_probes_end_with_a_sentinel_and_the_replies_are_read() {
    let p = probe::probes();
    for q in [
        "?2026$p", "?2027$p", "?2031$p", "?1004$p", "?9001$p", "?2004$p", "?u", "]11;?", "[16t",
        "[>q", "_Gi=31",
    ] {
        assert!(String::from_utf8_lossy(p).contains(q), "{q}");
    }
    assert!(p.ends_with(b"\x1b[c"));
    assert!(
        !probe::replies_done(b"\x1b[?2026;2$y\x1b[?0u"),
        "no sentinel yet"
    );
    assert!(!probe::replies_done(b"\x1b[?62;4"), "an incomplete answer");
    assert!(probe::replies_done(b"\x1b[?2026;2$y\x1b[?62;4;22c"));
    assert_eq!(probe::parse_cell_px(b"\x1b[6;20;10t"), Some((10, 20)));
    assert_eq!(probe::parse_cell_px(b"\x1b[6;0;0t"), None);
    assert_eq!(
        probe::parse_background(b"\x1b]11;rgb:1e1e/1e1e/2e2e\x1b\\"),
        Some(Rgb(0x1e, 0x1e, 0x2e))
    );
    assert_eq!(
        probe::parse_background(b"\x1b]11;rgb:ff/80/00\x07"),
        Some(Rgb(255, 128, 0))
    );
    assert_eq!(probe::parse_background(b"nothing"), None);
}

#[test]
fn the_answers_set_the_cell_size_the_theme_and_the_modes() {
    let mut f = Features::none();
    f.apply_replies(
        b"\x1b[?2031;2$y\x1b[?9001;1$y\x1b[6;18;9t\x1b]11;rgb:ffff/ffff/ffff\x07\x1b[?62;4c",
    );
    assert!(f.theme_notify && f.win32_input && f.sixel && f.theme_query);
    assert_eq!(f.cell_px, Some((9, 18)));
    assert_eq!(f.background, Some((255, 255, 255)));
}

#[test]
fn win32_input_records_are_keys_with_modifiers() {
    // 'a' down, 'a' up, Ctrl+C down, AltGr+@ down, Shift+Tab down; an incomplete record is left.
    let bytes = b"\x1b[65;30;97;1;0;1_\x1b[65;30;97;0;0;1_\x1b[67;46;3;1;8;1_\x1b[81;16;64;1;13;1_\x1b[9;15;9;1;16;1_x\x1b[1;2";
    let (keys, rest) = probe::parse_win32_input(bytes);
    assert_eq!(keys.len(), 5);
    assert!(keys[0].down && keys[0].ch == 97 && !keys[0].ctrl());
    assert!(!keys[1].down, "a release");
    assert!(keys[2].ctrl() && !keys[2].alt());
    assert!(
        keys[3].alt_gr(),
        "right Alt with Ctrl and a character is AltGr"
    );
    assert!(keys[4].shift() && keys[4].vk == 9);
    assert_eq!(rest, b"x\x1b[1;2");
}

#[test]
fn iterm2_images_are_a_png_inline() {
    let mut img = crate::graphics::Image::filled(5, 3, 0xFF102030);
    img.pixels[4] = 0x80FF0000;
    let png = features::png_bytes(&img);
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let back = crate::graphics::Image::from_data(&png).expect("a decoder reads it back");
    assert_eq!((back.width, back.height), (5, 3));
    assert_eq!(back.pixels[0], 0xFF102030);
    assert_eq!(back.pixels[4] & 0xFFFFFF, 0xFF0000);
    let s = String::from_utf8(features::iterm2_image(&png, 6, 2)).unwrap();
    assert!(s.starts_with("\x1b]1337;File=inline=1;width=6;height=2;") && s.ends_with('\x07'));
    // And the ladder places it.
    let mut g = canvas_grid(10, 4);
    CellCanvas::new(&mut g, FrameStyle::Light).draw_image(Point::new(0, 0), &img);
    assert!(g.images.is_empty(), "blocks by default");
    let mut c = CellCanvas::new(&mut g, FrameStyle::Light);
    c.rung = ImageRung::Iterm2;
    c.draw_image(Point::new(0, 0), &img);
    assert_eq!(g.images.len(), 1);
    let mut f = Features::none();
    f.images_override = Some(ImageRung::Iterm2);
    let mut enc = Encoder::new(Caps {
        depth: ColorDepth::True,
        sync: false,
        unicode: true,
        osc52: false,
    });
    enc.set_features(f);
    let mut out = Vec::new();
    enc.frame(&g, None, &mut out);
    assert!(String::from_utf8_lossy(&out).contains("]1337;File=inline=1"));
}
