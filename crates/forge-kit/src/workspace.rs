//! The project folder as the IDE sees it: its files (honoring
//! `.gitignore`, without `target`), fuzzy matching for Quick Open and the
//! command palette, and Find in Files.

use std::path::{Path, PathBuf};

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

/// Folders never shown or searched: build output and VCS data.
fn skipped(name: &str) -> bool {
    matches!(
        name,
        "target"
            | ".git"
            | ".hg"
            | ".svn"
            | "node_modules"
            | "dist"
            | "zig-cache"
            | "zig-out"
            | "__pycache__"
            | "nimcache"
    )
}

fn walker(root: &Path) -> ignore::Walk {
    walker_with(root, &[], true)
}

/// [`walker`] that also skips folders named in `skip_dirs` and, with `use_ignore_files` off, does
/// not read `.gitignore` and `.ignore` files.
fn walker_with(root: &Path, skip_dirs: &[String], use_ignore_files: bool) -> ignore::Walk {
    let skip_dirs: Vec<String> = skip_dirs.to_vec();
    ignore::WalkBuilder::new(root)
        .hidden(true)
        .require_git(false)
        .git_ignore(use_ignore_files)
        .git_global(use_ignore_files)
        .git_exclude(use_ignore_files)
        .ignore(use_ignore_files)
        .filter_entry(move |e| {
            if !e.file_type().is_some_and(|t| t.is_dir()) {
                return true;
            }
            let name = e.file_name().to_string_lossy();
            !(skipped(&name) || skip_dirs.iter().any(|d| d.eq_ignore_ascii_case(&name)))
        })
        .sort_by_file_path(|a, b| a.cmp(b))
        .build()
}

/// The walk itself, without the sort that only the serial walker supports.
fn walk_builder(root: &Path, skip_dirs: &[String], use_ignore_files: bool) -> ignore::WalkBuilder {
    let skip_dirs: Vec<String> = skip_dirs.to_vec();
    let mut b = ignore::WalkBuilder::new(root);
    b.hidden(true)
        .require_git(false)
        .git_ignore(use_ignore_files)
        .git_global(use_ignore_files)
        .git_exclude(use_ignore_files)
        .ignore(use_ignore_files)
        .filter_entry(move |e| {
            if !e.file_type().is_some_and(|t| t.is_dir()) {
                return true;
            }
            let name = e.file_name().to_string_lossy();
            !(skipped(&name) || skip_dirs.iter().any(|d| d.eq_ignore_ascii_case(&name)))
        });
    b
}

/// Below this many entries a walk is not worth threads (a form's project).
const PARALLEL_WALK_FROM: usize = 2000;

/// The files of the project under `root`, sorted.
///
/// Folders are read by several threads (directory reads wait on the disk, so
/// they overlap well) and the paths are sorted at the end, which is the order the serial
/// walker gave: its per-folder name sort makes the whole walk component-wise path order.
pub fn project_files(root: &Path) -> Vec<PathBuf> {
    let _s = crate::perf::span("project_files");
    // A small project is walked in the calling thread: a first level of its folders decides.
    let small = std::fs::read_dir(root)
        .map(|rd| rd.take(PARALLEL_WALK_FROM).count() < 60)
        .unwrap_or(true)
        && !has_many_subfolders(root);
    if small {
        return walker(root)
            .flatten()
            .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
            .map(|e| e.into_path())
            .collect();
    }
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(2, 12);
    let out = std::sync::Mutex::new(Vec::<PathBuf>::new());
    /// A thread's finds, handed over when it is done.
    struct Local<'a>(Vec<PathBuf>, &'a std::sync::Mutex<Vec<PathBuf>>);
    impl Drop for Local<'_> {
        fn drop(&mut self) {
            if let Ok(mut g) = self.1.lock() {
                g.append(&mut self.0);
            }
        }
    }
    walk_builder(root, &[], true)
        .threads(threads)
        .build_parallel()
        .run(|| {
            let mut local = Local(Vec::new(), &out);
            Box::new(move |res| {
                if let Ok(e) = res
                    && e.file_type().is_some_and(|t| t.is_file())
                {
                    local.0.push(e.into_path());
                }
                ignore::WalkState::Continue
            })
        });
    let mut files = out.into_inner().unwrap_or_default();
    files.sort();
    files
}

/// Whether the first levels of `root` hold many folders (then a parallel walk pays).
fn has_many_subfolders(root: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(root) else {
        return false;
    };
    let mut dirs = 0usize;
    for e in rd.flatten().take(200) {
        if e.file_type().is_ok_and(|t| t.is_dir()) && !skipped(&e.file_name().to_string_lossy()) {
            dirs += 1;
            if dirs >= 4 {
                return true;
            }
        }
    }
    false
}

/// One row of the project tree.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeEntry {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
}

/// The project as a tree in display order: in each folder the subfolders
/// first, then the files, each by name (as VS Code's explorer shows it).
pub fn project_tree(root: &Path) -> Vec<TreeEntry> {
    let _s = crate::perf::span("project_tree");
    tree_of(root, project_files(root))
}

/// [`project_tree`] for the files [`project_files`] already found.
pub fn project_tree_from(root: &Path, files: Vec<PathBuf>) -> Vec<TreeEntry> {
    tree_of(root, files)
}

/// The tree of `files` (paths under `root`).  One pass over the sorted paths
/// builds the folders (a file's folders mostly are its predecessor's), then each
/// folder lists its subfolders and files sorted by name, case-insensitively.
fn tree_of(root: &Path, mut files: Vec<PathBuf>) -> Vec<TreeEntry> {
    struct Dir {
        path: PathBuf,
        name: String,
        dirs: Vec<usize>,
        files: Vec<usize>,
    }
    if !files.windows(2).all(|w| w[0] <= w[1]) {
        files.sort();
    }
    let name_of = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
    };
    let mut arena = vec![Dir {
        path: root.to_path_buf(),
        name: String::new(),
        dirs: Vec::new(),
        files: Vec::new(),
    }];
    // The folders above the file being placed: (component, index in the arena).
    let mut stack: Vec<(std::ffi::OsString, usize)> = Vec::new();
    for (fi, f) in files.iter().enumerate() {
        let Ok(rel) = f.strip_prefix(root) else {
            continue;
        };
        let comps: Vec<&std::ffi::OsStr> = rel.components().map(|c| c.as_os_str()).collect();
        let Some((_, folders)) = comps.split_last() else {
            continue;
        };
        let keep = stack
            .iter()
            .zip(folders)
            .take_while(|((c, _), w)| c.as_os_str() == **w)
            .count();
        stack.truncate(keep);
        for c in &folders[keep..] {
            let parent = stack.last().map_or(0, |s| s.1);
            let path = arena[parent].path.join(c);
            arena.push(Dir {
                name: name_of(&path),
                path,
                dirs: Vec::new(),
                files: Vec::new(),
            });
            let id = arena.len() - 1;
            arena[parent].dirs.push(id);
            stack.push(((*c).to_os_string(), id));
        }
        let parent = stack.last().map_or(0, |s| s.1);
        arena[parent].files.push(fi);
    }
    fn emit(arena: &[Dir], at: usize, depth: usize, files: &[PathBuf], out: &mut Vec<TreeEntry>) {
        let d = &arena[at];
        let mut dirs = d.dirs.clone();
        dirs.sort_by_cached_key(|i| arena[*i].name.to_lowercase());
        let mut here = d.files.clone();
        here.sort_by_cached_key(|i| {
            files[*i]
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        });
        for i in dirs {
            out.push(TreeEntry {
                name: arena[i].name.clone(),
                path: arena[i].path.clone(),
                depth,
                is_dir: true,
            });
            emit(arena, i, depth + 1, files, out);
        }
        for i in here {
            out.push(TreeEntry {
                name: files[i]
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default(),
                path: files[i].clone(),
                depth,
                is_dir: false,
            });
        }
    }
    let mut out = Vec::with_capacity(files.len() + arena.len());
    emit(&arena, 0, 0, &files, &mut out);
    out
}

