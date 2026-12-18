//! Local debugpy launches use the same project entry as Run. The manager starts
//! the adapter in the activated environment; debugpy uses its own interpreter
//! for the debuggee.
use std::path::Path;

use serde_json::{Value, json};

use super::debug::{DebugSupport, LaunchSpec, generic_launch};
use super::python_project::{self as project, RunTarget};
use crate::debug::{Adapter, AdapterKind};

pub(super) struct PythonDebug;

// Report the actual interpreter even when the adapter cannot start. The DAP
// client includes the adapter's stderr in its exit diagnostic.
const ADAPTER: &str = r#"import importlib.util, runpy, sys
if importlib.util.find_spec("debugpy") is None:
    sys.exit(f"Install debugpy in the Python environment used by {sys.executable}")
runpy.run_module("debugpy.adapter", run_name="__main__", alter_sys=True)"#;

impl DebugSupport for PythonDebug {
    fn adapters(&self) -> Vec<AdapterKind> {
        vec![AdapterKind::Debugpy]
    }

    fn source_launch(&self) -> Option<super::debug::SourceLaunch> {
        Some(launch)
    }
}

fn launch(
    dir: &Path,
    active: Option<&Path>,
    configured: &str,
    spec: &LaunchSpec,
) -> Result<(Adapter, Value), String> {
    let mut arguments = generic_launch(AdapterKind::Debugpy, spec);
    let (program, mut args) = if let Some(manager) = project::manager_of(dir) {
        let (_, target) = project::run_target(dir, active)
            .ok_or("The Python project has no runnable entry point.")?;
        apply_target(dir, target, &mut arguments)?;
        let manager_path = manager.locate().ok_or_else(|| {
            format!(
                "{} was not found. {}",
                manager.name(),
                manager.install_hint()
            )
        })?;
        (manager_path, vec!["run".to_string(), "python".to_string()])
    } else {
        let file = active
            .filter(|file| super::python::is_python(file))
            .ok_or("Open a Python file to debug.")?;
        arguments["program"] = json!(file);
        if configured.trim().is_empty() {
            return Err("Set the Python interpreter in Tools > Options > Python.".into());
        }
        (configured.trim().into(), Vec::new())
    };
    args.extend(["-c".into(), ADAPTER.into()]);
    Ok((
        Adapter {
            kind: AdapterKind::Debugpy,
            program,
            args,
        },
        arguments,
    ))
}

