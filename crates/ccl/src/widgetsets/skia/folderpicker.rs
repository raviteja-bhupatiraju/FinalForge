//! The folder chooser of the Skia widgetset, drawn like its other Material dialogs: a card with the path field
//! (type or paste a path; Tab completes), a rail of favorites and recent folders, the folders of the entry's folder
//! and the Pin, Cancel and Choose buttons.  All behavior is the shared [`FolderPickerModel`].

use std::time::{Duration, Instant};

use super::dialogs::{button_widths, dialog_frame, dialog_transform, text_button};
use super::platform;
use super::ui::{Motion, Overlay, SCRIM_ALPHA, Transform, font, mix, pal, round, shade};
use crate::folder_picker::{
    Action, Focus, FolderDialogParams, FolderPickerModel, Outcome, Row, Validation, t,
};
use crate::graphics::{Canvas, Image};
use crate::types::{
    Alignment, Color, Point, Rect, ShiftKey, ShiftState, Size, TextLayout, VirtualKey,
};

const ROW_H: i32 = 32;
const RAIL_W: i32 = 200;
const ERROR: Color = Color::Rgb(0xB3, 0x26, 0x1E);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Path,
    Favorite(usize),
    Recent(usize),
    Folder(usize),
    Pin,
    Cancel,
    Choose,
}

pub struct FolderPicker {
    title: String,
    model: FolderPickerModel,
    favorites: Vec<Row>,
    recents: Vec<Row>,
    folders: Vec<String>,
    result: Option<Option<String>>,
    motion: Motion,
    card: Rect,
    shadow: Option<Image>,
    hits: Vec<(Rect, Hit)>,
    pressed: Option<Point>,
    last_click: Option<(Hit, Instant)>,
}

impl FolderPicker {
    pub fn new(params: &FolderDialogParams) -> FolderPicker {
        FolderPicker::with_model(&params.title, FolderPickerModel::open(params))
    }

    pub fn with_model(title: &str, model: FolderPickerModel) -> FolderPicker {
        let mut p = FolderPicker {
            title: if title.is_empty() {
                t("Select a folder")
            } else {
                title.into()
            },
            model,
            favorites: Vec::new(),
            recents: Vec::new(),
            folders: Vec::new(),
            result: None,
            motion: Motion::new(200, 120),
            card: Rect::default(),
            shadow: None,
            hits: Vec::new(),
            pressed: None,
            last_click: None,
        };
        p.refresh();
        p
    }

    pub fn chosen(&self) -> Option<Vec<String>> {
        self.result.clone().flatten().map(|r| vec![r])
    }

    fn refresh(&mut self) {
        self.model.clamp();
        self.favorites = self.model.favorites();
        self.recents = self.model.recents();
        self.folders = self.model.folders();
    }

    fn apply(&mut self, action: Action) {
        if let Outcome::Chosen(path) = self.model.apply(action) {
            self.result = Some(Some(path));
        }
        self.refresh();
    }

    fn choose(&mut self) {
        // Choose is what Enter does with the path entry.
        self.apply(Action::Focus(Focus::Path));
        self.apply(Action::Accept);
    }

    fn hit(&mut self, h: Hit) {
        let again = self
            .last_click
            .is_some_and(|(p, t)| p == h && t.elapsed() < Duration::from_millis(500));
        self.last_click = Some((h, Instant::now()));
        match (h, again) {
            (Hit::Path, _) => self.apply(Action::Focus(Focus::Path)),
            (Hit::Favorite(i), false) => self.apply(Action::SelectFavorite(i)),
            (Hit::Favorite(i), true) => self.apply(Action::OpenFavorite(i)),
            (Hit::Recent(i), false) => self.apply(Action::SelectRecent(i)),
            (Hit::Recent(i), true) => self.apply(Action::OpenRecent(i)),
            (Hit::Folder(i), false) => self.apply(Action::SelectFolder(i)),
            (Hit::Folder(i), true) => self.apply(Action::OpenFolder(i)),
            (Hit::Pin, _) => self.apply(Action::Pin),
            (Hit::Cancel, _) => self.result = Some(None),
            (Hit::Choose, _) => self.choose(),
        }
    }
}

