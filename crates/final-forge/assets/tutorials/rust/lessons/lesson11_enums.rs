//! # Lesson 11: Enums and match
//!
//! An `enum` is a type whose value is exactly one of several *variants*. In
//! C or Java an enum is a list of named constants. A Rust enum is much more:
//! each variant can carry its own data, with its own shape. This is called a
//! *sum type*, *tagged union* or *algebraic data type*, and it is one of the
//! features Rust programmers miss most in other languages.
//!
//! ```text
//! enum Shape {
//!     Circle { radius: f64 },       // struct-like variant
//!     Rect(f64, f64),               // tuple-like variant
//!     Point,                        // unit variant
//! }
//! ```
//!
//! You take an enum apart with `match`, which compares a value against
//! patterns from top to bottom and runs the first arm that matches. Two
//! properties make it safe:
//!
//! * **Exhaustiveness**: the compiler rejects a `match` that does not cover
//!   every variant. Add a variant later and every `match` that forgot it
//!   becomes a compile error pointing at the code to update.
//! * **Binding**: patterns pull the data out of the variant into variables,
//!   so you can only reach a variant's data when you know it is that variant.
//!
//! The standard library's two most important types are enums: `Option<T>`
//! (`Some(T)` or `None`, replacing null) and `Result<T, E>` (`Ok(T)` or
//! `Err(E)`, replacing exceptions). Lesson 13 covers them; lesson 12 covers
//! every kind of pattern.

// == Simple enums ==

/// A C-like enum: variants without data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    North,
    East,
    South,
    West,
}

impl Direction {
    /// Methods work on enums exactly as on structs.
    fn turn_right(self) -> Direction {
        match self {
            Direction::North => Direction::East,
            Direction::East => Direction::South,
            Direction::South => Direction::West,
            Direction::West => Direction::North,
        }
    }

    fn opposite(self) -> Direction {
        self.turn_right().turn_right()
    }

    /// Associated constant: all variants, handy for iteration.
    const ALL: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];
}

/// C-like enums can have explicit discriminants and be cast to integers.
#[derive(Debug, Clone, Copy)]
#[repr(u16)]
enum HttpStatus {
    Ok = 200,
    NotFound = 404,
    Teapot = 418,
}

fn simple_enums() {
    println!("== Simple enums ==");
    let d = Direction::North;
    println!("{d:?} -> turn right -> {:?}", d.turn_right());
    println!("opposite of East is {:?}", Direction::East.opposite());
    // `use` can bring variants into scope to save typing.
    use Direction::*;
    for dir in Direction::ALL {
        let arrow = match dir {
            North => '^',
            East => '>',
            South => 'v',
            West => '<',
        };
        print!("{dir:?}={arrow} ");
    }
    println!();
    let codes: Vec<u16> = [HttpStatus::Ok, HttpStatus::NotFound, HttpStatus::Teapot]
        .iter()
        .map(|s| *s as u16)
        .collect();
    println!("HTTP status codes: {codes:?}");
}

// == Enums with data ==

#[derive(Debug, Clone, PartialEq)]
enum Shape {
    Circle { radius: f64 },
    Rect(f64, f64),
    Triangle { a: f64, b: f64, c: f64 },
    Point,
}

impl Shape {
    fn area(&self) -> f64 {
        match self {
            // Struct-like variants bind fields by name...
            Shape::Circle { radius } => std::f64::consts::PI * radius * radius,
            // ...tuple-like variants by position.
            Shape::Rect(w, h) => w * h,
            Shape::Triangle { a, b, c } => {
                // Heron's formula; an arm can be a whole block.
                let s = (a + b + c) / 2.0;
                (s * (s - a) * (s - b) * (s - c)).sqrt()
            }
            Shape::Point => 0.0,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Shape::Circle { .. } => "circle", // `..` ignores the fields
            Shape::Rect(..) => "rectangle",
            Shape::Triangle { .. } => "triangle",
            Shape::Point => "point",
        }
    }
}

