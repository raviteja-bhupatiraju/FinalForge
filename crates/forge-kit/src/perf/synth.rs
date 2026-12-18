//! Synthetic inputs for the benchmark harness: a workspace of many files in
//! Rust, Nim, Zig, Python and JSON/text, single huge files, and a git
//! repository with a long history and a large status.  Deterministic (a
//! seeded generator), so two runs measure the same bytes.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What [`workspace`] makes.
#[derive(Clone, Debug)]
pub struct GenSpec {
    /// Source files (not counting the ignored ones).
    pub files: usize,
    /// Lines in each.
    pub lines: usize,
    /// Files under `target/` and `node_modules/`, which are never shown.
    pub ignored: usize,
    pub seed: u64,
}

impl Default for GenSpec {
    fn default() -> Self {
        GenSpec {
            files: 20_000,
            lines: 110,
            ignored: 6_000,
            seed: 0x5eed,
        }
    }
}

/// What was written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GenStats {
    pub files: usize,
    pub dirs: usize,
    pub lines: usize,
    pub bytes: u64,
}

pub struct Rng(pub u64);

impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

const WORDS: &[&str] = &[
    "alpha", "buffer", "cursor", "delta", "engine", "frame", "graph", "handle", "index", "joint",
    "kernel", "layout", "matrix", "node", "origin", "packet", "queue", "render", "socket", "token",
    "unit", "vector", "widget", "xform", "yield", "zone",
];

fn ident(r: &mut Rng, out: &mut String) {
    let a = WORDS[r.below(WORDS.len())];
    let b = WORDS[r.below(WORDS.len())];
    let _ = write!(out, "{a}_{b}_{}", r.below(1000));
}

/// The kinds of file, by position (35% Rust, 15% each Nim, Zig and Python,
/// 10% each JSON and text).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Rust,
    Nim,
    Zig,
    Python,
    Json,
    Text,
}

impl Kind {
    pub fn of(i: usize) -> Kind {
        match i % 20 {
            0..=6 => Kind::Rust,
            7..=9 => Kind::Nim,
            10..=12 => Kind::Zig,
            13..=15 => Kind::Python,
            16 | 17 => Kind::Json,
            _ => Kind::Text,
        }
    }
    pub fn ext(self) -> &'static str {
        match self {
            Kind::Rust => "rs",
            Kind::Nim => "nim",
            Kind::Zig => "zig",
            Kind::Python => "py",
            Kind::Json => "json",
            Kind::Text => "txt",
        }
    }
}