/// `candidates` ranked against `query` (fzf-style; smart case), best
/// first: `(index, matched char positions)`.  An empty query keeps every
/// candidate in order.
pub fn fuzzy_rank(query: &str, candidates: &[String], paths: bool) -> Vec<(usize, Vec<u32>)> {
    fuzzy_rank_top(query, candidates, paths, usize::MAX)
}

/// Candidates a ranking is spread over threads from.
const PARALLEL_RANK_FROM: usize = 4000;

/// [`fuzzy_rank`] for the first `limit` rows only: every candidate is scored (on several threads
/// for a long list), but the matched positions, which cost several times a score, are worked out
/// only for the rows returned.  The rows are the same as the first `limit` of [`fuzzy_rank`].
pub fn fuzzy_rank_top(
    query: &str,
    candidates: &[String],
    paths: bool,
    limit: usize,
) -> Vec<(usize, Vec<u32>)> {
    let _s = crate::perf::span("fuzzy_rank");
    if query.trim().is_empty() {
        return (0..candidates.len().min(limit))
            .map(|i| (i, Vec::new()))
            .collect();
    }
    let config = if paths {
        Config::DEFAULT.match_paths()
    } else {
        Config::DEFAULT
    };
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let score_range = |range: std::ops::Range<usize>| -> Vec<(usize, u32)> {
        let mut matcher = Matcher::new(config.clone());
        let mut buf = Vec::new();
        range
            .filter_map(|i| {
                pattern
                    .score(Utf32Str::new(&candidates[i], &mut buf), &mut matcher)
                    .map(|s| (i, s))
            })
            .collect()
    };
    let threads = if candidates.len() < PARALLEL_RANK_FROM {
        1
    } else {
        std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(16)
    };
    let mut scored: Vec<(usize, u32)> = if threads == 1 {
        score_range(0..candidates.len())
    } else {
        let chunk = candidates.len().div_ceil(threads);
        std::thread::scope(|sc| {
            let hs: Vec<_> = (0..threads)
                .map(|t| {
                    sc.spawn(move || {
                        score_range(
                            (t * chunk).min(candidates.len())
                                ..((t + 1) * chunk).min(candidates.len()),
                        )
                    })
                })
                .collect();
            hs.into_iter()
                .flat_map(|h| h.join().unwrap_or_default())
                .collect()
        })
    };
    // Best score first; ties keep the shorter (then earlier) candidate.
    let order = |a: &(usize, u32), b: &(usize, u32)| {
        b.1.cmp(&a.1)
            .then(candidates[a.0].len().cmp(&candidates[b.0].len()))
            .then(a.0.cmp(&b.0))
    };
    if limit < scored.len() {
        scored.select_nth_unstable_by(limit, order);
        scored.truncate(limit);
    }
    scored.sort_by(order);
    let mut matcher = Matcher::new(config);
    let mut buf = Vec::new();
    scored
        .into_iter()
        .map(|(i, _)| {
            let mut indices = Vec::new();
            pattern.indices(
                Utf32Str::new(&candidates[i], &mut buf),
                &mut matcher,
                &mut indices,
            );
            indices.sort_unstable();
            indices.dedup();
            (i, indices)
        })
        .collect()
}

/// How Find in Files matches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindOptions {
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// Replacements take the case of what they replace.
    pub preserve_case: bool,
}

/// The expression `query` stands for under `opts`.
pub fn search_regex(query: &str, opts: FindOptions) -> Result<regex::Regex, String> {
    let mut pattern = if opts.regex {
        query.to_string()
    } else {
        regex::escape(query)
    };
    if opts.whole_word {
        pattern = format!(r"\b(?:{pattern})\b");
    }
    regex::RegexBuilder::new(&pattern)
        .case_insensitive(!opts.match_case)
        .multi_line(true)
        .build()
        .map_err(|e| e.to_string())
}

/// One match of Find in Files: 1-based line, column and length in chars.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchHit {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
    pub len: usize,
    pub line_text: String,
}

/// Which files Find in Files looks at: `files to include` and `files to
/// exclude`, comma separated globs as in VS Code (`*.rs, src/**`; a name
/// without a slash matches anywhere in the project, a folder name stands
/// for what is inside it).
#[derive(Clone, Debug, Default)]
pub struct FileFilter {
    include: Option<globset::GlobSet>,
    exclude: Option<globset::GlobSet>,
}

