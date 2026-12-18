// Lesson 26: Macros: macro_rules! and procedural macros
//
// Macros are code that writes code at compile time.  You have used them
// since lesson 1: `println!`, `vec!`, `format!`.  The `!` marks a macro call.
//
// Why have macros when there are functions and generics?  A macro can do
// things a function cannot:
//   * take a variable number of arguments (`println!("{} {}", a, b)`),
//   * accept syntax that is not an expression (`vec![0; 10]`, a type, a
//     whole struct definition),
//   * check things at compile time (`format!` verifies the placeholders),
//   * generate repetitive items (impls for 12 numeric types at once).
//
// Unlike C preprocessor macros, Rust macros are not text substitution.
// They operate on parsed TOKEN TREES, respect syntax (a macro expanding to
// `1 + 2` behaves like `(1 + 2)` when multiplied), and are HYGIENIC: a
// variable created inside a macro cannot accidentally capture or clash with
// one at the call site.
//
// Two kinds:
//   1. Declarative macros, `macro_rules!`: pattern -> template rules.
//      Written anywhere, like functions.  This lesson's main topic.
//   2. Procedural macros: Rust functions that receive a TokenStream and
//      return a new one, run by the compiler.  They must live in their own
//      crate (`proc-macro = true`).  `#[derive(Debug)]` is one.  See the end.
//
// Cost: macros are harder to read, write and debug than functions, and
// error messages point into expansions.  Prefer a function or a generic
// when one will do.

use std::collections::HashMap;

// ---------------------------------------------------------------------------
// macro_rules! basics
// ---------------------------------------------------------------------------

// Each rule is `(pattern) => { expansion };`.  Rules are tried top to
// bottom; the first match wins.  `$name:frag` captures a piece of syntax.
macro_rules! square {
    ($x:expr) => {
        $x * $x
    };
}

// Fragment specifiers (what a `$name:frag` can match):
//   expr     an expression            1 + 2, f(x), vec![1]
//   ident    an identifier            foo, my_var
//   ty       a type                   i32, Vec<String>
//   pat      a pattern                Some(x), 1..=5
//   stmt     a statement
//   block    a { block }
//   item     an item: fn, struct, impl...
//   path     a path                   std::mem::swap
//   tt       a single token tree (anything; the most flexible)
//   literal  a literal                42, "text"
//   lifetime 'a        vis  pub, pub(crate) or nothing        meta  attribute contents

// Multiple arms: like overloading, chosen by the shape of the input.
macro_rules! describe {
    () => {
        String::from("nothing")
    };
    ($n:literal) => {
        format!("the literal {}", $n)
    };
    ($name:ident = $value:expr) => {
        format!("{} is set to {}", stringify!($name), $value)
    };
}

// ---------------------------------------------------------------------------
// Repetitions
// ---------------------------------------------------------------------------

// `$( ... ),*` matches zero or more comma-separated repetitions; `+` means
// one or more; `?` zero or one.  In the expansion, `$( ... )*` repeats the
// template once per captured element.  `$(,)?` allows a trailing comma.
macro_rules! hashmap {
    ($($key:expr => $value:expr),* $(,)?) => {{
        let mut map = HashMap::new();
        $( map.insert($key, $value); )*
        map
    }};
}

// Generating items: a struct plus a method listing its field names.
macro_rules! record {
    ($name:ident { $($field:ident : $ty:ty),* $(,)? }) => {
        #[derive(Debug, Default)]
        struct $name {
            $($field: $ty),*
        }
        impl $name {
            fn field_names() -> Vec<&'static str> {
                vec![$(stringify!($field)),*]
            }
            fn describe(&self) -> String {
                let parts: Vec<String> =
                    vec![$(format!("{}={:?}", stringify!($field), self.$field)),*];
                parts.join(", ")
            }
        }
    };
}

record!(Point3 { x: f64, y: f64, z: f64 });

// Implementing a trait for many types in one go: the classic real-world use.
trait Zero {
    fn zero() -> Self;
}

macro_rules! impl_zero {
    ($($t:ty),+) => {
        $( impl Zero for $t { fn zero() -> Self { 0 as $t } } )+
    };
}

