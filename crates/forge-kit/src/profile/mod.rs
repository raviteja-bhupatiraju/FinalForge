//! CPU profiling of native programs (Rust, Nim, Zig: anything with PDB or
//! DWARF debug information), without bundling a profiler:
//!
//! * Windows: a built-in sampler ([`sampler`]): every ~10 ms each thread
//!   of the program that used the CPU is suspended, its stack walked
//!   with DbgHelp (`StackWalk64`), and resumed; the addresses become
//!   functions, files and lines at the end (`SymFromAddr`,
//!   `SymGetLineFromAddr64`).
//! * Linux and WSL: `perf record -g` and `perf script`, parsed ([`perf`]).
//! * samply, when installed, as an alternative that opens the Firefox
//!   Profiler (the IDE only starts it).
//!
//! Whatever records it, a [`Profile`] is a list of stack samples; the
//! views come from it: the hot functions ([`Profile::hot_functions`]),
//! the call tree and flame graph ([`Profile::call_tree`]) and the hot
//! lines ([`Profile::hot_lines`]).

pub mod perf;
pub mod sampler;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A place in the program.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Frame {
    /// The function (`app::parse::tokens`), or the address when unknown.
    pub function: String,
    /// The module (executable or library file name).
    pub module: String,
    pub file: Option<PathBuf>,
    /// 1-based (0: unknown).
    pub line: u32,
}

/// A recorded profile.
#[derive(Clone, Debug, Default)]
pub struct Profile {
    pub frames: Vec<Frame>,
    /// Stacks, leaf first, as indexes into `frames`, and their weight
    /// (the number of samples).
    pub samples: Vec<(Vec<u32>, u64)>,
    /// What recorded it (`built-in sampler`, `perf`).
    pub tool: String,
    pub program: String,
    pub duration: Duration,
    /// Milliseconds between samples.
    pub interval_ms: f64,
    /// The program's output while it ran (its first lines).
    pub output: String,
}

/// A function's share of the samples.
#[derive(Clone, Debug, PartialEq)]
pub struct HotFunction {
    pub function: String,
    pub module: String,
    /// Samples with it on top of the stack.
    pub self_samples: u64,
    /// Samples with it anywhere on the stack.
    pub total_samples: u64,
    /// Where most of its own samples were.
    pub file: Option<PathBuf>,
    pub line: u32,
}

/// A node of the call tree (root first): a function called by its parent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CallNode {
    pub function: String,
    pub total: u64,
    pub self_samples: u64,
    pub children: Vec<CallNode>,
    /// The frame (for its file and line).
    pub frame: Option<u32>,
}

/// A rectangle of the flame graph: depth, start and width as fractions
/// of the whole.
#[derive(Clone, Debug, PartialEq)]
pub struct FlameRect {
    pub depth: usize,
    pub x: f64,
    pub w: f64,
    pub function: String,
    pub total: u64,
    pub frame: Option<u32>,
}

impl Profile {
    /// The number of samples.
    pub fn total(&self) -> u64 {
        self.samples.iter().map(|(_, w)| *w).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }

    /// Adds a sample (leaf first) by its frames.
    pub fn add_sample(&mut self, stack: &[Frame], index: &mut HashMap<Frame, u32>) {
        self.add_sample_n(stack, index, 1);
    }

    /// `n` samples of the same stack (FEATB-26: the sampler counts repeats instead of keeping them).
    pub fn add_sample_n(&mut self, stack: &[Frame], index: &mut HashMap<Frame, u32>, n: u64) {
        let ids: Vec<u32> = stack
            .iter()
            .map(|f| {
                *index.entry(f.clone()).or_insert_with(|| {
                    self.frames.push(f.clone());
                    (self.frames.len() - 1) as u32
                })
            })
            .collect();
        if !ids.is_empty() {
            self.samples.push((ids, n));
        }
    }

    /// The functions by their own samples (the most first), then total.
    pub fn hot_functions(&self) -> Vec<HotFunction> {
        struct Acc {
            module: String,
            self_s: u64,
            total: u64,
            lines: HashMap<(Option<PathBuf>, u32), u64>,
        }
        let mut by: HashMap<(&str, &str), Acc> = HashMap::new();
        for (stack, w) in &self.samples {
            let mut seen = Vec::new();
            for (i, id) in stack.iter().enumerate() {
                let f = &self.frames[*id as usize];
                let key = (f.function.as_str(), f.module.as_str());
                let a = by.entry(key).or_insert_with(|| Acc {
                    module: f.module.clone(),
                    self_s: 0,
                    total: 0,
                    lines: HashMap::new(),
                });
                if i == 0 {
                    a.self_s += w;
                    *a.lines.entry((f.file.clone(), f.line)).or_default() += w;
                } else if a.lines.is_empty() && f.file.is_some() {
                    a.lines.insert((f.file.clone(), 0), 0);
                }
                if !seen.contains(&key) {
                    seen.push(key);
                    a.total += w;
                }
            }
        }
        let mut out: Vec<HotFunction> = by
            .into_iter()
            .map(|((name, _), a)| {
                let (file, line) = a
                    .lines
                    .into_iter()
                    .filter(|((f, _), _)| f.is_some())
                    .max_by_key(|(_, n)| *n)
                    .map(|(k, _)| k)
                    .unwrap_or((None, 0));
                HotFunction {
                    function: name.to_string(),
                    module: a.module,
                    self_samples: a.self_s,
                    total_samples: a.total,
                    file,
                    line,
                }
            })
            .collect();
        out.sort_by(|a, b| {
            b.self_samples
                .cmp(&a.self_samples)
                .then(b.total_samples.cmp(&a.total_samples))
                .then(a.function.cmp(&b.function))
                .then(a.module.cmp(&b.module))
        });
        out
    }

