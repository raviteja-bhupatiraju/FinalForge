//! Writes include/rustkit.h from src/lib.rs with cbindgen at every build:
//! the C interface's declarations come from the code, so they cannot
//! disagree with it.  Nim and Zig read the header (Zig translates it; the
//! Nim binding, ../nim-app/src/rustkit.nim, follows it by hand).

fn main() {
    println!("cargo::rerun-if-changed=src/lib.rs");
    println!("cargo::rerun-if-changed=cbindgen.toml");
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let config =
        cbindgen::Config::from_file(format!("{dir}/cbindgen.toml")).expect("cbindgen.toml");
    match cbindgen::generate_with_config(&dir, config) {
        Ok(bindings) => {
            bindings.write_to_file(format!("{dir}/include/rustkit.h"));
        }
        // A syntax error is reported by rustc, better than by cbindgen.
        Err(e) => println!("cargo::warning=cbindgen: {e}"),
    }
}
