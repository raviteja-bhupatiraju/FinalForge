//! The OCaml samples: complete dune projects under `samples/ocaml/<name>/`, offered by File > New Items > OCaml >
//! Samples.  See [`super::samples`] for the mechanism.
//!
//! To add a sample: make the folder `samples/ocaml/<name>/` (a dune project with `README.md` and a
//! `sample.toml` of `title`, `pitch` and `open`), then add a line to [`SAMPLES`] listing its files.

use super::samples::Sample;
use crate::sample_files;

/// The samples, in the order New Items lists them.
pub static SAMPLES: &[Sample] = &[
    Sample {
        lang: "ocaml",
        dir: "hello_functional",
        meta: include_str!("../../../../samples/ocaml/hello_functional/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "hello_functional",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "bin/dune",
                "bin/main.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "expr_calc",
        meta: include_str!("../../../../samples/ocaml/expr_calc/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "expr_calc",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "bin/dune",
                "bin/main.ml",
                "lib/calc.ml",
                "lib/dune",
                "test/dune",
                "test/test_calc.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "modules_functors",
        meta: include_str!("../../../../samples/ocaml/modules_functors/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "modules_functors",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "bin/dune",
                "bin/main.ml",
                "lib/dune",
                "lib/pqueue.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "json_pretty",
        meta: include_str!("../../../../samples/ocaml/json_pretty/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "json_pretty",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/dune",
                "lib/json.ml",
                "test/dune",
                "test/test_json.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "result_pipeline",
        meta: include_str!("../../../../samples/ocaml/result_pipeline/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "result_pipeline",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/dune",
                "lib/order.ml",
                "test/dune",
                "test/test_order.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "curry_and_seq",
        meta: include_str!("../../../../samples/ocaml/curry_and_seq/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "curry_and_seq",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/dune",
                "lib/fp.ml",
                "test/dune",
                "test/test_fp.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "gadt_eval",
        meta: include_str!("../../../../samples/ocaml/gadt_eval/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "gadt_eval",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/dune",
                "lib/typed.ml",
                "test/dune",
                "test/test_typed.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "poly_variants",
        meta: include_str!("../../../../samples/ocaml/poly_variants/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "poly_variants",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/dune",
                "lib/shipping.ml",
                "test/dune",
                "test/test_shipping.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "first_class_modules",
        meta: include_str!("../../../../samples/ocaml/first_class_modules/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "first_class_modules",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/dune",
                "lib/pricing.ml",
                "test/dune",
                "test/test_pricing.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "monads_by_hand",
        meta: include_str!("../../../../samples/ocaml/monads_by_hand/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "monads_by_hand",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/dune",
                "lib/monads.ml",
                "test/dune",
                "test/test_monads.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "persistent_trees",
        meta: include_str!("../../../../samples/ocaml/persistent_trees/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "persistent_trees",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/dune",
                "lib/rbtree.ml",
                "lib/zipper.ml",
                "test/dune",
                "test/test_persistent.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "parser_combinators",
        meta: include_str!("../../../../samples/ocaml/parser_combinators/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "parser_combinators",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/dune",
                "lib/minilisp.ml",
                "lib/parser.ml",
                "test/dune",
                "test/test_minilisp.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "hm_infer",
        meta: include_str!("../../../../samples/ocaml/hm_infer/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "hm_infer",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/dune",
                "lib/eval.ml",
                "lib/infer.ml",
                "lib/syntax.ml",
                "lib/toplevel.ml",
                "test/dune",
                "test/test_lambda.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "qcheck_props",
        meta: include_str!("../../../../samples/ocaml/qcheck_props/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "qcheck_props",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/dune",
                "lib/props.ml",
                "test/dune",
                "test/test_props.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "effects_handlers",
        meta: include_str!("../../../../samples/ocaml/effects_handlers/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "effects_handlers",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/async.ml",
                "lib/console.ml",
                "lib/dune",
                "lib/gen.ml",
                "lib/sched.ml",
                "test/dune",
                "test/test_fxdemo.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "domains_mapreduce",
        meta: include_str!("../../../../samples/ocaml/domains_mapreduce/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "domains_mapreduce",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/dune",
                "lib/mapreduce.ml",
                "test/dune",
                "test/test_parallel.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "eio_orders",
        meta: include_str!("../../../../samples/ocaml/eio_orders/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "eio_orders",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/client.ml",
                "lib/dune",
                "lib/protocol.ml",
                "lib/server.ml",
                "test/dune",
                "test/test_orders.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "harbor_cli",
        meta: include_str!("../../../../samples/ocaml/harbor_cli/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "harbor_cli",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/cli.ml",
                "lib/dune",
                "lib/inventory.ml",
                "test/dune",
                "test/test_harbor.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "word_freq",
        meta: include_str!("../../../../samples/ocaml/word_freq/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "word_freq",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/corpus.ml",
                "lib/dune",
                "lib/text.ml",
                "test/dune",
                "test/test_wordlab.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "life_sudoku",
        meta: include_str!("../../../../samples/ocaml/life_sudoku/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "life_sudoku",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "dune",
                "bin/dune",
                "bin/main.ml",
                "lib/dune",
                "lib/life.ml",
                "lib/sudoku.ml",
                "test/dune",
                "test/test_puzzles.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "counter_mvu",
        meta: include_str!("../../../../samples/ocaml/counter_mvu/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "counter_mvu",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "bin/dune",
                "bin/main.ml",
                "bin/unit1.ml",
                "bin/unit1.rfm",
                "lib/dune",
                "lib/counter_core.ml",
                "test/dune",
                "test/test_counter.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "todo_mvu",
        meta: include_str!("../../../../samples/ocaml/todo_mvu/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "todo_mvu",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "bin/dune",
                "bin/main.ml",
                "bin/unit1.ml",
                "bin/unit1.rfm",
                "lib/dune",
                "lib/todo_core.ml",
                "test/dune",
                "test/test_todo.ml"
            ]
        ),
    },
    Sample {
        lang: "ocaml",
        dir: "control_gallery",
        meta: include_str!("../../../../samples/ocaml/control_gallery/sample.toml"),
        files: sample_files!(
            "../../../..",
            "ocaml",
            "control_gallery",
            [
                "README.md",
                "sample.toml",
                "dune-project",
                ".ocamlformat",
                ".gitignore",
                "bin/dune",
                "bin/main.ml",
                "bin/unit1.ml",
                "bin/unit1.rfm",
                "lib/dune",
                "lib/gallery_core.ml",
                "test/dune",
                "test/test_gallery.ml"
            ]
        ),
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_well_formed() {
        crate::register();
        assert_eq!(
            super::super::samples::problems(SAMPLES),
            Vec::<String>::new()
        );
        assert!(
            SAMPLES
                .iter()
                .all(|s| super::super::samples::is_sample(&s.key()))
        );
    }

    #[test]
    fn a_sample_is_made_and_its_main_file_returned() {
        crate::register();
        let d = std::env::temp_dir().join(format!("rs-ocaml-sample-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let open = super::super::samples::create(&SAMPLES[1], &d).unwrap();
        assert_eq!(open, d.join("lib/calc.ml"));
        assert!(d.join("test/test_calc.ml").is_file() && d.join("dune-project").is_file());
        let templates = super::super::samples::templates("OCaml", SAMPLES);
        assert_eq!(templates[0].key, "ocaml_sample_hello_functional");
        assert_eq!(templates[0].title, "OCaml: Sample: Hello Functional");
    }

    fn samples_dir() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/ocaml")
    }

    /// The files of a sample folder on disk (relative, with `/`), without build output.
    fn files_on_disk(dir: &std::path::Path) -> Vec<String> {
        fn walk(root: &std::path::Path, at: &std::path::Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(at).unwrap().flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name == "_build" || name == "_opam" {
                    continue;
                }
                let path = e.path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    out.push(
                        path.strip_prefix(root)
                            .unwrap()
                            .to_string_lossy()
                            .replace('\\', "/"),
                    );
                }
            }
        }
        let mut out = Vec::new();
        walk(dir, dir, &mut out);
        out.sort();
        out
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
        let mut registered: Vec<&str> = SAMPLES.iter().map(|s| s.dir).collect();
        registered.sort();
        assert_eq!(
            folders, registered,
            "a folder under samples/ocaml is not in SAMPLES (or the reverse)"
        );
        for s in SAMPLES {
            let mut listed: Vec<String> = s.files.iter().map(|(p, _)| p.to_string()).collect();
            listed.sort();
            assert_eq!(
                listed,
                files_on_disk(&samples_dir().join(s.dir)),
                "{}: the registered files differ from the folder",
                s.dir
            );
        }
    }

    /// The functional-features samples (README with run/read/exercises, and tests); the tutorial and form samples
    /// are checked by the more general tests.
    const AMPLE: [&str; 17] = [
        "json_pretty",
        "result_pipeline",
        "curry_and_seq",
        "gadt_eval",
        "poly_variants",
        "first_class_modules",
        "monads_by_hand",
        "persistent_trees",
        "parser_combinators",
        "hm_infer",
        "qcheck_props",
        "effects_handlers",
        "domains_mapreduce",
        "eio_orders",
        "harbor_cli",
        "word_freq",
        "life_sudoku",
    ];

    #[test]
    fn there_are_ample_samples_covering_the_functional_features() {
        crate::register();
        let keys: Vec<String> = SAMPLES.iter().map(|s| s.key()).collect();
        for needed in AMPLE {
            assert!(
                keys.contains(&format!("ocaml_sample_{needed}")),
                "missing sample {needed}"
            );
        }
    }

    #[test]
    fn every_sample_is_created_complete_with_readme_and_metadata() {
        crate::register();
        let root = std::env::temp_dir().join(format!("rs-ocaml-all-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut titles = std::collections::HashSet::new();
        for s in SAMPLES {
            let d = root.join(s.dir);
            let open = super::super::samples::create(s, &d).unwrap();
            assert!(
                open.is_file() && open.extension().is_some_and(|e| e == "ml" || e == "md"),
                "{}: opens {}",
                s.dir,
                open.display()
            );
            let title = s.title();
            assert!(
                titles.insert(title.clone()),
                "{}: duplicate title {title}",
                s.dir
            );
            assert!(
                s.pitch().len() >= 40 && s.pitch().len() <= 260,
                "{}: pitch length {}",
                s.dir,
                s.pitch().len()
            );
            let readme = std::fs::read_to_string(d.join("README.md")).unwrap();
            assert!(
                readme.starts_with("# "),
                "{}: README starts with a heading",
                s.dir
            );
            if AMPLE.contains(&s.dir) {
                assert!(
                    readme.contains("Try this"),
                    "{}: README needs 'Try this' exercises",
                    s.dir
                );
                assert!(
                    readme.contains("Run it"),
                    "{}: README says how to run it",
                    s.dir
                );
                assert!(
                    readme.contains("How to read"),
                    "{}: README says how to read it",
                    s.dir
                );
                assert!(d.join("test").is_dir(), "{}: has tests", s.dir);
            }
            assert!(d.join("dune-project").is_file(), "{}: dune-project", s.dir);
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
            for (path, text) in s.files {
                let low = text.to_lowercase();
                for b in BANNED {
                    assert!(!low.contains(b), "{}/{path} mentions {b}", s.dir);
                }
            }
        }
    }

    // ---- the control gallery -------------------------------------------------------------------------------

    /// The text of file `rel` of the control gallery sample, from the table (what New Items writes).
    fn gallery_file(rel: &str) -> &'static str {
        let s = SAMPLES
            .iter()
            .find(|s| s.dir == "control_gallery")
            .expect("the control gallery is a sample");
        s.files
            .iter()
            .find(|(p, _)| *p == rel)
            .unwrap_or_else(|| panic!("no {rel}"))
            .1
    }

    /// The classes whose pages the gallery promises (the OCaml binding's classes only).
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
        let s = SAMPLES
            .iter()
            .find(|s| s.dir == "control_gallery")
            .expect("listed in SAMPLES");
        assert_eq!(s.key(), "ocaml_sample_control_gallery");
        assert_eq!(s.title(), "Control Gallery");
        assert_eq!(s.open(), "bin/unit1.ml");
        let mut files: Vec<&str> = s.files.iter().map(|(p, _)| *p).collect();
        files.sort();
        assert_eq!(
            files,
            [
                ".gitignore",
                ".ocamlformat",
                "README.md",
                "bin/dune",
                "bin/main.ml",
                "bin/unit1.ml",
                "bin/unit1.rfm",
                "dune-project",
                "lib/dune",
                "lib/gallery_core.ml",
                "sample.toml",
                "test/dune",
                "test/test_gallery.ml"
            ]
        );
        // On New Items next to the other samples, and File > New writes it.
        let templates = super::super::samples::templates("OCaml", SAMPLES);
        assert!(
            templates
                .iter()
                .any(|t| t.key == "ocaml_sample_control_gallery"
                    && t.title == "OCaml: Sample: Control Gallery"),
            "New Items lists the gallery"
        );
        let d = std::env::temp_dir().join(format!("rs-ocaml-gallery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let open = super::super::samples::create(s, &d).unwrap();
        assert_eq!(open, d.join("bin/unit1.ml"));
        assert!(d.join("bin/unit1.rfm").is_file() && d.join("test/test_gallery.ml").is_file());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_control_gallery_form_loads_headless_with_every_class_registered() {
        crate::register();
        let text = gallery_file("bin/unit1.rfm");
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
        // Every class has a typed OCaml module (ccl registers it), so the generated unit1_form can link it in.
        let ccl = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bindings/ocaml/ccl");
        for c in &classes {
            assert!(
                super::super::forms::is_bound(c),
                "{c} is not in bindings/capi/classes.txt"
            );
            assert!(
                ccl.join(format!("{c}.ml")).is_file(),
                "{c} has no OCaml module"
            );
        }
        let mut app = ccl::app::App::headless();
        let report = ccl::rfm::load(&mut app, text)
            .unwrap_or_else(|e| panic!("the gallery form does not load: {e}"));
        // (The methods are registered by the generated unit1_form when the program starts, not by the loader.)
        let others: Vec<_> = report
            .warnings
            .iter()
            .filter(|w| !w.contains("method '"))
            .collect();
        assert!(others.is_empty(), "the loader warns: {others:?}");
        let root = report.root.unwrap();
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
        // The bindings work without a line of code: the label follows the track bar.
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
    fn every_method_of_the_control_gallery_form_has_a_registered_handler_in_unit1() {
        crate::register();
        let info = super::super::forms::parse_rfm(gallery_file("bin/unit1.rfm"));
        let unit = gallery_file("bin/unit1.ml");
        let mut missing = Vec::new();
        for m in &info.methods {
            let registered = unit.contains(&format!("Unit1_form.on \"{}\"", m.name));
            // ... and the function it calls is defined (the generated name: `GreetButtonClick` -> `greet_button_click`).
            let function = super::super::ocaml_forms::ml_ident(&m.name);
            let defined = unit.lines().any(|l| {
                l.starts_with(&format!("let {function} "))
                    || l.starts_with(&format!("let {function}="))
            });
            if !registered || !defined {
                missing.push(format!(
                    "{} (registered: {registered}, {function} defined: {defined})",
                    m.name
                ));
            }
        }
        assert!(
            missing.is_empty(),
            "handlers missing in unit1.ml: {missing:?}"
        );
        assert!(
            info.methods.len() >= 60,
            "only {} handlers",
            info.methods.len()
        );
    }

    /// The gallery uses only modules of the binding (a typo here is a compile error on the user's machine).
    #[test]
    fn the_control_gallery_uses_only_binding_modules() {
        crate::register();
        let ccl = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bindings/ocaml/ccl");
        let unit = gallery_file("bin/unit1.ml");
        let mut at = 0;
        while let Some(i) = unit[at..].find("Ccl.") {
            let name: String = unit[at + i + 4..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            at += i + 4 + name.len().max(1);
            if name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                assert!(
                    ccl.join(format!("{name}.ml")).is_file()
                        || ccl.join(format!("{}.ml", name.to_lowercase())).is_file(),
                    "Ccl.{name} is not a module of the OCaml binding"
                );
            }
        }
    }

    /// Where a dune from an opam switch lives, if there is one (PATH first, then `~/.opam/default`).
    fn find_dune() -> Option<(std::path::PathBuf, Option<std::path::PathBuf>)> {
        let on_path = std::env::var_os("PATH").and_then(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join("dune"))
                .find(|c| c.is_file())
        });
        if let Some(d) = on_path {
            return Some((d, None));
        }
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from)?;
        let switch = home.join(".opam/default");
        let dune = switch.join("bin/dune");
        dune.is_file().then_some((dune, Some(switch)))
    }

    /// Builds each sample and runs its tests with the real toolchain (dune on PATH or in ~/.opam/default).  Ignored: it
    /// needs dune; a sample whose library is not installed is noted on stderr and passed.
    #[test]
    #[ignore = "external: dune"]
    fn every_sample_builds_and_passes_its_tests_when_the_toolchain_is_present() {
        crate::register();
        let (dune, switch) = find_dune().expect("dune is not installed");
        let root = std::env::temp_dir().join(format!("rs-ocaml-build-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let run = |s: &'static Sample| -> Result<(), String> {
            let d = root.join(s.dir);
            super::super::samples::create(s, &d).map_err(|e| e.to_string())?;
            let mut cmd = std::process::Command::new(&dune);
            cmd.current_dir(&d).args([
                "build",
                "--root",
                ".",
                "--display=quiet",
                "@all",
                "@runtest",
            ]);
            if let Some(sw) = &switch {
                let path = format!(
                    "{}:{}",
                    sw.join("bin").display(),
                    std::env::var("PATH").unwrap_or_default()
                );
                cmd.env("PATH", path).env("OPAM_SWITCH_PREFIX", sw);
            }
            let out = cmd.output().map_err(|e| e.to_string())?;
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            if out.status.success() {
                Ok(())
            } else if text.contains("not found") && text.contains("Library") {
                eprintln!(
                    "skipped {}: a library is not installed:\n{}",
                    s.dir,
                    text.lines().take(3).collect::<Vec<_>>().join("\n")
                );
                Ok(())
            } else {
                Err(format!(
                    "{}: dune failed:\n{}",
                    s.dir,
                    text.lines().take(40).collect::<Vec<_>>().join("\n")
                ))
            }
        };
        let mut failures = Vec::new();
        // A few at a time: dune is single-threaded for most of a small project.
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
