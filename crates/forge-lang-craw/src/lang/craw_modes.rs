//! Run modes of Craw programs, as OCaml and Haskell have them: the fast alternative to compiling.
//!
//! * **Interpreted** (the default): a Debug build (F9, Ctrl+F9 with the Debug configuration) compiles nothing.  The
//!   program runs in Craw's interpreter (`craw repl`), as Run Without Compiling does: it starts at once, and what the
//!   interpreter says reaches the Output pane.  The IDE runs one program file, so the build leaves a small launcher
//!   script (`.craw/<name>-interpreted`, `.cmd` on Windows) that starts `craw repl` on the entry file.  The IDE starts it
//!   without a console window, so a program with forms opens its window and nothing else.
//! * **Compiled**: `craw build --debug`, as before (Craw writes Rust, rustc compiles it).
//!
//! A Release build is always compiled.  Debugging (craw dap) always uses the interpreter ([`super::craw_debug`]).
//!
//! A compiled program with forms is a window program on Windows: Craw's compiler writes console programs, so after the
//! build the program's PE header is set to the Windows GUI subsystem ([`set_gui_subsystem`]) and no console window
//! opens when the program is started by a click.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::designer::build::BuildStep;

/// How a Craw program is built and run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunMode {
    #[default]
    Interpreted,
    Compiled,
}

impl RunMode {
    pub const ALL: [RunMode; 2] = [RunMode::Interpreted, RunMode::Compiled];

    /// The value stored in the settings (`Interpreted` is the empty default).
    pub fn key(self) -> &'static str {
        match self {
            RunMode::Interpreted => "",
            RunMode::Compiled => "compiled",
        }
    }

    pub fn parse(text: &str) -> RunMode {
        match text.trim().to_ascii_lowercase().as_str() {
            "compiled" | "compile" | "native" => RunMode::Compiled,
            _ => RunMode::Interpreted,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            RunMode::Interpreted => "Interpreted (Debug runs in the Craw interpreter, the default)",
            RunMode::Compiled => "Compiled (Debug compiles with craw build --debug)",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            RunMode::Interpreted => "Interpreted",
            RunMode::Compiled => "Compiled",
        }
    }

    /// The next mode, for the cycle command.
    pub fn next(self) -> RunMode {
        match self {
            RunMode::Interpreted => RunMode::Compiled,
            RunMode::Compiled => RunMode::Interpreted,
        }
    }

    /// What the mode does, for the Options page and the status line.
    pub fn help(self) -> &'static str {
        match self {
            RunMode::Interpreted => {
                "A Debug build compiles nothing: F9 runs the program in the Craw interpreter (craw repl). Release builds are compiled."
            }
            RunMode::Compiled => {
                "F9 compiles with craw build --debug (Craw writes Rust, rustc compiles it) and runs the program."
            }
        }
    }
}

/// The text of the Options page about the modes.
pub const MODES_NOTE: &str = "Release builds are compiled. Interpreted runs and debugging support Rust interop when the installed Craw tools provide the native bridge; Rust fragments are compiled and cached. Older tools require a compiled run. A compiled program with forms is a window program on Windows: no console window opens with it.";

static MODE: Mutex<RunMode> = Mutex::new(RunMode::Interpreted);

