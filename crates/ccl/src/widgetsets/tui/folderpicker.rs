//! The folder chooser of the terminal: a path entry line (type or paste a path; Tab completes), the favorites and
//! the recent folders at the left, the folders of the entry's folder at the right.  All behavior is the shared
//! [`FolderPickerModel`]; this paints it and maps keys and clicks to its actions.

use std::time::{Duration, Instant};

use super::canvas::FrameStyle;
use super::cell::*;
use super::host::MouseKind;
use super::theme;
use super::ui::{Overlay, Pal, draw_window, fill, put_str, shadow};
use crate::folder_picker::{Action, Focus, FolderDialogParams, FolderPickerModel, Outcome, Row, t};
use crate::types::*;

pub struct FolderPicker {
    title: String,
    model: FolderPickerModel,
    favorites: Vec<Row>,
    recents: Vec<Row>,
    folders: Vec<String>,
    done: bool,
    result: Option<String>,
    screen: (i32, i32),
    style: FrameStyle,
    last_click: Option<(Focus, usize, Instant)>,
}

/// Where the parts are.
struct Layout {
    col: i32,
    row: i32,
    w: i32,
    h: i32,
    /// The left column's width and the first row of the panes.
    left: i32,
    top: i32,
    /// Rows of the panes (below their headers).
    fav_rows: i32,
    rec_rows: i32,
    list_rows: i32,
}

impl FolderPicker {
    pub fn new(params: &FolderDialogParams, screen: (i32, i32), style: FrameStyle) -> FolderPicker {
        FolderPicker::with_model(
            &params.title,
            FolderPickerModel::open(params),
            screen,
            style,
        )
    }

    pub fn with_model(
        title: &str,
        model: FolderPickerModel,
        screen: (i32, i32),
        style: FrameStyle,
    ) -> FolderPicker {
        let mut p = FolderPicker {
            title: if title.is_empty() {
                crate::folder_picker::t("Select folder")
            } else {
                title.into()
            },
            model,
            favorites: Vec::new(),
            recents: Vec::new(),
            folders: Vec::new(),
            done: false,
            result: None,
            screen,
            style,
            last_click: None,
        };
        p.refresh();
        p
    }

    pub fn result(&self) -> Option<Vec<String>> {
        self.result.clone().map(|r| vec![r])
    }

    fn refresh(&mut self) {
        self.model.clamp();
        self.favorites = self.model.favorites();
        self.recents = self.model.recents();
        self.folders = self.model.folders();
    }

    fn apply(&mut self, action: Action) {
        if let Outcome::Chosen(path) = self.model.apply(action) {
            self.result = Some(path);
            self.done = true;
        }
        self.refresh();
    }

    fn layout(&self) -> Layout {
        let w = (self.screen.0 - 8).clamp(40, 100);
        let h = (self.screen.1 - 4).clamp(14, 32);
        let body = h - 6;
        let fav = (body / 2).max(2);
        Layout {
            col: (self.screen.0 - w) / 2,
            row: (self.screen.1 - h) / 2,
            w,
            h,
            left: ((w - 4) / 3).clamp(16, 28),
            top: (self.screen.1 - h) / 2 + 4,
            fav_rows: fav - 1,
            rec_rows: body - fav - 1,
            list_rows: body - 1,
        }
    }
}

/// The first row of a list of `rows` visible rows that keeps `sel` in view.
fn first_row(sel: usize, rows: i32) -> usize {
    (sel + 1).saturating_sub(rows.max(1) as usize)
}

#[allow(clippy::too_many_arguments)]
fn line(g: &mut Grid, x: i32, y: i32, w: i32, text: &str, selected: bool, dim: bool, bold: bool) {
    let pal = Pal::get();
    let (fg, bg) = if selected {
        (pal.sel_fg, pal.sel_bg)
    } else if dim {
        (pal.gray, pal.face)
    } else {
        (pal.text, pal.face)
    };
    fill(g, x, y, w, 1, fg, bg);
    put_str(
        g,
        x + 1,
        y,
        text,
        fg,
        if bold { attr::BOLD } else { 0 },
        w - 1,
    );
}

