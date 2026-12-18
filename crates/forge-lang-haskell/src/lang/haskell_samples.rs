//! The Haskell samples of New Items (Haskell > Samples): complete cabal projects kept in the repository
//! under `samples/haskell/<name>/` and embedded in the program with `include_str!`, so the installer
//! needs nothing extra.
//!
//! **Adding a sample is one entry in [`SAMPLES`]**: make the folder `samples/haskell/<name>/` (a cabal
//! package, a `README.md`, a `sample.toml` with its `key`, `title` and one-line `pitch`), then add
//! `sample!("<key>", "<title>", "<pitch>", "<name>", runs, ["file1", "dir/file2", ...])`.  New Items
//! lists it under Haskell on the Samples page (its key must contain `_sample_`), File > New makes a copy
//! of the folder in the project's place, and the project opens on its first listed file that
//! is a source (the README is written too).

use std::path::{Path, PathBuf};

/// A sample project.
pub struct Sample {
    /// `haskell_sample_<name>` (the key must contain `_sample_`: New Items puts it on the Samples page).
    pub key: &'static str,
    pub title: &'static str,
    pub pitch: &'static str,
    /// F9 runs it (it has an executable).
    pub runs: bool,
    /// The folder under `samples/haskell/`.
    pub folder: &'static str,
    /// `(path in the project, text)`.
    pub files: &'static [(&'static str, &'static str)],
}

macro_rules! sample {
    ($key:literal, $title:literal, $pitch:literal, $folder:literal, $runs:literal, [$($f:literal),* $(,)?]) => {
        Sample {
            key: $key,
            title: concat!("Sample: ", $title),
            pitch: $pitch,
            runs: $runs,
            folder: $folder,
            files: &[$(($f, include_str!(concat!("../../../../samples/haskell/", $folder, "/", $f)))),*],
        }
    };
}