/// One line of code of `kind` (no newline); `n` is the line number.
pub fn line(kind: Kind, r: &mut Rng, n: usize, out: &mut String) {
    let (mut a, mut b) = (String::new(), String::new());
    ident(r, &mut a);
    ident(r, &mut b);
    let k = r.below(8);
    match (kind, k) {
        (Kind::Rust, 0) => {
            let _ = write!(
                out,
                "pub fn {a}(input: &str, count: usize) -> Result<Vec<String>, Error> {{"
            );
        }
        (Kind::Rust, 1) => {
            let _ = write!(
                out,
                "    let {a} = {b}.iter().map(|x| x + {n}).collect::<Vec<_>>();"
            );
        }
        (Kind::Rust, 2) => {
            let _ = write!(out, "    // TODO: handle {a} when {b} is empty");
        }
        (Kind::Rust, 3) => {
            let _ = write!(
                out,
                "    if {a}.len() > {n} {{ return Err(Error::Limit(\"{b}\".to_string())); }}"
            );
        }
        (Kind::Rust, 4) => {
            let _ = write!(
                out,
                "struct {} {{ {a}: u32, {b}: String }}",
                a.replace('_', "")
            );
        }
        (Kind::Rust, 5) => {
            let _ = write!(
                out,
                "    match self.{a} {{ Some(v) => v, None => self.{b}() }}"
            );
        }
        (Kind::Rust, 6) => {
            out.push('}');
        }
        (Kind::Rust, _) => {
            let _ = write!(out, "    println!(\"{{}} {{}}\", {a}, {b});");
        }
        (Kind::Nim, 0) => {
            let _ = write!(out, "proc {a}*(x: int, name: string): seq[string] =");
        }
        (Kind::Nim, 1) => {
            let _ = write!(out, "  let {b} = @[\"{a}\", \"{n}\"]");
        }
        (Kind::Nim, 2) => {
            let _ = write!(out, "  # TODO: {a}");
        }
        (Kind::Nim, 3) => {
            let _ = write!(out, "  for i in 0 ..< {n}: result.add($i & {b})");
        }
        (Kind::Nim, _) => {
            let _ = write!(out, "  var {a} = {b}.len + {n}");
        }
        (Kind::Zig, 0) => {
            let _ = write!(
                out,
                "pub fn {a}(allocator: std.mem.Allocator, n: usize) ![]u8 {{"
            );
        }
        (Kind::Zig, 1) => {
            let _ = write!(out, "    const {b} = try allocator.alloc(u8, {n});");
        }
        (Kind::Zig, 2) => {
            let _ = write!(out, "    // TODO: {a}");
        }
        (Kind::Zig, 3) => {
            out.push('}');
        }
        (Kind::Zig, _) => {
            let _ = write!(out, "    for ({a}) |item| {{ total += item.{b}; }}");
        }
        (Kind::Python, 0) => {
            let _ = write!(out, "def {a}(self, value, limit={n}):");
        }
        (Kind::Python, 1) => {
            let _ = write!(out, "    {b} = [x * {n} for x in range(limit) if x % 3]");
        }
        (Kind::Python, 2) => {
            let _ = write!(out, "    # TODO: {a}");
        }
        (Kind::Python, 3) => {
            let _ = write!(out, "    return {{'{a}': {b}, 'n': {n}}}");
        }
        (Kind::Python, _) => {
            let _ = write!(out, "    print(f'{{{a}}} {{{b}}}')");
        }
        (Kind::Json, 0) => {
            let _ = write!(
                out,
                "  {{\"{a}\": {n}, \"{b}\": [1, 2, 3], \"name\": \"{a}\"}},"
            );
        }
        (Kind::Json, _) => {
            let _ = write!(out, "  {{\"id\": {n}, \"tag\": \"{b}\", \"ok\": true}},");
        }
        (Kind::Text, 0) => {
            let _ = write!(out, "TODO {a} {b}");
        }
        (Kind::Text, _) => {
            let _ = write!(out, "{a} {b} lorem ipsum dolor sit amet {n}");
        }
    }
}

