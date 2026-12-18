//! # Lesson 12: Patterns everywhere: let-else, if-let chains, every pattern form
//!
//! A *pattern* describes the shape of a value and names the parts you want.
//! Lesson 11 used patterns in `match`; in fact they appear in many places:
//!
//! | where                     | example                                      |
//! |---------------------------|----------------------------------------------|
//! | `let`                     | `let (x, y) = point;`                        |
//! | function parameters       | `fn f(&(x, y): &(i32, i32))`                 |
//! | closure parameters        | `\|(i, v)\| i + v`                           |
//! | `for` loops               | `for (i, c) in s.char_indices()`             |
//! | `match` arms              | `Some(n) if n > 0 => ...`                    |
//! | `if let` / `while let`    | `while let Some(top) = stack.pop()`          |
//! | `let ... else`            | `let Some(x) = opt else { return; };`        |
//! | `matches!`                | `matches!(c, 'a'..='z')`                     |
//!
//! **Irrefutable vs refutable.** A pattern that matches every possible value
//! (`x`, `(a, b)`, `Point { x, y }`) is *irrefutable*; one that can fail
//! (`Some(x)`, `0..=9`, `[first, ..]`) is *refutable*. `let`, function
//! parameters and `for` need irrefutable patterns (there is no "else"
//! branch to go to). `if let`, `while let`, `let-else` and `match` arms take
//! refutable ones. The compiler tells you when you mix them up.
//!
//! The pattern forms, all demonstrated below:
//!
//! * literals `1`, `'a'`, `"text"`, `true`; ranges `0..=9`, `'a'..='z'`,
//!   and half-open `..=0`, `100..`
//! * identifiers `x` (binds), `x @ pattern` (binds AND tests), `mut x`
//! * wildcard `_` (matches, binds nothing), rest `..` (the remaining parts)
//! * tuples `(a, b)`, structs `Point { x, y: 0 }`, tuple structs `Rgb(r, _, _)`,
//!   enum variants `Some(x)`, slices `[first, .., last]` and `[x, rest @ ..]`
//! * references `&x` and binding modifiers `ref x` / `ref mut x`
//! * or-patterns `A | B`, nested patterns, and match guards `if condition`

// == Literals, ranges, wildcards and or-patterns ==

fn classify_number(n: i32) -> &'static str {
    match n {
        0 => "zero",                     // literal
        1 | 2 | 3 => "small",            // or-pattern
        4..=9 => "single digit",         // inclusive range
        i32::MIN..=-1 => "negative",     // range with a constant bound
        10..100 => "two digits",         // exclusive range end
        _ => "large",                    // wildcard: everything else
    }
}

fn classify_char(c: char) -> &'static str {
    match c {
        'a' | 'e' | 'i' | 'o' | 'u' => "vowel",
        'a'..='z' => "consonant",
        'A'..='Z' => "capital",
        '0'..='9' => "digit",
        _ if c.is_whitespace() => "space", // a guard on the wildcard
        _ => "other",
    }
}

fn literals_and_ranges() {
    println!("== Literals, ranges, or-patterns ==");
    for n in [0, 2, 7, -5, 42, 1000] {
        println!("{n:>5}: {}", classify_number(n));
    }
    let kinds: Vec<&str> = "aZ3 x!".chars().map(classify_char).collect();
    println!("chars of \"aZ3 x!\": {kinds:?}");
    // String literals match &str values.
    let command = "stop";
    let action = match command {
        "go" | "start" => 1,
        "stop" => 0,
        _ => -1,
    };
    println!("command {command:?} -> {action}");
}

// == Bindings with @, and match guards ==

fn describe_age(age: u32) -> String {
    match age {
        // `name @ pattern` tests the pattern and binds the value to `name`.
        0 => "newborn".to_string(),
        a @ 1..=12 => format!("child of {a}"),
        a @ (13..=19) => format!("teenager of {a}"),
        // A guard adds an arbitrary condition after the pattern.
        a if a % 10 == 0 => format!("round birthday: {a}"),
        a => format!("adult of {a}"),
    }
}

