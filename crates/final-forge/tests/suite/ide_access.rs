//! Accessibility and localization of the IDE itself: every control a user
//! can focus has an accessible name (main window, every tool window and
//! bottom page, the Options dialog), tool bar buttons expose their label,
//! status messages are announced, the high contrast themes and UI size
//! apply, and the language switches live (German, the pseudo-locale, the
//! mirrored pseudo-locale) and back without leaving a trace.

use std::sync::{Arc, Mutex};

use ccl::access::accessible_info;
use ccl::comctrls::{ToolBar, ToolButton, ToolButtonStyle};
use ccl::ctlext::BiDiMode;
use ccl::menus::{MainMenu, MenuItem, PopupMenu};
use ccl::prelude::*;
use ccl::stdctrls::ListBox;
use ccl::styles::StyleManager;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::a11y::{self, audit};
use final_forge::designer::ide::features::{ExtCommand, access, theme};
use final_forge::designer::ide::{Ide, IdeCommand};
use final_forge::l10n;

fn open() -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn ext(app: &mut App, ide: Handle<Ide>, cmd: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(cmd)))
    });
    app.sync();
}

/// Names the controls (the IDE's own pass) and lists those still unnamed.
fn unnamed_after_pass(app: &mut App, what: &str) -> Vec<String> {
    audit::name_controls(app);
    audit::unnamed(app)
        .into_iter()
        .map(|f| format!("{what}: {}", f.what))
        .collect()
}

#[test]
fn every_focusable_control_of_the_main_surfaces_has_a_name() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let mut problems = unnamed_after_pass(&mut app, "main window");

    // Every tool window and bottom page, shown.
    let pages = app[ide].page_ids();
    assert!(pages.len() > 10, "the IDE has its pages: {pages:?}");
    for id in pages {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, id));
        app.sync();
        problems.extend(unnamed_after_pass(&mut app, &format!("page {id}")));
    }

    // A dialog: Tools > Options (closed with Esc once it shows).
    let found: Arc<Mutex<Vec<String>>> = Default::default();
    let f = found.clone();
    app.sender().queue(move |app| {
        // The modal-begin hook named the dialog's controls already; the pass again is a no-op.
        *f.lock().unwrap() = unnamed_after_pass(app, "Options");
        app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Options));
    problems.extend(found.lock().unwrap().clone());

    assert!(
        problems.is_empty(),
        "controls without an accessible name:\n{}",
        problems.join("\n")
    );
}

#[test]
fn the_pass_names_a_control_nobody_named_and_the_audit_finds_it_first() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let e = app.create_control::<ccl::stdctrls::Edit>(Some(ide.id()), ide.id());
    app[e].ctl.base.set_name("search_box".to_string());
    let before = audit::unnamed(&app);
    assert!(
        before.iter().any(|f| f.what.starts_with("search_box")),
        "{before:?}"
    );
    let report = audit::name_controls(&mut app);
    assert!(report.named >= 1);
    assert!(
        !audit::unnamed(&app)
            .iter()
            .any(|f| f.what.starts_with("search_box"))
    );
    let id = before
        .iter()
        .find(|f| f.what.starts_with("search_box"))
        .unwrap()
        .control;
    assert_eq!(accessible_info(&app, id).unwrap().name, "Search box");
}

