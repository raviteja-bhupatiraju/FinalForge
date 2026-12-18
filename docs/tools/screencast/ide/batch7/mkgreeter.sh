#!/bin/bash
# The project that lives on the remote machine: /tmp/ffremote/greeter.  Rebuilt from scratch (the old folder is moved aside).
set -e
D=/tmp/ffremote/greeter
[ -e $D ] && mv $D /tmp/ffremote/old-greeter-$(date +%s)
mkdir -p $D/src
cat > $D/Cargo.toml <<EOS
[package]
name = "greeter"
version = "0.1.0"
edition = "2021"

[dependencies]
EOS
cat > $D/src/main.rs <<'EOS'
//! A small program for trying remote development.

fn greeting(name: &str) -> String {
    format!("Hello, {name}, from the remote machine.")
}

fn main() {
    let here = std::env::current_dir().unwrap_or_default();
    println!("{}", greeting("Final Forge"));
    println!("Running in {}", here.display());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greets_by_name() {
        assert_eq!(greeting("Ada"), "Hello, Ada, from the remote machine.");
    }
}
EOS