fn file_text(kind: Kind, i: usize, lines: usize, seed: u64) -> String {
    let mut r = Rng(seed ^ (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut s = String::with_capacity(lines * 48);
    if kind == Kind::Json {
        s.push_str("[\n");
    }
    for n in 0..lines {
        line(kind, &mut r, n, &mut s);
        s.push('\n');
    }
    if kind == Kind::Json {
        s.push_str("  {}\n]\n");
    }
    // One file in a thousand holds the token the search benchmarks look for.
    if i.is_multiple_of(997) {
        s.push_str("// needle_unique_token\n");
    }
    s
}

/// The path of source file `i` under `root`: 20 files to a folder, 20
/// folders to a module, 20 modules to a package.
pub fn path_of(root: &Path, i: usize) -> PathBuf {
    let g = i / 20;
    root.join(format!("pkg{:03}", g / 400))
        .join(format!("mod{:02}", (g / 20) % 20))
        .join(format!("src{:02}", g % 20))
        .join(format!("file{i:05}.{}", Kind::of(i).ext()))
}

/// Writes the workspace under `root` (which should not exist yet).
pub fn workspace(root: &Path, spec: &GenSpec) -> std::io::Result<GenStats> {
    std::fs::create_dir_all(root)?;
    std::fs::write(root.join(".gitignore"), "build/\n*.tmp\n")?;
    std::fs::write(root.join("README.md"), "# Synthetic workspace\n")?;
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(16);
    let chunk = spec.files.div_ceil(threads).max(1);
    let totals = std::sync::Mutex::new(GenStats::default());
    let err = std::sync::Mutex::new(None::<std::io::Error>);
    std::thread::scope(|sc| {
        for t in 0..threads {
            let (totals, err) = (&totals, &err);
            sc.spawn(move || {
                let mut mine = GenStats::default();
                let mut last_dir = PathBuf::new();
                for i in (t * chunk)..((t + 1) * chunk).min(spec.files) {
                    let kind = Kind::of(i);
                    let path = path_of(root, i);
                    let dir = path.parent().unwrap().to_path_buf();
                    let res = (|| {
                        if dir != last_dir {
                            std::fs::create_dir_all(&dir)?;
                            mine.dirs += 1;
                            last_dir = dir.clone();
                        }
                        let text = file_text(kind, i, spec.lines, spec.seed);
                        mine.bytes += text.len() as u64;
                        mine.lines += text.lines().count();
                        mine.files += 1;
                        std::fs::write(&path, text)
                    })();
                    if let Err(e) = res {
                        *err.lock().unwrap() = Some(e);
                        return;
                    }
                }
                let mut g = totals.lock().unwrap();
                g.files += mine.files;
                g.dirs += mine.dirs;
                g.lines += mine.lines;
                g.bytes += mine.bytes;
            });
        }
    });
    if let Some(e) = err.into_inner().unwrap() {
        return Err(e);
    }
    // Never shown or searched: build output, packages, what .gitignore names.
    for (dir, n, ext) in [
        ("target/debug/deps", spec.ignored / 2, "rs"),
        ("node_modules/pkg/lib", spec.ignored / 3, "js"),
        ("build", spec.ignored / 6, "rs"),
    ] {
        let d = root.join(dir);
        std::fs::create_dir_all(&d)?;
        for k in 0..n {
            if k % 200 == 0 {
                std::fs::create_dir_all(d.join(format!("d{}", k / 200)))?;
            }
            std::fs::write(
                d.join(format!("d{}", k / 200))
                    .join(format!("gen{k}.{ext}")),
                "fn ignored() {}\n// needle_unique_token\n",
            )?;
        }
    }
    let totals = totals.into_inner().unwrap();
    Ok(totals)
}

/// The single huge files, under `dir`: `huge.txt` (about 50 MB, 1M lines),
/// `huge.rs` (1M lines of Rust), `minified.json` and `minified.js` (5 MB on
/// one line each) and `app.log` (100k lines).  Returns their paths.
pub fn big_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let mut out = Vec::new();
    let mut r = Rng(0xB16);
    let mut write = |name: &str,
                     f: &mut dyn FnMut(&mut dyn std::io::Write) -> std::io::Result<()>|
     -> std::io::Result<()> {
        let p = dir.join(name);
        let mut w = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&p)?);
        f(&mut w)?;
        w.flush()?;
        out.push(p);
        Ok(())
    };
    write("huge.txt", &mut |w| {
        let mut s = String::new();
        for n in 0..1_000_000usize {
            s.clear();
            line(Kind::Text, &mut r, n, &mut s);
            // About 50 bytes a line.
            while s.len() < 49 {
                s.push('.');
            }
            writeln!(w, "{s}")?;
        }
        Ok(())
    })?;
    let mut r = Rng(0xB17);
    write("huge.rs", &mut |w| {
        let mut s = String::new();
        for n in 0..1_000_000usize {
            s.clear();
            line(Kind::Rust, &mut r, n, &mut s);
            writeln!(w, "{s}")?;
        }
        Ok(())
    })?;
    write("minified.json", &mut |w| {
        w.write_all(b"[")?;
        let mut size = 0usize;
        let mut n = 0usize;
        while size < 5_000_000 {
            let item = format!(
                "{{\"id\":{n},\"name\":\"item{n}\",\"tags\":[\"a\",\"b\",\"needle_unique_token\"],\"v\":{}.5}},",
                n % 977
            );
            size += item.len();
            w.write_all(item.as_bytes())?;
            n += 1;
        }
        w.write_all(b"{}]")
    })?;
    write("minified.js", &mut |w| {
        let mut size = 0usize;
        let mut n = 0usize;
        while size < 5_000_000 {
            let item = format!(
                "function f{n}(a,b){{return a+b*{n}||needle_unique_token}};var v{n}=f{n}(1,2);"
            );
            size += item.len();
            w.write_all(item.as_bytes())?;
            n += 1;
        }
        Ok(())
    })?;
    let mut r = Rng(0xB18);
    write("app.log", &mut |w| {
        for n in 0..100_000usize {
            let lvl = ["INFO", "DEBUG", "WARN", "ERROR"][r.below(4)];
            writeln!(
                w,
                "2026-10-26T12:{:02}:{:02}.{:03}Z {lvl:<5} [worker-{}] request {n} handled in {} ms path=/api/v1/items/{}",
                (n / 3600) % 60,
                (n / 60) % 60,
                n % 1000,
                r.below(16),
                r.below(900),
                r.below(100_000)
            )?;
        }
        Ok(())
    })?;
    Ok(out)
}

