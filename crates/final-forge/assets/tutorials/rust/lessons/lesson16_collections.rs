// Lesson 16: Collections: Vec, String, HashMap, BTreeMap, VecDeque and more
//
// The standard library ships a small, carefully chosen set of collections in
// `std::collections` (plus `Vec` and `String`, which are in the prelude).
// There is no garbage collector: each collection owns its elements and frees
// them when the collection is dropped, exactly like the ownership rules of
// lesson 6.
//
// Which one to pick (this table is worth memorizing):
//
//   Vec<T>          growable array; the default choice for "a list of things"
//   String          growable UTF-8 text (a Vec<u8> that is always valid UTF-8)
//   VecDeque<T>     ring buffer; cheap push/pop at BOTH ends (queues)
//   HashMap<K, V>   key -> value, O(1) average lookup, arbitrary order
//   BTreeMap<K, V>  key -> value, kept SORTED by key, supports ranges
//   HashSet<T>      unique values, arbitrary order
//   BTreeSet<T>     unique values, sorted
//   BinaryHeap<T>   priority queue; pop always returns the largest
//   LinkedList<T>   exists, but is almost never the right answer in Rust
//
// Coming from other languages: Vec is C++ std::vector / Java ArrayList /
// Python list; HashMap is unordered_map / HashMap / dict (but a Python dict
// keeps insertion order and a Rust HashMap does NOT); BTreeMap is std::map /
// TreeMap.
//
// Keys of a HashMap must implement `Eq + Hash`; keys of a BTreeMap must
// implement `Ord`.  `f64` implements neither (NaN != NaN), which is why you
// cannot use floats as keys directly.  Most of your own types can simply
// `#[derive(PartialEq, Eq, Hash, PartialOrd, Ord)]` (lesson 20).

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet, VecDeque};

// ---------------------------------------------------------------------------
// Vec
// ---------------------------------------------------------------------------

// A Vec is three words on the stack (pointer, length, capacity) plus a heap
// buffer.  `len` is how many elements it holds; `capacity` is how many fit
// before it must reallocate (it then roughly doubles, so pushes are cheap
// "amortized O(1)").  If you know the size up front, `with_capacity` avoids
// the reallocations.
fn vec_basics() -> Vec<i32> {
    let mut v = Vec::with_capacity(4);
    println!("empty: len {} capacity >= 4: {}", v.len(), v.capacity() >= 4);
    v.push(30);
    v.push(10);
    v.extend([20, 10, 50, 30]); // append many at once
    println!("after pushes: {v:?} (len {})", v.len());

    // Indexing with [] panics when out of bounds; `get` returns an Option.
    println!("v[0] = {}, v.get(99) = {:?}", v[0], v.get(99));
    println!("first {:?}, last {:?}", v.first(), v.last());

    v.insert(1, 99); // shifts everything after index 1: O(n)
    let removed = v.remove(1); // shifts back: O(n)
    let popped = v.pop(); // from the end: O(1)
    println!("removed {removed}, popped {popped:?}, now {v:?}");
    v
}

// Sorting, deduplication, filtering in place and draining.
fn vec_tools() -> (Vec<i32>, Vec<i32>, Vec<i32>) {
    let mut v = vec![5, 3, 8, 3, 1, 8, 8, 2];
    v.sort(); // stable sort; `sort_unstable` is a bit faster
    println!("sorted:  {v:?}");
    v.dedup(); // removes CONSECUTIVE duplicates, so sort first
    println!("dedup:   {v:?}");

    let mut words = vec!["pear", "fig", "banana", "kiwi"];
    words.sort_by_key(|w| w.len()); // sort by a computed key
    println!("by len:  {words:?}");
    words.sort_by(|a, b| b.cmp(a)); // any comparison; here descending
    println!("desc:    {words:?}");

    v.retain(|&x| x % 2 == 1); // keep only odd numbers
    println!("retain odd: {v:?}");

    // `drain(range)` removes a range and hands you the removed elements.
    let mut nums: Vec<i32> = (1..=8).collect();
    let middle: Vec<i32> = nums.drain(2..5).collect();
    println!("drained {middle:?}, left {nums:?}");

    // Searching.
    println!(
        "contains 7: {}, position of 7: {:?}, binary_search 6: {:?}",
        nums.contains(&7),
        nums.iter().position(|&x| x == 7),
        nums.binary_search(&6) // only valid on sorted data
    );
    (v, middle, nums)
}

