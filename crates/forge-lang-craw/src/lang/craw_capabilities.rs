use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::workflow::process_tree::{self, ProcessTree};

const OUTPUT_LIMIT: u64 = 16 * 1024;
const TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: SystemTime,
    len: u64,
}

/// A tool and its leading arguments.
type ToolCall = (PathBuf, Vec<String>);

/// The binary asked and what it answered.
type Answer = (Stamp, Option<serde_json::Value>);

static CACHE: LazyLock<Mutex<HashMap<ToolCall, Answer>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// The capabilities a tool printed: a JSON object, else `None`.
fn answer(bytes: &[u8]) -> Option<serde_json::Value> {
    serde_json::from_slice::<serde_json::Value>(bytes)
        .ok()
        .filter(serde_json::Value::is_object)
}

fn rust_interop(capabilities: &serde_json::Value) -> bool {
    capabilities
        .get("rustInterop")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
}

fn probe(tool: &Path, lead: &[String]) -> std::io::Result<Option<serde_json::Value>> {
    let mut command = Command::new(tool);
    command
        .args(lead)
        .arg("--capabilities")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::workflow::hide_console(&mut command);
    process_tree::prepare(&mut command);
    let mut child = command.spawn()?;
    let tree = ProcessTree::attach(&child);
    let Some(stdout) = child.stdout.take() else {
        tree.kill();
        child.kill()?;
        child.wait()?;
        return Ok(None);
    };
    std::thread::scope(|scope| {
        let output = scope.spawn(move || {
            let mut bytes = Vec::new();
            stdout.take(OUTPUT_LIMIT + 1).read_to_end(&mut bytes)?;
            Ok::<_, std::io::Error>(bytes)
        });
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status.success()),
                Ok(None) if started.elapsed() < TIMEOUT => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Ok(None) => break Ok(false),
                Err(error) => break Err(error),
            }
        };
        tree.kill();
        if let Err(error) = child.kill()
            && error.kind() != std::io::ErrorKind::InvalidInput
        {
            return Err(error);
        }
        child.wait()?;
        let bytes = output
            .join()
            .map_err(|_| std::io::Error::other("Craw capability output reader failed"))??;
        let complete = bytes.len() <= usize::try_from(OUTPUT_LIMIT).unwrap_or(0);
        Ok((status? && complete).then(|| answer(&bytes)).flatten())
    })
}

/// What `tool lead... --capabilities` answers, asked once per binary (its path, modified time and
/// size): `None` when it fails, times out (2 s), prints too much or prints no JSON object.
fn capabilities(tool: &Path, lead: &[String]) -> Option<serde_json::Value> {
    let path = tool.canonicalize().ok()?;
    let metadata = std::fs::metadata(&path).ok()?;
    let stamp = Stamp {
        modified: metadata.modified().ok()?,
        len: metadata.len(),
    };
    let key = (path, lead.to_vec());
    if let Ok(cache) = CACHE.lock()
        && let Some((cached, answer)) = cache.get(&key)
        && *cached == stamp
    {
        return answer.clone();
    }
    let answer = probe(&key.0, lead).ok().flatten();
    if let Ok(mut cache) = CACHE.lock() {
        cache.insert(key, (stamp, answer.clone()));
    }
    answer
}

/// Whether the interpreter or debug adapter `tool lead...` (`craw repl`, `crawler`) runs Rust interop.
pub fn supports_rust_interop(tool: &Path, lead: &[String]) -> bool {
    capabilities(tool, lead).is_some_and(|c| rust_interop(&c))
}

/// Whether `craw` is the one executable with modes: it answers `craw repl --capabilities` (an
/// older `craw` has no `repl` mode).
pub fn knows_modes(craw: &Path) -> bool {
    capabilities(craw, &["repl".to_string()]).is_some()
}

#[cfg(test)]
mod tests {
    use super::{answer, rust_interop};

    #[test]
    fn rust_interop_requires_an_explicit_boolean_capability() {
        assert!(answer(br#"{"rustInterop":true}"#).is_some_and(|c| rust_interop(&c)));
        for bytes in [
            br#"{"rustInterop":false}"#.as_slice(),
            br#"{"rustInterop":"true"}"#.as_slice(),
            b"{}".as_slice(),
            b"crawler: unknown option --capabilities".as_slice(),
        ] {
            assert!(!answer(bytes).is_some_and(|c| rust_interop(&c)));
        }
    }

    #[test]
    fn only_a_json_object_is_a_capabilities_answer() {
        assert!(answer(b"{}").is_some());
        for bytes in [
            b"".as_slice(),
            b"[1]",
            b"null",
            b"error: no such file: repl",
        ] {
            assert!(answer(bytes).is_none(), "{bytes:?}");
        }
    }
}