impl_zero!(i8, i16, i32, i64, u8, u16, u32, u64, f32, f64);

// ---------------------------------------------------------------------------
// Recursion
// ---------------------------------------------------------------------------

// A macro may call itself.  Here: count the arguments at compile time, and
// a `max!` of any number of values.  (Deep recursion has a limit of 128 by
// default, raised with #![recursion_limit = "256"].)
macro_rules! count {
    () => { 0usize };
    ($head:tt $($tail:tt)*) => { 1usize + count!($($tail)*) };
}

macro_rules! max {
    ($x:expr) => { $x };
    ($x:expr, $($rest:expr),+) => {{
        let a = $x;
        let b = max!($($rest),+);
        if a > b { a } else { b }
    }};
}

// ---------------------------------------------------------------------------
// Hygiene and $crate
// ---------------------------------------------------------------------------

// The `tmp` inside the macro is a different variable from any `tmp` at the
// call site, even with the same name.  So `swap!(tmp, other)` works.
macro_rules! swap {
    ($a:ident, $b:ident) => {
        let tmp = $a;
        $a = $b;
        $b = tmp;
    };
}

// When a macro is used from ANOTHER crate, plain paths in its expansion
// would be resolved at the call site, where your helper functions are not
// in scope.  `$crate` always means "the crate that defined this macro", so
// library macros write `$crate::helpers::f()`.  `#[macro_export]` makes a
// macro public at the crate root (callers use `your_crate::log_line!`).
mod helpers {
    pub fn prefix() -> &'static str {
        "[log]"
    }
}

#[macro_export]
macro_rules! log_line {
    ($($arg:tt)*) => {
        format!("{} {}", $crate::helpers::prefix(), format!($($arg)*))
    };
}

// ---------------------------------------------------------------------------
// Standard library macros worth knowing
// ---------------------------------------------------------------------------

fn std_macros() -> Vec<String> {
    use std::fmt::Write;
    let mut out = Vec::new();
    let v = vec![1, 2, 3]; // vec![elem; n] repeats: vec![0; 4]
    out.push(format!("vec! {v:?} / {:?}", vec![0; 4]));

    let mut s = String::new();
    write!(s, "write! into a String: {}", 7).unwrap(); // writeln! adds '\n'
    out.push(s);

    // assert! / assert_eq! / assert_ne! panic with a message if false;
    // debug_assert! variants only run in debug builds.
    assert!(v.len() == 3, "length was {}", v.len());
    assert_eq!(v[0], 1);
    debug_assert_ne!(v[1], 0);
    out.push("assert!, assert_eq!, debug_assert_ne! passed".into());

    // matches! returns true if a value fits a pattern (with optional guard).
    let c = 'k';
    out.push(format!("matches!('k', 'a'..='z') = {}", matches!(c, 'a'..='z')));

    // dbg! prints `[file:line] expr = value` to STDERR and returns the value.
    // Great for quick debugging; remove it before committing.
    let doubled = dbg!(v[2] * 2);
    out.push(format!("dbg! returned {doubled} (and printed to stderr)"));

    // Compile-time text: concat!, stringify!, line!, file!, env!.
    out.push(concat!("concat!", " joins ", "literals: ", 1, true).to_string());
    out.push(format!("stringify!(a + b * 2) = {:?}", stringify!(a + b * 2)));
    out.push(format!("this is line {} of {}", line!(), file!().replace('\\', "/")));
    // include_str! embeds a file's contents at compile time (path relative
    // to this source file).  Here: the tour's Cargo.toml.
    let manifest = include_str!("../Cargo.toml");
    out.push(format!("include_str! first line: {}", manifest.lines().next().unwrap_or("")));
    out.push(format!("env!(\"CARGO_PKG_NAME\") = {}", env!("CARGO_PKG_NAME")));

    // todo!() and unimplemented!() panic with a message; unreachable!()
    // documents "this cannot happen".  The exercise stubs use todo!.
    out
}