/// The run mode chosen in the settings.
pub fn run_mode() -> RunMode {
    *MODE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_run_mode(mode: RunMode) {
    *MODE.lock().unwrap_or_else(|e| e.into_inner()) = mode;
}

/// The mode a build really uses: `Err` carries the reason it is compiled instead.  A Release build is compiled
/// without a word (it is what Release means).
pub fn effective(wanted: RunMode, release: bool, crawler_found: bool) -> Result<RunMode, String> {
    if wanted == RunMode::Compiled || release {
        return Ok(RunMode::Compiled);
    }
    if !crawler_found {
        return Err(
            "The Craw interpreter (craw repl) was not found: compiling with craw build --debug."
                .into(),
        );
    }
    Ok(RunMode::Interpreted)
}

pub const RUST_INTEROP_NOTICE: &str = "This Craw program uses Rust interop, but the installed interpreter/debugger does not provide the native bridge. Update the Craw tools, or use Run > Run Without Debugging to compile and run it.";

pub fn uses_rust(text: &str) -> bool {
    use ccl::extra::codeedit::{Highlighter, TokenKind};
    let mut state = 0;
    for line in text.lines() {
        let chars: Vec<char> = line.chars().collect();
        if state == 0 && super::craw_highlight::is_rust_item_line(&chars) {
            return true;
        }
        let (tokens, next) = super::craw_highlight::CrawHighlighter.highlight_line(line, state);
        state = next;
        if tokens.iter().any(|t| t.kind == TokenKind::Macro) {
            return true;
        }
        // Plain identifiers (`rust` after `from`) carry no token, so blank out comments and strings
        // in the line itself and look at what is left.
        let mut code = chars.clone();
        for t in tokens
            .iter()
            .filter(|t| matches!(t.kind, TokenKind::Comment | TokenKind::String))
        {
            for c in &mut code[t.start.min(chars.len())..t.end.min(chars.len())] {
                *c = ' ';
            }
        }
        let code: String = code.into_iter().collect();
        let words: Vec<&str> = code.split_whitespace().collect();
        if words
            .windows(2)
            .any(|w| w[0] == "from" && (w[1] == "rust" || w[1].starts_with("rust.")))
        {
            return true;
        }
    }
    false
}

pub fn requires_compilation(dir: &Path, entry: &Path) -> bool {
    std::fs::read_to_string(entry).is_ok_and(|text| uses_rust(&text))
        || [dir.join("rust"), dir.join("src/rust")]
            .iter()
            .any(|folder| {
                std::fs::read_dir(folder)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .any(|e| e.path().extension().is_some_and(|ext| ext == "rs"))
            })
}

/// A step that only says something in the build output.
pub fn note_step(text: String) -> BuildStep {
    BuildStep::Work {
        status: text,
        work: Box::new(|| Ok(())),
    }
}

/// Where the launcher of `entry` is: `.craw/<stem>-interpreted` (`.cmd` on Windows), beside the compiled program.
pub fn launcher_path(entry: &Path, windows: bool) -> PathBuf {
    let stem = entry
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "main".into());
    entry
        .parent()
        .unwrap_or(Path::new("."))
        .join(".craw")
        .join(format!(
            "{stem}-interpreted{}",
            if windows { ".cmd" } else { "" }
        ))
}

/// The text of the launcher: `craw repl <entry>` (the interpreter `crawler` with its leading arguments `lead`) in `dir` with
/// `env` set, the script's arguments passed on.
pub fn launcher_text(
    windows: bool,
    dir: &Path,
    env: &[(String, String)],
    (crawler, lead): (&Path, &[String]),
    entry: &Path,
) -> String {
    let mut args = lead.to_vec();
    args.push(entry.to_string_lossy().to_string());
    super::launcher::text(windows, "Interpreted", dir, env, crawler, &args, false)
}

/// The steps of a build in the interpreted mode: the entry file must be there, then the launcher is written.  The
/// program they leave is the launcher.
pub fn steps(
    dir: &Path,
    entry: &Path,
    crawler: (&Path, &[String]),
    env: &[(String, String)],
) -> (Vec<BuildStep>, PathBuf) {
    let windows = cfg!(windows);
    let launcher = launcher_path(entry, windows);
    let text = launcher_text(windows, dir, env, crawler, entry);
    let (path, file) = (launcher.clone(), entry.to_path_buf());
    let steps = vec![BuildStep::Work {
        status: format!(
            "Interpreted: {} runs in the Craw interpreter (nothing to compile); writing {}",
            entry.display(),
            launcher.display()
        ),
        work: Box::new(move || {
            if !file.is_file() {
                return Err(format!("{} does not exist", file.display()));
            }
            super::launcher::write(&path, &text)
        }),
    }];
    (steps, launcher)
}

// ---- window programs ------------------------------------------------------------------------

/// Whether Craw source imports the `ui` library (a program with forms): `import ui`, `import ui as u`,
/// `from ui import ...`, at the start of a line.
pub fn imports_ui(text: &str) -> bool {
    text.lines().any(|l| {
        let l = l.split('#').next().unwrap_or("").trim();
        l.strip_prefix("import ").is_some_and(|r| {
            r.split(',')
                .any(|m| m.split_whitespace().next() == Some("ui"))
        }) || l.strip_prefix("from ui import").is_some()
    })
}

