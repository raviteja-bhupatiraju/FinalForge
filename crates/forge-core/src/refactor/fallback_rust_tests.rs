//! Rust fallbacks: import sorting, extract and inline variable (`fallback`).

use super::fallback;
use super::test_support::run;
#[test]
fn rust_imports_sort_within_a_group_and_drop_duplicates() {
    let src = "use std::io;\nuse crate::b;\nuse serde::Serialize;\nuse std::fmt;\nuse std::io;\nuse anyhow::Result;\n\nuse zed::Z;\nuse alpha::A;\n\nfn main() {}\n";
    let out = run(src, fallback::organize_rust_imports(src).unwrap());
    assert_eq!(
        out,
        "use std::fmt;\nuse std::io;\nuse anyhow::Result;\nuse serde::Serialize;\nuse crate::b;\n\nuse alpha::A;\nuse zed::Z;\n\nfn main() {}\n"
    );
}

#[test]
fn rust_imports_already_in_order_give_no_edit() {
    let src = "use std::fmt;\nuse std::io;\n\nfn main() {}\n";
    assert!(fallback::organize_rust_imports(src).unwrap().is_empty());
}

#[test]
fn rust_imports_keep_crlf_and_indentation_in_modules() {
    let src = "mod m {\r\n    use b::B;\r\n    use a::A;\r\n}\r\n";
    let out = run(src, fallback::organize_rust_imports(src).unwrap());
    assert_eq!(out, "mod m {\r\n    use a::A;\r\n    use b::B;\r\n}\r\n");
}

#[test]
fn rust_imports_with_attributes_comments_or_errors_are_left_alone() {
    let src = "use b::B;\n#[cfg(test)]\nuse a::A;\nfn main() {}\n";
    assert!(
        fallback::organize_rust_imports(src).unwrap().is_empty(),
        "an attribute ends the group"
    );
    let src = "use b::B; // keep\nuse a::A;\n";
    assert!(fallback::organize_rust_imports(src).unwrap().is_empty());
    assert!(fallback::organize_rust_imports("use b::;;; fn (").is_err());
}

#[test]
fn pub_use_sorts_by_its_path() {
    let src = "pub use z::Z;\nuse a::A;\n";
    assert_eq!(
        run(src, fallback::organize_rust_imports(src).unwrap()),
        "use a::A;\npub use z::Z;\n"
    );
}

fn extract(src: &str, sel: &str, name: &str) -> Result<String, String> {
    let at = src.find(sel).expect("selection in source");
    fallback::extract_variable_rust(src, at, at + sel.len(), name).map(|e| run(src, e))
}

#[test]
fn extract_variable_puts_a_let_before_the_statement() {
    let src = "fn main() {\n    let total = price(1) * 3 + tax;\n}\n";
    assert_eq!(
        extract(src, "price(1) * 3", "sub").unwrap(),
        "fn main() {\n    let sub = price(1) * 3;\n    let total = sub + tax;\n}\n"
    );
}

#[test]
fn extract_variable_takes_a_backward_selection_and_refuses_a_bad_one() {
    let src = "fn main() {\n    let total = price(1) * 3 + tax;\n}\n";
    let at = src.find("price(1) * 3").unwrap();
    let end = at + "price(1) * 3".len();
    assert_eq!(
        fallback::extract_variable_rust(src, end, at, "sub").map(|e| run(src, e)),
        extract(src, "price(1) * 3", "sub")
    );
    assert!(fallback::extract_variable_rust(src, at, src.len() + 10, "sub").is_err());
}

#[test]
fn extract_variable_from_a_call_argument() {
    let src = "fn f() {\n    foo(1 + 2, 3);\n}\n";
    assert_eq!(
        extract(src, "1 + 2", "n").unwrap(),
        "fn f() {\n    let n = 1 + 2;\n    foo(n, 3);\n}\n"
    );
}

#[test]
fn extract_variable_in_an_if_condition_and_with_tabs_and_crlf() {
    let src = "fn f() {\r\n\tif a > compute() {\r\n\t}\r\n}\r\n";
    assert_eq!(
        extract(src, "compute()", "c").unwrap(),
        "fn f() {\r\n\tlet c = compute();\r\n\tif a > c {\r\n\t}\r\n}\r\n"
    );
}

