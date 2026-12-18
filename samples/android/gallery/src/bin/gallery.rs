// The gallery in a window on the desktop: `cargo run --bin gallery`.
// `--shots DIR` writes a PNG of every page, portrait and landscape, and exits.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .position(|a| a == "--shots")
        .and_then(|i| args.get(i + 1))
    {
        Some(dir) => gallery::shots(dir),
        None => gallery::desktop_main(),
    }
}