fn apply_target(dir: &Path, target: RunTarget, args: &mut Value) -> Result<(), String> {
    let fields = args
        .as_object_mut()
        .expect("generic_launch returns an object");
    fields.remove("program");
    match target {
        RunTarget::File(file) => {
            fields.insert("program".into(), json!(file));
        }
        RunTarget::Module(module) => {
            fields.insert("module".into(), json!(module));
        }
        RunTarget::Script(name) => {
            let doc = project::read_toml(&dir.join("pyproject.toml"))
                .ok_or("Cannot read pyproject.toml.")?;
            let entry = doc
                .get("project")
                .and_then(|p| p.get("scripts")?.get(&name)?.as_str())
                .ok_or("The Python entry point has changed.")?;
            // Match a console script wrapper, including argv[0] and its exit code.
            fields.insert("code".into(), json!(format!("import sys\nfrom importlib.metadata import EntryPoint\nsys.argv[0] = {}\nsys.exit(EntryPoint(name=sys.argv[0], value={}, group='console_scripts').load()())", json!(name), json!(entry))));
        }
        RunTarget::Task(name) => {
            let path = project::manifest(dir);
            let doc = project::read_toml(&path).ok_or("Cannot read the Pixi manifest.")?;
            let pixi = if path.ends_with("pixi.toml") {
                Some(doc.as_item())
            } else {
                doc.get("tool").and_then(|tool| tool.get("pixi"))
            };
            let task = pixi.and_then(|p| p.get("tasks")?.get(&name));
            let unsupported = || {
                format!(
                    "Debugging Pixi task {name} requires a direct Python script or module command."
                )
            };
            let task = task.ok_or_else(unsupported)?;
            // A task may depend on other tasks or be a shell pipeline. Silently
            // dropping that work would run a different program.
            let mut task_dir = dir.to_path_buf();
            let cmd = if task.as_str().is_some() {
                task
            } else {
                let table = task
                    .as_table_like()
                    .filter(|t| {
                        t.iter()
                            .all(|(k, _)| matches!(k, "cmd" | "description" | "cwd" | "env"))
                    })
                    .ok_or_else(unsupported)?;
                if let Some(cwd) = table.get("cwd") {
                    let cwd = cwd
                        .as_str()
                        .filter(|cwd| !cwd.contains('$'))
                        .ok_or_else(unsupported)?;
                    task_dir = dir.join(cwd);
                    fields.insert("cwd".into(), json!(task_dir));
                }
                if let Some(env) = table.get("env") {
                    let vars = fields
                        .get_mut("env")
                        .and_then(Value::as_object_mut)
                        .ok_or_else(unsupported)?;
                    for (key, value) in env.as_table_like().ok_or_else(unsupported)?.iter() {
                        let value = value
                            .as_str()
                            .filter(|value| !value.contains('$'))
                            .ok_or_else(unsupported)?;
                        vars.insert(key.to_owned(), json!(value));
                    }
                }
                table.get("cmd").ok_or_else(unsupported)?
            };
            let words = if let Some(array) = cmd.as_array() {
                array
                    .iter()
                    .map(|word| word.as_str().map(str::to_owned))
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(unsupported)?
            } else {
                let line = cmd
                    .as_str()
                    .filter(|s| {
                        !s.contains([
                            ';', '&', '|', '$', '>', '<', '`', '\'', '*', '?', '\n', '\\', '#',
                            '~', '(', ')', '{', '}',
                        ]) && s.matches('"').count() % 2 == 0
                    })
                    .ok_or_else(unsupported)?;
                crate::designer::shared::split_args(line)
            };
            let (python, rest) = words.split_first().ok_or_else(unsupported)?;
            if !matches!(python.as_str(), "python" | "python3") {
                return Err(unsupported());
            }
            let rest = rest.strip_prefix(&["-u".to_owned()]).unwrap_or(rest);
            let rest = match rest {
                [flag, module, rest @ ..] if flag == "-m" => {
                    fields.insert("module".into(), json!(module));
                    rest
                }
                [file, rest @ ..] if !file.starts_with('-') => {
                    fields.insert("program".into(), json!(task_dir.join(file)));
                    rest
                }
                _ => return Err(unsupported()),
            };
            let forwarded = fields
                .get_mut("args")
                .and_then(Value::as_array_mut)
                .expect("generic_launch supplies argument array");
            forwarded.splice(..0, rest.iter().map(|arg| json!(arg)));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loose_script_preserves_interpreter_arguments_and_environment() {
        let dir = std::env::temp_dir().join(format!("python debug {}", std::process::id()));
        let file = dir.join("entry point.py");
        let spec = LaunchSpec {
            program: file.clone(),
            cwd: dir.clone(),
            args: vec!["two words".into(), "--verbose".into()],
            env: vec![("DEBUG_LABEL".into(), "value with spaces".into())],
            stop_on_entry: true,
        };
        let interpreter = dir.join("custom python");
        use crate::lang::Language;
        let support = super::super::python::Python.debug().unwrap();
        assert_eq!(support.adapters(), vec![AdapterKind::Debugpy]);
        let prepare = support.source_launch().unwrap();
        let (adapter, request) =
            prepare(&dir, Some(&file), interpreter.to_str().unwrap(), &spec).unwrap();
        assert_eq!(adapter.program, interpreter);
        assert_eq!(request["program"], json!(file));
        assert_eq!(request["cwd"], json!(dir));
        assert_eq!(request["args"], json!(["two words", "--verbose"]));
        assert_eq!(request["env"]["DEBUG_LABEL"], "value with spaces");
        assert_eq!(request["stopOnEntry"], true);
        assert!(launch(&dir, Some(&file), "", &spec).is_err());
    }

    #[test]
    fn managed_launches_follow_the_entry_selected_by_run() {
        let dir = std::env::temp_dir().join(format!("python debug managed {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("pyproject.toml"),
            "[project.scripts]\ncli = 'example:main'\n",
        )
        .unwrap();
        let mut args = generic_launch(AdapterKind::Debugpy, &LaunchSpec::default());
        let (_, target) = project::run_target(&dir, None).unwrap();
        apply_target(&dir, target, &mut args).unwrap();
        assert!(args["code"].as_str().unwrap().contains("example:main"));
        std::fs::write(
            dir.join("pixi.toml"),
            "[tasks]\nstart = 'python \"app with spaces.py\" --preset'\n",
        )
        .unwrap();
        let mut args = generic_launch(
            AdapterKind::Debugpy,
            &LaunchSpec {
                args: vec!["forwarded".into()],
                ..Default::default()
            },
        );
        let (_, target) = project::run_target(&dir, None).unwrap();
        apply_target(&dir, target, &mut args).unwrap();
        assert_eq!(args["program"], json!(dir.join("app with spaces.py")));
        assert_eq!(args["args"], json!(["--preset", "forwarded"]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "requires a Python interpreter in FINAL_FORGE_DEBUG_PYTHON"]
    fn missing_debugpy_reports_the_interpreter_used() {
        let python = std::env::var("FINAL_FORGE_DEBUG_PYTHON").unwrap();
        let out = std::process::Command::new(&python)
            .args(["-I", "-S", "-c", ADAPTER])
            .output()
            .unwrap();
        assert!(!out.status.success());
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(
            stderr.contains("Install debugpy") && stderr.contains(&python),
            "{stderr}"
        );
    }
}