fn bindings() {
    println!("== @ bindings and guards ==");
    for age in [0, 7, 15, 40, 33] {
        println!("{age:>3}: {}", describe_age(age));
    }
    // @ also works with nested patterns: bind the whole and test a part.
    let msg = Some(42);
    if let whole @ Some(n @ 40..=50) = msg {
        println!("{whole:?} holds {n}, which is in 40..=50");
    }
}

// == Destructuring tuples, structs, tuple structs and enums ==

#[derive(Debug, Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
}

#[derive(Debug)]
struct Rgb(u8, u8, u8);

#[derive(Debug)]
enum Shape {
    Circle { center: Point, radius: u32 },
    Line(Point, Point),
    Dot(Point),
}

fn where_is(p: Point) -> String {
    match p {
        Point { x: 0, y: 0 } => "at the origin".to_string(),
        Point { x: 0, y } => format!("on the y axis at {y}"), // field shorthand
        Point { x, y: 0 } => format!("on the x axis at {x}"),
        Point { x: px, y: py } if px == py => format!("on the diagonal at {px}"), // renaming
        Point { x, .. } => format!("somewhere with x = {x}"), // ignore the rest
    }
}

/// Nested patterns reach into an enum, then a struct, then compare fields.
fn shape_info(shape: &Shape) -> String {
    match shape {
        Shape::Circle { center: Point { x: 0, y: 0 }, radius } => format!("circle of radius {radius} at the origin"),
        Shape::Circle { radius: r @ 100.., .. } => format!("huge circle ({r})"),
        Shape::Circle { center, radius } => format!("circle at ({}, {}) r={radius}", center.x, center.y),
        Shape::Line(Point { x: x1, .. }, Point { x: x2, .. }) if x1 == x2 => "vertical line".to_string(),
        Shape::Line(a, b) => format!("line from {a:?} to {b:?}"),
        Shape::Dot(Point { x, y }) => format!("dot at ({x}, {y})"),
    }
}

fn destructuring() {
    println!("== Destructuring ==");
    // Tuples, including nested ones; `_` skips one element.
    let ((a, b), _, c) = ((1, 2), "skipped", 3.5);
    println!("a={a} b={b} c={c}");
    // `..` skips any number of elements in a tuple.
    let (first, .., last) = (1, 2, 3, 4, 5);
    println!("first={first} last={last}");
    // Struct and tuple struct patterns in `let`.
    let Point { x, y } = Point { x: 3, y: -1 };
    let Rgb(red, _, blue) = Rgb(200, 100, 50);
    println!("x={x} y={y} red={red} blue={blue}");
    // A tuple struct pattern with a range in the middle field.
    let color = Rgb(10, 128, 10);
    if let Rgb(_, green @ 100..=255, _) = color {
        println!("{color:?} is mostly green ({green})");
    }

    for p in [Point { x: 0, y: 0 }, Point { x: 0, y: 4 }, Point { x: 5, y: 0 }, Point { x: 2, y: 2 }, Point { x: 7, y: 1 }] {
        println!("{p:?} is {}", where_is(p));
    }
    let shapes = [
        Shape::Circle { center: Point { x: 0, y: 0 }, radius: 2 },
        Shape::Circle { center: Point { x: 1, y: 1 }, radius: 500 },
        Shape::Circle { center: Point { x: 1, y: 1 }, radius: 3 },
        Shape::Line(Point { x: 4, y: 0 }, Point { x: 4, y: 9 }),
        Shape::Line(Point { x: 0, y: 0 }, Point { x: 1, y: 1 }),
        Shape::Dot(Point { x: 8, y: 8 }),
    ];
    for s in &shapes {
        println!("{}", shape_info(s));
    }
}

// == Slice patterns ==

fn describe_slice(values: &[i32]) -> String {
    match values {
        [] => "empty".to_string(),
        [one] => format!("just {one}"),
        [a, b] => format!("a pair {a} and {b}"),
        [first, .., last] if first == last => format!("starts and ends with {first}"),
        [first, middle @ .., last] => format!("{first} ... {last} with {} in between", middle.len()),
    }
}

