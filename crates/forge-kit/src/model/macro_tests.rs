//! Types declared through macros: wrappers (`bitflags!`, `cfg_if!`) and
//! the project's own `macro_rules!` macros.

use super::macros;
use super::rust::parse_text;
use super::*;

fn names(fm: &FileModel) -> Vec<String> {
    fm.types.iter().map(|t| t.name.clone()).collect()
}

fn find<'a>(fm: &'a FileModel, name: &str) -> &'a TypeDecl {
    fm.types
        .iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("no type {name} in {:?}", names(fm)))
}

#[test]
fn wrapper_macro_declares_a_struct() {
    let src = "use bitflags::bitflags;\n\nbitflags! {\n    #[derive(Debug, Clone, Copy)]\n    pub struct Flags: u32 {\n        const A = 1;\n        const B = 2;\n    }\n}\n";
    let fm = parse_text("app", src);
    let t = find(&fm, "Flags");
    assert_eq!(t.kind(), TypeKind::Struct);
    assert!(t.from_macro);
    assert!(t.vis.is_public());
    assert_eq!(t.derives, vec!["Debug", "Clone", "Copy"]);
    assert_eq!(t.fields[0].ty, "u32");
    // Click-to-source lands on the invocation.
    assert_eq!(t.span.start.line, 2);
    assert_eq!(t.name_span.start.line, 2);
    assert_eq!(t.span.end.line, 8);
    assert!(t.body_span.is_none());
}

#[test]
fn a_ccl_form_macro_declares_the_form_struct_with_its_components() {
    let src = "ccl::form! {\n    /// The form's components.\n    pub MainForm in \"main_form.rfm\" {\n        TaskEdit: Edit,\n        AddButton: Button,\n    }\n}\n";
    let fm = parse_text("app", src);
    let t = find(&fm, "MainForm");
    assert!(t.from_macro && t.vis.is_public());
    let fields: Vec<(&str, &str)> = t
        .fields
        .iter()
        .map(|f| (f.name.as_str(), f.ty.as_str()))
        .collect();
    assert_eq!(fields, [("TaskEdit", "Edit"), ("AddButton", "Button")]);
}

#[test]
fn cfg_if_branches_are_read() {
    let src = "cfg_if! {\n    if #[cfg(unix)] {\n        struct A;\n    } else {\n        struct B;\n        fn helper() {}\n    }\n}\n";
    let fm = parse_text("app", src);
    assert_eq!(names(&fm), vec!["A", "B"]);
    assert_eq!(fm.functions.len(), 1);
}

#[test]
fn wrapper_without_items_is_ignored() {
    let fm = parse_text(
        "app",
        "thread_local! { static X: u32 = 1; }\nlazy_static! { static ref Y: Vec<u8> = Vec::new(); }\n",
    );
    assert!(fm.types.is_empty());
}

#[test]
fn macro_rules_generates_structs_for_each_invocation() {
    let src = r#"
macro_rules! record {
    ($name:ident { $($f:ident : $t:ty),* }) => {
        #[derive(Debug, Clone)]
        pub struct $name { $(pub $f: $t),* }
    };
}
record!(Person { name: String, age: u32 });
record! { Point { x: f64, y: std::collections::HashMap<String, f64> } }
record![Empty {}];
"#;
    let fm = parse_text("app", src);
    assert_eq!(names(&fm), vec!["Person", "Point", "Empty"]);
    let p = find(&fm, "Person");
    assert_eq!(p.fields.len(), 2);
    assert_eq!(p.fields[1].ty, "u32");
    assert_eq!(p.derives, vec!["Debug", "Clone"]);
    assert!(p.from_macro);
    assert_eq!(p.span.start.line, 7);
    let pt = find(&fm, "Point");
    assert_eq!(pt.fields[1].ty, "std::collections::HashMap<String, f64>");
    assert_eq!(pt.span.start.line, 8);
    assert!(find(&fm, "Empty").fields.is_empty());
}

