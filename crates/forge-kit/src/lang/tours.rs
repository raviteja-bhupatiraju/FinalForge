//! The language tours: tutorial projects for Rust, Nim, Zig, Craw and Go, made of
//! numbered lessons that together go through the whole language.  Each
//! lesson is one source file (Rust `lessons/lessonNN_topic.rs`, Nim
//! `lessons/lessonNN_topic.nim`, Zig `lessons/lessonNN_topic.zig`, Go a package
//! `lessons/lessonNN_topic/lessonNN_topic.go`, see `go_tour`) with
//! prose comments, examples its `main` prints, exercises marked `TODO`
//! and tests; the exercises' tests are off until the learner checks the
//! lesson (Rust `#[ignore]`, Nim `-d:tryExercises`, Zig's unsolved
//! exercises skip themselves), so a fresh tour builds and tests green.
//!
//! The tours are the files of `crates/final-forge/assets/tutorials/<lang>`, compiled in
//! (`build.rs` lists them).  `tour.toml` at a tour's root names it, its
//! language and its lessons in order; it is also what makes a folder a
//! tour for the IDE (Help > Language Tours: F9 runs the active lesson,
//! Next/Previous Lesson, Check Lesson).  The lessons a learner finished
//! are listed in the tour's `.rust-studio/tour-done.txt`.

use std::path::{Path, PathBuf};

include!(concat!(env!("OUT_DIR"), "/tutorials.rs"));

/// The file that makes a folder a tour.
pub const MARKER: &str = "tour.toml";
/// The finished lessons (their stems, a line each), in the tour.
pub const PROGRESS: &str = ".rust-studio/tour-done.txt";

/// A tour as New Items and the assistant's `new_project` list it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TourDef {
    /// The [`crate::lang::Language::id`] it teaches (its folder in the assets).
    pub lang: &'static str,
    /// Its name for the `new_project` tool.
    pub key: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// The folder a new copy goes in by default, under Tutorials.
    pub folder: &'static str,
}

pub const TOURS: [TourDef; 5] = [
    TourDef {
        lang: "rust",
        key: "rust_tour",
        title: "Tour: Learn Rust",
        description: "A tutorial project: 30 lessons that go through the whole Rust language, from variables and ownership to traits, generics, lifetimes, smart pointers, threads, async, macros, unsafe and FFI, testing, Cargo and the 2024 edition. Each lesson is a program of its own (lessons/): prose comments explain it, F9 runs the lesson in the editor, and its exercises (TODO) have tests that Help > Language Tours > Check Lesson (Ctrl+Alt+K) runs. Ctrl+Alt+PgDn goes to the next lesson. Needs Rust.",
        folder: "Rust",
    },
    TourDef {
        lang: "nim",
        key: "nim_tour",
        title: "Tour: Learn Nim",
        description: "A tutorial project: 25 lessons that go through the whole Nim language: syntax, types, procs and UFCS, iterators and closures, generics and concepts, object variants, inheritance and methods, exceptions and effects, ARC/ORC memory management with destructors and move semantics, templates and macros, compile-time execution, modules, the C FFI, async, threads and unittest. F9 runs the lesson in the editor; Check Lesson (Ctrl+Alt+K) runs its exercises' tests. Needs Nim.",
        folder: "Nim",
    },
    TourDef {
        lang: "zig",
        key: "zig_tour",
        title: "Tour: Learn Zig",
        description: "A tutorial project: 25 lessons that go through the whole Zig language: integers of any width, optionals, error unions, defer, comptime and reflection, structs, enums and tagged unions, slices and pointers, allocators and memory ownership, packed and extern structs, builtins, SIMD vectors, C interop, threads, std.Io, testing and build.zig. Every lesson has a build step (zig build lessonNN_topic) that F9 runs; Check Lesson (Ctrl+Alt+K) runs its tests. Needs Zig 0.17.",
        folder: "Zig",
    },
    TourDef {
        lang: "craw",
        key: "craw_tour",
        title: "Tour: Learn Craw",
        description: "A tutorial project: 20 lessons that go through the whole Craw language: values and strings, collections, control flow, functions and lambdas, pattern matching, data classes and classes, components with properties and events, templates and macros, modules, generators, pipes and composition, optional values and errors, arrays, the interpreter against the compiler, Rust interop, forms (.crawform) and a Snake game. F9 runs the lesson in the interpreter (Rust interop in the compiler); Check Lesson (Ctrl+Alt+K) runs it and reads its [OK] / [SKIPPED] / [FAILED] lines. Needs the Craw tools.",
        folder: "Craw",
    },
    TourDef {
        lang: "go",
        key: "go_tour",
        title: "Tour: Learn Go",
        description: "A tutorial project: 18 lessons that go through the whole Go language: packages and printing, types and constants, control flow, functions with closures and defer, slices and maps, strings and runes, structs and methods, interfaces and embedding, errors (wrapping, errors.Is and errors.As), pointers, goroutines, channels and select, sync and context, generics, testing, modules and packages, files and JSON, an HTTP server with httptest and a concurrent capstone. Every lesson is a package of one module (lessons/lessonNN_topic): F9 builds and runs it, Check Lesson (Ctrl+Alt+K) runs go test with its exercises. Needs Go 1.23 or later.",
        folder: "Go",
    },
];