/// Whether the project in `dir` with entry file `entry` is a program with forms: it has a `.crawform` (in the
/// folder or `src/`), or its entry file imports `ui`.
pub fn is_gui_project(dir: &Path, entry: &Path) -> bool {
    let has_form = [dir.to_path_buf(), dir.join("src")].iter().any(|d| {
        std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| {
                e.path()
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("crawform"))
            })
    });
    has_form || std::fs::read_to_string(entry).is_ok_and(|t| imports_ui(&t))
}

/// Sets the subsystem of the Windows executable at `path` to GUI (2), so no console window opens with it.  Returns
/// whether the file was changed: it is not a PE file, or is a window program already, when `false`.
pub fn set_gui_subsystem(path: &Path) -> std::io::Result<bool> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)?;
    let mut head = vec![0u8; 4096];
    let n = f.read(&mut head)?;
    head.truncate(n);
    let Some(at) = subsystem_offset(&head) else {
        return Ok(false);
    };
    if u16::from_le_bytes([head[at], head[at + 1]]) != 3 {
        return Ok(false);
    }
    f.seek(SeekFrom::Start(at as u64))?;
    f.write_all(&2u16.to_le_bytes())?;
    Ok(true)
}

/// Where the `Subsystem` field is in the first bytes of a PE file (the same offset in PE32 and PE32+).
fn subsystem_offset(head: &[u8]) -> Option<usize> {
    if head.get(..2)? != b"MZ" {
        return None;
    }
    let pe = u32::from_le_bytes(head.get(0x3c..0x40)?.try_into().ok()?) as usize;
    if head.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let at = pe + 24 + 68;
    head.get(at..at + 2).map(|_| at)
}