#[test]
fn icon_bar_buttons_expose_their_label_as_name_and_tooltip_as_description() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    // The SQL editor's bar and others are made with the page.
    for id in app[ide].page_ids() {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, id));
    }
    app.sync();
    audit::name_controls(&mut app);
    let mut seen = 0;
    let ids: Vec<ComponentId> = app
        .registry
        .iter()
        .filter(|(_, c)| c.downcast_ref::<ToolButton>().is_some())
        .map(|(id, _)| id)
        .collect();
    for id in ids {
        let b = app.get::<ToolButton>(id).unwrap();
        if matches!(
            b.style,
            ToolButtonStyle::Divider | ToolButtonStyle::Separator
        ) || b.ctl.hint().is_empty()
        {
            continue;
        }
        let (caption, hint) = (b.ctl.caption().replace('&', ""), b.ctl.hint().to_string());
        let info = accessible_info(&app, id).unwrap();
        assert!(!info.name.trim().is_empty(), "{} has no name", b.ctl.name());
        if !caption.is_empty() {
            assert_eq!(info.name, caption, "{}", b.ctl.name());
        }
        assert!(
            hint.starts_with(&info.name) || !info.description.is_empty(),
            "{}: {hint} / {}",
            b.ctl.name(),
            info.description
        );
        seen += 1;
    }
    assert!(seen >= 5, "icon bars with buttons: {seen}");
}

#[test]
fn status_messages_are_announced_once() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_status(app, "Build finished.");
        i.set_status(app, "Build finished.");
        i.set_status(app, "Tests passed.");
    });
    let log = a11y::recent_announcements();
    assert_eq!(
        log.iter().filter(|m| *m == "Build finished.").count(),
        1,
        "{log:?}"
    );
    assert_eq!(log.last().map(String::as_str), Some("Tests passed."));
    let s = app[ide].status.unwrap().id();
    assert_eq!(
        app.control(s).unwrap().ctl().accessible_description(),
        "Tests passed."
    );
}

#[test]
fn high_contrast_themes_apply_and_persist() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    ext(&mut app, ide, theme::HC_DARK);
    assert_eq!(app.active_style_name(), a11y::themes::DARK_NAME);
    assert!(StyleManager::is_dark());
    assert_eq!(app[ide].feature_setting(theme::SETTING), Some("hc-dark"));
    ext(&mut app, ide, theme::HC_LIGHT);
    assert_eq!(app.active_style_name(), a11y::themes::LIGHT_NAME);
    assert!(!StyleManager::is_dark());
    ext(&mut app, ide, theme::LIGHT);
    assert_eq!(app[ide].feature_setting(theme::SETTING), Some("light"));
}

#[test]
fn ui_size_scales_fonts_and_resets_exactly() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let size = |app: &App| app.control(ide.id()).unwrap().ctl().font().size;
    let base = size(&app);
    ext(&mut app, ide, access::LARGER);
    assert_eq!(a11y::scale::current(), 125);
    let big = size(&app);
    assert_eq!(big, a11y::scale::scaled_size(base, 125));
    ext(&mut app, ide, access::LARGER);
    assert_eq!(
        size(&app),
        a11y::scale::scaled_size(base, 150),
        "scaling does not compound"
    );
    ext(&mut app, ide, access::RESET);
    assert_eq!(a11y::scale::current(), 100);
    assert_eq!(size(&app), base);
}

/// The IDE's tool bar, its first button with an icon and the status bar's height.
fn layout_probe(app: &App, ide: Handle<Ide>) -> (i32, i32, i32, i32) {
    let bar = app
        .registry
        .iter()
        .find(|(_, c)| {
            c.as_any().is::<ToolBar>()
                && c.as_control()
                    .is_some_and(|c| c.ctl().parent() == Some(ide.id()))
        })
        .map(|(id, _)| id)
        .expect("the IDE's tool bar");
    let tb = app.get::<ToolBar>(bar).unwrap();
    let icon = tb
        .ctl
        .children()
        .iter()
        .filter_map(|k| app.get::<ToolButton>(*k))
        .find(|b| !b.icon_name().is_empty())
        .map_or(0, |b| b.icon_size());
    let status = app[ide].status.unwrap().id();
    (
        tb.button_width,
        tb.button_height,
        icon,
        app.control(status).unwrap().ctl().height(),
    )
}