/// `spec` split at the commas outside braces.
fn split_globs(spec: &str) -> Vec<String> {
    let (mut out, mut cur, mut depth) = (Vec::new(), String::new(), 0i32);
    for c in spec.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth <= 0 => {
                out.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    out.push(cur);
    out.into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn glob_set(spec: &str) -> Result<Option<globset::GlobSet>, String> {
    let pats = split_globs(spec);
    if pats.is_empty() {
        return Ok(None);
    }
    let mut b = globset::GlobSetBuilder::new();
    for p in pats {
        let p = p.replace('\\', "/");
        let p = p.strip_prefix("./").unwrap_or(&p).to_string();
        let forms: Vec<String> = if let Some(rooted) = p.strip_prefix('/') {
            vec![
                rooted.to_string(),
                format!("{}/**", rooted.trim_end_matches('/')),
            ]
        } else if p.contains('/') {
            vec![p.clone(), format!("{}/**", p.trim_end_matches('/'))]
        } else {
            vec![format!("**/{p}"), format!("**/{p}/**")]
        };
        for f in forms {
            b.add(
                globset::GlobBuilder::new(&f)
                    .literal_separator(false)
                    .build()
                    .map_err(|e| format!("{p}: {e}"))?,
            );
        }
    }
    b.build().map(Some).map_err(|e| e.to_string())
}

impl FileFilter {
    /// The filter of the two comma separated lists (`Err`: a bad pattern).
    pub fn new(include: &str, exclude: &str) -> Result<FileFilter, String> {
        Ok(FileFilter {
            include: glob_set(include)?,
            exclude: glob_set(exclude)?,
        })
    }

    /// Whether the file at `rel` (relative to the project) is looked at.
    pub fn allows(&self, rel: &Path) -> bool {
        let rel = Path::new(&rel.to_string_lossy().replace('\\', "/")).to_path_buf();
        self.include.as_ref().is_none_or(|s| s.is_match(&rel))
            && !self.exclude.as_ref().is_some_and(|s| s.is_match(&rel))
    }
}

/// Every match of `re` in the project's text files, up to `limit` (a
/// worker thread calls it; `open` supplies the text of files open in the
/// IDE, which may differ from the disk).
pub fn find_in_files(
    root: &Path,
    re: &regex::Regex,
    limit: usize,
    open: &(dyn Fn(&Path) -> Option<String> + Sync),
) -> Vec<SearchHit> {
    find_in_files_in(root, re, limit, open, &FileFilter::default())
}

/// Files bigger than this are not searched.
const MAX_SEARCH_BYTES: u64 = 32 * 1024 * 1024;

/// A hit's line, in chars, past which only a window around the match is kept (a minified
/// bundle is one line of megabytes, and 5000 hits would each hold a copy).
const PREVIEW_CHARS: usize = 4096;

/// The most hits one over-long line gives.
const LONG_LINE_HITS: usize = 100;

/// The text of a file on disk as the editor would open it (its encoding
/// read; `None` for binary files and files that cannot be read).
fn disk_text(path: &Path) -> Option<String> {
    // A file this big is not text anyone searches (a disk image, a dump): reading it
    // would only fill the memory.
    if std::fs::metadata(path).ok()?.len() > MAX_SEARCH_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    // Binary files (a NUL early on) are not searched; UTF-16 has NULs but
    // starts with its mark.
    if super::textfile::looks_binary(&bytes) {
        return None;
    }
    Some(super::textfile::decode(&bytes).text)
}

/// Appends the matches of `re` in `text` (the text of `path`) to `out`, until it holds `limit`.
/// `true` when the limit was reached.
pub fn hits_in_text(
    path: &Path,
    text: &str,
    re: &regex::Regex,
    limit: usize,
    out: &mut Vec<SearchHit>,
) -> bool {
    for (n, line) in text.lines().enumerate() {
        let long = line.len() > PREVIEW_CHARS;
        // Chars before the end of the last match: the next column counts on from there.
        let (mut seen_bytes, mut seen_chars, mut on_line) = (0usize, 0usize, 0usize);
        for m in re.find_iter(line) {
            if m.start() == m.end() {
                continue;
            }
            seen_chars += line[seen_bytes..m.start()].chars().count();
            seen_bytes = m.start();
            let line_text = if long {
                // Whole lines up to the limit, else the stretch around the match (bytes, on char boundaries).
                let mut from = m.start().saturating_sub(PREVIEW_CHARS / 2);
                while !line.is_char_boundary(from) {
                    from -= 1;
                }
                let mut to = (from + PREVIEW_CHARS).min(line.len());
                while !line.is_char_boundary(to) {
                    to += 1;
                }
                line[from..to].trim_end().to_string()
            } else {
                line.trim_end().to_string()
            };
            out.push(SearchHit {
                path: path.to_path_buf(),
                line: n + 1,
                column: seen_chars + 1,
                len: m.as_str().chars().count(),
                line_text,
            });
            on_line += 1;
            if out.len() >= limit {
                return true;
            }
            if long && on_line >= LONG_LINE_HITS {
                break;
            }
        }
    }
    false
}

/// [`find_in_files`] over the files `filter` allows.
pub fn find_in_files_in(
    root: &Path,
    re: &regex::Regex,
    limit: usize,
    open: &(dyn Fn(&Path) -> Option<String> + Sync),
    filter: &FileFilter,
) -> Vec<SearchHit> {
    let _s = crate::perf::span("find_in_files");
    let paths: Vec<PathBuf> = project_files(root)
        .into_iter()
        .filter(|p| filter.allows(p.strip_prefix(root).unwrap_or(p)))
        .collect();
    let mut hits = Vec::new();
    for found in search_paths(&paths, re, limit, open).into_iter().flatten() {
        hits.extend(found);
        if hits.len() >= limit {
            hits.truncate(limit);
            break;
        }
    }
    hits
}

/// Files a search is spread over threads from.
const PARALLEL_SEARCH_FROM: usize = 24;

/// The matches of `re` in each of `paths` (`None`: not text, or not read because enough was found
/// in the files before it).  Files are claimed in order by several threads and the search stops
/// claiming once `limit` matches are in, so the files that were looked into are always a prefix
/// of `paths` and the first `limit` matches in order are the serial search's.
fn search_paths(
    paths: &[PathBuf],
    re: &regex::Regex,
    limit: usize,
    open: &(dyn Fn(&Path) -> Option<String> + Sync),
) -> Vec<Option<Vec<SearchHit>>> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let one = |path: &PathBuf, remaining: usize| -> Option<Vec<SearchHit>> {
        let text = open(path).or_else(|| disk_text(path))?;
        let mut v = Vec::new();
        hits_in_text(path, &text, re, remaining, &mut v);
        Some(v)
    };
    let threads = if paths.len() < PARALLEL_SEARCH_FROM {
        1
    } else {
        std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(16)
    };
    if threads == 1 {
        let mut total = 0usize;
        let mut out = Vec::with_capacity(paths.len());
        for p in paths {
            if total >= limit {
                out.push(None);
                continue;
            }
            let r = one(p, limit - total);
            total += r.as_ref().map_or(0, |v| v.len());
            out.push(r);
        }
        return out;
    }
    let slots: Vec<std::sync::Mutex<Option<Vec<SearchHit>>>> =
        paths.iter().map(|_| std::sync::Mutex::new(None)).collect();
    let (next, found) = (AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                loop {
                    if found.load(Ordering::Relaxed) >= limit {
                        return;
                    }
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(p) = paths.get(i) else { return };
                    if let Some(v) = one(p, limit) {
                        found.fetch_add(v.len(), Ordering::Relaxed);
                        if let Ok(mut g) = slots[i].lock() {
                            *g = Some(v);
                        }
                    }
                }
            });
        }
    });
    slots
        .into_iter()
        .map(|m| m.into_inner().unwrap_or(None))
        .collect()
}

/// What a streamed search covers beyond the filter: folders skipped by name (the user's global
/// excludes) and whether `.gitignore` and `.ignore` files are read.
#[derive(Clone, Debug)]
pub struct SearchScope {
    pub skip_dirs: Vec<String>,
    pub use_ignore_files: bool,
}

impl Default for SearchScope {
    fn default() -> Self {
        SearchScope {
            skip_dirs: Vec::new(),
            use_ignore_files: true,
        }
    }
}

