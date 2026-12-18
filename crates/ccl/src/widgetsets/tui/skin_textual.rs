//! The Textual theme's forms of the controls (see `theme.rs`), drawn after the cell forms of `skin.rs` and
//! `stdskin.rs` have run: buttons become solid blocks with tall edges, fields and lists get thin quarter-cell edges,
//! containers a quiet rounded line with their caption in it, tab strips an underline bar, check boxes and radio
//! buttons the `▐X▌` toggle.  The pointer, the press and the focus come from the [`Skin`], so a hover repaints the
//! control under the pointer only and the diff encoder writes a few cells.

use super::canvas::{CellCanvas, box_mask};
use super::cell::*;
use super::skin::{Skin, k_prop_bool, k_prop_str};
use super::term_compat::contrast;
use super::theme::{self, Tx, Variant};
use crate::app::App;
use crate::component::ComponentId;
use crate::types::Rect;

type Cells = (i32, i32, i32, i32);

const WHITE: Rgb = Rgb(255, 255, 255);
const BLACK: Rgb = Rgb(0, 0, 0);

/// The lower eighth blocks (`▁` is one eighth), index 1 to 7.
const LOWER: [char; 8] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇'];

fn pointer_over(sk: &Skin, id: ComponentId, (c0, r0, c1, r1): Cells) -> bool {
    sk.under == Some(id)
        && sk
            .pointer
            .is_some_and(|(c, r)| c >= c0 && c < c1 && r >= r0 && r < r1)
}

/// Text that reads on `bg`: the theme's foreground on its own dark surfaces, else white or near black, whichever
/// contrasts more.
pub(super) fn ink(t: &Tx, bg: Rgb) -> Rgb {
    let dark = Rgb(0x1E, 0x1E, 0x1E);
    if t.dark && bg.lum() < 70 {
        t.fg
    } else if contrast(WHITE, bg) >= contrast(dark, bg) {
        WHITE
    } else {
        dark
    }
}

/// Whether the keyboard focus is on `id` or on a control inside it.
fn holds_focus(app: &App, sk: &Skin, id: ComponentId) -> bool {
    let mut cur = sk.focused;
    for _ in 0..64 {
        match cur {
            Some(c) if c == id => return true,
            Some(c) => cur = app.control(c).and_then(|x| x.ctl().parent()),
            None => return false,
        }
    }
    false
}

/// The color a button stands in: the default button is the primary one; an OK or Yes button the success color, Abort
/// the error color, Retry and Ignore the warning color (by `Kind` or `ModalResult`).
fn variant(app: &App, id: ComponentId) -> Variant {
    if k_prop_bool(app, id, "Default") {
        return Variant::Primary;
    }
    let k = format!(
        "{} {}",
        k_prop_str(app, id, "Kind"),
        k_prop_str(app, id, "ModalResult")
    )
    .to_ascii_lowercase();
    if k.contains("abort") {
        Variant::Error
    } else if k.contains("retry") || k.contains("ignore") {
        Variant::Warning
    } else if k.contains("notoall") {
        Variant::Default
    } else if k.contains("ok") || k.contains("yes") || k.contains("all") {
        Variant::Success
    } else {
        Variant::Default
    }
}

/// A lane of cells (top to bottom, or left to right) with a thumb from `from` to `to` eighths of a cell.  A vertical
/// lane is a column of cells whose thumb ends are eighth blocks, so it moves smoothly; a horizontal one is half a row
/// high (the lower halves, on `bg`), its thumb ending on half cells.
#[allow(clippy::too_many_arguments)]
pub(super) fn lane(
    cv: &mut CellCanvas<'_>,
    cells: &[(i32, i32)],
    vertical: bool,
    from: i32,
    to: i32,
    track: Rgb,
    thumb: Rgb,
    bg: Rgb,
) {
    for (i, &(c, r)) in cells.iter().enumerate() {
        let a = i as i32 * 8;
        let covered = (to.min(a + 8) - from.max(a)).max(0);
        let (ch, fg, back) = if !vertical {
            // Halves of a cell: the quadrants' lower ones.
            let on = |h: i32| (from..to).contains(&(a + h * 4 + 2));
            match (on(0), on(1)) {
                (true, true) => ('▄', thumb, bg),
                (true, false) => ('▖', thumb, bg),
                (false, true) => ('▗', thumb, bg),
                _ => ('▄', track, bg),
            }
        } else if covered >= 8 {
            (' ', thumb, thumb)
        } else if covered <= 0 {
            (' ', track, track)
        } else if from > a {
            // The thumb starts in this cell: its lower part.
            (LOWER[covered as usize], thumb, track)
        } else {
            // It ends in this cell: its upper part.
            (LOWER[(8 - covered) as usize], track, thumb)
        };
        cv.k_set(c, r, ch, fg, back, 0);
    }
}

