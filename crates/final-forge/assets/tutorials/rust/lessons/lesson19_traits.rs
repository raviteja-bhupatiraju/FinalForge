// Lesson 19: Traits: default methods, bounds, impl Trait, dyn Trait,
// associated items
//
// A trait names a set of methods a type can provide: a shared behavior.
// It is Rust's answer to interfaces (Java, C#, Go), type classes (Haskell)
// and C++ concepts, with some twists:
//
//   * You can implement a trait for a type AFTER the fact, in another file,
//     even for types you did not write (`impl Summary for Vec<String>`),
//     within the limits of the orphan rule (below).
//   * Traits can have default method bodies, associated types and constants.
//   * Traits are used two ways:
//       - STATIC dispatch with generics (`fn f<T: Shape>(x: &T)`): the
//         compiler makes a specialized copy per type; calls can be inlined.
//       - DYNAMIC dispatch with trait objects (`&dyn Shape`, `Box<dyn Shape>`):
//         one copy of the code; calls go through a table of function
//         pointers (vtable) chosen at run time.  Lets one Vec hold different
//         types.
//
// There is no inheritance of data in Rust.  Code reuse comes from traits
// (default methods, blanket impls) and composition (structs inside structs).

use std::collections::HashMap;
use std::fmt;

// ---------------------------------------------------------------------------
// Defining and implementing a trait
// ---------------------------------------------------------------------------

trait Shape {
    // Required: every implementor must write these.
    fn area(&self) -> f64;
    fn name(&self) -> String;

    // Provided (default) method: implementors get it for free and may
    // override it.  Defaults can call the required methods.
    fn describe(&self) -> String {
        format!("{} with area {:.2}", self.name(), self.area())
    }
}

struct Circle {
    radius: f64,
}

struct Rect {
    w: f64,
    h: f64,
}

impl Shape for Circle {
    fn area(&self) -> f64 {
        std::f64::consts::PI * self.radius * self.radius
    }
    fn name(&self) -> String {
        "circle".into()
    }
}

impl Shape for Rect {
    fn area(&self) -> f64 {
        self.w * self.h
    }
    fn name(&self) -> String {
        if self.w == self.h { "square".into() } else { "rectangle".into() }
    }
    // Overriding the default:
    fn describe(&self) -> String {
        format!("{}x{} {}", self.w, self.h, self.name())
    }
}

// ---------------------------------------------------------------------------
// Generic functions with trait bounds (static dispatch)
// ---------------------------------------------------------------------------

// `T: Shape` is a BOUND: the function accepts any T that implements Shape.
fn bigger<T: Shape, U: Shape>(a: &T, b: &U) -> String {
    if a.area() >= b.area() { a.name() } else { b.name() }
}

// `where` clauses move long bounds out of the signature.  `+` combines bounds.
fn print_all<T>(items: &[T]) -> String
where
    T: Shape + HasId,
{
    items.iter().map(|s| format!("#{} {}", s.id(), s.name())).collect::<Vec<_>>().join(", ")
}

// `impl Trait` in argument position = an anonymous generic parameter.
fn area_of(shape: &impl Shape) -> f64 {
    shape.area()
}

// `impl Trait` in RETURN position: "I return some type that implements
// Iterator; you do not need to know which".  Essential for closures and
// iterator chains, whose types cannot be written down.
fn evens_up_to(n: u32) -> impl Iterator<Item = u32> {
    (0..=n).filter(|x| x % 2 == 0)
}

// ---------------------------------------------------------------------------
// Trait objects (dynamic dispatch)
// ---------------------------------------------------------------------------

// A Vec must hold one type; `Box<dyn Shape>` is one type (a fat pointer:
// data pointer + vtable pointer) that can point at any Shape.
fn total_area(shapes: &[Box<dyn Shape>]) -> f64 {
    shapes.iter().map(|s| s.area()).sum()
}

// dyn compatibility (formerly "object safety"): only some traits can be
// used as `dyn Trait`.  Roughly, every method must be callable without
// knowing the concrete type:
//   * no generic methods (a vtable cannot hold infinitely many copies),
//   * no `Self` by value in arguments or return types (size unknown),
//   * no associated consts, no static functions without `self`
//     (unless marked `where Self: Sized`, which excludes them from dyn use).
// `Clone` is not dyn compatible (`fn clone(&self) -> Self`); `Shape` is.
trait Cloner {
    fn duplicate(&self) -> Self
    where
        Self: Sized; // opt this method out of dyn use, keeping the trait dyn compatible
    fn label(&self) -> String;
}

impl Cloner for Circle {
    fn duplicate(&self) -> Self {
        Circle { radius: self.radius }
    }
    fn label(&self) -> String {
        format!("circle r={}", self.radius)
    }
}

// ---------------------------------------------------------------------------
// Supertraits, associated types and consts
// ---------------------------------------------------------------------------

trait HasId {
    fn id(&self) -> u32;
}

