// Lesson 18: Iterators
//
// An iterator is anything that produces a sequence of values one at a time.
// In Rust that is one small trait:
//
//     trait Iterator {
//         type Item;                                 // what it yields
//         fn next(&mut self) -> Option<Self::Item>;  // Some(value) or None = done
//         // ...plus about 75 provided methods built on `next`
//     }
//
// Implement `next` and you get `map`, `filter`, `sum`, `collect` and all the
// rest for free (they are default methods, lesson 19).
//
// Three ideas to keep in mind:
//
// 1. Iterators are LAZY.  `v.iter().map(f)` does nothing yet; it builds a
//    small struct that will call `f` when someone asks for the next value.
//    Work happens only when a CONSUMER (`for`, `sum`, `collect`, ...) pulls.
//    A chain of adapters is fused into one loop by the optimizer and is
//    usually exactly as fast as a hand-written loop ("zero-cost").
//
// 2. There are three ways to iterate a collection, matching ownership:
//      v.iter()       yields &T      (borrow; v is still usable)
//      v.iter_mut()   yields &mut T  (modify in place)
//      v.into_iter()  yields T       (consume; v is moved)
//    `for x in &v` / `for x in &mut v` / `for x in v` call these through the
//    `IntoIterator` trait, which is what a `for` loop really uses.
//
// 3. Compared to Python generators or Java streams: similar idea, but no
//    allocation per step and no virtual calls unless you ask for them.

use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Calling next by hand
// ---------------------------------------------------------------------------

fn manual_next() -> Vec<Option<char>> {
    let word = ['h', 'i'];
    let mut it = word.iter(); // the iterator itself must be mutable
    let got = vec![it.next().copied(), it.next().copied(), it.next().copied()];
    println!("next, next, next: {got:?}"); // ..., then None forever
    got
}

// ---------------------------------------------------------------------------
// Implementing Iterator for your own type
// ---------------------------------------------------------------------------

/// Counts down from a start value to 1.
struct Countdown {
    remaining: u32,
}

impl Iterator for Countdown {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        if self.remaining == 0 {
            None
        } else {
            self.remaining -= 1;
            Some(self.remaining + 1)
        }
    }
}

/// An endless iterator: Fibonacci numbers.  Infinite iterators are fine
/// because of laziness; just cap them with `take` or `take_while`.
struct Fib {
    a: u64,
    b: u64,
}

impl Iterator for Fib {
    type Item = u64;
    fn next(&mut self) -> Option<u64> {
        let out = self.a;
        (self.a, self.b) = (self.b, self.a + self.b);
        Some(out)
    }
}

// ---------------------------------------------------------------------------
// IntoIterator for your own collection
// ---------------------------------------------------------------------------

// To make `for x in playlist` work, implement `IntoIterator`.  Usually you
// implement it three times, like std collections do: for the value (yields
// owned items), for `&T` (yields references) and optionally for `&mut T`.
// Here we simply reuse Vec's iterators.
struct Playlist {
    songs: Vec<String>,
}

impl IntoIterator for Playlist {
    type Item = String;
    type IntoIter = std::vec::IntoIter<String>;
    fn into_iter(self) -> Self::IntoIter {
        self.songs.into_iter()
    }
}

impl<'a> IntoIterator for &'a Playlist {
    type Item = &'a String;
    type IntoIter = std::slice::Iter<'a, String>;
    fn into_iter(self) -> Self::IntoIter {
        self.songs.iter()
    }
}

// ---------------------------------------------------------------------------
// Laziness
// ---------------------------------------------------------------------------

fn laziness() -> Vec<String> {
    let mut log = Vec::new();
    let it = [1, 2, 3].iter().map(|x| {
        // This closure runs only when values are pulled.
        x * 10
    });
    log.push("adapter built, nothing ran yet".to_string());
    for x in it.take(2) {
        log.push(format!("pulled {x}"));
    }
    for line in &log {
        println!("  {line}");
    }
    // Forgetting to consume is a common mistake; the compiler warns:
    // `[1, 2].iter().map(|x| x * 2);` -> "unused `Map` that must be used".
    log
}

// ---------------------------------------------------------------------------
// Adapters (iterator -> iterator)
// ---------------------------------------------------------------------------

