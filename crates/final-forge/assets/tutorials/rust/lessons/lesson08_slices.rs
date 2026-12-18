//! # Lesson 08: Slices
//!
//! A **slice** is a view into a contiguous run of elements owned by someone
//! else: part (or all) of an array, a `Vec`, or a `String`. A slice reference
//! is a *fat pointer*: a pointer to the first element plus a length. It owns
//! nothing, so it is cheap to create and pass around.
//!
//! * `&[T]` is a shared slice of `T`s, `&mut [T]` a mutable one.
//! * `&str` is a string slice: a `&[u8]` that is guaranteed to be valid
//!   UTF-8. String literals like `"hi"` are `&'static str` slices pointing
//!   into the program's binary.
//!
//! You create slices with range indexing: `&v[1..3]`, `&v[..2]`, `&v[2..]`,
//! `&v[..]`. Out-of-range bounds panic (no silent buffer overreads).
//!
//! **Why take `&[T]` instead of `&Vec<T>`?** Because `&Vec<T>`,
//! `&[T; N]` and `&Box<[T]>` all coerce to `&[T]` automatically, so a
//! function taking a slice accepts all of them, plus sub-slices. Likewise a
//! function taking `&str` accepts `&String`, string literals and parts of
//! strings. This is the idiomatic signature for read-only access.
//!
//! Slices come with a rich set of methods: `len`, `first`, `last`, `get`,
//! `contains`, `iter`, `split_at`, `chunks`, `windows`, `sort`,
//! `binary_search`, `reverse`, `concat`, `join` and many more.

// == Array and vector slices ==

/// Takes any slice of i32: works with arrays, vectors and parts of them.
fn sum(values: &[i32]) -> i32 {
    let mut total = 0;
    for v in values {
        total += v;
    }
    total
}

fn array_slices() {
    println!("== Slices of arrays and vectors ==");
    let array = [10, 20, 30, 40, 50];
    let vector = vec![1, 2, 3];

    println!("sum(&array) = {}", sum(&array)); // &[i32; 5] -> &[i32]
    println!("sum(&vector) = {}", sum(&vector)); // &Vec<i32> -> &[i32]
    println!("&array[1..3] = {:?}", &array[1..3]); // index 1 and 2
    println!("&array[..2]  = {:?}", &array[..2]);
    println!("&array[3..]  = {:?}", &array[3..]);
    println!("&array[1..=3] = {:?}", &array[1..=3]);
    println!("sum(&array[1..4]) = {}", sum(&array[1..4]));

    let empty: &[i32] = &array[2..2];
    println!("empty slice {empty:?}, len {}", empty.len());

    // Safe accessors return Option instead of panicking.
    println!("first {:?}, last {:?}, get(9) {:?}", array.first(), array.last(), array.get(9));

    // A `&mut [T]` lets a function modify part of a collection in place.
    let mut data = [5, 3, 8, 1, 9, 2];
    data[..3].sort(); // sort only the first half
    println!("first half sorted: {data:?}");
    zero_out(&mut data[3..]);
    println!("second half zeroed: {data:?}");
}

fn zero_out(values: &mut [i32]) {
    for v in values {
        *v = 0;
    }
}

// == split_at, chunks and windows ==

/// Returns the sum of each consecutive pair: [1, 2, 3] -> [3, 5].
fn pair_sums(values: &[i32]) -> Vec<i32> {
    let mut out = Vec::new();
    for w in values.windows(2) {
        out.push(w[0] + w[1]);
    }
    out
}

fn splitting() {
    println!("== split_at, chunks, windows ==");
    let numbers = [1, 2, 3, 4, 5, 6, 7];
    // split_at(mid) returns two slices: [..mid] and [mid..].
    let (left, right) = numbers.split_at(3);
    println!("split_at(3): {left:?} | {right:?}");

    // chunks(n): non-overlapping pieces of n (the last may be shorter).
    for chunk in numbers.chunks(3) {
        println!("chunk {chunk:?}");
    }
    // windows(n): every overlapping run of n.
    println!("windows(3): {:?}", numbers.windows(3).collect::<Vec<_>>());
    println!("pair_sums = {:?}", pair_sums(&numbers));

    // split_at_mut gives two mutable slices of one array at the same time.
    // Taking `&mut numbers[..3]` and `&mut numbers[3..]` separately would
    // be rejected (two &mut borrows of `numbers`), but split_at_mut proves
    // the halves do not overlap.
    let mut nums = numbers;
    let (a, b) = nums.split_at_mut(3);
    a[0] = 100;
    b[0] = 400;
    println!("after split_at_mut: {nums:?}");

    // split on a condition, and other handy methods.
    let parts: Vec<&[i32]> = numbers.split(|n| n % 3 == 0).collect();
    println!("split on multiples of 3: {parts:?}");
    println!("contains(&4) = {}, starts_with(&[1, 2]) = {}", numbers.contains(&4), numbers.starts_with(&[1, 2]));
    println!("binary_search(&5) = {:?}", numbers.binary_search(&5));
}

// == String slices ==
//
// String slice ranges are BYTE offsets, and they must fall on character
// boundaries: `&"héllo"[0..2]` panics because 'é' takes bytes 1 and 2.
// Methods like `find`, `split`, `char_indices` give you valid offsets.

/// Returns the first word of a sentence: everything before the first space.
/// The result borrows from `s`, it does not copy.
fn first_word(s: &str) -> &str {
    match s.find(' ') {
        Some(i) => &s[..i],
        None => s,
    }
}

