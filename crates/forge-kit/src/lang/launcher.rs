//! Launcher scripts: the IDE runs one program file, so a run mode that starts an interpreter (`runghc`, `ocamlrun`,
//! `dune exec`) leaves a small script the IDE can run like a program.  The script changes to the project folder,
//! sets the tools' environment and starts the interpreter with the arguments it was given.

use std::path::Path;

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn cmd_quote(s: &str) -> String {
    crate::workflow::wincmd::batch_quote(s)
}

/// The script's file name beside `dir/bin`: `bin/<name>-<mode>` (`.cmd` on Windows).
pub fn path(dir: &Path, name: &str, mode: &str, windows: bool) -> std::path::PathBuf {
    dir.join("bin").join(format!(
        "{name}-{mode}{}",
        if windows { ".cmd" } else { "" }
    ))
}

/// The text of a script that runs `program args` in `dir` with `env` set, `label` named in its comment.  The script's own
/// arguments follow `args` (`"$@"` / `%*`), or, when `args_in_env` is set, travel in the variable `RS_ARGS` (for a tool
/// that cannot take them on its command line).
pub fn text(
    windows: bool,
    label: &str,
    dir: &Path,
    env: &[(String, String)],
    program: &Path,
    args: &[String],
    args_in_env: bool,
) -> String {
    let prog = program.to_string_lossy().to_string();
    if windows {
        let mut s = format!(
            "@echo off\r\nchcp 65001 >nul\r\nrem Written by Final Forge for the {label} run mode; every build rewrites it.\r\ncd /d {}\r\n",
            cmd_quote(&dir.to_string_lossy())
        );
        for (k, v) in env {
            s.push_str(&format!("set {}\r\n", cmd_quote(&format!("{k}={v}"))));
        }
        if args_in_env {
            s.push_str("set \"RS_ARGS=%*\"\r\n");
        }
        s.push_str(&cmd_quote(&prog));
        for a in args {
            s.push(' ');
            s.push_str(&cmd_quote(a));
        }
        if !args_in_env {
            s.push_str(" %*");
        }
        s.push_str("\r\nexit /b %ERRORLEVEL%\r\n");
        s
    } else {
        let mut s = format!(
            "#!/bin/sh\n# Written by Final Forge for the {label} run mode; every build rewrites it.\ncd {} || exit 1\n",
            sh_quote(&dir.to_string_lossy())
        );
        for (k, v) in env.iter().filter(|(k, _)| {
            !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        }) {
            s.push_str(&format!("export {k}={}\n", sh_quote(v)));
        }
        if args_in_env {
            s.push_str("RS_ARGS=\"$*\"\nexport RS_ARGS\n");
        }
        s.push_str("exec ");
        s.push_str(&sh_quote(&prog));
        for a in args {
            s.push(' ');
            s.push_str(&sh_quote(a));
        }
        if !args_in_env {
            s.push_str(" \"$@\"");
        }
        s.push('\n');
        s
    }
}

/// Writes the script (executable on Unix), creating its folder.
pub fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn scripts_pass_the_arguments_on() {
        let args = vec!["-f".to_string(), "/g/ghc".into(), "it's.hs".into()];
        let env = vec![("PATH".to_string(), "/a:/b".to_string())];
        let sh = text(
            false,
            "Interpreted",
            Path::new("/p"),
            &env,
            Path::new("/g/runghc"),
            &args,
            false,
        );
        assert!(sh.starts_with("#!/bin/sh\n"));
        assert!(sh.contains("cd '/p' || exit 1\n") && sh.contains("export PATH='/a:/b'\n"));
        assert!(
            sh.ends_with("exec '/g/runghc' '-f' '/g/ghc' 'it'\\''s.hs' \"$@\"\n"),
            "{sh}"
        );
        let sh = text(
            false,
            "Bytecode",
            Path::new("/p"),
            &[],
            Path::new("/g/cabal"),
            &["repl".to_string()],
            true,
        );
        assert!(
            sh.contains("RS_ARGS=\"$*\"") && sh.ends_with("exec '/g/cabal' 'repl'\n"),
            "{sh}"
        );
        let win = text(
            true,
            "Interpreted",
            Path::new("C:\\p"),
            &env,
            Path::new("/g/runghc"),
            &args,
            false,
        );
        assert!(
            win.contains("cd /d \"C:\\p\"\r\n")
                && win.contains("set \"PATH=/a:/b\"\r\n")
                && win.contains("\"/g/runghc\" \"-f\""),
            "{win}"
        );
        assert!(win.contains(" %*\r\nexit /b"));
        assert!(win.starts_with("@echo off\r\nchcp 65001 >nul\r\n"), "{win}");
        let q = text(
            true,
            "Q",
            Path::new("C:\\p"),
            &[],
            Path::new("/g/x"),
            &["--name=a\"b".to_string()],
            false,
        );
        assert!(q.contains("\"--name=a\"\"b\""), "{q}");
        let win = text(
            true,
            "Interpreted",
            Path::new("C:\\p"),
            &[],
            Path::new("/g/cabal"),
            &["repl".to_string()],
            true,
        );
        assert!(
            win.contains("set \"RS_ARGS=%*\"") && !win.contains(" %*\r\n"),
            "{win}"
        );
        assert_eq!(
            path(Path::new("/p"), "demo", "bytecode", true),
            PathBuf::from("/p/bin/demo-bytecode.cmd")
        );
        assert_eq!(
            path(Path::new("/p"), "demo", "bytecode", false),
            PathBuf::from("/p/bin/demo-bytecode")
        );
    }
}