/// The tour of language `lang`.
pub fn def(lang: &str) -> Option<&'static TourDef> {
    TOURS.iter().find(|t| t.lang == lang)
}

/// A lesson: its file (relative to the tour, `/` separated) and title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lesson {
    pub file: String,
    pub title: String,
}

impl Lesson {
    /// Its file's stem: the Rust binary, the Zig build step, the Nim
    /// program (`lesson05_functions`).
    pub fn stem(&self) -> String {
        Path::new(&self.file)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Its number (`5` of `lesson05_functions`).
    pub fn number(&self) -> Option<u32> {
        self.stem()
            .strip_prefix("lesson")?
            .split('_')
            .next()?
            .parse()
            .ok()
    }
}

/// A tour's `tour.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tour {
    pub title: String,
    /// The language id (`rust`).
    pub language: String,
    /// The tool version it was written for (`Zig 0.17.0`).
    pub written_for: String,
    pub lessons: Vec<Lesson>,
}

impl Tour {
    /// The index of the lesson whose file is `path` (absolute, in the
    /// tour at `root`, or relative to it).
    pub fn lesson_index(&self, root: &Path, path: &Path) -> Option<usize> {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        self.lessons
            .iter()
            .position(|l| l.file.eq_ignore_ascii_case(&rel))
    }

    /// The lesson after `current` (the first when none), or before it.
    pub fn step(&self, current: Option<usize>, forward: bool) -> Option<usize> {
        match (current, forward) {
            (None, _) => (!self.lessons.is_empty()).then_some(0),
            (Some(i), true) => (i + 1 < self.lessons.len()).then_some(i + 1),
            (Some(i), false) => i.checked_sub(1),
        }
    }
}

/// Reads a `tour.toml`.
pub fn parse(text: &str) -> Option<Tour> {
    let doc = text.parse::<toml_edit::DocumentMut>().ok()?;
    let s = |k: &str| {
        doc.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string()
    };
    let lessons = doc
        .get("lesson")
        .and_then(|l| l.as_array_of_tables())
        .map(|a| {
            a.iter()
                .filter_map(|t| {
                    let file = t.get("file")?.as_str()?.to_string();
                    // FEATB-29: a lesson stays inside the tour folder.
                    let p = Path::new(&file);
                    if p.is_absolute()
                        || file.starts_with(['/', '\\'])
                        || file.split(['/', '\\']).any(|c| c == "..")
                        || p.components().any(|c| {
                            matches!(
                                c,
                                std::path::Component::ParentDir | std::path::Component::Prefix(_)
                            )
                        })
                    {
                        return None;
                    }
                    let title = t
                        .get("title")
                        .and_then(|v| v.as_str())
                        .unwrap_or(&file)
                        .to_string();
                    Some(Lesson { file, title })
                })
                .collect()
        })
        .unwrap_or_default();
    let tour = Tour {
        title: s("title"),
        language: s("language"),
        written_for: s("written_for"),
        lessons,
    };
    (!tour.language.is_empty()).then_some(tour)
}

/// The files of the tour of `lang`: (path in the tour, text).
pub fn files(lang: &str) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
    TOUR_FILES
        .iter()
        .filter(move |(l, _, _)| *l == lang)
        .map(|(_, p, t)| (*p, *t))
}

/// The tour of `lang` as compiled in.
pub fn embedded(lang: &str) -> Option<Tour> {
    files(lang)
        .find(|(p, _)| *p == MARKER)
        .and_then(|(_, t)| parse(t))
}

/// The tour in `dir` (its `tour.toml`).
pub fn load(dir: &Path) -> Option<Tour> {
    parse(&std::fs::read_to_string(dir.join(MARKER)).ok()?)
}

/// The tour `path` (a file or folder) is in: its root and its tour.
pub fn find(path: &Path) -> Option<(PathBuf, Tour)> {
    let mut dir = if path.is_dir() { path } else { path.parent()? };
    loop {
        if let Some(t) = load(dir) {
            return Some((dir.to_path_buf(), t));
        }
        dir = dir.parent()?;
    }
}

