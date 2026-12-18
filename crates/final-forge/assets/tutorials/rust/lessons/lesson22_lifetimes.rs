// Lesson 22: Lifetimes
//
// Every reference in Rust has a LIFETIME: the stretch of code during which
// the value it points to is guaranteed to be alive.  The borrow checker
// uses lifetimes to reject dangling references at compile time:
//
//     let r;
//     {
//         let x = 5;
//         r = &x;        // error: `x` does not live long enough
//     }
//     println!("{r}");
//
// Most of the time lifetimes are inferred and invisible.  You must WRITE
// them (as `'a`, `'b`, ... read "tick a") only when the compiler cannot
// work out how the references in a signature relate, typically when a
// function returns a reference or a struct stores one.
//
// Important: lifetime annotations do not change how long anything lives.
// They are DESCRIPTIONS, like type annotations, that let the compiler check
// a function body and its callers separately.  `fn f<'a>(x: &'a str) ->
// &'a str` says "the result borrows from x", nothing more.
//
// Coming from C or C++: this is the discipline you apply by hand there
// ("don't return a pointer to a local", "don't keep a pointer into a vector
// that may reallocate"), made into a compile-time check.  Coming from
// garbage-collected languages: the GC keeps referenced objects alive;
// Rust instead refuses to compile code whose references could outlive
// their data.

use std::collections::HashMap;
use std::fmt::Display;

// ---------------------------------------------------------------------------
// Annotations on functions
// ---------------------------------------------------------------------------

// Two input references, one output reference: which input does the output
// borrow from?  The compiler will not guess.  `'a` here means "the result
// is valid as long as BOTH inputs are" (the shorter of the two).
fn longest<'a>(a: &'a str, b: &'a str) -> &'a str {
    if a.len() >= b.len() { a } else { b }
}

// When the output only borrows from ONE input, say so: the other parameter
// gets no relation to the result, and callers are freer.
fn first_word_of<'a>(text: &'a str, _separator_hint: &str) -> &'a str {
    text.split_whitespace().next().unwrap_or("")
}

fn longest_demo() -> String {
    let outer = String::from("a long sentence");
    let result;
    {
        let inner = String::from("short");
        // `longest` ties the result to the shorter of the two lifetimes,
        // `inner`'s, so `result` must be used before `inner` dies.
        let tmp = longest(outer.as_str(), inner.as_str());
        println!("longest inside the block: {tmp:?}");
        // first_word_of's result depends only on `outer`, so it can escape:
        result = first_word_of(&outer, &inner);
    }
    println!("first word outlives `inner`: {result:?}");
    result.to_string()
}

// ---------------------------------------------------------------------------
// Elision rules: why you rarely write lifetimes
// ---------------------------------------------------------------------------
//
// The compiler fills in lifetimes in function signatures with three rules:
//   1. Each reference parameter gets its own lifetime.
//   2. If there is exactly ONE input lifetime, it is given to all outputs.
//   3. If there is a `&self` or `&mut self`, its lifetime goes to all
//      outputs (methods usually return data borrowed from self).
// If the outputs are still unresolved after that, you must annotate.
//
//   fn trim(s: &str) -> &str                 // rule 2: fn trim<'a>(s: &'a str) -> &'a str
//   fn name(&self, key: &str) -> &str        // rule 3: borrows from self
//   fn pick(a: &str, b: &str) -> &str        // error: annotate it (like `longest`)

fn trim_dots(s: &str) -> &str {
    s.trim_matches('.')
}

// ---------------------------------------------------------------------------
// Structs holding references
// ---------------------------------------------------------------------------

// A struct that stores a reference needs a lifetime parameter: an Excerpt
// cannot outlive the text it points into.  This is how zero-copy parsers
// work: tokens are slices of the input instead of new Strings.
#[derive(Debug)]
struct Excerpt<'a> {
    part: &'a str,
    line: usize,
}

impl<'a> Excerpt<'a> {
    // Elision rule 3: the result borrows from self... but we can also be
    // explicit that it borrows from the ORIGINAL text ('a), which lets the
    // result outlive this particular Excerpt value.
    fn first_word(&self) -> &'a str {
        self.part.split_whitespace().next().unwrap_or("")
    }
}

/// Splits text into lines that contain `needle`, without copying the text.
fn find_lines<'a>(text: &'a str, needle: &str) -> Vec<Excerpt<'a>> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| l.contains(needle))
        .map(|(i, l)| Excerpt { part: l, line: i + 1 })
        .collect()
}