// ---------------------------------------------------------------------------
// String building
// ---------------------------------------------------------------------------

// Lesson 9 covered UTF-8; here is how to BUILD strings efficiently.  Each
// `+` or `format!` may allocate, so for loops use `push_str`/`push`, or
// `write!` into a String (needs the `std::fmt::Write` trait), or `join`.
fn build_strings() -> String {
    use std::fmt::Write; // brings `write!` support for String into scope

    let mut s = String::with_capacity(32);
    s.push_str("Hello");
    s.push(',');
    s += " world"; // `+=` is push_str
    let _ = write!(s, " #{}", 42); // writing to a String never fails
    println!("built: {s}");

    let parts = ["a", "b", "c"];
    println!("joined: {}", parts.join("-"));
    println!("concat: {}", parts.concat());
    println!("repeat: {}", "ab".repeat(3));

    // `+` takes ownership of the left String and borrows the right one.
    let left = String::from("tic");
    let both = left + "-tac"; // `left` is moved and can no longer be used
    println!("plus: {both}");
    s
}

// ---------------------------------------------------------------------------
// HashMap and the entry API
// ---------------------------------------------------------------------------

// The entry API looks a key up ONCE and lets you insert or update in place.
// It replaces the clumsy "if contains_key then get_mut else insert" dance.
fn word_counts(text: &str) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for word in text.split_whitespace() {
        *counts.entry(word.to_lowercase()).or_insert(0) += 1;
    }
    counts
}

fn hashmap_demo() {
    let mut ages: HashMap<&str, u32> = HashMap::new();
    ages.insert("Ada", 36);
    ages.insert("Linus", 21);
    let old = ages.insert("Ada", 37); // insert returns the previous value
    println!("replaced Ada's age {old:?}");

    // Lookup returns Option<&V>.
    match ages.get("Grace") {
        Some(age) => println!("Grace is {age}"),
        None => println!("no Grace in the map"),
    }
    if let Some(age) = ages.get_mut("Linus") {
        *age += 1;
    }
    // or_insert_with runs the closure only when the key is missing.
    ages.entry("Grace").or_insert_with(|| 85);
    // and_modify updates an existing value.
    ages.entry("Ada").and_modify(|a| *a += 1).or_insert(0);
    println!("removed Linus: {:?}", ages.remove("Linus"));

    // HashMap iteration order is unspecified (it even changes between runs,
    // because the hasher is randomly seeded to resist attacks).  Sort before
    // printing whenever output must be stable.
    let mut pairs: Vec<_> = ages.iter().collect();
    pairs.sort();
    println!("ages (sorted for display): {pairs:?}");

    let counts = word_counts("the cat and The dog and THE bird");
    let mut top: Vec<(&String, &usize)> = counts.iter().collect();
    top.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    println!("word counts: {top:?}");
}

// ---------------------------------------------------------------------------
// BTreeMap: sorted keys and ranges
// ---------------------------------------------------------------------------

fn btreemap_demo() -> Vec<(u32, &'static str)> {
    let mut events = BTreeMap::new();
    events.insert(1990, "web invented");
    events.insert(1969, "moon landing");
    events.insert(2015, "Rust 1.0");
    events.insert(1972, "C language");

    // Iteration is always in key order: deterministic output for free.
    for (year, what) in &events {
        println!("  {year}: {what}");
    }
    println!("first: {:?}, last: {:?}", events.first_key_value(), events.last_key_value());

    // Ranges: everything from 1970 up to (not including) 2000.
    let seventies_to_nineties: Vec<(u32, &str)> =
        events.range(1970..2000).map(|(k, v)| (*k, *v)).collect();
    println!("1970..2000: {seventies_to_nineties:?}");
    seventies_to_nineties
}

