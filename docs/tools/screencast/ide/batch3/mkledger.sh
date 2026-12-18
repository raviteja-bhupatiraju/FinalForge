#!/bin/bash
# A small, self-contained Rust crate for the code editor chapters: /tmp/Projects/ledger
set -e
P=/tmp/Projects/ledger
[ -e "$P" ] && mv "$P" "$P.old.$(date +%s%N)"
mkdir -p "$P/src"; cd "$P"
cat > Cargo.toml <<'T'
[package]
name = "ledger"
version = "0.1.0"
edition = "2021"
T
cat > src/main.rs <<'T'
mod account;
mod report;

use account::Account;

fn main() {
    let mut savings = Account::new("Savings");
    savings.deposit(120.0);
    savings.deposit(35.5);
    println!("{}", report::summary(&savings));
}
T
cat > src/account.rs <<'T'
/// A bank account with a running balance.
pub struct Account {
    pub name: String,
    balance: f64,
    history: Vec<f64>,
}

impl Account {
    pub fn new(name: &str) -> Self {
        Account { name: name.to_string(), balance: 0.0, history: Vec::new() }
    }

    pub fn deposit(&mut self, amount: f64) {
        self.balance += amount;
        self.history.push(amount);
    }

    pub fn withdraw(&mut self, amount: f64) -> Result<(), String> {
        if amount > self.balance {
            return Err(format!("not enough money in {}", self.name));
        }
        self.balance -= amount;
        self.history.push(-amount);
        Ok(())
    }

    pub fn balance(&self) -> f64 {
        self.balance
    }

    pub fn history(&self) -> &[f64] {
        &self.history
    }
}
T
cat > src/report.rs <<'T'
use crate::account::Account;

/// Anything that can describe itself in one line.
pub trait Describe {
    fn describe(&self) -> String;
}

impl Describe for Account {
    fn describe(&self) -> String {
        summary(self)
    }
}

/// One line that describes an account.
pub fn summary(account: &Account) -> String {
    let count = account.history().len();
    format!("{}: {:.2} after {} entries", account.name, account.balance(), count)
}

/// The first amount of a list, or zero.
pub fn first(list: &[f64]) -> f64 {
    match list.first() {
        Some(x) => *x,
        None => 0.0,
    }
}
T
mkdir -p "$P/.forge/snippets"
cat > "$P/.forge/snippets/rust.json" <<'T'
{
  "Test function": {
    "prefix": "tfn",
    "body": ["#[test]", "fn ${1:name}() {", "    $0", "}"],
    "description": "A #[test] function"
  }
}
T