    /// The call tree: the root (all samples) with the outermost functions
    /// under it, children by total (the most first).
    pub fn call_tree(&self) -> CallNode {
        let mut root = CallNode {
            function: "all".into(),
            ..Default::default()
        };
        for (stack, w) in &self.samples {
            root.total += w;
            let mut node = &mut root;
            for (depth, id) in stack.iter().rev().enumerate() {
                let f = &self.frames[*id as usize];
                let at = match node.children.iter().position(|c| {
                    c.function == f.function
                        && c.frame
                            .is_some_and(|id| self.frames[id as usize].module == f.module)
                }) {
                    Some(i) => i,
                    None => {
                        node.children.push(CallNode {
                            function: f.function.clone(),
                            frame: Some(*id),
                            ..Default::default()
                        });
                        node.children.len() - 1
                    }
                };
                node = &mut node.children[at];
                node.total += w;
                if depth + 1 == stack.len() {
                    node.self_samples += w;
                }
            }
        }
        fn sort(n: &mut CallNode) {
            n.children
                .sort_by(|a, b| b.total.cmp(&a.total).then(a.function.cmp(&b.function)));
            for c in &mut n.children {
                sort(c);
            }
        }
        sort(&mut root);
        root
    }

    /// The flame graph's rectangles (callers below their callees, the
    /// root at depth 0), those narrower than `min_w` left out.
    pub fn flame(&self, min_w: f64) -> Vec<FlameRect> {
        let tree = self.call_tree();
        let mut out = Vec::new();
        if tree.total == 0 {
            return out;
        }
        fn walk(
            n: &CallNode,
            depth: usize,
            x: f64,
            all: f64,
            min_w: f64,
            out: &mut Vec<FlameRect>,
        ) {
            let w = n.total as f64 / all;
            if w < min_w {
                return;
            }
            out.push(FlameRect {
                depth,
                x,
                w,
                function: n.function.clone(),
                total: n.total,
                frame: n.frame,
            });
            let mut cx = x;
            // Alphabetical children, as flame graphs draw them.
            let mut kids: Vec<&CallNode> = n.children.iter().collect();
            kids.sort_by(|a, b| a.function.cmp(&b.function));
            for c in kids {
                walk(c, depth + 1, cx, all, min_w, out);
                cx += c.total as f64 / all;
            }
        }
        walk(&tree, 0, 0.0, tree.total as f64, min_w, &mut out);
        out
    }

    /// Samples by source line (the top of the stack): `(file, 1-based
    /// line, samples)`, the most first.
    pub fn hot_lines(&self) -> Vec<(PathBuf, u32, u64)> {
        let mut by: HashMap<(PathBuf, u32), u64> = HashMap::new();
        for (stack, w) in &self.samples {
            // The innermost frame with a source line (a sample in a
            // library without one counts for its caller's line).
            if let Some((file, line)) = stack
                .iter()
                .filter_map(|id| self.frames.get(*id as usize))
                .find_map(|f| {
                    f.file
                        .as_ref()
                        .filter(|_| f.line > 0)
                        .map(|p| (p.clone(), f.line))
                })
            {
                *by.entry((file, line)).or_default() += w;
            }
        }
        let mut v: Vec<(PathBuf, u32, u64)> = by.into_iter().map(|((p, l), n)| (p, l, n)).collect();
        v.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)).then(a.1.cmp(&b.1)));
        v
    }

    /// `n` of the samples as a percentage.
    pub fn percent(&self, n: u64) -> f64 {
        let t = self.total();
        if t == 0 {
            0.0
        } else {
            n as f64 * 100.0 / t as f64
        }
    }

    /// A one-line summary (`1 234 samples over 2.5 s with perf`).
    pub fn summary(&self) -> String {
        format!(
            "{} samples over {:.1} s ({}, every {:.0} ms) of {}",
            self.total(),
            self.duration.as_secs_f64(),
            self.tool,
            self.interval_ms,
            self.program
        )
    }
}