// ---------------------------------------------------------------------------
// Debugging macros
// ---------------------------------------------------------------------------
//
// * `cargo expand` (an extra tool: `cargo install cargo-expand`) prints your
//   code with every macro expanded.
// * Final Forge / rust-analyzer: "Expand macro recursively" on a macro call.
// * Build the macro up one rule at a time; use `stringify!` to see what a
//   fragment captured: `println!("{}", stringify!($x));`
// * A "no rules expected the token" error means no arm matched: check
//   separators (`,` vs `;`) and repetition operators.

// ---------------------------------------------------------------------------
// Procedural macros (need their own crate)
// ---------------------------------------------------------------------------
//
// Procedural macros are compiler plugins written in Rust.  A crate with
//
//     [lib]
//     proc-macro = true
//
// in its Cargo.toml exports functions that turn tokens into tokens.  Most
// use the `syn` crate (parse tokens into a syntax tree) and `quote` (turn
// Rust-like templates back into tokens).  Three flavors:
//
// 1. Derive macros: `#[derive(Describe)]` on a struct adds code (an impl).
//
//     use proc_macro::TokenStream;
//     use quote::quote;
//     use syn::{parse_macro_input, DeriveInput};
//
//     #[proc_macro_derive(Describe)]
//     pub fn derive_describe(input: TokenStream) -> TokenStream {
//         let ast = parse_macro_input!(input as DeriveInput);
//         let name = &ast.ident;
//         quote! {
//             impl #name {
//                 pub fn describe() -> &'static str { stringify!(#name) }
//             }
//         }.into()
//     }
//
//    Used as:   #[derive(Describe)] struct Robot;   Robot::describe() == "Robot"
//    Famous examples: serde's Serialize/Deserialize, thiserror's Error.
//
// 2. Attribute macros: `#[route(GET, "/")]` receives the attribute's
//    arguments AND the item it is attached to, and replaces the item.
//
//     #[proc_macro_attribute]
//     pub fn log_calls(attr: TokenStream, item: TokenStream) -> TokenStream {
//         let f = parse_macro_input!(item as syn::ItemFn);
//         let name = &f.sig.ident;
//         let body = &f.block;
//         let sig = &f.sig;
//         quote! { #sig { println!("calling {}", stringify!(#name)); #body } }.into()
//     }
//
//    Famous examples: #[tokio::main], #[test] is built in, web routes.
//
// 3. Function-like macros: `sql!(SELECT * FROM t)` looks like macro_rules!
//    but runs arbitrary Rust code on the tokens (it could even validate the
//    SQL at compile time).
//
//     #[proc_macro]
//     pub fn shout(input: TokenStream) -> TokenStream {
//         let s = input.to_string().to_uppercase();
//         format!("{s:?}").parse().unwrap()   // a string literal token
//     }
//
// Since proc macros run inside the compiler, they slow builds down; keep
// them for cases where macro_rules! is not enough.

fn main() {
    println!("== macro_rules! basics ==");
    println!("square!(7) = {}", square!(7));
    println!("square!(1 + 2) = {} (not 1 + 2 * 1 + 2 = 5)", square!(1 + 2));
    println!("{} / {} / {}", describe!(), describe!(42), describe!(speed = 3 * 10));

    println!("\n== Repetitions ==");
    let ages = hashmap! { "ada" => 36, "alan" => 41, };
    let mut keys: Vec<_> = ages.keys().collect();
    keys.sort();
    println!("hashmap! keys {keys:?}, ada = {}", ages["ada"]);
    let p = Point3 { x: 1.0, ..Default::default() };
    println!("record! made {p:?} with fields {:?}", Point3::field_names());
    println!("generated describe(): {}", p.describe());
    println!("impl_zero!: {} {} {}", i8::zero(), u64::zero(), f64::zero());

    println!("\n== Recursion ==");
    println!("count!(a b c d) = {}", count!(a b c d));
    println!("max!(3, 9, 4) = {}", max!(3, 9, 4));

    println!("\n== Hygiene and $crate ==");
    let mut tmp = 1;
    let mut other = 2;
    swap!(tmp, other);
    println!("after swap!(tmp, other): tmp = {tmp}, other = {other}");
    println!("{}", log_line!("{} items", 3));

    println!("\n== Standard library macros ==");
    for line in std_macros() {
        println!("  {line}");
    }
}

