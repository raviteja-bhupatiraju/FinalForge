//! First run, headless: the Help menu's new commands, the product tour
//! stepping to its end, the Getting Started ticks, and the printable
//! keyboard sheet.

use ccl::menus::MenuItem;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};
use final_forge::onboarding::checklist::ITEMS;
use final_forge::onboarding::guided;

fn ide() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn exec(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(id)))
    });
    app.sync();
}

#[test]
fn the_help_menu_has_the_first_run_commands() {
    final_forge::register_languages();
    let (app, ide) = ide();
    let menu = app[ide].form.menu().unwrap();
    let help = *app
        .menu_items(menu)
        .iter()
        .find(|i| app[Handle::<MenuItem>::from_id(**i)].plain_caption() == "Help")
        .unwrap();
    let items: Vec<String> = app
        .menu_items(help)
        .iter()
        .map(|i| app[Handle::<MenuItem>::from_id(*i)].plain_caption())
        .collect();
    for want in [
        "Check Environment...",
        "Product Tour",
        "Sample Database Walkthrough",
        "Getting Started Checklist",
        "Print Keyboard Shortcuts",
    ] {
        assert!(items.iter().any(|i| i == want), "{want} in {items:?}");
    }
}

#[test]
fn the_product_tour_plays_to_its_end_and_ticks_the_checklist() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    assert!(!app[ide].onboarding_progress().is_done("tour"));
    exec(&mut app, ide, "Onboarding.ProductTour");
    let steps = guided::PRODUCT.steps.len();
    // Back at the first step does nothing; Next walks to the last step; one more ends the tour.
    exec(&mut app, ide, "Onboarding.TourBack");
    for _ in 0..steps - 1 {
        exec(&mut app, ide, "Onboarding.TourNext");
        assert!(
            !app[ide].onboarding_progress().is_done("tour"),
            "not before the end"
        );
    }
    exec(&mut app, ide, "Onboarding.TourNext");
    assert!(app[ide].onboarding_progress().is_done("tour"));
    // Stopping a second run early ticks nothing new and leaves no tour behind.
    exec(&mut app, ide, "Onboarding.ProductTour");
    exec(&mut app, ide, "Onboarding.TourStop");
    exec(&mut app, ide, "Onboarding.TourNext");
}

/// The buttons of the tour window now shown: `(serial, back, next, stop)`.
fn tour_buttons(
    app: &App,
    ide: Handle<Ide>,
) -> Option<(u32, ComponentId, ComponentId, ComponentId)> {
    (1..=80u32).rev().find_map(|n| {
        let find = |what: &str| {
            app.find_component(ide.id(), &format!("Tour{n}_{what}"))
                .filter(|id| app.exists(*id))
        };
        Some((n, find("back")?, find("next")?, find("stop")?))
    })
}

fn button_state(app: &App, id: ComponentId) -> (Rect, bool, String, String) {
    let b = app
        .get::<ccl::comctrls::ToolButton>(id)
        .expect("a tool button");
    (
        b.ctl.bounds(),
        b.ctl.enabled(),
        b.icon_name().to_string(),
        b.ctl.hint().to_string(),
    )
}

