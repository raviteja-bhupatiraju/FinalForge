//! # Lesson 01: Hello, world: printing, comments and Cargo
//!
//! Welcome to the Rust Tour. Each lesson is one small Rust program in
//! `lessons/`. You read it top to bottom, run it, read its output, and then
//! solve the exercises at the bottom. By lesson 30 you will have seen most of
//! the language that a working Rust programmer uses every day.
//!
//! ## How to use the tour in Final Forge
//!
//! * **Help > Language Tours > Open a Language Tour...** (also on the Start
//!   page and in File > New Items, Samples page) copies the tour into a folder
//!   of your choice (by default `Documents\Final Forge\Tutorials\Rust`) and
//!   opens this lesson. The copy is yours: edit anything, break anything.
//! * **F9** runs the lesson whose file is active in the editor. For this file
//!   that is `cargo run --bin lesson01_hello`. Output appears in the Output
//!   pane.
//! * **Ctrl+Alt+PgDn / Ctrl+Alt+PgUp** go to the next / previous lesson.
//!   **Shift+Ctrl+Alt+L** shows the lesson list, with a mark on the lessons you
//!   have finished.
//! * **Ctrl+Alt+K** (Help > Language Tours > Check Lesson) runs the active
//!   lesson's tests *including its exercises*
//!   (`cargo test --bin lesson01_hello -- --include-ignored`). When every
//!   test passes and nothing is ignored, the lesson is marked done.
//! * The **Test Explorer** runs every test of the whole tour.
//!
//! ## How to use it from the command line
//!
//! Open a terminal in the tour folder (the one with `Cargo.toml`) and type:
//!
//! ```text
//! cargo run --bin lesson01_hello                       # run a lesson
//! cargo test --bin lesson01_hello                      # its example tests
//! cargo test --bin lesson01_hello -- --include-ignored # plus its exercises
//! cargo test                                           # every test of the tour
//! ```
//!
//! ## The exercise convention
//!
//! Near the end of each lesson there is a `mod exercises` with 2-4 functions.
//! Each has a `TODO` comment that says exactly what to write, a hint, and a
//! stub body `todo!("...")`. `todo!()` is a macro that compiles anywhere (its
//! type fits whatever the function returns) and panics when it runs. Nothing
//! in `main` calls the exercises, so every lesson runs cleanly before you
//! touch it.
//!
//! The tests for the exercises carry an attribute
//! `#[ignore = "exercise: ..."]`, so a plain `cargo test` skips them and the
//! project stays green. Check Lesson (Ctrl+Alt+K) runs them anyway. Replace
//! the `todo!()` with real code until they pass. The other tests of a lesson,
//! the *example tests*, check the lesson's own examples and always run.
//!
//! ## Cargo in two minutes
//!
//! Cargo is Rust's build tool and package manager; every Rust project is a
//! *package* described by `Cargo.toml`. This package (`rust-tour`) contains:
//!
//! * a **library crate** in `src/lib.rs` (named `rust_tour`, with a dash
//!   turned into an underscore), used by some lessons;
//! * one **binary crate** per file in `lessons/` (declared as a `[[bin]]` in
//!   `Cargo.toml`); each has its own `main`.
//!
//! The commands you will use most: `cargo build` (compile), `cargo run`
//! (compile and run), `cargo test` (compile in test mode and run the tests),
//! `cargo check` (type-check only, fastest), `cargo fmt` (format the code)
//! and `cargo clippy` (extra lints). Build output goes to `target/`. A debug
//! build is the default; `--release` turns on optimizations.
//!
//! ## Comments
//!
//! This file shows the three kinds of comment Rust has:
//!
//! * `// line comments` (and rarely `/* block comments */`) for readers of
//!   the code;
//! * `/// doc comments`, which document the item that follows them;
//! * `//! inner doc comments`, which document the enclosing item: here, at the
//!   top of the file, the whole crate. `cargo doc` turns both kinds of doc
//!   comment into HTML documentation.

