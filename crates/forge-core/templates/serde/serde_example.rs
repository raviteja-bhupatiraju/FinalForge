//! Converts a project file between TOML and JSON:
//! `cargo run --example convert -- project.toml` (or a .json file).

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).unwrap_or_else(|| "project.toml".into());
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    if path.ends_with(".json") {
        print!("{}", $ID::to_toml(&$ID::from_json(&text)?)?);
    } else {
        println!("{}", $ID::to_json(&$ID::from_toml(&text)?)?);
    }
    Ok(())
}
