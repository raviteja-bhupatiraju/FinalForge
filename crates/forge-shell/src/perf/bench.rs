//! The benchmark harness behind `crates/final-forge/examples/perf_bench.rs`: generates large
//! inputs in a scratch folder (synthetic workspace, huge files, a git
//! repository), runs each measurement against the IDE's own code and prints a
//! table (and, with `--json`, one JSON line per row for before/after diffs).
//!
//! Run it in an optimized profile, on the build server:
//! `perf_bench --scratch ~/scratch/perf --sections all --real ~/code/RustStudio`
//! (see `scripts/perf/run.sh`).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::synth::{self, GenSpec};
use crate::designer::workspace;

/// What to run.
#[derive(Clone, Debug)]
pub struct Opts {
    pub scratch: PathBuf,
    pub spec: GenSpec,
    /// Section names (`walk`, `quick`, `find`, `watch`, `editor`, `largefile`, `lsp`, `ide`, `git`, `soak`, `real`); empty: all.
    pub sections: Vec<String>,
    /// Real folders to walk and search (a big Rust workspace, the cargo registry).
    pub real: Vec<PathBuf>,
    pub soak_secs: u64,
    pub json: Option<PathBuf>,
    /// Keep the generated data (default: delete it at the end).
    pub keep: bool,
    /// Use the data already in the scratch folder.
    pub reuse: bool,
}

impl Opts {
    pub fn parse(args: &[String]) -> Result<Opts, String> {
        let mut o = Opts {
            scratch: std::env::temp_dir().join("final-forge-perf"),
            spec: GenSpec::default(),
            sections: Vec::new(),
            real: Vec::new(),
            soak_secs: 30,
            json: None,
            keep: false,
            reuse: false,
        };
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let mut val = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
            match a.as_str() {
                "--scratch" => o.scratch = PathBuf::from(val("--scratch")?),
                "--files" => {
                    o.spec.files = val("--files")?.parse().map_err(|_| "--files: a number")?
                }
                "--lines" => {
                    o.spec.lines = val("--lines")?.parse().map_err(|_| "--lines: a number")?
                }
                "--sections" => {
                    o.sections = val("--sections")?
                        .split(',')
                        .filter(|s| *s != "all")
                        .map(str::to_string)
                        .collect()
                }
                "--real" => o.real.push(PathBuf::from(val("--real")?)),
                "--soak-secs" => {
                    o.soak_secs = val("--soak-secs")?
                        .parse()
                        .map_err(|_| "--soak-secs: a number")?
                }
                "--json" => o.json = Some(PathBuf::from(val("--json")?)),
                "--keep" => o.keep = true,
                "--reuse" => o.reuse = true,
                other => return Err(format!("unknown option {other}")),
            }
        }
        Ok(o)
    }

    fn wants(&self, s: &str) -> bool {
        self.sections.is_empty() || self.sections.iter().any(|x| x == s)
    }
}

/// One measurement.
#[derive(Clone, Debug)]
pub struct Row {
    pub section: &'static str,
    pub name: String,
    pub ms: f64,
    pub note: String,
}

struct Out {
    rows: Vec<Row>,
}