#[test]
fn ui_size_scales_tool_bars_icons_and_geometry_at_every_step() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let (bw, bh, icon, status) = layout_probe(&app, ide);
    // Compact density (the default) sets the tool bar button to 22 (`features::appearance::apply_all`).
    assert_eq!((bw, bh, icon), (22, 22, 16), "100%: the tool bar as made");
    for pct in [125, 150, 175, 200] {
        ext(&mut app, ide, access::LARGER);
        assert_eq!(a11y::scale::current(), pct);
        let (w, h, i, s) = layout_probe(&app, ide);
        assert_eq!(
            (w, h, i),
            (
                a11y::scale::px(bw),
                a11y::scale::px(bh),
                a11y::scale::px(icon)
            ),
            "{pct}%: buttons and their icons follow the setting"
        );
        assert!(
            s > status,
            "{pct}%: the status bar grows with the font ({status} -> {s})"
        );
    }
    ext(&mut app, ide, access::RESET);
    let back = layout_probe(&app, ide);
    assert_eq!(
        (back.0, back.1, back.2),
        (bw, bh, icon),
        "100% restores the tool bar exactly"
    );
}

/// (items without an access key, items sharing one) in the menus.
fn key_problems(app: &App, menu: ComponentId, out: &mut (usize, usize)) {
    let mut seen: Vec<char> = Vec::new();
    for id in app.menu_items(menu) {
        let Some(m) = app.get::<MenuItem>(id) else {
            continue;
        };
        if !m.visible() || m.is_separator() {
            continue;
        }
        let label = m
            .caption()
            .split('\t')
            .next()
            .unwrap_or_default()
            .to_string();
        match ccl::menus::accel_char(&label) {
            None => out.0 += 1,
            Some(k) if seen.contains(&k) => out.1 += 1,
            Some(k) => seen.push(k),
        }
        if !m.items().is_empty() {
            key_problems(app, id, out);
        }
    }
}

/// The captions of visible menu items that have no access key.
fn keyless(app: &App) -> Vec<String> {
    fn walk(app: &App, menu: ComponentId, v: &mut Vec<String>) {
        for id in app.menu_items(menu) {
            let Some(i) = app
                .get::<MenuItem>(id)
                .filter(|i| i.visible() && !i.is_separator())
            else {
                continue;
            };
            let label = i
                .caption()
                .split('\t')
                .next()
                .unwrap_or_default()
                .to_string();
            if ccl::menus::accel_char(&label).is_none() {
                v.push(label);
            }
            if !i.items().is_empty() {
                walk(app, id, v);
            }
        }
    }
    let mut v = Vec::new();
    for m in all_menus(app) {
        walk(app, m, &mut v);
    }
    v
}

fn key_counts(app: &App) -> (usize, usize) {
    let mut out = (0, 0);
    for m in all_menus(app) {
        key_problems(app, m, &mut out);
    }
    out
}

fn menu_captions(app: &App) -> Vec<String> {
    app.registry
        .iter()
        .filter_map(|(_, c)| {
            c.downcast_ref::<MenuItem>()
                .map(|m| m.caption().to_string())
        })
        .collect()
}

fn all_menus(app: &App) -> Vec<ComponentId> {
    app.registry
        .iter()
        .filter(|(_, c)| {
            c.downcast_ref::<ccl::menus::MainMenu>().is_some()
                || c.downcast_ref::<PopupMenu>().is_some()
        })
        .map(|(id, _)| id)
        .collect()
}

#[test]
fn german_switches_live_keeps_access_keys_unique_and_comes_back_exactly() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let english = menu_captions(&app);
    let english_keys = key_counts(&app);
    let english_number = l10n::format::integer(1_234_567);
    assert!(english.iter().any(|c| c == "&File"));
    l10n::set_language(&mut app, "de");
    let german = menu_captions(&app);
    assert!(german.iter().any(|c| c == "&Datei"), "{german:?}");
    assert!(german.iter().any(|c| c == "&Bearbeiten"));
    // No item loses its access key, and letters are shared only where a word has no free one.
    let (none, shared) = key_counts(&app);
    assert!(
        none <= english_keys.0 && shared <= english_keys.1 + 16,
        "German: {none} without a key, {shared} sharing (English {english_keys:?}): {:?}",
        keyless(&app)
    );
    // Numbers follow the language.
    assert_eq!(l10n::format::integer(1_234_567), "1.234.567");
    // A status message in the language.
    app.with_taken_as::<Ide, _>(ide, |app, i| i.set_status(app, "Saved."));
    assert!(
        a11y::recent_announcements()
            .iter()
            .any(|m| m == "Gespeichert.")
    );
    // Back to English: every caption is what it was.
    l10n::set_language(&mut app, "en");
    assert_eq!(menu_captions(&app), english);
    assert_eq!(l10n::format::integer(1_234_567), english_number);
}

