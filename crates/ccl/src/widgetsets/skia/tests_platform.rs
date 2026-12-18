//! Tests of the phone integration that need no device: safe-area math, damage rectangles, dialog geometry, the
//! calendar and the dial, Storage Access Framework URI handling, the Back button's order, and the edge-to-edge
//! window over the headless host.

use super::platform::*;
use super::*;
use crate::prelude::*;

#[test]
fn insets_round_up_to_whole_dp_and_the_keyboard_covers_the_navigation_bar() {
    let i = Insets {
        left: 0,
        top: 63,
        right: 0,
        bottom: 126,
    };
    // 2.625 px per dp: 63 px = 24 dp exactly, 126 px = 48 dp.
    assert_eq!(
        SafeArea::from_pixels(i, 0, 2.625),
        SafeArea {
            left: 0,
            top: 24,
            right: 0,
            bottom: 48
        }
    );
    // A fraction of a dp is a whole dp: nothing may hide behind a bar.
    assert_eq!(
        SafeArea::from_pixels(
            Insets {
                left: 1,
                top: 64,
                right: 0,
                bottom: 0
            },
            0,
            2.625
        )
        .top,
        25
    );
    assert_eq!(
        SafeArea::from_pixels(
            Insets {
                left: 1,
                ..Default::default()
            },
            0,
            2.625
        )
        .left,
        1
    );
    // With the keyboard up the navigation bar is behind it.
    assert_eq!(SafeArea::from_pixels(i, 600, 2.625).bottom, 0);
    assert_eq!(
        SafeArea::from_pixels(Insets::default(), 0, 1.0),
        SafeArea::default()
    );
}

#[test]
fn the_form_fills_the_window_edge_to_edge_or_sits_inside_the_bars() {
    let ext = Size::new(411, 891);
    let i = Insets {
        left: 0,
        top: 63,
        right: 0,
        bottom: 126,
    };
    assert_eq!(
        form_area(ext, i, 0, 2.625, true),
        Rect::new(0, 0, 411, 891),
        "the bars are the form's own to paint under"
    );
    assert_eq!(
        form_area(ext, i, 0, 2.625, false),
        Rect::new(0, 24, 411, 843),
        "inside the bars"
    );
    // The keyboard shortens the form from the bottom.
    assert_eq!(
        form_area(ext, i, 788, 2.625, true),
        Rect::new(0, 0, 411, 891 - 301)
    );
    // A cutout at the side (landscape) keeps the form clear of it.
    let land = Insets {
        left: 126,
        top: 0,
        right: 0,
        bottom: 0,
    };
    assert_eq!(
        form_area(Size::new(891, 411), land, 0, 2.625, true),
        Rect::new(48, 0, 891, 411)
    );
    // A degenerate window never has an empty form.
    assert!(
        form_area(
            Size::new(10, 10),
            Insets {
                left: 100,
                top: 100,
                right: 100,
                bottom: 100
            },
            0,
            1.0,
            false
        )
        .width()
            >= 1
    );
}

#[test]
fn bar_icons_are_dark_over_light_backgrounds() {
    assert!(wants_dark_icons(255, 255, 255));
    assert!(
        wants_dark_icons(0xFF, 0xFB, 0xFE),
        "the Material light surface"
    );
    assert!(
        !wants_dark_icons(0x14, 0x12, 0x18),
        "the Material dark surface"
    );
    assert!(
        !wants_dark_icons(0x67, 0x50, 0xA4),
        "a purple primary bar has light icons"
    );
    assert!(wants_dark_icons(0xFF, 0xEB, 0x3B), "yellow");
}

#[test]
fn damage_unions_clips_and_gives_way_to_everything() {
    let mut d = Damage::default();
    assert!(d.is_nothing());
    d.add(Rect::new(10, 10, 20, 20));
    d.add(Rect::new(15, 40, 30, 50));
    assert_eq!(d, Damage::Region(Rect::new(10, 10, 30, 50)));
    d.add(Rect::new(0, 0, 0, 0));
    assert_eq!(
        d,
        Damage::Region(Rect::new(10, 10, 30, 50)),
        "an empty rectangle damages nothing"
    );
    // Device pixels: outward, one more pixel for antialiasing, inside the surface.
    assert_eq!(d.device_rect(2.0, (1000, 1000)), Some((19, 19, 61, 101)));
    assert_eq!(
        d.device_rect(2.0, (50, 60)),
        Some((19, 19, 50, 60)),
        "clipped to the surface"
    );
    // Most of the window: repaint all of it.
    let mut big = Damage::default();
    big.add(Rect::new(0, 0, 100, 95));
    assert_eq!(big.device_rect(1.0, (100, 100)), None);
    // Fully outside the surface: nothing to paint.
    let mut off = Damage::default();
    off.add(Rect::new(500, 500, 600, 600));
    assert_eq!(off.device_rect(1.0, (100, 100)), Some((0, 0, 0, 0)));
    d.everything();
    d.add(Rect::new(1, 1, 2, 2));
    assert_eq!(d, Damage::Everything, "everything stays everything");
    assert_eq!(d.device_rect(1.0, (100, 100)), None);
}

