//! The command line (REL-10): what `final-forge` was asked to do, as a pure function of its arguments, so the
//! classification is testable (the binary's `main` has no tests).

/// The usage text `--help` prints.
pub const USAGE: &str = "\
Usage: final-forge [OPTIONS] [FILE|FOLDER|WORKSPACE]...

  FILE|FOLDER|WORKSPACE   a project folder, a .code-workspace file or files to open

Options:
  -V, --version           print the version and exit
  -h, --help, /?          print this text and exit
  --widgetset=win32|gtk|qt|text   the window toolkit
  --sync-ccl [FOLDER...]  point projects' CCL paths at this installation's CCL
  --mcp-stdio [PORT]      an agent's MCP connection to the running IDE
  --sysdeps [KEYS]        list or install the tools this machine is missing
  --l10n ...              the translators' tool
  --script CMD...         run IDE commands without a window (all following arguments)
  --stdin-commands        the real window, driven by commands on standard input";

/// The options that take the rest of the command line (or a plain mode) and are handled by their own code.
const MODES: [&str; 5] = [
    "--sysdeps",
    "--l10n",
    "--sync-ccl",
    "--mcp-stdio",
    "--script",
];

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Cli {
    /// `--version` / `-V`.
    Version,
    /// `--help` / `-h` / `/?`.
    Help,
    /// An option that does not exist (`--frobnicate`).
    Unknown(String),
    /// Start the program.
    Run(Run),
}

/// A normal start.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Run {
    /// The paths to open, in order (the first folder or workspace is the project; every file is opened in a tab).
    pub files: Vec<String>,
    /// The arguments after `--script`.
    pub script: Vec<String>,
    /// `--stdin-commands`.
    pub stdin_commands: bool,
    /// The special mode asked for (`--sysdeps`, `--l10n`, `--sync-ccl`, `--mcp-stdio`, `--script`), handled by `main`.
    pub mode: Option<String>,
}

/// Classifies `args` (the command line without the program name).
pub fn parse(args: &[String]) -> Cli {
    let mut run = Run::default();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--version" | "-V" => return Cli::Version,
            "--help" | "-h" | "/?" => return Cli::Help,
            "--stdin-commands" => run.stdin_commands = true,
            // `--widgetset text` takes the next argument; `--widgetset=text` is one.
            "--widgetset" => i += 1,
            _ if a.starts_with("--widgetset=") => {}
            "--script" => {
                run.mode = Some(a.to_string());
                run.script = args[i + 1..].to_vec();
                break;
            }
            _ if MODES.contains(&a) => {
                // The mode reads its own arguments (folders, a port, keys).
                run.mode = Some(a.to_string());
                break;
            }
            _ if a.starts_with("--") => return Cli::Unknown(a.to_string()),
            _ => run.files.push(a.to_string()),
        }
        i += 1;
    }
    Cli::Run(run)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Cli {
        parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn version_help_unknown_and_many_files() {
        assert_eq!(p(&["--version"]), Cli::Version);
        assert_eq!(p(&["-V"]), Cli::Version);
        assert_eq!(p(&["--help"]), Cli::Help);
        assert_eq!(p(&["/?"]), Cli::Help);
        assert_eq!(p(&["--frobnicate"]), Cli::Unknown("--frobnicate".into()));
        // Every file argument is kept, in order, and the toolkit option is not a file.
        let Cli::Run(r) = p(&[
            "a.rfm",
            "--widgetset",
            "text",
            "b.rfm",
            "--widgetset=gtk",
            "c.rfm",
        ]) else {
            panic!("a run")
        };
        assert_eq!(r.files, ["a.rfm", "b.rfm", "c.rfm"]);
        assert!(r.mode.is_none() && r.script.is_empty() && !r.stdin_commands);
        // `--script` takes everything after it, even what looks like an option.
        let Cli::Run(r) = p(&["--script", "new Button", "--version", "quit"]) else {
            panic!("a run")
        };
        assert_eq!(r.mode.as_deref(), Some("--script"));
        assert_eq!(r.script, ["new Button", "--version", "quit"]);
        // The other modes read their own arguments.
        let Cli::Run(r) = p(&["--sync-ccl", "--odd-folder"]) else {
            panic!("a run")
        };
        assert_eq!(r.mode.as_deref(), Some("--sync-ccl"));
        let Cli::Run(r) = p(&["--stdin-commands", "x"]) else {
            panic!("a run")
        };
        assert!(r.stdin_commands);
        assert_eq!(r.files, ["x"]);
    }
}
