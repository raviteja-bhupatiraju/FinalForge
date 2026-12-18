//! The file dialogs of the terminal: the folder's entries (folders first, filtered), a name field below and the
//! filter of the dialog (folders are chosen in `folderpicker.rs`).  A folder opens with Enter or a double click; Backspace in an empty field goes up.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::canvas::FrameStyle;
use super::cell::*;
use super::host::MouseKind;
use super::theme;
use super::ui::{Overlay, Pal, draw_window, fill, put_str, shadow};
use crate::types::*;
use crate::widgetset::FileDialogParams;

struct Entry {
    name: String,
    dir: bool,
    kind: crate::filekind::FileKind,
}

/// `Rust (*.rs)|*.rs|All|*.*` as (caption, patterns).
fn parse_filters(filter: &str) -> Vec<(String, Vec<String>)> {
    let parts: Vec<&str> = filter.split('|').collect();
    parts
        .chunks(2)
        .filter(|c| c.len() == 2)
        .map(|c| {
            (
                c[0].to_string(),
                c[1].split(';').map(|p| p.trim().to_lowercase()).collect(),
            )
        })
        .collect()
}

fn matches(patterns: &[String], name: &str) -> bool {
    let name = name.to_lowercase();
    patterns.iter().any(|p| match p.strip_prefix('*') {
        Some("") | Some(".*") => true,
        Some(tail) => name.ends_with(tail),
        None => *p == name,
    })
}

/// The entries of `dir` (`..` first when there is a parent), folders before files, hidden names left out.
fn read_entries(dir: &Path, patterns: Option<&[String]>) -> Vec<Entry> {
    let mut all: Vec<Entry> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let dir = e.path().is_dir();
            let shown =
                !name.starts_with('.') && (dir || patterns.is_none_or(|p| matches(p, &name)));
            let link = e.file_type().is_ok_and(|t| t.is_symlink());
            let kind = if link {
                crate::filekind::FileKind::Symlink
            } else {
                crate::filekind::kind_of(&name, dir, false)
            };
            shown.then_some(Entry { name, dir, kind })
        })
        .collect();
    all.sort_by_cached_key(|e| (!e.dir, e.name.to_lowercase()));
    if dir.parent().is_some() {
        all.insert(
            0,
            Entry {
                name: "..".into(),
                dir: true,
                kind: crate::filekind::FileKind::Folder,
            },
        );
    }
    all
}

pub struct FileBrowser {
    title: String,
    dir: PathBuf,
    entries: Vec<Entry>,
    sel: usize,
    top: usize,
    name: Vec<char>,
    pos: usize,
    filters: Vec<(String, Vec<String>)>,
    filter: usize,
    multi: bool,
    save: bool,
    must_exist: bool,
    message: String,
    done: bool,
    result: Vec<String>,
    screen: (i32, i32),
    style: FrameStyle,
    last_click: Option<(usize, Instant)>,
    /// The name field holds what the selection put there (moving on replaces it).
    from_list: bool,
}

impl FileBrowser {
    pub fn new(p: &FileDialogParams, screen: (i32, i32), style: FrameStyle) -> FileBrowser {
        let given = Path::new(&p.file_name);
        let (dir, name) = if given.is_absolute() || given.components().count() > 1 {
            (
                given.parent().map(Path::to_path_buf),
                given.file_name().map(|n| n.to_string_lossy().into_owned()),
            )
        } else {
            (None, Some(p.file_name.clone()))
        };
        let dir = [
            dir,
            Some(PathBuf::from(&p.initial_dir)),
            std::env::current_dir().ok(),
        ]
        .into_iter()
        .flatten()
        .find(|d| d.is_dir())
        .unwrap_or_else(|| PathBuf::from("."));
        let title = if !p.title.is_empty() {
            p.title.clone()
        } else if p.save {
            "Save".into()
        } else {
            "Open".into()
        };
        let name: Vec<char> = name.unwrap_or_default().chars().collect();
        let mut b = FileBrowser {
            title,
            dir,
            entries: Vec::new(),
            sel: 0,
            top: 0,
            pos: name.len(),
            name,
            filters: parse_filters(&p.filter),
            filter: (p.filter_index - 1).max(0) as usize,
            multi: p.multi_select,
            save: p.save,
            must_exist: p.must_exist,
            message: String::new(),
            done: false,
            result: Vec::new(),
            screen,
            style,
            last_click: None,
            from_list: false,
        };
        b.refresh(None);
        b
    }