/// Back and Next are the same two icons at the same places on every step (the window is made
/// anew at each step), with the right state: Back is grayed on the first step, Next becomes
/// Finish on the last, the three buttons never overlap and Stop is always there.
#[test]
fn the_tour_buttons_stay_put_and_show_the_right_icons_on_every_step() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    exec(&mut app, ide, "Onboarding.ProductTour");
    let steps = guided::PRODUCT.steps.len();
    let (_, b0, n0, s0) = tour_buttons(&app, ide).expect("the tour window");
    let (back_at, next_at, stop_at) = (
        button_state(&app, b0).0,
        button_state(&app, n0).0,
        button_state(&app, s0).0,
    );
    // Forward to the last step, then all the way back.
    let mut walk: Vec<(usize, &str)> = vec![(0, "")];
    walk.extend((1..steps).map(|i| (i, "Onboarding.TourNext")));
    walk.extend((0..steps - 1).rev().map(|i| (i, "Onboarding.TourBack")));
    for (step_no, (index, how)) in walk.into_iter().enumerate() {
        if !how.is_empty() {
            exec(&mut app, ide, how);
        }
        let (_, b, n, s) =
            tour_buttons(&app, ide).unwrap_or_else(|| panic!("no tour window at walk {step_no}"));
        let (back, next, stop) = (
            button_state(&app, b),
            button_state(&app, n),
            button_state(&app, s),
        );
        let at = format!("step {} (walk {step_no})", index + 1);
        assert_eq!(
            (back.0, next.0, stop.0),
            (back_at, next_at, stop_at),
            "the buttons moved at {at}"
        );
        assert_eq!(back.2, "chevron-left", "Back's icon at {at}");
        assert!(back.3.starts_with("Back"), "Back's tip at {at}: {}", back.3);
        assert_eq!(back.1, index > 0, "Back's state at {at}");
        let last = index + 1 == steps;
        assert_eq!(
            next.2,
            if last { "check" } else { "chevron-right" },
            "Next's icon at {at}"
        );
        assert!(
            next.3.starts_with(if last { "Finish" } else { "Next" }),
            "Next's tip at {at}: {}",
            next.3
        );
        assert!(next.1, "Next is always on at {at}");
        assert_eq!(stop.2, "x", "Stop's icon at {at}");
        assert!(
            stop.1 && stop.3.starts_with("Stop"),
            "Stop at {at}: {:?}",
            stop
        );
        for (a, b) in [(back.0, next.0), (back.0, stop.0), (next.0, stop.0)] {
            let overlap =
                a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
            assert!(!overlap, "{a:?} and {b:?} overlap at {at}");
        }
    }
}

#[test]
fn ticks_are_kept_in_the_settings_and_the_list_has_every_first_step() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.onboarding_mark(app, "project");
        i.onboarding_mark(app, "environment");
        i.onboarding_mark(app, "nonsense");
    });
    let kept = app[ide]
        .feature_setting("onboarding.done")
        .unwrap()
        .to_string();
    assert_eq!(kept, "environment,project");
    assert_eq!(app[ide].onboarding_progress().count(), 2);
    for key in [
        "project",
        "tour",
        "environment",
        "toolchains",
        "lesson",
        "keys",
        "run",
        "database",
        "help",
    ] {
        assert!(ITEMS.iter().any(|i| i.key == key), "{key}");
    }
}

#[test]
fn the_printable_sheet_prints_when_asked() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    exec(&mut app, ide, "Help.KeyboardShortcuts");
    let path =
        final_forge::tempdirs::private_temp_dir().join("final-forge-keyboard-shortcuts.html");
    let page = std::fs::read_to_string(&path).unwrap();
    assert!(page.contains("id=\"print\"") && !page.contains("setTimeout"));
    exec(&mut app, ide, "Onboarding.PrintShortcuts");
    let page = std::fs::read_to_string(&path).unwrap();
    assert!(
        page.contains("setTimeout(() => window.print()"),
        "the print dialog opens with the page"
    );
}

// ---- Stop always ends the tour -----------------------------------------------------------

/// How a test asks for Stop.
#[derive(Clone, Copy, Debug)]
enum Way {
    /// A click on the window's Stop button.
    Button,
    /// The Esc key, with the tour window active.
    Esc,
    /// Alt+S, with the tour window active.
    AltS,
    /// The window's close box.
    CloseBox,
    /// A click on the Stop button while the IDE is busy (taken, as in a command that waits).
    ButtonWhileBusy,
}

/// The frame panels around the target: thin accent-colored panels owned by the IDE form.
fn frame_panels(app: &App, ide: Handle<Ide>) -> usize {
    let kids = app[ide].form.ctl.children().to_vec();
    kids.into_iter()
        .filter(|k| {
            app.get::<ccl::extctrls::Panel>(*k)
                .is_some_and(|p| p.ctl.color() == Color::ACCENT)
        })
        .count()
}

