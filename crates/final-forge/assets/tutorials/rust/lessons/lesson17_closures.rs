// Lesson 17: Closures: Fn, FnMut, FnOnce
//
// A closure is an anonymous function that can use variables from the scope
// where it is written:
//
//     let factor = 3;
//     let triple = |x| x * factor;    // `factor` is captured
//     triple(5) == 15
//
// Syntax: parameters between pipes, then an expression (or a `{ block }`).
// Types are usually inferred; you can write them: `|x: i32| -> i32 { x + 1 }`.
//
// What makes Rust closures different from JavaScript or Python lambdas is
// that the compiler decides HOW each variable is captured and tracks it with
// the borrow checker:
//
//   * by shared reference  (&T)      if the body only reads it
//   * by mutable reference (&mut T)  if the body modifies it
//   * by value (move)                if the body consumes it, or if you
//                                    write `move` in front of the closure
//
// The compiler picks the least powerful capture that works.  Each closure has
// its own unique, unnameable type (like a struct holding the captures), and
// that type implements one or more of three traits:
//
//   FnOnce  can be called at least once.  Every closure implements it.  A
//           closure that MOVES a captured value out (gives it away) is ONLY
//           FnOnce: after the first call the value is gone.
//   FnMut   can be called many times and may mutate its captures.  Calling
//           it needs `&mut` access to the closure.
//   Fn      can be called many times, even concurrently, through `&`.  It
//           only reads its captures (or captures nothing).
//
// Every Fn is also FnMut, and every FnMut is also FnOnce.  So when you
// ACCEPT a closure, ask for the weakest trait you need (FnOnce if you call it
// once, FnMut if you call it repeatedly, Fn if you need to share it): that
// accepts the most closures.
//
// Note: `move` decides how variables are CAPTURED; the traits describe what
// the body DOES with them.  A `move` closure that only reads its captures is
// still `Fn`.

// ---------------------------------------------------------------------------
// Capturing
// ---------------------------------------------------------------------------

fn capture_modes() -> (i32, Vec<String>) {
    // By reference: `greeting` is still usable afterwards.
    let greeting = String::from("hello");
    let greet = |name: &str| format!("{greeting}, {name}");
    println!("{}", greet("Ferris"));
    println!("still mine: {greeting}");

    // By mutable reference: while `inc` exists, nobody else may touch
    // `counter` (it is mutably borrowed).  The closure must be `mut` too.
    let mut counter = 0;
    let mut inc = || counter += 1;
    inc();
    inc();
    // println!("{counter}"); // here would be an error if `inc` were used later
    println!("counter after two calls: {counter}"); // fine: `inc` is done

    // By value: `consume` moves `names` INTO the closure and then out again
    // when called (`names` is returned), so the closure is only FnOnce.
    let names = vec![String::from("Ada"), String::from("Grace")];
    let consume = move || {
        let mut n = names; // takes ownership of the captured Vec
        n.push(String::from("Barbara"));
        n
    };
    // println!("{names:?}"); // error: `names` was moved into the closure
    let names = consume();
    // consume();            // error: closure cannot be called twice
    println!("moved and returned: {names:?}");
    (counter, names)
}

// `move` is essential when the closure must outlive the current scope, e.g.
// when returning it or sending it to a thread (lesson 24).  Without `move`,
// the closure below would borrow `prefix`, which dies when the function
// returns: a dangling reference the compiler rejects.
fn make_prefixer(prefix: String) -> impl Fn(&str) -> String {
    move |s| format!("{prefix}{s}")
}

// ---------------------------------------------------------------------------
// Accepting closures: generics with Fn bounds
// ---------------------------------------------------------------------------

// `F: Fn(i32) -> i32` reads "F is some type callable with an i32, returning
// an i32".  The function is generic, so each closure gets its own compiled
// copy and the call can be inlined: zero overhead.
fn apply_twice<F: Fn(i32) -> i32>(f: F, x: i32) -> i32 {
    f(f(x))
}

// FnMut: we call it several times and it may change its state.
fn repeat_call<F>(times: usize, mut f: F)
where
    F: FnMut(usize),
{
    for i in 0..times {
        f(i);
    }
}

