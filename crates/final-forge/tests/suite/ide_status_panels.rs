//! The status bar's panels fit their text: rust-analyzer's message, a
//! feature's and the IDE's own message are not cut off at 1920 pixels, the
//! language server has a panel of its own (it shared the assistant's 100
//! pixel one), and what is still cut off shows in full as a hint.

use ccl::graphics::TextMetrics;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::Ide;

/// A pixel device: 8 x 16 pixel glyphs.
struct Px;

impl TextMetrics for Px {
    fn text_extent(&self, text: &str, _font: &Font) -> Size {
        Size::new(text.chars().count() as i32 * 8, 16)
    }
}

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

#[test]
fn the_message_the_language_server_and_the_feature_panels_grow_to_their_text() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    let status = app[ide].status.unwrap();
    let ra = "rust-analyzer: indexing (4/120) core::fmt";
    let debug = "Debug: paused (breakpoint) in orders::main";
    let message = "Paused (breakpoint) in dbgreal2::main at main.rs:13. F9 continues, F8 steps over, F7 steps into.";
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_lsp_status(app, ra);
        i.set_status_item(app, "debug", debug);
        i.set_status(app, message);
    });
    app[status].ctl.set_bounds(0, 0, 1920, 23);
    app[status].measure_panels(&Px, &Font::default());

    // The language server has a panel of its own.
    let (lsp, dbg_panel, ai) = (
        app[ide].lsp_status_panel(),
        app[ide].status_item_index("debug").unwrap(),
        app[ide].status_item_index("ai").unwrap(),
    );
    assert!(
        lsp != dbg_panel && lsp != ai,
        "rust-analyzer {lsp}, debugger {dbg_panel}, assistant {ai}"
    );
    assert_eq!(app[status].panel_text(lsp), ra);
    assert_eq!(app[status].panel_text(dbg_panel), debug);

    // Each fits its text (8 pixels a character, 4 either side).
    let rects = app[status].panel_rects();
    let dump: Vec<String> = (0..rects.len())
        .map(|i| {
            format!(
                "{i}: {:?} least {} -> {}",
                app[status].panel_text(i),
                app[status].panels().get(i).map_or(0, |p| p.width),
                rects[i].width()
            )
        })
        .collect();
    for (i, text) in [(lsp, ra), (dbg_panel, debug)] {
        let need = text.chars().count() as i32 * 8 + 8;
        assert!(
            rects[i].width() >= need,
            "panel {i} is {} wide, its text needs {need}: {text}\n{}",
            rects[i].width(),
            dump.join("\n")
        );
        assert_eq!(app[status].truncated_text(i), None);
    }
    // The message is long: it is the elastic panel, held to no limit but the room the
    // others leave (empty panels are stubs), so at 1920 pixels it is not cut off.
    let need = message.chars().count() as i32 * 8 + 8;
    assert!(
        rects[3].width() >= need,
        "the message panel is {} wide, its text needs {need}\n{}",
        rects[3].width(),
        dump.join("\n")
    );
    assert_eq!(app[status].truncated_text(3), None);
    assert!(
        rects.iter().all(|r| r.right <= 1920) && rects.windows(2).all(|p| p[0].right == p[1].left)
    );
    // The panels with nothing to say take no room.
    let empty: Vec<usize> = (0..rects.len())
        .filter(|i| {
            *i != rects.len() - 1
                && app[status].panel_text(*i).is_empty()
                && app[status].panels().get(*i).is_some_and(|p| p.auto_size)
        })
        .collect();
    assert!(
        !empty.is_empty() && empty.iter().all(|i| rects[*i].width() == 0),
        "empty panels: {empty:?}\n{}",
        dump.join("\n")
    );

    // A narrow window: nothing paints outside the bar, in order and without overlap.
    app[status].ctl.set_bounds(0, 0, 700, 23);
    let rects = app[status].panel_rects();
    // (There the message is cut off, and its full text is the hint.)
    assert_eq!(app[status].truncated_text(3), Some(message));
    assert_eq!(rects.last().unwrap().right, 700);
    assert!(
        rects
            .iter()
            .all(|r| r.left >= 0 && r.left <= r.right && r.right <= 700)
    );
    assert!(rects.windows(2).all(|p| p[0].right == p[1].left));
}