/// `path` cut at the front to `max` cells.
fn tail(path: &str, max: usize) -> String {
    let n = path.chars().count();
    if n <= max {
        path.to_string()
    } else {
        format!("…{}", path.chars().skip(n + 1 - max).collect::<String>())
    }
}

impl Overlay for FolderPicker {
    fn set_screen(&mut self, size: (i32, i32)) {
        self.screen = size;
    }

    fn paint(&mut self, g: &mut Grid) {
        let pal = Pal::get();
        let l = self.layout();
        let (x0, iw) = (l.col + 2, l.w - 4);
        shadow(g, l.col, l.row, l.w, l.h);
        draw_window(
            g,
            l.col,
            l.row,
            l.w,
            l.h,
            &self.title,
            true,
            false,
            self.style,
        );
        // The path entry.
        let focus = self.model.focus();
        put_str(g, x0, l.row + 1, &t("Path:"), pal.text, attr::BOLD, 5);
        let fx = x0 + 6;
        let field = if theme::textual() {
            theme::tx().surface
        } else {
            pal.face
                .mix(Rgb(0, 0, 0), if pal.face.lum() > 128 { 0.07 } else { 0.35 })
        };
        fill(g, fx, l.row + 1, x0 + iw - fx, 1, pal.text, field);
        let room = (x0 + iw - fx - 2).max(1) as usize;
        let shown = tail(self.model.entry(), room);
        put_str(g, fx, l.row + 1, &shown, pal.text, 0, room as i32);
        if focus == Focus::Path
            && let Some(c) = g.get_mut(fx + shown.chars().count() as i32, l.row + 1)
        {
            std::mem::swap(&mut c.fg, &mut c.bg);
        }
        // What the entry holds.
        let status = self.model.status();
        let bad = matches!(
            self.model.validation(),
            crate::folder_picker::Validation::Missing | crate::folder_picker::Validation::NotFolder
        );
        put_str(
            g,
            x0,
            l.row + 2,
            &status,
            if bad { pal.text } else { pal.gray },
            if bad { attr::BOLD } else { 0 },
            iw,
        );
        // The panes: favorites and recents at the left, the folders at the right.
        let sx = x0 + l.left;
        for y in l.top - 1..l.top + l.fav_rows + l.rec_rows + 2 {
            g.put(sx, y, '│', pal.gray, 0);
        }
        let header = |g: &mut Grid, x, y, w, text: &str, on: bool| {
            put_str(
                g,
                x,
                y,
                text,
                if on { pal.text } else { pal.gray },
                attr::BOLD,
                w,
            );
        };
        header(
            g,
            x0,
            l.top - 1,
            l.left,
            &format!("{}  ^F", t("Favorites")),
            focus == Focus::Favorites,
        );
        let fav_top = first_row(self.model.favorite_sel, l.fav_rows);
        for i in 0..l.fav_rows as usize {
            let Some(r) = self.favorites.get(fav_top + i) else {
                break;
            };
            let label = format!("{}{}", if r.pinned { "* " } else { "" }, r.label);
            let on = focus == Focus::Favorites && fav_top + i == self.model.favorite_sel;
            line(
                g,
                x0,
                l.top + i as i32,
                l.left,
                &label,
                on,
                !r.exists,
                r.pinned,
            );
        }
        let ry = l.top + l.fav_rows;
        header(
            g,
            x0,
            ry,
            l.left,
            &format!("{}  ^R", t("Recent")),
            focus == Focus::Recent,
        );
        let rec_top = first_row(self.model.recent_sel, l.rec_rows);
        for i in 0..l.rec_rows as usize {
            let Some(r) = self.recents.get(rec_top + i) else {
                break;
            };
            let on = focus == Focus::Recent && rec_top + i == self.model.recent_sel;
            let label = tail(&r.label, (l.left - 2) as usize);
            line(
                g,
                x0,
                ry + 1 + i as i32,
                l.left,
                &label,
                on,
                !r.exists,
                false,
            );
        }
        let mx = sx + 1;
        let mw = x0 + iw - mx;
        header(
            g,
            mx,
            l.top - 1,
            mw,
            &format!("{}  ^L", t("Folders")),
            focus == Focus::Path,
        );
        let sel = self.model.list_highlight();
        let list_top = sel.map_or(0, |s| first_row(s, l.list_rows));
        for i in 0..l.list_rows as usize {
            let Some(name) = self.folders.get(list_top + i) else {
                break;
            };
            let on = sel == Some(list_top + i);
            let label = if name == ".." {
                "../".to_string()
            } else {
                format!("{name}/")
            };
            line(g, mx, l.top + i as i32, mw, &label, on, false, name != "..");
        }
        if self.folders.is_empty() {
            put_str(
                g,
                mx + 1,
                l.top,
                &format!("({})", t("no folders")),
                pal.gray,
                0,
                mw - 1,
            );
        }
        let hint = match focus {
            Focus::Path => t("Enter choose  Tab complete  Alt+Up parent  Ctrl+D pin  Esc cancel"),
            Focus::Favorites => t("Enter go  Ctrl+D pin/unpin  Ctrl+L path  Esc cancel"),
            Focus::Recent => t("Enter choose  Ctrl+D pin  Ctrl+L path  Esc cancel"),
        };
        put_str(g, x0, l.row + l.h - 2, &hint, pal.gray, 0, iw);
    }