// FnOnce: called exactly once, so it may consume what it captured.  This is
// how `Option::map`, `unwrap_or_else` and `thread::spawn` take closures.
fn run_once<F: FnOnce() -> String>(f: F) -> String {
    f()
}

// `impl Trait` in argument position is shorthand for the same generic:
fn describe(f: impl Fn(i32) -> bool) -> String {
    let yes: Vec<i32> = (1..=10).filter(|&x| f(x)).collect();
    format!("{yes:?}")
}

// ---------------------------------------------------------------------------
// Returning closures and storing them
// ---------------------------------------------------------------------------

// `impl Fn` in return position: one concrete (hidden) closure type, no heap
// allocation.  But every return path must produce the SAME type, and two
// different closures are always two different types...
fn make_adder(n: i32) -> impl Fn(i32) -> i32 {
    move |x| x + n
}

// ...so to return one of several closures, box them: `Box<dyn Fn>` is a
// "trait object" (lesson 19): a heap pointer plus a table of functions.
// One small allocation and an indirect call, in exchange for flexibility.
fn make_op(name: &str) -> Box<dyn Fn(i32, i32) -> i32> {
    match name {
        "add" => Box::new(|a, b| a + b),
        "mul" => Box::new(|a, b| a * b),
        _ => Box::new(|_, _| 0),
    }
}

// A struct that stores a callback.  A generic parameter works when all
// stored callbacks have one type; `Box<dyn FnMut>` lets a Vec hold many
// different closures.
struct Button {
    label: String,
    on_click: Vec<Box<dyn FnMut() -> String>>,
}

impl Button {
    fn click(&mut self) -> Vec<String> {
        self.on_click.iter_mut().map(|handler| handler()).collect()
    }
}

// ---------------------------------------------------------------------------
// Function pointers
// ---------------------------------------------------------------------------

// Plain functions can be passed wherever a closure is expected.  Their type
// `fn(i32) -> i32` (lowercase `fn`) is a function POINTER: a concrete type,
// one word in size.  Closures that capture nothing coerce to fn pointers too.
fn double(x: i32) -> i32 {
    x * 2
}

fn table(ops: &[(&str, fn(i32) -> i32)], x: i32) -> Vec<String> {
    ops.iter().map(|(name, f)| format!("{name}({x}) = {}", f(x))).collect()
}

// ---------------------------------------------------------------------------
// Async closures
// ---------------------------------------------------------------------------
// Since Rust 1.85 there are async closures, `async |x| { ... }`, with their
// own traits `AsyncFn`, `AsyncFnMut` and `AsyncFnOnce`.  Calling one returns
// a future that can borrow from the closure's captures.  Lesson 25 runs one
// on a tiny executor.

fn main() {
    println!("== Capture modes ==");
    capture_modes();

    println!("\n== move closures that outlive their scope ==");
    let shout = make_prefixer(String::from(">> "));
    println!("{}", shout("hi"));

    println!("\n== Accepting closures: Fn, FnMut, FnOnce ==");
    let offset = 10;
    println!("apply_twice(+offset, 1) = {}", apply_twice(|x| x + offset, 1));
    println!("apply_twice(double, 3)  = {}", apply_twice(double, 3)); // a fn works too

    let mut log = Vec::new();
    repeat_call(3, |i| log.push(format!("call {i}")));
    println!("FnMut collected: {log:?}");

    let owned = String::from("moved into the closure");
    println!("FnOnce: {}", run_once(move || owned)); // gives `owned` away
    println!("even numbers: {}", describe(|x| x % 2 == 0));

    println!("\n== Returning closures ==");
    let add5 = make_adder(5);
    println!("add5(1) = {}", add5(1));
    for name in ["add", "mul", "nope"] {
        println!("{name}(6, 7) = {}", make_op(name)(6, 7));
    }

    println!("\n== Storing closures ==");
    let mut clicks = 0;
    let mut button = Button {
        label: String::from("OK"),
        on_click: vec![
            Box::new(move || {
                clicks += 1; // `move` copied `clicks` (i32 is Copy) into the closure
                format!("clicked {clicks} time(s)")
            }),
            Box::new(|| String::from("beep")),
        ],
    };
    button.click();
    let results = button.click(); // second click
    println!("button {}: {results:?}", button.label);

    println!("\n== Function pointers ==");
    let ops: [(&str, fn(i32) -> i32); 3] =
        [("double", double), ("negate", |x| -x), ("square", |x| x * x)];
    for line in table(&ops, 4) {
        println!("{line}");
    }
    // Methods and constructors are functions too:
    let lens: Vec<usize> = ["a", "bcd"].iter().map(|s| str::len(s)).collect();
    let wrapped: Vec<Option<i32>> = vec![1, 2].into_iter().map(Some).collect();
    println!("str::len -> {lens:?}, Some as a function -> {wrapped:?}");
}

