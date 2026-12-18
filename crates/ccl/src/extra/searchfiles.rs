//! `SearchFiles` (`TJvSearchFiles`): finds files and folders by mask
//! under a folder, with `OnFindFile` / `OnFindDirectory` per match.

use std::path::{Path, PathBuf};

use crate::app::App;
use crate::component::{Component, ComponentBase};
use crate::event::Event;
use crate::strings::Strings;
use crate::types::*;

crate::ccl_enum! {
    /// `SearchType`: what is reported.
    #[derive(Default)]
    pub enum SearchType {
        #[default]
        FilesOnly => "stFilesOnly",
        DirsOnly => "stDirsOnly",
        FilesAndDirs => "stFilesAndDirs",
    }
}

crate::ccl_enum! {
    /// `Options`.
    pub enum SearchOption {
        /// Descend into sub-folders (`doIncludeSubDirs`).
        IncludeSubDirs => "soIncludeSubDirs",
        /// Leave hidden files and folders (dot names, the hidden attribute)
        /// out.
        SkipHidden => "soSkipHidden",
        /// Fill `Files` / `Directories` (`soOwnerData` off).
        StoreResults => "soStoreResults",
        /// Match the masks case-sensitively.
        CaseSensitive => "soCaseSensitive",
    }
}
pub type SearchOptions = EnumSet<SearchOption>;

/// `OnFindFile` / `OnFindDirectory`: the path found; set `abort` to stop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FoundArgs {
    pub path: String,
    pub abort: bool,
}

/// `SearchFiles`.
#[derive(Debug)]
pub struct SearchFiles {
    pub(crate) base: ComponentBase,
    /// `RootDirectory`: where the search starts.
    pub root_directory: String,
    /// `FileMask`: `*.txt;*.md` (empty: everything).
    pub file_mask: String,
    pub search_type: SearchType,
    pub options: SearchOptions,
    /// `MaxFiles`: stop after this many matches (0: no limit).
    pub max_files: u32,
    files: Strings,
    directories: Strings,
    aborted: bool,
    pub on_find_file: Event<FoundArgs>,
    pub on_find_directory: Event<FoundArgs>,
    pub on_begin_scan_dir: Event<FoundArgs>,
    pub on_progress: Event<()>,
}

impl Default for SearchFiles {
    fn default() -> Self {
        SearchFiles {
            base: ComponentBase::default(),
            root_directory: String::new(),
            file_mask: "*".into(),
            search_type: SearchType::FilesOnly,
            options: SearchOptions::of(&[SearchOption::IncludeSubDirs, SearchOption::StoreResults]),
            max_files: 0,
            files: Strings::new(),
            directories: Strings::new(),
            aborted: false,
            on_find_file: Event::new(),
            on_find_directory: Event::new(),
            on_begin_scan_dir: Event::new(),
            on_progress: Event::new(),
        }
    }
}

/// Whether `name` matches the wildcard `mask` (`*`, `?`).
pub fn match_mask(name: &str, mask: &str, case_sensitive: bool) -> bool {
    let fold = |s: &str| {
        if case_sensitive {
            s.chars().collect::<Vec<_>>()
        } else {
            s.chars().flat_map(char::to_lowercase).collect()
        }
    };
    let (n, m) = (fold(name), fold(mask));
    // Iterative wildcard match with backtracking to the last `*`.
    let (mut i, mut j, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while i < n.len() {
        if j < m.len() && (m[j] == '?' || m[j] == n[i]) {
            i += 1;
            j += 1;
        } else if j < m.len() && m[j] == '*' {
            star = Some(j);
            mark = i;
            j += 1;
        } else if let Some(s) = star {
            j = s + 1;
            mark += 1;
            i = mark;
        } else {
            return false;
        }
    }
    while j < m.len() && m[j] == '*' {
        j += 1;
    }
    j == m.len()
}

/// Whether `name` matches any of the `;`-separated masks (`*.*` matches
/// names without a dot too, as on Windows).
pub fn match_masks(name: &str, masks: &str, case_sensitive: bool) -> bool {
    let masks: Vec<&str> = masks
        .split(';')
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .collect();
    masks.is_empty()
        || masks
            .iter()
            .any(|m| *m == "*.*" || match_mask(name, m, case_sensitive))
}

fn is_hidden(p: &Path) -> bool {
    let dot_hidden = p
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with('.'));
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        dot_hidden || std::fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & 0x2 != 0)
    }
    #[cfg(not(windows))]
    {
        dot_hidden
    }
}