impl CellCanvas<'_> {
    /// The color around a control: the cell beside it (what its parent shows).
    fn tx_outer(&self, (c0, r0, c1, r1): Cells, t: &Tx) -> Rgb {
        [(c0 - 1, r0), (c1, r0), (c0, r0 - 1), (c0, r1)]
            .into_iter()
            .find_map(|(c, r)| self.grid.get(c, r).map(|x| x.bg))
            .unwrap_or(t.bg)
    }

    fn tx_recolor(&mut self, (c0, r0, c1, r1): Cells, f: &mut dyn FnMut(&mut Cell)) {
        for r in r0..r1 {
            for c in c0..c1 {
                if self.in_clip(c, r)
                    && let Some(cell) = self.grid.get_mut(c, r)
                {
                    f(cell);
                }
            }
        }
    }

    /// Called after control `id` of `class` painted and got its classic cell form.
    pub(super) fn skin_textual(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        bounds: Rect,
        cells: Cells,
        class: &str,
    ) {
        let t = theme::tx();
        let enabled = app.is_enabled(id);
        let focused = enabled && sk.focused == Some(id);
        match class {
            "Button" | "BitBtn" => self.tx_button(sk, app, id, cells, focused, &t),
            "CheckBox" | "RadioButton" => {
                self.tx_toggle(sk, app, id, cells, focused, class == "RadioButton", &t)
            }
            "Edit" | "MaskEdit" | "LabeledEdit" | "ButtonedEdit" | "ComboBox" | "ColorBox"
            | "SearchBox" | "NumberBox" | "DateEdit" | "TimeEdit" | "CalcEdit" | "EditButton"
            | "FileNameEdit" | "DirectoryEdit" | "ValidateEdit" | "ListFilterEdit"
            | "ListViewFilterEdit" | "TreeFilterEdit" | "DateTimePicker" | "DomainUpDown"
            | "ComboBoxEx" | "SpinEdit" | "FloatSpinEdit" => {
                let frame = self.frame_of(bounds, cells);
                if self.is_framed(frame) {
                    self.tx_tall(sk, app, id, frame, focused, &t);
                } else {
                    self.tx_field(sk, id, cells, focused, enabled, &t);
                }
            }
            "Memo" | "CodeEdit" | "RichView" | "MarkdownView" | "ListBox" | "CheckListBox"
            | "TreeView" | "ListView" | "StringGrid" | "DrawGrid" => {
                let frame = self.frame_of(bounds, cells);
                if self.is_framed(frame) {
                    self.tx_rows(
                        app,
                        id,
                        (frame.0 + 1, frame.1 + 1, frame.2 - 1, frame.3 - 1),
                        class,
                        &t,
                    );
                    self.tx_tall(sk, app, id, frame, focused, &t);
                } else {
                    self.tx_rows(app, id, cells, class, &t);
                }
            }
            "GroupBox" | "RadioGroup" | "CheckGroup" | "Panel" | "Bevel" | "ScrollBox" => {
                let frame = self.frame_of(bounds, cells);
                self.tx_container(sk, app, id, frame, class, &t);
            }
            "PageControl" | "TabControl" | "TabSet" | "TabBar" => {
                self.tx_tabs(sk, app, id, bounds, cells, class, &t)
            }
            "TabSheet" => self.tx_sheet(app, id, self.frame_of(bounds, cells), &t),
            _ => {}
        }
    }

    // ----- buttons -----

    /// A solid block in the button's color; three rows or more get the tall edges (`▔` lighter above, `▁` darker below,
    /// swapped while pressed), two rows the lower one.  The caption is bold; the focus shows it reversed.
    #[allow(clippy::too_many_arguments)]
    fn tx_button(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        cells: Cells,
        focused: bool,
        t: &Tx,
    ) {
        let (c0, r0, c1, r1) = cells;
        if c1 - c0 < 3 {
            return;
        }
        let enabled = app.is_enabled(id);
        let parent = self.tx_outer(cells, t);
        let base = t.button(variant(app, id));
        // A default button on a panel of its own color is a bar a step off it, not part of the panel.
        let on_own_color = [(c0 - 1, r0), (c1, r0), (c0, r0 - 1), (c0, r1)]
            .into_iter()
            .any(|(c, r)| self.grid.get(c, r).is_some_and(|x| x.bg == base));
        let base = if on_own_color {
            t.lift(base, 0.10)
        } else {
            base
        };
        let hover = enabled && pointer_over(sk, id, cells);
        let down = hover && sk.pressed == Some(id);
        let face = if !enabled {
            base.mix(parent, 0.55)
        } else if down {
            base.mix(BLACK, if t.dark { 0.18 } else { 0.12 })
        } else if hover {
            t.lift(base, 0.12)
        } else {
            base
        };
        let hi = face.mix(WHITE, if t.dark { 0.28 } else { 0.55 });
        let lo = face.mix(BLACK, if t.dark { 0.45 } else { 0.28 });
        let (top, bottom) = if down { (lo, hi) } else { (hi, lo) };
        let text = if enabled {
            ink(t, face)
        } else {
            ink(t, face).mix(face, 0.5)
        };
        // Two rows have no middle: the button is the one bar of the row its caption is on, the other row is the form's.
        let (r0, r1) = if r1 - r0 == 2 {
            let keep = (r0..r1)
                .find(|&r| {
                    (c0..c1).any(|c| {
                        self.grid
                            .get(c, r)
                            .is_some_and(|x| x.ch != ' ' && box_mask(x.ch) == 0 && x.width != 0)
                    })
                })
                .unwrap_or(r0);
            for c in c0..c1 {
                if self.in_clip(c, r0 + r1 - 1 - keep) {
                    self.k_set(c, r0 + r1 - 1 - keep, ' ', parent, parent, 0);
                }
            }
            (keep, keep + 1)
        } else {
            (r0, r1)
        };
        let rows = r1 - r0;
        // The caption moves from the row the text paint put it on onto the middle row.
        let label_row = r0 + rows / 2;
        let has_text = |g: &Grid, r: i32| {
            (c0..c1).any(|c| {
                g.get(c, r)
                    .is_some_and(|x| x.ch != ' ' && box_mask(x.ch) == 0 && x.width != 0)
            })
        };
        if let Some(src) = (r0..r1)
            .find(|&r| has_text(&self.grid, r))
            .filter(|&r| r != label_row)
        {
            for c in c0..c1 {
                if let Some(cell) = self.grid.get(c, src).copied()
                    && let Some(x) = self.grid.get_mut(c, label_row)
                {
                    *x = cell;
                }
            }
        }
        let mut span: Option<(i32, i32)> = None;
        for r in r0..r1 {
            for c in c0..c1 {
                if !self.in_clip(c, r) {
                    continue;
                }
                let Some(old) = self.grid.get(c, r).copied() else {
                    continue;
                };
                if rows >= 3 && r == r0 {
                    self.k_set(c, r, '▔', top, face, 0);
                } else if rows >= 2 && r == r1 - 1 {
                    self.k_set(c, r, '▁', bottom, face, 0);
                } else if r == label_row && old.ch != ' ' && box_mask(old.ch) == 0 && old.width != 0
                {
                    if let Some(x) = self.grid.get_mut(c, r) {
                        x.fg = text;
                        x.bg = face;
                        x.attrs =
                            (old.attrs & attr::UNDERLINE) | if enabled { attr::BOLD } else { 0 };
                    }
                    span = Some(
                        span.map_or((c, c + 1), |(a, _)| (a, c + 1 + i32::from(old.width == 2))),
                    );
                } else if old.width == 0 {
                    if let Some(x) = self.grid.get_mut(c, r) {
                        x.bg = face;
                    }
                } else {
                    self.k_set(c, r, ' ', text, face, 0);
                }
            }
        }
        if focused && let Some((a, b)) = span {
            // Bold and reverse: the caption (and a cell either side of it) in the text color.
            self.tx_recolor(
                ((a - 1).max(c0), label_row, (b + 1).min(c1), label_row + 1),
                &mut |x| {
                    x.fg = face;
                    x.bg = text;
                    x.attrs |= attr::BOLD;
                },
            );
        }
    }

    // ----- check boxes and radio buttons -----

    /// `▐X▌` (a check box) or `▐●▌` (a radio button): the mark in the success (primary) color when on, faint when off,
    /// in a box a step above the surface; the caption one cell after it, on the cursor color while focused.
    #[allow(clippy::too_many_arguments)]
    fn tx_toggle(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        (c0, r0, c1, r1): Cells,
        focused: bool,
        radio: bool,
        t: &Tx,
    ) {
        let row = (r0 + r1 - 1) / 2;
        let Some(mc) = (c0..(c0 + 3).min(c1)).find(|c| {
            self.grid
                .get(*c, row)
                .is_some_and(|x| "☐☑▣◉○".contains(x.ch))
        }) else {
            return;
        };
        // The box is three cells: the mark needs one before it (a mark at the left edge moves the caption by one more).
        let (bx, edge) = (mc.max(c0 + 1), i32::from(mc == c0));
        if bx + 1 >= c1 {
            return;
        }
        let state = self.grid.get(mc, row).map_or(' ', |x| x.ch);
        let on = matches!(state, '☑' | '◉');
        let mixed = state == '▣';
        let enabled = app.is_enabled(id);
        let parent = self.k_bg(mc + 2, row);
        let over = enabled && pointer_over(sk, id, (c0, r0, c1, r1));
        let down = over && sk.pressed == Some(id);
        let mut boxc = t.lift(t.panel, if over { 0.10 } else { 0.0 });
        if down {
            boxc = boxc.mix(t.primary, 0.35);
        }
        let mark = if !enabled {
            boxc.mix(t.fg, 0.3)
        } else if on {
            if radio {
                t.primary.mix(WHITE, if t.dark { 0.15 } else { 0.0 })
            } else {
                t.success
            }
        } else {
            boxc.mix(t.fg, 0.22)
        };
        let glyph = if mixed {
            '━'
        } else if radio {
            '●'
        } else if on {
            'X'
        } else {
            // (An empty box when off: a dim cross reads as a mark.)
            ' '
        };
        // The caption starts a cell after the box where there is room for it (touching it, when only a mark at the
        // left edge needs the room; else the plain mark stays).
        // (Only a caption of narrow characters moves: a wide one would be cut in half.)
        let narrow = (mc + 2..c1).all(|c| self.grid.get(c, row).is_some_and(|x| x.width == 1));
        let room = |n: i32| {
            narrow && (c1 - n..c1).all(|c| self.grid.get(c, row).is_some_and(|x| x.ch == ' '))
        };
        let moved = [edge + 1, edge]
            .into_iter()
            .find(|&n| n > 0 && room(n) && mc + 2 < c1 - n);
        if moved.is_none() && edge > 0 {
            return;
        }
        if let Some(n) = moved {
            for c in (mc + 2..c1 - n).rev() {
                if let Some(prev) = self.grid.get(c, row).copied()
                    && prev.width == 1
                    && self.in_clip(c + n, row)
                {
                    self.put_cell(c + n, row, prev);
                }
            }
            (mc + 2..mc + 2 + n).for_each(|c| self.k_set(c, row, ' ', t.fg, parent, 0));
        }
        self.k_set(bx - 1, row, '▐', boxc, parent, 0);
        self.k_set(bx, row, glyph, mark, boxc, if on { attr::BOLD } else { 0 });
        self.k_set(bx + 1, row, '▌', boxc, parent, 0);
        // The caption: quiet while disabled, on the cursor color while focused.
        let start = mc + 2 + moved.unwrap_or(1);
        let mut end = start;
        for c in start..c1 {
            if self.grid.get(c, row).is_some_and(|x| x.ch != ' ') {
                end = c + 1;
            }
        }
        if end > start + 1 {
            let (fg, bg) = if focused {
                (t.on_primary, t.primary)
            } else if enabled {
                (t.fg, parent)
            } else {
                (t.muted, parent)
            };
            self.tx_recolor((start, row, end, row + 1), &mut |x| {
                x.fg = fg;
                x.bg = bg;
                x.attrs &= !attr::DIM;
                if focused {
                    x.attrs |= attr::BOLD;
                }
            });
        }
    }

    // ----- fields -----

    /// A one-row field: its body (the surface) between two thin edges, a quarter cell wide, hugging it from outside:
    /// quiet at rest, lighter under the pointer, the primary color while it has the focus.
    fn tx_field(
        &mut self,
        sk: &Skin,
        id: ComponentId,
        (c0, r0, c1, r1): Cells,
        focused: bool,
        enabled: bool,
        t: &Tx,
    ) {
        if c1 - c0 < 4 {
            return;
        }
        let outside = self.tx_outer((c0, r0, c1, r1), t);
        let over = enabled && pointer_over(sk, id, (c0, r0, c1, r1));
        let edge = if !enabled {
            t.edge(outside).mix(outside, 0.5)
        } else if focused {
            t.primary
        } else if over {
            t.border.mix(t.fg, 0.30)
        } else {
            t.edge(outside)
        };
        let free =
            |g: &Grid, c: i32, r: i32| g.get(c, r).is_some_and(|x| x.ch == ' ' || x.ch == '▎');
        for r in r0..r1 {
            if free(&*self.grid, c0, r) {
                self.k_set(c0, r, '▊', outside, edge, 0);
            }
            if free(&*self.grid, c1 - 1, r) {
                self.k_set(c1 - 1, r, '▎', edge, outside, 0);
            }
        }
    }

    /// The tall edges of a framed field or list (its box drawing frame): `▔` and `▁` lines along the inside of the top
    /// and bottom rows, quarter-cell lines down the sides; the scroll thumb's lane stays on the right.
    fn tx_tall(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        (c0, r0, c1, r1): Cells,
        focused: bool,
        t: &Tx,
    ) {
        if c1 - c0 < 3 || r1 - r0 < 2 {
            return;
        }
        let enabled = app.is_enabled(id);
        let outside = self.tx_outer((c0, r0, c1, r1), t);
        // (The body is the most common color inside: the first row may be a selected one.)
        let body = self.k_body((c0 + 1, r0 + 1, c1 - 1, r1 - 1));
        let over = enabled && pointer_over(sk, id, (c0, r0, c1, r1));
        let edge = if !enabled {
            t.edge(outside).mix(outside, 0.5)
        } else if focused || holds_focus(app, sk, id) {
            t.primary
        } else if over {
            t.border.mix(t.fg, 0.30)
        } else {
            t.edge(outside)
        };
        for c in c0 + 1..c1 - 1 {
            self.k_set(c, r0, '▔', edge, body, 0);
            self.k_set(c, r1 - 1, '▁', edge, body, 0);
        }
        for r in r0..r1 {
            self.k_set(c0, r, '▊', outside, edge, 0);
            // (The scroll thumb is drawn in the right edge: `paint_thumb`.)
            if self
                .grid
                .get(c1 - 1, r)
                .is_some_and(|x| matches!(x.ch, '▌' | '▘' | '▖'))
            {
                continue;
            }
            self.k_set(c1 - 1, r, '▎', edge, outside, 0);
        }
    }

    /// The rows of a list: the cursor row bold on the primary color (quieter without the focus), zebra stripes in a
    /// list view and a grid, tree guides quiet.
    fn tx_rows(&mut self, app: &App, id: ComponentId, inner: Cells, class: &str, t: &Tx) {
        if inner.2 <= inner.0 || inner.3 <= inner.1 {
            return;
        }
        let body = self.k_body(inner);
        let quiet = t.primary.mix(body, 0.62);
        let primary = t.primary;
        let (on_primary, fg, muted) = (t.on_primary, t.fg, t.muted);
        self.tx_recolor(inner, &mut |x| {
            if x.bg == primary {
                x.fg = on_primary;
                x.attrs |= attr::BOLD;
            } else if x.bg == quiet {
                x.fg = fg;
            }
        });
        if class == "TreeView" {
            self.tx_recolor(inner, &mut |x| {
                if x.bg == body && "▾▸├└│─┬┴╰╭┊┆".contains(x.ch) {
                    x.fg = muted;
                }
            });
        }
        let report = class == "ListView" && k_prop_str(app, id, "ViewStyle").contains("Report");
        if !(report || matches!(class, "StringGrid" | "DrawGrid")) {
            return;
        }
        let stripe = t.lift(body, if t.dark { 0.03 } else { 0.04 });
        let panel = t.panel;
        let mut k = 0;
        for r in inner.1..inner.3 {
            // (The header rows are the panel band.)
            if self.grid.get(inner.2 - 1, r).is_some_and(|x| x.bg == panel)
                || (report && r == inner.1 && k_prop_bool(app, id, "ShowColumnHeaders"))
            {
                continue;
            }
            if k % 2 == 1 {
                self.tx_recolor((inner.0, r, inner.2, r + 1), &mut |x| {
                    if x.bg == body {
                        x.bg = stripe;
                    }
                });
            }
            k += 1;
        }
    }

    // ----- containers -----

    /// A container's frame is a quiet rounded line (the primary color while the focus is inside), its caption bold in
    /// the top edge.
    fn tx_container(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        (c0, r0, c1, r1): Cells,
        class: &str,
        t: &Tx,
    ) {
        if !self.is_framed((c0, r0, c1, r1)) {
            return;
        }
        let line = if class != "Panel" && class != "Bevel" && holds_focus(app, sk, id) {
            t.primary
        } else {
            t.border
        };
        let edge = |c: i32, r: i32| c == c0 || c == c1 - 1 || r == r0 || r == r1 - 1;
        for r in r0..r1 {
            for c in c0..c1 {
                if edge(c, r)
                    && self.in_clip(c, r)
                    && let Some(x) = self.grid.get_mut(c, r)
                    && x.ch != ' '
                    && box_mask(x.ch) != 0
                {
                    x.fg = line;
                    x.attrs &= !(attr::DIM | attr::BOLD);
                }
            }
        }
        // The caption in the top edge, as Textual's border title: `╭─ Caption ───╮`, bold.
        let is_text = |x: &Cell| {
            x.ch != ' ' && box_mask(x.ch) == 0 && !('\u{2580}'..='\u{259F}').contains(&x.ch)
        };
        let text: Vec<Cell> = (c0 + 1..c1 - 1)
            .filter_map(|c| self.grid.get(c, r0).copied())
            .skip_while(|x| !is_text(x))
            .collect();
        let len = text.iter().rposition(is_text).map_or(0, |i| i + 1);
        if len == 0 || c1 - c0 < len as i32 + 6 || !(c0 + 1..c1 - 1).all(|c| self.in_clip(c, r0)) {
            return;
        }
        let bg = self.k_bg(c0 + 1, r0);
        let dash = super::canvas::box_glyph(4 | 8, self.style);
        for c in c0 + 1..c1 - 1 {
            self.k_set(c, r0, dash, line, bg, 0);
        }
        self.k_set(c0 + 2, r0, ' ', t.fg, bg, 0);
        let mut c = c0 + 3;
        for x in &text[..len] {
            if x.width == 0 {
                continue;
            }
            self.grid
                .put(c, r0, x.ch, t.fg, (x.attrs & attr::UNDERLINE) | attr::BOLD);
            c += i32::from(x.width.max(1));
        }
        self.k_set(c, r0, ' ', t.fg, bg, 0);
    }

    // ----- tab strips -----

    /// The tabs: the active one bold in the foreground, the others quiet, the one under the pointer lifted; an
    /// underline bar below the strip, `━` in the primary color under the active tab and a thin `─` elsewhere (on the
    /// page's top edge for a page control, which the page draws).
    #[allow(clippy::too_many_arguments)]
    fn tx_tabs(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        bounds: Rect,
        cells: Cells,
        class: &str,
        t: &Tx,
    ) {
        let Some((rects, active)) = self.tab_rects(app, id, bounds, class) else {
            return;
        };
        let pointer = if sk.under == Some(id) {
            sk.pointer
        } else {
            None
        };
        let down = sk.pressed == Some(id);
        let mut strip: Option<(i32, i32, i32)> = None;
        let mut mark: Option<(i32, i32)> = None;
        // The strip is on the surface the control sits on.
        let base = self.tx_outer(cells, t);
        for (i, &(a, r0, b, r1)) in rects.iter().enumerate() {
            let over = pointer.is_some_and(|(c, r)| c >= a && c < b && r >= r0 && r < r1);
            let bg = if over && down {
                t.lift(base, 0.14)
            } else if over {
                t.lift(base, 0.07)
            } else {
                base
            };
            let is_active = Some(i) == active;
            let fg = if !app.is_enabled(id) {
                t.muted.mix(base, 0.3)
            } else if is_active || over {
                t.fg
            } else {
                t.muted
            };
            self.tx_recolor((a, r0, b, r1), &mut |x| {
                x.bg = bg;
                if x.ch != '×' {
                    x.fg = fg;
                }
                x.attrs &= !(attr::DIM | attr::UNDERLINE | attr::BOLD);
                if is_active {
                    x.attrs |= attr::BOLD;
                }
            });
            strip = Some(strip.map_or((a, b, r1), |(s0, s1, rr)| (s0.min(a), s1.max(b), rr)));
            if is_active {
                mark = Some((a, b));
            }
        }
        let Some((s0, s1, below)) = strip else { return };
        if class == "PageControl" {
            // The page control's own frame goes; its page draws the bar on its top edge.
            let (c0, r0, c1, r1) = self.frame_of(bounds, cells);
            for r in r0..r1 {
                for c in c0..c1 {
                    let on_edge = c == c0 || c == c1 - 1 || r == r0 || r == r1 - 1;
                    if on_edge
                        && self.in_clip(c, r)
                        && self
                            .grid
                            .get(c, r)
                            .is_some_and(|x| x.ch != ' ' && box_mask(x.ch) != 0)
                    {
                        let bg = self.k_bg(c, r);
                        self.k_set(c, r, ' ', t.fg, bg, 0);
                    }
                }
            }
            self.tab_bars.push((id, mark));
            return;
        }
        // A strip with a frame below it (a tab control) gets the bar on that edge; a strip alone underlines its tab.
        let framed_below =
            (s0..s1).any(|c| self.grid.get(c, below).is_some_and(|x| box_mask(x.ch) != 0));
        if framed_below {
            let (c0, _, c1, _) = cells;
            self.tx_bar(c0, c1, below, mark, t);
        } else if let Some((a, b)) = mark {
            let primary = t.primary;
            let row = rects.get(active.unwrap_or(0)).map_or(cells.1, |r| r.1);
            self.tx_recolor((a, row, b, row + 1), &mut |x| {
                x.attrs |= attr::UNDERLINE;
                if x.ch == ' ' {
                    x.fg = primary;
                }
            });
        }
    }

    /// The underline bar of a tab strip on `row` from `c0` to `c1`: `━` in the primary color under the active tab,
    /// a quiet `─` elsewhere.
    fn tx_bar(&mut self, c0: i32, c1: i32, row: i32, mark: Option<(i32, i32)>, t: &Tx) {
        for c in c0..c1 {
            let bg = self.k_bg(c, row);
            let under = mark.is_some_and(|(a, b)| c >= a && c < b);
            if under {
                self.k_set(c, row, '━', t.primary, bg, 0);
            } else {
                self.k_set(c, row, '─', t.border, bg, 0);
            }
        }
    }

    /// A page of a page control: no frame, the tab strip's underline bar along its top edge.
    fn tx_sheet(&mut self, app: &App, id: ComponentId, (c0, r0, c1, r1): Cells, t: &Tx) {
        if c1 - c0 < 3 || r1 - r0 < 3 {
            return;
        }
        let parent = app.control(id).and_then(|c| c.ctl().parent());
        let mark = self
            .tab_bars
            .iter()
            .rev()
            .find(|(p, _)| Some(*p) == parent)
            .and_then(|(_, m)| *m);
        for r in r0..r1 {
            for c in c0..c1 {
                let on_edge = c == c0 || c == c1 - 1 || r == r1 - 1;
                if r != r0
                    && on_edge
                    && self.in_clip(c, r)
                    && self
                        .grid
                        .get(c, r)
                        .is_some_and(|x| x.ch != ' ' && box_mask(x.ch) != 0)
                {
                    let bg = self.k_bg(c, r);
                    self.k_set(c, r, ' ', t.fg, bg, 0);
                }
            }
        }
        self.tx_bar(c0, c1, r0, mark, t);
    }
}
