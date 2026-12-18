//! The OCaml project templates (File > New Items > OCaml): the common set (Console Application, Library,
//! Unit Test Project) and `dune Project with Alcotest`.  Every template is a dune project: a `dune-project`,
//! `dune` files, sources, a test, `.ocamlformat` (ocamlformat formats only where this file is), a
//! `.gitignore` and a README.

use std::path::{Path, PathBuf};

/// A project name made of a folder name: lower case letters, digits and `_`, starting with a letter.
pub fn project_name(dir: &Path) -> String {
    let raw = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut name: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    name = name.trim_matches('_').to_string();
    if name.is_empty() || !name.starts_with(|c: char| c.is_ascii_lowercase()) {
        name = format!("app_{name}").trim_end_matches('_').to_string();
    }
    name
}

/// The module name of file `name.ml`: `hello_lib` -> `Hello_lib`.
pub fn module_name(name: &str) -> String {
    let mut c = name.chars();
    c.next()
        .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
        .unwrap_or_default()
}

fn fill(text: &str, name: &str) -> String {
    text.replace("$MODULE", &module_name(name))
        .replace("$NAME", name)
}

fn write_all(dir: &Path, files: &[(&str, &str)], name: &str) -> std::io::Result<()> {
    for (path, text) in files {
        let target = dir.join(fill(path, name));
        if let Some(p) = target.parent() {
            std::fs::create_dir_all(p)?;
        }
        if !target.exists() {
            std::fs::write(&target, fill(text, name))?;
        }
    }
    Ok(())
}

const GITIGNORE: &str = "_build/\n_opam/\n*.install\n.merlin\n";
const OCAMLFORMAT: &str = "profile = default\n";

const DUNE_PROJECT: &str = "(lang dune 3.0)\n\n(name $NAME)\n";

const DUNE_PROJECT_PACKAGE: &str = "(lang dune 3.0)\n\n(name $NAME)\n\n(generate_opam_files true)\n\n(package\n (name $NAME)\n (synopsis \"A library made by Final Forge\")\n (depends\n  (ocaml\n   (>= 4.14))\n  dune))\n";

const DUNE_PROJECT_ALCOTEST: &str = "(lang dune 3.0)\n\n(name $NAME)\n\n(generate_opam_files true)\n\n(package\n (name $NAME)\n (synopsis \"A library with an Alcotest suite, made by Final Forge\")\n (depends\n  (ocaml\n   (>= 4.14))\n  dune\n  (alcotest :with-test)))\n";

const CONSOLE_README: &str = "# $NAME\n\nA console program made by Final Forge.\n\n* `bin/main.ml`: the program (command-line arguments, an exit code);\n* `src/$NAME_lib.ml`: the code it uses, a library;\n* `test/test_$NAME.ml`: its test.\n\nF9 runs `dune build` and the program. `dune exec bin/main.exe -- Ada Grace` passes arguments; `dune test` runs the test.\n";

const CONSOLE_MAIN: &str = "(* A console program made by Final Forge. F9 builds it with dune and runs it. *)\n\nlet usage = \"usage: $NAME [name ...]\\n  Greets each name, or the world when there is none.\"\n\nlet () =\n  match List.tl (Array.to_list Sys.argv) with\n  | [ (\"-h\" | \"--help\") ] -> print_endline usage\n  | [] -> print_endline ($MODULE_lib.greeting \"world\")\n  | names ->\n      if List.mem \"\" names then (\n        prerr_endline \"error: a name is empty\";\n        exit 2);\n      List.iter (fun n -> print_endline ($MODULE_lib.greeting n)) names\n";

const CONSOLE_LIB: &str = "(** The text the program prints. *)\n\n(** [greeting name] is [\"Hello, <name>!\"]. *)\nlet greeting name = Printf.sprintf \"Hello, %s!\" name\n";