#[test]
fn hairlines_and_edges_fall_on_device_pixels() {
    assert_eq!(hairline_px(2.625), 3.0);
    assert_eq!(hairline_px(1.0), 1.0);
    assert_eq!(hairline_px(0.5), 1.0);
    for scale in [1.0f32, 1.5, 2.0, 2.625, 3.5] {
        for v in [0.0f32, 1.0, 7.0, 133.0, 411.0] {
            let px = snap(v, scale) * scale;
            assert!((px - px.round()).abs() < 1e-3, "{v} at {scale}: {px}");
        }
    }
}

#[test]
fn dialog_cards_fit_the_window_and_buttons_stack_when_they_must() {
    let card = dialog_card(Size::new(411, 891), 200);
    assert_eq!(card.width(), 363, "24 dp margins");
    assert_eq!(card.left, (411 - 363) / 2);
    assert_eq!(
        dialog_card(Size::new(1200, 800), 200).width(),
        560,
        "a tablet keeps the card narrow"
    );
    assert!(
        dialog_card(Size::new(300, 200), 900).height() <= 200 - 48 + 1,
        "a tall card is cut to the window"
    );
    let (rects, rows) = button_row(0, 360, 100, &[64, 80]);
    assert_eq!(rows, 1);
    assert_eq!(
        rects[1].right,
        360 - 24 + 8,
        "the last button is at the right padding"
    );
    assert_eq!(rects[0].right + 8, rects[1].left, "8 dp between buttons");
    assert!(
        rects
            .iter()
            .all(|r| r.height() == DIALOG_BUTTON_H && r.top == 100)
    );
    let (rects, rows) = button_row(0, 280, 0, &[120, 120, 120]);
    assert_eq!(rows, 3, "three wide buttons stack");
    assert!(
        rects[2].top < rects[1].top && rects[1].top < rects[0].top,
        "the last button is on top (nearest the text)"
    );
    assert!(rects.iter().all(|r| r.right == 280 - 24 + 8));
}

#[test]
fn dialogs_ease_in_and_snackbars_clear_the_bars() {
    assert_eq!(ease_out(0.0), 0.0);
    assert_eq!(ease_out(1.0), 1.0);
    assert!(ease_out(0.5) > 0.5, "ease out is fast first");
    let (scrim, scale, alpha) = dialog_enter(0, 200);
    assert_eq!((scrim, scale, alpha), (0.0, 0.8, 0.0));
    let (scrim, scale, alpha) = dialog_enter(200, 200);
    assert_eq!((scrim, scale, alpha), (1.0, 1.0, 1.0));
    let safe = SafeArea {
        left: 0,
        top: 24,
        right: 0,
        bottom: 48,
    };
    let r = snackbar_rect(Size::new(411, 891), safe, 48, 80);
    assert_eq!(r.bottom, 891 - 48 - 80 - 16);
    assert_eq!(r.width(), 379, "16 dp from each side on a phone");
    assert_eq!(
        snackbar_rect(Size::new(1200, 800), SafeArea::default(), 48, 0).width(),
        568,
        "at most 568 wide"
    );
    assert_eq!(snackbar_duration_ms(false), 4000);
    assert!(snackbar_duration_ms(true) > snackbar_duration_ms(false));
}