fn git(dir: &Path, args: &[&str]) -> std::io::Result<()> {
    let mut cmd = Command::new("git");
    cmd.args([
        "-c",
        "user.name=perf",
        "-c",
        "user.email=perf@example.com",
        "-c",
        "core.autocrlf=false",
        "-c",
        "gc.auto=0",
    ])
    .args(args)
    .current_dir(dir)
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    crate::workflow::hide_console(&mut cmd);
    let st = cmd.status()?;
    if st.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("git {args:?} failed")))
    }
}

/// Makes `root` a git repository: one commit of everything, `history` more
/// commits (each changes one small file, written by `git fast-import`),
/// then `modified` files edited and `untracked` new files in the working
/// tree, so `git status` has real work.
pub fn git_repo(
    root: &Path,
    history: usize,
    modified: usize,
    untracked: usize,
) -> std::io::Result<()> {
    git(root, &["init", "-q", "-b", "main"])?;
    git(root, &["add", "-A"])?;
    git(root, &["commit", "-q", "-m", "initial"])?;
    if history > 0 {
        let mut fast_import = Command::new("git");
        fast_import
            .args(["fast-import", "--quiet"])
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        crate::workflow::hide_console(&mut fast_import);
        let mut child = fast_import.spawn()?;
        {
            let mut w = std::io::BufWriter::new(child.stdin.take().unwrap());
            for n in 0..history {
                let msg = format!("history commit {n}");
                let body = format!("change {n}\n");
                write!(
                    w,
                    "commit refs/heads/main\ncommitter perf <perf@example.com> {} +0000\ndata {}\n{msg}\n",
                    1_700_000_000 + n * 60,
                    msg.len()
                )?;
                if n == 0 {
                    w.write_all(b"from refs/heads/main^0\n")?;
                }
                write!(
                    w,
                    "M 100644 inline hist/f{}.txt\ndata {}\n{body}\n",
                    n % 100,
                    body.len()
                )?;
            }
        }
        child.wait()?;
    }
    git(root, &["reset", "-q", "--hard", "HEAD"])?;
    // Edit `modified` files and add `untracked` ones.
    for i in (0..modified).map(|k| k * 7 % 20_000) {
        let p = path_of(root, i);
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(&p) {
            let _ = writeln!(f, "// edited");
        }
    }
    let d = root.join("untracked");
    std::fs::create_dir_all(&d)?;
    for k in 0..untracked {
        std::fs::write(d.join(format!("new{k}.txt")), format!("new {k}\n"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_workspace_has_the_requested_files_and_ignores_the_rest() {
        let root = std::env::temp_dir().join(format!("rs_perf_gen_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let st = workspace(
            &root,
            &GenSpec {
                files: 60,
                lines: 10,
                ignored: 12,
                seed: 1,
            },
        )
        .unwrap();
        assert_eq!(st.files, 60);
        assert!(path_of(&root, 7).exists() && path_of(&root, 7).extension().unwrap() == "nim");
        assert!(root.join("target/debug/deps").is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_generator_repeats_per_seed_and_stays_below_its_bound() {
        let (mut a, mut b) = (Rng(77), Rng(77));
        let xs: Vec<u64> = (0..8).map(|_| a.next_u64()).collect();
        assert_eq!(xs, (0..8).map(|_| b.next_u64()).collect::<Vec<_>>());
        assert!(xs.windows(2).all(|w| w[0] != w[1]));
        assert!((0..100).all(|_| a.below(7) < 7));
    }
}