const CONSOLE_TEST: &str = "let () =\n  assert ($MODULE_lib.greeting \"world\" = \"Hello, world!\");\n  assert ($MODULE_lib.greeting \"\" = \"Hello, !\");\n  print_endline \"$NAME: all tests passed\"\n";

const LIBRARY_ML: &str = "let clamp ~lo ~hi x =\n  if lo > hi then invalid_arg \"clamp: lo > hi\" else if x < lo then lo else if x > hi then hi else x\n";

const LIBRARY_MLI: &str = "(** A small library made by Final Forge.\n\n    The interface lives here, in the [.mli] file; the implementation in [$NAME.ml] can change without\n    breaking the code that uses it. Ctrl+Alt+O style \"Switch Between .ml and .mli\" is in the OCaml menu. *)\n\nval clamp : lo:int -> hi:int -> int -> int\n(** [clamp ~lo ~hi x] is [x] limited to the range [lo] to [hi].\n    @raise Invalid_argument if [lo > hi]. *)\n";

const LIBRARY_TEST: &str = "let () =\n  assert ($MODULE.clamp ~lo:0 ~hi:10 5 = 5);\n  assert ($MODULE.clamp ~lo:0 ~hi:10 (-3) = 0);\n  assert ($MODULE.clamp ~lo:0 ~hi:10 42 = 10);\n  assert (try ignore ($MODULE.clamp ~lo:5 ~hi:1 3); false with Invalid_argument _ -> true);\n  print_endline \"$NAME: all tests passed\"\n";

const LIBRARY_README: &str = "# $NAME\n\nA library made by Final Forge: `src/$NAME.mli` is its interface, `src/$NAME.ml` the code, `test/` the test.\n\n* `dune build` builds it; `dune test` runs the test (or use the Test Explorer);\n* `dune build @doc` makes the documentation with odoc (opam install odoc);\n* `opam install .` installs it in the current switch.\n";

const TESTS_CHECK: &str = "(* A tiny assertion helper shared by the test executables of this folder. *)\n\nlet failures = ref 0\n\nlet check name ok =\n  if not ok then (\n    incr failures;\n    Printf.printf \"FAIL: %s\\n\" name)\n\nlet finish suite =\n  if !failures > 0 then exit 1 else Printf.printf \"%s: all checks passed\\n\" suite\n";

const TESTS_LISTS: &str = "let () =\n  Check.check \"rev twice\" (List.rev (List.rev [ 1; 2; 3 ]) = [ 1; 2; 3 ]);\n  Check.check \"map\" (List.map (fun x -> x * 2) [ 1; 2 ] = [ 2; 4 ]);\n  Check.check \"filter\" (List.filter (fun x -> x > 1) [ 1; 2; 3 ] = [ 2; 3 ]);\n  Check.check \"fold\" (List.fold_left ( + ) 0 [ 1; 2; 3; 4 ] = 10);\n  Check.finish \"lists\"\n";

const TESTS_STRINGS: &str = "let () =\n  Check.check \"concat\" (String.concat \", \" [ \"a\"; \"b\" ] = \"a, b\");\n  Check.check \"split\" (String.split_on_char ' ' \"a b c\" = [ \"a\"; \"b\"; \"c\" ]);\n  Check.check \"uppercase\" (String.uppercase_ascii \"ocaml\" = \"OCAML\");\n  Check.finish \"strings\"\n";

const TESTS_README: &str = "# $NAME\n\nTest executables, each a `(tests ...)` name in `test/dune`, sharing `test/check.ml`.\n\n`dune test` runs them all; the Test Explorer runs them one by one. A failing check prints its name and the executable exits with 1.\nAdd a test: a new `test/test_x.ml` and its name in the `names` of `test/dune`.\n";