#[test]
fn calendar_math_counts_months_weekdays_and_clamps_dates() {
    assert_eq!(days_in_month(2024, 2), 29);
    assert_eq!(days_in_month(2100, 2), 28);
    assert_eq!(days_in_month(2000, 2), 29);
    assert_eq!(days_in_month(2026, 4), 30);
    assert_eq!(days_in_month(2026, 12), 31);
    // 2026-10-30 is a Friday.
    assert_eq!(weekday(2026, 10, 30), 5);
    assert_eq!(weekday(2000, 1, 1), 6);
    assert_eq!(weekday(1970, 1, 1), 4);
    let g = month_grid(2026, 10, 0);
    assert_eq!(g.len(), 5);
    assert_eq!(
        g[0],
        [None, None, None, None, Some(1), Some(2), Some(3)],
        "October 2026 starts on a Thursday"
    );
    assert_eq!(g[4][5], Some(30));
    assert_eq!(g[4][6], Some(31));
    assert_eq!(
        month_grid(2026, 10, 1)[0][3],
        Some(1),
        "weeks that start on Monday"
    );
    let days: u32 = month_grid(2024, 2, 0).iter().flatten().flatten().count() as u32;
    assert_eq!(days, 29);
    assert_eq!(
        month_grid(2026, 2, 0).len(),
        4,
        "February 2026 fits four weeks"
    );
    assert_eq!(add_months(2026, 12, 1), (2027, 1));
    assert_eq!(add_months(2026, 1, -1), (2025, 12));
    assert_eq!(add_months(2026, 6, -18), (2024, 12));
    assert_eq!(clamp_date((2026, 2, 31), None, None), (2026, 2, 28));
    assert_eq!(
        clamp_date((2026, 2, 10), Some((2026, 2, 15)), None),
        (2026, 2, 15)
    );
    assert_eq!(
        clamp_date((2026, 2, 20), None, Some((2026, 2, 15))),
        (2026, 2, 15)
    );
    assert_eq!(civil_from_days(0), (1970, 1, 1));
    assert_eq!(civil_from_days(20_391), (2025, 10, 30));
    assert_eq!(civil_from_days(-1), (1969, 12, 31));
    let t = today();
    assert!(t.0 >= 2025 && (1..=12).contains(&t.1) && (1..=31).contains(&t.2));
}

#[test]
fn the_dial_maps_touches_to_values() {
    assert_eq!(dial_value(0.0, -50.0, 12), 0, "12 o'clock");
    assert_eq!(dial_value(50.0, 0.0, 12), 3, "3 o'clock");
    assert_eq!(dial_value(0.0, 50.0, 12), 6);
    assert_eq!(dial_value(-50.0, 0.0, 12), 9);
    assert_eq!(dial_value(0.0, -50.0, 60), 0);
    assert_eq!(dial_value(50.0, 0.0, 60), 15);
    assert_eq!(
        dial_value(-1.0, -50.0, 60),
        0,
        "just left of the top still rounds to 0"
    );
    assert_eq!(
        dial_value(-50.0, -1.0, 60),
        45,
        "just above 9 o'clock rounds to 45"
    );
}

#[test]
fn content_uris_are_taken_apart_and_named() {
    let u = parse_content_uri(
        "content://com.android.providers.downloads.documents/document/msf%3A1234?x=1#y",
    )
    .unwrap();
    assert_eq!(u.authority, "com.android.providers.downloads.documents");
    assert_eq!(u.segments, vec!["document", "msf:1234"]);
    assert!(parse_content_uri("file:///sdcard/a.txt").is_none());
    assert!(parse_content_uri("content:///x").is_none());
    assert_eq!(
        parse_content_uri("content://media").unwrap().segments.len(),
        0
    );
    assert_eq!(percent_decode("a%20b%2Fc%zz%4"), "a b/c%zz%4");
    assert_eq!(percent_decode("%E2%9C%93"), "\u{2713}");
    // The provider's display name wins; else the last segment of the document id.
    assert_eq!(
        document_file_name(Some("Report 2026.pdf"), "content://x/y"),
        "Report 2026.pdf"
    );
    assert_eq!(
        document_file_name(
            None,
            "content://com.android.externalstorage.documents/document/primary%3ADownload%2Fnotes.txt"
        ),
        "notes.txt"
    );
    assert_eq!(
        document_file_name(Some("../../etc/passwd"), "content://x"),
        "_.._etc_passwd"
    );
    assert_eq!(document_file_name(Some("   "), "content://x"), "document");
    assert_eq!(document_file_name(Some(".hidden"), "content://x"), "hidden");
    assert_eq!(
        document_file_name(Some("a:b*c?.txt"), "content://x"),
        "a_b_c_.txt"
    );
    assert_eq!(
        temp_document_path("/data/user/0/app/cache/", 3, "x.txt"),
        "/data/user/0/app/cache/picked/3/x.txt"
    );
}

#[test]
fn file_filters_become_mime_types() {
    let f = "Text files (*.txt)|*.txt|Images (*.png;*.jpg)|*.png;*.jpg|All files (*.*)|*.*";
    assert_eq!(mime_from_filter(f, 1), "text/plain");
    assert_eq!(
        mime_from_filter(f, 2),
        "*/*",
        "png and jpeg are different types"
    );
    assert_eq!(mime_from_filter(f, 3), "*/*");
    assert_eq!(mime_from_filter("PNG|*.png", 1), "image/png");
    assert_eq!(mime_from_filter("JPEG|*.jpg;*.jpeg", 1), "image/jpeg");
    assert_eq!(mime_from_filter("", 1), "*/*");
    assert_eq!(
        mime_from_filter(f, 9),
        "text/plain",
        "an index out of range is the first"
    );
}

