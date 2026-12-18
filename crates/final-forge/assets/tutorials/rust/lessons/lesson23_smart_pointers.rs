// Lesson 23: Smart pointers and interior mutability: Box, Rc, Weak, RefCell,
// Cell
//
// A smart pointer is a struct that acts like a reference (you can `*` it and
// call methods through it, thanks to the `Deref` trait) but also OWNS
// something and does extra work, usually freeing memory in `Drop`.  You have
// used two already: `String` and `Vec<T>` own heap buffers.
//
//   Box<T>         one owner, value on the heap.  Recursive types, trait
//                  objects, moving big values cheaply.
//   Rc<T>          SHARED ownership (reference counted), single thread.
//                  The value is freed when the last Rc goes away.
//   Arc<T>         the same, with atomic counts, for threads (lesson 24).
//   Weak<T>        a non-owning handle to an Rc value; does not keep it
//                  alive; breaks reference cycles.
//   Cell<T>        mutate a Copy value through a shared reference.
//   RefCell<T>     borrow mutably through a shared reference, with the
//                  borrow rules checked at RUN time instead of compile time.
//   Cow<'a, T>     "clone on write": borrowed until you need to modify.
//   OnceCell / OnceLock / LazyLock   initialize once, read many times.
//
// "Interior mutability" is the idea behind Cell and RefCell: normally `&T`
// means "read only", but these types allow controlled mutation through `&T`.
// You trade a compile-time guarantee for a run-time check (RefCell panics if
// you break the rules), so reach for them only when the borrow checker
// cannot see that your design is safe, e.g. shared graphs, caches, mocks.

use std::borrow::Cow;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::rc::{Rc, Weak};
use std::sync::{LazyLock, OnceLock};

// ---------------------------------------------------------------------------
// Box: recursive types and trait objects
// ---------------------------------------------------------------------------

// A recursive enum needs indirection: `Cons(i32, List)` would have infinite
// size.  `Box<List>` is one pointer wide, so the size is known.
#[derive(Debug)]
enum List {
    Cons(i32, Box<List>),
    Nil,
}

use List::{Cons, Nil};

impl List {
    fn sum(&self) -> i32 {
        match self {
            Cons(v, rest) => v + rest.sum(),
            Nil => 0,
        }
    }
}

trait Speak {
    fn speak(&self) -> String;
}
struct Cat;
struct Cow2; // (named Cow2 to avoid clashing with std::borrow::Cow)
impl Speak for Cat {
    fn speak(&self) -> String {
        "meow".into()
    }
}
impl Speak for Cow2 {
    fn speak(&self) -> String {
        "moo".into()
    }
}

// ---------------------------------------------------------------------------
// Deref, DerefMut and deref coercion
// ---------------------------------------------------------------------------

// A wrapper that behaves like the Vec inside it.
struct Logged<T> {
    inner: Vec<T>,
    reads: Cell<usize>, // counts reads, even through &self (Cell, see below)
}

impl<T> Deref for Logged<T> {
    type Target = Vec<T>;
    fn deref(&self) -> &Vec<T> {
        self.reads.set(self.reads.get() + 1);
        &self.inner
    }
}

impl<T> DerefMut for Logged<T> {
    fn deref_mut(&mut self) -> &mut Vec<T> {
        &mut self.inner
    }
}

// Deref COERCION: where a `&Target` is expected, a `&Wrapper` is converted
// automatically, repeatedly if needed: &Box<String> -> &String -> &str.
fn count_chars(s: &str) -> usize {
    s.chars().count()
}

// ---------------------------------------------------------------------------
// Drop
// ---------------------------------------------------------------------------

// `Drop::drop` runs automatically when a value goes out of scope (RAII, as
// in C++ destructors).  Values are dropped in reverse order of creation.
// You cannot call `x.drop()` yourself; use `drop(x)` to end it early.
struct Noisy {
    name: &'static str,
    log: Rc<RefCell<Vec<String>>>,
}

impl Drop for Noisy {
    fn drop(&mut self) {
        self.log.borrow_mut().push(format!("drop {}", self.name));
    }
}