fn shapes() {
    println!("== Enums with data ==");
    let shapes = vec![
        Shape::Circle { radius: 1.0 },
        Shape::Rect(2.0, 3.0),
        Shape::Triangle { a: 3.0, b: 4.0, c: 5.0 },
        Shape::Point,
    ];
    for s in &shapes {
        println!("{:<9} area {:>6.3}  {s:?}", s.name(), s.area());
    }
    let total: f64 = shapes.iter().map(Shape::area).sum();
    println!("total area {total:.3}");
    // Every variant is the same type, so they share one Vec. The enum's
    // size is that of its largest variant plus a tag.
    println!("size_of::<Shape>() = {} bytes", std::mem::size_of::<Shape>());
}

// == A message enum: modeling events ==
//
// Enums are the natural way to model "one of these things happened". Each
// variant carries exactly the data that makes sense for it, and impossible
// combinations (a key press with mouse coordinates) cannot be represented.

#[derive(Debug)]
enum Event {
    KeyPress(char),
    Click { x: i32, y: i32 },
    Resize { width: u32, height: u32 },
    Paste(String),
    Quit,
}

/// Describes an event. Match arms can test values (`'q'`) and conditions
/// (`if ...` guards, detailed in lesson 12), and `_` matches anything.
fn describe(event: &Event) -> String {
    match event {
        Event::KeyPress('q') => "quit key".to_string(),
        Event::KeyPress(c) if c.is_ascii_digit() => format!("digit {c}"),
        Event::KeyPress(c) => format!("key {c:?}"),
        Event::Click { x, y } if *x < 0 || *y < 0 => "click outside the window".to_string(),
        Event::Click { x, y } => format!("click at ({x}, {y})"),
        Event::Resize { width, height } => format!("resize to {width}x{height}"),
        Event::Paste(text) => format!("paste of {} chars", text.chars().count()),
        Event::Quit => "quit".to_string(),
    }
}

fn events() {
    println!("== Modeling events ==");
    let events = [
        Event::KeyPress('a'),
        Event::KeyPress('7'),
        Event::KeyPress('q'),
        Event::Click { x: 10, y: 20 },
        Event::Click { x: -1, y: 5 },
        Event::Resize { width: 800, height: 600 },
        Event::Paste(String::from("héllo")),
        Event::Quit,
    ];
    for e in &events {
        println!("{:<35} <- {e:?}", describe(e));
    }
}

// == match is an expression; if let for one case ==

/// A recursive enum: an expression tree. `Box` (lesson 23) puts the
/// children on the heap, which a recursive type needs to have a known size.
#[derive(Debug)]
enum Expr {
    Num(i64),
    Add(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
    Neg(Box<Expr>),
}

fn eval(e: &Expr) -> i64 {
    match e {
        Expr::Num(n) => *n,
        Expr::Add(a, b) => eval(a) + eval(b),
        Expr::Mul(a, b) => eval(a) * eval(b),
        Expr::Neg(a) => -eval(a),
    }
}

fn expressions() {
    println!("== Recursive enums ==");
    use Expr::*;
    // (2 + 3) * -4
    let e = Mul(Box::new(Add(Box::new(Num(2)), Box::new(Num(3)))), Box::new(Neg(Box::new(Num(4)))));
    println!("eval((2 + 3) * -4) = {}", eval(&e));

    // When only one variant interests you, `if let` is shorter than match.
    let shape = Shape::Rect(2.0, 5.0);
    if let Shape::Rect(w, h) = shape {
        println!("a rectangle {w} by {h}");
    }
    // And `matches!` gives a bool.
    println!("is the shape a circle? {}", matches!(shape, Shape::Circle { .. }));
}

fn main() {
    simple_enums();
    shapes();
    events();
    expressions();
}

// == Exercises ==
//
// Used only by the tests; the stubs ignore their parameters.
#[allow(dead_code, unused_variables)]
mod exercises {
    /// A coin, for the exercises.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum Coin {
        Penny,
        Nickel,
        Dime,
        Quarter,
    }