const ALCOTEST_TEST: &str = "let test_inside () = Alcotest.(check int) \"inside the range\" 5 ($MODULE.clamp ~lo:0 ~hi:10 5)\nlet test_below () = Alcotest.(check int) \"below the range\" 0 ($MODULE.clamp ~lo:0 ~hi:10 (-3))\nlet test_above () = Alcotest.(check int) \"above the range\" 10 ($MODULE.clamp ~lo:0 ~hi:10 42)\n\nlet test_bad_range () =\n  Alcotest.check_raises \"lo > hi\" (Invalid_argument \"clamp: lo > hi\") (fun () -> ignore ($MODULE.clamp ~lo:5 ~hi:1 3))\n\nlet () =\n  Alcotest.run \"$NAME\"\n    [\n      ( \"clamp\",\n        [\n          Alcotest.test_case \"inside\" `Quick test_inside;\n          Alcotest.test_case \"below\" `Quick test_below;\n          Alcotest.test_case \"above\" `Quick test_above;\n          Alcotest.test_case \"bad range\" `Quick test_bad_range;\n        ] );\n    ]\n";

const ALCOTEST_README: &str = "# $NAME\n\nA library (`src/`) and an Alcotest suite (`test/test_$NAME.ml`). Needs `opam install alcotest`.\n\n`dune test` runs the suite; the Test Explorer lists each case (`clamp 0 inside`, ...) and runs the suite.\nAlcotest's own options work through `dune exec test/test_$NAME.exe -- test clamp 1` (one case) and `-- list`.\n";