/// `text` cut at the front, with an ellipsis, until it is at most `width` wide.
fn fit_tail(c: &dyn Canvas, text: &str, width: i32, size: f32) -> String {
    let f = font(size, false);
    let mut s: &str = text;
    let mut cut = false;
    while c.text_width(&format!("{}{s}", if cut { "\u{2026}" } else { "" }), &f) > width {
        let Some((i, _)) = s.char_indices().nth(1) else {
            break;
        };
        s = &s[i..];
        cut = true;
    }
    format!("{}{s}", if cut { "\u{2026}" } else { "" })
}

fn label(c: &mut dyn Canvas, r: Rect, text: &str, color: Color, size: f32, bold: bool) {
    c.text_rect(
        r,
        text,
        &font(size, bold),
        color,
        Alignment::LeftJustify,
        TextLayout::Center,
    );
}

impl FolderPicker {
    /// A row of a list: a pill when selected, dimmed when the folder is gone.
    #[allow(clippy::too_many_arguments)]
    fn row(
        &mut self,
        c: &mut dyn Canvas,
        r: Rect,
        text: &str,
        selected: bool,
        dim: bool,
        bold: bool,
        hit: Hit,
    ) {
        let p = pal();
        if selected {
            round(c, r, 16, mix(p.surface, p.primary, 0.16));
        }
        let color = if dim {
            mix(p.surface, p.on_surface, 0.4)
        } else {
            p.on_surface
        };
        let inner = Rect::new(r.left + 12, r.top, r.right - 8, r.bottom);
        let shown = fit_tail(c, text, inner.width(), 14.0);
        label(c, inner, &shown, color, 14.0, bold);
        self.hits.push((r, hit));
    }
}

impl Overlay for FolderPicker {
    fn paint_scrim(&mut self, c: &mut dyn Canvas, extent: Size) {
        shade(
            c,
            Rect::new(0, 0, extent.cx, extent.cy),
            (SCRIM_ALPHA as f32 * self.motion.level()) as u8,
        );
    }

