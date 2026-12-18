//! # Lesson 06: Ownership, moves, copies and drop
//!
//! Ownership is the idea that makes Rust different. It replaces both the
//! garbage collector of Java/Python/Go and the manual `free` of C, with
//! three rules the compiler checks:
//!
//! 1. Every value has exactly one **owner** (a variable, a struct field, a
//!    vector slot...).
//! 2. When the owner goes out of scope, the value is **dropped**: its
//!    destructor runs and its memory (heap buffers, file handles, locks) is
//!    released, deterministically, at a point you can see in the code.
//! 3. Assigning or passing a value **moves** ownership to the new place. The
//!    old variable can no longer be used, so nothing is ever freed twice and
//!    nothing is used after it was freed.
//!
//! Types whose values are just plain bits (integers, floats, bool, char,
//! shared references, and tuples/arrays of those) implement the `Copy`
//! trait: assigning them copies the bits and the original stays usable.
//! Everything that owns a resource, such as `String` (which owns a heap
//! buffer) or `Vec<T>`, is *moved* instead, and you call `.clone()` when you
//! really want a second, independent copy. Cloning is explicit on purpose:
//! a deep copy can be expensive, so you should see it in the code.
//!
//! Why not copy the `String` on assignment like C++ does? Because then every
//! assignment might allocate. Why not share it like Java? Because then
//! someone must track when the last user is done (a GC). Moves give you the
//! cheap pointer copy *and* a single owner who frees it.

// == Moves ==

fn moves() {
    println!("== Moves ==");
    let s1 = String::from("hello");
    // A String is three words on the stack (pointer, length, capacity) plus
    // a heap buffer. `let s2 = s1;` copies the three words and makes s2 the
    // owner; s1 is now "moved from" and unusable.
    let s2 = s1;
    // println!("{s1}"); // error[E0382]: borrow of moved value: `s1`
    println!("s2 = {s2}");

    // A moved-from variable can be given a new value and used again.
    let mut s3 = s2;
    println!("s3 = {s3}");
    s3.push_str(", world");
    println!("s3 after push_str = {s3}");

    // Moves also happen when a value goes into a collection or a struct.
    let name = String::from("Ferris");
    let names = vec![name]; // `name` moved into the vector
    println!("names = {names:?}");
}

// == Copy and Clone ==

fn copy_and_clone() {
    println!("== Copy and Clone ==");
    let a = 42; // i32 is Copy
    let b = a; // copies the bits; `a` stays valid
    println!("a = {a}, b = {b}");

    let point = (1.5, -2.0); // a tuple of Copy types is Copy
    let other = point;
    println!("point = {point:?}, other = {other:?}");

    let original = vec![1, 2, 3];
    let mut copy = original.clone(); // a deep, independent copy
    copy.push(4);
    println!("original = {original:?}, clone = {copy:?}");
}

// == Ownership through function calls ==
//
// Passing a value to a function moves it into the parameter (or copies it,
// for Copy types). Returning a value moves it out to the caller. Lesson 07
// shows the usual alternative: lend the value with a reference instead.

/// Takes ownership of `s`; `s` is dropped when this function ends.
fn consume(s: String) -> usize {
    s.len()
} // <- s is dropped here, its buffer is freed

/// Takes ownership and gives it back, modified.
fn exclaim(mut s: String) -> String {
    s.push('!');
    s
}

/// Creates a value and moves it out to the caller.
fn make_greeting(name: &str) -> String {
    format!("Hi, {name}")
}

fn function_calls() {
    println!("== Ownership through function calls ==");
    let s = String::from("moved into a function");
    let len = consume(s);
    // println!("{s}"); // error: s was moved into consume
    println!("consume returned {len}");

    let s = exclaim(String::from("wow"));
    println!("exclaim returned {s}");

    let g = make_greeting("Ada");
    println!("make_greeting returned {g}");

    let n = 7;
    let doubled = double(n); // i32 is Copy: n is still usable
    println!("double({n}) = {doubled}");
}

fn double(x: i32) -> i32 {
    x * 2
}

// == Drop and drop order ==
//
// The `Drop` trait lets a type run code when it is destroyed, like a C++
// destructor. You never call `drop` methods yourself; the compiler inserts
// the calls. Rules worth knowing:
//
// * Local variables are dropped at the end of their scope in REVERSE order
//   of declaration (last created, first destroyed), so later values may
//   safely refer to earlier ones while being destroyed.
// * Struct fields are dropped in declaration order, after the struct's own
//   `drop`; vector items in index order.
// * `std::mem::drop(value)` (in the prelude as `drop`) ends a value's life
//   early: it simply takes ownership and lets the value go out of scope.
// * A moved-from variable is not dropped again: the new owner drops it.
//
// This pattern of tying a resource to a value's lifetime is called RAII.
// Files close, locks unlock and sockets disconnect without any `finally`.