    fn key(&mut self, key: VirtualKey, shift: ShiftState, ch: Option<char>) {
        let ctrl = shift.contains(ShiftKey::Ctrl);
        let alt = shift.contains(ShiftKey::Alt);
        let page = self.layout().list_rows.max(1) as usize;
        let letter = |c: char| key == VirtualKey::from_char(c);
        match key {
            VirtualKey::ESCAPE => self.done = true,
            VirtualKey::RETURN => self.apply(Action::Accept),
            VirtualKey::TAB => self.apply(Action::Complete),
            VirtualKey::UP if alt => self.apply(Action::Parent),
            VirtualKey::UP => self.apply(Action::Up),
            VirtualKey::DOWN => self.apply(Action::Down),
            VirtualKey::PRIOR => (0..page).for_each(|_| self.apply(Action::Up)),
            VirtualKey::NEXT => (0..page).for_each(|_| self.apply(Action::Down)),
            VirtualKey::BACK if ctrl => self.apply(Action::BackWord),
            VirtualKey::BACK => self.apply(Action::Backspace),
            _ if ctrl && letter('L') => self.apply(Action::Focus(Focus::Path)),
            _ if ctrl && letter('F') => self.apply(Action::Focus(Focus::Favorites)),
            _ if ctrl && letter('R') => self.apply(Action::Focus(Focus::Recent)),
            _ if ctrl && letter('D') => self.apply(Action::Pin),
            _ if ctrl && letter('U') => self.apply(Action::Clear),
            _ => {
                if let Some(c) = ch.filter(|c| !c.is_control() && !ctrl && !alt) {
                    self.apply(Action::Insert(c.to_string()));
                }
            }
        }
    }