fn adapters() {
    let v = [3, 1, 4, 1, 5, 9, 2, 6];
    let show = |name: &str, items: Vec<i32>| println!("  {name:<11} {items:?}");

    show("map", v.iter().map(|x| x * 2).collect());
    show("filter", v.iter().copied().filter(|x| x % 2 == 0).collect());
    // filter_map: map and drop the Nones in one step (great with parse).
    let parsed: Vec<i32> = ["7", "x", "42"].iter().filter_map(|s| s.parse().ok()).collect();
    show("filter_map", parsed);
    // flat_map: each element becomes an iterator; the results are flattened.
    show("flat_map", [1, 2, 3].iter().flat_map(|&n| std::iter::repeat_n(n, n as usize)).collect());
    show("chain", v[..2].iter().chain(&v[6..]).copied().collect());
    show("skip/take", v.iter().copied().skip(2).take(3).collect());
    show("take_while", v.iter().copied().take_while(|&x| x < 5).collect());
    show("skip_while", v.iter().copied().skip_while(|&x| x < 5).collect());
    show("step_by", (0..20).step_by(5).collect());
    show("rev", (1..=4).rev().collect());
    // scan: like fold, but yields every intermediate state (running total).
    show("scan", v.iter().scan(0, |acc, &x| { *acc += x; Some(*acc) }).collect());

    // zip pairs two iterators and stops at the shorter one.
    let names = ["ann", "bob", "cy"];
    let scores = [90, 72];
    let pairs: Vec<(&str, i32)> = names.iter().copied().zip(scores).collect();
    println!("  zip         {pairs:?}");
    // enumerate adds the index.
    for (i, name) in names.iter().enumerate().skip(1) {
        println!("  enumerate   #{i} {name}");
    }
    // windows (a slice method) gives overlapping views; chunks gives pieces.
    let rising = v.windows(2).filter(|w| w[1] > w[0]).count();
    println!("  windows(2)  {rising} rising steps; chunks(3) {:?}", v.chunks(3).collect::<Vec<_>>());

    // peekable lets you look at the next value without consuming it:
    // handy for tokenizers.  Group runs of equal values:
    let mut it = [1, 1, 2, 2, 2, 3].into_iter().peekable();
    let mut runs = Vec::new();
    while let Some(x) = it.next() {
        let mut len = 1;
        while it.peek() == Some(&x) {
            it.next();
            len += 1;
        }
        runs.push((x, len));
    }
    println!("  peekable    runs {runs:?}");
}

// ---------------------------------------------------------------------------
// Consumers (iterator -> value)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
struct City {
    name: &'static str,
    population: u32,
}

fn consumers() -> (i32, Option<&'static str>, String) {
    let v = [3, 1, 4, 1, 5];
    let sum: i32 = v.iter().sum(); // sum/product need the result type
    let product: i32 = v.iter().product();
    let folded = v.iter().fold(String::new(), |acc, x| format!("{acc}{x}"));
    println!("  sum {sum}, product {product}, count {}, fold {folded:?}", v.iter().count());
    println!("  min {:?}, max {:?}", v.iter().min(), v.iter().max());
    println!(
        "  any >4 {}, all >0 {}, find even {:?}, position of 5 {:?}",
        v.iter().any(|&x| x > 4),
        v.iter().all(|&x| x > 0),
        v.iter().find(|&&x| x % 2 == 0),
        v.iter().position(|&x| x == 5)
    );

    let cities = [
        City { name: "Lafayette", population: 121_000 },
        City { name: "Baton Rouge", population: 225_000 },
        City { name: "Lake Charles", population: 84_000 },
    ];
    let smallest = cities.iter().min_by_key(|c| c.population).map(|c| c.name);
    // max_by takes a comparison; floats need it because f64 is not Ord.
    let longest = cities.iter().max_by(|a, b| a.name.len().cmp(&b.name.len())).map(|c| c.name);
    println!("  smallest {smallest:?}, longest name {longest:?}");
    let last = cities.iter().last().map(|c| c.name);
    println!("  last {last:?}, nth(1) {:?}", cities.iter().nth(1).map(|c| c.name));

    // collect builds ANY collection that implements FromIterator: tell it
    // which with a type annotation or the turbofish `collect::<T>()`.
    let initials: String = cities.iter().map(|c| c.name.chars().next().unwrap()).collect();
    let by_name: HashMap<&str, u32> = cities.iter().map(|c| (c.name, c.population)).collect();
    println!("  String {initials:?}, HashMap lookup {:?}", by_name.get("Lafayette"));

    // Collecting Results: Result<Vec<_>, E> stops at the first error.
    let good: Result<Vec<i32>, _> = ["1", "2", "3"].iter().map(|s| s.parse::<i32>()).collect();
    let bad: Result<Vec<i32>, _> = ["1", "oops", "3"].iter().map(|s| s.parse::<i32>()).collect();
    println!("  Result<Vec> ok {good:?}, err {}", bad.is_err());
    // `partition` splits into two collections by a predicate.
    let (even, odd): (Vec<i32>, Vec<i32>) = v.iter().partition(|&&x| x % 2 == 0);
    println!("  partition even {even:?}, odd {odd:?}");
    (sum, smallest, initials)
}