// == Printing ==
//
// `println!` is a *macro*, not a function: the `!` says so. Macros run at
// compile time and can do things functions cannot, such as take a variable
// number of arguments and check the format string against them. A typo like
// `println!("{}")` with no argument is a compile error, not a crash.
//
// The family:
//   println!  prints to standard output and adds a newline
//   print!    prints to standard output, no newline
//   eprintln! prints to standard error (useful for diagnostics)
//   format!   builds a `String` instead of printing
//
// `{}` is replaced by the next argument, formatted with its `Display` trait
// (the human-friendly form). `{:?}` uses `Debug` (the programmer form).
// Lesson 09 covers the whole formatting syntax.

/// Builds a greeting. Returning a `String` (instead of printing directly)
/// makes the function easy to test, a habit worth keeping.
fn greeting(name: &str) -> String {
    format!("Hello, {name}!")
}

/// Shows the printing macros.
fn printing() {
    println!("== Printing ==");
    println!("Hello, world!");
    print!("print! does not end the line, ");
    println!("so this continues it.");

    let language = "Rust";
    let year = 2015;
    // Positional `{}` placeholders take the arguments in order...
    println!("{} 1.0 was released in {}.", language, year);
    // ...and a variable name inside the braces is captured directly.
    println!("{language} 1.0 was released in {year}.");
    println!("{}", greeting("tour"));

    // Debug output shows strings with quotes and escapes.
    println!("Display: {}  Debug: {:?}", "tab\there", "tab\there");

    // Braces are escaped by doubling them.
    println!("Literal braces: {{ and }}");

    // eprintln! writes to stderr. In Final Forge both streams show up in the
    // Output pane; in a terminal you can redirect them separately.
    eprintln!("(this line went to standard error)");
}

/// Counts from `1` to `n` and returns the numbers joined by spaces.
/// This is the first `for` loop of the tour; lesson 05 explains loops.
fn count_to(n: u32) -> String {
    let mut out = String::new();
    for i in 1..=n {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&i.to_string());
    }
    out
}

/// Prints some facts about the program itself, from macros Cargo and the
/// compiler fill in at build time.
fn about_this_program() {
    println!("== About this program ==");
    // `env!` reads an environment variable *at compile time*. Cargo sets
    // several for every build.
    println!("package: {}", env!("CARGO_PKG_NAME"));
    println!("version: {}", env!("CARGO_PKG_VERSION"));
    // `file!` and `line!` give the source location, handy in log messages.
    println!("this line is {}:{}", file!(), line!());
    println!("counting: {}", count_to(5));
}

fn main() {
    printing();
    about_this_program();
    println!("== Done ==");
    println!("Next: press Ctrl+Alt+K to check the exercise below.");
}

// == Exercises ==
//
// The exercises live in their own module so that the compiler does not warn
// about them: they are only used by the tests, and their stub bodies ignore
// their parameters. The `allow` attribute below silences those two warnings
// for this module only.
#[allow(dead_code, unused_variables)]
mod exercises {
    /// TODO: return the text `"<name> is learning Rust"`, for example
    /// `learning("Ada")` returns `"Ada is learning Rust"`.
    ///
    /// Hint: `format!` works exactly like `println!` but returns the String.
    pub fn learning(name: &str) -> String {
        todo!("build the sentence with format!")
    }
}

// == Tests ==
//
// `#[cfg(test)]` means "compile this module only when testing", so the tests
// cost nothing in the normal program. Each `#[test]` function is one test;
// `assert_eq!(left, right)` fails the test (with both values printed) when
// they differ.
#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn greeting_uses_the_name() {
        assert_eq!(greeting("tour"), "Hello, tour!");
    }

    #[test]
    fn count_to_joins_numbers() {
        assert_eq!(count_to(3), "1 2 3");
        assert_eq!(count_to(1), "1");
        assert_eq!(count_to(0), "");
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_learning() {
        assert_eq!(learning("Ada"), "Ada is learning Rust");
        assert_eq!(learning("you"), "you is learning Rust");
    }
}