/// How a streamed search ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamEnd {
    /// Files looked into.
    pub files: usize,
    /// The result limit stopped it.
    pub truncated: bool,
    /// `cancel` stopped it.
    pub cancelled: bool,
}

/// Searches the project like [`find_in_files_in`] but walks it lazily and hands the matches of
/// each file to `on_file` as soon as they are found (a worker thread calls it), so that results
/// show while a big project is still being read.  `cancel` stops it between files; `limit` caps
/// the matches in all; `(filter, scope)` picks the files.
pub fn find_in_files_stream(
    root: &Path,
    re: &regex::Regex,
    limit: usize,
    open: &(dyn Fn(&Path) -> Option<String> + Sync),
    (filter, scope): (&FileFilter, &SearchScope),
    cancel: &std::sync::atomic::AtomicBool,
    on_file: &mut dyn FnMut(Vec<SearchHit>, usize),
) -> StreamEnd {
    use std::sync::atomic::Ordering;
    /// Files walked, then searched together on several threads; small enough that results keep coming.
    const ROUND: usize = 96;
    let mut end = StreamEnd::default();
    let mut total = 0usize;
    let mut entries = walker_with(root, &scope.skip_dirs, scope.use_ignore_files).flatten();
    loop {
        if cancel.load(Ordering::Relaxed) {
            end.cancelled = true;
            return end;
        }
        let mut round: Vec<PathBuf> = Vec::with_capacity(ROUND);
        for entry in entries.by_ref() {
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                continue;
            }
            let path = entry.into_path();
            if filter.allows(path.strip_prefix(root).unwrap_or(&path)) {
                round.push(path);
                if round.len() >= ROUND {
                    break;
                }
            }
        }
        if round.is_empty() {
            return end;
        }
        for found in search_paths(&round, re, limit - total, open) {
            let Some(mut hits) = found else { continue };
            end.files += 1;
            let full = hits.len() >= limit - total;
            hits.truncate(limit - total);
            total += hits.len();
            if !hits.is_empty() {
                on_file(hits, end.files);
            }
            if full || total >= limit {
                end.truncated = true;
                return end;
            }
        }
    }
}

/// How many matches of `re` `text` has, and `text` with each replaced by
/// `replacement` (`$1` and `\n` expanded in regex mode; `preserve` writes
/// each in the case of the match it replaces).
pub fn replace_matches(
    text: &str,
    re: &regex::Regex,
    replacement: &str,
    opts: FindOptions,
) -> (String, usize) {
    let rep = if opts.regex {
        unescape_replacement(replacement)
    } else {
        replacement.to_string()
    };
    let mut count = 0;
    let out = re.replace_all(text, |caps: &regex::Captures| {
        count += 1;
        expand_one(caps, &rep, opts)
    });
    (out.into_owned(), count)
}

/// The replacement for one match: `rep` (already unescaped for regex mode) with `$1` expanded,
/// in the case of the match when `opts.preserve_case`.
fn expand_one(caps: &regex::Captures, rep: &str, opts: FindOptions) -> String {
    let mut s = String::new();
    if opts.regex {
        caps.expand(rep, &mut s);
    } else {
        s.push_str(rep);
    }
    if opts.preserve_case {
        match_case_of(&caps[0], &s)
    } else {
        s
    }
}

/// One replacement of a match found by Find in Files: where it is (0-based line and column,
/// `len` characters) and what takes its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HitEdit {
    pub line: usize,
    pub col: usize,
    pub len: usize,
    pub new_text: String,
}

/// The replacements of the matches of `re` in `text` that `wanted(line, col)` says yes to (1-based,
/// as in [`SearchHit`]), in text order.  Matches are found line by line like the search itself, so
/// positions agree with the hits; a hit whose text changed since the search is simply not there.
pub fn hit_edits(
    text: &str,
    re: &regex::Regex,
    replacement: &str,
    opts: FindOptions,
    wanted: &dyn Fn(usize, usize) -> bool,
) -> Vec<HitEdit> {
    let rep = if opts.regex {
        unescape_replacement(replacement)
    } else {
        replacement.to_string()
    };
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        for caps in re.captures_iter(line) {
            let m = caps.get(0).unwrap();
            if m.start() == m.end() {
                continue;
            }
            let col = line[..m.start()].chars().count();
            if wanted(n + 1, col + 1) {
                out.push(HitEdit {
                    line: n,
                    col,
                    len: m.as_str().chars().count(),
                    new_text: expand_one(&caps, &rep, opts),
                });
            }
        }
    }
    out
}

/// `text` with `edits` (from [`hit_edits`] on the same text) applied; line ends and everything
/// else stay as they were.
pub fn apply_hit_edits(text: &str, edits: &[HitEdit]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut e = edits.iter().peekable();
    for (n, piece) in text.split_inclusive('\n').enumerate() {
        let body = piece.trim_end_matches(['\n', '\r']);
        let eol = &piece[body.len()..];
        let mut done = 0usize;
        let chars: Vec<char> = body.chars().collect();
        while let Some(ed) = e.next_if(|ed| ed.line == n) {
            out.extend(&chars[done..ed.col.min(chars.len())]);
            out.push_str(&ed.new_text);
            done = (ed.col + ed.len).min(chars.len());
        }
        out.extend(&chars[done..]);
        out.push_str(eol);
    }
    out
}

