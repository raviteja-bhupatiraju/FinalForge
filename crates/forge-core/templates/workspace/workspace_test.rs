//! The program's tests: they run it.

use std::process::Command;

#[test]
fn prints_the_summary() {
    let out = Command::new(env!("CARGO_BIN_EXE_$NAME")).args(["2", "4", "6"]).output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success());
    assert!(text.contains("count   3") && text.contains("median  4.000"), "{text}");
}

#[test]
fn refuses_what_is_not_a_number() {
    let out = Command::new(env!("CARGO_BIN_EXE_$NAME")).args(["2", "four"]).output().unwrap();
    assert!(!out.status.success());
}
