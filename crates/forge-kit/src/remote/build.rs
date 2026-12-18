//! Building, running and testing on the target of a remote workspace.
//! The same steps the WSL target uses ([`super::wsl`]), with the transport
//! and path mapping of any workspace: the compiler's messages come back with
//! the target's paths made local ones, so Problems opens the mirrored file.

use std::path::{Path, PathBuf};

use super::workspace::Workspace;
use super::wsl::{BuildCommand, export_env, read_cargo_line, sh_line, sh_quote};
use crate::build::{BuildStep, LineKind};
use crate::lang::testing::TestCommand;

/// A line of a Nim or Zig build as a message, its paths made local.
pub fn read_tool_line(root: &Path, map: &super::PathMap, line: &str) -> LineKind {
    let mapped = map.local_text(line);
    match crate::lang::parse_build_line(root, &mapped) {
        Some(m) => LineKind::Message(m),
        None => LineKind::Status(mapped.trim_start().to_string()),
    }
}

/// The build of the project (language `language`, local folder `local_dir`)
/// on the workspace's target, as one build step.
pub fn build_step(ws: &Workspace, local_dir: &Path, cmd: BuildCommand) -> BuildStep {
    let BuildCommand {
        language,
        cargo_args,
        tool_line,
        wanted,
        caught,
        extra_env,
    } = cmd;
    let map = ws.path_map();
    let mut script = String::new();
    export_env(&mut script, extra_env);
    let read: crate::build::LineReader = if language == "rust" {
        if let Some(dir) = ws.cargo_target_dir(&crate::codegen::package_name(local_dir)) {
            script.push_str(&format!("export CARGO_TARGET_DIR={dir}; "));
        }
        script.push_str(&format!(
            "exec cargo {}",
            cargo_args
                .iter()
                .map(|a| sh_quote(a))
                .collect::<Vec<_>>()
                .join(" ")
        ));
        let manifest = format!("{}/Cargo.toml", ws.remote_root);
        let caught = caught.clone();
        Box::new(move |root, line| read_cargo_line(root, &map, line, &manifest, &wanted, &caught))
    } else {
        script.push_str("exec ");
        script.push_str(tool_line);
        Box::new(move |root, line| read_tool_line(root, &map, line))
    };
    let (program, args) = ws
        .transport
        .supervised_command(Some(&ws.remote_root), &script);
    BuildStep::Run {
        program,
        args,
        dir: local_dir.to_path_buf(),
        env: vec![("MSYS_NO_PATHCONV".into(), "1".into())],
        read,
        on_line: None,
    }
}

/// The program a Nim or Zig build made (a path on the target).
pub fn guess_executable(ws: &Workspace, language: &str) -> Option<String> {
    let root = &ws.local_root;
    match language {
        "zig" => {
            let text = std::fs::read_to_string(root.join("build.zig")).unwrap_or_default();
            let name = text
                .split(".name")
                .skip(1)
                .find_map(|t| t.split('"').nth(1).map(str::to_string))
                .unwrap_or_else(|| crate::codegen::package_name(root));
            Some(format!("{}/zig-out/bin/{name}", ws.remote_root))
        }
        "nim" => {
            let nimble = std::fs::read_dir(root)
                .ok()?
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|x| x == "nimble"))?;
            let text = std::fs::read_to_string(&nimble).unwrap_or_default();
            let bin = text
                .lines()
                .find(|l| l.trim_start().starts_with("bin"))
                .and_then(|l| l.split('"').nth(1).map(str::to_string));
            let name = bin.unwrap_or_else(|| {
                nimble
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default()
            });
            Some(format!("{}/{name}", ws.remote_root))
        }
        _ => None,
    }
}

/// The program and arguments that run `program args` (target paths) on the
/// workspace's target in `cwd`.
pub fn run_command(
    ws: &Workspace,
    cwd: &str,
    program: &str,
    args: &[String],
    env: &[(String, String)],
    tty: bool,
) -> (PathBuf, Vec<String>) {
    if tty {
        ws.transport
            .exec_command(Some(cwd), program, args, env, true)
    } else {
        ws.transport.exec_supervised(Some(cwd), program, args, env)
    }
}

/// A test command made to run on the target: the program by its name (a
/// local `cargo.exe` is `cargo` there), in the mapped folder.
pub fn wrap_test_command(ws: &Workspace, c: &TestCommand) -> TestCommand {
    let program = c.program.to_string_lossy();
    let file = program.rsplit(['\\', '/']).next().unwrap_or_default();
    let program = file
        .strip_suffix(".exe")
        .or_else(|| file.strip_suffix(".EXE"))
        .unwrap_or(file);
    let program = if program.is_empty() {
        "cargo".to_string()
    } else {
        program.to_string()
    };
    let cwd = ws
        .remote_path(&c.dir)
        .unwrap_or_else(|| ws.remote_root.clone());
    let mut script = String::new();
    if program == "cargo"
        && let Some(dir) = ws.cargo_target_dir(&crate::codegen::package_name(&c.dir))
    {
        script.push_str(&format!("export CARGO_TARGET_DIR={dir}; "));
    }
    script.push_str("exec ");
    script.push_str(&sh_line(&program, &c.args));
    let (prog, args) = ws.transport.supervised_command(Some(&cwd), &script);
    TestCommand {
        program: prog,
        args,
        dir: c.dir.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::transport::{SshTarget, Transport};

    fn ws() -> Workspace {
        Workspace {
            name: "dev".into(),
            transport: Transport::Ssh(SshTarget::new("dev")),
            remote_root: "/srv/proj".into(),
            local_root: PathBuf::from("/cache/mirror/proj"),
            mode: crate::remote::workspace::Mode::Mirror,
        }
    }

    #[test]
    fn tests_run_on_the_target_in_the_mapped_folder() {
        let c = TestCommand {
            program: PathBuf::from(r"C:\tools\cargo.exe"),
            args: vec!["test".into(), "--".into(), "my test".into()],
            dir: PathBuf::from("/cache/mirror/proj/sub"),
        };
        let w = wrap_test_command(&ws(), &c);
        assert_eq!(w.program, PathBuf::from("ssh"));
        let script = &crate::remote::transport::ssh_script(&w.args);
        assert!(script.contains("cd /srv/proj/sub || exit 1"), "{script}");
        assert!(script.contains("exec cargo test -- "), "{script}");
        assert!(
            !script.contains("CARGO_TARGET_DIR"),
            "a mirrored folder builds in its own target"
        );
        assert_eq!(w.dir, c.dir);
    }

    #[test]
    fn a_shared_folder_builds_in_its_own_cache() {
        let mut w = ws();
        w.mode = crate::remote::workspace::Mode::Direct;
        let c = TestCommand::new("cargo", &["build"], Path::new("/cache/mirror/proj"));
        assert!(
            crate::remote::transport::ssh_script(&wrap_test_command(&w, &c).args)
                .contains("CARGO_TARGET_DIR")
        );
    }

    #[test]
    fn zig_builds_name_their_program_from_build_zig() {
        let dir = std::env::temp_dir().join(format!("rs-zigb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("build.zig"),
            "const exe = b.addExecutable(.{ .name = \"hello\", });",
        )
        .unwrap();
        let mut w = ws();
        w.local_root = dir.clone();
        assert_eq!(
            guess_executable(&w, "zig").as_deref(),
            Some("/srv/proj/zig-out/bin/hello")
        );
        assert_eq!(guess_executable(&w, "rust"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
