//! Compiles the parser and its external scanner.

fn main() {
    let src = std::path::Path::new("src");
    let mut c = cc::Build::new();
    c.include(src)
        .flag_if_supported("-Wno-unused-parameter")
        .flag_if_supported("-Wno-unused-but-set-variable")
        .flag_if_supported("-Wno-trigraphs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        c.flag("-utf-8");
    }
    // The parser is mostly tables: optimizing it buys nothing and takes long.
    c.opt_level(0).debug(false);
    c.file(src.join("parser.c")).file(src.join("scanner.c"));
    c.compile("tree-sitter-nim");
    println!("cargo:rerun-if-changed=src/parser.c");
    println!("cargo:rerun-if-changed=src/scanner.c");
}