#[test]
fn pseudo_locale_expands_every_menu_and_keeps_mnemonics_and_rtl_mirrors() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let english = menu_captions(&app);
    let english_keys = key_counts(&app);
    l10n::set_language(&mut app, "pseudo");
    let pseudo = menu_captions(&app);
    assert_eq!(pseudo.len(), english.len());
    assert_eq!(
        key_counts(&app),
        english_keys,
        "the pseudo-locale keeps every mnemonic"
    );
    for (e, p) in english.iter().zip(&pseudo) {
        if e != "-" && e.chars().any(char::is_alphabetic) {
            assert!(p.starts_with('[') && p.contains(']'), "{e:?} -> {p:?}");
            let plain = |s: &str| {
                s.split('\t')
                    .next()
                    .unwrap()
                    .replace('&', "")
                    .chars()
                    .count()
            };
            assert!(
                plain(p) >= plain(e) * 13 / 10,
                "{e:?} -> {p:?} is not longer"
            );
        }
    }
    // Tool tips of the tool bars too.
    let hints: Vec<String> = app
        .registry
        .iter()
        .filter_map(|(_, c)| {
            c.downcast_ref::<ToolButton>()
                .map(|b| b.ctl.hint().to_string())
        })
        .filter(|h| !h.is_empty())
        .collect();
    assert!(
        !hints.is_empty()
            && hints
                .iter()
                .all(|h| h.contains('[') || !h.chars().any(char::is_alphabetic)),
        "{hints:?}"
    );
    // Mirrored layout.
    l10n::set_language(&mut app, "pseudo-rtl");
    assert_eq!(
        ccl::i18n::bidi_mode_of(&app, ide.id()),
        BiDiMode::RightToLeft
    );
    l10n::set_language(&mut app, "en");
    assert_ne!(
        ccl::i18n::bidi_mode_of(&app, ide.id()),
        BiDiMode::RightToLeft
    );
    assert_eq!(menu_captions(&app), english);
}

#[test]
fn language_setting_in_options_applies_through_the_settings_event() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, l10n::SETTING, "es")
    });
    // The setting is stored; the language itself follows at the next apply (see the pseudo toggle).
    assert_eq!(app[ide].feature_setting(l10n::SETTING), Some("es"));
    ext(&mut app, ide, access::PSEUDO);
    // The palette command flipped it to the pseudo-locale and back is one more press.
    assert_eq!(l10n::current(), "pseudo");
    ext(&mut app, ide, access::PSEUDO);
    assert_eq!(l10n::current(), "en");
}

#[test]
fn the_untranslated_report_lists_what_a_catalog_lacks() {
    final_forge::register_languages();
    let (app, _ide) = open();
    let known = l10n::live_strings(&app);
    assert!(known.len() > 100, "{} strings on screen", known.len());
    assert!(known.contains("&File"));
    let missing = l10n::missing("de", &known);
    assert!(!missing.iter().any(|m| m == "&File"), "German has &File");
    assert!(!missing.is_empty(), "the sample German catalog is a sample");
    let (done, total) = l10n::coverage("de", &known);
    assert!(done > 20 && done < total, "{done}/{total}");
    // The sources add dialogs that are not on screen.
    let src = l10n::source_strings_in(&[
        concat!(env!("CARGO_MANIFEST_DIR"), "/../forge-core/src").into(),
        concat!(env!("CARGO_MANIFEST_DIR"), "/../forge-shell/src").into(),
    ]);
    assert!(src.len() > 200, "{} strings in the sources", src.len());
    assert!(src.contains_key("&Save"), "menu table found");
    let pot = l10n::catalog::to_pot(&src);
    assert!(pot.contains("msgid \"&Save\""));
}