// ---------------------------------------------------------------------------
// Exercises
// ---------------------------------------------------------------------------
// The `allow` silences warnings about the unused parameters of the stubs.
mod exercises {
    #![allow(dead_code, unused_variables)]

    // TODO 1: return a closure that multiplies its argument by `factor`.
    // make_multiplier(3)(4) == 12.
    // Hint: `move |x| ...` so the closure owns its copy of `factor`.
    pub fn make_multiplier(factor: i32) -> impl Fn(i32) -> i32 {
        // The stub returns a closure whose body is not written yet.
        |x| todo!("multiply x by factor")
    }

    // TODO 2: compose two functions: the result applies `f` first, then `g`.
    // compose(|x| x + 1, |x| x * 10)(2) == 30.
    // Hint: the returned closure must own both: `move |x| g(f(x))`.
    pub fn compose<F, G>(f: F, g: G) -> impl Fn(i32) -> i32
    where
        F: Fn(i32) -> i32,
        G: Fn(i32) -> i32,
    {
        |x| todo!("apply f, then g")
    }

    // TODO 3: return a counter: a closure that returns 1 on its first call,
    // 2 on the second, and so on.  Which trait must it implement?
    // Hint: capture a `let mut count = 0;` with `move`, return `impl FnMut() -> u32`.
    pub fn make_counter() -> impl FnMut() -> u32 {
        || todo!("count the calls")
    }

    // TODO 4: call `f` on every element and return how many calls returned
    // true.  `f` may keep state, so accept the most general repeatable kind.
    // count_where(&[1, 2, 3, 4], |x| x % 2 == 0) == 2.
    // Hint: which bound lets you call `f` many times AND mutate its state?
    pub fn count_where<F: FnMut(i32) -> bool>(v: &[i32], f: F) -> usize {
        todo!("call f for each element")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn captures_work() {
        let (counter, names) = capture_modes();
        assert_eq!(counter, 2);
        assert_eq!(names, ["Ada", "Grace", "Barbara"]);
    }

    #[test]
    fn generic_closure_parameters() {
        assert_eq!(apply_twice(|x| x * 3, 2), 18);
        let mut seen = 0;
        repeat_call(4, |_| seen += 1);
        assert_eq!(seen, 4);
        assert_eq!(run_once(|| String::from("x")), "x");
    }

    #[test]
    fn returned_closures() {
        assert_eq!(make_adder(2)(40), 42);
        assert_eq!(make_op("mul")(6, 7), 42);
        assert_eq!(make_prefixer("a".into())("b"), "ab");
    }

    #[test]
    fn fn_pointers() {
        let ops: [(&str, fn(i32) -> i32); 1] = [("double", double)];
        assert_eq!(table(&ops, 5), ["double(5) = 10"]);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_make_multiplier() {
        let triple = make_multiplier(3);
        assert_eq!(triple(4), 12);
        assert_eq!(triple(-2), -6);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_compose() {
        assert_eq!(compose(|x| x + 1, |x| x * 10)(2), 30);
        assert_eq!(compose(|x| x * 10, |x| x + 1)(2), 21);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_make_counter() {
        let mut a = make_counter();
        let mut b = make_counter();
        assert_eq!((a(), a(), a()), (1, 2, 3));
        assert_eq!(b(), 1); // each counter has its own state
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_count_where() {
        assert_eq!(count_where(&[1, 2, 3, 4], |x| x % 2 == 0), 2);
        let mut calls = 0;
        let n = count_where(&[5, 6, 7], |x| {
            calls += 1;
            x > 5
        });
        assert_eq!((n, calls), (2, 3));
    }
}