/// A value that records its own destruction in a shared log, so the drop
/// order can be printed and tested. (`RefCell` is lesson 23; here it simply
/// lets several values append to one log.)
struct Noisy<'a> {
    name: &'static str,
    log: &'a std::cell::RefCell<Vec<String>>,
}

impl Drop for Noisy<'_> {
    fn drop(&mut self) {
        self.log.borrow_mut().push(format!("drop {}", self.name));
    }
}

/// Creates some `Noisy` values in nested scopes and returns the order in
/// which they were dropped.
fn drop_order() -> Vec<String> {
    let log = std::cell::RefCell::new(Vec::new());
    {
        let _first = Noisy { name: "first", log: &log };
        let _second = Noisy { name: "second", log: &log };
        {
            let _inner = Noisy { name: "inner", log: &log };
            log.borrow_mut().push("end of inner scope".to_string());
        }
        let early = Noisy { name: "early", log: &log };
        drop(early); // dropped right now, not at the end of the scope
        let moved = Noisy { name: "moved", log: &log };
        take_noisy(moved); // dropped inside take_noisy
        log.borrow_mut().push("end of outer scope".to_string());
    }
    log.into_inner()
}

fn take_noisy(n: Noisy<'_>) {
    n.log.borrow_mut().push(format!("take_noisy got {}", n.name));
}

fn drops() {
    println!("== Drop order ==");
    for line in drop_order() {
        println!("  {line}");
    }
}

fn main() {
    moves();
    copy_and_clone();
    function_calls();
    drops();
}

// == Exercises ==
//
// Used only by the tests; the stubs ignore their parameters.
#[allow(dead_code, unused_variables)]
mod exercises {
    /// TODO: take ownership of `words`, append the word `"end"` to it and
    /// give the vector back. `append_end(vec!["a".to_string()])` returns
    /// `["a", "end"]`.
    ///
    /// Hint: the parameter must be declared `mut words` to push into it.
    /// You may change the signature to `mut words: Vec<String>`.
    pub fn append_end(words: Vec<String>) -> Vec<String> {
        todo!("push and return")
    }

    /// TODO: return a pair of two independent Strings: the first is `s`
    /// unchanged, the second is `s` in upper case. The caller passes `s` by
    /// value, so you own it.
    /// `original_and_upper("abc".into())` is `("abc", "ABC")`.
    ///
    /// Hint: `s.to_uppercase()` creates a new String; build the upper one
    /// before moving `s` into the tuple.
    pub fn original_and_upper(s: String) -> (String, String) {
        todo!("make the second string, then return both")
    }

    /// TODO: implement `Drop` for `Counter` (below) so that dropping a
    /// Counter adds 1 to the shared `drops` cell. Then this function should
    /// create `n` Counters inside a loop body (each dropped at the end of its
    /// iteration) and return how many drops were counted.
    /// `count_drops(3)` is 3.
    ///
    /// Hint: `impl Drop for Counter<'_> { fn drop(&mut self) { ... } }` and
    /// `self.drops.set(self.drops.get() + 1)`.
    pub fn count_drops(n: u32) -> u32 {
        let drops = std::cell::Cell::new(0);
        for _ in 0..n {
            let _c = Counter { drops: &drops };
        }
        todo!("implement Drop for Counter, then return drops.get()")
    }

    pub struct Counter<'a> {
        pub drops: &'a std::cell::Cell<u32>,
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn functions_move_and_return() {
        assert_eq!(consume(String::from("abc")), 3);
        assert_eq!(exclaim(String::from("hey")), "hey!");
        assert_eq!(make_greeting("Bo"), "Hi, Bo");
    }

    #[test]
    fn clone_is_independent() {
        let a = vec![1, 2];
        let mut b = a.clone();
        b.push(3);
        assert_eq!(a, [1, 2]);
        assert_eq!(b, [1, 2, 3]);
    }

    #[test]
    fn drops_happen_in_reverse_order() {
        assert_eq!(
            drop_order(),
            [
                "end of inner scope",
                "drop inner",
                "drop early",
                "take_noisy got moved",
                "drop moved",
                "end of outer scope",
                "drop second",
                "drop first",
            ]
        );
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_append_end() {
        assert_eq!(append_end(vec!["a".to_string()]), ["a", "end"]);
        assert_eq!(append_end(Vec::new()), ["end"]);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_original_and_upper() {
        let (a, b) = original_and_upper("abc".to_string());
        assert_eq!(a, "abc");
        assert_eq!(b, "ABC");
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_count_drops() {
        assert_eq!(count_drops(0), 0);
        assert_eq!(count_drops(3), 3);
    }
}