impl SearchFiles {
    /// `Files`: the files found by the last `search` (`soStoreResults`).
    pub fn files(&self) -> &Strings {
        &self.files
    }
    /// `Directories`: the folders found.
    pub fn directories(&self) -> &Strings {
        &self.directories
    }
    /// `Aborted`: the last search was stopped by a handler.
    pub fn aborted(&self) -> bool {
        self.aborted
    }
    /// `Abort`: stops a running search (from a handler).
    pub fn abort(&mut self) {
        self.aborted = true;
    }
    /// `Search`: walks `RootDirectory`; `false` when aborted.
    pub fn search(&mut self, app: &mut App) -> bool {
        self.files.clear();
        self.directories.clear();
        self.aborted = false;
        let root = if self.root_directory.is_empty() {
            PathBuf::from(".")
        } else {
            PathBuf::from(&self.root_directory)
        };
        let mut found = 0u32;
        self.walk(app, &root, &mut found);
        !self.aborted
    }

    fn walk(&mut self, app: &mut App, dir: &Path, found: &mut u32) {
        let mut a = FoundArgs {
            path: dir.to_string_lossy().into_owned(),
            abort: false,
        };
        crate::fire!(self.on_begin_scan_dir, app, self, &mut a);
        if a.abort {
            self.aborted = true;
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<(PathBuf, bool)> = rd
            .filter_map(|e| e.ok())
            .map(|e| {
                let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
                (e.path(), is_dir)
            })
            .collect();
        entries.sort();
        let case = self.options.contains(SearchOption::CaseSensitive);
        let store = self.options.contains(SearchOption::StoreResults);
        let mut subdirs = Vec::new();
        for (p, is_dir) in entries {
            if self.aborted || (self.max_files > 0 && *found >= self.max_files) {
                return;
            }
            if self.options.contains(SearchOption::SkipHidden) && is_hidden(&p) {
                continue;
            }
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let text = p.to_string_lossy().into_owned();
            if is_dir {
                subdirs.push(p.clone());
                if self.search_type != SearchType::FilesOnly
                    && match_masks(&name, &self.file_mask, case)
                {
                    *found += 1;
                    if store {
                        self.directories.add(text.clone());
                    }
                    let mut a = FoundArgs {
                        path: text,
                        abort: false,
                    };
                    crate::fire!(self.on_find_directory, app, self, &mut a);
                    self.aborted |= a.abort;
                }
            } else if self.search_type != SearchType::DirsOnly
                && match_masks(&name, &self.file_mask, case)
            {
                *found += 1;
                if store {
                    self.files.add(text.clone());
                }
                let mut a = FoundArgs {
                    path: text,
                    abort: false,
                };
                crate::fire!(self.on_find_file, app, self, &mut a);
                self.aborted |= a.abort;
            }
        }
        crate::fire!(self.on_progress, app, self, &mut ());
        if self.options.contains(SearchOption::IncludeSubDirs) {
            for d in subdirs {
                if self.aborted {
                    return;
                }
                self.walk(app, &d, found);
            }
        }
    }
}

crate::impl_component!(SearchFiles, class = "SearchFiles", base = base);
impl Component for SearchFiles {}
crate::published! {
    impl SearchFiles {
        @base base;
        #[meta(editor = "folder")] RootDirectory: Str { get(s) s.root_directory.clone(); set(s, v) s.root_directory = v; }
        FileMask: Str { get(s) s.file_mask.clone(); set(s, v) s.file_mask = v; }
        SearchType: Ident { get(s) s.search_type; set(s, v) s.search_type = v; }
        Options: Set { get(s) s.options; set(s, v) s.options = v; }
        MaxFiles: Int { get(s) s.max_files; set(s, v) s.max_files = v; }
        OnFindFile: Event (on_find_file);
        OnFindDirectory: Event (on_find_directory);
        OnBeginScanDir: Event (on_begin_scan_dir);
        OnProgress: Event (on_progress);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_masks_match_by_case_option_and_in_lists() {
        assert!(match_mask("Readme.TXT", "*.txt", false));
        assert!(!match_mask("Readme.TXT", "*.txt", true));
        assert!(match_mask("a1b", "a?b", false));
        assert!(match_mask("abcbc", "*bc", false));
        assert!(!match_mask("abc", "*d", false));
        assert!(match_masks("x.rs", "*.txt; *.rs", false));
        assert!(match_masks("Makefile", "*.*", false));
        assert!(match_masks("anything", "", false));
    }
}