/// The step after `craw build` of a program with forms: on Windows its executable becomes a window program.
pub fn gui_step(program: PathBuf) -> BuildStep {
    BuildStep::Work {
        status: "Making the program a window program (no console window)".into(),
        // A program that cannot be patched still runs, with a console: never a build error.
        work: Box::new(move || {
            let _ = set_gui_subsystem(&program);
            Ok(())
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first bytes of a PE file with `subsystem` (a PE header at 0x80).
    fn pe(subsystem: u16) -> Vec<u8> {
        let mut b = vec![0u8; 512];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        let at = 0x80 + 24 + 68;
        b[at..at + 2].copy_from_slice(&subsystem.to_le_bytes());
        b
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ff_craw_modes_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn modes_parse_and_cycle() {
        assert_eq!(RunMode::parse(""), RunMode::Interpreted);
        assert_eq!(RunMode::parse("Compiled"), RunMode::Compiled);
        assert_eq!(RunMode::Interpreted.next(), RunMode::Compiled);
        assert_eq!(RunMode::Compiled.next().next(), RunMode::Compiled);
        assert!(RunMode::ALL.iter().all(|m| RunMode::parse(m.key()) == *m));
    }

    #[test]
    fn rust_interop_is_detected_without_matching_comments_or_strings() {
        for text in [
            super::super::craw_forms::RUST_INTEROP_MAIN,
            "from rust.helpers import checksum\n",
            "from\trust.helpers\timport checksum\n",
            "value = rust:\n    1 + 2\n",
            "value = \u{ae}(1 + 2)\n",
            "fn twice(x: i64) -> i64 { x * 2 }\n",
            "use std::collections::HashMap;\n",
        ] {
            assert!(uses_rust(text), "{text}");
        }
        for text in [
            "import ui\nprint(1)\n",
            "# from rust.helpers import checksum\n",
            "text = 'from rust.helpers import checksum'\n",
            "text = \"\"\"\nfrom rust.helpers import checksum\nvalue = rust:\n\"\"\"\n",
            "text = \"\"\"\nfn twice(x: i64) -> i64 { x * 2 }\n\"\"\"\n",
        ] {
            assert!(!uses_rust(text), "{text}");
        }
    }

    #[test]
    fn the_rust_interop_template_requires_compilation() {
        use crate::lang::Language;
        let dir = scratch("rust_interop_mode");
        super::super::craw::Craw
            .create_from_template("craw_rust_interop", &dir)
            .unwrap();
        assert!(requires_compilation(&dir, &dir.join("main.craw")));
        let project = std::fs::read_to_string(dir.join("craw.toml")).unwrap();
        assert!(
            project.contains("[dependencies]\nsha2 = \"0.10\"\nregex = \"1\"\n"),
            "{project}"
        );
        let helpers = std::fs::read_to_string(dir.join("src/rust/helpers.rs")).unwrap();
        assert!(helpers.contains("use sha2::") && helpers.contains("use regex::Regex;"));
        let main = std::fs::read_to_string(dir.join("main.craw")).unwrap();
        assert!(main.contains("def crates_click") && main.contains("regex::Regex"));
        std::fs::write(dir.join("main.craw"), "import helpers\n").unwrap();
        assert!(requires_compilation(&dir, &dir.join("main.craw")));
        std::fs::remove_dir_all(dir.join("src/rust")).unwrap();
        assert!(!requires_compilation(&dir, &dir.join("main.craw")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn debug_is_interpreted_and_release_is_compiled() {
        assert_eq!(
            effective(RunMode::Interpreted, false, true),
            Ok(RunMode::Interpreted)
        );
        assert_eq!(
            effective(RunMode::Interpreted, true, true),
            Ok(RunMode::Compiled),
            "Release compiles, without a note"
        );
        assert_eq!(
            effective(RunMode::Compiled, false, true),
            Ok(RunMode::Compiled)
        );
        assert!(
            effective(RunMode::Interpreted, false, false)
                .unwrap_err()
                .contains("not found"),
            "no interpreter: compile, and say why"
        );
    }

    #[test]
    fn the_interpreted_build_leaves_a_launcher_for_craw_repl() {
        let d = scratch("launcher");
        std::fs::create_dir_all(d.join("src")).unwrap();
        let entry = d.join("src").join("main.craw");
        std::fs::write(&entry, "print(1)\n").unwrap();
        let (steps, launcher) = steps(
            &d,
            &entry,
            (Path::new("/t/craw"), &["repl".to_string()]),
            &[("CRAW_HOME".into(), "/t".into())],
        );
        assert_eq!(launcher, launcher_path(&entry, cfg!(windows)));
        assert!(launcher.starts_with(d.join("src").join(".craw")));
        assert_eq!(steps.len(), 1);
        let BuildStep::Work { work, .. } = steps.into_iter().next().unwrap() else {
            panic!("a work step")
        };
        work().unwrap();
        let text = std::fs::read_to_string(&launcher).unwrap();
        assert!(
            text.contains("/t/craw")
                && text.contains("repl")
                && text.contains("main.craw")
                && text.contains("CRAW_HOME"),
            "{text}"
        );
        // No entry file: the build says so.
        let (steps, _) = super::steps(
            &d,
            &d.join("missing.craw"),
            (Path::new("/t/craw"), &[]),
            &[],
        );
        let BuildStep::Work { work, .. } = steps.into_iter().next().unwrap() else {
            panic!("a work step")
        };
        assert!(work().unwrap_err().contains("does not exist"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_console_executable_becomes_a_window_program() {
        let d = scratch("pe");
        let exe = d.join("a.exe");
        std::fs::write(&exe, pe(3)).unwrap();
        assert!(set_gui_subsystem(&exe).unwrap(), "console (3) to GUI (2)");
        let bytes = std::fs::read(&exe).unwrap();
        let at = 0x80 + 24 + 68;
        assert_eq!(u16::from_le_bytes([bytes[at], bytes[at + 1]]), 2);
        assert_eq!(bytes.len(), 512, "only the field changes");
        assert!(
            !set_gui_subsystem(&exe).unwrap(),
            "a window program stays as it is"
        );
        std::fs::write(&exe, b"not an executable").unwrap();
        assert!(
            !set_gui_subsystem(&exe).unwrap(),
            "a file that is no PE is left alone"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_program_with_forms_is_found_by_its_import_or_its_form() {
        assert!(imports_ui("import ui\nform = ui.load_form(\"x\")\n"));
        assert!(imports_ui("# c\nimport os, ui  # comment\n"));
        assert!(imports_ui("from ui import run\n"));
        assert!(!imports_ui("import uuid\nprint(\"import ui\")\n"));
        let d = scratch("gui");
        let entry = d.join("main.craw");
        std::fs::write(&entry, "print(1)\n").unwrap();
        assert!(!is_gui_project(&d, &entry));
        std::fs::write(d.join("main.crawform"), "object Form1: Form\n").unwrap();
        assert!(is_gui_project(&d, &entry), "a .crawform makes it one");
        let _ = std::fs::remove_dir_all(&d);
    }
}