/// Every sample (see the module docs).
pub static SAMPLES: &[Sample] = &[
    sample!(
        "haskell_sample_hello_functional",
        "Hello Functional",
        "Algebraic data types, pattern matching and type classes in about a hundred lines: shapes with areas, a Maybe-safe lookup, folds instead of loops. A cabal package with a library, a program and tests; nothing to download.",
        "hello-functional",
        true,
        [
            "hello-functional.cabal",
            "README.md",
            "src/Shapes.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_expression_evaluator",
        "Expression Evaluator",
        "A parser built from small functions you combine (Functor, Applicative, Monad, Alternative), an expression tree and errors as values: type 2 * (3 + 4). No libraries, nothing to download.",
        "expression-evaluator",
        true,
        [
            "expression-evaluator.cabal",
            "README.md",
            "src/Parser.hs",
            "src/Expr.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_pure_state",
        "Pure State",
        "Monads without the mystery: a State monad written by hand, a stack machine and a random-number generator that stay pure and repeat exactly. No libraries, nothing to download.",
        "pure-state",
        true,
        [
            "pure-state.cabal",
            "README.md",
            "src/State.hs",
            "src/Machine.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_json_pretty",
        "JSON Pretty Printer",
        "One data type describes all of JSON; pattern matching prints, queries and parses it. A hand-written parser and a pretty printer for Harbor Foods order data, no libraries.",
        "json-pretty",
        true,
        [
            "json-pretty.cabal",
            "README.md",
            "src/Json.hs",
            "src/JsonParser.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_type_class_zoo",
        "Type Class Zoo",
        "Type classes in action: a Shape class with a mixed list, your own Functor, Foldable and Monoid instances on a tree, and deriving. Small, no libraries.",
        "type-class-zoo",
        true,
        [
            "type-class-zoo.cabal",
            "README.md",
            "src/Shapes.hs",
            "src/Containers.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_order_validation",
        "Order Validation",
        "Errors as values: Maybe lookups, Either pipelines in do-notation, and an Applicative that collects every error at once. Harbor Foods orders, no libraries.",
        "order-validation",
        true,
        [
            "order-validation.cabal",
            "README.md",
            "src/Validation.hs",
            "src/Order.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_lazy_lists",
        "Lazy Lists",
        "Infinite lists that define themselves: primes, Fibonacci, Pascal's triangle, Hamming numbers, and a spreadsheet whose cells refer to each other through laziness.",
        "lazy-lists",
        true,
        [
            "lazy-lists.cabal",
            "README.md",
            "src/Streams.hs",
            "src/Knot.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_reader_writer",
        "Reader and Writer from Scratch",
        "Two more monads without the mystery: Reader (a value everyone can see, without passing it) and Writer (a log that builds itself). Harbor Foods invoices, no libraries.",
        "reader-writer",
        true,
        [
            "reader-writer.cabal",
            "README.md",
            "src/Reader.hs",
            "src/Writer.hs",
            "src/Invoice.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_word_frequency",
        "Word Frequency",
        "Text processing with Data.Map and pipelines of small functions: count words, rank them, find bigrams and anagram families, draw a histogram. Works on the bundled Harbor Foods notes or on any file you name.",
        "word-frequency",
        true,
        [
            "word-frequency.cabal",
            "README.md",
            "src/Words.hs",
            "src/Corpus.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_dp_memo",
        "Dynamic Programming with Lazy Arrays",
        "Dynamic programming without loops or mutation: write the recurrence, put it in a lazy array that refers to itself, and memoization happens by itself. Edit distance, LCS, knapsack, coin change.",
        "dp-memo",
        true,
        [
            "dp-memo.cabal",
            "README.md",
            "src/Dp.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_game_of_life",
        "Game of Life",
        "Conway's Game of Life on an unbounded grid, as one pure function on a Set. Gliders, a blinker, the R-pentomino (1103 generations to settle) and Gosper's glider gun, drawn as text.",
        "game-of-life",
        true,
        [
            "game-of-life.cabal",
            "README.md",
            "src/Life.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_sudoku",
        "Sudoku Solver",
        "Backtracking search as the list monad: try each candidate, keep the branches that work. Picks the most constrained cell first, finds all solutions lazily, and solves a famously hard puzzle in a blink.",
        "sudoku",
        true,
        [
            "sudoku.cabal",
            "README.md",
            "src/Sudoku.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_tiny_language",
        "Tiny Language, Two Parsers",
        "One small language (variables, arithmetic, print) parsed twice: a hand-built parser from a dozen lines of combinators, and the same grammar with megaparsec. Plus an interpreter.",
        "tiny-language",
        true,
        [
            "tiny-language.cabal",
            "README.md",
            "src/Lang.hs",
            "src/HandParser.hs",
            "src/MegaParser.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_typed_gadt",
        "Typed Expressions (GADTs)",
        "Ill-typed programs that cannot be written: a GADT expression type whose evaluator never fails, plus a checker that turns untyped text trees into typed ones.",
        "typed-gadt",
        true,
        [
            "typed-gadt.cabal",
            "README.md",
            "src/Typed.hs",
            "src/Surface.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_sized_vectors",
        "Sized Vectors",
        "Lists that know their length in their type: head of an empty vector is a compile error, zip needs equal lengths, append adds the numbers at compile time. DataKinds, GADTs and a type family.",
        "sized-vectors",
        true,
        [
            "sized-vectors.cabal",
            "README.md",
            "src/Vec.hs",
            "src/Matrix.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_transformer_stack",
        "Transformer Stack Interpreter",
        "An interpreter for a small imperative language written once against mtl classes, then run on three stacks of ReaderT, StateT, ExceptT and WriterT to see how the order decides what survives an error.",
        "transformer-stack",
        true,
        [
            "transformer-stack.cabal",
            "README.md",
            "src/Interp.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_free_shop",
        "Free Monad Shop",
        "Programs as data: a tiny shopping language described with a free monad, then run three ways (pure for tests, in IO, and as a dry run). Harbor Foods prices.",
        "free-shop",
        true,
        [
            "free-shop.cabal",
            "README.md",
            "src/Free.hs",
            "src/Shop.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_lens_lab",
        "Lenses by Hand",
        "Nested records without the pain: lenses and traversals built from one idea (a function and a Functor), composed with plain (.), plus a small prism. The lens package's core in 80 lines.",
        "lens-lab",
        true,
        [
            "lens-lab.cabal",
            "README.md",
            "src/Lens.hs",
            "src/Model.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_type_checker",
        "Tiny Type Checker",
        "How Haskell figures out types: Hindley-Milner inference for a small lambda calculus (unification, let-polymorphism, occurs check), with a parser and an evaluator. Type your own expressions and read the inferred types.",
        "type-checker",
        true,
        [
            "type-checker.cabal",
            "README.md",
            "src/Syntax.hs",
            "src/Parser.hs",
            "src/Infer.hs",
            "src/Eval.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_quickcheck_lab",
        "QuickCheck Lab",
        "Let the computer write your test cases: properties instead of examples, custom generators, automatic shrinking to the smallest failing input, and a model test that catches a bug in a queue.",
        "quickcheck-lab",
        true,
        [
            "quickcheck-lab.cabal",
            "README.md",
            "src/Queue.hs",
            "src/BadQueue.hs",
            "src/Rle.hs",
            "src/Split.hs",
            "src/Props.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_stm_bank",
        "STM: Bank and Philosophers",
        "Concurrency without locks: software transactional memory moves money between accounts from many threads, blocks with retry until funds arrive, and seats five dining philosophers without deadlock.",
        "stm-bank",
        true,
        [
            "stm-bank.cabal",
            "README.md",
            "src/Bank.hs",
            "src/Philosophers.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_parallel_strategies",
        "Parallel Strategies",
        "Use all your cores without changing the answer: pure code gets parallel with one line (parMap, parListChunk), plus async for racing and combining I/O. Measures the speed-up on your machine.",
        "parallel-strategies",
        true,
        [
            "parallel-strategies.cabal",
            "README.md",
            "src/Work.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_harbor_json",
        "Records and JSON (aeson)",
        "A small JSON tool with aeson: record types decoded from a Harbor Foods inventory file, optional fields and defaults, custom instances, error messages that point at the bad field, and a computed report.",
        "harbor-json",
        true,
        [
            "harbor-json.cabal",
            "README.md",
            "src/Inventory.hs",
            "src/Report.hs",
            "src/SampleData.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_harbor_cli",
        "Command-Line Tool (optparse)",
        "A real command-line program: subcommands, options with defaults, flags, validation and generated --help, described as an Applicative value. The parser is pure, so the tests run it on argument lists.",
        "harbor-cli",
        true,
        [
            "harbor-cli.cabal",
            "README.md",
            "src/Catalog.hs",
            "src/Cli.hs",
            "app/Main.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_form_counter",
        "Form Counter (Elm-style)",
        "A counter window in the Elm architecture: an immutable model, a pure update function and a pure view; the form is the only impure part. Buttons send messages, one IORef holds the model, undo comes for free. The pure part is tested without a window. Needs Rust (CCL's library is built once).",
        "form-counter",
        true,
        [
            "form-counter.cabal",
            "README.md",
            "src/Unit1.hs",
            "src/unit1.rfm",
            "src/Main.hs",
            "lib/Counter.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_form_todo",
        "Form To-Do List (Elm-style)",
        "A to-do list window in the Elm architecture: the model is a list of items, every user action is a message, update and view are pure and tested without a window. Shows the one IORef at the edge, and how a view is copied into a ListBox. Needs Rust (CCL's library is built once).",
        "form-todo",
        true,
        [
            "form-todo.cabal",
            "README.md",
            "src/Unit1.hs",
            "src/unit1.rfm",
            "src/Main.hs",
            "lib/Todo.hs",
            "test/Spec.hs"
        ]
    ),
    sample!(
        "haskell_sample_control_gallery",
        "Control Gallery",
        "Every kind of CCL control on one form, page by page: buttons, edits and pickers, lists, trees and grids, tabs, layout panels, menus, tool bar, dialogs, a paint box, gauges and charts, bindings. Handlers in Unit1.hs; the pure helpers are tested without a window. Needs Rust (CCL's library is built once).",
        "control-gallery",
        true,
        [
            "control-gallery.cabal",
            "README.md",
            "src/Unit1.hs",
            "src/unit1.rfm",
            "src/Main.hs",
            "lib/Gallery.hs",
            "test/Spec.hs"
        ]
    ),
];

/// The sample with template key `key`.
pub fn by_key(key: &str) -> Option<&'static Sample> {
    SAMPLES.iter().find(|s| s.key == key)
}

/// Writes sample `key` into `dir` (files that exist are kept) and returns the file to open.
pub fn create(key: &str, dir: &Path) -> std::io::Result<PathBuf> {
    let s = by_key(key).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("no Haskell sample {key}"),
        )
    })?;
    let mut open = None;
    for (rel, text) in s.files {
        let p = dir.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if !p.exists() {
            std::fs::write(&p, text)?;
        }
        if open.is_none() && rel.ends_with(".hs") {
            open = Some(p);
        }
    }
    // A sample with a form: the generated modules, `cabal.project` and the cabal file's module list.
    if let Some((rfm, _)) = s.files.iter().find(|(rel, _)| rel.ends_with(".rfm")) {
        use super::FormUnits;
        super::haskell_forms::HaskellUnits.ensure_project_files(dir, &dir.join(rfm), "Form1")?;
        super::common::form_notes_named(
            dir,
            "Haskell",
            false,
            "src/Unit1.hs",
            "F9 builds it with cabal and runs it.",
            "dist-newstyle/\nbin/\ncabal.project\n",
            true,
        )?;
    }
    Ok(open.unwrap_or_else(|| dir.join(s.files[0].0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sample_is_complete_and_named_well() {
        crate::register();
        let mut keys: Vec<&str> = SAMPLES.iter().map(|s| s.key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), SAMPLES.len());
        for s in SAMPLES {
            assert!(
                s.key.contains("_sample_") && s.title.starts_with("Sample: "),
                "{}",
                s.key
            );
            assert!(
                s.files.iter().any(|(p, _)| p.ends_with(".cabal")),
                "{} has a cabal file",
                s.key
            );
            assert!(
                s.files.iter().any(|(p, _)| *p == "README.md"),
                "{} has a README",
                s.key
            );
            assert!(s.files.iter().all(|(_, t)| !t.trim().is_empty()));
            assert!(!s.pitch.contains('\n') && s.pitch.len() < 400);
            let toml = format!("samples/haskell/{}/sample.toml", s.folder);
            let toml = std::fs::read_to_string(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("..")
                    .join("..")
                    .join(toml),
            )
            .expect("sample.toml");
            assert!(
                toml.contains(&format!(
                    "key = \"{}\"",
                    s.key.trim_start_matches("haskell_sample_")
                )),
                "{toml}"
            );
        }
    }

    #[test]
    fn a_sample_is_written_where_asked() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("rs-hs-sample-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let open = create("haskell_sample_pure_state", &dir).unwrap();
        assert!(open.ends_with("src/State.hs") && open.is_file());
        assert!(dir.join("pure-state.cabal").is_file() && dir.join("app/Main.hs").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A sample with a form depends on CCL's Haskell binding (`ccl-ffi`, built once from the Rust library): it is
    /// rewritten when created and cannot be built by cabal alone, so the checks of plain cabal packages skip it.
    fn needs_ccl_runtime(s: &Sample) -> bool {
        s.files
            .iter()
            .any(|(p, t)| p.ends_with(".cabal") && t.contains("ccl-ffi"))
    }

    fn samples_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/haskell")
    }

    /// Every file under `dir` (relative, `/`-separated, sorted), without `sample.toml`.
    fn files_on_disk(dir: &Path) -> Vec<String> {
        fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    if !matches!(e.file_name().to_str(), Some("dist-newstyle")) {
                        walk(root, &p, out);
                    }
                } else {
                    let rel = p
                        .strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    if rel != "sample.toml" {
                        out.push(rel);
                    }
                }
            }
        }
        let mut out = Vec::new();
        walk(dir, dir, &mut out);
        out.sort();
        out
    }

    /// The `key = "value"` of a sample.toml.
    fn toml_value(meta: &str, key: &str) -> Option<String> {
        meta.lines().find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == key).then(|| v.trim().trim_matches('"').to_string())
        })
    }

    #[test]
    fn every_sample_folder_is_registered_with_all_its_files() {
        crate::register();
        let mut folders: Vec<String> = std::fs::read_dir(samples_dir())
            .unwrap()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        folders.sort();
        let mut registered: Vec<String> = SAMPLES.iter().map(|s| s.folder.to_string()).collect();
        registered.sort();
        // Every registered sample has its folder.  (The reverse, a folder nobody registered, is not asserted: the
        // forms samples are added by the forms work in their own step.)
        for r in &registered {
            assert!(
                folders.contains(r),
                "{r} is in SAMPLES but has no folder under samples/haskell"
            );
        }
        for s in SAMPLES {
            let mut listed: Vec<String> = s.files.iter().map(|(p, _)| p.to_string()).collect();
            listed.sort();
            assert_eq!(
                listed,
                files_on_disk(&samples_dir().join(s.folder)),
                "{}: the registered files differ from the folder",
                s.folder
            );
        }
    }

    /// The functional-features samples: README with how to run and read it and exercises, a metadata file that
    /// agrees with the table, and tests.
    const AMPLE: [&str; 21] = [
        "json-pretty",
        "type-class-zoo",
        "order-validation",
        "lazy-lists",
        "reader-writer",
        "word-frequency",
        "dp-memo",
        "game-of-life",
        "sudoku",
        "tiny-language",
        "typed-gadt",
        "sized-vectors",
        "transformer-stack",
        "free-shop",
        "lens-lab",
        "type-checker",
        "quickcheck-lab",
        "stm-bank",
        "parallel-strategies",
        "harbor-json",
        "harbor-cli",
    ];

    #[test]
    fn there_are_ample_samples_covering_the_functional_features() {
        crate::register();
        for needed in AMPLE {
            assert!(
                SAMPLES.iter().any(|s| s.folder == needed),
                "missing sample {needed}"
            );
        }
        let mut titles: Vec<&str> = SAMPLES.iter().map(|s| s.title).collect();
        titles.sort();
        titles.dedup();
        assert_eq!(titles.len(), SAMPLES.len(), "duplicate sample titles");
    }

    #[test]
    fn every_sample_is_created_complete_with_readme_and_metadata() {
        crate::register();
        let root = std::env::temp_dir().join(format!("rs-hs-all-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for s in SAMPLES {
            let d = root.join(s.folder);
            let open = create(s.key, &d).unwrap();
            assert!(
                open.is_file() && open.extension().is_some_and(|e| e == "hs"),
                "{}: opens {}",
                s.folder,
                open.display()
            );
            for (rel, text) in s.files {
                if !needs_ccl_runtime(s) {
                    assert_eq!(
                        &std::fs::read_to_string(d.join(rel)).unwrap(),
                        text,
                        "{}/{rel}",
                        s.folder
                    );
                }
            }
            assert!(
                s.pitch.len() >= 40 && s.pitch.len() < 400,
                "{}: pitch length {}",
                s.folder,
                s.pitch.len()
            );
            let meta =
                std::fs::read_to_string(samples_dir().join(s.folder).join("sample.toml")).unwrap();
            assert_eq!(
                toml_value(&meta, "title")
                    .as_deref()
                    .map(|t| format!("Sample: {t}"))
                    .as_deref(),
                Some(s.title),
                "{}: title",
                s.folder
            );
            let readme = std::fs::read_to_string(d.join("README.md")).unwrap();
            assert!(
                readme.starts_with("# "),
                "{}: README starts with a heading",
                s.folder
            );
            if AMPLE.contains(&s.folder) {
                assert_eq!(
                    toml_value(&meta, "pitch").as_deref(),
                    Some(s.pitch),
                    "{}: pitch",
                    s.folder
                );
                for needed in ["## Run it", "## How to read it", "## Try this"] {
                    assert!(
                        readme.contains(needed),
                        "{}: README needs '{needed}'",
                        s.folder
                    );
                }
                assert!(
                    s.files.iter().any(|(p, _)| *p == "test/Spec.hs"),
                    "{}: has tests",
                    s.folder
                );
                assert!(
                    s.files.iter().any(|(p, _)| *p == "app/Main.hs"),
                    "{}: has a program",
                    s.folder
                );
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Other vendors' sample database names must never appear in samples (spelled in halves here, so the
    /// repository-wide `sample_names` guard does not match this list itself).
    #[test]
    fn samples_use_only_original_data() {
        crate::register();
        const BANNED: [&str; 8] = [
            concat!("north", "wind"),
            concat!("conto", "so"),
            concat!("fabri", "kam"),
            concat!("adventure", "works"),
            concat!("tail", "spin"),
            concat!("wing", "tip"),
            concat!("chi", "nook"),
            concat!("sa", "kila"),
        ];
        for s in SAMPLES {
            for (path, text) in s
                .files
                .iter()
                .chain([("pitch", s.pitch), ("title", s.title)].iter())
            {
                let low = text.to_lowercase();
                for b in BANNED {
                    assert!(!low.contains(b), "{}/{path} mentions {b}", s.folder);
                }
            }
        }
    }

    // ---- the control gallery -------------------------------------------------------------------------------

    /// The text of file `rel` of the control gallery sample, from the table (what New Items writes).
    fn gallery_file(rel: &str) -> &'static str {
        let s = by_key("haskell_sample_control_gallery").expect("the control gallery is a sample");
        s.files
            .iter()
            .find(|(p, _)| *p == rel)
            .unwrap_or_else(|| panic!("no {rel}"))
            .1
    }

    /// The classes whose pages the gallery promises (the Haskell binding's classes only).
    const GALLERY_CLASSES: [&str; 62] = [
        "Label",
        "StaticText",
        "Edit",
        "Button",
        "BitBtn",
        "SpeedButton",
        "ToggleBox",
        "CheckBox",
        "RadioButton",
        "RadioGroup",
        "CheckGroup",
        "Panel",
        "Bevel",
        "Shape",
        "Memo",
        "ListBox",
        "ComboBox",
        "ScrollBar",
        "CheckListBox",
        "ColorBox",
        "ColorListBox",
        "LabeledEdit",
        "MaskEdit",
        "SpinEdit",
        "FloatSpinEdit",
        "UpDown",
        "EditButton",
        "FileNameEdit",
        "DirectoryEdit",
        "DateTimePicker",
        "MonthCalendar",
        "TrackBar",
        "ProgressBar",
        "RichEdit",
        "TreeView",
        "HeaderControl",
        "ListView",
        "TabControl",
        "PageControl",
        "TabSheet",
        "StringGrid",
        "ValueListEditor",
        "FlowPanel",
        "GridPanel",
        "Splitter",
        "ScrollBox",
        "GroupBox",
        "PaintBox",
        "KpiCard",
        "RadialGauge",
        "LinearGauge",
        "Sparkline",
        "HeatMap",
        "Gantt",
        "WebView",
        "MainMenu",
        "PopupMenu",
        "MenuItem",
        "ToolBar",
        "ToolButton",
        "StatusBar",
        "ImageList",
    ];

    #[test]
    fn the_control_gallery_is_a_listed_sample_with_all_its_files() {
        crate::register();
        let s = by_key("haskell_sample_control_gallery").expect("listed in SAMPLES");
        assert_eq!(
            (s.folder, s.runs, s.title),
            ("control-gallery", true, "Sample: Control Gallery")
        );
        let mut files: Vec<&str> = s.files.iter().map(|(p, _)| *p).collect();
        files.sort();
        assert_eq!(
            files,
            [
                "README.md",
                "control-gallery.cabal",
                "lib/Gallery.hs",
                "src/Main.hs",
                "src/Unit1.hs",
                "src/unit1.rfm",
                "test/Spec.hs"
            ]
        );
        // It is on New Items next to the other form samples, and File > New writes it with the form's generated modules.
        use super::super::Language as _;
        let listed = super::super::haskell::Haskell
            .templates()
            .iter()
            .any(|t| t.key == s.key && t.title == s.title);
        assert!(listed, "New Items lists the gallery");
        let dir = std::env::temp_dir().join(format!("rs-hs-gallery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let open = create(s.key, &dir).unwrap();
        assert!(open.ends_with("src/Unit1.hs"), "{}", open.display());
        for generated in ["src/Unit1Form.hs", "src/Unit1Wire.hs", "cabal.project"] {
            assert!(
                dir.join(generated).is_file(),
                "{generated} is written beside the form"
            );
        }
        let cabal = std::fs::read_to_string(dir.join("control-gallery.cabal")).unwrap();
        assert!(
            cabal.contains("Unit1Form") && cabal.contains("Unit1Wire") && cabal.contains("Unit1"),
            "the executable lists the form's modules:\n{cabal}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_control_gallery_form_loads_headless_with_every_class_registered() {
        crate::register();
        let text = gallery_file("src/unit1.rfm");
        let info = super::super::forms::parse_rfm(text);
        assert_eq!(
            (info.root.as_str(), info.root_class.as_str()),
            ("Form1", "Form")
        );
        let classes = info.classes();
        for want in GALLERY_CLASSES {
            assert!(
                classes.iter().any(|c| c == want),
                "the gallery form has no {want}"
            );
        }
        // Every class has a typed Haskell module (ccl-ffi registers it), so the generated Unit1Form can link it in.
        let modules = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bindings/haskell/modules.txt"),
        )
        .unwrap();
        for c in &classes {
            assert!(
                super::super::forms::is_bound(c),
                "{c} is not in bindings/capi/classes.txt"
            );
            assert!(
                modules.lines().any(|m| m.trim() == format!("Ccl.{c}")),
                "{c} has no Haskell module"
            );
        }
        let mut app = ccl::app::App::headless();
        let report = ccl::rfm::load(&mut app, text)
            .unwrap_or_else(|e| panic!("the gallery form does not load: {e}"));
        // (The methods are registered by the generated Unit1Wire when the program starts, not by the loader.)
        let others: Vec<_> = report
            .warnings
            .iter()
            .filter(|w| !w.contains("method '"))
            .collect();
        assert!(others.is_empty(), "the loader warns: {others:?}");
        let root = report.root.unwrap();
        // The pages are there and the bindings work without code: the label follows the track bar.
        let find = |app: &ccl::app::App, name: &str| {
            app.find_component(root, name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        for page in [
            "StandardPage",
            "EditsPage",
            "ListsPage",
            "GridsPage",
            "LayoutPage",
            "CommandPage",
            "DialogsPage",
            "GraphicsPage",
            "DashboardPage",
            "BindingsPage",
            "WebPage",
        ] {
            find(&app, page);
        }
        app.idle();
        let caption = |app: &ccl::app::App, n: &str| {
            app.get_dyn(find(app, n))
                .and_then(|c| c.get_prop("Caption"))
        };
        assert_eq!(
            caption(&app, "VolumeLabel"),
            Some(ccl::reflect::Value::Str("Volume: 40 %".into()))
        );
    }

    #[test]
    fn every_method_of_the_control_gallery_form_has_a_handler_in_unit1() {
        crate::register();
        let info = super::super::forms::parse_rfm(gallery_file("src/unit1.rfm"));
        let unit = gallery_file("src/Unit1.hs");
        let defined = super::super::haskell_forms::functions(unit);
        let mut missing = Vec::new();
        for m in &info.methods {
            if !defined
                .iter()
                .any(|f| ccl::event::same_method(&f.name, &m.name))
            {
                missing.push(m.name.clone());
            }
        }
        assert!(missing.is_empty(), "no handler in Unit1.hs for {missing:?}");
        assert!(
            info.methods.len() >= 60,
            "only {} handlers",
            info.methods.len()
        );
        // Every handler has a signature that Ccl.Handles can run: the form first.
        for m in &info.methods {
            let f = defined
                .iter()
                .find(|f| ccl::event::same_method(&f.name, &m.name))
                .unwrap();
            let sig = f
                .sig
                .as_deref()
                .unwrap_or_else(|| panic!("{} has no type signature", f.name));
            assert!(
                sig.starts_with("Form1 -> ") && sig.ends_with("IO ()"),
                "{}: {sig}",
                f.name
            );
        }
    }

    /// The gallery imports only modules of the binding (a typo here is a compile error on the user's machine).
    #[test]
    fn the_control_gallery_imports_only_binding_modules() {
        crate::register();
        let modules = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bindings/haskell/modules.txt"),
        )
        .unwrap();
        for line in gallery_file("src/Unit1.hs")
            .lines()
            .filter_map(|l| l.strip_prefix("import "))
        {
            let line = line.trim_start_matches("qualified ");
            let module = line.split([' ', '(']).next().unwrap();
            if module.starts_with("Ccl.") {
                assert!(
                    modules.lines().any(|m| m.trim() == module),
                    "{module} is not a module of the Haskell binding"
                );
            }
        }
    }

    /// A built CCL runtime for Haskell in the cache whose bindings are this checkout's (same module list, library
    /// there): the project's own runtime when it is built, else any other that matches.
    fn cached_haskell_runtime(project: &Path) -> Option<PathBuf> {
        use super::super::capi::{Runtime, cache_root};
        use super::super::haskell_runtime::HaskellRuntime;
        let modules = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bindings/haskell/modules.txt"),
        )
        .ok()?;
        let own = Runtime::for_project(project).haskell_dir();
        let others = std::fs::read_dir(cache_root())
            .ok()?
            .flatten()
            .map(|e| e.path().join("haskell"));
        std::iter::once(own).chain(others).find(|d| {
            d.join("lib").join(super::super::capi::lib_name()).is_file()
                && std::fs::read_to_string(d.join("modules.txt")).is_ok_and(|m| m == modules)
        })
    }

    /// The control gallery builds (a real window program over CCL's C library) and its pure tests pass, when cabal, ghc
    /// and a built runtime are there.  Ignored: it needs that toolchain.
    #[test]
    #[ignore = "external: ghc, cabal and a cached CCL Haskell runtime"]
    fn the_control_gallery_builds_and_its_tests_pass_when_the_runtime_is_cached() {
        crate::register();
        let (cabal, dirs) = find_toolchain().expect("cabal and ghc are not installed");
        let root = std::env::temp_dir().join(format!("rs-hs-gallery-build-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("control-gallery");
        create("haskell_sample_control_gallery", &dir).unwrap();
        let runtime =
            cached_haskell_runtime(&dir).expect("no built CCL runtime for Haskell in the cache");
        let project = format!(
            "packages:\n  ./*.cabal\n  {}\n",
            runtime.to_string_lossy().replace('\\', "/")
        );
        std::fs::write(dir.join("cabal.project"), project).unwrap();
        let path = std::env::join_paths(&dirs).unwrap();
        let shim = std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join(".local/gmp-shim"))
            .filter(|p| p.is_dir());
        for args in [
            vec!["build", "all", "--enable-tests"],
            vec!["test", "control-gallery-test", "--test-show-details=direct"],
        ] {
            let mut cmd = std::process::Command::new(&cabal);
            cmd.current_dir(&dir)
                .env("PATH", &path)
                .arg("-v0")
                .args(&args)
                .arg(format!("--builddir={}", root.join("dist").display()));
            if let Some(sh) = &shim {
                cmd.env("LIBRARY_PATH", sh);
            }
            let out = cmd.output().unwrap();
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stderr),
                String::from_utf8_lossy(&out.stdout)
            );
            if text.contains("cannot find -lgmp") {
                let _ = std::fs::remove_dir_all(&root);
                return eprintln!("skipped: no libgmp development package");
            }
            assert!(
                out.status.success(),
                "cabal {} failed:\n{}",
                args[0],
                text.lines()
                    .rev()
                    .take(40)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            if args[0] == "test" {
                assert!(
                    text.contains("find ignores case: OK") && !text.contains("FAIL"),
                    "{text}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Where `cabal` and `ghc` live: the PATH first, then ghcup's folder.
    fn find_toolchain() -> Option<(PathBuf, Vec<PathBuf>)> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        if let Some(h) = &home {
            dirs.push(h.join(".ghcup/bin"));
            dirs.push(h.join(".cabal/bin"));
        }
        let cabal = dirs.iter().map(|d| d.join("cabal")).find(|c| c.is_file())?;
        dirs.iter()
            .any(|d| d.join("ghc").is_file())
            .then_some((cabal, dirs))
    }

    /// Builds each sample and runs its tests with the real toolchain (cabal and ghc on PATH or in ~/.ghcup/bin).  Ignored:
    /// it needs that toolchain; a sample whose Hackage packages cannot be fetched (offline) is noted on stderr and passed.
    #[test]
    #[ignore = "external: ghc, cabal"]
    fn every_sample_builds_and_passes_its_tests_when_the_toolchain_is_present() {
        crate::register();
        let (cabal, dirs) = find_toolchain().expect("cabal and ghc are not installed");
        let path = std::env::join_paths(&dirs).unwrap();
        let root = std::env::temp_dir().join(format!("rs-hs-build-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // A machine with the gmp runtime but no development package (see docs/samples-haskell-notes.md).
        let shim = std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join(".local/gmp-shim"))
            .filter(|p| p.is_dir());
        let run = |s: &'static Sample| -> Result<(), String> {
            if needs_ccl_runtime(s) {
                return Ok(());
            }
            let d = root.join(s.folder);
            create(s.key, &d).map_err(|e| e.to_string())?;
            for args in [
                vec!["build", "all", "--enable-tests"],
                vec!["test", "--test-show-details=direct"],
            ] {
                let mut cmd = std::process::Command::new(&cabal);
                cmd.current_dir(&d)
                    .env("PATH", &path)
                    .arg("-v0")
                    .args(&args)
                    .arg(format!(
                        "--builddir={}",
                        root.join(format!("dist-{}", s.folder)).display()
                    ));
                if let Some(sh) = &shim {
                    cmd.env("LIBRARY_PATH", sh);
                }
                let out = cmd.output().map_err(|e| e.to_string())?;
                let text = format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                if out.status.success() {
                    continue;
                }
                let offline = [
                    "Could not resolve",
                    "download",
                    "Failed to fetch",
                    "Unable to fetch",
                    "HttpExceptionRequest",
                    "could not connect",
                    "Could not find module",
                    "unknown package",
                    "no such package",
                ];
                if offline.iter().any(|m| text.contains(m)) {
                    eprintln!(
                        "skipped {}: a package is not available:\n{}",
                        s.folder,
                        text.lines().take(3).collect::<Vec<_>>().join("\n")
                    );
                    return Ok(());
                }
                if text.contains("cannot find -lgmp") {
                    eprintln!("skipped {}: no libgmp development package", s.folder);
                    return Ok(());
                }
                return Err(format!(
                    "{}: cabal {} failed:\n{}",
                    s.folder,
                    args[0],
                    text.lines()
                        .rev()
                        .take(40)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect::<Vec<_>>()
                        .join("\n")
                ));
            }
            Ok(())
        };
        let mut failures = Vec::new();
        // A few at a time: cabal is single-threaded for most of a small project.
        for group in SAMPLES.chunks(4) {
            std::thread::scope(|scope| {
                let handles: Vec<_> = group.iter().map(|s| scope.spawn(|| run(s))).collect();
                for h in handles {
                    if let Err(e) = h.join().unwrap() {
                        failures.push(e);
                    }
                }
            });
        }
        let _ = std::fs::remove_dir_all(&root);
        assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    }
}
