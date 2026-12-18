//! # Lesson 07: References and borrowing
//!
//! Moving a value into every function that looks at it would be clumsy.
//! Instead you **borrow** it: `&value` creates a *shared reference* that
//! lets someone read the value without owning it, and `&mut value` creates
//! a *mutable reference* that lets someone change it. References are
//! pointers under the hood, but the compiler guarantees they are always
//! valid.
//!
//! The borrowing rules, checked at compile time by the **borrow checker**:
//!
//! 1. At any moment you can have EITHER any number of shared references
//!    `&T`, OR exactly one mutable reference `&mut T`, but not both.
//!    ("Many readers or one writer.")
//! 2. A reference must never outlive the value it points to.
//!
//! Rule 1 rules out data races and a whole family of single-threaded bugs,
//! like modifying a vector while iterating over it (iterator invalidation in
//! C++, ConcurrentModificationException in Java). Rule 2 makes dangling
//! pointers impossible.
//!
//! **Non-lexical lifetimes (NLL):** a borrow lasts until the reference's
//! *last use*, not until the end of the block. So you can take `&v`, use it,
//! and then take `&mut v` a few lines later in the same block.
//!
//! **Reborrowing:** passing a `&mut T` to a function that takes `&mut T`
//! does not move your reference away; the compiler creates a temporary
//! reborrow `&mut *r`, and your `r` is usable again after the call.
//!
//! References are `Copy` (shared ones) and `&T` auto-dereferences for method
//! calls (`r.len()` works on a `&String`); use `*r` to reach the value
//! explicitly, for example to assign through a `&mut i32`.

// == Shared references ==

/// Borrows a string to compute its length; the caller keeps ownership.
/// `&str` would be even better here (lesson 08 explains why).
fn length(s: &String) -> usize {
    s.len()
}

/// Sums a vector it only reads.
fn total(values: &Vec<i32>) -> i32 {
    let mut sum = 0;
    for v in values {
        // `v` is a `&i32`; arithmetic on references works through the
        // standard impls, or write `*v` explicitly.
        sum += *v;
    }
    sum
}

fn shared() {
    println!("== Shared references ==");
    let s = String::from("borrowed, not moved");
    let len = length(&s);
    println!("length(&s) = {len}, and s is still here: {s}");

    // Many shared references at once are fine.
    let r1 = &s;
    let r2 = &s;
    println!("r1 = {r1}, r2 = {r2}");

    let numbers = vec![1, 2, 3, 4];
    println!("total(&numbers) = {}", total(&numbers));
    println!("numbers still usable: {numbers:?}");
}

// == Mutable references ==

/// Changes the caller's string in place through a mutable reference.
fn shout(s: &mut String) {
    s.make_ascii_uppercase();
    s.push('!');
}

/// Assigning through a `&mut i32` needs an explicit dereference.
fn increment(counter: &mut i32) {
    *counter += 1;
}

/// Swaps the values behind two mutable references.
fn swap_values(a: &mut i32, b: &mut i32) {
    let tmp = *a;
    *a = *b;
    *b = tmp;
    // The standard library has this as std::mem::swap(a, b).
}

fn mutable() {
    println!("== Mutable references ==");
    let mut s = String::from("hello");
    shout(&mut s);
    println!("after shout: {s}");

    let mut count = 0;
    increment(&mut count);
    increment(&mut count);
    println!("count = {count}");

    let (mut x, mut y) = (1, 2);
    swap_values(&mut x, &mut y);
    println!("after swap: x = {x}, y = {y}");

    // Two mutable borrows of the same value at once are rejected:
    // let a = &mut s;
    // let b = &mut s; // error[E0499]: cannot borrow `s` as mutable more than once
    // println!("{a}{b}");

    // But mutable borrows of DIFFERENT fields or slice halves are fine, the
    // checker tracks them separately (more on split_at_mut in lesson 08).
    let mut pair = (String::from("left"), String::from("right"));
    let left = &mut pair.0;
    let right = &mut pair.1;
    left.push('<');
    right.push('>');
    println!("pair = {pair:?}");
}

// == Non-lexical lifetimes ==

fn nll() {
    println!("== Non-lexical lifetimes ==");
    let mut scores = vec![10, 20, 30];
    let first = &scores[0]; // shared borrow starts
    println!("first = {first}"); // ...and ends here, at its last use
    scores.push(40); // so a mutable borrow is fine now
    println!("scores = {scores:?}");

    // If `first` were used AFTER the push, the code would not compile:
    // pushing may reallocate the vector and leave `first` dangling. That is
    // exactly the bug the rules exist to catch:
    // let first = &scores[0];
    // scores.push(50);      // error[E0502]: cannot borrow as mutable
    // println!("{first}");  //   because it is also borrowed as immutable
}

// == Reborrowing ==

/// Appends `n` copies of `item` by calling `push_one` repeatedly with the
/// same `&mut Vec`.
fn push_many(v: &mut Vec<i32>, item: i32, n: usize) {
    for _ in 0..n {
        // `v` is not moved into `push_one`: the compiler passes `&mut *v`,
        // a shorter reborrow, and `v` is usable again on the next round.
        push_one(v, item);
    }
}