// ---------------------------------------------------------------------------
// Sets
// ---------------------------------------------------------------------------

fn set_demo() -> (Vec<&'static str>, Vec<&'static str>) {
    let rust: BTreeSet<&str> = ["ownership", "traits", "macros", "closures"].into();
    let swift: BTreeSet<&str> = ["protocols", "closures", "optionals", "traits"].into();

    // Set algebra.  These return lazy iterators; collect to keep the result.
    let both: Vec<&str> = rust.intersection(&swift).copied().collect();
    let either: Vec<&str> = rust.union(&swift).copied().collect();
    let only_rust: Vec<&str> = rust.difference(&swift).copied().collect();
    let one_side: Vec<&str> = rust.symmetric_difference(&swift).copied().collect();
    println!("both:      {both:?}");
    println!("either:    {either:?}");
    println!("only rust: {only_rust:?}");
    println!("xor:       {one_side:?}");

    // HashSet: `insert` returns false if the value was already there, which
    // makes "have I seen this before?" a one-liner.
    let mut seen = HashSet::new();
    let dupes: Vec<i32> =
        [3, 1, 3, 2, 1].into_iter().filter(|x| !seen.insert(*x)).collect();
    println!("duplicates found: {dupes:?}, subset? {}", rust.is_subset(&swift));
    (both, only_rust)
}

// ---------------------------------------------------------------------------
// VecDeque and BinaryHeap
// ---------------------------------------------------------------------------

fn deque_and_heap() -> Vec<u32> {
    // A queue: push at the back, pop at the front.  With a Vec, `remove(0)`
    // would shift every element; a VecDeque does it in O(1).
    let mut queue: VecDeque<&str> = VecDeque::new();
    queue.push_back("first");
    queue.push_back("second");
    queue.push_front("urgent");
    while let Some(job) = queue.pop_front() {
        println!("  processing {job}");
    }

    // BinaryHeap is a max-heap: `pop` returns the greatest element.
    let mut heap = BinaryHeap::from([3, 9, 1, 7]);
    print!("  max-heap pops:");
    while let Some(x) = heap.pop() {
        print!(" {x}");
    }
    println!();

    // For a MIN-heap, wrap values in `std::cmp::Reverse`, which flips the
    // ordering.  Tuples compare field by field, so (priority, name) works
    // as a task queue ordered by priority.
    let mut tasks = BinaryHeap::new();
    tasks.push(Reverse((2, "write tests")));
    tasks.push(Reverse((1, "fix bug")));
    tasks.push(Reverse((3, "refactor")));
    let mut order = Vec::new();
    while let Some(Reverse((prio, name))) = tasks.pop() {
        println!("  priority {prio}: {name}");
        order.push(prio);
    }
    order
}

fn main() {
    println!("== Vec basics ==");
    vec_basics();
    println!("\n== Vec: sort, dedup, retain, drain ==");
    vec_tools();
    println!("\n== Building Strings ==");
    build_strings();
    println!("\n== HashMap and the entry API ==");
    hashmap_demo();
    println!("\n== BTreeMap: ordered keys and ranges ==");
    btreemap_demo();
    println!("\n== Sets ==");
    set_demo();
    println!("\n== VecDeque and BinaryHeap ==");
    deque_and_heap();
}

// ---------------------------------------------------------------------------
// Exercises
// ---------------------------------------------------------------------------
// Each exercise is a stub that panics with `todo!`.  Replace the body, then
// press Ctrl+Alt+K (Check Lesson) to run the tests below WITH the exercises.
// The `allow` keeps the compiler quiet about unused parameters and functions
// while the stubs are unsolved (only the tests call them).
mod exercises {
    #![allow(dead_code, unused_variables)]
    use std::collections::BTreeMap;

    // TODO 1: return the elements of `v` that occur more than once, sorted
    // ascending and each listed once.  [4, 1, 4, 2, 1, 4] -> [1, 4].
    // Hint: count with a HashMap (add `use std::collections::HashMap;`
    // above and use the entry API), or sort a copy and look at neighbors.
    pub fn duplicates(v: &[i32]) -> Vec<i32> {
        todo!("find the values that occur more than once")
    }