/// Writes a fresh copy of the tour of `lang` in `dir` (made when
/// missing; it must not hold a project already) and returns its first
/// lesson.
pub fn create(lang: &str, dir: &Path) -> std::io::Result<PathBuf> {
    let tour = embedded(lang).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("there is no {lang} tour"),
        )
    })?;
    if dir.join(MARKER).exists() || crate::lang::of_project(dir).is_some() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("{} already holds a project", dir.display()),
        ));
    }
    for (path, text) in files(lang) {
        let to = dir.join(path);
        if let Some(p) = to.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::write(&to, text)?;
    }
    let first = tour
        .lessons
        .first()
        .map(|l| dir.join(&l.file))
        .unwrap_or_else(|| dir.join(MARKER));
    Ok(first)
}

/// Where tours go by default: `Documents\Final Forge\Tutorials`.
pub fn tutorials_dir() -> Option<PathBuf> {
    let home = crate::lang::home_dir()?;
    let docs = home.join("Documents");
    Some(
        if docs.is_dir() || cfg!(windows) {
            docs
        } else {
            home
        }
        .join("Final Forge")
        .join("Tutorials"),
    )
}

/// The default folder of the tour of `lang` (`...\Tutorials\Rust`).
pub fn default_dir(lang: &str) -> Option<PathBuf> {
    Some(tutorials_dir()?.join(def(lang)?.folder))
}

/// The folder a copy goes in when the learner picks `chosen`: `chosen`
/// itself when it is empty (or missing) or holds this tour already,
/// else a folder for the tour inside it (`chosen\rust-tour`).
pub fn folder_for(lang: &str, chosen: &Path) -> PathBuf {
    let empty = std::fs::read_dir(chosen).map_or(true, |mut d| d.next().is_none());
    if empty || load(chosen).is_some_and(|t| t.language == lang) {
        chosen.to_path_buf()
    } else {
        chosen.join(format!("{lang}-tour"))
    }
}

// ---- progress -------------------------------------------------------------------