    pub fn result(&self) -> Option<Vec<String>> {
        (!self.result.is_empty()).then(|| self.result.clone())
    }

    fn patterns(&self) -> Option<&[String]> {
        self.filters.get(self.filter).map(|f| f.1.as_slice())
    }

    /// Reads the folder again; the selection goes to `select` (the folder just left) when it is there.
    fn refresh(&mut self, select: Option<&str>) {
        self.entries = read_entries(&self.dir, self.patterns());
        self.sel = select
            .and_then(|s| self.entries.iter().position(|e| e.name == s))
            .unwrap_or(0);
        self.top = 0;
        self.scroll_to_selection();
    }

    fn enter(&mut self, name: &str) {
        let left = (name == "..")
            .then(|| {
                self.dir
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .flatten();
        self.dir = if name == ".." {
            self.dir
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.dir.clone())
        } else {
            self.dir.join(name)
        };
        self.message.clear();
        self.refresh(left.as_deref());
    }

    fn rows(&self) -> usize {
        (self.dims().3 - 6).max(1) as usize
    }

    fn scroll_to_selection(&mut self) {
        let rows = self.rows();
        if self.sel < self.top {
            self.top = self.sel;
        } else if self.sel >= self.top + rows {
            self.top = self.sel + 1 - rows;
        }
    }

    fn select(&mut self, i: usize) {
        self.sel = i.min(self.entries.len().saturating_sub(1));
        self.scroll_to_selection();
        // (A file's name goes to the field.)
        if let Some(e) = self.entries.get(self.sel).filter(|e| !e.dir && !self.multi) {
            self.name = e.name.chars().collect();
            self.pos = self.name.len();
            self.from_list = true;
        } else if self.from_list {
            self.name.clear();
            self.pos = 0;
            self.from_list = false;
        }
    }

    fn typed(&self) -> String {
        self.name.iter().collect::<String>().trim().to_string()
    }

    fn resolve(&self, name: &str) -> PathBuf {
        let p = Path::new(name);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.dir.join(p)
        }
    }

    fn accept(&mut self, paths: Vec<PathBuf>) {
        if !self.save
            && self.must_exist
            && let Some(p) = paths.iter().find(|p| !p.exists())
        {
            self.message = format!(
                "{} does not exist.",
                p.file_name().unwrap_or_default().to_string_lossy()
            );
            return;
        }
        self.result = paths
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        self.done = true;
    }

    fn activate(&mut self) {
        let typed = self.typed();
        if typed.is_empty() {
            match self.entries.get(self.sel) {
                Some(e) if e.dir => {
                    let name = e.name.clone();
                    self.enter(&name);
                }
                Some(e) => {
                    let p = self.dir.join(&e.name);
                    self.accept(vec![p]);
                }
                None => {}
            }
            return;
        }
        let paths: Vec<PathBuf> = if self.multi {
            typed
                .split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| self.resolve(s))
                .collect()
        } else {
            vec![self.resolve(&typed)]
        };
        match paths.as_slice() {
            [one] if one.is_dir() => {
                self.dir = one.canonicalize().unwrap_or_else(|_| one.clone());
                self.name.clear();
                self.pos = 0;
                self.refresh(None);
            }
            _ => self.accept(paths),
        }
    }

    /// Tab: completes the name from the entries.
    fn tab(&mut self) {
        let typed = self.typed();
        let hits: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| e.name != ".." && e.name.to_lowercase().starts_with(&typed.to_lowercase()))
            .collect();
        let common = hits.iter().map(|e| e.name.as_str()).reduce(|a, b| {
            &a[..a
                .chars()
                .zip(b.chars())
                .take_while(|(x, y)| x == y)
                .map(|(c, _)| c.len_utf8())
                .sum()]
        });
        if let Some(c) = common.filter(|c| c.chars().count() > typed.chars().count()) {
            self.name = c.chars().collect();
            self.pos = self.name.len();
        }
        if hits.len() == 1 && hits[0].dir {
            let name = hits[0].name.clone();
            self.enter(&name);
            self.name.clear();
            self.pos = 0;
        }
    }

    fn dims(&self) -> (i32, i32, i32, i32) {
        let w = (self.screen.0 - 8).clamp(30, 90);
        let h = (self.screen.1 - 4).clamp(11, 30);
        ((self.screen.0 - w) / 2, (self.screen.1 - h) / 2, w, h)
    }
}

