// Lesson 29: Cargo: features, profiles, workspaces; editions and Rust 2024
//
// Cargo is Rust's build tool AND package manager.  One file, Cargo.toml,
// describes the package; Cargo fetches dependencies, compiles, tests,
// documents and publishes.  Open this tour's Cargo.toml next to this lesson.
//
// The everyday commands:
//   cargo new app / cargo new --lib mylib    create a project
//   cargo build [--release]                  compile (target/debug or target/release)
//   cargo run --bin NAME [-- args]           build and run a binary
//   cargo check                              type-check only: much faster than build
//   cargo test / cargo bench                 run tests / benchmarks
//   cargo doc --open                         build the HTML docs (rustdoc)
//   cargo add NAME / cargo remove NAME       edit [dependencies]
//   cargo update                             refresh Cargo.lock within the allowed versions
//   cargo clippy                             the linter: hundreds of extra warnings
//   cargo fmt                                format all code (rustfmt)
//   cargo tree                               show the dependency graph
//
// ---------------------------------------------------------------------------
// Dependencies and Cargo.lock
// ---------------------------------------------------------------------------
// The tour has no dependencies, but a typical [dependencies] section reads:
//
//     [dependencies]
//     serde = { version = "1.0", features = ["derive"] }   # from crates.io
//     rand = "0.9"                  # "0.9" means >=0.9.0, <0.10.0 (caret rule)
//     mylib = { path = "../mylib" } # a local crate
//     tool = { git = "https://example.com/tool.git", tag = "v2" }
//
//     [dev-dependencies]            # only for tests, examples and benchmarks
//     proptest = "1"
//
//     [build-dependencies]          # only for build.rs
//     cc = "1"
//
// Version requirements follow SemVer: "1.2.3" really means "^1.2.3", any
// version >=1.2.3 and <2.0.0, because a 1.x release must not break 1.2
// users.  For 0.x versions the minor number is the breaking one ("0.9" allows
// 0.9.*, not 0.10).
//
// Cargo.lock records the EXACT versions chosen, so every build uses the same
// code.  Commit it for applications; for libraries it is optional (since
// 2023 Cargo recommends committing it too).  `cargo update` refreshes it.
//
// ---------------------------------------------------------------------------
// Features: optional parts of a crate
// ---------------------------------------------------------------------------
// The tour's Cargo.toml declares:
//
//     [features]
//     default = []          # features turned on unless --no-default-features
//     shout = []            # a feature that enables nothing else
//
// Features usually turn on optional dependencies (`json = ["dep:serde_json"]`)
// or optional code.  In code, test them with `#[cfg(feature = "shout")]`
// (the item exists only when the feature is on) or with the `cfg!` macro
// (an ordinary bool, both branches must compile).  Try both:
//     cargo run --bin lesson29_cargo_editions
//     cargo run --bin lesson29_cargo_editions --features shout
// Features are ADDITIVE: enabling one must never break code, because Cargo
// unifies the features that all dependents request for a crate.

#[cfg(feature = "shout")]
fn greeting() -> String {
    "HELLO FROM THE SHOUT FEATURE!".to_string()
}

#[cfg(not(feature = "shout"))]
fn greeting() -> String {
    "hello (build with --features shout to change me)".to_string()
}

fn feature_report() -> String {
    // cfg! evaluates to true/false at compile time; the code stays an
    // ordinary `if`, so both branches are type-checked.
    if cfg!(feature = "shout") { "shout: on".into() } else { "shout: off".into() }
}

// ---------------------------------------------------------------------------
// Profiles: dev and release
// ---------------------------------------------------------------------------
// `cargo build` uses the `dev` profile (fast compile, debug info, overflow
// checks, debug_assert! on); `cargo build --release` uses `release` (slow
// compile, optimized, often 10-100x faster programs).  Tune them in
// Cargo.toml:
//
//     [profile.dev]
//     opt-level = 1        # 0..=3, "s"/"z" for size; 1 speeds up debug runs
//
//     [profile.release]
//     lto = true           # link-time optimization across crates
//     codegen-units = 1    # better optimization, slower build
//     panic = "abort"      # smaller binary, no unwinding
//     strip = true         # remove symbols
//     debug = 1            # keep line tables for profiling
//
// In code, `cfg!(debug_assertions)` tells which kind of build you are in.