fn drop_order() -> Vec<String> {
    let log = Rc::new(RefCell::new(Vec::new()));
    {
        let _a = Noisy { name: "a", log: Rc::clone(&log) };
        let b = Noisy { name: "b", log: Rc::clone(&log) };
        let _c = Noisy { name: "c", log: Rc::clone(&log) };
        drop(b); // early
        log.borrow_mut().push("end of scope".into());
    } // _c, then _a
    let result = log.borrow().clone();
    result
}

// ---------------------------------------------------------------------------
// Rc and Weak: a tree with parent pointers
// ---------------------------------------------------------------------------

// Children are owned by their parent (Rc); the parent pointer is Weak so the
// parent and child do not keep each other alive forever (a cycle of Rcs
// would leak: the counts would never reach zero).
#[derive(Debug)]
struct Node {
    name: String,
    parent: RefCell<Weak<Node>>,
    children: RefCell<Vec<Rc<Node>>>,
}

impl Node {
    fn new(name: &str) -> Rc<Node> {
        Rc::new(Node { name: name.into(), parent: RefCell::new(Weak::new()), children: RefCell::new(vec![]) })
    }

    fn add_child(parent: &Rc<Node>, child: Rc<Node>) {
        *child.parent.borrow_mut() = Rc::downgrade(parent);
        parent.children.borrow_mut().push(child);
    }

    /// Walks up the Weak parent pointers: "root/dir/file".
    fn path(&self) -> String {
        match self.parent.borrow().upgrade() {
            Some(p) => format!("{}/{}", p.path(), self.name),
            None => self.name.clone(),
        }
    }
}

fn rc_counts() -> (usize, usize, bool) {
    let shared = Rc::new(String::from("config"));
    let a = Rc::clone(&shared); // cheap: bumps a counter, no deep copy
    let b = Rc::clone(&shared);
    println!("strong count with 3 owners: {}", Rc::strong_count(&shared));
    drop(a);
    drop(b);
    let after = Rc::strong_count(&shared);
    let weak = Rc::downgrade(&shared);
    let weak_count = Rc::weak_count(&shared);
    println!("after dropping two: {after}; weak count {weak_count}");
    drop(shared);
    let gone = weak.upgrade().is_none(); // the value was freed
    println!("upgrade after last strong owner dropped: {:?}", weak.upgrade());
    (after, weak_count, gone)
}

// ---------------------------------------------------------------------------
// Cell and RefCell
// ---------------------------------------------------------------------------

fn cell_and_refcell() -> (u32, Vec<String>, bool) {
    // Cell<T>: get/set (copies values in and out); no references handed out,
    // so it can never be misused.  Great for counters and flags.
    let hits = Cell::new(0);
    let bump = || hits.set(hits.get() + 1); // only a shared borrow of `hits`
    bump();
    bump();
    println!("Cell counter: {}", hits.get());

    // RefCell<T>: `borrow()` gives a Ref (like &T), `borrow_mut()` a RefMut
    // (like &mut T).  Same rules as references: many readers OR one writer.
    // Breaking them panics at run time ("already borrowed").
    let names = RefCell::new(vec![String::from("ada")]);
    names.borrow_mut().push(String::from("grace"));
    {
        let reader = names.borrow();
        // `try_borrow_mut` reports the conflict instead of panicking:
        let conflict = names.try_borrow_mut().is_err();
        println!("reading {} names; borrow_mut while reading fails: {conflict}", reader.len());
    } // `reader` dropped: the borrow ends
    let ok_now = names.try_borrow_mut().is_ok();
    println!("after the reader is gone: try_borrow_mut ok = {ok_now}");
    (hits.get(), names.into_inner(), ok_now)
}

// Rc<RefCell<T>>: shared AND mutable.  The classic single-threaded pattern
// for shared state (in threads: Arc<Mutex<T>>).
#[derive(Debug, Default)]
struct Account {
    balance: i64,
}

fn shared_account() -> i64 {
    let account = Rc::new(RefCell::new(Account::default()));
    let alice = Rc::clone(&account);
    let bob = Rc::clone(&account);
    alice.borrow_mut().balance += 100;
    bob.borrow_mut().balance -= 30;
    let balance = account.borrow().balance;
    println!("shared balance seen by everyone: {balance}");
    balance
}

// ---------------------------------------------------------------------------
// Cow: clone on write
// ---------------------------------------------------------------------------