// A tokenizer struct that walks through borrowed input.
struct Words<'a> {
    rest: &'a str,
}

impl<'a> Iterator for Words<'a> {
    type Item = &'a str;
    fn next(&mut self) -> Option<&'a str> {
        let s = self.rest.trim_start();
        if s.is_empty() {
            return None;
        }
        let end = s.find(' ').unwrap_or(s.len());
        let (word, rest) = s.split_at(end);
        self.rest = rest;
        Some(word)
    }
}

// ---------------------------------------------------------------------------
// 'static
// ---------------------------------------------------------------------------
//
// `'static` means "valid for the whole program".  String literals are
// `&'static str` because they are baked into the executable.  As a BOUND,
// `T: 'static` means "T holds no short-lived references" (it may own data,
// like String, which is 'static even though it is freed later).
// `thread::spawn` requires 'static closures for exactly this reason.

fn level_name(level: u8) -> &'static str {
    match level {
        0 => "debug",
        1 => "info",
        _ => "error",
    }
}

fn is_static<T: 'static>(_: &T) -> &'static str {
    "T: 'static"
}

// ---------------------------------------------------------------------------
// Lifetime bounds, multiple lifetimes
// ---------------------------------------------------------------------------

// `T: 'a` reads "every reference inside T lives at least as long as 'a".
// Needed when a struct holds a `&'a T`: the T must outlive the borrow.
// (Usually inferred for structs; spelled out here for clarity.)
struct Labeled<'a, T: 'a + Display> {
    label: &'a str,
    value: &'a T,
}

impl<'a, T: Display> Labeled<'a, T> {
    fn render(&self) -> String {
        format!("{}={}", self.label, self.value)
    }
}

// Two independent lifetimes: the result borrows from `map`, never from
// `key`, so the key can be a temporary.
fn lookup<'m, 'k>(map: &'m HashMap<String, String>, key: &'k str) -> Option<&'m str> {
    map.get(key).map(|s| s.as_str())
}

// ---------------------------------------------------------------------------
// Higher-ranked trait bounds (HRTB), briefly
// ---------------------------------------------------------------------------

// `for<'x> Fn(&'x str) -> &'x str` means: "f works for EVERY lifetime 'x":
// whatever reference you give it, it returns one with the same lifetime.
// You rarely write `for<'x>` yourself: `F: Fn(&str) -> &str` means the same
// thing thanks to elision.  It shows up in error messages, so know the name.
fn apply_to_all<F>(items: &[String], f: F) -> Vec<&str>
where
    F: for<'x> Fn(&'x str) -> &'x str,
{
    items.iter().map(|s| f(s)).collect()
}

// ---------------------------------------------------------------------------
// Edition 2024: impl Trait captures and use<..>
// ---------------------------------------------------------------------------
//
// A return type `impl Trait` may hide a type that borrows from the
// arguments.  Since edition 2024, `impl Trait` in return position
// automatically CAPTURES every lifetime (and type) parameter in scope: the
// hidden type is allowed to borrow from any of them, and callers must keep
// those borrows alive while they use the result.
//
// When your hidden type does NOT borrow, say so with a `use<..>` bound,
// listing exactly what it may capture.  `use<>` = captures nothing, so the
// result is independent of the argument's lifetime.

// Captures `text` (allowed and automatic in 2024): the iterator borrows it.
fn words_of(text: &str) -> impl Iterator<Item = &str> {
    text.split(' ').filter(|w| !w.is_empty())
}

// Does not borrow `text`: only its length is copied into the closure.
fn length_reporter(text: &str) -> impl Fn() -> String + use<> {
    let n = text.len();
    move || format!("the text had {n} bytes")
}

fn capture_demo() -> String {
    let report;
    {
        let temp = String::from("temporary text");
        println!("words_of: {:?}", words_of(&temp).collect::<Vec<_>>());
        report = length_reporter(&temp); // ok to keep: use<> captures nothing
    } // `temp` is dropped here; without `+ use<>` the line below would not compile
    report()
}