fn push_one(v: &mut Vec<i32>, item: i32) {
    v.push(item);
}

fn reborrowing() {
    println!("== Reborrowing ==");
    let mut v = Vec::new();
    let r = &mut v;
    push_many(r, 7, 3);
    push_one(r, 8); // r still usable after being reborrowed
    // A shared reborrow of a &mut: read through it, then write again.
    let view: &Vec<i32> = &*r;
    println!("view has {} items", view.len());
    r.push(9);
    println!("v = {v:?}");
}

// == Why dangling references cannot happen ==
//
// In C you can return a pointer to a local variable; the caller then reads
// freed stack memory. In Rust that does not compile:
//
//     fn dangle() -> &String {      // error[E0106]: missing lifetime specifier
//         let s = String::from("x");
//         &s                         // s is dropped at the end of dangle
//     }
//
// The fix is to return the owned value itself, so ownership moves to the
// caller. Lesson 22 explains lifetimes, the tool the compiler uses to check
// rule 2 across function boundaries.

fn no_dangle() -> String {
    String::from("returned by value, nothing dangles")
}

/// A reference may be returned when it points into an argument: the
/// compiler knows the result lives as long as the input.
fn longest_word(text: &str) -> &str {
    let mut best = "";
    for word in text.split_whitespace() {
        if word.len() > best.len() {
            best = word;
        }
    }
    best
}

fn dangling() {
    println!("== No dangling references ==");
    println!("{}", no_dangle());
    let text = String::from("the borrow checker is your friend");
    println!("longest word: {}", longest_word(&text));
}

fn main() {
    shared();
    mutable();
    nll();
    reborrowing();
    dangling();
}

// == Exercises ==
//
// Used only by the tests; the stubs ignore their parameters.
#[allow(dead_code, unused_variables)]
mod exercises {
    /// TODO: count how many numbers in `values` are greater than
    /// `threshold`, without taking ownership of the vector.
    /// `count_above(&vec![1, 5, 10], 4)` is 2.
    ///
    /// Hint: `for v in values` gives `&i32` items; compare `*v > threshold`.
    pub fn count_above(values: &Vec<i32>, threshold: i32) -> usize {
        todo!("loop over the borrowed vector")
    }

    /// TODO: double every number in the vector in place.
    /// `[1, 2, 3]` becomes `[2, 4, 6]`.
    ///
    /// Hint: `for v in values.iter_mut() { *v *= 2; }` (or `for v in values`
    /// directly, since `values` is a `&mut Vec`).
    pub fn double_all(values: &mut Vec<i32>) {
        todo!("modify through the mutable reference")
    }

    /// TODO: make sure `log` ends with `entry`: push `entry` onto `log`
    /// unless the last element is already equal to it. Return `true` if you
    /// pushed. Use a shared borrow to look at the last element first, then
    /// the mutable borrow to push (NLL makes this work).
    ///
    /// Hint: `if log.last() == Some(&entry.to_string()) { return false; }`
    /// or compare with `log.last().map(|s| s.as_str()) == Some(entry)`.
    pub fn push_unless_repeat(log: &mut Vec<String>, entry: &str) -> bool {
        todo!("check the last element, then push")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn shared_borrows_keep_ownership() {
        let s = String::from("abc");
        assert_eq!(length(&s), 3);
        assert_eq!(s, "abc");
        assert_eq!(total(&vec![1, 2, 3]), 6);
    }

    #[test]
    fn mutable_borrows_change_the_original() {
        let mut s = String::from("hi");
        shout(&mut s);
        assert_eq!(s, "HI!");
        let (mut a, mut b) = (1, 2);
        swap_values(&mut a, &mut b);
        assert_eq!((a, b), (2, 1));
        let mut c = 41;
        increment(&mut c);
        assert_eq!(c, 42);
    }

    #[test]
    fn reborrow_and_return_references() {
        let mut v = Vec::new();
        push_many(&mut v, 1, 2);
        assert_eq!(v, [1, 1]);
        assert_eq!(longest_word("a bbb cc"), "bbb");
        assert_eq!(longest_word(""), "");
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_count_above() {
        let v = vec![1, 5, 10];
        assert_eq!(count_above(&v, 4), 2);
        assert_eq!(count_above(&v, 10), 0);
        assert_eq!(v.len(), 3);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_double_all() {
        let mut v = vec![1, 2, 3];
        double_all(&mut v);
        assert_eq!(v, [2, 4, 6]);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_push_unless_repeat() {
        let mut log = Vec::new();
        assert!(push_unless_repeat(&mut log, "a"));
        assert!(!push_unless_repeat(&mut log, "a"));
        assert!(push_unless_repeat(&mut log, "b"));
        assert!(push_unless_repeat(&mut log, "a"));
        assert_eq!(log, ["a", "b", "a"]);
    }
}