#[test]
fn nested_repetitions_expand() {
    let src = r#"
macro_rules! groups {
    ($($g:ident { $($f:ident : $t:ty),* $(,)? })*) => {
        $( pub struct $g { $( pub $f: $t ),* } )*
    };
}
groups! {
    A { x: u8, y: Vec<u16>, }
    B { z: bool }
    C { }
}
"#;
    let fm = parse_text("app", src);
    assert_eq!(names(&fm), vec!["A", "B", "C"]);
    assert_eq!(find(&fm, "A").fields.len(), 2);
    assert_eq!(find(&fm, "A").fields[1].ty, "Vec<u16>");
    assert_eq!(find(&fm, "B").fields[0].name, "z");
    assert!(find(&fm, "C").fields.is_empty());
}

#[test]
fn macro_generates_enum_impl_and_trait_impls() {
    let src = r#"
trait Named { fn name(&self) -> String; }
struct A; struct B; struct C;
macro_rules! impl_named {
    ($($t:ty),*) => {
        $( impl Named for $t { fn name(&self) -> String { stringify!($t).to_string() } } )*
    };
}
impl_named!(A, B, C);
macro_rules! make_enum {
    ($vis:vis $n:ident : $($v:ident),+ $(,)?) => {
        #[derive(Clone, Copy)]
        $vis enum $n { $($v),+ }
        impl $n { pub fn all() -> Vec<$n> { vec![$($n::$v),+] } }
    };
}
make_enum!(pub Color: Red, Green, Blue);
"#;
    let fm = parse_text("app", src);
    let impls: Vec<(&str, Option<&str>)> = fm
        .impls
        .iter()
        .map(|i| (i.self_name.as_str(), i.trait_ty.as_deref()))
        .collect();
    assert_eq!(
        impls,
        vec![
            ("A", Some("Named")),
            ("B", Some("Named")),
            ("C", Some("Named")),
            ("Color", None)
        ]
    );
    let c = find(&fm, "Color");
    assert_eq!(c.kind(), TypeKind::Enum);
    assert!(c.vis.is_public());
    assert_eq!(c.variants.len(), 3);
    assert_eq!(c.derives, vec!["Clone", "Copy"]);
    assert_eq!(fm.impls[3].methods[0].name, "all");
    assert!(!find(&fm, "A").from_macro);
}

#[test]
fn macro_defined_after_use_is_found() {
    let src = "make!(Late);\nmacro_rules! make { ($n:ident) => { struct $n; }; }\nmod inner { make!(Deep); }\n";
    let fm = parse_text("app", src);
    assert_eq!(names(&fm), vec!["Late", "Deep"]);
    assert_eq!(find(&fm, "Deep").module, "app::inner");
}

#[test]
fn macros_invoking_macros_stop_at_the_depth_limit() {
    // Endless recursion: bounded, and what was generated still shows.
    let src = r#"
macro_rules! forever { ($n:ident) => { struct $n; forever!($n); }; }
forever!(Loop);
macro_rules! grow { ($($x:tt)*) => { struct G; grow!($($x)* x); }; }
grow!(a);
"#;
    let fm = parse_text("app", src);
    assert_eq!(names(&fm), vec!["Loop", "G"]);

    // A bounded chain through several macros works.
    let src = r#"
macro_rules! inner { ($n:ident) => { pub struct $n(u8); }; }
macro_rules! outer { ($n:ident) => { inner!($n); }; }
macro_rules! outest { ($n:ident) => { outer!($n); }; }
outest!(Chained);
"#;
    assert_eq!(names(&parse_text("app", src)), vec!["Chained"]);
}

#[test]
fn malformed_macros_do_not_panic() {
    for src in [
        "macro_rules! bad { ($x:ident => { struct $x; }\nbad!(A);\n",
        "macro_rules! bad { ($x:ident) => { struct $x $( ; }; }\nbad!(A);\n",
        "macro_rules! bad { ($($x:ident),*) => { $( struct $x; )* }; }\nbad!(A B);\nbad!(;;;);\n",
        "macro_rules! bad { ($($x:ident)*) => { $( struct $y; )* }; }\nbad!(A);\n",
        "macro_rules! bad { () => { $( struct A; )* }; }\nbad!();\n",
        "macro_rules! bad { ($x) => {}; }\nbad!(1);\nbad!(",
        "macro_rules! bad { ($x:ident) => { struct $x { $($x),* } }; }\nbad!(A);\n",
        "unknown!{ struct 'a \"unterminated }\n",
        "macro_rules! m { ($t:ty) => { struct S($t); }; }\nm!(Vec<<<<);\nm!(((((((((((((((((((((((((((((())))))))))))))))))))))))))))));\n",
        "macro_rules! m { ($($a:ident)+) => { struct S; }; }\nm!();\n",
    ] {
        let _ = parse_text("app", src);
    }
}