// Returns the input unchanged (borrowed, no allocation) when there is
// nothing to escape, and an owned String only when it had to change.
fn escape_html(s: &str) -> Cow<'_, str> {
    if s.contains(['<', '>', '&']) {
        Cow::Owned(s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"))
    } else {
        Cow::Borrowed(s)
    }
}

// ---------------------------------------------------------------------------
// OnceCell, OnceLock, LazyLock
// ---------------------------------------------------------------------------

// LazyLock: a global computed on first use, thread-safe.  (Before Rust 1.80
// people used the `lazy_static` or `once_cell` crates for this.)
static SQUARES: LazyLock<HashMap<u32, u32>> = LazyLock::new(|| (1..=10).map(|n| (n, n * n)).collect());

// OnceLock: a global set once, at a moment you choose.
static APP_NAME: OnceLock<String> = OnceLock::new();

struct Report {
    data: Vec<u32>,
    total: OnceCell<u32>, // computed lazily, cached (single thread)
}

impl Report {
    fn total(&self) -> u32 {
        *self.total.get_or_init(|| {
            println!("  (computing total once)");
            self.data.iter().sum()
        })
    }
}

fn main() {
    println!("== Box ==");
    let list = Cons(1, Box::new(Cons(2, Box::new(Cons(3, Box::new(Nil))))));
    println!("{list:?} sums to {}", list.sum());
    let animals: Vec<Box<dyn Speak>> = vec![Box::new(Cat), Box::new(Cow2)];
    let sounds: Vec<String> = animals.iter().map(|a| a.speak()).collect();
    println!("Box<dyn Speak>: {sounds:?}");
    let big = Box::new([0u8; 4096]); // moving `big` copies one pointer, not 4 KB
    println!("boxed array of {} bytes, the Box itself is {} bytes", big.len(), size_of_val(&big));

    println!("\n== Deref and DerefMut ==");
    let mut logged = Logged { inner: vec![1, 2], reads: Cell::new(0) };
    logged.push(3); // DerefMut: Vec::push through the wrapper
    println!("len {} first {:?} (reads counted: {})", logged.len(), logged.first(), logged.reads.get());
    let boxed = Box::new(String::from("héllo"));
    println!("deref coercion &Box<String> -> &str: {} chars", count_chars(&boxed));

    println!("\n== Drop ==");
    println!("{:?}", drop_order());

    println!("\n== Rc and Weak ==");
    rc_counts();
    let root = Node::new("root");
    let dir = Node::new("src");
    let file = Node::new("main.rs");
    Node::add_child(&root, Rc::clone(&dir));
    Node::add_child(&dir, Rc::clone(&file));
    println!("path via Weak parents: {}", file.path());
    println!("dir: strong {} (root's list + `dir`), weak {} (file's parent)", Rc::strong_count(&dir), Rc::weak_count(&dir));

    println!("\n== Cell and RefCell ==");
    cell_and_refcell();
    shared_account();

    println!("\n== Cow ==");
    for s in ["plain text", "a < b & c"] {
        let e = escape_html(s);
        let kind = if matches!(e, Cow::Borrowed(_)) { "borrowed" } else { "owned" };
        println!("{s:?} -> {e:?} ({kind})");
    }

    println!("\n== OnceCell, OnceLock, LazyLock ==");
    println!("SQUARES[7] = {:?}", SQUARES.get(&7));
    APP_NAME.set("Rust Tour".to_string()).ok();
    let second = APP_NAME.set("again".to_string()).is_err();
    println!("APP_NAME = {:?}, second set rejected: {second}", APP_NAME.get());
    let r = Report { data: vec![5, 10, 20], total: OnceCell::new() };
    println!("total {} / again {}", r.total(), r.total());
}

// ---------------------------------------------------------------------------
// Exercises
// ---------------------------------------------------------------------------
mod exercises {
    #![allow(dead_code, unused_variables)]
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    // TODO 1: a binary search tree of i32 using Box.  Implement `insert`
    // (smaller values go left, others right) and `contains`.
    // Hint: match on `self` / `&mut self.left` and recurse; an empty spot is
    // `None`, filled with `Some(Box::new(Tree::leaf(v)))`.
    #[derive(Debug)]
    pub struct Tree {
        pub value: i32,
        pub left: Option<Box<Tree>>,
        pub right: Option<Box<Tree>>,
    }