    fn mouse(&mut self, kind: MouseKind, col: i32, row: i32) {
        let l = self.layout();
        let (x0, iw) = (l.col + 2, l.w - 4);
        match kind {
            MouseKind::Down(MouseButton::Left) => {
                let inside = |first: i32, rows: i32| row >= first && row < first + rows;
                let hit = if col >= x0 && col < x0 + l.left && inside(l.top, l.fav_rows) {
                    Some((
                        Focus::Favorites,
                        first_row(self.model.favorite_sel, l.fav_rows) + (row - l.top) as usize,
                    ))
                } else if col >= x0
                    && col < x0 + l.left
                    && inside(l.top + l.fav_rows + 1, l.rec_rows)
                {
                    Some((
                        Focus::Recent,
                        first_row(self.model.recent_sel, l.rec_rows)
                            + (row - l.top - l.fav_rows - 1) as usize,
                    ))
                } else if col > x0 + l.left && col < x0 + iw && inside(l.top, l.list_rows) {
                    let top = self
                        .model
                        .list_highlight()
                        .map_or(0, |s| first_row(s, l.list_rows));
                    Some((Focus::Path, top + (row - l.top) as usize))
                } else {
                    if row == l.row + 1 {
                        self.apply(Action::Focus(Focus::Path));
                    }
                    None
                };
                let Some((pane, at)) = hit else { return };
                let len = match pane {
                    Focus::Favorites => self.favorites.len(),
                    Focus::Recent => self.recents.len(),
                    Focus::Path => self.folders.len(),
                };
                if at >= len {
                    return;
                }
                let again = self.last_click.is_some_and(|(p, i, t)| {
                    p == pane && i == at && t.elapsed() < Duration::from_millis(500)
                });
                self.last_click = Some((pane, at, Instant::now()));
                self.apply(match (pane, again) {
                    (Focus::Favorites, false) => Action::SelectFavorite(at),
                    (Focus::Favorites, true) => Action::OpenFavorite(at),
                    (Focus::Recent, false) => Action::SelectRecent(at),
                    (Focus::Recent, true) => Action::OpenRecent(at),
                    (Focus::Path, false) => Action::SelectFolder(at),
                    (Focus::Path, true) => Action::OpenFolder(at),
                });
            }
            MouseKind::Wheel { dy, .. } => {
                let up = dy > 0;
                (0..3).for_each(|_| self.apply(if up { Action::Up } else { Action::Down }));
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
    use crate::folder_picker::{MemoryStore, system_var};
    use std::rc::Rc;

    fn screen(p: &mut FolderPicker) -> String {
        let mut g = Grid::new(100, 30, Cell::blank(Rgb(255, 255, 255), Rgb(0, 0, 0)));
        p.paint(&mut g);
        g.text()
    }

    #[test]
    fn the_folder_picker_lists_its_panes_and_a_double_click_opens_the_folder() {
        let d = std::env::temp_dir().join(format!("tfp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("alpha")).unwrap();
        std::fs::create_dir_all(d.join("beta")).unwrap();
        let params = FolderDialogParams {
            initial: d.to_string_lossy().into(),
            places: vec![d.join("beta").to_string_lossy().into()],
            ..Default::default()
        };
        let model = FolderPickerModel::with(
            &params,
            Rc::new(MemoryStore::default()),
            system_var,
            Vec::new(),
        );
        let mut p = FolderPicker::with_model("Pick", model, (100, 30), FrameStyle::Light);
        let s = screen(&mut p);
        for want in [
            "Pick",
            "Path:",
            "Favorites",
            "Recent",
            "Folders",
            "alpha/",
            "beta/",
            "../",
        ] {
            assert!(s.contains(want), "{want} in\n{s}");
        }
        assert!(
            s.contains(&*d.to_string_lossy()),
            "the entry shows the folder\n{s}"
        );
        // A double click on `alpha/` opens it; Enter then chooses the folder shown.
        let l = p.layout();
        let (col, row) = (l.col + 2 + l.left + 3, l.top + 1);
        let click = |p: &mut FolderPicker| p.mouse(MouseKind::Down(MouseButton::Left), col, row);
        click(&mut p);
        click(&mut p);
        assert!(p.model.entry().contains("alpha"), "{}", p.model.entry());
        p.key(VirtualKey::RETURN, ShiftState::empty(), None);
        assert_eq!(
            p.result(),
            Some(vec![d.join("alpha").to_string_lossy().into_owned()])
        );
        let _ = std::fs::remove_dir_all(d);
    }
}
