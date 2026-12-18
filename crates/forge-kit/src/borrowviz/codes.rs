//! The borrow-checker errors the explainer knows: their shape and their text.

/// What an error's story draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A borrow from where it starts to its last use, and the point that conflicts with it.
    Region,
    /// A move and the later use of the moved value.
    Move,
    /// One point (and the related locations).
    Single,
}

/// An error code the explainer knows: `{var}` in `summary` is replaced by the variable's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeInfo {
    pub code: &'static str,
    pub shape: Shape,
    pub summary: &'static str,
    pub tip: &'static str,
}

/// The table (extend it here).
pub const CODES: &[CodeInfo] = &[
    CodeInfo {
        code: "E0373",
        shape: Shape::Single,
        summary: "a closure may outlive this function but borrows `{var}`",
        tip: "Add `move` before the closure so it owns what it uses.",
    },
    CodeInfo {
        code: "E0382",
        shape: Shape::Move,
        summary: "`{var}` was moved earlier and is used again here",
        tip: "Borrow it instead of moving it, clone it before the move, or make the type `Copy`.",
    },
    CodeInfo {
        code: "E0499",
        shape: Shape::Region,
        summary: "`{var}` is borrowed mutably twice at the same time",
        tip: "End the first mutable borrow (its last use) before the second one starts.",
    },
    CodeInfo {
        code: "E0502",
        shape: Shape::Region,
        summary: "`{var}` is borrowed mutably and shared at the same time",
        tip: "Finish using the first borrow before the conflicting one starts.",
    },
    CodeInfo {
        code: "E0503",
        shape: Shape::Region,
        summary: "`{var}` is used while it is borrowed mutably",
        tip: "Use the value before the mutable borrow starts or after its last use.",
    },
    CodeInfo {
        code: "E0505",
        shape: Shape::Region,
        summary: "`{var}` is moved while it is still borrowed",
        tip: "Let the borrow end (its last use) before the move, or clone the value.",
    },
    CodeInfo {
        code: "E0506",
        shape: Shape::Region,
        summary: "`{var}` is assigned while it is borrowed",
        tip: "Assign after the borrow's last use, or keep the borrow in a smaller block.",
    },
    CodeInfo {
        code: "E0507",
        shape: Shape::Single,
        summary: "`{var}` is moved out of a borrow",
        tip: "Clone it, borrow it, or take it with `std::mem::take` or `Option::take`.",
    },
    CodeInfo {
        code: "E0596",
        shape: Shape::Single,
        summary: "`{var}` is borrowed mutably but is not declared mutable",
        tip: "Declare the binding with `let mut`, or take `&mut` where it comes from.",
    },
    CodeInfo {
        code: "E0597",
        shape: Shape::Region,
        summary: "`{var}` does not live long enough for a borrow used later",
        tip: "Declare the value in an outer scope so it outlives the borrow, or return an owned value.",
    },
];

/// The table's entry for `code`.
pub fn code_info(code: &str) -> Option<&'static CodeInfo> {
    CODES.iter().find(|c| c.code == code)
}
