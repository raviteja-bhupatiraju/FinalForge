// Lesson 21: Generics and const generics
//
// Generics let one piece of code work with many types: `Vec<T>`,
// `Option<T>`, `HashMap<K, V>` are all generic.  You write the code once
// with type PARAMETERS (`T`), and the compiler fills in concrete types.
//
// How it compiles: MONOMORPHIZATION.  For every concrete type you use, the
// compiler generates a specialized copy (`largest::<i32>`, `largest::<char>`
// ...).  Like C++ templates, and unlike Java generics (which erase types and
// box everything), the result is as fast as hand-written code.  The cost is
// compile time and binary size.
//
// Unlike C++ templates, Rust generics are CHECKED at the definition: inside
// a generic function you can only do what the trait bounds allow.  A `T`
// with no bounds can be moved around and stored, but not printed, compared
// or added, because the compiler cannot assume T supports it.  The error
// messages appear where you wrote the generic code, not deep inside an
// instantiation.

use std::collections::HashMap;
use std::fmt::{Debug, Display};
use std::marker::PhantomData;
use std::ops::{Add, Mul};

// ---------------------------------------------------------------------------
// Generic functions
// ---------------------------------------------------------------------------

// Without `PartialOrd`, `>` would not compile: the bound is a promise that
// the operation exists for every T the function is used with.
fn largest<T: PartialOrd + Copy>(items: &[T]) -> Option<T> {
    let mut best = *items.first()?;
    for &x in items {
        if x > best {
            best = x;
        }
    }
    Some(best)
}

// Several type parameters, and a bound on each.
fn describe_pair<A: Display, B: Debug>(a: A, b: B) -> String {
    format!("{a} and {b:?}")
}

// Generic over a numeric type: sum of squares for any type that can be
// added, multiplied, copied and has a zero (`Default`).
fn sum_of_squares<T>(xs: &[T]) -> T
where
    T: Copy + Default + Add<Output = T> + Mul<Output = T>,
{
    xs.iter().fold(T::default(), |acc, &x| acc + x * x)
}

// ---------------------------------------------------------------------------
// Generic structs and enums
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
struct Pair<T> {
    a: T,
    b: T,
}

// An impl block for ALL T: methods that need nothing from T.
impl<T> Pair<T> {
    fn new(a: T, b: T) -> Self {
        Pair { a, b }
    }
    fn swap(self) -> Pair<T> {
        Pair { a: self.b, b: self.a }
    }
}

// An impl block with a BOUND: `max` exists only for Pair<T> where T can be
// compared.  `Pair<Vec<u8>>` has it too (Vec is PartialOrd), but a pair of
// closures does not.
impl<T: PartialOrd> Pair<T> {
    fn max(&self) -> &T {
        if self.a >= self.b { &self.a } else { &self.b }
    }
}

// An impl for ONE concrete type.
impl Pair<f64> {
    fn mean(&self) -> f64 {
        (self.a + self.b) / 2.0
    }
}

// Generic enums: you know two already.
//   enum Option<T> { Some(T), None }
//   enum Result<T, E> { Ok(T), Err(E) }
#[derive(Debug)]
enum Tree<T> {
    Leaf(T),
    Node(Box<Tree<T>>, Box<Tree<T>>),
}

impl<T: Copy + Add<Output = T>> Tree<T> {
    fn sum(&self) -> T {
        match self {
            Tree::Leaf(v) => *v,
            Tree::Node(l, r) => l.sum() + r.sum(),
        }
    }
}

// Generic methods inside a generic type: `map` changes the element type.
impl<T> Pair<T> {
    fn map<U, F: Fn(T) -> U>(self, f: F) -> Pair<U> {
        Pair { a: f(self.a), b: f(self.b) }
    }
}

// ---------------------------------------------------------------------------
// Const generics
// ---------------------------------------------------------------------------

// Values can be parameters too: `const N: usize`.  `[T; N]` arrays of every
// length are covered by one function.
fn sum_array<const N: usize>(arr: [i32; N]) -> i32 {
    arr.iter().sum()
}

fn first_and_last<T: Copy, const N: usize>(arr: [T; N]) -> Option<(T, T)> {
    if N == 0 { None } else { Some((arr[0], arr[N - 1])) }
}

// A matrix whose dimensions are part of its TYPE.  Multiplying a 2x3 by a
// 3x2 compiles; multiplying a 2x3 by a 2x3 is a compile error, not a run-time
// error, because the inner dimensions must both be `C`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Matrix<const R: usize, const C: usize> {
    m: [[i64; C]; R],
}

impl<const R: usize, const C: usize> Matrix<R, C> {
    fn transpose(&self) -> Matrix<C, R> {
        let mut t = [[0; R]; C];
        for (i, row) in self.m.iter().enumerate() {
            for (j, &v) in row.iter().enumerate() {
                t[j][i] = v;
            }
        }
        Matrix { m: t }
    }

