//! The Go tour: how its lessons are run and checked.
//!
//! The tour (`assets/tutorials/go`) is one Go module (`go.mod` at its root,
//! module `gotour`). A lesson is a package in a folder of its own,
//! `lessons/lessonNN_topic/`, holding `lessonNN_topic.go` (package main: the
//! prose, the walkthrough `main` prints and the exercises) and
//! `lessonNN_topic_test.go` (the tests).
//!
//! * **F9** builds the lesson with `go build -o bin/<stem> ./lessons/<stem>`
//!   and runs the program ([`run_build`]), like the Nim and Zig tours.
//! * **Check Lesson** runs `go test -count=1 ./lessons/<stem>/... -args
//!   -tryexercises` ([`check_args`]).  A plain `go test` skips the exercise
//!   tests (`tour.Exercise(t)` in `internal/tour` skips unless the flag is
//!   given), so a fresh tour is green; with the flag an unsolved exercise
//!   fails, and the lesson is done when every test passes.
//! * The finished lessons are `_solutions/<stem>/<stem>.go` (Go ignores
//!   folders that begin with an underscore) and the output of each one is
//!   `expected/<stem>.out`.
//!
//! The tools are found as for every Go project: the setting of Tools >
//! Options > Languages > Go, then the PATH and the install folders
//! ([`super::go::find_go`]); the environment is [`super::go::go_env`].

use std::path::{Path, PathBuf};

use super::BuildMessage;
use super::tours::Lesson;

/// The flag Check Lesson passes to the tests: it switches the exercises' tests on.
pub const EXERCISES_FLAG: &str = "-tryexercises";

/// The package of a lesson, as `go` takes it (`./lessons/lesson01_hello`).
pub fn package_of(lesson: &Lesson) -> String {
    format!("./lessons/{}", lesson.stem())
}

/// F9: the arguments of `go` that build lesson `lesson`, and the program it
/// makes (relative to the tour).
pub fn run_build(lesson: &Lesson) -> (Vec<String>, PathBuf) {
    let stem = lesson.stem();
    let exe = format!("{stem}{}", std::env::consts::EXE_SUFFIX);
    let program = PathBuf::from("bin").join(exe);
    (
        vec![
            "build".into(),
            "-o".into(),
            program.to_string_lossy().replace('\\', "/"),
            package_of(lesson),
        ],
        program,
    )
}

/// Check Lesson: the arguments of `go` that test lesson `lesson`, its
/// exercises included (and its helper packages, `lessons/<stem>/...`).
pub fn check_args(lesson: &Lesson) -> Vec<String> {
    vec![
        "test".into(),
        "-count=1".into(),
        format!("{}/...", package_of(lesson)),
        "-args".into(),
        EXERCISES_FLAG.into(),
    ]
}

/// The environment a lesson builds in: `go`'s folder on the PATH and the
/// variables of the Go settings.
pub fn env(go: &Path) -> Vec<(String, String)> {
    super::go::go_env(go)
}

/// One line of `go build` / `go test` output as a message.  `go test` names
/// a failing check's file without its folder (`lesson01_hello_test.go:20:
/// ...`); it is looked for under `lessons/` of the tour `dir`.
pub fn parse_line(dir: &Path, line: &str) -> Option<BuildMessage> {
    let mut m = super::go::parse_go_line(dir, line, "error")?;
    if let Some(file) = m.file.clone()
        && !file.exists()
        && let Some(name) = file.file_name()
        && let Ok(lessons) = std::fs::read_dir(dir.join("lessons"))
    {
        for entry in lessons.flatten() {
            let candidate = entry.path().join(name);
            if candidate.is_file() {
                m.file = Some(candidate);
                break;
            }
        }
    }
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lesson(stem: &str) -> Lesson {
        Lesson {
            file: format!("lessons/{stem}/{stem}.go"),
            title: String::new(),
        }
    }

    #[test]
    fn a_lesson_is_a_package_of_the_module() {
        crate::register();
        let l = lesson("lesson05_collections");
        assert_eq!(l.stem(), "lesson05_collections");
        assert_eq!(l.number(), Some(5));
        assert_eq!(package_of(&l), "./lessons/lesson05_collections");
        let (args, program) = run_build(&l);
        assert_eq!((args[0].as_str(), args[1].as_str()), ("build", "-o"));
        assert_eq!(
            args[2],
            format!("bin/lesson05_collections{}", std::env::consts::EXE_SUFFIX)
        );
        assert_eq!(args[3], "./lessons/lesson05_collections");
        assert_eq!(
            program,
            PathBuf::from("bin").join(format!(
                "lesson05_collections{}",
                std::env::consts::EXE_SUFFIX
            ))
        );
        assert_eq!(
            check_args(&l),
            [
                "test",
                "-count=1",
                "./lessons/lesson05_collections/...",
                "-args",
                "-tryexercises"
            ]
        );
    }

    #[test]
    fn test_failures_are_found_in_the_lesson_folder() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("rs_go_tour_parse_{}", std::process::id()));
        let folder = dir.join("lessons").join("lesson01_hello");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("lesson01_hello_test.go"), "package main\n").unwrap();
        let m = parse_line(
            &dir,
            "    lesson01_hello_test.go:20: Greeting(Gopher) = \"\", want \"Hello, Gopher!\"",
        )
        .unwrap();
        assert_eq!(m.file, Some(folder.join("lesson01_hello_test.go")));
        assert_eq!(m.line, 20);
        assert!(m.text.starts_with("Greeting(Gopher)"));
        // A compiler error already names the path from the tour's root.
        let m = parse_line(
            &dir,
            "lessons/lesson01_hello/lesson01_hello.go:7:2: undefined: x",
        )
        .unwrap();
        assert_eq!((m.line, m.column, m.text.as_str()), (7, 2, "undefined: x"));
        assert!(parse_line(&dir, "--- FAIL: TestGreeting (0.00s)").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod hook_tests {
    use crate::lang::tours::{Lesson, check_args, run_build, tool};

    #[test]
    fn the_tour_hooks_build_and_check_a_go_lesson() {
        crate::register();
        let go = Lesson {
            file: "lessons/lesson03_x/lesson03_x.go".into(),
            title: String::new(),
        };
        assert_eq!(
            check_args("go", &go),
            [
                "test",
                "-count=1",
                "./lessons/lesson03_x/...",
                "-args",
                "-tryexercises"
            ]
        );
        assert_eq!(run_build("go", &go).unwrap().0[3], "./lessons/lesson03_x");
        assert_eq!(tool("go"), "go");
    }
}