/// The stems of the lessons finished in the tour at `root`.
pub fn done(root: &Path) -> Vec<String> {
    std::fs::read_to_string(root.join(PROGRESS))
        .map(|t| {
            t.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Marks lesson `stem` finished.
pub fn mark_done(root: &Path, stem: &str) -> std::io::Result<()> {
    let mut list = done(root);
    if list.iter().any(|s| s == stem) {
        return Ok(());
    }
    list.push(stem.to_string());
    let file = root.join(PROGRESS);
    if let Some(p) = file.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(file, list.join("\n") + "\n")
}

// ---- running and checking a lesson -------------------------------------------------

/// The tool a lesson of `lang` builds with (`cargo`, `nim`, `zig`).
pub fn tool(lang: &str) -> &'static str {
    match lang {
        "nim" => "nim",
        "zig" => "zig",
        "go" => "go",
        // `craw repl`, the interpreter (a lesson that needs the compiler runs `craw run`).
        "craw" => "craw",
        _ => "cargo",
    }
}

/// How F9 builds lesson `lesson` of a Nim or Zig tour: the tool's
/// arguments, and the program it makes (relative to the tour).  A Rust
/// lesson runs as the run configuration `--bin <stem>` does (`None`).
pub fn run_build(lang: &str, lesson: &Lesson) -> Option<(Vec<String>, PathBuf)> {
    let stem = lesson.stem();
    let exe = format!("{stem}{}", std::env::consts::EXE_SUFFIX);
    match lang {
        "nim" => Some((
            vec![
                "c".into(),
                "--hints:off".into(),
                "--outdir:bin".into(),
                lesson.file.clone(),
            ],
            PathBuf::from("bin").join(exe),
        )),
        "zig" => Some((
            vec!["build".into(), stem],
            PathBuf::from("zig-out").join("bin").join(exe),
        )),
        other => super::by_id(other).and_then(|l| l.tour_build(lesson)),
    }
}

/// The arguments of Check Lesson: the lesson's tests, its exercises'
/// included.
pub fn check_args(lang: &str, lesson: &Lesson) -> Vec<String> {
    let stem = lesson.stem();
    match lang {
        "nim" => vec![
            "c".into(),
            "-r".into(),
            "--hints:off".into(),
            "-d:tryExercises".into(),
            "--outdir:bin".into(),
            lesson.file.clone(),
        ],
        "zig" => vec![
            "build".into(),
            format!("test-{stem}"),
            "--summary".into(),
            "all".into(),
        ],
        // The lesson prints [OK] / [SKIPPED] / [FAILED] lines and exits 1 on a failure.
        "craw" => vec![lesson.file.clone()],
        other => super::by_id(other)
            .and_then(|l| l.tour_check_args(lesson))
            .unwrap_or_else(|| {
                vec![
                    "test".into(),
                    "--bin".into(),
                    stem,
                    "--".into(),
                    "--include-ignored".into(),
                ]
            }),
    }
}

/// How many tests `output` (of Check Lesson) says were skipped or
/// ignored: a count before `skip`, `skipped` or `ignored` (`2 skipped`,
/// `1 skip`, `0 ignored`), and Nim's `[SKIPPED]` lines.
pub fn skipped(output: &str) -> usize {
    let mut n = 0;
    for line in output.lines() {
        if line.trim_start().starts_with("[SKIPPED]") {
            n += 1;
            continue;
        }
        let words: Vec<&str> = line
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';' || c == '(' || c == ')')
            .filter(|w| !w.is_empty())
            .collect();
        for w in words.windows(2) {
            let word = w[1].to_ascii_lowercase();
            if (word.starts_with("skip") || word.starts_with("ignored"))
                && let Ok(k) = w[0].parse::<usize>()
            {
                n += k;
            }
        }
    }
    n
}

/// Whether Check Lesson passed: the tests succeeded and none was
/// skipped (an unsolved Zig exercise skips itself).
pub fn check_passed(success: bool, output: &str) -> bool {
    success && skipped(output) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lessons_outside_the_tour_are_dropped() {
        let t = parse(
            "language = \"rust\"\n[[lesson]]\nfile = \"../x.rs\"\n[[lesson]]\nfile = \"/etc/x\"\n[[lesson]]\nfile = \"lessons/a.rs\"\n",
        )
        .unwrap();
        assert_eq!(t.lessons.len(), 1);
        assert_eq!(t.lessons[0].file, "lessons/a.rs");
    }

    #[test]
    fn every_tour_is_compiled_in_with_its_lessons() {
        for t in TOURS {
            let tour = embedded(t.lang).unwrap_or_else(|| panic!("the {} tour", t.lang));
            assert_eq!(tour.language, t.lang);
            assert!(!tour.lessons.is_empty());
            assert!(
                t.description
                    .contains(&format!("{} lessons", tour.lessons.len())),
                "{}: {} lessons",
                t.key,
                tour.lessons.len()
            );
            for (i, l) in tour.lessons.iter().enumerate() {
                assert_eq!(
                    l.number(),
                    Some(i as u32 + 1),
                    "{} is lesson {}",
                    l.file,
                    i + 1
                );
                assert!(
                    files(t.lang).any(|(p, _)| p == l.file),
                    "{} is compiled in",
                    l.file
                );
            }
        }
    }

    #[test]
    fn lessons_step_and_checks_count_skips() {
        let tour = parse("language = \"zig\"\n[[lesson]]\nfile = \"lessons/lesson01_a.zig\"\ntitle = \"A\"\n[[lesson]]\nfile = \"lessons/lesson02_b.zig\"\n").unwrap();
        assert_eq!(tour.lessons[1].title, "lessons/lesson02_b.zig");
        let root = Path::new("/t");
        assert_eq!(
            tour.lesson_index(root, &root.join("lessons").join("lesson02_b.zig")),
            Some(1)
        );
        assert_eq!(tour.lesson_index(root, &root.join("build.zig")), None);
        assert_eq!(tour.step(None, true), Some(0));
        assert_eq!(tour.step(Some(0), true), Some(1));
        assert_eq!(tour.step(Some(1), true), None);
        assert_eq!(tour.step(Some(0), false), None);
        assert_eq!(
            skipped("Build Summary: 3/3 steps succeeded; 4/6 tests passed; 2 skipped"),
            2
        );
        assert_eq!(skipped("run test 4 pass, 1 skip (5 total)"), 1);
        assert_eq!(
            skipped("test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured"),
            0
        );
        assert_eq!(skipped("  [OK] adds\n  [SKIPPED] exercise: doubles\n"), 1);
        assert!(check_passed(true, "5 passed; 0 skipped"));
        assert!(!check_passed(false, ""));
        let l = &tour.lessons[0];
        assert_eq!(run_build("zig", l).unwrap().0, ["build", "lesson01_a"]);
        assert_eq!(
            check_args(
                "rust",
                &Lesson {
                    file: "lessons/lesson03_x.rs".into(),
                    title: String::new()
                }
            ),
            ["test", "--bin", "lesson03_x", "--", "--include-ignored"]
        );
    }
}