/// `\n`, `\t` and `\\` of a regex replacement as the characters.
fn unescape_replacement(rep: &str) -> String {
    let mut out = String::with_capacity(rep.len());
    let mut it = rep.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(o) => {
                out.push('\\');
                out.push(o);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// `replacement` in the case of `matched`: all capitals, all small, or a
/// capital first letter.
fn match_case_of(matched: &str, replacement: &str) -> String {
    let letters: Vec<char> = matched.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() {
        return replacement.to_string();
    }
    if letters.len() > 1 && letters.iter().all(|c| c.is_uppercase()) {
        return replacement.to_uppercase();
    }
    if letters.iter().all(|c| c.is_lowercase()) {
        return replacement.to_lowercase();
    }
    let mut it = letters.iter();
    if it.next().is_some_and(|c| c.is_uppercase()) && it.all(|c| c.is_lowercase()) {
        let mut cs = replacement.chars();
        return cs
            .next()
            .map_or_else(String::new, |f| f.to_uppercase().chain(cs).collect());
    }
    replacement.to_string()
}

/// What [`replace_in_files`] did: the files changed (with their number of replacements), and the
/// files it left alone with the reason.
#[derive(Clone, Debug, Default)]
pub struct ReplaceOutcome {
    pub changed: Vec<(PathBuf, usize)>,
    pub skipped: Vec<(PathBuf, String)>,
}

/// The text of `bytes` in `format`'s encoding with its line ends as they are (not made `\n`).
fn raw_text(bytes: &[u8], format: &super::textfile::TextFormat) -> String {
    let bom_len = if format.bom {
        if format.encoding == encoding_rs::UTF_8 {
            3
        } else {
            2
        }
    } else {
        0
    };
    format
        .encoding
        .decode_without_bom_handling(&bytes[bom_len.min(bytes.len())..])
        .0
        .into_owned()
}

/// Gets a file with its old and its new bytes.
pub type BeforeWrite<'a> = &'a mut dyn FnMut(&Path, &[u8], &[u8]);

/// Replaces every match of `re` in the files of the project that `filter`
/// allows and `wanted` says yes to (the files of the hits the user confirmed, but for those the
/// IDE changes in their editors): each file is read in its own encoding and written the same
/// way.  Matches are found line by line like the search, so what changes is what the search
/// showed.  `before_write` gets each file with its old and new bytes before it is written.
/// Files that cannot be changed are listed with the reason.
pub fn replace_in_files(
    root: &Path,
    re: &regex::Regex,
    replacement: &str,
    opts: FindOptions,
    filter: &FileFilter,
    wanted: &dyn Fn(&Path) -> bool,
    before_write: BeforeWrite,
) -> ReplaceOutcome {
    let mut out = ReplaceOutcome::default();
    for path in project_files(root) {
        if !wanted(&path) || !filter.allows(path.strip_prefix(root).unwrap_or(&path)) {
            continue;
        }
        // Not a text anyone searches (see `disk_text`): never listed, never read.
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_SEARCH_BYTES) {
            out.skipped.push((path, "is too large".into()));
            continue;
        }
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                out.skipped.push((path, format!("could not be read: {e}")));
                continue;
            }
        };
        let utf16 = bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]);
        if !utf16 && bytes.iter().take(8000).any(|b| *b == 0) {
            continue;
        }
        let d = super::textfile::decode(&bytes);
        // Characters that were not valid are not written back as they are.
        if d.lossy {
            out.skipped.push((
                path,
                "has characters that are not valid in its encoding".into(),
            ));
            continue;
        }
        // A file that mixes line ends keeps each as it is.
        let (text, format) = if d.mixed_eol {
            let mut f = d.format;
            f.eol = super::textfile::Eol::Lf;
            (raw_text(&bytes, &d.format), f)
        } else {
            (d.text, d.format)
        };
        let edits = hit_edits(&text, re, replacement, opts, &|_, _| true);
        if edits.is_empty() {
            continue;
        }
        let new = apply_hit_edits(&text, &edits);
        if new == text {
            continue;
        }
        let Ok(encoded) = super::textfile::try_encode(&new, &format) else {
            out.skipped.push((
                path,
                format!(
                    "the replacement has characters {} cannot store",
                    format.encoding.name()
                ),
            ));
            continue;
        };
        before_write(&path, &bytes, &encoded);
        match super::textfile::write_atomic(&path, &encoded) {
            Ok(()) => out.changed.push((path, edits.len())),
            Err(e) => out
                .skipped
                .push((path, format!("could not be written: {e}"))),
        }
    }
    out
}

/// Whether `a` and `b` are the same path, the way the file system compares
/// them (case-insensitively, either slash, on Windows).
///
/// One implementation for the whole IDE ([`crate::lsp::same_path`]): absolute, `.` and `..` folded,
/// no `\\?\` prefix, the spelling the file system has (XCUT-14).
pub fn same_path(a: &Path, b: &Path) -> bool {
    crate::lsp::same_path(a, b)
}

/// `std::fs::canonicalize` without the `\\?\` (and `\\?\UNC\`) prefix Windows adds: the spelling the
/// rest of the IDE compares and shows.  A share stays a share (`\\server\share\..`).
pub fn plain_canonical(p: &Path) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(p).map(|c| {
        PathBuf::from(crate::lang::capi_cache::strip_verbatim(
            &c.to_string_lossy(),
        ))
    })
}