impl Out {
    fn add(
        &mut self,
        section: &'static str,
        name: impl Into<String>,
        ms: f64,
        note: impl Into<String>,
    ) {
        let r = Row {
            section,
            name: name.into(),
            ms,
            note: note.into(),
        };
        println!(
            "{:<7} {:<52} {:>10.2} ms   {}",
            r.section, r.name, r.ms, r.note
        );
        self.rows.push(r);
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn time<T>(f: impl FnOnce() -> T) -> (T, f64) {
    let t = Instant::now();
    let v = f();
    (v, ms(t.elapsed()))
}

/// The median of `n` runs of `f` (the last result is returned).
fn median<T>(n: usize, mut f: impl FnMut() -> T) -> (T, f64) {
    let mut times = Vec::new();
    let mut last = None;
    for _ in 0..n.max(1) {
        let (v, t) = time(&mut f);
        times.push(t);
        last = Some(v);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (last.unwrap(), times[times.len() / 2])
}

fn percentile(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

/// Runs everything `o` asks for; the rows, in order.
pub fn run(o: &Opts) -> std::io::Result<Vec<Row>> {
    let mut out = Out { rows: Vec::new() };
    let root = o.scratch.join("ws");
    let big = o.scratch.join("big");
    println!(
        "scratch {}  (RSS {:.0} MB, {} cores)",
        o.scratch.display(),
        super::rss_kb() as f64 / 1024.0,
        std::thread::available_parallelism().map_or(1, |n| n.get())
    );
    let need_ws = ["walk", "quick", "find", "watch", "ide", "git"]
        .iter()
        .any(|s| o.wants(s));
    let need_big = ["find", "editor", "largefile", "soak"]
        .iter()
        .any(|s| o.wants(s));
    if !o.reuse {
        let _ = std::fs::remove_dir_all(&o.scratch);
    }
    if need_ws && !root.exists() {
        let (st, t) = time(|| synth::workspace(&root, &o.spec));
        let st = st?;
        out.add(
            "gen",
            "synthetic workspace",
            t,
            format!(
                "{} files, {} dirs, {} lines, {:.1} MB",
                st.files,
                st.dirs,
                st.lines,
                st.bytes as f64 / 1e6
            ),
        );
    }
    if need_big && !big.exists() {
        let (files, t) = time(|| synth::big_files(&big));
        out.add("gen", "huge files", t, format!("{} files", files?.len()));
    }
    if o.wants("walk") {
        walk(&mut out, &root, &o.real);
    }
    if o.wants("quick") {
        quick(&mut out, &root);
    }
    if o.wants("find") {
        find(&mut out, &root, &big, &o.real);
    }
    if o.wants("watch") {
        watch(&mut out, &root);
    }
    if o.wants("editor") {
        editor(&mut out, &big);
    }
    if o.wants("largefile") {
        large_file(&mut out, &big, &o.scratch);
    }
    if o.wants("lsp") {
        lsp(&mut out);
    }
    if o.wants("ide") {
        ide(&mut out, &root);
    }
    if o.wants("git") {
        git(&mut out, &root);
    }
    if o.wants("soak") {
        soak(&mut out, &big, o.soak_secs);
    }
    if let Some(p) = &o.json {
        let mut s = String::new();
        for r in &out.rows {
            s.push_str(&format!(
                "{{\"section\":{:?},\"name\":{:?},\"ms\":{:.3},\"note\":{:?}}}\n",
                r.section, r.name, r.ms, r.note
            ));
        }
        std::fs::write(p, s)?;
    }
    if !o.keep {
        let _ = std::fs::remove_dir_all(&o.scratch);
    }
    Ok(out.rows)
}

// ---- walking and the tree -------------------------------------------------------------

fn walk(out: &mut Out, root: &Path, real: &[PathBuf]) {
    if root.exists() {
        let (files, cold) = time(|| workspace::project_files(root));
        out.add(
            "walk",
            "project_files (first)",
            cold,
            format!("{} files", files.len()),
        );
        let (_, warm) = median(3, || workspace::project_files(root));
        out.add("walk", "project_files (median of 3)", warm, "");
        let (tree, t) = median(3, || workspace::project_tree(root));
        out.add(
            "walk",
            "project_tree (walk + build rows)",
            t,
            format!("{} rows", tree.len()),
        );
    }
    for r in real.iter().filter(|r| r.exists()) {
        let (files, t) = time(|| workspace::project_files(r));
        out.add(
            "real",
            format!("project_files {}", r.display()),
            t,
            format!("{} files", files.len()),
        );
        let (tree, t) = time(|| workspace::project_tree(r));
        out.add(
            "real",
            format!("project_tree {}", r.display()),
            t,
            format!("{} rows", tree.len()),
        );
    }
}

// ---- quick open -----------------------------------------------------------------------

fn quick(out: &mut Out, root: &Path) {
    let files = workspace::project_files(root);
    let names: Vec<String> = files.iter().map(|f| workspace::relative(root, f)).collect();
    let (_, t) = time(|| names.iter().map(|n| n.len()).sum::<usize>());
    out.add(
        "quick",
        "relative names",
        t,
        format!("{} candidates", names.len()),
    );
    for q in [
        "main",
        "file12345",
        "pkg003 mod07 src",
        "rs",
        "zzzqq",
        "src05/file1",
    ] {
        let (r, t) = median(3, || workspace::fuzzy_rank(q, &names, true));
        out.add(
            "quick",
            format!("fuzzy_rank {q:?}"),
            t,
            format!("{} matches", r.len()),
        );
    }
    // Typing "file12345" a key at a time, as the dialog does.
    let (_, t) = time(|| {
        let mut q = String::new();
        for c in "file12345".chars() {
            q.push(c);
            let _ = workspace::fuzzy_rank(&q, &names, true);
        }
    });
    out.add("quick", "typing 9 keys (sum of reranks)", t, "");
    // NEW-API-BEGIN
    // What Quick Open does now: only the 500 rows shown are ranked with positions, and the file list is kept.
    for q in [
        "main",
        "file12345",
        "pkg003 mod07 src",
        "rs",
        "zzzqq",
        "src05/file1",
    ] {
        let (r, t) = median(3, || workspace::fuzzy_rank_top(q, &names, true, 500));
        out.add(
            "quick",
            format!("fuzzy_rank_top(500) {q:?}"),
            t,
            format!("{} rows", r.len()),
        );
    }
    let (_, t) = time(|| {
        let mut q = String::new();
        for c in "file12345".chars() {
            q.push(c);
            let _ = workspace::fuzzy_rank_top(&q, &names, true, 500);
        }
    });
    out.add("quick", "typing 9 keys, top 500 (sum of reranks)", t, "");
    super::index::invalidate();
    let (f, t) = time(|| super::index::files(root));
    out.add(
        "quick",
        "index::files, list not kept (walk)",
        t,
        format!("{} files", f.len()),
    );
    let (_, t) = median(5, || super::index::files(root));
    out.add(
        "quick",
        "index::files, list kept (what Ctrl+P costs)",
        t,
        "",
    );
    // NEW-API-END
}

// ---- find in files --------------------------------------------------------------------

fn find(out: &mut Out, root: &Path, big: &Path, real: &[PathBuf]) {
    use workspace::{FileFilter, FindOptions, find_in_files_in, search_regex};
    let filter = FileFilter::default();
    let none = |_: &Path| None;
    let case = FindOptions {
        match_case: true,
        ..Default::default()
    };
    if root.exists() {
        for (name, q, o, limit) in [
            ("rare literal", "needle_unique_token", case, 5000),
            ("common literal (TODO, capped 5000)", "TODO", case, 5000),
            (
                "regex",
                r"fn \w+_\d+\(",
                FindOptions {
                    regex: true,
                    match_case: true,
                    ..Default::default()
                },
                5000,
            ),
            ("no match (full scan)", "zzzzqqqq_not_there", case, 5000),
            (
                "case-insensitive literal",
                "alpha_buffer",
                FindOptions::default(),
                5000,
            ),
        ] {
            let re = search_regex(q, o).unwrap();
            let (hits, t) = median(2, || find_in_files_in(root, &re, limit, &none, &filter));
            out.add(
                "find",
                format!("workspace: {name}"),
                t,
                format!("{} hits", hits.len()),
            );
        }
    }
    if big.exists() {
        let re = search_regex("needle_unique_token", case).unwrap();
        let (hits, t) = time(|| find_in_files_in(big, &re, 5000, &none, &filter));
        let mem: usize = hits.iter().map(|h| h.line_text.len()).sum();
        out.add(
            "find",
            "big files: needle (minified lines, 50 MB, 1M lines)",
            t,
            format!(
                "{} hits, {:.1} MB of preview text, RSS {:.0} MB",
                hits.len(),
                mem as f64 / 1e6,
                super::rss_kb() as f64 / 1024.0
            ),
        );
        let stream = |re: &regex::Regex| {
            let cancel = std::sync::atomic::AtomicBool::new(false);
            let mut n = 0usize;
            let end = workspace::find_in_files_stream(
                big,
                re,
                5000,
                &none,
                (&filter, &workspace::SearchScope::default()),
                &cancel,
                &mut |h, _| n += h.len(),
            );
            (n, end.files)
        };
        let ((n, files), t) = time(|| stream(&re));
        out.add(
            "find",
            "big files: needle via the Search view's streaming search",
            t,
            format!("{n} hits in {files} files"),
        );
        let re = search_regex(
            r"ERROR.*worker-3",
            FindOptions {
                regex: true,
                match_case: true,
                ..Default::default()
            },
        )
        .unwrap();
        let (hits, t) = time(|| find_in_files_in(big, &re, 5000, &none, &filter));
        out.add(
            "find",
            "big files: regex over the log",
            t,
            format!("{} hits", hits.len()),
        );
    }
    if root.exists() {
        let re = search_regex("TODO", case).unwrap();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut n = 0usize;
        let (end, t) = time(|| {
            workspace::find_in_files_stream(
                root,
                &re,
                5000,
                &none,
                (&filter, &workspace::SearchScope::default()),
                &cancel,
                &mut |h, _| n += h.len(),
            )
        });
        out.add(
            "find",
            "workspace: TODO via the Search view's streaming search",
            t,
            format!("{n} hits in {} files", end.files),
        );
        let re = search_regex("zzzzqqqq_not_there", case).unwrap();
        let (end, t) = time(|| {
            workspace::find_in_files_stream(
                root,
                &re,
                5000,
                &none,
                (&filter, &workspace::SearchScope::default()),
                &cancel,
                &mut |_, _| {},
            )
        });
        out.add(
            "find",
            "workspace: no match via the streaming search",
            t,
            format!("{} files", end.files),
        );
    }
    for r in real.iter().filter(|r| r.exists()) {
        let re = search_regex("unsafe impl", case).unwrap();
        let (hits, t) = time(|| find_in_files_in(r, &re, 5000, &none, &filter));
        out.add(
            "real",
            format!("find 'unsafe impl' in {}", r.display()),
            t,
            format!("{} hits", hits.len()),
        );
    }
}

// ---- the file watcher -----------------------------------------------------------------

fn count_dirs(root: &Path) -> usize {
    ignore::WalkBuilder::new(root)
        .hidden(false)
        .build()
        .flatten()
        .filter(|e| e.file_type().is_some_and(|t| t.is_dir()))
        .count()
}

fn watch(out: &mut Out, root: &Path) {
    use crate::workflow::watch::{Change, Debouncer, DirWatcher, Event};
    use std::sync::mpsc;
    if !root.exists() {
        return;
    }
    let dirs = count_dirs(root);
    out.add(
        "watch",
        "folders under the root (all, incl. ignored)",
        0.0,
        format!(
            "{dirs} dirs; inotify allows {:?} watches",
            super::inotify_watches()
        ),
    );
    let (tx, rx) = mpsc::channel::<crate::workflow::watch::Batch>();
    let rss0 = super::rss_kb();
    let (w, t) = time(|| {
        DirWatcher::start(root, move |b| {
            let _ = tx.send(b);
        })
    });
    match w {
        Err(e) => out.add("watch", "DirWatcher::start", t, format!("failed: {e}")),
        Ok(w) => {
            out.add(
                "watch",
                "DirWatcher::start (blocks its caller)",
                t,
                format!(
                    "{}; RSS +{:.1} MB",
                    w.mechanism,
                    (super::rss_kb().saturating_sub(rss0)) as f64 / 1024.0
                ),
            );
            // NEW-API-BEGIN
            out.add(
                "watch",
                "DirWatcher folders watched",
                0.0,
                format!(
                    "{} folders{}",
                    w.info.dirs,
                    if w.info.limit_reached {
                        " (LIMIT REACHED)"
                    } else {
                        ""
                    }
                ),
            );
            // NEW-API-END
            // A storm: 5000 files written at once (a branch switch).
            let n = 5000usize;
            let start = Instant::now();
            for k in 0..n {
                let p = synth::path_of(root, k * 3);
                if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(&p) {
                    use std::io::Write;
                    let _ = f.write_all(b"// touched\n");
                }
            }
            let wrote = ms(start.elapsed());
            let (mut first, mut changes, mut batches) = (None, 0usize, 0usize);
            let deadline = Instant::now() + Duration::from_secs(20);
            let mut quiet_since = Instant::now();
            while Instant::now() < deadline && quiet_since.elapsed() < Duration::from_millis(1500) {
                if let Ok(b) = rx.recv_timeout(Duration::from_millis(100)) {
                    first.get_or_insert(ms(start.elapsed()));
                    changes += b.changes.len();
                    batches += 1;
                    quiet_since = Instant::now();
                }
            }
            out.add(
                "watch",
                format!("storm: {n} files modified (writing took {wrote:.0} ms)"),
                first.unwrap_or(-1.0),
                format!("first batch; {batches} batches, {changes} changes"),
            );
            drop(w);
        }
    }
    // The debouncer alone: 50k distinct paths in one burst.
    let mut d = Debouncer::default();
    let now = Instant::now();
    let paths: Vec<PathBuf> = (0..50_000).map(|i| synth::path_of(root, i)).collect();
    let (_, t) = time(|| {
        for p in &paths {
            d.push(Event::Path(p.clone(), Change::Modified), now);
        }
    });
    out.add("watch", "Debouncer::push x 50k distinct paths", t, "");
    let (b, t) = time(|| d.take(now + Duration::from_secs(5)));
    out.add(
        "watch",
        "Debouncer::take",
        t,
        format!("{} changes", b.map_or(0, |b| b.changes.len())),
    );
}

// ---- the editor on huge files ---------------------------------------------------------

use ccl::controls::PaintInfo;
use ccl::extra::{CodeEdit, CodeLanguage, TextPos};
use ccl::prelude::*;

fn headless() -> App {
    App::headless()
}

fn frame(e: &CodeEdit) -> f64 {
    let mut c = ccl::graphics::RecordingCanvas::new();
    let info = PaintInfo {
        color: Color::BLACK,
        font: Font::default(),
        enabled: true,
        focused: true,
        client: Rect::new(0, 0, 1200, 800),
    };
    let (_, t) = time(|| e.paint(&mut c, &info));
    t
}

/// Opens `text` as `lang` in an editor and measures the open, a frame, a jump, typing.
fn editor_case(out: &mut Out, label: &str, text: &str, lang: CodeLanguage) {
    let mut app = headless();
    let mut e = CodeEdit::default();
    e.ctl.set_bounds(0, 0, 1200, 800);
    e.set_language(lang);
    let (_, t) = time(|| e.set_text(text));
    out.add(
        "editor",
        format!("{label}: set_text ({lang:?})"),
        t,
        format!(
            "{} lines, {:.1} MB, RSS {:.0} MB",
            e.line_count(),
            text.len() as f64 / 1e6,
            super::rss_kb() as f64 / 1024.0
        ),
    );
    out.add("editor", format!("{label}: first frame"), frame(&e), "");
    let mut frames: Vec<f64> = (0..20).map(|_| frame(&e)).collect();
    out.add(
        "editor",
        format!("{label}: frame (median / worst of 20)"),
        percentile(&mut frames, 0.5),
        format!("worst {:.2} ms", frames[frames.len() - 1]),
    );
    let last = e.line_count().saturating_sub(1);
    let (_, t) = time(|| {
        e.goto(TextPos::new(last / 2, 0));
        e.scroll_to_line(last / 2);
    });
    out.add("editor", format!("{label}: jump to the middle"), t, "");
    out.add(
        "editor",
        format!("{label}: frame after the jump"),
        frame(&e),
        "",
    );
    // Typing 100 characters in the middle of the text.
    let mut times = Vec::new();
    for k in 0..100 {
        let c = if k % 10 == 9 { "\n" } else { "x" };
        let (_, t) = time(|| e.insert_text(&mut app, c));
        times.push(t);
    }
    let worst = times.iter().cloned().fold(0.0, f64::max);
    out.add(
        "editor",
        format!("{label}: typing (median per key)"),
        percentile(&mut times, 0.5),
        format!("worst {worst:.2} ms"),
    );
    out.add(
        "editor",
        format!("{label}: frame after typing"),
        frame(&e),
        "",
    );
    let (_, t) = time(|| e.undo(&mut app));
    out.add("editor", format!("{label}: undo"), t, "");
    let (_, t) = time(|| e.text().len());
    out.add("editor", format!("{label}: text() (copy out)"), t, "");
}

fn editor(out: &mut Out, big: &Path) {
    let read = |n: &str| std::fs::read_to_string(big.join(n)).ok();
    if let Some(t) = read("huge.txt") {
        editor_case(out, "huge.txt 50MB/1M lines", &t, CodeLanguage::None);
    }
    if let Some(t) = read("app.log") {
        editor_case(out, "app.log 100k lines", &t, CodeLanguage::None);
    }
    if let Some(t) = read("minified.json") {
        editor_case(out, "minified.json 5MB one line", &t, CodeLanguage::Json);
        editor_case(out, "minified.json 5MB one line", &t, CodeLanguage::None);
    }
    if let Some(t) = read("minified.js") {
        editor_case(
            out,
            "minified.js 5MB one line",
            &t,
            CodeLanguage::JavaScript,
        );
    }
    if let Some(t) = read("huge.rs") {
        // A quarter, and all of it.
        let quarter: String = t.lines().take(250_000).flat_map(|l| [l, "\n"]).collect();
        editor_case(out, "huge.rs 250k lines", &quarter, CodeLanguage::Rust);
        editor_case(out, "huge.rs 1M lines", &t, CodeLanguage::Rust);
    }
}

// ---- the IDE opening a huge file from disk (Large File Mode) -----------------------------

/// Opens the generated 65 MB `huge.txt` through the IDE's own `open_file` (read from disk, Large File
/// Mode on), then times a jump to the middle and to the end and the frames after them.  Panics when
/// the mode did not engage, so the row can never measure the wrong path.
fn large_file(out: &mut Out, big: &Path, scratch: &Path) {
    use crate::designer::ide::Ide;
    use crate::designer::ide::features::largefile;
    use ccl::widgetsets::text::TextWidgetset;
    let path = big.join("huge.txt");
    if !path.exists() {
        return;
    }
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = Ide::open(&mut app, None);
    // Fresh settings: the user's own could switch the mode off.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.use_settings_file(app, scratch.join("largefile-settings.txt"))
    });
    app.show_form(ide);
    app.sync();
    let (opened, t) = time(|| {
        let r = app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(app, &path, None));
        app.pump(3);
        r
    });
    assert_eq!(
        opened,
        Some(true),
        "the IDE did not open {}",
        path.display()
    );
    assert!(largefile::is_large(&path), "Large File Mode did not engage");
    let e = app[ide].editor_of(&path).expect("a tab for the file");
    assert_eq!(
        app[e].language(),
        CodeLanguage::None,
        "the mode degrades the editor"
    );
    out.add(
        "largefile",
        "open_file huge.txt (disk read, Large File Mode on)",
        t,
        format!(
            "{} lines, RSS {:.0} MB",
            app[e].line_count(),
            super::rss_kb() as f64 / 1024.0
        ),
    );
    out.add("largefile", "first frame after open", frame(&app[e]), "");
    let last = app[e].line_count().saturating_sub(1);
    for (label, line) in [("the middle", last / 2), ("the end", last)] {
        let (_, t) = time(|| {
            app[e].goto(TextPos::new(line, 0));
            app[e].scroll_to_line(line);
            app.pump(1);
        });
        out.add("largefile", format!("jump to {label}"), t, "");
        out.add(
            "largefile",
            format!("frame after the jump to {label}"),
            frame(&app[e]),
            "",
        );
    }
}

// ---- diagnostics storms and long completion lists -------------------------------------

fn lsp(out: &mut Out) {
    use ccl::extra::{
        CompletionEntry, CompletionEntryKind, DiagnosticSeverity, EditorDiagnostic, TextRange,
    };
    let text: String = (0..20_000)
        .map(|i| format!("fn f{i}() {{ let x = {i}; }}\n"))
        .collect();
    let mut e = CodeEdit::default();
    e.ctl.set_bounds(0, 0, 1200, 800);
    e.set_language(CodeLanguage::Rust);
    e.set_text(&text);
    let diags = |n: usize| -> Vec<EditorDiagnostic> {
        (0..n)
            .map(|i| EditorDiagnostic {
                range: TextRange::on_line(i % 20_000, 3, 6),
                severity: DiagnosticSeverity::Warning,
                message: format!("unused variable `x{i}`"),
                source: Some("rustc".into()),
                code: Some("unused".into()),
                related: Vec::new(),
            })
            .collect()
    };
    for n in [1_000usize, 20_000] {
        let d = diags(n);
        let (_, t) = time(|| e.set_diagnostics(d));
        out.add("lsp", format!("set_diagnostics x {n}"), t, "");
        out.add("lsp", format!("frame with {n} diagnostics"), frame(&e), "");
    }
    // A storm: 50 publishes of 2000 diagnostics.
    let (_, t) = time(|| {
        for _ in 0..50 {
            e.set_diagnostics(diags(2000));
        }
    });
    out.add("lsp", "storm: 50 x set_diagnostics(2000)", t, "");
    let entries: Vec<CompletionEntry> = (0..50_000)
        .map(|i| CompletionEntry {
            label: format!("item_{i:05}"),
            kind: CompletionEntryKind::Function,
            detail: Some("fn() -> u32".into()),
            label_detail: None,
            documentation: None,
            insert_text: format!("item_{i:05}"),
            is_snippet: false,
            replace_range: None,
            additional_edits: Vec::new(),
            filter_text: None,
            sort_text: Some(format!("{i:06}")),
            preselect: false,
            deprecated: false,
            tag: i,
        })
        .collect();
    let (_, t) = time(|| e.show_completions(TextPos::new(5, 0), entries));
    out.add("lsp", "show_completions x 50k entries", t, "");
    out.add("lsp", "frame with the 50k completion popup", frame(&e), "");
}

// ---- the IDE: startup and project open -------------------------------------------------

fn ide(out: &mut Out, root: &Path) {
    use crate::designer::ide::Ide;
    use ccl::widgetsets::text::TextWidgetset;
    if !root.exists() {
        return;
    }
    let (mut app, t) = time(|| {
        App::new(Box::new(
            TextWidgetset::scripted(Vec::<String>::new()).silent(),
        ))
    });
    out.add("ide", "App::new (text widgetset)", t, "");
    let (ide, t) = time(|| {
        let ide = Ide::open(&mut app, None);
        app.show_form(ide);
        app.sync();
        ide
    });
    out.add(
        "ide",
        "Ide::open + first sync (startup, headless)",
        t,
        format!("RSS {:.0} MB", super::rss_kb() as f64 / 1024.0),
    );
    let rss0 = super::rss_kb();
    let (_, t) = time(|| {
        app.with_taken_as::<Ide, _>(ide, |app, i| {
            i.set_project_root(app, Some(root.to_path_buf()))
        });
    });
    out.add(
        "ide",
        "set_project_root(20k-file workspace) = UI-thread block",
        t,
        format!(
            "RSS +{:.0} MB",
            super::rss_kb().saturating_sub(rss0) as f64 / 1024.0
        ),
    );
    let (_, t) = median(3, || {
        app.with_taken_as::<Ide, _>(ide, |app, i| i.refresh_explorer(app));
    });
    out.add(
        "ide",
        "refresh_explorer (after a file added/removed)",
        t,
        "",
    );
    let (_, t) = time(|| app.pump(3));
    out.add(
        "ide",
        "pump(3) after open (watch batches, idle work)",
        t,
        "",
    );
}

// ---- git ------------------------------------------------------------------------------

fn git(out: &mut Out, root: &Path) {
    use crate::vcs::git::Git;
    if !root.exists() {
        return;
    }
    let Some(g) = Git::find() else {
        out.add("git", "git not found", 0.0, "");
        return;
    };
    let (r, t) = time(|| synth::git_repo(root, 5000, 2000, 2000));
    out.add(
        "git",
        "make repo (20k files, 5000 commits, 2000 edited, 2000 untracked)",
        t,
        format!("{:?}", r.is_ok()),
    );
    if r.is_err() {
        return;
    }
    let (st, t) = median(3, || g.status_in(root, None));
    out.add(
        "git",
        "git status (porcelain v2, untracked=all)",
        t,
        format!("{} entries", st.as_ref().map_or(0, |s| s.files.len())),
    );
    let o = g.run(
        root,
        &[
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--untracked-files=all",
        ],
    );
    let (_, t) = median(3, || crate::vcs::git::parse_status(&o.stdout));
    out.add(
        "git",
        "parse_status",
        t,
        format!("{:.1} MB of output", o.stdout.len() as f64 / 1e6),
    );
    let (l, t) = median(3, || g.log(root, None, 500));
    out.add(
        "git",
        "git log -500",
        t,
        format!("{} commits", l.as_ref().map_or(0, |l| l.len())),
    );
    let (c, t) = time(|| g.run(root, &["rev-list", "--count", "HEAD"]));
    out.add(
        "git",
        "rev-list --count HEAD (deep history)",
        t,
        c.stdout.trim().to_string(),
    );
    let (_, t) = time(|| g.run(root, &["diff", "--stat"]));
    out.add("git", "git diff --stat (2000 files)", t, "");
}

// ---- memory growth under simulated edits ----------------------------------------------

fn soak(out: &mut Out, big: &Path, secs: u64) {
    let Ok(t) = std::fs::read_to_string(big.join("huge.rs")) else {
        return;
    };
    let text: String = t.lines().take(100_000).flat_map(|l| [l, "\n"]).collect();
    let mut app = headless();
    let mut e = CodeEdit::default();
    e.ctl.set_bounds(0, 0, 1200, 800);
    e.set_language(CodeLanguage::Rust);
    e.set_text(&text);
    let mut r = synth::Rng(77);
    let start = Instant::now();
    let rss0 = super::rss_kb();
    let (mut edits, mut next_report) = (0u64, 1u64);
    out.add(
        "soak",
        "start",
        0.0,
        format!(
            "RSS {:.0} MB, {} lines",
            rss0 as f64 / 1024.0,
            e.line_count()
        ),
    );
    while start.elapsed().as_secs() < secs {
        let line = (r.next_u64() % e.line_count().max(1) as u64) as usize;
        e.goto(TextPos::new(line, 0));
        match r.next_u64() % 6 {
            0 => e.insert_text(&mut app, "\n"),
            1 => e.insert_text(&mut app, "let soak_value = 1;"),
            2 => e.undo(&mut app),
            _ => e.insert_text(&mut app, "x"),
        }
        edits += 1;
        if edits % 50 == 0 {
            let _ = frame(&e);
        }
        if start.elapsed().as_secs() >= next_report {
            out.add(
                "soak",
                format!("t={}s edits={edits}", start.elapsed().as_secs()),
                0.0,
                format!("RSS {:.0} MB", super::rss_kb() as f64 / 1024.0),
            );
            next_report = (next_report * 2).min(secs.max(1));
            if next_report == start.elapsed().as_secs() {
                next_report += 1;
            }
        }
    }
    let growth = super::rss_kb() as f64 - rss0 as f64;
    out.add(
        "soak",
        format!("{edits} edits in {secs}s"),
        edits as f64 / secs.max(1) as f64,
        format!(
            "edits/s; RSS growth {:.1} MB; text now {:.1} MB",
            growth / 1024.0,
            e.text().len() as f64 / 1e6
        ),
    );
}