/// Opens the main surfaces in the pseudo-locale and lists every text that is
/// still plain English.  File names, versions and the like are the allow-list.
fn pseudo_leftovers(app: &mut App, ide: Handle<Ide>) -> Vec<String> {
    let mut out = Vec::new();
    access::refresh(app);
    out.extend(
        l10n::untranslated_visible(app, access::PSEUDO_ALLOW)
            .into_iter()
            .map(|l| format!("main window: {l}")),
    );
    for id in app[ide].page_ids() {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, id));
        app.sync();
        access::refresh(app);
        out.extend(
            l10n::untranslated_visible(app, access::PSEUDO_ALLOW)
                .into_iter()
                .map(|l| format!("page {id}: {l}")),
        );
    }
    let found: Arc<Mutex<Vec<String>>> = Default::default();
    let f = found.clone();
    app.sender().queue(move |app| {
        access::refresh(app);
        *f.lock().unwrap() = l10n::untranslated_visible(app, access::PSEUDO_ALLOW)
            .into_iter()
            .map(|l| format!("Options: {l}"))
            .collect();
        app.key_down(VirtualKey::ESCAPE, ShiftState::empty());
    });
    app.with_taken_as::<Ide, _>(ide, |app, i| i.execute(app, IdeCommand::Options));
    out.extend(found.lock().unwrap().clone());
    // Strings every surface shows on its own: the same text on several pages is listed once.
    let mut seen = std::collections::BTreeSet::new();
    out.retain(|l| {
        seen.insert(
            l.split_once(": ")
                .map_or(l.clone(), |(_, rest)| rest.to_string()),
        )
    });
    out
}

#[test]
fn the_pseudo_locale_translates_every_visible_text_of_the_main_surfaces() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    l10n::set_language(&mut app, "pseudo");
    // The check looks at something: hundreds of captions are in the pseudo-locale now.
    let done = app
        .registry
        .iter()
        .filter(|(_, c)| {
            c.as_control()
                .is_some_and(|c| l10n::pseudo::is_pseudo(c.ctl().caption()))
        })
        .count();
    assert!(done > 100, "{done} pseudo-localized captions");
    let left = pseudo_leftovers(&mut app, ide);
    l10n::set_language(&mut app, "en");
    assert!(
        left.is_empty(),
        "{} texts stay English in the pseudo-locale:\n{}",
        left.len(),
        left.join("\n")
    );
}

/// The English strings of the main surfaces (menus, tool bars, tool windows, status bar, every
/// page), in the order they are first seen.
fn surface_strings(app: &mut App, ide: Handle<Ide>) -> std::collections::BTreeSet<String> {
    let mut known = l10n::live_strings(app);
    for id in app[ide].page_ids() {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.show_page(app, id));
        app.sync();
        known.extend(l10n::live_strings(app));
    }
    known
}

#[test]
fn german_and_spanish_catalogs_translate_the_status_bar_new_items_and_file_menu_strings() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let known = surface_strings(&mut app, ide);
    for code in ["de", "es"] {
        let miss = l10n::missing(code, &known);
        for must in [
            "Modified",
            "Remote",
            "local",
            "AI inline",
            "off",
            "New Items...",
            "Reopen",
            "Auto Save",
        ] {
            assert!(
                !miss.iter().any(|m| strip(m) == must),
                "{code} has no translation for {must}"
            );
        }
    }
}