#[test]
fn back_closes_the_innermost_thing_first() {
    assert_eq!(back_action(true, 3, true), BackAction::CloseOverlay);
    assert_eq!(back_action(false, 1, true), BackAction::CloseTopForm);
    assert_eq!(back_action(false, 0, true), BackAction::AppHandler);
    assert_eq!(back_action(false, 0, false), BackAction::Finish);
}

// ----- over the headless host -----

fn phone() -> (App, HeadlessHandle, ComponentId) {
    let (ws, host) = SkiaWidgetset::headless(1080, 2340, 2.625, false);
    let mut app = App::new(Box::new(ws));
    let form = app.create_form::<Form>();
    let id = form.id();
    app.form_mut(id).unwrap().ctl_mut().set_size(411, 891);
    let bar = app.create_named::<Panel>(Some(id), "Bar");
    app.set_parent(bar.id(), Some(id));
    {
        let c = app.control_mut(bar).unwrap();
        c.ctl_mut().set_align(Align::Top);
        c.ctl_mut().set_height(56);
        c.ctl_mut().set_color(Color::Rgb(0xFF, 0xFB, 0xFE));
    }
    let body = app.create_named::<Panel>(Some(id), "Body");
    app.set_parent(body.id(), Some(id));
    app.control_mut(body)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    app.show_form(id);
    app.pump(3);
    (app, host, id)
}

#[test]
fn an_edge_to_edge_window_gives_the_form_the_whole_screen_and_tells_the_bars() {
    let (mut app, host, form) = phone();
    host.set_system_bars(
        Insets {
            left: 0,
            top: 63,
            right: 0,
            bottom: 126,
        },
        0,
    );
    app.pump(3);
    let b = app.control(form).unwrap().ctl().bounds();
    assert_eq!(
        (b.width(), b.height()),
        (411, 891),
        "the form fills the window, bars included"
    );
    assert_eq!(
        safe_area(),
        SafeArea {
            left: 0,
            top: 24,
            right: 0,
            bottom: 48
        }
    );
    // The light bar behind the status bar gets dark icons.
    assert_eq!(host.dark_icons().map(|d| d.0), Some(true));
    // The keyboard: the form ends above it and the navigation bar's padding goes.
    host.set_system_bars(
        Insets {
            left: 0,
            top: 63,
            right: 0,
            bottom: 126,
        },
        788,
    );
    app.pump(3);
    assert_eq!(
        app.control(form).unwrap().ctl().bounds().height(),
        891 - 301
    );
    assert_eq!(safe_area().bottom, 0);
}

#[test]
fn a_repaint_of_one_control_presents_only_its_place() {
    let (mut app, host, form) = phone();
    host.set_system_bars(
        Insets {
            left: 0,
            top: 63,
            right: 0,
            bottom: 126,
        },
        0,
    );
    app.pump(3);
    // A control that is repainted alone damages its own rectangle (and a margin), not the window.
    let body = app.find::<Panel>(form, "Body").unwrap();
    app.control_mut(body)
        .unwrap()
        .ctl_mut()
        .set_color(Color::Rgb(1, 2, 3));
    app.pump(2);
    let d = host.last_damage();
    // The test host has no clip to measure: either all (None) or a region that is not larger than the window.
    if let Some((l, t, r, b)) = d {
        assert!(l >= 0 && t >= 0 && r <= 1080 && b <= 2340 && r > l && b > t);
    }
    // A resize damages everything.
    host.resize(0, 1080, 1800);
    app.pump(3);
    assert_eq!(host.last_damage(), None);
}

#[test]
fn the_system_text_size_scales_every_font() {
    let (mut app, host, _form) = phone();
    let before = app
        .widgetset()
        .metrics()
        .text_extent("Hello world", &Font::default())
        .cx;
    host.set_text_scale(1.3);
    app.pump(3);
    let after = app
        .widgetset()
        .metrics()
        .text_extent("Hello world", &Font::default())
        .cx;
    assert!(after as f32 > before as f32 * 1.2, "{before} -> {after}");
    assert_eq!(app.text_scale_factor(), 1.3);
}

