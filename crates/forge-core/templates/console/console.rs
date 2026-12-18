//! $NAME: a command-line program.

use anyhow::Result;
use clap::Parser;

/// Greets someone (the --help text comes from these comments).
#[derive(Parser, Debug)]
#[command(version, about)]
struct Args {
    /// Who to greet.
    #[arg(default_value = "World")]
    name: String,
    /// How many times.
    #[arg(short, long, default_value_t = 1)]
    times: u32,
}

fn main() -> Result<()> {
    let args = Args::parse();
    for _ in 0..args.times {
        println!("Hello, {}!", args.name);
    }
    Ok(())
}