impl HasId for Circle {
    fn id(&self) -> u32 {
        1
    }
}

// `Entity: HasId + fmt::Display` means: to implement Entity, a type must
// ALSO implement HasId and Display.  Entity's methods can use theirs.
trait Entity: HasId + fmt::Display {
    fn tag(&self) -> String {
        format!("[{}] {}", self.id(), self) // `self` is Display
    }
}

struct User {
    id: u32,
    name: String,
}

impl HasId for User {
    fn id(&self) -> u32 {
        self.id
    }
}
impl fmt::Display for User {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "user {}", self.name)
    }
}
impl Entity for User {}

// An ASSOCIATED TYPE is a type chosen by each implementor (Iterator::Item is
// the famous one).  Unlike a generic parameter `trait Container<T>`, a type
// can implement the trait only once, and users do not have to name it.
// An ASSOCIATED CONST is a constant per implementor.
trait Container {
    type Item;
    const KIND: &'static str;
    fn items(&self) -> Vec<Self::Item>;
    fn first(&self) -> Option<Self::Item> {
        self.items().into_iter().next()
    }
}

struct Shelf {
    books: Vec<&'static str>,
}

impl Container for Shelf {
    type Item = &'static str;
    const KIND: &'static str = "shelf";
    fn items(&self) -> Vec<&'static str> {
        self.books.clone()
    }
}

// Generic code can use the associated items:
fn summarize<C: Container>(c: &C) -> String
where
    C::Item: fmt::Debug,
{
    format!("{} holding {:?}", C::KIND, c.items())
}

// ---------------------------------------------------------------------------
// Blanket impls, the orphan rule and generic methods
// ---------------------------------------------------------------------------

// A BLANKET impl implements a trait for every type meeting a bound.  The std
// library does this a lot (e.g. every `T: Display` gets `ToString`).
trait Shout {
    fn shout(&self) -> String;
}

impl<T: fmt::Display> Shout for T {
    fn shout(&self) -> String {
        self.to_string().to_uppercase() + "!"
    }
}

// The ORPHAN RULE: you may write `impl Trait for Type` only if the trait or
// the type is defined in your crate.  So `impl fmt::Display for Vec<String>`
// is rejected (both are std's), which keeps two crates from writing
// conflicting impls.  The workaround is the NEWTYPE pattern: wrap the
// foreign type in your own struct.
struct Tags(Vec<String>);

impl fmt::Display for Tags {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "#{}", self.0.join(" #"))
    }
}

// Methods can be generic themselves (this makes the trait not dyn
// compatible, see above).
trait Registry {
    fn register<T: fmt::Debug>(&mut self, key: &str, value: T);
}

impl Registry for HashMap<String, String> {
    fn register<T: fmt::Debug>(&mut self, key: &str, value: T) {
        self.insert(key.to_string(), format!("{value:?}"));
    }
}

// ---------------------------------------------------------------------------
// Disambiguation: two traits with the same method name
// ---------------------------------------------------------------------------

trait Pilot {
    fn fly(&self) -> String;
}
trait Wizard {
    fn fly(&self) -> String;
}
struct Human;
impl Human {
    fn fly(&self) -> String {
        "waving arms".into()
    }
}
impl Pilot for Human {
    fn fly(&self) -> String {
        "this is your captain speaking".into()
    }
}
impl Wizard for Human {
    fn fly(&self) -> String {
        "up!".into()
    }
}

fn main() {
    println!("== Traits and default methods ==");
    let c = Circle { radius: 1.0 };
    let r = Rect { w: 2.0, h: 3.0 };
    println!("{}", c.describe());
    println!("{}", r.describe());

    println!("\n== Generic functions and impl Trait ==");
    println!("bigger: {}", bigger(&c, &r));
    println!("area_of(square): {}", area_of(&Rect { w: 2.0, h: 2.0 }));
    println!("print_all: {}", print_all(&[Circle { radius: 2.0 }]));
    println!("evens_up_to(8): {:?}", evens_up_to(8).collect::<Vec<_>>());

    println!("\n== Trait objects ==");
    let shapes: Vec<Box<dyn Shape>> = vec![Box::new(c), Box::new(r), Box::new(Rect { w: 1.0, h: 1.0 })];
    for s in &shapes {
        println!("  dyn: {}", s.describe());
    }
    println!("total area: {:.3}", total_area(&shapes));
    let cl: &dyn Cloner = &Circle { radius: 4.0 }; // ok: duplicate() is opted out
    println!("dyn Cloner label: {}", cl.label());
    println!("duplicate (static only): {}", Circle { radius: 5.0 }.duplicate().label());

    println!("\n== Supertraits, associated types and consts ==");
    let u = User { id: 7, name: "ada".into() };
    println!("{}", u.tag());
    let shelf = Shelf { books: vec!["Dune", "Emma"] };
    println!("{}; first = {:?}", summarize(&shelf), shelf.first());

    println!("\n== Blanket impls and the orphan rule ==");
    println!("{} {}", "hello".shout(), 42.shout()); // any Display type
    println!("{}", Tags(vec!["rust".into(), "traits".into()]));
    let mut reg = HashMap::new();
    reg.register("point", (1, 2));
    reg.register("list", vec!['a']);
    let mut keys: Vec<_> = reg.iter().collect();
    keys.sort();
    println!("registry: {keys:?}");

    println!("\n== Disambiguation ==");
    let h = Human;
    println!("h.fly()          -> {}", h.fly()); // inherent method wins
    println!("Pilot::fly(&h)   -> {}", Pilot::fly(&h));
    println!("Wizard::fly(&h)  -> {}", <Human as Wizard>::fly(&h)); // fully qualified
}

