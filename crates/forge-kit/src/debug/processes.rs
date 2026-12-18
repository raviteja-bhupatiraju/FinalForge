//! The running processes, for Debug > Attach to Process.

/// A process: its id, name and (when known) command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    pub command: String,
}

/// The processes running now, by name.
pub fn list() -> Vec<Process> {
    let mut v = if cfg!(windows) { windows() } else { proc_fs() };
    v.sort_by_cached_key(|p| (p.name.to_lowercase(), p.pid));
    v
}

/// `tasklist /FO CSV /NH` lines: `"name.exe","1234","Console","1","10,000 K"`.
pub fn parse_tasklist(text: &str) -> Vec<Process> {
    text.lines()
        .filter_map(|l| {
            let fields: Vec<&str> = l
                .trim()
                .split("\",\"")
                .map(|f| f.trim_matches('"'))
                .collect();
            let pid = fields.get(1)?.parse().ok()?;
            let name = fields.first()?.to_string();
            Some(Process {
                pid,
                command: name.clone(),
                name,
            })
        })
        .collect()
}

fn windows() -> Vec<Process> {
    let mut cmd = std::process::Command::new("tasklist");
    cmd.args(["/FO", "CSV", "/NH"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    crate::workflow::hide_console(&mut cmd);
    cmd.output()
        .map(|o| parse_tasklist(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

fn proc_fs() -> Vec<Process> {
    let mut out = Vec::new();
    for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        let name = std::fs::read_to_string(e.path().join("comm"))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let command = std::fs::read(e.path().join("cmdline"))
            .map(|b| {
                String::from_utf8_lossy(&b)
                    .replace('\0', " ")
                    .trim()
                    .to_string()
            })
            .unwrap_or_default();
        if !name.is_empty() {
            out.push(Process { pid, name, command });
        }
    }
    out
}

/// The processes whose name, id or command line contain `filter`.
pub fn filter<'a>(all: &'a [Process], filter: &str) -> Vec<&'a Process> {
    let f = filter.trim().to_lowercase();
    all.iter()
        .filter(|p| {
            f.is_empty()
                || p.name.to_lowercase().contains(&f)
                || p.pid.to_string() == f
                || p.command.to_lowercase().contains(&f)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasklist_lines_parse_and_filter() {
        let v = parse_tasklist(
            "\"System Idle Process\",\"0\",\"Services\",\"0\",\"8 K\"\r\n\"hello.exe\",\"4242\",\"Console\",\"1\",\"1,024 K\"\r\nINFO: nothing\r\n",
        );
        assert_eq!(v.len(), 2);
        assert_eq!((v[1].pid, v[1].name.as_str()), (4242, "hello.exe"));
        assert_eq!(filter(&v, "HELLO").len(), 1);
        assert_eq!(filter(&v, "4242").len(), 1);
        assert_eq!(filter(&v, "").len(), 2);
        // This test's own process is listed.
        let me = std::process::id();
        assert!(
            list().iter().any(|p| p.pid == me),
            "the running test is a process"
        );
    }
}