/// Recursion over a slice with `[head, rest @ ..]`, the way functional
/// languages walk lists.
fn sum_recursive(values: &[i32]) -> i32 {
    match values {
        [] => 0,
        [head, rest @ ..] => head + sum_recursive(rest),
    }
}

fn slices() {
    println!("== Slice patterns ==");
    for v in [&[][..], &[7], &[1, 2], &[5, 0, 5], &[1, 2, 3, 4]] {
        println!("{v:?}: {}", describe_slice(v));
    }
    println!("sum_recursive([1, 2, 3, 4]) = {}", sum_recursive(&[1, 2, 3, 4]));
    // Slice patterns work on arrays in `let` (irrefutable: the length is known).
    let [r, g, b] = [255, 128, 0];
    println!("r={r} g={g} b={b}");
    // And on string slices split into words.
    let words: Vec<&str> = "move north 3".split(' ').collect();
    if let ["move", direction, steps] = words.as_slice() {
        println!("moving {direction} by {steps}");
    }
}

// == Reference patterns, ref and ref mut ==
//
// Matching on a reference: `&pattern` strips one level of reference. Since
// Rust 2018, "match ergonomics" (default binding modes) usually does this
// for you: matching a `&Option<String>` against `Some(s)` makes `s` a
// `&String` automatically. `ref` asks for a reference binding explicitly
// (binding by reference instead of moving), `ref mut` for a mutable one.

fn reference_patterns() {
    println!("== Reference patterns ==");
    let numbers = [1, 2, 3];
    // `iter()` yields &i32; the pattern `&n` copies the i32 out.
    let mut total = 0;
    for &n in numbers.iter() {
        total += n; // n is i32, not &i32
    }
    println!("total via &n = {total}");

    // Closure parameters too: `|&x|` takes a &i32 and binds x: i32.
    let evens: Vec<i32> = numbers.iter().filter(|&&x| x % 2 == 0).copied().collect();
    println!("evens = {evens:?}");

    // `ref` borrows instead of moving: `name` stays usable afterwards.
    let name = Some(String::from("Ferris"));
    if let Some(ref n) = name {
        println!("borrowed with ref: {n}");
    }
    // Match ergonomics does the same when you match on `&name`:
    if let Some(n) = &name {
        println!("borrowed by matching on &name: {n} (type &String)");
    }
    println!("name is still usable: {name:?}");

    // `ref mut` modifies in place through the pattern.
    let mut pair = (String::from("left"), 0);
    let (ref mut text, ref mut count) = pair;
    text.push_str("-edited");
    *count += 1;
    println!("pair after ref mut = {pair:?}");
    // The modern equivalent is matching on `&mut pair`:
    if let (text, n @ 1..) = &mut pair {
        text.push('!');
        *n *= 10;
    }
    println!("pair after &mut match = {pair:?}");
}

// == if let, while let, let-else and if-let chains ==

/// let-else: bind with a refutable pattern, or leave the function. The
/// `else` block must diverge (return, break, continue, panic). This keeps
/// the "happy path" unindented.
fn parse_point(s: &str) -> Option<Point> {
    let Some((xs, ys)) = s.split_once(',') else {
        return None;
    };
    let Ok(x) = xs.trim().parse::<i32>() else {
        return None;
    };
    let Ok(y) = ys.trim().parse::<i32>() else {
        return None;
    };
    Some(Point { x, y })
}

/// if-let chains (edition 2024): combine `let` patterns and boolean
/// conditions with `&&` in one `if`. Each binding is visible in the later
/// conditions and in the body.
fn first_big_even(values: &[i32]) -> Option<i32> {
    if let Some(&first) = values.first()
        && first > 10
        && let 0 = first % 2
    {
        Some(first)
    } else {
        None
    }
}