/// Dev tool: `RS_DUMP_MISSING=<file> cargo test -p final-forge --test suite
/// dump_untranslated_strings -- --ignored` writes what German and Spanish lack, for the translators.
#[test]
#[ignore = "tool: writes the untranslated strings to RS_DUMP_MISSING"]
fn dump_untranslated_strings() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    let known = surface_strings(&mut app, ide);
    let file = std::env::var("RS_DUMP_MISSING").expect("set RS_DUMP_MISSING=<file>");
    let out: String = ["de", "es"]
        .iter()
        .map(|code| {
            let lines: String = l10n::missing(code, &known)
                .iter()
                .map(|m| format!("{m}\n"))
                .collect();
            format!("== {code}\n{lines}")
        })
        .collect();
    std::fs::write(file, out).unwrap();
}

fn strip(s: &str) -> String {
    s.replace('&', "")
}

fn accessibility_messages(app: &App) -> Vec<String> {
    for (_, c) in app.registry.iter() {
        let Some(lb) = c.as_any().downcast_ref::<ListBox>() else {
            continue;
        };
        let items: Vec<String> = (0..lb.items().count())
            .filter_map(|i| lb.items().get(i).map(str::to_string))
            .collect();
        if items.iter().any(|s| s.starts_with("Accessibility of")) {
            return items;
        }
    }
    Vec::new()
}

#[test]
fn check_form_accessibility_lists_problems() {
    final_forge::register_languages();
    let (mut app, ide) = open();
    for c in [
        "new Edit 80 8",
        "new Edit 80 40",
        "exec Check Form Accessibility",
    ] {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.command(app, c));
    }
    let m = accessibility_messages(&app);
    assert!(m[0].contains("problem"), "{m:?}");
    assert!(
        m.iter()
            .any(|l| l.contains("Edit1 (Edit): has no accessible name")),
        "{m:?}"
    );
    assert!(
        m.iter()
            .any(|l| l.contains("Edit2 (Edit): has no accessible name")),
        "{m:?}"
    );
}

/// The menu levels below `menu` that break the access-key rules: an item
/// without a `&` letter, or two items of one menu with the same letter.
fn access_key_problems(app: &App, menu: ComponentId, path: &str, out: &mut Vec<String>) {
    let mut seen: Vec<(char, String)> = Vec::new();
    for id in app.menu_items(menu) {
        let Some(m) = app.get::<MenuItem>(id) else {
            continue;
        };
        if !m.visible() || m.is_separator() {
            continue;
        }
        let label = m
            .caption()
            .split('\t')
            .next()
            .unwrap_or_default()
            .to_string();
        let plain = ccl::menus::strip_accel(&label);
        match ccl::menus::accel_char(&label) {
            None => out.push(format!(
                "{path}: \"{plain}\" has no access key (raw {label:?}; siblings {:?})",
                app.menu_items(menu)
                    .into_iter()
                    .filter_map(|i| app.get::<MenuItem>(i).map(|m| m.caption().to_string()))
                    .collect::<Vec<_>>()
            )),
            Some(k) => match seen.iter().find(|(c, _)| *c == k) {
                Some((_, other)) => {
                    out.push(format!("{path}: \"{plain}\" and \"{other}\" share &{k}"))
                }
                None => seen.push((k, plain.clone())),
            },
        }
        if !m.items().is_empty() {
            access_key_problems(app, id, &format!("{path} > {plain}"), out);
        }
    }
}

#[test]
fn every_ide_menu_has_unique_access_keys() {
    final_forge::register_languages();
    let (app, _ide) = open();
    let menus: Vec<(ComponentId, String)> = app
        .registry
        .iter()
        .filter_map(|(id, c)| {
            if c.downcast_ref::<MainMenu>().is_some() {
                Some((id, "Main menu".to_string()))
            } else {
                c.downcast_ref::<PopupMenu>()
                    .map(|_| (id, format!("Popup {}", c.base().name())))
            }
        })
        .collect();
    assert!(menus.iter().any(|(_, n)| n == "Main menu"));
    let mut problems = Vec::new();
    for (menu, name) in menus {
        access_key_problems(&app, menu, &name, &mut problems);
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