/// `path` relative to `root` for display (`src\unit1.rs`).
pub fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_path_normalizes_dot_dot() {
        // XCUT-14: one implementation (`lsp::same_path`) folds `.` and `..`.
        let base = std::env::temp_dir().join("ff-xcut14-same");
        assert!(same_path(
            &base.join("a").join("..").join("b"),
            &base.join("b")
        ));
        assert!(same_path(&base.join(".").join("b"), &base.join("b")));
        assert!(!same_path(&base.join("a"), &base.join("b")));
    }

    fn project() -> PathBuf {
        let dir = std::env::temp_dir().join(
            format!(
                "ccl_ws_test_{}_{:?}",
                std::process::id(),
                std::thread::current().id()
            )
            .replace(['(', ')'], ""),
        );
        let _ = std::fs::remove_dir_all(&dir);
        for (f, text) in [
            ("Cargo.toml", "[package]\nname = \"p\"\n"),
            (
                "src/main.rs",
                "mod unit1;\nfn main() {\n    unit1::run();\n}\n",
            ),
            ("src/unit1.rs", "pub fn run() {\n    let Run = 1;\n}\n"),
            ("src/unit1.rfm", "object Form1: Form\nend\n"),
            ("target/debug/p.exe", "\0binary"),
            ("README.md", "run it\n"),
        ] {
            let p = dir.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        dir
    }

    #[test]
    fn hit_edits_replace_only_the_wanted_matches_and_keep_line_ends() {
        let re = search_regex("run", FindOptions::default()).unwrap();
        let text = "run run\r\nfn Run() {}\nno\n";
        // All of them, in text order.
        let all = hit_edits(text, &re, "go", FindOptions::default(), &|_, _| true);
        assert_eq!(
            all.iter()
                .map(|e| (e.line, e.col, e.len))
                .collect::<Vec<_>>(),
            vec![(0, 0, 3), (0, 4, 3), (1, 3, 3)]
        );
        assert_eq!(apply_hit_edits(text, &all), "go go\r\nfn go() {}\nno\n");
        // Only the second match of the first line.
        let one = hit_edits(text, &re, "go", FindOptions::default(), &|l, c| {
            (l, c) == (1, 5)
        });
        assert_eq!(apply_hit_edits(text, &one), "run go\r\nfn Run() {}\nno\n");
        // A replacement of another length shifts nothing wrongly.
        let long = hit_edits(text, &re, "execute", FindOptions::default(), &|_, _| true);
        assert_eq!(
            apply_hit_edits(text, &long),
            "execute execute\r\nfn execute() {}\nno\n"
        );
        // Preserve case writes each in the case it replaces.
        let keep = FindOptions {
            preserve_case: true,
            ..Default::default()
        };
        let pc = hit_edits("Run run RUN", &re, "go", keep, &|_, _| true);
        assert_eq!(apply_hit_edits("Run run RUN", &pc), "Go go GO");
        // Regex captures and a text without a final newline.
        let rx = FindOptions {
            regex: true,
            ..Default::default()
        };
        let re2 = search_regex(r"(\w+)\((\d)\)", rx).unwrap();
        let e = hit_edits("f(1) g(2)", &re2, "$2:$1", rx, &|_, _| true);
        assert_eq!(apply_hit_edits("f(1) g(2)", &e), "1:f 2:g");
        // The same result as replacing everything.
        let (whole, n) = replace_matches(text, &re, "go", FindOptions::default());
        assert_eq!((whole, n), (apply_hit_edits(text, &all), 3));
    }

    #[test]
    fn a_streamed_search_gives_each_file_as_found_stops_at_the_limit_and_can_be_cancelled() {
        use std::sync::atomic::AtomicBool;
        let dir = project();
        let re = search_regex("run", FindOptions::default()).unwrap();
        let none = |_: &Path| None::<String>;
        let cancel = AtomicBool::new(false);
        let mut files: Vec<(String, usize)> = Vec::new();
        let end = find_in_files_stream(
            &dir,
            &re,
            100,
            &none,
            (&FileFilter::default(), &SearchScope::default()),
            &cancel,
            &mut |hits, _| {
                files.push((relative(&dir, &hits[0].path), hits.len()));
            },
        );
        // README.md, src/main.rs and src/unit1.rs have matches; target/ is skipped.
        assert_eq!(
            files,
            vec![
                ("README.md".to_string(), 1),
                ("src/main.rs".replace('/', std::path::MAIN_SEPARATOR_STR), 1),
                (
                    "src/unit1.rs".replace('/', std::path::MAIN_SEPARATOR_STR),
                    2
                )
            ]
        );
        assert!(!end.truncated && !end.cancelled);
        // The limit stops it, and says so.
        let mut n = 0;
        let end = find_in_files_stream(
            &dir,
            &re,
            2,
            &none,
            (&FileFilter::default(), &SearchScope::default()),
            &cancel,
            &mut |h, _| n += h.len(),
        );
        assert!(end.truncated);
        assert_eq!(n, 2);
        // Canceled before it starts.
        let stop = AtomicBool::new(true);
        let end = find_in_files_stream(
            &dir,
            &re,
            100,
            &none,
            (&FileFilter::default(), &SearchScope::default()),
            &stop,
            &mut |_, _| panic!("no files"),
        );
        assert!(end.cancelled);
        // A folder skipped by name.
        let scope = SearchScope {
            skip_dirs: vec!["src".into()],
            use_ignore_files: true,
        };
        let mut seen = Vec::new();
        find_in_files_stream(
            &dir,
            &re,
            100,
            &none,
            (&FileFilter::default(), &scope),
            &cancel,
            &mut |h, _| seen.push(relative(&dir, &h[0].path)),
        );
        assert_eq!(seen, vec!["README.md".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ignore_files_are_read_unless_switched_off() {
        use std::sync::atomic::AtomicBool;
        let dir = project();
        std::fs::write(dir.join(".gitignore"), "README.md\n").unwrap();
        let re = search_regex("run", FindOptions::default()).unwrap();
        let none = |_: &Path| None::<String>;
        let cancel = AtomicBool::new(false);
        let names = |scope: &SearchScope| {
            let mut v = Vec::new();
            find_in_files_stream(
                &dir,
                &re,
                100,
                &none,
                (&FileFilter::default(), scope),
                &cancel,
                &mut |h, _| v.push(relative(&dir, &h[0].path)),
            );
            v
        };
        assert!(!names(&SearchScope::default()).contains(&"README.md".to_string()));
        assert!(
            names(&SearchScope {
                skip_dirs: Vec::new(),
                use_ignore_files: false
            })
            .contains(&"README.md".to_string())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_tree_lists_folders_first_without_target() {
        let dir = project();
        let tree: Vec<(usize, String, bool)> = project_tree(&dir)
            .into_iter()
            .map(|e| (e.depth, e.name, e.is_dir))
            .collect();
        assert_eq!(
            tree,
            vec![
                (0, "src".into(), true),
                (1, "main.rs".into(), false),
                (1, "unit1.rfm".into(), false),
                (1, "unit1.rs".into(), false),
                (0, "Cargo.toml".into(), false),
                (0, "README.md".into(), false),
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn find_in_files_matches_case_words_and_regexes() {
        let dir = project();
        let none = |_: &Path| None;
        let find =
            |q: &str, o: FindOptions| find_in_files(&dir, &search_regex(q, o).unwrap(), 100, &none);
        assert_eq!(
            find("run", FindOptions::default()).len(),
            4,
            "README, main.rs, unit1.rs twice"
        );
        let exact = find(
            "Run",
            FindOptions {
                match_case: true,
                ..Default::default()
            },
        );
        assert_eq!(exact.len(), 1);
        assert_eq!((exact[0].line, exact[0].column, exact[0].len), (2, 9, 3));
        assert_eq!(
            find(
                "run",
                FindOptions {
                    whole_word: true,
                    ..Default::default()
                }
            )
            .len(),
            4
        );
        assert_eq!(
            find(
                "un",
                FindOptions {
                    whole_word: true,
                    ..Default::default()
                }
            )
            .len(),
            0
        );
        assert_eq!(
            find(
                r"fn \w+\(\)",
                FindOptions {
                    regex: true,
                    ..Default::default()
                }
            )
            .len(),
            2
        );
        assert!(
            search_regex(
                "(",
                FindOptions {
                    regex: true,
                    ..Default::default()
                }
            )
            .is_err()
        );
        // The text of an open file wins over the disk.
        let edited = |p: &Path| p.ends_with("unit1.rs").then(|| "nothing here".to_string());
        assert_eq!(
            find_in_files(
                &dir,
                &search_regex(
                    "Run",
                    FindOptions {
                        match_case: true,
                        ..Default::default()
                    }
                )
                .unwrap(),
                100,
                &edited
            )
            .len(),
            0
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_filters_include_and_exclude_by_glob() {
        let f = FileFilter::new("*.rs, src/**", "tests/**,*.md").unwrap();
        assert!(f.allows(Path::new("src/main.rs")));
        assert!(
            f.allows(Path::new("deep/er/lib.rs")),
            "a name matches anywhere"
        );
        assert!(f.allows(Path::new("src/data.txt")), "inside src");
        assert!(!f.allows(Path::new("tests/a.rs")), "excluded");
        assert!(!f.allows(Path::new("README.md")));
        assert!(!f.allows(Path::new("docs/guide.txt")), "not included");
        assert!(FileFilter::default().allows(Path::new("anything.xyz")));
        // Folder names, rooted patterns, braces with commas, Windows slashes.
        let g = FileFilter::new("", "target, /build, *.{log,tmp}").unwrap();
        assert!(!g.allows(Path::new("a/target/x.rs")));
        assert!(!g.allows(Path::new("build/x.rs")));
        assert!(g.allows(Path::new("a/build/x.rs")), "rooted: only the top");
        assert!(!g.allows(Path::new("x.tmp")));
        assert!(!g.allows(Path::new(r"a\\target\\x.rs")));
        assert!(FileFilter::new("[", "").is_err());
    }

    #[test]
    fn find_in_files_honours_the_filter_and_reads_other_encodings() {
        let dir = project();
        std::fs::write(dir.join("src/legacy.txt"), b"caf\xE9 run\n").unwrap();
        let none = |_: &Path| None;
        let re = search_regex("run", FindOptions::default()).unwrap();
        let only_src = FileFilter::new("src/**", "").unwrap();
        let hits = find_in_files_in(&dir, &re, 100, &none, &only_src);
        assert!(
            hits.iter().all(|h| h.path.starts_with(dir.join("src"))),
            "{hits:?}"
        );
        let legacy = hits
            .iter()
            .find(|h| h.path.ends_with("legacy.txt"))
            .expect("the Windows 1252 file is searched");
        assert_eq!(
            legacy.line_text, "café run",
            "its accents are read, not replaced"
        );
        let no_rs = FileFilter::new("", "*.rs").unwrap();
        assert!(
            find_in_files_in(&dir, &re, 100, &none, &no_rs)
                .iter()
                .all(|h| !h.path.to_string_lossy().ends_with(".rs"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn replace_all(
        dir: &Path,
        re: &regex::Regex,
        with: &str,
        wanted: &dyn Fn(&Path) -> bool,
    ) -> ReplaceOutcome {
        replace_in_files(
            dir,
            re,
            with,
            FindOptions {
                regex: true,
                ..FindOptions::default()
            },
            &FileFilter::default(),
            wanted,
            &mut |_, _, _| {},
        )
    }

    #[test]
    // Ticket: kit03.
    fn replace_in_files_never_joins_lines() {
        let dir = project();
        std::fs::write(dir.join("src/a.txt"), "a,\nb,\n").unwrap();
        let opts = FindOptions {
            regex: true,
            ..FindOptions::default()
        };
        let re = search_regex(r",\s*", opts).unwrap();
        replace_all(&dir, &re, ", ", &|p: &Path| p.ends_with("a.txt"));
        assert_eq!(
            std::fs::read_to_string(dir.join("src/a.txt")).unwrap(),
            "a, \nb, \n"
        );
    }

    #[test]
    // Ticket: kit03.
    fn replace_in_files_touches_only_the_given_files() {
        let dir = project();
        std::fs::write(dir.join("src/a.txt"), "run\n").unwrap();
        std::fs::write(dir.join("src/b.txt"), "run\n").unwrap();
        let re = search_regex("run", FindOptions::default()).unwrap();
        let out = replace_all(&dir, &re, "go", &|p: &Path| p.ends_with("a.txt"));
        assert_eq!(out.changed.len(), 1);
        assert_eq!(
            std::fs::read_to_string(dir.join("src/b.txt")).unwrap(),
            "run\n"
        );
    }

    #[test]
    // Ticket: kit04.
    fn a_file_whose_encoding_cannot_hold_the_replacement_is_skipped() {
        let dir = project();
        std::fs::write(dir.join("src/legacy.txt"), b"caf\xE9 run\n").unwrap();
        let re = search_regex("run", FindOptions::default()).unwrap();
        let out = replace_all(&dir, &re, "\u{2192}", &|p: &Path| p.ends_with("legacy.txt"));
        assert_eq!(
            std::fs::read(dir.join("src/legacy.txt")).unwrap(),
            b"caf\xE9 run\n"
        );
        assert!(
            out.skipped.iter().any(|(p, _)| p.ends_with("legacy.txt")),
            "{out:?}"
        );
    }

    #[test]
    // Ticket: kit05.
    fn replace_in_files_reports_an_unreadable_file() {
        let dir = project();
        std::fs::write(dir.join("src/lossy.txt"), [0xFF, 0xFE, 0x00, 0xD8, b'a', 0]).unwrap();
        let re = search_regex("a", FindOptions::default()).unwrap();
        let out = replace_all(&dir, &re, "b", &|p: &Path| p.ends_with("lossy.txt"));
        assert!(
            out.skipped.iter().any(|(p, _)| p.ends_with("lossy.txt")),
            "{out:?}"
        );
    }

    #[test]
    fn replacing_in_files_keeps_each_files_encoding_and_line_ends() {
        let dir = project();
        std::fs::write(dir.join("src/legacy.txt"), b"caf\xE9 run\r\nrun\r\n").unwrap();
        let mut utf16 = vec![0xFF, 0xFE];
        for u in "run it\n".encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        std::fs::write(dir.join("utf16.txt"), &utf16).unwrap();
        std::fs::write(dir.join("src/m.txt"), b"run\r\nrun\nrun\r\n").unwrap();
        let re = search_regex("run", FindOptions::default()).unwrap();
        let mut before = Vec::new();
        let changed = replace_in_files(
            &dir,
            &re,
            "go",
            FindOptions::default(),
            &FileFilter::default(),
            &|p: &Path| !p.ends_with("main.rs"),
            &mut |p, old, new| {
                assert_eq!(std::fs::read(p).unwrap(), old, "not written yet");
                before.push((p.to_path_buf(), new.to_vec()));
            },
        )
        .changed;
        assert_eq!(before.len(), changed.len());
        assert!(
            before
                .iter()
                .all(|(p, new)| std::fs::read(p).unwrap() == *new)
        );
        assert!(
            changed
                .iter()
                .any(|(p, n)| p.ends_with("legacy.txt") && *n == 2),
            "{changed:?}"
        );
        assert!(
            changed.iter().all(|(p, _)| !p.ends_with("main.rs")),
            "skipped (open in an editor)"
        );
        assert_eq!(
            std::fs::read(dir.join("src/legacy.txt")).unwrap(),
            b"caf\xE9 go\r\ngo\r\n"
        );
        let mut want = vec![0xFF, 0xFE];
        for u in "go it\n".encode_utf16() {
            want.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(std::fs::read(dir.join("utf16.txt")).unwrap(), want);
        assert_eq!(
            std::fs::read(dir.join("src/m.txt")).unwrap(),
            b"go\r\ngo\ngo\r\n",
            "mixed line ends stay as they were"
        );
        assert!(
            std::fs::read_to_string(dir.join("src/main.rs"))
                .unwrap()
                .contains("unit1::run()")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replacement_text_expands_captures_and_keeps_case() {
        let o = FindOptions {
            regex: true,
            ..Default::default()
        };
        let re = search_regex(r"(\w+)=(\d)", o).unwrap();
        assert_eq!(
            replace_matches("a=1 b=2", &re, "$2:$1\\n", o),
            ("1:a\n 2:b\n".to_string(), 2)
        );
        let keep = FindOptions {
            preserve_case: true,
            ..Default::default()
        };
        let re = search_regex("foo", keep).unwrap();
        assert_eq!(
            replace_matches("foo Foo FOO", &re, "bar", keep).0,
            "bar Bar BAR"
        );
        // `^` and `$` are line anchors.
        let re = search_regex(
            "^x",
            FindOptions {
                regex: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            replace_matches(
                "x1\nx2 x3",
                &re,
                "y",
                FindOptions {
                    regex: true,
                    ..Default::default()
                }
            ),
            ("y1\ny2 x3".to_string(), 2)
        );
    }

    #[test]
    fn fuzzy_ranking_prefers_tight_matches() {
        let c: Vec<String> = [
            "src/designer/ide.rs",
            "src/designer/inspector.rs",
            "src/app.rs",
            "README.md",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let r = fuzzy_rank("ide", &c, true);
        assert_eq!(r[0].0, 0);
        assert_eq!(r[0].1.len(), 3);
        assert!(fuzzy_rank("zzz", &c, true).is_empty());
        assert_eq!(fuzzy_rank("", &c, true).len(), 4);
    }

    /// The tree as the first version built it (every folder scanned all the files).
    fn reference_tree(root: &Path, files: &[PathBuf]) -> Vec<TreeEntry> {
        fn walk(dir: &Path, depth: usize, out: &mut Vec<TreeEntry>, files: &[PathBuf]) {
            let mut dirs: Vec<PathBuf> = Vec::new();
            let mut here: Vec<PathBuf> = Vec::new();
            for f in files {
                let Ok(rel) = f.strip_prefix(dir) else {
                    continue;
                };
                let mut parts = rel.components();
                let first = parts.next();
                match (first, parts.next()) {
                    (Some(c), Some(_)) => {
                        let d = dir.join(c);
                        if !dirs.contains(&d) {
                            dirs.push(d);
                        }
                    }
                    (Some(_), None) => here.push(f.clone()),
                    _ => {}
                }
            }
            let name = |p: &Path| {
                p.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            };
            dirs.sort_by_key(|d| name(d).to_lowercase());
            here.sort_by_key(|f| name(f).to_lowercase());
            for d in dirs {
                out.push(TreeEntry {
                    name: name(&d),
                    path: d.clone(),
                    depth,
                    is_dir: true,
                });
                walk(&d, depth + 1, out, files);
            }
            for f in here {
                out.push(TreeEntry {
                    name: name(&f),
                    path: f,
                    depth,
                    is_dir: false,
                });
            }
        }
        let mut out = Vec::new();
        walk(root, 0, &mut out, files);
        out
    }

    #[test]
    fn the_tree_matches_the_first_algorithm_on_mixed_case_names() {
        let root = PathBuf::from("/p");
        let mut files: Vec<PathBuf> = [
            "Cargo.toml",
            "README.md",
            "src/main.rs",
            "src/Util/a.rs",
            "src/util/b.rs",
            "src/util/deep/er/c.rs",
            "src/zeta.rs",
            "Src/x.rs",
            "docs/a.md",
            "docs/B.md",
            "docs/b.MD",
            "a/b/c/d/e/f.txt",
            "a/b/g.txt",
            "tests/t1.rs",
        ]
        .iter()
        .map(|f| root.join(f))
        .collect();
        files.sort();
        assert_eq!(tree_of(&root, files.clone()), reference_tree(&root, &files));
        // Unsorted input gives the same rows.
        let mut shuffled = files.clone();
        shuffled.reverse();
        assert_eq!(tree_of(&root, shuffled), reference_tree(&root, &files));
    }

    #[test]
    fn the_top_of_a_ranking_is_the_whole_rankings_top() {
        let names: Vec<String> = (0..6000)
            .map(|i| format!("pkg{:02}/mod{}/src/file_{i}.rs", i % 40, i % 7))
            .collect();
        for q in ["file_12", "pkg07 mod3", "rs", "zzz", "src/f"] {
            let all = fuzzy_rank(q, &names, true);
            let top = fuzzy_rank_top(q, &names, true, 50);
            assert_eq!(top, all.iter().take(50).cloned().collect::<Vec<_>>(), "{q}");
        }
        assert_eq!(fuzzy_rank_top("", &names, true, 3).len(), 3);
    }

    #[test]
    fn a_threaded_search_gives_the_serial_searchs_hits_in_order() {
        let dir = std::env::temp_dir().join(format!("ccl_ws_par_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..80 {
            std::fs::write(
                dir.join(format!("f{i:03}.txt")),
                format!("a\nneedle {i}\nb\nneedle again {i}\n"),
            )
            .unwrap();
        }
        let re = search_regex("needle", FindOptions::default()).unwrap();
        let hits = find_in_files_in(&dir, &re, 1000, &|_| None, &FileFilter::default());
        assert_eq!(hits.len(), 160);
        assert!(
            hits.windows(2)
                .all(|w| (w[0].path.clone(), w[0].line) < (w[1].path.clone(), w[1].line))
        );
        let limited = find_in_files_in(&dir, &re, 7, &|_| None, &FileFilter::default());
        assert_eq!(limited, hits[..7]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_long_line_keeps_a_window_and_columns_count_on() {
        let line = format!("{}needle{}needle", "é".repeat(5000), "x".repeat(10));
        let re = search_regex("needle", FindOptions::default()).unwrap();
        let mut out = Vec::new();
        hits_in_text(Path::new("a"), &line, &re, 10, &mut out);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].column, 5001);
        assert_eq!(out[1].column, 5017);
        assert!(
            out[0].line_text.chars().count() <= PREVIEW_CHARS
                && out[0].line_text.contains("needle")
        );
        let mut short = Vec::new();
        hits_in_text(
            Path::new("a"),
            "ab ab",
            &search_regex("ab", FindOptions::default()).unwrap(),
            10,
            &mut short,
        );
        assert_eq!(
            (
                short[0].column,
                short[1].column,
                short[1].line_text.as_str()
            ),
            (1, 4, "ab ab")
        );
    }

    #[test]
    fn the_threaded_walk_lists_the_files_in_the_serial_walks_order() {
        let dir = std::env::temp_dir().join(format!("ccl_ws_walk_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in [
            "a",
            "a-b",
            "a.b",
            "B",
            "b",
            "src/inner/deep",
            "src/inner-2",
            "target/debug",
            "node_modules/x",
            "z",
        ] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        for f in [
            "a/1.rs",
            "a-b/2.rs",
            "a.b/3.rs",
            "B/4.rs",
            "b/5.rs",
            "a.rs",
            "a-b.rs",
            "src/inner/deep/6.rs",
            "src/inner/7.rs",
            "src/inner-2/8.rs",
            "src/9.rs",
            "target/debug/ignored.rs",
            "node_modules/x/ignored.js",
            "z/10.rs",
            ".hidden",
            ".gitignore",
        ] {
            std::fs::write(dir.join(f), if f == ".gitignore" { "z/\n" } else { "x" }).unwrap();
        }
        assert!(
            has_many_subfolders(&dir),
            "this tree takes the threaded walk"
        );
        let serial: Vec<PathBuf> = walker(&dir)
            .flatten()
            .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
            .map(|e| e.into_path())
            .collect();
        let threaded = project_files(&dir);
        assert_eq!(threaded, serial);
        assert!(
            threaded.len() >= 10
                && !threaded
                    .iter()
                    .any(|p| p.to_string_lossy().contains("ignored")
                        || p.to_string_lossy().contains("/z/"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