fn main() {
    println!("== Annotations: longest ==");
    longest_demo();
    println!("longest(\"ab\", \"abc\") = {}", longest("ab", "abc"));
    println!("trim_dots(\"..ok..\") = {}", trim_dots("..ok.."));

    println!("\n== Structs holding references ==");
    let text = String::from("roses are red\nviolets are blue\nRust is fast and red");
    let hits = find_lines(&text, "red");
    for e in &hits {
        println!("  line {}: {:?} (first word {:?})", e.line, e.part, e.first_word());
    }
    let words: Vec<&str> = Words { rest: "  zero  copy parsing " }.collect();
    println!("Words iterator: {words:?}");

    println!("\n== 'static ==");
    println!("level_name(1) = {}", level_name(1));
    println!("String is {}", is_static(&String::from("owned")));

    println!("\n== Lifetime bounds and multiple lifetimes ==");
    let pi = 3.14159;
    println!("{}", Labeled { label: "pi", value: &pi }.render());
    let mut env = HashMap::new();
    env.insert("HOME".to_string(), "/home/ferris".to_string());
    let home = lookup(&env, &String::from("HOME")); // the key String is a temporary
    println!("lookup HOME = {home:?}");

    println!("\n== HRTB ==");
    let items = vec!["  padded ".to_string(), "x ".to_string()];
    println!("apply_to_all(trim) = {:?}", apply_to_all(&items, str::trim));

    println!("\n== Edition 2024 capture rules ==");
    println!("{}", capture_demo());
}

// ---------------------------------------------------------------------------
// Exercises
// ---------------------------------------------------------------------------
mod exercises {
    #![allow(dead_code, unused_variables)]

    // TODO 1: return the longer of the two slices (the first one on a tie).
    // The signature is given: try deleting the three `'a` and read the
    // compiler error, then put them back and write the body.
    // Hint: same shape as `longest` (compare `a.len()` and `b.len()`).
    pub fn longer_slice<'a>(a: &'a [i32], b: &'a [i32]) -> &'a [i32] {
        todo!("return a or b")
    }

    // TODO 2: a struct that borrows a text and remembers a position, with a
    // method `next_line` returning the next line (without the '\n') as a
    // slice of the ORIGINAL text, or None at the end.
    // Hint: find('\n') in `&self.text[self.pos..]`; the result type is
    // `Option<&'a str>` so it may outlive the borrow of `self`.
    pub struct LineReader<'a> {
        pub text: &'a str,
        pub pos: usize,
    }

    impl<'a> LineReader<'a> {
        pub fn next_line(&mut self) -> Option<&'a str> {
            todo!("return the next line and advance pos")
        }
    }

    // TODO 3: return the key/value pair "key=value" split as two slices
    // borrowed from `line` (both trimmed), or None if there is no '='.
    // parse_pair(" name = Ferris ") == Some(("name", "Ferris")).
    // Hint: split_once('='); elision handles the lifetimes here (one input).
    pub fn parse_pair(line: &str) -> Option<(&str, &str)> {
        todo!("split at '=' and trim")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn longest_and_first_word() {
        assert_eq!(longest("abc", "de"), "abc");
        assert_eq!(longest_demo(), "a");
    }

    #[test]
    fn excerpts_borrow_from_the_text() {
        let text = "x\nred apple\ny red";
        let hits = find_lines(text, "red");
        assert_eq!(hits.len(), 2);
        assert_eq!((hits[0].line, hits[0].first_word()), (2, "red"));
        assert_eq!(Words { rest: "a  b" }.collect::<Vec<_>>(), ["a", "b"]);
    }

    #[test]
    fn hrtb_and_capture_rules() {
        let items = vec![" a ".to_string()];
        assert_eq!(apply_to_all(&items, str::trim), ["a"]);
        assert_eq!(capture_demo(), "the text had 14 bytes");
        assert_eq!(words_of(" a  b ").count(), 2);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_longer_slice() {
        let a = [1, 2, 3];
        let r;
        {
            let b = vec![9];
            r = longer_slice(&a, &b).to_vec();
        }
        assert_eq!(r, [1, 2, 3]);
        assert_eq!(longer_slice(&[1], &[2]), &[1]);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_line_reader() {
        let text = String::from("one\ntwo\n\nfour");
        let first;
        {
            let mut r = LineReader { text: &text, pos: 0 };
            first = r.next_line();
            assert_eq!(r.next_line(), Some("two"));
            assert_eq!(r.next_line(), Some(""));
            assert_eq!(r.next_line(), Some("four"));
            assert_eq!(r.next_line(), None);
        }
        assert_eq!(first, Some("one")); // outlives the reader
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_parse_pair() {
        assert_eq!(parse_pair(" name = Ferris "), Some(("name", "Ferris")));
        assert_eq!(parse_pair("a=b=c"), Some(("a", "b=c")));
        assert_eq!(parse_pair("no equals"), None);
    }
}
