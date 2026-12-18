//! Go to Related Test or Source (`features/gototest.rs`): by naming convention, per language, and
//! through the command on a real project.

use std::path::{Path, PathBuf};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::ide::features::ExtCommand;
use final_forge::designer::ide::features::gototest::{self, Target, find_related};
use final_forge::designer::ide::{Ide, IdeCommand};

fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ff_gototest_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn touch(root: &Path, rel: &str, text: &str) -> PathBuf {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, text).unwrap();
    p
}

fn files(t: &[Target]) -> Vec<PathBuf> {
    t.iter()
        .filter_map(|t| match t {
            Target::File(p) => Some(p.clone()),
            _ => None,
        })
        .collect()
}

const INLINE: &str = "pub fn parse(x: &str) -> u32 {\n    1\n}\n\npub fn other() {}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn test_other() {}\n\n    #[test]\n    fn parse_reads_numbers() {\n        assert_eq!(parse(\"1\"), 1);\n    }\n}\n";

#[test]
fn rust_inline_tests_jump_both_ways() {
    let dir = temp("inline");
    let f = touch(&dir, "src/lib.rs", INLINE);
    // Caret in `parse` (line 1): the test named after it.
    let t = find_related(&f, INLINE, 1, &dir);
    assert_eq!(t[0], Target::Line(f.clone(), 14));
    // In `other` (line 4): test_other.
    assert_eq!(
        find_related(&f, INLINE, 4, &dir)[0],
        Target::Line(f.clone(), 11)
    );
    // From inside parse_reads_numbers (line 15): back to `parse`.
    assert_eq!(
        find_related(&f, INLINE, 15, &dir)[0],
        Target::Line(f.clone(), 0)
    );
}

#[test]
fn rust_integration_tests_and_the_reverse() {
    let dir = temp("rs");
    let src = touch(&dir, "src/parser.rs", "pub fn a() {}\n");
    let t1 = touch(&dir, "tests/parser.rs", "");
    let t2 = touch(&dir, "src/parser_tests.rs", "");
    touch(&dir, "target/debug/parser.rs", "");
    touch(&dir, "src/other.rs", "");
    let found = files(&find_related(&src, "pub fn a() {}\n", 0, &dir));
    assert_eq!(
        found,
        [t1.clone(), t2.clone()]
            .iter()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
    );
    assert_eq!(
        files(&find_related(&t1, "", 0, &dir)),
        std::slice::from_ref(&src)
    );
    assert_eq!(files(&find_related(&t2, "", 0, &dir)), [src]);
}

#[test]
fn other_languages_follow_their_conventions() {
    let dir = temp("langs");
    let go = touch(&dir, "pkg/foo.go", "");
    let go_t = touch(&dir, "pkg/foo_test.go", "");
    assert_eq!(
        files(&find_related(&go, "", 0, &dir)),
        std::slice::from_ref(&go_t)
    );
    assert_eq!(files(&find_related(&go_t, "", 0, &dir)), [go]);
    let py = touch(&dir, "app/models.py", "");
    let py_t = touch(&dir, "tests/test_models.py", "");
    assert_eq!(
        files(&find_related(&py, "", 0, &dir)),
        std::slice::from_ref(&py_t)
    );
    assert_eq!(files(&find_related(&py_t, "", 0, &dir)), [py]);
    let hs = touch(&dir, "src/Parser.hs", "");
    let hs_t = touch(&dir, "test/ParserSpec.hs", "");
    assert_eq!(
        files(&find_related(&hs, "", 0, &dir)),
        std::slice::from_ref(&hs_t)
    );
    assert_eq!(files(&find_related(&hs_t, "", 0, &dir)), [hs]);
    let ts = touch(&dir, "web/util.ts", "");
    let ts_t = touch(&dir, "web/util.spec.ts", "");
    assert_eq!(files(&find_related(&ts, "", 0, &dir)), [ts_t]);
    let ml = touch(&dir, "lib/sched.ml", "");
    let ml_t = touch(&dir, "test/test_sched.ml", "");
    assert_eq!(files(&find_related(&ml, "", 0, &dir)), [ml_t]);
    // No match, and a file of another language never matches.
    let lone = touch(&dir, "lone/zzz.go", "");
    touch(&dir, "lone/test_zzz.py", "");
    assert!(find_related(&lone, "", 0, &dir).is_empty());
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

fn run(app: &mut App, ide: Handle<Ide>) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(gototest::GO)))
    });
    app.pump(3);
}

#[test]
fn the_command_opens_the_single_match_and_reports_none_in_the_status_line() {
    let dir = temp("cmd");
    let go = touch(&dir, "pkg/foo.go", "package pkg\n");
    let go_t = touch(&dir, "pkg/foo_test.go", "package pkg\n");
    let lone = touch(&dir, "pkg/lonely.go", "package pkg\n");
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.open_file(app, &go, None);
    });
    app.pump(3);
    run(&mut app, ide);
    assert_eq!(app[ide].active_path(&app).as_deref(), Some(go_t.as_path()));
    run(&mut app, ide);
    assert_eq!(app[ide].active_path(&app).as_deref(), Some(go.as_path()));
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.open_file(app, &lone, None);
    });
    app.pump(3);
    run(&mut app, ide);
    assert_eq!(app[ide].active_path(&app).as_deref(), Some(lone.as_path()));
    assert!(app[ide].notifications.iter().any(|n| {
        n.text
            .starts_with("No related test or source found for lonely.go")
    }));
}

#[test]
fn the_command_jumps_inside_a_rust_file() {
    let dir = temp("cmdrs");
    let f = touch(&dir, "src/lib.rs", INLINE);
    let (mut app, ide) = ide();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.open_file(app, &f, Some(ccl::extra::codeedit::TextPos::new(1, 0)));
    });
    app.pump(3);
    run(&mut app, ide);
    let e = app[ide].active_editor(&app).unwrap();
    assert_eq!(app[e].caret().line, 14);
}