    fn mul<const K: usize>(&self, other: &Matrix<C, K>) -> Matrix<R, K> {
        let mut out = [[0; K]; R];
        for (i, out_row) in out.iter_mut().enumerate() {
            for (j, cell) in out_row.iter_mut().enumerate() {
                *cell = (0..C).map(|k| self.m[i][k] * other.m[k][j]).sum();
            }
        }
        Matrix { m: out }
    }
}

// ---------------------------------------------------------------------------
// PhantomData: type parameters that are not stored
// ---------------------------------------------------------------------------

// Units of measure checked by the compiler.  `Length<Meters>` and
// `Length<Feet>` are different types, yet both are just an f64 at run time.
// A struct must use every type parameter in a field; `PhantomData<U>` is a
// zero-sized field that "uses" U without storing anything.
#[derive(Debug, Clone, Copy)]
struct Meters;
#[derive(Debug, Clone, Copy)]
struct Feet;

#[derive(Debug, Clone, Copy)]
struct Length<U> {
    value: f64,
    unit: PhantomData<U>,
}

impl<U> Length<U> {
    fn new(value: f64) -> Self {
        Length { value, unit: PhantomData }
    }
}

// Adding only works for the SAME unit.
impl<U> Add for Length<U> {
    type Output = Length<U>;
    fn add(self, o: Self) -> Self {
        Length::new(self.value + o.value)
    }
}

impl From<Length<Feet>> for Length<Meters> {
    fn from(f: Length<Feet>) -> Self {
        Length::new(f.value * 0.3048)
    }
}

// ---------------------------------------------------------------------------
// Generics vs trait objects
// ---------------------------------------------------------------------------
//
//   fn total<T: Display>(items: &[T])      fn total(items: &[&dyn Display])
//   + one fast copy per type, inlining      + one copy of the code
//   - every element has the SAME type       + elements may differ in type
//   - bigger binary, longer compiles        - indirect call through a vtable
//
// Rule of thumb: generics by default; trait objects when you need a
// collection of mixed types, or to cut code size / compile time.

fn join_generic<T: Display>(items: &[T]) -> String {
    items.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" ")
}

fn join_dyn(items: &[&dyn Display]) -> String {
    items.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" ")
}

fn main() {
    println!("== Generic functions ==");
    println!("largest i32:  {:?}", largest(&[3, 7, 2]));
    println!("largest char: {:?}", largest(&['x', 'b', 'q']));
    println!("largest none: {:?}", largest::<f64>(&[])); // turbofish names T
    println!("{}", describe_pair("text", vec![1, 2]));
    println!("sum_of_squares i32 {}, f64 {}", sum_of_squares(&[1, 2, 3]), sum_of_squares(&[0.5, 1.5]));

    println!("\n== Turbofish ==");
    // When the compiler cannot infer a type, name it with ::<>.
    let n = "42".parse::<u8>();
    let v = (1..4).collect::<Vec<_>>(); // `_` = "you infer this part"
    let m = Vec::<String>::with_capacity(2);
    println!("parse::<u8> {n:?}, collect::<Vec<_>> {v:?}, Vec::<String> len {}", m.len());

    println!("\n== Generic structs and impl blocks ==");
    let p = Pair::new(3, 9);
    println!("{p:?} max {} swapped {:?}", p.max(), p.clone().swap());
    println!("Pair<f64> mean {}", Pair::new(1.0, 2.0).mean());
    let lens = Pair::new("hello", "hi").map(|s| s.len());
    println!("map to lengths: {lens:?}");
    let tree = Tree::Node(Box::new(Tree::Leaf(1)), Box::new(Tree::Node(Box::new(Tree::Leaf(2)), Box::new(Tree::Leaf(3)))));
    println!("tree sum {}", tree.sum());
    let mut cache: HashMap<&str, Pair<u8>> = HashMap::new(); // generic types nest
    cache.insert("rgb", Pair::new(1, 2));
    println!("nested generic: {:?}", cache.get("rgb"));

    println!("\n== Const generics ==");
    println!("sum_array([1,2,3]) = {}, sum_array([10; 5]) = {}", sum_array([1, 2, 3]), sum_array([10; 5]));
    println!("first_and_last: {:?}", first_and_last(['a', 'b', 'c']));
    let a = Matrix { m: [[1, 2, 3], [4, 5, 6]] }; // Matrix<2, 3>
    let t = a.transpose(); // Matrix<3, 2>
    let prod = a.mul(&t); // Matrix<2, 2>
    println!("A^T = {:?}\nA*A^T = {:?}", t.m, prod.m);
    // a.mul(&a) would not compile: expected Matrix<3, _>, found Matrix<2, 3>.

    println!("\n== PhantomData units ==");
    let run = Length::<Meters>::new(100.0) + Length::new(50.0);
    let ft: Length<Feet> = Length::new(1000.0);
    let total = run + Length::<Meters>::from(ft);
    println!("total {:.1} m (size of Length<Meters>: {} bytes)", total.value, size_of::<Length<Meters>>());
    // run + ft would not compile: mismatched types Length<Meters> / Length<Feet>.

    println!("\n== Generics vs trait objects ==");
    println!("generic: {}", join_generic(&[1, 2, 3]));
    println!("dyn:     {}", join_dyn(&[&1, &"two", &3.0, &'4']));
}