fn main() {
    println!("== next by hand ==");
    manual_next();

    println!("\n== Your own iterators ==");
    let down: Vec<u32> = Countdown { remaining: 3 }.collect();
    println!("countdown: {down:?}");
    let fibs: Vec<u64> = Fib { a: 0, b: 1 }.take_while(|&f| f < 100).collect();
    println!("fib < 100: {fibs:?}");
    // Every adapter works on your iterator too:
    let even_sum: u32 = Countdown { remaining: 10 }.filter(|n| n % 2 == 0).sum();
    println!("sum of even countdown values: {even_sum}");

    println!("\n== IntoIterator for your own type ==");
    let playlist = Playlist { songs: vec!["Intro".into(), "Theme".into()] };
    for song in &playlist {
        println!("  borrowed: {song}");
    }
    for song in playlist {
        println!("  owned:    {song}"); // playlist is consumed here
    }

    println!("\n== iter, iter_mut, into_iter ==");
    let mut v = vec![1, 2, 3];
    for x in v.iter_mut() {
        *x *= 100;
    }
    let total: i32 = v.iter().sum();
    let strings: Vec<String> = v.into_iter().map(|x| x.to_string()).collect();
    println!("after iter_mut: total {total}, into_iter -> {strings:?}");

    println!("\n== Laziness ==");
    laziness();
    println!("\n== Adapters ==");
    adapters();
    println!("\n== Consumers ==");
    consumers();
}

// ---------------------------------------------------------------------------
// Exercises
// ---------------------------------------------------------------------------
// Try to solve each with an iterator chain and no explicit loop.
mod exercises {
    #![allow(dead_code, unused_variables)]

    // TODO 1: return the sum of the squares of the odd numbers in `v`.
    // sum_odd_squares(&[1, 2, 3]) == 1 + 9 == 10.
    // Hint: filter, map, sum.
    pub fn sum_odd_squares(v: &[i64]) -> i64 {
        todo!("filter odd, square, sum")
    }

    // TODO 2: implement an iterator that yields the Collatz sequence from
    // `start`: n -> n/2 if even, 3n+1 if odd, ending with 1 (included).
    // Collatz { next: Some(6) } yields 6, 3, 10, 5, 16, 8, 4, 2, 1.
    // Hint: return the current value; compute the following one; store None
    // after yielding 1.
    pub struct Collatz {
        pub next: Option<u64>,
    }

    impl Iterator for Collatz {
        type Item = u64;
        fn next(&mut self) -> Option<u64> {
            todo!("yield the current value and advance")
        }
    }

    // TODO 3: parse a line like "3, 4, x, 10" into the numbers that parse,
    // ignoring the rest: [3, 4, 10].
    // Hint: split(','), trim, filter_map with parse().ok().
    pub fn parse_numbers(line: &str) -> Vec<i32> {
        todo!("split and filter_map")
    }

    // TODO 4: return the word that occurs most often (lowercased) and its
    // count.  Ties go to the word that comes first alphabetically.  None for
    // text without words.  most_common("b a B") == Some(("b".into(), 2)).
    // Hint: count into a HashMap or BTreeMap, then `max_by` comparing the
    // count first and the word (reversed) second.
    pub fn most_common(text: &str) -> Option<(String, usize)> {
        todo!("count words and pick the most frequent")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn next_returns_none_at_the_end() {
        assert_eq!(manual_next(), vec![Some('h'), Some('i'), None]);
    }

    #[test]
    fn custom_iterators() {
        assert_eq!(Countdown { remaining: 3 }.collect::<Vec<_>>(), [3, 2, 1]);
        assert_eq!(Fib { a: 0, b: 1 }.nth(10), Some(55));
    }

    #[test]
    fn playlist_iterates_both_ways() {
        let p = Playlist { songs: vec!["a".into(), "b".into()] };
        assert_eq!((&p).into_iter().count(), 2);
        assert_eq!(p.into_iter().collect::<Vec<_>>(), ["a", "b"]);
    }

    #[test]
    fn adapters_are_lazy() {
        assert_eq!(laziness(), ["adapter built, nothing ran yet", "pulled 10", "pulled 20"]);
    }

    #[test]
    fn consumer_results() {
        assert_eq!(consumers(), (14, Some("Lake Charles"), String::from("LBL")));
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_sum_odd_squares() {
        assert_eq!(sum_odd_squares(&[1, 2, 3]), 10);
        assert_eq!(sum_odd_squares(&[-3, 4]), 9);
        assert_eq!(sum_odd_squares(&[]), 0);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_collatz() {
        let seq: Vec<u64> = Collatz { next: Some(6) }.collect();
        assert_eq!(seq, [6, 3, 10, 5, 16, 8, 4, 2, 1]);
        assert_eq!(Collatz { next: Some(1) }.count(), 1);
        assert_eq!(Collatz { next: Some(27) }.count(), 112);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_parse_numbers() {
        assert_eq!(parse_numbers("3, 4, x, 10"), [3, 4, 10]);
        assert_eq!(parse_numbers(""), Vec::<i32>::new());
        assert_eq!(parse_numbers(" -1 ,2"), [-1, 2]);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_most_common() {
        assert_eq!(most_common("b a B"), Some(("b".to_string(), 2)));
        assert_eq!(most_common("x y"), Some(("x".to_string(), 1)));
        assert_eq!(most_common("   "), None);
    }
}