/// Whether `f` is in the project in `root` (its own code, not std's or a
/// dependency's).
pub fn is_project_frame(f: &Frame, root: &Path) -> bool {
    f.file.as_deref().is_some_and(|p| {
        crate::debug::adapters::is_inside(p, root)
            && !p.components().any(|c| c.as_os_str() == "target")
    })
}

/// `samply` on `PATH` (or in cargo's bin folder).
pub fn find_samply() -> Option<PathBuf> {
    crate::lang::find_on_path("samply").or_else(|| {
        crate::lang::home_dir()
            .map(|h| {
                h.join(".cargo")
                    .join("bin")
                    .join(format!("samply{}", std::env::consts::EXE_SUFFIX))
            })
            .filter(|p| p.is_file())
    })
}

/// The environment that makes cargo's release build keep line tables
/// (so a profile names files and lines) without editing `Cargo.toml`.
pub fn profiling_env() -> Vec<(String, String)> {
    vec![
        (
            "CARGO_PROFILE_RELEASE_DEBUG".into(),
            "line-tables-only".into(),
        ),
        ("CARGO_PROFILE_RELEASE_STRIP".into(), "none".into()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fr(name: &str, line: u32) -> Frame {
        Frame {
            function: name.into(),
            module: "app".into(),
            file: Some(PathBuf::from("src/main.rs")),
            line,
        }
    }

    pub(crate) fn sample_profile() -> Profile {
        let mut p = Profile {
            tool: "test".into(),
            program: "app".into(),
            interval_ms: 10.0,
            ..Default::default()
        };
        let mut ix = HashMap::new();
        // main -> work -> hot (x3), main -> work (x1), main -> other (x1)
        for _ in 0..3 {
            p.add_sample(&[fr("hot", 10), fr("work", 20), fr("main", 30)], &mut ix);
        }
        p.add_sample(&[fr("work", 21), fr("main", 30)], &mut ix);
        p.add_sample(&[fr("other", 40), fr("main", 31)], &mut ix);
        p
    }

    #[test]
    fn hot_functions_count_self_and_total() {
        let p = sample_profile();
        assert_eq!(p.total(), 5);
        let h = p.hot_functions();
        assert_eq!(h[0].function, "hot");
        assert_eq!(
            (h[0].self_samples, h[0].total_samples, h[0].line),
            (3, 3, 10)
        );
        let main = h.iter().find(|f| f.function == "main").unwrap();
        assert_eq!((main.self_samples, main.total_samples), (0, 5));
        let work = h.iter().find(|f| f.function == "work").unwrap();
        assert_eq!(
            (work.self_samples, work.total_samples, work.line),
            (1, 4, 21)
        );
        assert_eq!(p.percent(3), 60.0);
    }

    #[test]
    fn equal_function_names_in_different_modules_stay_separate() {
        let mut p = Profile::default();
        let mut index = HashMap::new();
        let first = fr("work", 10);
        let mut second = first.clone();
        second.module = "plugin".into();
        p.add_sample(&[first.clone(), second.clone()], &mut index);
        p.add_sample(&[second], &mut index);
        let hot = p.hot_functions();
        assert_eq!(hot.len(), 2);
        let app = hot.iter().find(|f| f.module == "app").unwrap();
        let plugin = hot.iter().find(|f| f.module == "plugin").unwrap();
        assert_eq!((app.self_samples, app.total_samples), (1, 1));
        assert_eq!((plugin.self_samples, plugin.total_samples), (1, 2));
        p.add_sample(&[first], &mut index);
        assert_eq!(p.call_tree().children.len(), 2);
    }

    #[test]
    fn the_call_tree_and_flame_graph_nest_callers() {
        let p = sample_profile();
        let t = p.call_tree();
        assert_eq!(t.total, 5);
        assert_eq!(t.children.len(), 1);
        let main = &t.children[0];
        assert_eq!((main.function.as_str(), main.total), ("main", 5));
        assert_eq!(main.children[0].function, "work");
        assert_eq!(
            (main.children[0].total, main.children[0].self_samples),
            (4, 1)
        );
        assert_eq!(main.children[0].children[0].function, "hot");
        let f = p.flame(0.0);
        assert_eq!(f[0].depth, 0);
        let hot = f.iter().find(|r| r.function == "hot").unwrap();
        assert_eq!(hot.depth, 3);
        assert!((hot.w - 0.6).abs() < 1e-9);
        // `other` (alphabetically first) starts at main's left edge.
        let other = f.iter().find(|r| r.function == "other").unwrap();
        assert_eq!(other.x, 0.0);
        assert!(p.flame(0.5).iter().all(|r| r.w >= 0.5));
        let lines = p.hot_lines();
        assert_eq!((lines[0].1, lines[0].2), (10, 3));
    }
}