// ---------------------------------------------------------------------------
// Exercises
// ---------------------------------------------------------------------------
mod exercises {
    #![allow(dead_code, unused_variables)]

    // TODO 1: a generic Stack<T> with push, pop (Option<T>), peek
    // (Option<&T>), len and is_empty.  The struct is given.
    // Hint: delegate to the inner Vec.
    #[derive(Debug, Default)]
    pub struct Stack<T> {
        items: Vec<T>,
    }

    impl<T> Stack<T> {
        pub fn new() -> Self {
            Stack { items: Vec::new() }
        }
        pub fn push(&mut self, item: T) {
            todo!("push onto the Vec")
        }
        pub fn pop(&mut self) -> Option<T> {
            todo!("pop from the Vec")
        }
        pub fn peek(&self) -> Option<&T> {
            todo!("look at the last element")
        }
        pub fn len(&self) -> usize {
            todo!("number of items")
        }
        pub fn is_empty(&self) -> bool {
            todo!("no items?")
        }
    }

    // TODO 2: count how many elements of `items` are equal to `target`, for
    // any T that can be compared for equality.  The bound `T: PartialEq`
    // is what makes `==` available inside the function.
    // Hint: `items.iter().filter(|x| *x == target).count()`.
    pub fn count_equal<T: PartialEq>(items: &[T], target: &T) -> usize {
        todo!("count matches")
    }

    // TODO 3: dot product of two arrays of the same length N (checked by
    // the compiler!).  dot([1, 2, 3], [4, 5, 6]) == 32.
    // Hint: zip the two arrays and sum the products.
    pub fn dot<const N: usize>(a: [i64; N], b: [i64; N]) -> i64 {
        todo!("sum of a[i] * b[i]")
    }

    // TODO 4: return the element whose key (computed by `key`) is smallest,
    // for any element type and any key type that is Ord.  None if empty.
    // min_by<String, usize>(&words, |w| w.len()) finds the shortest word.
    // Ties: the first such element.
    // Hint: this is what `iter().min_by_key(...)` does; try writing the loop.
    pub fn min_by<T, K: Ord>(items: &[T], key: impl Fn(&T) -> K) -> Option<&T> {
        todo!("track the best element and its key")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn generic_functions() {
        assert_eq!(largest(&[1.5, -2.0]), Some(1.5));
        assert_eq!(largest::<u8>(&[]), None);
        assert_eq!(sum_of_squares(&[2u64, 3]), 13);
    }

    #[test]
    fn generic_structs() {
        let p = Pair::new("b", "a");
        assert_eq!(*p.max(), "b");
        assert_eq!(p.swap(), Pair { a: "a", b: "b" });
        assert_eq!(Tree::Node(Box::new(Tree::Leaf(2.5)), Box::new(Tree::Leaf(0.5))).sum(), 3.0);
    }

    #[test]
    fn const_generic_matrix() {
        let a = Matrix { m: [[1, 2], [3, 4]] };
        let id = Matrix { m: [[1, 0], [0, 1]] };
        assert_eq!(a.mul(&id), a);
        assert_eq!(a.transpose().m, [[1, 3], [2, 4]]);
        assert_eq!(sum_array([]), 0);
        assert_eq!(first_and_last::<u8, 0>([]), None);
    }

    #[test]
    fn phantom_units_convert() {
        let m = Length::<Meters>::from(Length::<Feet>::new(10.0));
        assert!((m.value - 3.048).abs() < 1e-9);
        assert_eq!(size_of::<Length<Feet>>(), size_of::<f64>());
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_stack() {
        let mut s = Stack::new();
        assert!(s.is_empty());
        s.push("a");
        s.push("b");
        assert_eq!((s.len(), s.peek()), (2, Some(&"b")));
        assert_eq!(s.pop(), Some("b"));
        assert_eq!(s.pop(), Some("a"));
        assert_eq!(s.pop(), None);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_count_equal() {
        assert_eq!(count_equal(&[1, 2, 1, 1], &1), 3);
        assert_eq!(count_equal(&["a", "b"], &"c"), 0);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_dot() {
        assert_eq!(dot([1, 2, 3], [4, 5, 6]), 32);
        assert_eq!(dot([], []), 0);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_min_by() {
        let words = ["pear".to_string(), "fig".to_string(), "kiwi".to_string(), "yam".to_string()];
        assert_eq!(min_by(&words, |w| w.len()), Some(&"fig".to_string()));
        assert_eq!(min_by(&[5, -7, 3], |x: &i32| x.abs()), Some(&3));
        assert_eq!(min_by(&Vec::<u8>::new(), |x| *x), None);
    }
}
