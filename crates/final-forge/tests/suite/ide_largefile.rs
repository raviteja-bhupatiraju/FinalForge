//! Large File Mode (`features/largefile.rs`): a file over the threshold opens without a question,
//! with highlighting, minimap, folding and wrap off and never sent to the language server; the
//! command turns the features back on; past the ceiling the file is refused; with the mode off
//! the old behavior stays.

use std::path::{Path, PathBuf};

use ccl::extra::codeedit::CodeLanguage;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::largefile::{self, Class, Limits};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};

fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ff_large_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn new_ide(dir: &Path, settings: &[(&str, &str)]) -> (App, Handle<Ide>) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.use_settings_file(app, dir.join("settings.txt"));
        for (k, v) in settings {
            i.set_feature_setting(app, k, *v);
        }
    });
    app.show_form(ide);
    app.sync();
    (app, ide)
}

fn write(path: &Path, mb: f64) {
    let line = "fn demo() { let value = 12345; } // padding padding padding padding\n";
    let n = (mb * 1_048_576.0) as usize / line.len() + 1;
    std::fs::write(path, line.repeat(n)).unwrap();
}

fn open(app: &mut App, ide: Handle<Ide>, path: &Path) -> bool {
    let r = app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, path, None));
    app.pump(3);
    r.unwrap_or(false)
}

fn run(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(id)))
    });
    app.pump(3);
}

#[test]
fn limits_classify_by_size_and_settings() {
    let none = |_: &str| None;
    let l = Limits::from_settings(none);
    assert_eq!((l.threshold, l.ceiling), (5 << 20, 512 << 20));
    assert_eq!(l.classify(5 << 20), Class::Normal);
    assert_eq!(l.classify((5 << 20) + 1), Class::Large);
    assert_eq!(l.classify((512 << 20) + 1), Class::TooBig);
    let off = Limits::from_settings(|k| (k == "largefile.enabled").then_some("false"));
    assert_eq!(off.classify(100 << 20), Class::Normal);
    // A bad number falls back; the ceiling never sits under the threshold.
    let odd = Limits::from_settings(|k| match k {
        "largefile.threshold_mb" => Some("20"),
        "largefile.ceiling_mb" => Some("abc"),
        _ => None,
    });
    assert_eq!(odd.threshold, 20 << 20);
    let low = Limits::from_settings(|k| match k {
        "largefile.threshold_mb" => Some("20"),
        "largefile.ceiling_mb" => Some("3"),
        _ => None,
    });
    assert_eq!(low.ceiling, low.threshold);
}

#[test]
fn a_file_over_the_default_threshold_opens_in_large_file_mode() {
    let dir = temp("default");
    let (mut app, ide) = new_ide(&dir, &[]);
    let big = dir.join("big.rs");
    write(&big, 5.2);
    assert!(open(&mut app, ide, &big));
    assert!(largefile::is_large(&big));
    let e = app[ide].editor_of(&big).expect("a tab");
    assert_eq!(app[e].language(), CodeLanguage::None);
    assert!(!app[e].show_minimap());
    assert!(!app[e].show_folding());
    assert!(!app[e].word_wrap());
    // The status bar names the mode.
    let status = app[ide].status.unwrap();
    let i = app[ide]
        .status_item_index("largefile")
        .expect("status item");
    assert_eq!(app[status].panel_text(i), "Large file");
}

#[test]
fn a_small_file_is_unchanged() {
    let dir = temp("small");
    let (mut app, ide) = new_ide(&dir, &[]);
    let small = dir.join("small.rs");
    write(&small, 0.1);
    assert!(open(&mut app, ide, &small));
    assert!(!largefile::is_large(&small));
    let e = app[ide].editor_of(&small).unwrap();
    assert_eq!(app[e].language(), CodeLanguage::Rust);
    let status = app[ide].status.unwrap();
    let i = app[ide].status_item_index("largefile").unwrap();
    assert_eq!(app[status].panel_text(i), "");
}

#[test]
fn the_command_turns_the_features_back_on() {
    let dir = temp("enable");
    let (mut app, ide) = new_ide(&dir, &[("largefile.threshold_mb", "1")]);
    let big = dir.join("big.rs");
    write(&big, 1.3);
    assert!(open(&mut app, ide, &big));
    assert!(largefile::is_large(&big));
    run(&mut app, ide, largefile::ENABLE);
    assert!(!largefile::is_large(&big));
    let e = app[ide].editor_of(&big).unwrap();
    assert_eq!(app[e].language(), CodeLanguage::Rust);
    assert!(app[e].show_minimap());
    let status = app[ide].status.unwrap();
    let i = app[ide].status_item_index("largefile").unwrap();
    assert_eq!(app[status].panel_text(i), "");
}

#[test]
fn past_the_ceiling_nothing_opens_and_the_mode_off_restores_normal_opening() {
    let dir = temp("ceiling");
    let (mut app, ide) = new_ide(
        &dir,
        &[
            ("largefile.threshold_mb", "1"),
            ("largefile.ceiling_mb", "1"),
        ],
    );
    let f = dir.join("huge.rs");
    write(&f, 1.5);
    assert!(!open(&mut app, ide, &f));
    assert!(app[ide].editor_of(&f).is_none());
    assert!(!largefile::is_large(&f));
    assert!(
        app[ide]
            .notifications
            .iter()
            .any(|n| n.text.contains("too large for an editor tab"))
    );
    // Mode off, ceiling back up: a normal tab with highlighting.
    let dir2 = temp("off");
    let (mut app, ide) = new_ide(
        &dir2,
        &[
            ("largefile.enabled", "false"),
            ("largefile.threshold_mb", "1"),
        ],
    );
    let g = dir2.join("plain.rs");
    write(&g, 1.3);
    assert!(open(&mut app, ide, &g));
    assert!(!largefile::is_large(&g));
    let e = app[ide].editor_of(&g).unwrap();
    assert_eq!(app[e].language(), CodeLanguage::Rust);
}