fn control_flow_patterns() {
    println!("== if let / while let / let-else / chains ==");
    let maybe = Some(7);
    if let Some(x) = maybe {
        println!("if let got {x}");
    } else {
        println!("nothing");
    }
    // A chain: pattern and condition together, no nested ifs.
    if let Some(x) = maybe && x > 3 {
        println!("chain: {x} is greater than 3");
    }

    // while let: loop as long as the pattern matches.
    let mut stack = vec![1, 2, 3];
    print!("popping:");
    while let Some(top) = stack.pop() {
        print!(" {top}");
    }
    println!();

    println!("parse_point(\"3, 4\") = {:?}", parse_point("3, 4"));
    println!("parse_point(\"3; 4\") = {:?}", parse_point("3; 4"));
    println!("parse_point(\"3, x\") = {:?}", parse_point("3, x"));
    println!("first_big_even([12, 1]) = {:?}", first_big_even(&[12, 1]));
    println!("first_big_even([13, 1]) = {:?}", first_big_even(&[13, 1]));

    // matches!: a pattern test as a bool, guards allowed.
    let c = 'k';
    println!("matches!(c, 'a'..='m') = {}", matches!(c, 'a'..='m'));
    println!("matches!(maybe, Some(n) if n % 2 == 0) = {}", matches!(maybe, Some(n) if n % 2 == 0));
}

// == Patterns in function parameters and for loops ==

/// A tuple pattern directly in the parameter list (irrefutable).
fn manhattan(&(x1, y1): &(i32, i32), (x2, y2): (i32, i32)) -> i32 {
    (x1 - x2).abs() + (y1 - y2).abs()
}

/// A struct pattern in a parameter.
fn on_diagonal(Point { x, y }: Point) -> bool {
    x == y
}

fn params_and_loops() {
    println!("== Patterns in parameters and loops ==");
    println!("manhattan(&(1, 2), (4, 6)) = {}", manhattan(&(1, 2), (4, 6)));
    println!("on_diagonal(Point {{ x: 3, y: 3 }}) = {}", on_diagonal(Point { x: 3, y: 3 }));
    let pairs = vec![("one", 1), ("two", 2), ("three", 3)];
    for (i, (word, n)) in pairs.iter().enumerate() {
        println!("#{i}: {word} = {n}");
    }
    // `_` and `_name` in parameters: ignore an argument.
    let lengths: Vec<usize> = pairs.iter().map(|(w, _)| w.len()).collect();
    println!("word lengths = {lengths:?}");
}

fn main() {
    literals_and_ranges();
    bindings();
    destructuring();
    slices();
    reference_patterns();
    control_flow_patterns();
    params_and_loops();
}

// == Exercises ==
//
// Used only by the tests; the stubs ignore their parameters.
#[allow(dead_code, unused_variables)]
mod exercises {
    /// TODO: describe a slice of words with a single `match` using slice
    /// patterns:
    /// * `[]` -> "nobody"
    /// * `[a]` -> "a" (just the name)
    /// * `[a, b]` -> "a and b"
    /// * longer -> "a, b and N others", where N is the number of names
    ///   after the first two.
    ///
    /// `names(&["Ann", "Bo", "Cy", "Di"])` is "Ann, Bo and 2 others".
    ///
    /// Hint: the last arm is `[a, b, rest @ ..]`.
    pub fn names(list: &[&str]) -> String {
        todo!("slice patterns")
    }

    /// TODO: parse a command line like "add 3 4" or "neg 5" with let-else
    /// and slice patterns. Split on whitespace into a Vec<&str>, then:
    /// * `["add", a, b]` -> a + b
    /// * `["mul", a, b]` -> a * b
    /// * `["neg", a]`    -> -a
    /// * anything else, or a number that does not parse -> None.
    ///
    /// Hint: `let words: Vec<&str> = line.split_whitespace().collect();`
    /// then `match words.as_slice() { ["add", a, b] => ..., _ => None }`;
    /// parse with `let Ok(a) = a.parse::<i64>() else { return None; };`
    /// or with `a.parse::<i64>().ok()?`.
    pub fn calc(line: &str) -> Option<i64> {
        todo!("split, match, parse")
    }

    /// TODO: return the quadrant of a point (x, y) as a number 1-4, or 0 if
    /// the point lies on an axis. Use a `match` on the tuple `(x, y)` with
    /// guards or range patterns. Quadrant 1 is x > 0, y > 0; 2 is x < 0,
    /// y > 0; 3 is both negative; 4 is x > 0, y < 0.
    ///
    /// Hint: `(0, _) | (_, 0) => 0`, then `(1.., 1..) => 1` and so on.
    pub fn quadrant(point: (i32, i32)) -> u8 {
        todo!("match on a tuple")
    }