impl Overlay for FileBrowser {
    fn set_screen(&mut self, size: (i32, i32)) {
        self.screen = size;
        self.scroll_to_selection();
    }

    fn paint(&mut self, g: &mut Grid) {
        let pal = Pal::get();
        let (col, row, w, h) = self.dims();
        let inner = w - 4;
        shadow(g, col, row, w, h);
        draw_window(g, col, row, w, h, &self.title, true, false, self.style);
        let path = self.dir.to_string_lossy();
        let skip = path.chars().count().saturating_sub(inner as usize - 1);
        let path: String = if skip > 0 {
            format!("…{}", path.chars().skip(skip + 1).collect::<String>())
        } else {
            path.into_owned()
        };
        put_str(g, col + 2, row + 1, &path, pal.gray, 0, inner);
        let rows = self.rows();
        for i in 0..rows {
            let (r, at) = (row + 2 + i as i32, self.top + i);
            let Some(e) = self.entries.get(at) else { break };
            let (fg, bg) = if at == self.sel {
                (pal.sel_fg, pal.sel_bg)
            } else {
                (pal.text, pal.face)
            };
            fill(g, col + 2, r, inner, 1, fg, bg);
            let label = if e.dir && e.name != ".." {
                format!("{}/", e.name)
            } else {
                e.name.clone()
            };
            put_str(g, col + 3, r, &e.kind.glyph().to_string(), fg, 0, 1);
            put_str(
                g,
                col + 5,
                r,
                &label,
                fg,
                if e.dir { attr::BOLD } else { 0 },
                inner - 5,
            );
        }
        if self.entries.len() > rows {
            let (n, r0) = (self.entries.len(), row + 2);
            let thumb = (rows * rows / n).max(1);
            let at = self.top * (rows - thumb) / (n - rows).max(1);
            for i in 0..rows {
                let on = i >= at && i < at + thumb;
                g.put(
                    col + w - 2,
                    r0 + i as i32,
                    if on { '█' } else { '│' },
                    if on { pal.sel_bg } else { pal.gray },
                    0,
                );
            }
        }
        let filter = self
            .filters
            .get(self.filter)
            .map(|f| format!("Filter: {}   F2 next", f.0))
            .unwrap_or_default();
        put_str(
            g,
            col + 2,
            row + 2 + rows as i32,
            &filter,
            pal.gray,
            0,
            inner,
        );
        let label = "Name: ";
        let lr = row + 3 + rows as i32;
        put_str(g, col + 2, lr, label, pal.text, 0, inner);
        let fx = col + 2 + label.len() as i32;
        let field = if theme::textual() {
            theme::tx().surface
        } else {
            pal.face
                .mix(Rgb(0, 0, 0), if pal.face.lum() > 128 { 0.07 } else { 0.35 })
        };
        fill(g, fx, lr, col + w - 2 - fx, 1, pal.text, field);
        let room = (col + w - 3 - fx).max(1) as usize;
        let start = self.pos.saturating_sub(room);
        put_str(
            g,
            fx,
            lr,
            &self.name.iter().skip(start).take(room).collect::<String>(),
            pal.text,
            0,
            room as i32,
        );
        if let Some(c) = g.get_mut(fx + (self.pos - start) as i32, lr) {
            std::mem::swap(&mut c.fg, &mut c.bg);
        }
        let hint = if !self.message.is_empty() {
            self.message.clone()
        } else {
            "Enter open   Tab complete   Esc cancel".into()
        };
        put_str(
            g,
            col + 2,
            lr + 1,
            &hint,
            if self.message.is_empty() {
                pal.gray
            } else {
                pal.text
            },
            0,
            inner,
        );
    }