    fn paint(&mut self, c: &mut dyn Canvas, extent: Size) {
        let p = pal();
        let w = (extent.cx - 32).clamp(280, 760);
        let h = (extent.cy - 48).clamp(280, 560);
        let card = Rect::bounds((extent.cx - w) / 2, ((extent.cy - h) / 2).max(16), w, h);
        self.card = card;
        self.hits.clear();
        dialog_frame(c, card, &mut self.shadow);
        let (x0, x1) = (card.left + 24, card.right - 24);
        let focus = self.model.focus();
        label(
            c,
            Rect::new(x0, card.top + 20, x1, card.top + 52),
            &self.title.clone(),
            p.on_surface,
            22.0,
            false,
        );
        // The path field: outlined, with its hint below.
        let field = Rect::new(x0, card.top + 60, x1, card.top + 108);
        round(
            c,
            field,
            8,
            if focus == Focus::Path {
                p.primary
            } else {
                p.outline
            },
        );
        round(c, field.inflate(-2, -2), 6, p.surface);
        let text_r = Rect::new(field.left + 12, field.top, field.right - 12, field.bottom);
        let entry = fit_tail(c, self.model.entry(), text_r.width() - 4, 16.0);
        label(c, text_r, &entry, p.on_surface, 16.0, false);
        if focus == Focus::Path {
            let cx = text_r.left + c.text_width(&entry, &font(16.0, false)) + 1;
            c.fill_rect(
                Rect::new(cx, field.top + 12, cx + 2, field.bottom - 12),
                p.primary,
            );
        }
        self.hits.push((field, Hit::Path));
        let bad = matches!(
            self.model.validation(),
            Validation::Missing | Validation::NotFolder
        );
        let status = self.model.status();
        label(
            c,
            Rect::new(x0 + 4, field.bottom + 2, x1, field.bottom + 22),
            &status,
            if bad { ERROR } else { p.variant },
            12.0,
            false,
        );
        // The buttons.
        let by = card.bottom - 16 - platform::DIALOG_BUTTON_H;
        let pin_caption = if self
            .model
            .favorites()
            .iter()
            .any(|r| r.pinned && Some(&r.path) == self.model.current_folder().as_ref())
        {
            t("Unpin")
        } else {
            t("Pin")
        };
        let (cancel, choose) = (t("Cancel"), t("Choose"));
        let widths = button_widths(c, &[&cancel, &choose]);
        let (rects, _) = platform::button_row(card.left, card.right, by, &widths);
        let pin_w = button_widths(c, &[&pin_caption])[0];
        let pin = Rect::bounds(x0 - 12, by, pin_w, platform::DIALOG_BUTTON_H);
        for (r, caption, hit) in [
            (pin, &pin_caption, Hit::Pin),
            (rects[0], &cancel, Hit::Cancel),
            (rects[1], &choose, Hit::Choose),
        ] {
            let down = self.pressed.is_some_and(|q| r.contains(q));
            text_button(c, r, caption, false, down);
            self.hits.push((r, hit));
        }
        // The rail and the folder list.
        let top = field.bottom + 30;
        let bottom = by - 8;
        let rail = Rect::new(x0 - 8, top, x0 - 8 + RAIL_W.min((x1 - x0) / 3), bottom);
        c.fill_rect(
            Rect::new(rail.right + 4, top, rail.right + 5, bottom),
            p.outline,
        );
        let rows_fit = ((bottom - top) / ROW_H).max(4) as usize;
        let fav_rows = (rows_fit / 2).max(2) - 1;
        let rec_rows = rows_fit - fav_rows - 2;
        let mut y = top;
        label(
            c,
            Rect::new(rail.left + 12, y, rail.right, y + ROW_H),
            &t("Favorites"),
            if focus == Focus::Favorites {
                p.primary
            } else {
                p.variant
            },
            12.0,
            true,
        );
        y += ROW_H;
        let first = (self.model.favorite_sel + 1).saturating_sub(fav_rows);
        for (i, r) in self
            .favorites
            .clone()
            .iter()
            .enumerate()
            .skip(first)
            .take(fav_rows)
        {
            let sel = focus == Focus::Favorites && i == self.model.favorite_sel;
            let text = format!("{}{}", if r.pinned { "\u{2605} " } else { "" }, r.label);
            self.row(
                c,
                Rect::new(rail.left, y, rail.right, y + ROW_H),
                &text,
                sel,
                !r.exists,
                false,
                Hit::Favorite(i),
            );
            y += ROW_H;
        }
        y = top + (fav_rows as i32 + 1) * ROW_H;
        label(
            c,
            Rect::new(rail.left + 12, y, rail.right, y + ROW_H),
            &t("Recent"),
            if focus == Focus::Recent {
                p.primary
            } else {
                p.variant
            },
            12.0,
            true,
        );
        y += ROW_H;
        let first = (self.model.recent_sel + 1).saturating_sub(rec_rows);
        for (i, r) in self
            .recents
            .clone()
            .iter()
            .enumerate()
            .skip(first)
            .take(rec_rows)
        {
            let sel = focus == Focus::Recent && i == self.model.recent_sel;
            self.row(
                c,
                Rect::new(rail.left, y, rail.right, y + ROW_H),
                &r.label,
                sel,
                !r.exists,
                false,
                Hit::Recent(i),
            );
            y += ROW_H;
        }
        let main = Rect::new(rail.right + 12, top, x1 + 8, bottom);
        label(
            c,
            Rect::new(main.left + 12, top, main.right, top + ROW_H),
            &t("Folders"),
            if focus == Focus::Path {
                p.primary
            } else {
                p.variant
            },
            12.0,
            true,
        );
        let sel = self.model.list_highlight();
        let first = sel.map_or(0, |s| (s + 1).saturating_sub(rows_fit - 1));
        let mut y = top + ROW_H;
        for (i, name) in self
            .folders
            .clone()
            .iter()
            .enumerate()
            .skip(first)
            .take(rows_fit - 1)
        {
            let text = if name == ".." {
                "..".to_string()
            } else {
                format!("{name}/")
            };
            self.row(
                c,
                Rect::new(main.left, y, main.right, y + ROW_H),
                &text,
                sel == Some(i),
                false,
                false,
                Hit::Folder(i),
            );
            y += ROW_H;
        }
        if self.folders.is_empty() {
            label(
                c,
                Rect::new(main.left + 12, y, main.right, y + ROW_H),
                &t("No folders here"),
                p.variant,
                14.0,
                false,
            );
        }
    }