#[test]
fn extract_variable_refuses_when_unsafe() {
    // Conditional evaluation.
    assert!(
        extract("fn f() { a && b(); }\n", "b()", "x")
            .unwrap_err()
            .contains("conditionally")
    );
    // Inside a closure, a loop, a match arm, a macro.
    assert!(extract("fn f() { let c = || g(); }\n", "g()", "x").is_err());
    assert!(extract("fn f() { while ok() { h(); } }\n", "ok()", "x").is_err());
    assert!(extract("fn f() { match v { 1 => k(), _ => 0 }; }\n", "k()", "x").is_err());
    assert!(extract("fn f() { println!(\"{}\", g()); }\n", "g()", "x").is_err());
    // An earlier effect would be reordered.
    assert!(
        extract("fn f() { foo(a(), b()); }\n", "b()", "x")
            .unwrap_err()
            .contains("order")
    );
    // A place, a half expression, a bad or taken name.
    assert!(extract("fn f() { g(self.x); }\n", "self.x", "x").is_err());
    assert!(extract("fn f() { g(1 + 2); }\n", "1 +", "x").is_err());
    assert!(extract("fn f() { g(1 + 2); }\n", "1 + 2", "fn").is_err());
    assert!(
        extract("fn f() { let x = 1; g(1 + 2); }\n", "1 + 2", "x")
            .unwrap_err()
            .contains("already used")
    );
    // Not in a function.
    assert!(extract("const A: u32 = 1 + 2;\n", "1 + 2", "x").is_err());
}

fn inline(src: &str, at: &str) -> Result<String, String> {
    let caret = src.find(at).expect("caret text");
    fallback::inline_variable_rust(src, caret).map(|e| run(src, e))
}

#[test]
fn inline_variable_with_one_use_in_the_next_statement() {
    let src = "fn f() {\n    let n = a + b;\n    g(n * 2);\n}\n";
    assert_eq!(
        inline(src, "n = ").unwrap(),
        "fn f() {\n    g((a + b) * 2);\n}\n"
    );
}

#[test]
fn inline_variable_from_a_use_and_atomic_values_get_no_parens() {
    let src = "fn f() {\n    let n = compute(1);\n    g(n);\n}\n";
    assert_eq!(
        inline(src, "n)").unwrap(),
        "fn f() {\n    g(compute(1));\n}\n"
    );
}

#[test]
fn inline_a_constant_in_every_use() {
    let src = "fn f() {\n    let k = 2 * 8;\n    a(k);\n    b(k + 1);\n}\n";
    assert_eq!(
        inline(src, "k =").unwrap(),
        "fn f() {\n    a((2 * 8));\n    b((2 * 8) + 1);\n}\n"
    );
}

#[test]
fn inline_variable_refuses_when_unsure() {
    // Computed value, two uses.
    assert!(
        inline(
            "fn f() {\n    let n = g();\n    a(n);\n    b(n);\n}\n",
            "n ="
        )
        .unwrap_err()
        .contains("2 times")
    );
    // A statement in between.
    assert!(
        inline(
            "fn f() {\n    let n = g();\n    h();\n    a(n);\n}\n",
            "n ="
        )
        .unwrap_err()
        .contains("order")
    );
    // Mutable, annotated, never used, shadowed, in a macro, in a closure.
    assert!(
        inline("fn f() {\n    let mut n = 1;\n    a(n);\n}\n", "n =")
            .unwrap_err()
            .contains("mutable")
    );
    assert!(
        inline("fn f() {\n    let n: u8 = 1;\n    a(n);\n}\n", "n:")
            .unwrap_err()
            .contains("annotation")
    );
    assert!(
        inline("fn f() {\n    let n = 1;\n}\n", "n =")
            .unwrap_err()
            .contains("never used")
    );
    assert!(
        inline(
            "fn f() {\n    let n = 1;\n    let n = 2;\n    a(n);\n}\n",
            "n = 1"
        )
        .is_err()
    );
    assert!(
        inline(
            "fn f() {\n    let n = g();\n    println!(\"{}\", n);\n}\n",
            "n ="
        )
        .is_err()
    );
    assert!(
        inline(
            "fn f() {\n    let n = g();\n    let c = || n + 1;\n}\n",
            "n ="
        )
        .is_err()
    );
    assert!(inline("fn f() {\n    let n = 1;\n    let p = P { n };\n}\n", "n =").is_err());
    // Caret not on a variable.
    assert!(inline("fn f() {\n    let n = 1;\n    a(n);\n}\n", "fn f").is_err());
}
