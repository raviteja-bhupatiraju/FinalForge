//! Linux `perf`: the record command (with DWARF call graphs: release
//! builds have no frame pointers), the script command, and the parser of
//! `perf script`'s output into a [`Profile`].

use std::collections::HashMap;
use std::path::PathBuf;

use super::{Frame, Profile};

/// The sampling frequency (Hz): about every millisecond, a little off so
/// it does not beat with periodic work.
pub const FREQUENCY: u32 = 997;

/// `perf record`'s arguments for `program args`, writing `data`.
pub fn record_args(data: &str, program: &str, args: &[String]) -> Vec<String> {
    let mut a: Vec<String> = [
        "record",
        "-F",
        &FREQUENCY.to_string(),
        "-g",
        "--call-graph",
        "dwarf,8192",
        "-e",
        "cpu-clock",
        "-o",
        data,
        "--",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    a.push(program.to_string());
    a.extend(args.iter().cloned());
    a
}

/// `perf script`'s arguments for `data` (functions, modules and source
/// lines of each stack).
pub fn script_args(data: &str) -> Vec<String> {
    [
        "script",
        "-i",
        data,
        "-F",
        "comm,tid,time,ip,sym,dso,srcline",
        "--inline",
        "--full-source-path",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// A stack line: `    55d0c8a3b1c4 app::work+0x24 (/home/me/app)`.
fn frame_line(l: &str) -> Option<(String, String)> {
    let t = l.trim();
    let (addr, rest) = t.split_once(char::is_whitespace)?;
    if addr.is_empty() || !addr.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let rest = rest.trim();
    let (sym, dso) = match rest.rfind(" (") {
        Some(i) if rest.ends_with(')') => (&rest[..i], &rest[i + 2..rest.len() - 1]),
        _ => (rest, ""),
    };
    let sym = match sym.rfind("+0x") {
        Some(i) => &sym[..i],
        None => sym,
    };
    let sym = if sym.is_empty() || sym == "[unknown]" {
        format!("0x{addr}")
    } else {
        sym.to_string()
    };
    let module = dso.rsplit('/').next().unwrap_or(dso).to_string();
    Some((sym, module))
}

/// A `srcline` line: `  main.rs:12` or `  /home/me/p/src/main.rs:12`.
fn src_line(l: &str) -> Option<(PathBuf, u32)> {
    let t = l.trim();
    let (file, line) = t.rsplit_once(':')?;
    let line: u32 = line.trim().parse().ok()?;
    if file.is_empty() || file.starts_with("??") || line == 0 {
        return None;
    }
    Some((PathBuf::from(file), line))
}

/// Reads `perf script` output line by line (FEATB-06: the text of a long recording
/// is never held whole).  `map_file` turns a file perf printed into the one to open.
pub struct ScriptParser<'a> {
    p: Profile,
    index: HashMap<Frame, u32>,
    stack: Vec<Frame>,
    first_time: Option<f64>,
    last_time: f64,
    map_file: &'a dyn Fn(&str) -> PathBuf,
}

impl<'a> ScriptParser<'a> {
    pub fn new(map_file: &'a dyn Fn(&str) -> PathBuf) -> Self {
        ScriptParser {
            p: Profile {
                tool: "perf".into(),
                interval_ms: 1000.0 / FREQUENCY as f64,
                ..Default::default()
            },
            index: HashMap::new(),
            stack: Vec::new(),
            first_time: None,
            last_time: 0.0,
            map_file,
        }
    }

    fn flush(&mut self) {
        if !self.stack.is_empty() {
            self.p.add_sample(&self.stack, &mut self.index);
            self.stack.clear();
        }
    }

    /// The next line of the output.
    pub fn line(&mut self, l: &str) {
        if l.trim().is_empty() {
            self.flush();
            return;
        }
        if !l.starts_with(char::is_whitespace) {
            // A header: the time is the field ending with ':' that parses.
            self.flush();
            if self.p.program.is_empty() {
                self.p.program = l.split_whitespace().next().unwrap_or_default().to_string();
            }
            if let Some(t) = l
                .split_whitespace()
                .filter_map(|w| w.strip_suffix(':'))
                .find_map(|w| w.parse::<f64>().ok())
            {
                self.first_time.get_or_insert(t);
                self.last_time = t;
            }
            return;
        }
        if let Some((function, module)) = frame_line(l) {
            self.stack.push(Frame {
                function,
                module,
                file: None,
                line: 0,
            });
        } else if let Some((file, line)) = src_line(l)
            && let Some(f) = self.stack.last_mut()
            && f.file.is_none()
        {
            f.file = Some((self.map_file)(&file.to_string_lossy()));
            f.line = line;
        }
    }

    /// The profile of the lines given.
    pub fn finish(mut self) -> Profile {
        self.flush();
        if let Some(t0) = self.first_time {
            self.p.duration = std::time::Duration::from_secs_f64((self.last_time - t0).max(0.0));
        }
        self.p
    }
}

/// The samples in `perf script` output: a header line per sample
/// (`app 1234 5678.9: ...`), then its stack, innermost first (each frame
/// perhaps followed by its source line), then a blank line.
/// `map_file` turns a file perf printed into the one to open.
pub fn parse_script(text: &str, map_file: &dyn Fn(&str) -> PathBuf) -> Profile {
    let mut parser = ScriptParser::new(map_file);
    for l in text.lines() {
        parser.line(l);
    }
    parser.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT: &str = "busy 4242 [001] 100.000100:    1003009 cpu-clock: \n\
\t    55d0c8a3b1c4 busy::spin+0x24 (/home/me/p/target/release/busy)\n\
\t  /mnt/c/p/src/main.rs:7\n\
\t    55d0c8a3b2f0 busy::main+0x10 (/home/me/p/target/release/busy)\n\
\t  /mnt/c/p/src/main.rs:15\n\
\t    7f00aa000000 __libc_start_main+0x80 (/usr/lib/libc.so.6)\n\
\t  ??:0\n\
\n\
busy 4242 [001] 100.001100:    1003009 cpu-clock: \n\
\t    55d0c8a3b1c8 busy::spin+0x28 (/home/me/p/target/release/busy)\n\
\t  /mnt/c/p/src/main.rs:8\n\
\t    55d0c8a3b2f0 busy::main+0x10 (/home/me/p/target/release/busy)\n\
\t  /mnt/c/p/src/main.rs:15\n\
\n\
busy 4242 [001] 102.500000:    1003009 cpu-clock: \n\
\t    ffffffff81000000 [unknown] ([kernel.kallsyms])\n\
\t    55d0c8a3b2f0 busy::main+0x10 (/home/me/p/target/release/busy)\n\
\n";

    #[test]
    fn perf_script_output_becomes_samples() {
        let p = parse_script(SCRIPT, &|f| crate::remote::wsl::to_windows(f, "Arch"));
        assert_eq!(p.total(), 3);
        assert_eq!(p.program, "busy");
        assert!(
            (p.duration.as_secs_f64() - 2.4999).abs() < 0.01,
            "{:?}",
            p.duration
        );
        let h = p.hot_functions();
        assert_eq!(h[0].function, "busy::spin");
        assert_eq!(h[0].self_samples, 2);
        assert_eq!(h[0].module, "busy");
        if cfg!(windows) {
            assert_eq!(
                h[0].file.as_deref(),
                Some(std::path::Path::new(r"C:\p\src\main.rs"))
            );
        }
        assert!(
            h.iter()
                .any(|f| f.function == "0xffffffff81000000" && f.module == "[kernel.kallsyms]")
        );
        let main = h.iter().find(|f| f.function == "busy::main").unwrap();
        assert_eq!(main.total_samples, 3);
        let libc = p
            .frames
            .iter()
            .find(|f| f.function == "__libc_start_main")
            .unwrap();
        assert!(libc.file.is_none());
        let t = p.call_tree();
        assert_eq!(
            t.children
                .iter()
                .map(|c| c.function.as_str())
                .collect::<Vec<_>>(),
            ["busy::main", "__libc_start_main"]
        );
    }

    #[test]
    // Ticket: featb06.
    fn a_line_by_line_parse_equals_the_whole_text_parse() {
        let map = |f: &str| PathBuf::from(f);
        let whole = parse_script(SCRIPT, &map);
        let mut parser = ScriptParser::new(&map);
        for l in SCRIPT.split('\n') {
            parser.line(l);
        }
        let streamed = parser.finish();
        assert_eq!(streamed.total(), whole.total());
        assert_eq!(streamed.program, whole.program);
        assert_eq!(streamed.duration, whole.duration);
        assert_eq!(streamed.frames.len(), whole.frames.len());
    }

    #[test]
    fn record_and_script_arguments() {
        let r = record_args("/tmp/x.data", "/p/app", &["a".into()]);
        assert_eq!(r[0], "record");
        assert!(r.windows(2).any(|w| w == ["--call-graph", "dwarf,8192"]));
        assert_eq!(&r[r.len() - 3..], ["--", "/p/app", "a"]);
        assert!(
            script_args("/tmp/x.data")
                .iter()
                .any(|a| a.contains("srcline"))
        );
    }
}