// ---------------------------------------------------------------------------
// Exercises
// ---------------------------------------------------------------------------
// Macros cannot be "stubbed" with todo! the way functions can, so each
// exercise macro below has one placeholder rule that calls `unsolved()`,
// which panics with todo!.  Replace the rule (keep the macro name).  The
// tests call the macros.

/// Placeholder used by the unsolved exercise macros: panics like todo!,
/// but as an ordinary function returning any type, so code after the call
/// does not trigger "unreachable code" warnings.
#[allow(dead_code)]
fn unsolved<T>(what: &str) -> T {
    todo!("{what}")
}

// TODO 1: `min_of!(a, b, c, ...)` returns the smallest of one or more
// expressions.  min_of!(4) == 4, min_of!(5, 2, 8) == 2.
// Hint: like `max!` above: one arm for a single value, one recursive arm.
#[allow(unused_macros)]
macro_rules! min_of {
    ($($x:expr),+) => {
        $crate::unsolved("write the rules of min_of!")
    };
}

// TODO 2: `string_vec!["a", "b"]` builds a Vec<String> from string
// literals (or any &str expressions).  string_vec![] is an empty Vec.
// Hint: `vec![$($s.to_string()),*]` inside a repetition pattern.
#[allow(unused_macros)]
macro_rules! string_vec {
    ($($s:expr),* $(,)?) => {
        $crate::unsolved("write the rules of string_vec!")
    };
}

// TODO 3: `query!(name = "Ada", age = 36)` builds a URL query string:
// "name=Ada&age=36".  Keys are identifiers, values any Display expression.
// query!() is "".
// Hint: match `$($key:ident = $value:expr),*`, then build a Vec<String> with
// `vec![$(format!("{}={}", stringify!($key), $value)),*]` and `join("&")`.
// (A `let v: Vec<String> = ...;` inside `{{ }}` keeps the empty case typed.)
#[allow(unused_macros)]
macro_rules! query {
    ($($key:ident = $value:expr),* $(,)?) => {
        $crate::unsolved("write the rules of query!")
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_macros() {
        assert_eq!(square!(2 + 1), 9);
        assert_eq!(describe!(x = 1), "x is set to 1");
        assert_eq!(describe!(), "nothing");
    }

    #[test]
    fn repetition_and_recursion() {
        let m = hashmap! { 1 => 'a', 2 => 'b' };
        assert_eq!(m.len(), 2);
        assert_eq!(count!(x y z), 3);
        assert_eq!(max!(1), 1);
        assert_eq!(max!(1, 7, 3, 7, 2), 7);
        assert_eq!(Point3::field_names(), ["x", "y", "z"]);
        assert_eq!(Point3 { x: 1.0, y: 2.0, z: 3.5 }.describe(), "x=1.0, y=2.0, z=3.5");
        assert_eq!(<u16 as Zero>::zero(), 0);
    }

    #[test]
    fn hygiene_and_crate_paths() {
        let (mut tmp, mut b) = ("a", "b");
        swap!(tmp, b);
        assert_eq!((tmp, b), ("b", "a"));
        assert_eq!(log_line!("x={}", 1), "[log] x=1");
    }

    #[test]
    fn std_macro_tour_runs() {
        let lines = std_macros();
        assert!(lines.iter().any(|l| l.contains("[package]")));
        assert!(lines.iter().any(|l| l == "concat! joins literals: 1true"));
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_min_of() {
        let four: i32 = min_of!(4);
        assert_eq!(four, 4);
        let m: i32 = min_of!(5, 2, 8);
        assert_eq!(m, 2);
        let f: f64 = min_of!(1.5, -0.5);
        assert_eq!(f, -0.5);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_string_vec() {
        let v: Vec<String> = string_vec!["a", "b"];
        assert_eq!(v, vec![String::from("a"), String::from("b")]);
        let empty: Vec<String> = string_vec![];
        assert!(empty.is_empty());
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_query() {
        let q: String = query!(name = "Ada", age = 36);
        assert_eq!(q, "name=Ada&age=36");
        let one: String = query!(page = 1 + 1);
        assert_eq!(one, "page=2");
        let empty: String = query!();
        assert_eq!(empty, "");
    }
}