    impl Coin {
        /// TODO: return the value of the coin in cents (1, 5, 10, 25),
        /// with a `match` on `self`.
        pub fn cents(self) -> u32 {
            todo!("match on self")
        }
    }

    /// TODO: return the total value in cents of a slice of coins.
    /// `total_cents(&[Coin::Quarter, Coin::Dime])` is 35.
    ///
    /// Hint: loop and call `cents()` on each coin.
    pub fn total_cents(coins: &[Coin]) -> u32 {
        todo!("sum the coins")
    }

    /// A traffic light.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum Light {
        Red,
        Yellow,
        Green,
    }

    impl Light {
        /// TODO: the light that comes after this one: Green -> Yellow ->
        /// Red -> Green.
        pub fn next(self) -> Light {
            todo!("match on self")
        }
    }

    /// A command for a drawing robot.
    #[derive(Debug, Clone, PartialEq)]
    pub enum Command {
        Forward(i32),
        Turn { degrees: i32 },
        Say(String),
        Stop,
    }

    /// TODO: run the commands and return the total distance moved forward
    /// and the total turning angle, stopping at the first `Stop` (commands
    /// after it are ignored). `Say` does not move.
    /// `[Forward(10), Turn { degrees: 90 }, Forward(5), Stop, Forward(100)]`
    /// gives `(15, 90)`.
    ///
    /// Hint: `for cmd in commands { match cmd { ... Command::Stop => break, } }`.
    pub fn run(commands: &[Command]) -> (i32, i32) {
        todo!("match each command")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn direction_methods() {
        assert_eq!(Direction::North.turn_right(), Direction::East);
        assert_eq!(Direction::West.turn_right(), Direction::North);
        assert_eq!(Direction::South.opposite(), Direction::North);
        assert_eq!(HttpStatus::NotFound as u16, 404);
    }

    #[test]
    fn shape_areas() {
        assert_eq!(Shape::Rect(2.0, 3.0).area(), 6.0);
        assert_eq!(Shape::Triangle { a: 3.0, b: 4.0, c: 5.0 }.area(), 6.0);
        assert_eq!(Shape::Point.area(), 0.0);
        assert!((Shape::Circle { radius: 1.0 }.area() - std::f64::consts::PI).abs() < 1e-12);
        assert_eq!(Shape::Rect(1.0, 1.0).name(), "rectangle");
    }

    #[test]
    fn event_descriptions() {
        assert_eq!(describe(&Event::KeyPress('q')), "quit key");
        assert_eq!(describe(&Event::KeyPress('5')), "digit 5");
        assert_eq!(describe(&Event::Click { x: 1, y: 2 }), "click at (1, 2)");
        assert_eq!(describe(&Event::Click { x: 1, y: -2 }), "click outside the window");
        assert_eq!(describe(&Event::Paste("añ".into())), "paste of 2 chars");
    }

    #[test]
    fn expression_tree() {
        use Expr::*;
        let e = Add(Box::new(Num(1)), Box::new(Mul(Box::new(Num(2)), Box::new(Num(3)))));
        assert_eq!(eval(&e), 7);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_coins() {
        assert_eq!(Coin::Penny.cents(), 1);
        assert_eq!(Coin::Quarter.cents(), 25);
        assert_eq!(total_cents(&[Coin::Quarter, Coin::Dime]), 35);
        assert_eq!(total_cents(&[Coin::Nickel, Coin::Penny, Coin::Penny]), 7);
        assert_eq!(total_cents(&[]), 0);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_light() {
        assert_eq!(Light::Green.next(), Light::Yellow);
        assert_eq!(Light::Yellow.next(), Light::Red);
        assert_eq!(Light::Red.next(), Light::Green);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_run() {
        use Command::*;
        let cmds = [
            Forward(10),
            Say("hi".into()),
            Turn { degrees: 90 },
            Forward(5),
            Stop,
            Forward(100),
        ];
        assert_eq!(run(&cmds), (15, 90));
        assert_eq!(run(&[Turn { degrees: -45 }, Turn { degrees: 10 }]), (0, -35));
        assert_eq!(run(&[]), (0, 0));
    }
}
