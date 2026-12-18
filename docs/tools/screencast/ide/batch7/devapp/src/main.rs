//! A small program that runs inside the dev container.

fn main() {
    let os = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = os
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .unwrap_or("unknown")
        .trim_matches('"');
    println!("Running in a container based on {name}");
}