    // TODO 2: group words by their first letter (lowercased).  Each group
    // keeps the words in input order.  Skip empty strings.
    // ["apple", "Bob", "avocado"] -> {'a': ["apple", "avocado"], 'b': ["Bob"]}
    // Hint: `entry(c).or_default().push(word.to_string())`.
    pub fn group_by_initial(words: &[&str]) -> BTreeMap<char, Vec<String>> {
        todo!("group the words by first letter")
    }

    // TODO 3: simulate a "hot potato" round: players sit in a circle; repeat
    // until one is left: pass the potato `passes` times (move the front
    // player to the back each time), then remove the player at the front.
    // Return the winner.  hot_potato(&["A", "B", "C"], 1) == "C"
    // (B goes out, then A).  Assume at least one player.
    // Hint: VecDeque, `pop_front` and `push_back`.
    pub fn hot_potato(players: &[&str], passes: usize) -> String {
        todo!("use a VecDeque as a circle")
    }

    // TODO 4: return the `k` largest values in descending order, using a
    // BinaryHeap.  k_largest(&[5, 1, 9, 3, 7], 2) == [9, 7].  If k is larger
    // than the slice, return all values, descending.
    // Hint: build a heap and pop k times (or keep a min-heap of size k with
    // `Reverse`).
    pub fn k_largest(v: &[i32], k: usize) -> Vec<i32> {
        todo!("use a BinaryHeap")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn vec_basics_ends_with_expected_values() {
        assert_eq!(vec_basics(), vec![30, 10, 20, 10, 50]);
    }

    #[test]
    fn vec_tools_sort_retain_drain() {
        let (odd, middle, rest) = vec_tools();
        assert_eq!(odd, vec![1, 3, 5]);
        assert_eq!(middle, vec![3, 4, 5]);
        assert_eq!(rest, vec![1, 2, 6, 7, 8]);
    }

    #[test]
    fn strings_are_built() {
        assert_eq!(build_strings(), "Hello, world #42");
    }

    #[test]
    fn word_counts_ignore_case() {
        let c = word_counts("a A b");
        assert_eq!(c["a"], 2);
        assert_eq!(c.get("b"), Some(&1));
        assert_eq!(c.get("z"), None);
    }

    #[test]
    fn btreemap_range_is_sorted() {
        assert_eq!(btreemap_demo(), vec![(1972, "C language"), (1990, "web invented")]);
    }

    #[test]
    fn set_operations() {
        let (both, only_rust) = set_demo();
        assert_eq!(both, vec!["closures", "traits"]);
        assert_eq!(only_rust, vec!["macros", "ownership"]);
    }

    #[test]
    fn min_heap_with_reverse() {
        assert_eq!(deque_and_heap(), vec![1, 2, 3]);
    }

    // Exercise tests: ignored until you ask for them (Check Lesson does).
    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_duplicates() {
        assert_eq!(duplicates(&[4, 1, 4, 2, 1, 4]), vec![1, 4]);
        assert_eq!(duplicates(&[1, 2, 3]), Vec::<i32>::new());
        assert_eq!(duplicates(&[]), Vec::<i32>::new());
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_group_by_initial() {
        let g = group_by_initial(&["apple", "Bob", "avocado", "", "banana"]);
        assert_eq!(g.len(), 2);
        assert_eq!(g[&'a'], vec!["apple", "avocado"]);
        assert_eq!(g[&'b'], vec!["Bob", "banana"]);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_hot_potato() {
        assert_eq!(hot_potato(&["A", "B", "C"], 1), "C");
        assert_eq!(hot_potato(&["A", "B", "C", "D"], 0), "D");
        assert_eq!(hot_potato(&["solo"], 5), "solo");
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_k_largest() {
        assert_eq!(k_largest(&[5, 1, 9, 3, 7], 2), vec![9, 7]);
        assert_eq!(k_largest(&[2, 1], 5), vec![2, 1]);
        assert_eq!(k_largest(&[], 3), Vec::<i32>::new());
    }
}
