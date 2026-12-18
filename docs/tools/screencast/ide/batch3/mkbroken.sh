#!/bin/bash
# The ledger crate plus two modules with deliberate problems: checks.rs (name and type errors, an unused variable) and borrow.rs (E0502, E0382).
set -e
"$(dirname "$0")/mkledger.sh"
cd /tmp/Projects/ledger
case "${1:-both}" in checks) mods="mod checks;";; borrow) mods="mod borrow;";; *) mods="mod borrow;\nmod checks;";; esac
sed -i "s/^mod report;\$/$mods\nmod report;/" src/main.rs
cat > src/checks.rs <<'T'
pub fn total(items: &[f64]) -> f64 {
    let unused = 3;
    let mut sum = 0.0;
    for item in items {
        sum += item;
    }
    sum + missing
}

pub fn label(n: u32) -> String {
    n
}

pub fn half(x: f64) -> f64 {
    let y = x / 2.0;
    y + undefined_name
}

pub fn flag() -> bool {
    1
}

pub fn describe(result: Result<u32, String>) -> u32 {
    match result {
        Ok(n) => n,
    }
}

pub fn count() -> usize {
    "three"
}

pub fn describe_more(result: Result<u32, String>) -> u32 {
    match result {
        Ok(n) => n + 1,
    }
}
T
cat > src/borrow.rs <<'T'
pub fn first_then_push() {
    let mut names = vec![String::from("Ana"), String::from("Ben")];
    let first = &names[0];
    names.push(String::from("Cy"));
    println!("{first}");
}

pub fn use_after_move() {
    let note = String::from("paid");
    let kept = note;
    println!("{note} {kept}");
}
T
case "${1:-both}" in
  checks) mv src/borrow.rs "/tmp/Projects/borrow.rs.unused.$$" ;;
  borrow) mv src/checks.rs "/tmp/Projects/checks.rs.unused.$$" ;;
esac