    /// TODO: return the sum of the values whose label starts with "ok",
    /// using an if-let chain inside a for loop over `entries`:
    /// `if let Some(v) = value && label.starts_with("ok") { ... }`.
    /// Entries with `None` count as nothing.
    /// `sum_ok(&[("ok1", Some(2)), ("bad", Some(5)), ("ok2", None), ("ok3", Some(4))])`
    /// is 6.
    ///
    /// Hint: destructure in the loop header: `for &(label, value) in entries`.
    pub fn sum_ok(entries: &[(&str, Option<i32>)]) -> i32 {
        todo!("for + if-let chain")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn literal_range_and_or_patterns() {
        assert_eq!(classify_number(0), "zero");
        assert_eq!(classify_number(3), "small");
        assert_eq!(classify_number(9), "single digit");
        assert_eq!(classify_number(-1), "negative");
        assert_eq!(classify_number(99), "two digits");
        assert_eq!(classify_number(100), "large");
        assert_eq!(classify_char('e'), "vowel");
        assert_eq!(classify_char(' '), "space");
    }

    #[test]
    fn bindings_and_destructuring() {
        assert_eq!(describe_age(12), "child of 12");
        assert_eq!(describe_age(30), "round birthday: 30");
        assert_eq!(where_is(Point { x: 0, y: 5 }), "on the y axis at 5");
        assert_eq!(where_is(Point { x: -2, y: -2 }), "on the diagonal at -2");
        let line = Shape::Line(Point { x: 1, y: 0 }, Point { x: 1, y: 5 });
        assert_eq!(shape_info(&line), "vertical line");
    }

    #[test]
    fn slice_patterns() {
        assert_eq!(describe_slice(&[]), "empty");
        assert_eq!(describe_slice(&[4, 1, 4]), "starts and ends with 4");
        assert_eq!(describe_slice(&[1, 2, 3, 4]), "1 ... 4 with 2 in between");
        assert_eq!(sum_recursive(&[1, 2, 3, 4]), 10);
    }

    #[test]
    fn let_else_and_chains() {
        assert_eq!(parse_point("3, 4").map(|p| (p.x, p.y)), Some((3, 4)));
        assert!(parse_point("3 4").is_none());
        assert_eq!(first_big_even(&[12]), Some(12));
        assert_eq!(first_big_even(&[11]), None);
        assert_eq!(first_big_even(&[]), None);
        assert_eq!(manhattan(&(1, 2), (4, 6)), 7);
        assert!(on_diagonal(Point { x: 2, y: 2 }));
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_names() {
        assert_eq!(names(&[]), "nobody");
        assert_eq!(names(&["Ann"]), "Ann");
        assert_eq!(names(&["Ann", "Bo"]), "Ann and Bo");
        assert_eq!(names(&["Ann", "Bo", "Cy"]), "Ann, Bo and 1 others");
        assert_eq!(names(&["Ann", "Bo", "Cy", "Di"]), "Ann, Bo and 2 others");
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_calc() {
        assert_eq!(calc("add 3 4"), Some(7));
        assert_eq!(calc("mul -2 8"), Some(-16));
        assert_eq!(calc("neg 5"), Some(-5));
        assert_eq!(calc("neg 5 6"), None);
        assert_eq!(calc("add x 1"), None);
        assert_eq!(calc(""), None);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_quadrant() {
        assert_eq!(quadrant((1, 1)), 1);
        assert_eq!(quadrant((-1, 5)), 2);
        assert_eq!(quadrant((-3, -3)), 3);
        assert_eq!(quadrant((4, -1)), 4);
        assert_eq!(quadrant((0, 7)), 0);
        assert_eq!(quadrant((7, 0)), 0);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_sum_ok() {
        let entries = [("ok1", Some(2)), ("bad", Some(5)), ("ok2", None), ("ok3", Some(4))];
        assert_eq!(sum_ok(&entries), 6);
        assert_eq!(sum_ok(&[]), 0);
    }
}