fn profile_report() -> &'static str {
    if cfg!(debug_assertions) { "debug build (dev profile)" } else { "release build" }
}

// ---------------------------------------------------------------------------
// Platform-specific code: cfg(target_os) and friends
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
fn path_separator() -> char {
    '\\'
}

#[cfg(not(target_os = "windows"))]
fn path_separator() -> char {
    '/'
}

// Other useful conditions: target_family = "unix", target_arch = "x86_64",
// target_pointer_width = "64", test, any(...), all(...), not(...).

// ---------------------------------------------------------------------------
// Workspaces
// ---------------------------------------------------------------------------
// A workspace is several packages built together, sharing one Cargo.lock
// and one target/ folder.  The root Cargo.toml lists the members:
//
//     [workspace]
//     members = ["app", "core", "cli"]
//     resolver = "3"                       # the default for edition 2024
//
//     [workspace.package]                  # shared metadata
//     edition = "2024"
//     version = "0.4.0"
//
//     [workspace.dependencies]             # versions decided in one place
//     serde = "1.0"
//
// and each member's Cargo.toml inherits:
//
//     [package]
//     name = "app"
//     edition.workspace = true
//     version.workspace = true
//     [dependencies]
//     core = { path = "../core" }
//     serde.workspace = true
//
// `cargo build` at the root builds everything; `-p app` picks one member.
// The tour's own Cargo.toml has an empty [workspace] table: it makes the
// tour a workspace of its own, so a parent folder's workspace does not
// claim it wherever you copy it.

// ---------------------------------------------------------------------------
// Build scripts
// ---------------------------------------------------------------------------
// A file named `build.rs` at the package root is compiled and run BEFORE the
// package itself.  It can generate code, compile C sources (with the `cc`
// crate), or tell Cargo how to link, by printing instructions:
//
//     // build.rs
//     fn main() {
//         println!("cargo::rerun-if-changed=src/schema.txt");
//         println!("cargo::rustc-env=BUILD_STAMP=2026-10-22");
//         println!("cargo::rustc-link-lib=sqlite3");
//     }
//
// The package can then read `env!("BUILD_STAMP")`.  Cargo itself sets many
// variables for every crate, available at compile time:

fn package_info() -> String {
    format!("{} v{}: {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"), env!("CARGO_PKG_DESCRIPTION"))
}

// ---------------------------------------------------------------------------
// Tools: clippy, rustfmt, rustdoc
// ---------------------------------------------------------------------------
// * `cargo clippy` suggests idioms and catches bugs: try it on your own code.
//   Silence a lint locally with #[allow(clippy::too_many_arguments)].
// * `cargo fmt` applies the standard style; configure in rustfmt.toml.
// * `cargo doc --open` renders `///` comments to HTML; doc tests (lesson 28)
//   keep the examples correct.

// ---------------------------------------------------------------------------
// Editions, and what Rust 2024 changed
// ---------------------------------------------------------------------------
// An EDITION is a set of opt-in language changes that may break old code:
// 2015, 2018, 2021, 2024.  Each crate picks its edition in Cargo.toml
// (`edition = "2024"`), crates of different editions link together freely,
// and `cargo fix --edition` migrates code automatically.  Editions never
// split the ecosystem: the compiler supports all of them forever.
//
// Rust 2024 (stable since Rust 1.85, February 2025) brought:

fn edition_2024() -> Vec<String> {
    let mut out = Vec::new();

    // 1. let chains: `if let` combined with `&&` and other `let`s.
    let config: Option<&str> = Some("port=8080");
    if let Some(text) = config
        && let Some((key, value)) = text.split_once('=')
        && let Ok(port) = value.parse::<u16>()
    {
        out.push(format!("let chains: {key} -> {port}"));
    }

    // 2. RPIT capture rules: `-> impl Trait` captures all in-scope
    //    lifetimes; opt out with `+ use<..>` (lesson 22 has the details).
    //    In 2021 this signature needed `+ '_` to compile:
    fn chars_of(s: &str) -> impl Iterator<Item = char> {
        s.chars()
    }
    out.push(format!("impl Trait captures: {} chars", chars_of("2024").count()));

    // 3. `extern` blocks must be `unsafe extern`, and items in them can be
    //    marked `safe` (lesson 27).
    // 4. `no_mangle`, `export_name`, `link_section` are unsafe attributes:
    //    `#[unsafe(no_mangle)]` (lesson 27).
    // 5. References to `static mut` are denied; use `&raw const` (lesson 27).
    // 6. Unsafe operations inside an `unsafe fn` need an `unsafe {}` block.
    // 7. `std::env::set_var` and `remove_var` are now unsafe functions: other
    //    threads may be reading the environment at the same time (`main`
    //    below calls it while the program is still single-threaded).

    // 8. `gen` is a reserved keyword (for future generator blocks); old code
    //    using it as a name writes the raw identifier r#gen.
    let r#gen = 3;
    out.push(format!("raw identifier r#gen = {}", r#gen));

    // 9. Tail-expression temporaries are dropped BEFORE the block's locals.
    //    This used to be an error ("`cell` does not live long enough"),
    //    because the temporary `Ref` from borrow() outlived `cell`:
    fn len_of_cell() -> usize {
        let cell = std::cell::RefCell::new(vec![1, 2, 3]);
        cell.borrow().len()
    }
    out.push(format!("tail-expression temporaries: len {}", len_of_cell()));
    //    (Similarly, `if let` temporaries now drop before the `else` block.)

    // 10. Box<[T]> implements IntoIterator by VALUE: `into_iter` yields T,
    //     not &T as it did through auto-referencing in older editions.
    let boxed: Box<[String]> = vec!["owned".to_string(), "values".to_string()].into_boxed_slice();
    let moved: Vec<String> = boxed.into_iter().collect();
    out.push(format!("Box<[T]>::into_iter yields T: {moved:?}"));

    // 11. Never type fallback: an expression of type `!` (like panic!() or
    //     return) whose type is otherwise unconstrained now falls back to `!`
    //     itself instead of `()`.  It affects rare generic code, e.g.
    //     `f()?` where f is generic over its return type.
    // 12. `Future` and `IntoFuture` are in the prelude: no import needed.
    fn ready_answer() -> impl Future<Output = u8> {
        std::future::ready(42)
    }
    let _future_without_import = ready_answer();
    out.push("Future is in the prelude: no `use std::future::Future`".into());

    // 13. Also: Cargo's resolver "3" respects `rust-version` when choosing
    //     dependency versions; rustfmt has a "style edition"; the `expr`
    //     macro fragment now also matches `const { }` blocks and `_`.
    out
}

fn main() {
    println!("== Features ==");
    println!("{}", greeting());
    println!("{}", feature_report());

    println!("\n== Profiles ==");
    println!("this is a {}", profile_report());

    println!("\n== Platform ==");
    println!("path separator: {:?} (std::env::consts::OS = {:?})", path_separator(), std::env::consts::OS);
    println!("target_pointer_width 64: {}", cfg!(target_pointer_width = "64"));

    println!("\n== Package information from Cargo ==");
    println!("{}", package_info());

    println!("\n== Rust 2024 ==");
    for line in edition_2024() {
        println!("  {line}");
    }
    // SAFETY: this program has started no other threads, so nobody can read
    // the environment while we change it.
    unsafe { std::env::set_var("RUST_TOUR_DEMO", "2024") };
    println!("  set_var is unsafe in 2024: RUST_TOUR_DEMO={}", std::env::var("RUST_TOUR_DEMO").unwrap_or_default());
}

// ---------------------------------------------------------------------------
// Exercises
// ---------------------------------------------------------------------------
mod exercises {
    #![allow(dead_code, unused_variables)]

    // TODO 1: parse one line of a [dependencies] section in its short form:
    // `name = "version"` -> Some(("name", "version")).  Allow spaces around
    // '='.  Return None for anything else (missing quotes, empty name).
    // parse_dependency(r#"rand = "0.9""#) == Some(("rand", "0.9")).
    // Hint: split_once('='), trim, strip_prefix('"') and strip_suffix('"').
    // Bonus: write it with a let chain.
    pub fn parse_dependency(line: &str) -> Option<(&str, &str)> {
        todo!("split at = and strip the quotes")
    }

    // TODO 2: Cargo's caret rule.  Does version `ver` satisfy requirement
    // `req` (both "major.minor.patch")?  `ver` must be >= `req`, and:
    //   * if req's major > 0: same major           (1.2.3 accepts 1.9.0, not 2.0.0)
    //   * if major == 0 and minor > 0: same minor  (0.9.1 accepts 0.9.5, not 0.10.0)
    //   * if 0.0.x: exactly the same version
    // Assume well-formed input.
    // Hint: parse each into a (u64, u64, u64) tuple; tuples compare
    // lexicographically, so `v >= r` works directly.
    pub fn caret_matches(req: &str, ver: &str) -> bool {
        todo!("parse both versions and apply the caret rule")
    }

    // TODO 3: return "windows", "linux", "macos" or "other" for the platform
    // this code is compiled for, using cfg!(target_os = "...").
    // Hint: an if / else if chain of cfg! checks.
    pub fn platform() -> &'static str {
        todo!("check cfg!(target_os = ...)")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn feature_functions_agree() {
        // Whichever way the crate was built, the two views must agree.
        let on = cfg!(feature = "shout");
        assert_eq!(feature_report() == "shout: on", on);
        assert_eq!(greeting().contains("SHOUT"), on);
    }

    #[test]
    fn profile_and_platform() {
        assert_eq!(profile_report() == "debug build (dev profile)", cfg!(debug_assertions));
        assert!(path_separator() == '/' || path_separator() == '\\');
        assert!(package_info().starts_with("rust-tour v"));
    }

    #[test]
    fn edition_2024_examples_run() {
        let lines = edition_2024();
        assert_eq!(lines[0], "let chains: port -> 8080");
        assert!(lines.iter().any(|l| l.contains("[\"owned\", \"values\"]")));
        assert!(lines.iter().any(|l| l.ends_with("len 3")));
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_parse_dependency() {
        assert_eq!(parse_dependency(r#"rand = "0.9""#), Some(("rand", "0.9")));
        assert_eq!(parse_dependency(r#"serde="1.0.200""#), Some(("serde", "1.0.200")));
        assert_eq!(parse_dependency("rand = 0.9"), None);
        assert_eq!(parse_dependency(r#" = "1""#), None);
        assert_eq!(parse_dependency("[dependencies]"), None);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_caret_matches() {
        assert!(caret_matches("1.2.3", "1.2.3"));
        assert!(caret_matches("1.2.3", "1.9.0"));
        assert!(!caret_matches("1.2.3", "2.0.0"));
        assert!(!caret_matches("1.2.3", "1.2.2"));
        assert!(caret_matches("0.9.1", "0.9.5"));
        assert!(!caret_matches("0.9.1", "0.10.0"));
        assert!(caret_matches("0.0.4", "0.0.4"));
        assert!(!caret_matches("0.0.4", "0.0.5"));
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_platform() {
        let p = platform();
        match std::env::consts::OS {
            "windows" | "linux" | "macos" => assert_eq!(p, std::env::consts::OS),
            _ => assert_eq!(p, "other"),
        }
    }
}