/// Splits "key=value" into its two parts; `None` if there is no '='.
fn split_pair(s: &str) -> Option<(&str, &str)> {
    let i = s.find('=')?; // `?` returns None early (lesson 13)
    Some((&s[..i], &s[i + 1..]))
}

fn string_slices() {
    println!("== String slices ==");
    let owned = String::from("hello wide world");
    let literal = "literal text";
    println!("first_word(&owned) = {:?}", first_word(&owned)); // &String -> &str
    println!("first_word(literal) = {:?}", first_word(literal));
    println!("&owned[6..10] = {:?}", &owned[6..10]);
    println!("split_pair(\"lang=rust\") = {:?}", split_pair("lang=rust"));
    println!("split_pair(\"nothing\") = {:?}", split_pair("nothing"));

    // Byte offsets vs characters.
    let word = "héllo";
    println!("{word:?} has {} bytes and {} chars", word.len(), word.chars().count());
    println!("is_char_boundary(2)? {}", word.is_char_boundary(2));
    println!("&word[0..3] = {:?}", &word[0..3]); // 'h' + the two bytes of 'é'
    println!("word.get(0..2) = {:?} (None instead of a panic)", word.get(0..2));

    // The slice keeps the String borrowed, so the String cannot be changed
    // while the slice is alive. This prevents a slice from pointing at text
    // that was cleared or reallocated:
    // let w = first_word(&owned);
    // owned.clear();       // error[E0502]: owned is borrowed by w
    // println!("{w}");
}

fn main() {
    array_slices();
    splitting();
    string_slices();
}

// == Exercises ==
//
// Used only by the tests; the stubs ignore their parameters.
#[allow(dead_code, unused_variables)]
mod exercises {
    /// TODO: return the largest value in the slice, or `None` for an empty
    /// slice. `largest(&[3, 9, 2])` is `Some(9)`.
    ///
    /// Hint: start with `let mut best = *values.first()?;` (the `?` returns
    /// None for an empty slice), then loop over `values`.
    pub fn largest(values: &[i32]) -> Option<i32> {
        todo!("track the largest value")
    }

    /// TODO: return the slice of `values` without its first and last
    /// elements. Slices of length 2 or less give an empty slice.
    /// `middle(&[1, 2, 3, 4])` is `[2, 3]`.
    ///
    /// Hint: `if values.len() <= 2 { return &[]; }` then `&values[1..len - 1]`.
    pub fn middle(values: &[i32]) -> &[i32] {
        todo!("range indexing")
    }

    /// TODO: return the largest sum of `k` consecutive elements, or `None`
    /// if `k` is 0 or larger than the slice.
    /// `best_window(&[1, 5, 2, 8, 1], 2)` is `Some(10)` (2 + 8).
    ///
    /// Hint: `values.windows(k)` yields every run of k; sum each with
    /// `w.iter().sum::<i32>()`. Note `windows(0)` panics, so check k first.
    pub fn best_window(values: &[i32], k: usize) -> Option<i32> {
        todo!("windows + sum")
    }

    /// TODO: return the file extension of a file name (the text after the
    /// last '.'), or `None` when there is no dot or the dot is the first
    /// character. `extension("report.final.pdf")` is `Some("pdf")`,
    /// `extension(".bashrc")` is `None`.
    ///
    /// Hint: `name.rfind('.')` gives the byte index of the last dot.
    pub fn extension(name: &str) -> Option<&str> {
        todo!("rfind and slice")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn slices_of_arrays_and_vectors() {
        assert_eq!(sum(&[1, 2, 3]), 6);
        assert_eq!(sum(&vec![4, 5]), 9);
        assert_eq!(sum(&[1, 2, 3, 4][1..3]), 5);
        assert_eq!(sum(&[]), 0);
    }

    #[test]
    fn windows_and_splitting() {
        assert_eq!(pair_sums(&[1, 2, 3]), [3, 5]);
        assert!(pair_sums(&[1]).is_empty());
        let (l, r) = [1, 2, 3].split_at(1);
        assert_eq!((l, r), (&[1][..], &[2, 3][..]));
    }

    #[test]
    fn string_slices_borrow() {
        assert_eq!(first_word("hello world"), "hello");
        assert_eq!(first_word("single"), "single");
        assert_eq!(split_pair("a=b=c"), Some(("a", "b=c")));
        assert_eq!(split_pair("abc"), None);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_largest() {
        assert_eq!(largest(&[3, 9, 2]), Some(9));
        assert_eq!(largest(&[-5]), Some(-5));
        assert_eq!(largest(&[]), None);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_middle() {
        assert_eq!(middle(&[1, 2, 3, 4]), [2, 3]);
        assert_eq!(middle(&[1, 2]), [] as [i32; 0]);
        assert_eq!(middle(&[]), [] as [i32; 0]);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_best_window() {
        assert_eq!(best_window(&[1, 5, 2, 8, 1], 2), Some(10));
        assert_eq!(best_window(&[1, 5, 2, 8, 1], 5), Some(17));
        assert_eq!(best_window(&[1, 2], 3), None);
        assert_eq!(best_window(&[1, 2], 0), None);
        assert_eq!(best_window(&[-3, -1, -2], 1), Some(-1));
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_extension() {
        assert_eq!(extension("report.final.pdf"), Some("pdf"));
        assert_eq!(extension("notes.txt"), Some("txt"));
        assert_eq!(extension("Makefile"), None);
        assert_eq!(extension(".bashrc"), None);
    }
}