    impl Tree {
        pub fn leaf(value: i32) -> Tree {
            Tree { value, left: None, right: None }
        }
        pub fn insert(&mut self, v: i32) {
            todo!("walk left or right, create a leaf in the empty spot")
        }
        pub fn contains(&self, v: i32) -> bool {
            todo!("compare and recurse")
        }
    }

    // TODO 2: a shared to-do list.  `add` pushes an item through a SHARED
    // reference (`&self`), which needs interior mutability.  `count` returns
    // how many items there are.
    // Hint: the field is a RefCell<Vec<String>>; use borrow_mut() / borrow().
    pub struct Todo {
        pub items: RefCell<Vec<String>>,
    }

    impl Todo {
        pub fn add(&self, item: &str) {
            todo!("borrow_mut and push")
        }
        pub fn count(&self) -> usize {
            todo!("borrow and len")
        }
    }

    // TODO 3: return the strong count of `rc` after making `n` extra clones
    // that are all still alive, then dropping them and returning the count
    // again: (count_with_clones, count_after_drop).  For a fresh Rc and
    // n = 3 that is (4, 1).
    // Hint: collect clones into a Vec, read Rc::strong_count, drop the Vec.
    pub fn clone_counts(rc: &Rc<String>, n: usize) -> (usize, usize) {
        todo!("clone n times and count")
    }

    // TODO 4: a function that counts how often it was called through a
    // Cell, without `&mut`: increment `calls` and return the new value.
    // Hint: get, add one, set.
    pub fn tick(calls: &Cell<u32>) -> u32 {
        todo!("increment the Cell")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn box_list_and_trait_objects() {
        assert_eq!(Cons(4, Box::new(Cons(5, Box::new(Nil)))).sum(), 9);
        assert_eq!(Cat.speak(), "meow");
    }

    #[test]
    fn drops_run_in_reverse_order() {
        assert_eq!(drop_order(), ["drop b", "end of scope", "drop c", "drop a"]);
    }

    #[test]
    fn rc_weak_and_tree() {
        assert_eq!(rc_counts(), (1, 1, true));
        let root = Node::new("r");
        let kid = Node::new("k");
        Node::add_child(&root, Rc::clone(&kid));
        assert_eq!(kid.path(), "r/k");
        drop(root); // the Weak parent no longer upgrades
        assert_eq!(kid.path(), "k");
    }

    #[test]
    fn interior_mutability() {
        let (hits, names, ok) = cell_and_refcell();
        assert_eq!((hits, names.len(), ok), (2, 2, true));
        assert_eq!(shared_account(), 70);
    }

    // RefCell enforces the rules at run time: two mutable borrows panic.
    #[test]
    #[should_panic(expected = "already borrowed")]
    fn refcell_double_borrow_panics() {
        let c = RefCell::new(1);
        let _a = c.borrow_mut();
        let _b = c.borrow_mut(); // panics: already mutably borrowed
    }

    #[test]
    fn cow_and_lazy() {
        assert!(matches!(escape_html("ok"), Cow::Borrowed("ok")));
        assert_eq!(escape_html("<b>"), "&lt;b&gt;");
        assert_eq!(SQUARES[&9], 81);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_tree() {
        let mut t = Tree::leaf(5);
        for v in [3, 8, 1, 4, 9] {
            t.insert(v);
        }
        assert!(t.contains(4) && t.contains(9) && t.contains(5));
        assert!(!t.contains(7));
        assert_eq!(t.left.as_ref().map(|n| n.value), Some(3));
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_todo() {
        let list = Rc::new(Todo { items: RefCell::new(vec![]) });
        let other = Rc::clone(&list);
        list.add("write");
        other.add("test");
        assert_eq!(list.count(), 2);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_clone_counts() {
        let rc = Rc::new(String::from("x"));
        assert_eq!(clone_counts(&rc, 3), (4, 1));
        assert_eq!(clone_counts(&rc, 0), (1, 1));
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_tick() {
        let c = Cell::new(0);
        assert_eq!(tick(&c), 1);
        assert_eq!(tick(&c), 2);
        assert_eq!(c.get(), 2);
    }
}