/// Nothing of a tour is left: no window, no frame; Next does not bring one back.
fn assert_no_tour(app: &mut App, ide: Handle<Ide>, at: &str) {
    app.sync();
    app.idle();
    app.sync();
    assert!(
        tour_buttons(app, ide).is_none(),
        "the tour window is still there {at}"
    );
    assert_eq!(frame_panels(app, ide), 0, "the frame is still there {at}");
    exec(app, ide, "Onboarding.TourNext");
    exec(app, ide, "Onboarding.TourBack");
    assert!(
        tour_buttons(app, ide).is_none(),
        "a stopped tour came back {at}"
    );
    assert_eq!(
        frame_panels(app, ide),
        0,
        "a stopped tour framed something {at}"
    );
}

fn stop_by(app: &mut App, ide: Handle<Ide>, way: Way) {
    let (_, _, next, stop) = tour_buttons(app, ide).expect("the tour window");
    let _ = next;
    let form = app.control(stop).and_then(|c| c.ctl().parent());
    // The window's own form (the bar is a child of it).
    let form = form
        .and_then(|bar| app.control(bar).and_then(|c| c.ctl().parent()))
        .unwrap_or(ide.id());
    match way {
        Way::Button => app.click(stop),
        Way::ButtonWhileBusy => {
            app.with_taken_as::<Ide, _>(ide, |app, _| app.click(stop));
        }
        Way::Esc | Way::AltS => {
            app.show_form(form);
            app.sync();
            let (key, shift) = if matches!(way, Way::Esc) {
                (VirtualKey::ESCAPE, ShiftState::empty())
            } else {
                (VirtualKey::from_char('S'), ShiftState::of(&[ShiftKey::Alt]))
            };
            app.key_down(key, shift);
        }
        Way::CloseBox => {
            app.close_form(form);
        }
    }
    app.sync();
}

/// Stop on the first, a middle and the last step of every tour, by every way: the tour is gone
/// at once (window, frame, state), and the tour can start again afterwards from step 1.
#[test]
fn stop_ends_every_tour_at_every_step_in_every_way() {
    final_forge::register_languages();
    for tour in guided::TOURS {
        let command = if tour.id == "product" {
            "Onboarding.ProductTour"
        } else {
            "Onboarding.SampleDatabaseTour"
        };
        let steps = tour.steps.len();
        for way in [
            Way::Button,
            Way::Esc,
            Way::AltS,
            Way::CloseBox,
            Way::ButtonWhileBusy,
        ] {
            for at in [0, steps / 2, steps - 1] {
                let (mut app, ide) = ide();
                exec(&mut app, ide, command);
                for _ in 0..at {
                    let (_, _, next, _) = tour_buttons(&app, ide).expect("the tour window");
                    app.click(next);
                }
                assert!(
                    tour_buttons(&app, ide).is_some(),
                    "{} step {} has no window",
                    tour.id,
                    at + 1
                );
                stop_by(&mut app, ide, way);
                let what = format!("({}, step {} of {steps}, {way:?})", tour.id, at + 1);
                assert_no_tour(&mut app, ide, &what);
                assert!(
                    !app[ide].onboarding_progress().is_done("tour"),
                    "stopping ticked the checklist {what}"
                );
                // Again from the start.
                exec(&mut app, ide, command);
                assert!(
                    tour_buttons(&app, ide).is_some(),
                    "the tour does not start again {what}"
                );
                exec(&mut app, ide, "Onboarding.TourStop");
                assert_no_tour(&mut app, ide, &what);
            }
        }
    }
}

/// Two Stops in a row, Stop with no tour, and a tour started twice leave nothing behind.
#[test]
fn stop_twice_and_start_twice_are_harmless() {
    final_forge::register_languages();
    let (mut app, ide) = ide();
    exec(&mut app, ide, "Onboarding.TourStop");
    exec(&mut app, ide, "Onboarding.ProductTour");
    exec(&mut app, ide, "Onboarding.ProductTour");
    let windows = (1..=80u32)
        .filter(|n| {
            app.find_component(ide.id(), &format!("Tour{n}_stop"))
                .is_some_and(|id| app.exists(id))
        })
        .count();
    assert_eq!(windows, 1, "one tour window, not two");
    exec(&mut app, ide, "Onboarding.TourStop");
    exec(&mut app, ide, "Onboarding.TourStop");
    assert_no_tour(&mut app, ide, "after two Stops");
}