    fn key(&mut self, key: VirtualKey, shift: ShiftState, ch: Option<char>) {
        self.message.clear();
        let page = self.rows();
        match key {
            VirtualKey::RETURN => self.activate(),
            VirtualKey::ESCAPE => self.done = true,
            VirtualKey::TAB => self.tab(),
            k if k == VirtualKey(VirtualKey::F1.0 + 1) && !self.filters.is_empty() => {
                self.filter = (self.filter + 1) % self.filters.len();
                self.refresh(None);
            }
            VirtualKey::UP => self.select(self.sel.saturating_sub(1)),
            VirtualKey::DOWN => self.select(self.sel + 1),
            VirtualKey::PRIOR => self.select(self.sel.saturating_sub(page)),
            VirtualKey::NEXT => self.select(self.sel + page),
            VirtualKey::LEFT => self.pos = self.pos.saturating_sub(1),
            VirtualKey::RIGHT => self.pos = (self.pos + 1).min(self.name.len()),
            VirtualKey::HOME => self.pos = 0,
            VirtualKey::END => self.pos = self.name.len(),
            VirtualKey::BACK if self.name.is_empty() => self.enter(".."),
            VirtualKey::BACK => {
                self.from_list = false;
                if self.pos > 0 {
                    self.name.remove(self.pos - 1);
                    self.pos -= 1;
                }
            }
            VirtualKey::DELETE => {
                if self.pos < self.name.len() {
                    self.name.remove(self.pos);
                }
            }
            _ => {
                if let Some(c) = ch.filter(|c| {
                    !c.is_control()
                        && !shift.contains(ShiftKey::Ctrl)
                        && !shift.contains(ShiftKey::Alt)
                }) {
                    self.from_list = false;
                    self.name.insert(self.pos, c);
                    self.pos += 1;
                }
            }
        }
    }

    fn mouse(&mut self, kind: MouseKind, col: i32, row: i32) {
        let (c0, r0, w, _) = self.dims();
        match kind {
            MouseKind::Down(MouseButton::Left)
                if col > c0
                    && col < c0 + w - 1
                    && row >= r0 + 2
                    && row < r0 + 2 + self.rows() as i32 =>
            {
                let at = self.top + (row - r0 - 2) as usize;
                if at >= self.entries.len() {
                    return;
                }
                let again = self
                    .last_click
                    .is_some_and(|(i, t)| i == at && t.elapsed() < Duration::from_millis(500));
                self.last_click = Some((at, Instant::now()));
                self.select(at);
                if again {
                    self.name.clear();
                    self.pos = 0;
                    let name = self.entries[at].name.clone();
                    if self.entries[at].dir {
                        self.enter(&name);
                    } else {
                        self.accept(vec![self.dir.join(name)]);
                    }
                }
            }
            MouseKind::Wheel { dy, .. } => {
                let max = self.entries.len().saturating_sub(self.rows());
                self.top = (self.top as i32 - dy.signum() * 3).clamp(0, max as i32) as usize;
            }
            _ => {}
        }
    }