/// Makes template `key` in `dir` (files that exist are kept); returns the file to open.
pub fn create(key: &str, dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let name = project_name(dir);
    if key == "ocaml_shared_library" {
        return super::ocaml_shared::create(dir, &name);
    }
    let common: [(&str, &str); 2] = [(".gitignore", GITIGNORE), (".ocamlformat", OCAMLFORMAT)];
    let (files, open): (Vec<(&str, &str)>, &str) = match key {
        "ocaml_console" => (
            vec![
                ("dune-project", DUNE_PROJECT),
                (
                    "bin/dune",
                    "(executable\n (name main)\n (modes byte exe)\n (libraries $NAME_lib))\n",
                ),
                ("bin/main.ml", CONSOLE_MAIN),
                ("src/dune", "(library\n (name $NAME_lib))\n"),
                ("src/$NAME_lib.ml", CONSOLE_LIB),
                (
                    "test/dune",
                    "(test\n (name test_$NAME)\n (libraries $NAME_lib))\n",
                ),
                ("test/test_$NAME.ml", CONSOLE_TEST),
                ("README.md", CONSOLE_README),
            ],
            "bin/main.ml",
        ),
        "ocaml_library" => (
            vec![
                ("dune-project", DUNE_PROJECT_PACKAGE),
                (
                    "src/dune",
                    "(library\n (name $NAME)\n (public_name $NAME))\n",
                ),
                ("src/$NAME.ml", LIBRARY_ML),
                ("src/$NAME.mli", LIBRARY_MLI),
                (
                    "test/dune",
                    "(test\n (name test_$NAME)\n (libraries $NAME))\n",
                ),
                ("test/test_$NAME.ml", LIBRARY_TEST),
                ("README.md", LIBRARY_README),
            ],
            "src/$NAME.ml",
        ),
        "ocaml_tests" => (
            vec![
                ("dune-project", DUNE_PROJECT),
                ("test/dune", "(tests\n (names test_lists test_strings))\n"),
                ("test/check.ml", TESTS_CHECK),
                ("test/test_lists.ml", TESTS_LISTS),
                ("test/test_strings.ml", TESTS_STRINGS),
                ("README.md", TESTS_README),
            ],
            "test/test_lists.ml",
        ),
        "ocaml_alcotest" => (
            vec![
                ("dune-project", DUNE_PROJECT_ALCOTEST),
                (
                    "src/dune",
                    "(library\n (name $NAME)\n (public_name $NAME))\n",
                ),
                ("src/$NAME.ml", LIBRARY_ML),
                ("src/$NAME.mli", LIBRARY_MLI),
                (
                    "test/dune",
                    "(test\n (name test_$NAME)\n (libraries $NAME alcotest))\n",
                ),
                ("test/test_$NAME.ml", ALCOTEST_TEST),
                ("README.md", ALCOTEST_README),
            ],
            "test/test_$NAME.ml",
        ),
        other => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                format!("OCaml has no template {other}"),
            ));
        }
    };
    write_all(dir, &files, &name)?;
    write_all(dir, &common, &name)?;
    Ok(dir.join(fill(open, &name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rs-ocaml-tpl-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn names_follow_the_folder() {
        crate::register();
        assert_eq!(project_name(Path::new("/x/My App-2")), "my_app_2");
        assert_eq!(project_name(Path::new("/x/9lives")), "app_9lives");
        assert_eq!(project_name(Path::new("/x/hello")), "hello");
        assert_eq!(module_name("hello_lib"), "Hello_lib");
    }

    #[test]
    fn every_template_makes_a_dune_project_with_its_pieces() {
        crate::register();
        for (key, must) in [
            (
                "ocaml_console",
                vec![
                    "bin/main.ml",
                    "src/hello_lib.ml",
                    "test/test_hello.ml",
                    "bin/dune",
                ],
            ),
            (
                "ocaml_library",
                vec!["src/hello.ml", "src/hello.mli", "test/test_hello.ml"],
            ),
            (
                "ocaml_shared_library",
                vec![
                    "src/logic.ml",
                    "src/stubs.c",
                    "include/hello.h",
                    "tests/test_logic.ml",
                    "tests/abi_test.c",
                    "build.sh",
                ],
            ),
            ("ocaml_tests", vec!["test/check.ml", "test/test_lists.ml"]),
            (
                "ocaml_alcotest",
                vec!["src/hello.mli", "test/test_hello.ml"],
            ),
        ] {
            let d = temp(&format!("{key}/hello"));
            let open = create(key, &d).unwrap();
            assert!(open.is_file(), "{key}");
            for f in must {
                assert!(d.join(f).is_file(), "{key}: {f}");
            }
            for f in ["dune-project", ".ocamlformat", ".gitignore", "README.md"] {
                assert!(d.join(f).is_file(), "{key}: {f}");
            }
            let p = super::super::ocaml_dune::parse_dune_project(
                &std::fs::read_to_string(d.join("dune-project")).unwrap(),
            );
            assert_eq!(
                (p.name.as_deref(), p.dune_lang.as_deref()),
                (Some("hello"), Some("3.0")),
                "{key}"
            );
            // Nothing left unfilled, and dune files are readable.
            for e in walk(&d) {
                let t = std::fs::read_to_string(&e).unwrap();
                assert!(
                    !t.contains("$NAME") && !t.contains("$MODULE"),
                    "{key}: {}",
                    e.display()
                );
            }
            // A second run keeps the user's files.
            std::fs::write(&open, "mine").unwrap();
            create(key, &d).unwrap();
            assert_eq!(std::fs::read_to_string(&open).unwrap(), "mine");
        }
        assert!(create("ocaml_nope", &temp("nope")).is_err());
    }

    fn walk(d: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.path().is_dir() {
                out.extend(walk(&e.path()));
            } else {
                out.push(e.path());
            }
        }
        out
    }

    #[test]
    fn the_console_project_has_one_executable_and_a_test() {
        crate::register();
        let d = temp("console/greeter");
        create("ocaml_console", &d).unwrap();
        let s = super::super::ocaml_dune::project_stanzas(&d);
        let kinds: Vec<_> = s.iter().map(|s| (s.kind, s.names.clone())).collect();
        assert!(kinds.contains(&(
            super::super::ocaml_dune::Kind::Executable,
            vec!["main".to_string()]
        )));
        assert!(kinds.contains(&(
            super::super::ocaml_dune::Kind::Library,
            vec!["greeter_lib".to_string()]
        )));
        assert!(kinds.contains(&(
            super::super::ocaml_dune::Kind::Test,
            vec!["test_greeter".to_string()]
        )));
    }
}