    fn pointer_down(&mut self, p: Point) {
        self.pressed = Some(p);
    }
    fn pointer_move(&mut self, _p: Point) {}
    fn pointer_up(&mut self, p: Point) {
        let start = self.pressed.take();
        if !self.card.contains(p) && start.is_some_and(|s| !self.card.contains(s)) {
            self.result = Some(None);
        } else if let Some(h) = self
            .hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(p))
            .map(|(_, h)| *h)
        {
            self.hit(h);
        }
    }

    fn key(&mut self, key: VirtualKey) {
        self.key_with(key, ShiftState::empty());
    }

    fn key_with(&mut self, key: VirtualKey, shift: ShiftState) {
        let ctrl = shift.contains(ShiftKey::Ctrl);
        let alt = shift.contains(ShiftKey::Alt);
        let letter = |c: char| key == VirtualKey::from_char(c);
        match key {
            VirtualKey::ESCAPE => self.result = Some(None),
            VirtualKey::RETURN => self.apply(Action::Accept),
            VirtualKey::TAB => self.apply(Action::Complete),
            VirtualKey::UP if alt => self.apply(Action::Parent),
            VirtualKey::UP => self.apply(Action::Up),
            VirtualKey::DOWN => self.apply(Action::Down),
            VirtualKey::BACK if ctrl => self.apply(Action::BackWord),
            VirtualKey::BACK => self.apply(Action::Backspace),
            _ if ctrl && letter('L') => self.apply(Action::Focus(Focus::Path)),
            _ if ctrl && letter('F') => self.apply(Action::Focus(Focus::Favorites)),
            _ if ctrl && letter('R') => self.apply(Action::Focus(Focus::Recent)),
            _ if ctrl && letter('D') => self.apply(Action::Pin),
            _ if ctrl && letter('U') => self.apply(Action::Clear),
            _ => {}
        }
    }

    fn text(&mut self, text: &str) {
        self.apply(Action::Insert(text.to_string()));
    }

    fn finished(&self) -> bool {
        self.result.is_some()
    }
    fn motion(&self) -> Option<&Motion> {
        Some(&self.motion)
    }
    fn motion_mut(&mut self) -> Option<&mut Motion> {
        Some(&mut self.motion)
    }
    fn transform(&self) -> Option<Transform> {
        dialog_transform(&self.motion, self.card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder_picker::{MemoryStore, system_var};
    use std::rc::Rc;

    fn picker(dir: &std::path::Path) -> FolderPicker {
        let params = FolderDialogParams {
            initial: dir.to_string_lossy().into(),
            purpose: "t".into(),
            ..Default::default()
        };
        FolderPicker::with_model(
            "Pick",
            FolderPickerModel::with(
                &params,
                Rc::new(MemoryStore::default()),
                system_var,
                Vec::new(),
            ),
        )
    }

    #[test]
    fn typing_tab_clicks_and_escape_choose_or_cancel_a_folder() {
        let dir = std::env::temp_dir().join(format!("skfp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("alpha")).unwrap();
        std::fs::create_dir_all(dir.join("beta")).unwrap();
        let mut img = crate::bitmap::Bitmap::filled(800, 640, Color::WHITE);
        let mut c = img.canvas();
        let ext = Size::new(800, 640);
        let mut p = picker(&dir);
        p.paint(&mut c, ext);
        // Typing narrows the folder list; Tab completes the single match; Enter chooses it.
        p.text("al");
        p.key(VirtualKey::TAB);
        p.paint(&mut c, ext);
        assert!(
            p.model
                .entry()
                .ends_with(&format!("alpha{}", std::path::MAIN_SEPARATOR))
        );
        p.key(VirtualKey::RETURN);
        assert_eq!(
            p.chosen(),
            Some(vec![dir.join("alpha").to_string_lossy().into_owned()])
        );
        // A click on a folder row selects it, a double click opens it, Choose picks the folder shown.
        let mut p = picker(&dir);
        p.paint(&mut c, ext);
        let row = p
            .hits
            .iter()
            .find(|(_, h)| *h == Hit::Folder(1))
            .map(|(r, _)| *r)
            .unwrap();
        let at = Point::new(row.left + 20, row.top + 10);
        p.pointer_down(at);
        p.pointer_up(at);
        p.pointer_down(at);
        p.pointer_up(at);
        assert!(p.model.entry().contains("alpha"), "{}", p.model.entry());
        p.paint(&mut c, ext);
        let choose = p
            .hits
            .iter()
            .find(|(_, h)| *h == Hit::Choose)
            .map(|(r, _)| *r)
            .unwrap();
        let at = Point::new(choose.left + 10, choose.top + 10);
        p.pointer_down(at);
        p.pointer_up(at);
        assert_eq!(
            p.chosen(),
            Some(vec![dir.join("alpha").to_string_lossy().into_owned()])
        );
        let mut p = picker(&dir);
        p.key(VirtualKey::ESCAPE);
        assert!(p.finished() && p.chosen().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