    fn finished(&self) -> bool {
        self.done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `a.rs`, `b.txt` and a folder `sub` with `c.rs`, in a fresh temp folder.
    fn tree(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fb_{}_{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        for f in ["a.rs", "b.txt", "sub/c.rs"] {
            std::fs::write(d.join(f), "").unwrap();
        }
        d
    }

    fn browser(d: &Path) -> FileBrowser {
        let p = FileDialogParams {
            initial_dir: d.to_string_lossy().into_owned(),
            filter: "Rust (*.rs)|*.rs|All|*.*".into(),
            filter_index: 1,
            ..FileDialogParams::default()
        };
        FileBrowser::new(&p, (100, 30), FrameStyle::Light)
    }

    fn screen(b: &mut FileBrowser) -> String {
        let mut g = Grid::new(100, 30, Cell::blank(Rgb(255, 255, 255), Rgb(0, 0, 0)));
        b.paint(&mut g);
        g.text()
    }

    fn keys(b: &mut FileBrowser, text: &str) {
        text.chars()
            .for_each(|c| b.key(VirtualKey(0), ShiftState::empty(), Some(c)));
    }

    fn press(b: &mut FileBrowser, k: VirtualKey) {
        b.key(k, ShiftState::empty(), None);
    }

    #[test]
    fn lists_folders_first_and_applies_the_filter() {
        let d = tree("list");
        let mut b = browser(&d);
        let s = screen(&mut b);
        assert!(
            s.contains("sub/") && s.contains("a.rs") && !s.contains("b.txt"),
            "{s}"
        );
        assert!(s.find("sub/") < s.find("a.rs"), "{s}");
        press(&mut b, VirtualKey(VirtualKey::F1.0 + 1));
        assert!(screen(&mut b).contains("b.txt"));
    }

    #[test]
    fn rows_show_the_symbol_of_their_kind() {
        use crate::filekind::FileKind::{Folder, Rust};
        let d = tree("kinds");
        let s = screen(&mut browser(&d));
        let row = |name: &str| {
            s.lines()
                .find(|l| l.contains(name))
                .unwrap_or_default()
                .to_string()
        };
        assert!(
            row("sub/").contains(&format!("{} sub/", Folder.glyph())),
            "{s}"
        );
        assert!(
            row("a.rs").contains(&format!("{} a.rs", Rust.glyph())),
            "{s}"
        );
    }

    #[test]
    fn enter_opens_folders_and_picks_files() {
        let d = tree("pick");
        let mut b = browser(&d);
        press(&mut b, VirtualKey::DOWN);
        press(&mut b, VirtualKey::RETURN);
        assert!(screen(&mut b).contains("c.rs"), "inside sub");
        press(&mut b, VirtualKey::BACK);
        assert!(screen(&mut b).contains("a.rs"), "back up");
        press(&mut b, VirtualKey::DOWN);
        press(&mut b, VirtualKey::DOWN);
        assert_eq!(b.typed(), "a.rs");
        press(&mut b, VirtualKey::RETURN);
        assert!(b.finished());
        assert_eq!(
            b.result(),
            Some(vec![d.join("a.rs").to_string_lossy().into_owned()])
        );
    }

    #[test]
    fn moving_off_a_file_to_a_folder_clears_the_name_the_list_put_there() {
        let d = tree("clear");
        let mut b = browser(&d);
        (0..2).for_each(|_| press(&mut b, VirtualKey::DOWN));
        assert_eq!(b.typed(), "a.rs");
        press(&mut b, VirtualKey::UP);
        assert_eq!(b.typed(), "");
        press(&mut b, VirtualKey::RETURN);
        assert!(
            !b.finished() && screen(&mut b).contains("c.rs"),
            "Enter opens the folder"
        );
    }

    #[test]
    fn typed_names_resolve_in_the_folder_and_must_exist_holds() {
        let d = tree("typed");
        let mut b = browser(&d);
        b.must_exist = true;
        keys(&mut b, "nope.rs");
        press(&mut b, VirtualKey::RETURN);
        assert!(!b.finished(), "a missing file does not finish the dialog");
        assert!(b.message.contains("does not exist"), "{:?}", b.message);
        (0..7).for_each(|_| press(&mut b, VirtualKey::BACK));
        keys(&mut b, "b.txt");
        press(&mut b, VirtualKey::RETURN);
        assert_eq!(
            b.result(),
            Some(vec![d.join("b.txt").to_string_lossy().into_owned()])
        );
    }

    #[test]
    fn tab_completes_and_double_click_opens() {
        let d = tree("tab");
        let mut b = browser(&d);
        keys(&mut b, "s");
        press(&mut b, VirtualKey::TAB);
        assert!(
            screen(&mut b).contains("c.rs"),
            "a single folder match is opened"
        );
        let mut b = browser(&d);
        let (c0, r0, ..) = b.dims();
        b.mouse(MouseKind::Down(MouseButton::Left), c0 + 5, r0 + 4);
        b.mouse(MouseKind::Down(MouseButton::Left), c0 + 5, r0 + 4);
        assert_eq!(
            b.result(),
            Some(vec![d.join("a.rs").to_string_lossy().into_owned()])
        );
    }
}
