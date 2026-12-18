//! Runs the program as a user would, in a folder of its own.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_$NAME")).args(args).current_dir(dir).output().unwrap()
}

fn stdout(dir: &Path, args: &[&str]) -> String {
    let out = run(dir, args);
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("$ID-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn add_finish_and_list() {
    let dir = scratch("list");
    stdout(&dir, &["add", "buy", "milk"]);
    stdout(&dir, &["add", "write", "tests"]);
    assert_eq!(stdout(&dir, &["done", "1"]), "Done: buy milk\n");
    let list = stdout(&dir, &["list"]);
    assert!(list.contains("write tests") && !list.contains("buy milk"), "{list}");
    assert!(stdout(&dir, &["list", "--all"]).contains("[x] buy milk"));
    assert!(stdout(&dir, &["clean"]).contains("Removed 1"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_choose_the_file() {
    let dir = scratch("settings");
    std::fs::write(dir.join("$NAME.toml"), "file = \"other.toml\"\n").unwrap();
    stdout(&dir, &["add", "x"]);
    assert!(dir.join("other.toml").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_task_is_an_error() {
    let dir = scratch("missing");
    let out = run(&dir, &["done", "7"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("no task 7"));
    let _ = std::fs::remove_dir_all(&dir);
}