#[test]
fn expander_limits_the_output() {
    // 3 levels of 100-fold repetition would be a million tokens.
    let src = r#"
macro_rules! big { ($($a:tt)*) => { $( $( $( struct X; )* )* )* }; }
"#;
    let defs = macros::collect_defs(src);
    assert_eq!(defs.len(), 1);
    let args = macros::tokenize("a").unwrap();
    assert!(macros::expand(&defs[0], &args).is_none());

    let src = "macro_rules! dup { ($($a:tt)*) => { $($a)* $($a)* }; }";
    let defs = macros::collect_defs(src);
    let args = macros::tokenize(&"x ".repeat(120_000)).unwrap();
    assert!(macros::expand(&defs[0], &args).is_none());
}

#[test]
fn many_invocations_are_capped() {
    let mut src = String::from("macro_rules! m { ($n:ident) => { struct $n; }; }\n");
    for i in 0..(macros::MAX_EXPANSIONS + 50) {
        src.push_str(&format!("m!(T{i});\n"));
    }
    let fm = parse_text("app", &src);
    assert_eq!(fm.types.len(), macros::MAX_EXPANSIONS);
}

#[test]
fn macros_of_other_files_of_the_crate_are_used() {
    let dir = std::env::temp_dir().join(format!("forge-macro-test-{}", std::process::id()));
    let src = dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        src.join("macros.rs"),
        "macro_rules! entity { ($n:ident) => { pub struct $n { pub id: u64 } }; }\n",
    )
    .unwrap();
    let lib = src.join("lib.rs");
    let text = "#[macro_use]\nmod macros;\nentity!(User);\n";
    std::fs::write(&lib, text).unwrap();
    let fm = super::rust::parse_rust(
        &SourceFile {
            path: lib,
            crate_name: "demo".into(),
            module: "demo".into(),
        },
        text,
    );
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(names(&fm), vec!["User"]);
    assert_eq!(find(&fm, "User").fields[0].ty, "u64");
}

#[test]
fn matcher_fragments_and_separators() {
    let run = |def: &str, call: &str| -> Option<String> {
        let d = macros::collect_defs(def);
        let args = macros::tokenize(call)?;
        Some(macros::render(&macros::expand(d.first()?, &args)?))
    };
    // expr stops at the literal separator; tt, lifetime, literal, block, vis.
    let out = run(
        "macro_rules! m { ($a:expr => $b:expr; $l:lifetime $lit:literal $blk:block $v:vis) => { f($a, $b, $l, $lit, $blk, $v) }; }",
        "1 + 2 => g(3, 4); 'a -5 { x } pub(crate)",
    )
    .unwrap();
    assert!(
        out.contains("1 + 2")
            && out.contains("g(3, 4)")
            && out.contains("'a")
            && out.contains("-5")
    );
    // $crate and a mismatching rule falling through to the next.
    let out = run(
        "macro_rules! m { (one $x:ident) => { $crate::a::$x }; (two $x:ident) => { $x }; }",
        "two foo",
    )
    .unwrap();
    assert_eq!(out.trim(), "foo");
    assert!(run("macro_rules! m { (one) => {}; }", "two").is_none());
    // Optional parts and separators.
    let out = run(
        "macro_rules! m { ($($k:ident = $v:expr),* $(,)?) => { [$(($k, $v)),*] }; }",
        "a = 1, b = f(2, 3),",
    )
    .unwrap();
    assert!(out.contains("(a, 1)") && out.contains("(b, f(2, 3))"));
}