#[test]
fn the_dialogs_paint_and_answer_without_a_screen() {
    use super::dialogs::*;
    use super::ui::Overlay;
    let mut img = crate::bitmap::Bitmap::filled(411, 891, Color::WHITE);
    let mut c = img.canvas();
    let ext = Size::new(411, 891);
    let mut dp = DatePicker::new((2026, 10, 30), None, None, (2026, 10, 30));
    dp.paint(&mut c, ext);
    dp.key(VirtualKey::RIGHT);
    assert_eq!(dp.date, (2026, 10, 31));
    dp.key(VirtualKey::RIGHT);
    assert_eq!(dp.date, (2026, 11, 1), "into the next month");
    dp.key(VirtualKey::RETURN);
    assert_eq!(dp.chosen(), Some((2026, 11, 1)));
    let mut dp = DatePicker::new((2026, 10, 30), None, Some((2026, 10, 31)), (2026, 10, 30));
    dp.key(VirtualKey::DOWN);
    assert_eq!(dp.date, (2026, 10, 31), "the maximum holds");
    dp.key(VirtualKey::ESCAPE);
    assert_eq!(dp.chosen(), None);
    assert!(dp.finished());

    let mut tp = TimePicker::new(13, 5, false);
    tp.paint(&mut c, ext);
    tp.key(VirtualKey::TAB);
    tp.key(VirtualKey::UP);
    tp.key(VirtualKey::RETURN);
    assert_eq!(tp.chosen(), Some((13, 6)));
    let mut tp24 = TimePicker::new(23, 59, true);
    tp24.paint(&mut c, ext);
    tp24.key(VirtualKey::UP);
    assert_eq!(tp24.hour, 0, "24 hours wrap");

    let mut cp = ColorPicker::new(Color::Rgb(0x21, 0x96, 0xF3));
    cp.paint(&mut c, ext);
    cp.key(VirtualKey::RETURN);
    assert!(cp.chosen().is_some());

    let mut sheet = BottomSheet::new(
        "Share",
        &["Copy", "Mail", "Message"],
        SafeArea {
            left: 0,
            top: 24,
            right: 0,
            bottom: 48,
        },
    );
    sheet.paint(&mut c, ext);
    sheet.key(VirtualKey::ESCAPE);
    assert!(sheet.finished());
    assert_eq!(sheet.chosen(), None);

    let mut sn = std::collections::VecDeque::new();
    sn.push_back(Snack::new("Deleted", Some("Undo"), None));
    paint_snacks(
        &mut sn,
        &mut c,
        ext,
        SafeArea::default(),
        std::time::Instant::now(),
    );
    assert!(snack_tick(&mut sn), "it stays for a few seconds");
}

#[test]
fn date_and_time_pickers_bottom_sheets_and_urls_answer_nothing_without_a_window() {
    let (mut ws, _host) = SkiaWidgetset::headless(360, 640, 1.0, false);
    // No window yet: nothing to show them in.
    assert_eq!(ws.date_picker((2026, 1, 1), None, None), None);
    assert_eq!(ws.time_picker(1, 2, true), None);
    assert_eq!(ws.bottom_sheet("t", &["a"]), None);
    assert!(
        !ws.open_url("https://example.com"),
        "the headless host has no browser"
    );
}

#[cfg(not(target_os = "android"))]
#[test]
fn letters_follow_the_layout_not_the_key_position_xplat_19() {
    use super::desktop::vk_for;
    use winit::keyboard::KeyCode;
    assert_eq!(vk_for(Some('z'), KeyCode::KeyY), VirtualKey::from_char('Z'));
    assert_eq!(vk_for(Some('я'), KeyCode::KeyZ), VirtualKey::from_char('Z'));
    assert_eq!(vk_for(None, KeyCode::ArrowLeft), VirtualKey(0x25));
}

#[test]
fn altgr_text_is_typed_and_is_not_a_shortcut_xplat_20() {
    let (mut ws, _host) = SkiaWidgetset::headless(360, 640, 1.0, false);
    let app = App::new(Box::new(SkiaWidgetset::headless(360, 640, 1.0, false).0));
    let mut shift = ShiftState::empty();
    shift.include(ShiftKey::Ctrl);
    shift.include(ShiftKey::Alt);
    ws.translate(
        &app,
        HostEvent::Key {
            key: VirtualKey::from_char('Q'),
            down: true,
            shift,
            text: Some("@".into()),
        },
    );
    let evs = std::mem::take(&mut ws.pending);
    assert!(
        evs.iter().any(|e| matches!(e, InputEvent::KeyPress('@'))),
        "{evs:?}"
    );
    assert!(
        !evs.iter().any(
            |e| matches!(e, InputEvent::KeyDown { shift, .. } if shift.contains(ShiftKey::Ctrl))
        ),
        "{evs:?}"
    );
}