// ---------------------------------------------------------------------------
// Exercises
// ---------------------------------------------------------------------------
mod exercises {
    #![allow(dead_code, unused_variables)]
    use super::Shape;

    // TODO 1: implement `Shape` for `Triangle` (base * height / 2).  Its
    // name is "triangle".  Keep the default `describe`.
    // Hint: copy the shape of `impl Shape for Rect` and change the bodies.
    pub struct Triangle {
        pub base: f64,
        pub height: f64,
    }

    impl Shape for Triangle {
        fn area(&self) -> f64 {
            todo!("base * height / 2")
        }
        fn name(&self) -> String {
            todo!("return the name")
        }
    }

    // TODO 2: return the name of the shape with the largest area, or None
    // for an empty slice.
    // Hint: `max_by(|a, b| a.area().total_cmp(&b.area()))`.
    pub fn largest(shapes: &[Box<dyn Shape>]) -> Option<String> {
        todo!("find the largest area")
    }

    // TODO 3: a trait with an associated const and a default method.
    // Give `Animal` a default method `speak(&self) -> String` returning
    // "<name> says <SOUND>", e.g. "Rex says woof".  Then fill in `Dog`.
    // Hint: a default method can use `Self::SOUND` and `self.name()`.
    pub trait Animal {
        const SOUND: &'static str;
        fn name(&self) -> String;
        fn speak(&self) -> String {
            todo!("use Self::SOUND and self.name()")
        }
    }

    pub struct Dog {
        pub name: String,
    }

    impl Animal for Dog {
        const SOUND: &'static str = "woof";
        fn name(&self) -> String {
            todo!("return the dog's name")
        }
    }

    // TODO 4: write a generic function that returns the maximum of a slice
    // of ANY type that can be compared and copied, or None if empty.
    // max_of(&[3, 9, 2]) == Some(9); max_of(&['a', 'z']) == Some('z').
    // Hint: the bound `T: PartialOrd + Copy`; loop and keep the best.
    pub fn max_of<T: PartialOrd + Copy>(items: &[T]) -> Option<T> {
        todo!("find the maximum")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn default_and_overridden_methods() {
        assert_eq!(Circle { radius: 1.0 }.describe(), "circle with area 3.14");
        assert_eq!(Rect { w: 2.0, h: 3.0 }.describe(), "2x3 rectangle");
    }

    #[test]
    fn dyn_dispatch_sums_areas() {
        let shapes: Vec<Box<dyn Shape>> = vec![Box::new(Rect { w: 2.0, h: 3.0 }), Box::new(Rect { w: 1.0, h: 1.0 })];
        assert_eq!(total_area(&shapes), 7.0);
    }

    #[test]
    fn associated_items_and_supertraits() {
        let shelf = Shelf { books: vec!["A"] };
        assert_eq!(summarize(&shelf), "shelf holding [\"A\"]");
        assert_eq!(User { id: 3, name: "x".into() }.tag(), "[3] user x");
    }

    #[test]
    fn blanket_newtype_and_disambiguation() {
        assert_eq!("hi".shout(), "HI!");
        assert_eq!(Tags(vec!["a".into(), "b".into()]).to_string(), "#a #b");
        assert_eq!(<Human as Pilot>::fly(&Human), "this is your captain speaking");
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_triangle() {
        let t = Triangle { base: 4.0, height: 3.0 };
        assert_eq!(t.area(), 6.0);
        assert_eq!(t.describe(), "triangle with area 6.00");
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_largest() {
        let shapes: Vec<Box<dyn Shape>> =
            vec![Box::new(Rect { w: 1.0, h: 1.0 }), Box::new(Circle { radius: 1.0 }), Box::new(Rect { w: 1.0, h: 3.0 })];
        assert_eq!(largest(&shapes), Some("circle".to_string()));
        assert_eq!(largest(&[]), None);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_animal() {
        let rex = Dog { name: "Rex".into() };
        assert_eq!(rex.speak(), "Rex says woof");
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_max_of() {
        assert_eq!(max_of(&[3, 9, 2]), Some(9));
        assert_eq!(max_of(&['a', 'z', 'm']), Some('z'));
        assert_eq!(max_of::<f64>(&[]), None);
    }
}
