//! The view's state, geometry (lazy layout, scrolling), hit testing and
//! selection.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use crate::app::App;
use crate::controls::*;
use crate::event::Event;
use crate::extra::codeedit::EditorTheme;
use crate::graphics::TextMetrics;
use crate::styles::tokens;
use crate::types::*;

use super::layout::*;
use super::link::LinkKind;
use super::model::*;

pub const SCROLL_BAR: i32 = 17;
const RIGHT_PAD: i32 = 8;

/// A position in the text: the item (message), its top-level block and the
/// character in the block's plain text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Pos {
    pub item: usize,
    pub block: usize,
    pub ch: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkArgs {
    pub url: String,
    pub kind: LinkKind,
    pub item: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ButtonArgs {
    pub action: Action,
    pub item: usize,
    pub block: usize,
    /// The code block's text.
    pub code: String,
    pub lang: String,
    pub path: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowArgs {
    pub item: usize,
    pub tag: u64,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct HoverArgs {
    /// The link under the pointer (empty: none).
    pub url: String,
}

/// What lies under a point.
#[derive(Clone, Debug, PartialEq)]
pub struct HitInfo {
    pub item: usize,
    pub block: usize,
    pub link: Option<String>,
    pub code: Option<String>,
    pub in_selection: bool,
    pub is_row: bool,
}

pub(super) enum Hit {
    None,
    Button {
        item: usize,
        block: usize,
        idx: usize,
    },
    HBar {
        item: usize,
        block: usize,
    },
    Text {
        pos: Pos,
        link: Option<(Rc<str>, usize, usize)>,
        on_text: bool,
        tag: u64,
        tip: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Press {
    Button(usize, usize, usize),
    Link,
    Row(usize, u64),
    Text,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Hover {
    pub button: Option<(usize, usize, usize)>,
    pub link: Option<(usize, usize, usize, usize)>,
    pub url: String,
    pub tip: String,
}

/// A link or button reachable with the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Focus {
    Link {
        item: usize,
        block: usize,
        leaf: usize,
        run: usize,
    },
    Button {
        item: usize,
        block: usize,
        idx: usize,
    },
}

pub(super) struct Vis {
    pub item: usize,
    pub block: usize,
    pub y: i32,
    pub laid: Rc<Laid>,
}

/// `MarkdownView`: see the module documentation.
pub struct MarkdownView {
    pub ctl: ControlBase,
    pub(super) items: Vec<MdDoc>,
    pub(super) theme: Option<EditorTheme>,
    pub(super) gutter: i32,
    pub(super) wrap_code: bool,
    pub(super) code_actions: u8,
    pub(super) top: Cell<i32>,
    pub(super) follow: Cell<bool>,
    pub(super) total: Cell<i32>,
    pub(super) bar: Cell<bool>,
    pub(super) env: RefCell<Option<Rc<Env>>>,
    pub(super) env_seq: Cell<u64>,
    pub(super) anchor: Option<Pos>,
    pub(super) caret: Option<Pos>,
    pub(super) dragging: bool,
    pub(super) press: Option<Press>,
    pub(super) clicks: (Option<Instant>, Point, u8),
    pub(super) hover: RefCell<Hover>,
    pub(super) focus: Option<Focus>,
    pub(super) hscroll: RefCell<HashMap<(usize, usize), i32>>,
    pub(super) hs_drag: Option<(usize, usize)>,
    /// Set by property changes made without an `App` at hand: the next paint recomputes the scroll bar.
    pub(super) stale: Cell<bool>,
    /// What the frame and its margin take on a grid of character cells (none on pixels), and the height of a cell.
    pub(super) inset: Cell<(i32, i32)>,
    pub(super) cell_h: Cell<i32>,
    /// `BasePath`: where relative links are resolved from (see `resolve_path`).
    pub(super) base_path: String,
    pub on_link: Event<LinkArgs>,
    pub on_button: Event<ButtonArgs>,
    pub on_row_click: Event<RowArgs>,
    pub on_hover_link: Event<HoverArgs>,
    pub on_selection_change: Event<()>,
}

impl std::fmt::Debug for MarkdownView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MarkdownView({} items)", self.items.len())
    }
}

impl Default for MarkdownView {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(400, 300);
        ctl.tab_stop = true;
        ctl.set_show_hint(true);
        MarkdownView {
            ctl,
            items: Vec::new(),
            theme: None,
            gutter: 0,
            wrap_code: true,
            code_actions: 0,
            top: Cell::new(0),
            follow: Cell::new(true),
            total: Cell::new(0),
            bar: Cell::new(false),
            env: RefCell::new(None),
            env_seq: Cell::new(0),
            anchor: None,
            caret: None,
            dragging: false,
            press: None,
            clicks: (None, Point::default(), 0),
            hover: RefCell::new(Hover::default()),
            focus: None,
            hscroll: RefCell::new(HashMap::new()),
            hs_drag: None,
            stale: Cell::new(false),
            inset: Cell::new((0, 0)),
            cell_h: Cell::new(0),
            base_path: String::new(),
            on_link: Event::new(),
            on_button: Event::new(),
            on_row_click: Event::new(),
            on_hover_link: Event::new(),
            on_selection_change: Event::new(),
        }
    }
}

/// The characters `a..b` of `s`.
pub fn char_slice(s: &str, a: usize, b: usize) -> &str {
    let mut it = s.char_indices();
    let start = it.by_ref().nth(a).map_or(s.len(), |(i, _)| i);
    if b <= a {
        return &s[start..start];
    }
    let end = if b == usize::MAX {
        s.len()
    } else {
        s[start..]
            .char_indices()
            .nth(b - a)
            .map_or(s.len(), |(i, _)| start + i)
    };
    &s[start..end]
}

impl MarkdownView {
    // ---- properties --------------------------------------------------------------

    /// Width of the left strip the host draws row glyphs in.
    pub fn gutter(&self) -> i32 {
        self.gutter
    }
    pub fn set_gutter(&mut self, g: i32) {
        if g != self.gutter {
            self.gutter = g.max(0);
            self.ctl.invalidate();
        }
    }
    /// Whether code lines wrap (else the block scrolls sideways).
    pub fn wrap_code(&self) -> bool {
        self.wrap_code
    }
    pub fn set_wrap_code(&mut self, v: bool) {
        self.wrap_code = v;
        self.ctl.invalidate();
    }
    /// Buttons of code blocks beyond Copy: bit 0 Insert, bit 1 Apply.
    pub fn set_code_actions(&mut self, bits: u8) {
        self.code_actions = bits;
        self.ctl.invalidate();
    }
    /// The colors of code and text (`None`: the light or dark default).
    pub fn set_theme(&mut self, t: EditorTheme) {
        self.ctl.set_color(t.background);
        self.theme = Some(t);
        self.ctl.invalidate();
    }
    pub fn theme(&self) -> EditorTheme {
        self.paint_theme()
    }
    pub(super) fn paint_theme(&self) -> EditorTheme {
        match &self.theme {
            Some(t) => t.clone(),
            None if crate::styles::is_dark() => EditorTheme::dark(),
            None => EditorTheme::light(),
        }
    }

    // ---- items --------------------------------------------------------------------

    /// Replaces the content: one document per message or row.  Documents
    /// that are the same objects as before keep their layout.
    pub fn set_items(&mut self, app: &mut App, items: Vec<MdDoc>) {
        // A selection in an item that changed is dropped.
        for p in [self.anchor, self.caret].into_iter().flatten() {
            let same = match (self.items.get(p.item), items.get(p.item)) {
                (Some(a), Some(b)) => Rc::ptr_eq(&a.0, &b.0),
                _ => false,
            };
            if !same {
                self.anchor = None;
                self.caret = None;
                break;
            }
        }
        if self.focus.is_some() {
            self.focus = None;
        }
        self.items = items;
        self.hscroll
            .borrow_mut()
            .retain(|(i, _), _| *i < self.items.len());
        self.sync(app);
    }

    /// The tints of the host's rows (tests).
    pub fn row_backgrounds(&self) -> Vec<Color> {
        self.items
            .iter()
            .filter_map(
                |d| match d.0.borrow().blocks.first().map(|b| (*b.block).clone()) {
                    Some(Block::Row(r)) => r.bg,
                    _ => None,
                },
            )
            .collect()
    }

    pub fn item_count(&self) -> usize {
        self.items.len()
    }

    pub fn item(&self, i: usize) -> Option<&MdDoc> {
        self.items.get(i)
    }

    /// Recomputes the scroll bar and follows the end when the view was there.
    pub fn sync(&mut self, app: &App) {
        self.sync_with(app.metrics());
        self.ctl.invalidate();
    }

    /// [`sync`](Self::sync) from a canvas or other metrics (a paint).
    pub(super) fn sync_with(&self, m: &dyn TextMetrics) {
        self.refresh_inset(m);
        let h = self.view_h();
        for _ in 0..2 {
            let env = self.env_for(m);
            let total = self.total_height(&env);
            self.total.set(total);
            let bar = total > h;
            if bar == self.bar.get() {
                break;
            }
            self.bar.set(bar);
        }
        let max = (self.total.get() - h).max(0);
        if self.follow.get() {
            self.top.set(max);
        } else {
            self.top.set(self.top.get().clamp(0, max));
        }
    }

    pub(super) fn view_h(&self) -> i32 {
        (self.ctl.height() - 2 * self.inset.get().1).max(1)
    }

    /// Learns whether this is a grid of character cells, and what its frame takes.
    pub(super) fn refresh_inset(&self, m: &dyn TextMetrics) {
        self.inset.set(crate::extra::cell_frame(
            m,
            self.ctl.width(),
            self.ctl.height(),
            1,
        ));
        self.cell_h.set(if m.whole_cells() {
            m.character_cell().map_or(0, |c| c.cy)
        } else {
            0
        });
    }

    /// Whether the view has a frame (on a grid of character cells), with its thumb on it.
    pub(super) fn framed(&self) -> bool {
        self.inset.get() != (0, 0)
    }

    // ---- scrolling ----------------------------------------------------------------

    /// The scrolled offset, the height shown and the height of all the content (what a scroll thumb shows).
    pub fn scroll_extent(&self) -> (i32, i32, i32) {
        (self.top.get(), self.view_h(), self.total.get())
    }
    pub fn top_offset(&self) -> i32 {
        self.top.get()
    }
    pub fn total_height_px(&self) -> i32 {
        self.total.get()
    }
    pub fn at_bottom(&self) -> bool {
        self.top.get() >= self.total.get() - self.view_h() - 2
    }
    /// Whether new content scrolls the view along (the user is at the end).
    pub fn following(&self) -> bool {
        self.follow.get()
    }
    pub fn scroll_to_end(&mut self) {
        self.follow.set(true);
        self.top.set((self.total.get() - self.view_h()).max(0));
        self.ctl.invalidate();
    }
    pub fn scroll_to_top(&mut self) {
        self.follow.set(false);
        self.top.set(0);
        self.ctl.invalidate();
    }
    pub fn scroll_by(&mut self, dy: i32) {
        let max = (self.total.get() - self.view_h()).max(0);
        // (On a grid of cells the view scrolls by whole rows.)
        let cy = self.cell_h.get();
        let to = self.top.get() + dy;
        self.top.set(
            (if cy > 0 {
                (to + cy / 2).div_euclid(cy) * cy
            } else {
                to
            })
            .clamp(0, max),
        );
        self.follow.set(self.top.get() >= max - 2);
        self.ctl.invalidate();
    }
    /// Scrolls so that `item` starts at the top.
    pub fn scroll_to_item(&mut self, app: &App, item: usize) {
        let env = self.env_for(app.metrics());
        let y: i32 = self
            .items
            .iter()
            .take(item)
            .map(|d| self.doc_h(&env, d))
            .sum();
        let max = (self.total.get() - self.view_h()).max(0);
        self.top.set(y.clamp(0, max));
        self.follow.set(false);
        self.ctl.invalidate();
    }

    /// Scrolls so that top-level block `block` of `item` starts at the top (a heading an anchor
    /// link names).  Blocks not laid out yet count with their estimated height: call again
    /// after the view painted once for the exact place.
    pub fn scroll_to_block(&mut self, app: &App, item: usize, block: usize) {
        let env = self.env_for(app.metrics());
        let mut y: i32 = self
            .items
            .iter()
            .take(item)
            .map(|d| self.doc_h(&env, d))
            .sum();
        if let Some(doc) = self.items.get(item) {
            doc.ensure_parsed();
            let d = doc.0.borrow();
            for i in 0..block.min(d.blocks.len()) {
                if i > 0 {
                    y += block_gap(&env, &d.blocks[i - 1].block, &d.blocks[i].block);
                }
                y += self.block_h(&env, &d.blocks[i]);
            }
            if block > 0 && block < d.blocks.len() {
                y += block_gap(&env, &d.blocks[block - 1].block, &d.blocks[block].block);
            }
        }
        let max = (self.total.get() - self.view_h()).max(0);
        self.top.set(y.clamp(0, max));
        self.follow.set(false);
        self.ctl.invalidate();
    }

    /// Scrolls to `px` from the top of the content (clamped).
    pub fn set_top_offset(&mut self, px: i32) {
        let max = (self.total.get() - self.view_h()).max(0);
        self.top.set(px.clamp(0, max));
        self.follow.set(false);
        self.ctl.invalidate();
    }

    // ---- layout -------------------------------------------------------------------

    pub(super) fn text_width_avail(&self) -> i32 {
        (self.ctl.width()
            - 2 * self.inset.get().0
            - self.gutter
            - RIGHT_PAD
            - if self.bar.get() && !self.framed() {
                SCROLL_BAR
            } else {
                0
            })
        .max(60)
    }

    pub(super) fn env_for(&self, m: &dyn TextMetrics) -> Rc<Env> {
        self.refresh_inset(m);
        let f = self.ctl.font();
        let tk = tokens::current();
        let ui_pt = if f.size > 0 {
            f.size
        } else {
            tokens::ui_font_pt().unwrap_or((tk.metrics.font_ui * 3 + 2) / 4)
        };
        let key = LayoutKey {
            width: self.text_width_avail(),
            font: f.name.clone(),
            ui_pt,
            mono_pt: ui_pt,
            compact: tk.density == tokens::Density::Compact,
            wrap_code: self.wrap_code,
            actions: self.code_actions,
            radius: tk.radius_medium,
        };
        if let Some(e) = self.env.borrow().as_ref()
            && e.key == key
        {
            return e.clone();
        }
        let id = self.env_seq.get() + 1;
        self.env_seq.set(id);
        let e = Rc::new(Env::new(m, key, id));
        *self.env.borrow_mut() = Some(e.clone());
        e
    }

    pub(super) fn block_h(&self, env: &Env, tb: &TopBlock) -> i32 {
        match &tb.laid {
            Some(l) if l.env == env.id => l.height,
            _ => estimate(env, tb),
        }
    }

    pub(super) fn doc_h(&self, env: &Env, doc: &MdDoc) -> i32 {
        let mut d = doc.0.borrow_mut();
        if let Some((id, rev, h)) = d.height_cache
            && id == env.id as i64
            && rev == d.rev
        {
            return h;
        }
        if !d.parsed {
            // Not in view yet: a guess from its size.
            let per_line = (env.key.width / env.cw_ui).max(8) as usize;
            let (bytes, lines) = d.weight;
            let h = ((bytes / per_line + lines / 2 + 1) as i32) * env.lh;
            d.height_cache = Some((env.id as i64, d.rev, h));
            return h;
        }
        let mut h = 0;
        for i in 0..d.blocks.len() {
            if i > 0 {
                h += block_gap(env, &d.blocks[i - 1].block, &d.blocks[i].block);
            }
            h += self.block_h(env, &d.blocks[i]);
        }
        d.height_cache = Some((env.id as i64, d.rev, h));
        h
    }

    pub(super) fn total_height(&self, env: &Env) -> i32 {
        self.items.iter().map(|d| self.doc_h(env, d)).sum()
    }

    pub(super) fn ensure_laid(
        &self,
        m: &dyn TextMetrics,
        env: &Env,
        doc: &MdDoc,
        bi: usize,
    ) -> Rc<Laid> {
        let mut d = doc.0.borrow_mut();
        if let Some(l) = &d.blocks[bi].laid
            && l.env == env.id
        {
            return l.clone();
        }
        let block = d.blocks[bi].block.clone();
        let shown = d.blocks[bi].shown;
        let laid = Rc::new(layout_block(m, env, &block, shown));
        d.blocks[bi].laid = Some(laid.clone());
        d.height_cache = None;
        laid
    }

    /// Lays out what is in view (keeping the content in place when a
    /// block above it turns out taller or shorter than estimated) and
    /// returns the visible blocks.
    pub(super) fn layout_view(&self, m: &dyn TextMetrics, env: &Env, h: i32) -> Vec<Vis> {
        for _ in 0..8 {
            let total = self.total_height(env);
            self.total.set(total);
            let max = (total - h).max(0);
            let mut top = self.top.get().clamp(0, max);
            if self.follow.get() {
                top = max;
            }
            self.top.set(top);
            let mut out = Vec::new();
            let mut y = -top;
            let mut moved = false;
            'items: for (i, doc) in self.items.iter().enumerate() {
                let ih = self.doc_h(env, doc);
                if y + ih <= 0 {
                    y += ih;
                    continue;
                }
                if y >= h {
                    break;
                }
                if !doc.0.borrow().parsed {
                    doc.ensure_parsed();
                    let after = self.doc_h(env, doc);
                    if after != ih && y < 0 {
                        self.top.set(top + after - ih);
                        moved = true;
                        break 'items;
                    }
                }
                let n = doc.block_count();
                for bi in 0..n {
                    if bi > 0 {
                        let g = {
                            let d = doc.0.borrow();
                            block_gap(env, &d.blocks[bi - 1].block, &d.blocks[bi].block)
                        };
                        y += g;
                    }
                    let (est, was_laid) = {
                        let d = doc.0.borrow();
                        let tb = &d.blocks[bi];
                        (
                            self.block_h(env, tb),
                            tb.laid.as_ref().is_some_and(|l| l.env == env.id),
                        )
                    };
                    if y + est <= 0 {
                        y += est;
                        continue;
                    }
                    if y >= h {
                        break 'items;
                    }
                    let laid = self.ensure_laid(m, env, doc, bi);
                    if !was_laid && laid.height != est && y < 0 {
                        self.top.set(top + laid.height - est);
                        moved = true;
                        break 'items;
                    }
                    let lh = laid.height;
                    out.push(Vis {
                        item: i,
                        block: bi,
                        y,
                        laid,
                    });
                    y += lh;
                }
            }
            // Following the end: what was laid out in view changed the
            // total, so the end is somewhere else.
            if self.follow.get() && self.total_height(env) != total {
                continue;
            }
            if !moved {
                return out;
            }
        }
        Vec::new()
    }

    /// The y of the top of `item` in the document.
    pub(super) fn item_top(&self, env: &Env, item: usize) -> i32 {
        self.items
            .iter()
            .take(item)
            .map(|d| self.doc_h(env, d))
            .sum()
    }

    pub(super) fn hs_offset(&self, item: usize, block: usize, laid: &Laid) -> i32 {
        if !laid.scrolls() {
            return 0;
        }
        let max = laid.content_w - laid.width;
        self.hscroll
            .borrow()
            .get(&(item, block))
            .copied()
            .unwrap_or(0)
            .clamp(0, max)
    }

    // ---- text geometry --------------------------------------------------------------

    /// The x (relative to the leaf) of character `ch` of the leaf.
    pub(super) fn x_of(&self, m: &dyn TextMetrics, env: &Env, leaf: &Leaf, ch: usize) -> i32 {
        for run in &leaf.runs {
            if ch >= run.c0 && ch <= run.c1 {
                let k = ch - run.c0;
                if k == 0 {
                    return run.x;
                }
                if k == run.c1 - run.c0 {
                    return run.x + run.w;
                }
                if matches!(run.style.face, Face::Mono | Face::MonoBold) {
                    return run.x + k as i32 * env.cw;
                }
                return run.x
                    + m.text_width(char_slice(&run.text, 0, k), env.fonts.get(run.style.face));
            }
        }
        leaf.runs.last().map_or(0, |r| r.x + r.w)
    }

    /// The leaf-relative character nearest to `rel` pixels from the leaf's left.
    pub(super) fn char_at(&self, m: &dyn TextMetrics, env: &Env, leaf: &Leaf, rel: i32) -> usize {
        if rel <= 0 || leaf.runs.is_empty() {
            return 0;
        }
        for run in &leaf.runs {
            if rel < run.x + run.w {
                let n = run.c1 - run.c0;
                let r = rel - run.x;
                if matches!(run.style.face, Face::Mono | Face::MonoBold) {
                    return run.c0 + (((r + env.cw / 2) / env.cw.max(1)) as usize).min(n);
                }
                let font = env.fonts.get(run.style.face);
                let (mut lo, mut hi) = (0usize, n);
                while lo < hi {
                    let mid = (lo + hi).div_ceil(2);
                    if m.text_width(char_slice(&run.text, 0, mid), font) <= r {
                        lo = mid;
                    } else {
                        hi = mid - 1;
                    }
                }
                if lo < n {
                    let a = m.text_width(char_slice(&run.text, 0, lo), font);
                    let b = m.text_width(char_slice(&run.text, 0, lo + 1), font);
                    if r - a > b - r {
                        lo += 1;
                    }
                }
                return run.c0 + lo;
            }
        }
        leaf.runs.last().map_or(0, |r| r.c1)
    }

    /// What lies at client point (x, y); `nearest`: a point outside any
    /// text maps to the closest text position (dragging).
    pub(super) fn hit(&self, m: &dyn TextMetrics, x: i32, y: i32, nearest: bool) -> Hit {
        if self.items.is_empty() {
            return Hit::None;
        }
        let env = self.env_for(m);
        let vis = self.layout_view(m, &env, self.view_h());
        if vis.is_empty() {
            return Hit::None;
        }
        let gx = self.gutter;
        // The block under y, or the nearest one.
        let mut pick: Option<(&Vis, bool)> = None;
        for v in &vis {
            if y >= v.y && y < v.y + v.laid.height {
                pick = Some((v, true));
                break;
            }
        }
        if pick.is_none() {
            if !nearest {
                return Hit::None;
            }
            let mut best: Option<(&Vis, i32)> = None;
            for v in &vis {
                let d = if y < v.y {
                    v.y - y
                } else {
                    y - (v.y + v.laid.height)
                };
                if best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((v, d));
                }
            }
            pick = best.map(|(v, _)| (v, false));
        }
        let Some((v, inside)) = pick else {
            return Hit::None;
        };
        let laid = &v.laid;
        let ly = y - v.y;
        if inside {
            let lxn = x - gx;
            for (i, b) in laid.buttons.iter().enumerate() {
                if b.r.contains(Point::new(lxn, ly)) {
                    return Hit::Button {
                        item: v.item,
                        block: v.block,
                        idx: i,
                    };
                }
            }
            if laid.scrolls() && ly >= laid.height - 8 {
                return Hit::HBar {
                    item: v.item,
                    block: v.block,
                };
            }
        }
        let hs = self.hs_offset(v.item, v.block, laid);
        let lx_of = |scroll: bool| x - gx + if scroll { hs } else { 0 };
        let (tag, tip) = laid.row.clone().unwrap_or((0, String::new()));
        // The leaf at (or nearest to) the point.
        let mut best: Option<(usize, i32)> = None;
        for (i, leaf) in laid.leaves.iter().enumerate() {
            let d = if ly < leaf.y {
                leaf.y - ly
            } else if ly >= leaf.y + leaf.h {
                ly - (leaf.y + leaf.h) + 1
            } else {
                0
            };
            if best.is_none_or(|(_, bd)| d < bd) {
                best = Some((i, d));
                if d == 0 {
                    break;
                }
            }
        }
        let Some((li, d)) = best else {
            return Hit::Text {
                pos: Pos {
                    item: v.item,
                    block: v.block,
                    ch: 0,
                },
                link: None,
                on_text: false,
                tag,
                tip,
            };
        };
        let leaf = &laid.leaves[li];
        let lx = lx_of(leaf.scroll);
        if !inside && !nearest {
            return Hit::None;
        }
        // Outside the block above or below it: the block's start or end.
        if !inside {
            let ch = if y < v.y { 0 } else { laid.nchars };
            return Hit::Text {
                pos: Pos {
                    item: v.item,
                    block: v.block,
                    ch,
                },
                link: None,
                on_text: false,
                tag,
                tip,
            };
        }
        let ch_in = self.char_at(m, &env, leaf, lx - leaf.x);
        let on_text = d == 0 && lx >= leaf.x && lx <= leaf.x + leaf.w;
        let mut link = None;
        if on_text {
            for (ri, run) in leaf.runs.iter().enumerate() {
                if lx - leaf.x >= run.x
                    && lx - leaf.x < run.x + run.w
                    && let Some(u) = &run.style.link
                {
                    link = Some((u.clone(), li, ri));
                }
            }
        }
        let ch = if leaf.draw {
            leaf.start + ch_in
        } else {
            leaf.start
        };
        Hit::Text {
            pos: Pos {
                item: v.item,
                block: v.block,
                ch: ch.min(laid.nchars),
            },
            link,
            on_text,
            tag,
            tip,
        }
    }

    // ---- selection ------------------------------------------------------------------

    pub fn has_selection(&self) -> bool {
        matches!(self.selection(), Some((a, b)) if a != b)
    }

    /// The selection, ordered.
    pub fn selection(&self) -> Option<(Pos, Pos)> {
        let (a, b) = (self.anchor?, self.caret?);
        Some(if a <= b { (a, b) } else { (b, a) })
    }

    pub fn set_selection(&mut self, a: Pos, b: Pos) {
        self.anchor = Some(a);
        self.caret = Some(b);
        self.ctl.invalidate();
    }

    pub fn clear_selection(&mut self) {
        self.anchor = None;
        self.caret = None;
        self.ctl.invalidate();
    }

    pub fn select_all(&mut self, app: &App) {
        if self.items.is_empty() {
            return;
        }
        let li = self.items.len() - 1;
        let lb = self.items[li].block_count().saturating_sub(1);
        let env = self.env_for(app.metrics());
        let n = self
            .ensure_laid(app.metrics(), &env, &self.items[li], lb)
            .nchars;
        self.anchor = Some(Pos {
            item: 0,
            block: 0,
            ch: 0,
        });
        self.caret = Some(Pos {
            item: li,
            block: lb,
            ch: n,
        });
        self.ctl.invalidate();
    }

    fn block_plain(&self, m: &dyn TextMetrics, env: &Env, item: usize, block: usize) -> Rc<Laid> {
        self.ensure_laid(m, env, &self.items[item], block)
    }

    /// The selected text as the user sees it (blocks apart by blank lines).
    pub fn selected_text(&self, app: &App) -> String {
        match self.selection() {
            Some((a, b)) if a != b => self.text_between(app.metrics(), a, b),
            _ => String::new(),
        }
    }

    pub(super) fn text_between(&self, m: &dyn TextMetrics, a: Pos, b: Pos) -> String {
        let env = self.env_for(m);
        let mut out = String::new();
        for (item, doc) in self
            .items
            .iter()
            .enumerate()
            .take(b.item.saturating_add(1))
            .skip(a.item)
        {
            let n = doc.block_count();
            let (b0, b1) = (
                if item == a.item { a.block } else { 0 },
                if item == b.item {
                    b.block
                } else {
                    n.saturating_sub(1)
                },
            );
            if item > a.item {
                out.push('\n');
            }
            for bi in b0..=b1.min(n.saturating_sub(1)) {
                let laid = self.block_plain(m, &env, item, bi);
                let from = if item == a.item && bi == a.block {
                    a.ch
                } else {
                    0
                };
                let to = if item == b.item && bi == b.block {
                    b.ch
                } else {
                    usize::MAX
                };
                if bi > b0 {
                    out.push_str(if doc.is_row() { "\n" } else { "\n\n" });
                }
                out.push_str(char_slice(&laid.plain, from, to));
            }
        }
        out
    }

    /// The markdown source of the blocks the selection touches.
    pub fn selected_markdown(&self) -> String {
        let Some((a, b)) = self.selection() else {
            return String::new();
        };
        if a == b {
            return String::new();
        }
        let mut parts: Vec<String> = Vec::new();
        for (item, doc) in self
            .items
            .iter()
            .enumerate()
            .take(b.item.saturating_add(1))
            .skip(a.item)
        {
            if doc.is_row() {
                parts.push(doc.text());
                continue;
            }
            let n = doc.block_count();
            let (b0, b1) = (
                if item == a.item { a.block } else { 0 },
                if item == b.item {
                    b.block
                } else {
                    n.saturating_sub(1)
                },
            );
            for bi in b0..=b1.min(n.saturating_sub(1)) {
                parts.push(doc.source(bi));
            }
        }
        parts.join("\n\n")
    }

    /// The markdown source of message `i`.
    pub fn item_markdown(&self, i: usize) -> String {
        self.items.get(i).map(|d| d.text()).unwrap_or_default()
    }

    /// The plain text of message `i` (laid out on demand).
    pub fn item_plain(&self, app: &App, i: usize) -> String {
        let Some(doc) = self.items.get(i) else {
            return String::new();
        };
        let n = doc.block_count();
        if n == 0 {
            return String::new();
        }
        let m = app.metrics();
        let env = self.env_for(m);
        let last = self.ensure_laid(m, &env, doc, n - 1).nchars;
        self.text_between(
            m,
            Pos {
                item: i,
                block: 0,
                ch: 0,
            },
            Pos {
                item: i,
                block: n - 1,
                ch: last,
            },
        )
    }

    /// The text of the whole view, as plain text.
    pub fn plain_text(&self, app: &App) -> String {
        let mut out = String::new();
        for i in 0..self.items.len() {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(&self.item_plain(app, i));
        }
        out
    }

    /// The markdown source of the whole view.
    pub fn markdown_source(&self) -> String {
        let mut out = String::new();
        for (i, d) in self.items.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(&d.text());
        }
        out
    }

    /// Copies the selection (plain text, or the markdown source).
    pub fn copy(&mut self, app: &mut App, markdown: bool) -> bool {
        let t = if markdown {
            self.selected_markdown()
        } else {
            self.selected_text(app)
        };
        if t.is_empty() {
            return false;
        }
        app.set_clipboard_text(&t);
        true
    }

    /// Selects the word or the paragraph around `p`.
    pub(super) fn select_unit(&mut self, app: &App, p: Pos, count: u8) {
        let m = app.metrics();
        let env = self.env_for(m);
        let laid = self.block_plain(m, &env, p.item, p.block);
        let chars: Vec<char> = laid.plain.chars().collect();
        let at = p.ch.min(chars.len());
        let (s, e) = if count >= 3 {
            let s = chars[..at]
                .iter()
                .rposition(|c| *c == '\n')
                .map_or(0, |i| i + 1);
            let e = chars[at..]
                .iter()
                .position(|c| *c == '\n')
                .map_or(chars.len(), |i| at + i);
            (s, e)
        } else {
            let word = |c: char| c.is_alphanumeric() || c == '_';
            let on = chars
                .get(at)
                .copied()
                .or_else(|| at.checked_sub(1).and_then(|i| chars.get(i).copied()));
            match on {
                Some(c) if word(c) => {
                    let mut s = at.min(chars.len().saturating_sub(1));
                    if !word(chars[s]) && s > 0 {
                        s -= 1;
                    }
                    let mut e = s;
                    while s > 0 && word(chars[s - 1]) {
                        s -= 1;
                    }
                    while e < chars.len() && word(chars[e]) {
                        e += 1;
                    }
                    (s, e)
                }
                Some(c) if !c.is_whitespace() => (
                    at.min(chars.len().saturating_sub(1)),
                    (at + 1).min(chars.len()),
                ),
                _ => (at, at),
            }
        };
        self.anchor = Some(Pos { ch: s, ..p });
        self.caret = Some(Pos { ch: e, ..p });
    }

    /// What is at a client point (for menus).
    pub fn hit_info(&self, app: &App, x: i32, y: i32) -> Option<HitInfo> {
        match self.hit(app.metrics(), x, y, false) {
            Hit::Text { pos, link, tag, .. } => {
                let doc = self.items.get(pos.item)?;
                let code = {
                    let env = self.env_for(app.metrics());
                    let l = self.ensure_laid(app.metrics(), &env, doc, pos.block);
                    l.code.clone()
                };
                let in_selection = self
                    .selection()
                    .is_some_and(|(a, b)| a != b && pos >= a && pos <= b);
                Some(HitInfo {
                    item: pos.item,
                    block: pos.block,
                    link: link.map(|l| l.0.to_string()),
                    code,
                    in_selection,
                    is_row: tag != 0 || doc.is_row(),
                })
            }
            Hit::Button { item, block, .. } | Hit::HBar { item, block } => {
                let doc = self.items.get(item)?;
                let env = self.env_for(app.metrics());
                let l = self.ensure_laid(app.metrics(), &env, doc, block);
                Some(HitInfo {
                    item,
                    block,
                    link: None,
                    code: l.code.clone(),
                    in_selection: false,
                    is_row: false,
                })
            }
            Hit::None => None,
        }
    }

    /// The text of code block `block` of `item`.
    pub fn code_of(&self, app: &App, item: usize, block: usize) -> Option<String> {
        let doc = self.items.get(item)?;
        if block >= doc.block_count() {
            return None;
        }
        let env = self.env_for(app.metrics());
        self.ensure_laid(app.metrics(), &env, doc, block)
            .code
            .clone()
    }

    /// Reveals more of a long code block or table.
    pub fn show_more(&mut self, item: usize, block: usize) {
        if let Some(doc) = self.items.get(item) {
            let mut d = doc.0.borrow_mut();
            if let Some(tb) = d.blocks.get_mut(block) {
                let cur = if tb.shown == 0 {
                    if matches!(&*tb.block, Block::Table { .. }) {
                        TABLE_CAP
                    } else {
                        CODE_CAP
                    }
                } else {
                    tb.shown
                };
                tb.shown = cur + MORE_STEP;
                tb.laid = None;
            }
            d.height_cache = None;
        }
        self.ctl.invalidate();
    }

    // ---- keyboard focus targets ----------------------------------------------------

    /// The links and buttons in the laid-out blocks, in reading order.
    pub(super) fn focusables(&self, env: &Env) -> Vec<Focus> {
        let mut out = Vec::new();
        for (item, doc) in self.items.iter().enumerate() {
            let d = doc.0.borrow();
            for (block, tb) in d.blocks.iter().enumerate() {
                let Some(l) = tb.laid.as_ref().filter(|l| l.env == env.id) else {
                    continue;
                };
                for (li, leaf) in l.leaves.iter().enumerate() {
                    for (ri, run) in leaf.runs.iter().enumerate() {
                        if run.style.link.is_some() {
                            out.push(Focus::Link {
                                item,
                                block,
                                leaf: li,
                                run: ri,
                            });
                        }
                    }
                }
                for idx in 0..l.buttons.len() {
                    out.push(Focus::Button { item, block, idx });
                }
            }
        }
        out
    }

    /// The document y of the top of block `block` of `item`.
    pub(super) fn block_top(&self, env: &Env, item: usize, block: usize) -> i32 {
        let mut y = self.item_top(env, item);
        self.items[item].ensure_parsed();
        let d = self.items[item].0.borrow();
        for bi in 0..block.min(d.blocks.len()) {
            if bi > 0 {
                y += block_gap(env, &d.blocks[bi - 1].block, &d.blocks[bi].block);
            }
            y += self.block_h(env, &d.blocks[bi]);
        }
        if block > 0 && block < d.blocks.len() {
            y += block_gap(env, &d.blocks[block - 1].block, &d.blocks[block].block);
        }
        y
    }
}
