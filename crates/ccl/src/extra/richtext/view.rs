//! `RichView`: a read-only, custom-drawn view of a rich-text document
//! (RTF), with links, selection, copy and scrolling.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use crate::app::App;
use crate::component::Component;
use crate::controls::{Control, ControlBase, EditCommand, PaintInfo};
use crate::event::Event;
use crate::graphics::{Canvas, Image, ImageFilter, TextMetrics};
use crate::messages::*;
use crate::styles::tokens;
use crate::types::*;

use super::layout::{Laid, LayoutKey, Layouter, Line};
use super::model::*;
use super::{rtf_read, rtf_write};

const BAR: i32 = 12;

/// `OnLinkClick`: a hyperlink was clicked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RichLinkArgs {
    pub url: String,
    /// Set by the handler when it opened the link.
    pub handled: bool,
}

/// `RichView`: see the module documentation.
pub struct RichView {
    pub ctl: ControlBase,
    doc: Rc<RtfDoc>,
    laid: RefCell<Option<Rc<Laid>>>,
    images: RefCell<HashMap<usize, Option<Rc<Image>>>>,
    scroll: Cell<i32>,
    zoom: i32,
    word_wrap: bool,
    anchor: usize,
    caret: usize,
    dragging: bool,
    bar_drag: Option<i32>,
    /// What the frame and its margin take on a grid of character cells (none on pixels), and the height of a cell.
    inset: Cell<(i32, i32)>,
    cell_h: Cell<i32>,
    press_link: Option<Rc<str>>,
    hover_link: Option<Rc<str>>,
    pub on_link_click: Event<RichLinkArgs>,
    pub on_selection_change: Event<()>,
}

impl std::fmt::Debug for RichView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RichView({} blocks)", self.doc.blocks.len())
    }
}

impl Default for RichView {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(300, 200);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.set_parent_color(false);
        ctl.set_show_hint(true);
        RichView {
            ctl,
            doc: Rc::new(RtfDoc::default()),
            laid: RefCell::new(None),
            images: RefCell::new(HashMap::new()),
            scroll: Cell::new(0),
            zoom: 100,
            word_wrap: true,
            anchor: 0,
            caret: 0,
            dragging: false,
            bar_drag: None,
            inset: Cell::new((0, 0)),
            cell_h: Cell::new(0),
            press_link: None,
            hover_link: None,
            on_link_click: Event::new(),
            on_selection_change: Event::new(),
        }
    }
}

impl RichView {
    // ---- content -----------------------------------------------------------------

    /// The document.
    pub fn document(&self) -> &RtfDoc {
        &self.doc
    }

    /// Shows `doc`.
    pub fn set_document(&mut self, doc: RtfDoc) {
        self.doc = Rc::new(doc);
        self.images.borrow_mut().clear();
        self.content_changed();
    }

    fn content_changed(&mut self) {
        *self.laid.borrow_mut() = None;
        self.anchor = 0;
        self.caret = 0;
        self.scroll.set(0);
        self.ctl.invalidate();
    }

    /// Loads RTF.  Text that is not RTF is shown as plain text.
    pub fn load_rtf(&mut self, rtf: &str) {
        match rtf_read::parse(rtf) {
            Ok(d) => self.set_document(d),
            Err(_) => self.set_text(rtf),
        }
    }

    /// The document as RTF.
    pub fn rtf(&self) -> String {
        rtf_write::write(&self.doc)
    }

    /// The text without formatting.
    pub fn text(&self) -> String {
        self.doc.plain_text()
    }

    pub fn set_text(&mut self, t: &str) {
        self.set_document(RtfDoc::from_plain(t));
    }

    /// Loads an RTF file, or a plain text file.
    pub fn load_from_file(&mut self, path: &Path) -> std::io::Result<()> {
        let bytes = std::fs::read(path)?;
        let rtf = std::str::from_utf8(&bytes)
            .map(rtf_read::is_rtf)
            .unwrap_or_else(|_| bytes.starts_with(b"{\\rtf"));
        if rtf {
            match rtf_read::parse_bytes(&bytes) {
                Ok(d) => {
                    self.set_document(d);
                    return Ok(());
                }
                Err(e) => return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, e)),
            }
        }
        self.set_text(&String::from_utf8_lossy(&bytes));
        Ok(())
    }

    /// Saves as RTF (plain text for a `.txt` name).
    pub fn save_to_file(&self, path: &Path) -> std::io::Result<()> {
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("txt"))
        {
            crate::fsutil::write_atomic(path, self.text().as_bytes())
        } else {
            crate::fsutil::write_atomic(path, self.rtf().as_bytes())
        }
    }

    pub fn zoom(&self) -> i32 {
        self.zoom
    }
    pub fn set_zoom(&mut self, z: i32) {
        let z = z.clamp(25, 500);
        if z != self.zoom {
            self.zoom = z;
            *self.laid.borrow_mut() = None;
            self.ctl.invalidate();
        }
    }
    pub fn word_wrap(&self) -> bool {
        self.word_wrap
    }
    pub fn set_word_wrap(&mut self, v: bool) {
        if v != self.word_wrap {
            self.word_wrap = v;
            *self.laid.borrow_mut() = None;
            self.ctl.invalidate();
        }
    }

    /// The links in reading order: (text, target).
    pub fn links(&self) -> Vec<(String, String)> {
        self.doc.links()
    }

    // ---- layout ------------------------------------------------------------------

    /// Learns whether this is a grid of character cells, and what its frame takes.
    fn refresh_inset(&self, m: &dyn TextMetrics) {
        self.inset.set(crate::extra::cell_frame(
            m,
            self.ctl.width(),
            self.inner_h(),
            1,
        ));
        self.cell_h.set(if m.whole_cells() {
            m.character_cell().map_or(0, |c| c.cy)
        } else {
            0
        });
    }

    /// Whether the view has a frame (on a grid of character cells), with its thumb on it.
    fn framed(&self) -> bool {
        self.inset.get() != (0, 0)
    }

    /// The size inside the frame and its margin.
    fn inner_w(&self) -> i32 {
        self.ctl.width() - 2 * self.inset.get().0
    }
    fn inner_h(&self) -> i32 {
        self.ctl.height() - 2 * self.inset.get().1
    }

    /// The offset shown, the height shown and the height of all the content, in pixels (what a scroll thumb shows, as
    /// of the last paint).
    pub fn scroll_extent(&self) -> (i32, i32, i32) {
        (
            self.scroll.get(),
            self.inner_h(),
            self.laid.borrow().as_ref().map_or(0, |l| l.height),
        )
    }

    fn key(&self, bar: bool) -> LayoutKey {
        let f = self.ctl.font();
        let tk = tokens::current();
        let pt = if f.size > 0 {
            f.size
        } else {
            tokens::ui_font_pt().unwrap_or((tk.metrics.font_ui * 3 + 2) / 4)
        };
        let wrap_w = (self.inner_w() - if bar && !self.framed() { BAR } else { 0 }).max(40);
        LayoutKey {
            width: if self.word_wrap { wrap_w } else { 100_000 },
            zoom: self.zoom,
            font: f.name.clone(),
            pt,
            wrap: self.word_wrap,
        }
    }

    fn lay(&self, m: &dyn TextMetrics, key: LayoutKey) -> Laid {
        let images = &self.images;
        let mut load = |p: &Rc<Picture>| -> Option<Rc<Image>> {
            let id = Rc::as_ptr(p) as usize;
            if let Some(i) = images.borrow().get(&id) {
                return i.clone();
            }
            let img = match p.format {
                PicFormat::Png | PicFormat::Jpeg => {
                    crate::picture::decode(&p.data).ok().map(Rc::new)
                }
                _ => None,
            };
            images.borrow_mut().insert(id, img.clone());
            img
        };
        Layouter::new(m, key, &mut load).run(&self.doc)
    }

    /// The layout for the current size (made again when the size or font changed).
    pub(super) fn laid(&self, m: &dyn TextMetrics) -> Rc<Laid> {
        self.refresh_inset(m);
        let h = self.inner_h();
        for bar in [false, true] {
            let key = self.key(bar);
            let cached = self.laid.borrow().clone();
            let l = match cached {
                Some(l) if l.key == key => l,
                _ => {
                    let l = Rc::new(self.lay(m, key));
                    *self.laid.borrow_mut() = Some(l.clone());
                    l
                }
            };
            if bar || l.height <= h {
                self.scroll
                    .set(self.scroll.get().clamp(0, (l.height - h).max(0)));
                return l;
            }
        }
        unreachable!()
    }

    /// Whether the scroll bar shows.
    fn has_bar(&self, laid: &Laid) -> bool {
        laid.height > self.inner_h()
    }

    pub fn content_height(&self, app: &App) -> i32 {
        self.laid(app.metrics()).height
    }

    pub fn scroll_pos(&self) -> i32 {
        self.scroll.get()
    }

    pub fn scroll_to(&mut self, app: &App, y: i32) {
        let l = self.laid(app.metrics());
        self.scroll
            .set(y.clamp(0, (l.height - self.inner_h()).max(0)));
        self.ctl.invalidate();
    }

    pub fn scroll_by(&mut self, app: &App, dy: i32) {
        self.scroll_to(app, self.scroll.get() + dy);
    }

    /// The character offset in the plain text of the first match of
    /// `text` (ignoring case).
    pub fn find_text(&self, app: &App, text: &str) -> Option<usize> {
        let l = self.laid(app.metrics());
        let needle: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
        if needle.is_empty() {
            return Some(0);
        }
        // Lowercasing may change the number of characters (`İ`): each
        // lowercased one remembers the offset of the one it came from.
        let mut hay: Vec<char> = Vec::with_capacity(l.plain.len());
        let mut from: Vec<usize> = Vec::with_capacity(l.plain.len());
        for (i, c) in l.plain.chars().enumerate() {
            for lc in c.to_lowercase() {
                hay.push(lc);
                from.push(i);
            }
        }
        hay.windows(needle.len())
            .position(|w| w == needle.as_slice())
            .map(|k| from[k])
    }

    // ---- selection ---------------------------------------------------------------

    pub fn has_selection(&self) -> bool {
        self.anchor != self.caret
    }

    /// The selection as character offsets in the text shown (start, end).
    pub fn selection(&self) -> (usize, usize) {
        (self.anchor.min(self.caret), self.anchor.max(self.caret))
    }

    pub fn select(&mut self, start: usize, end: usize) {
        self.anchor = start;
        self.caret = end;
        self.ctl.invalidate();
    }

    pub fn select_all(&mut self, app: &App) {
        let l = self.laid(app.metrics());
        self.anchor = 0;
        self.caret = l.plain.chars().count();
        self.ctl.invalidate();
    }

    pub fn clear_selection(&mut self) {
        self.anchor = self.caret;
        self.ctl.invalidate();
    }

    /// The selected text as shown (pictures leave nothing).
    pub fn selected_text(&self, app: &App) -> String {
        let (a, b) = self.selection();
        if a == b {
            return String::new();
        }
        let l = self.laid(app.metrics());
        l.plain
            .chars()
            .skip(a)
            .take(b - a)
            .filter(|c| *c != '\u{fffc}')
            .collect()
    }

    /// The selection as RTF (what is selected keeps its character formatting;
    /// tables come out as paragraphs).
    pub fn selected_rtf(&self, app: &App) -> String {
        let (a, b) = self.selection();
        if a == b {
            return String::new();
        }
        let l = self.laid(app.metrics());
        let mut doc = RtfDoc::default();
        let mut cur: Option<Para> = None;
        for line in &l.lines {
            if line.end <= a && !(line.start == line.end && line.start == a) || line.start >= b {
                continue;
            }
            if line.first
                && let Some(p) = cur.take()
            {
                doc.blocks.push(Block::Para(p));
            }
            let p = cur.get_or_insert_with(Para::default);
            for s in &line.segs {
                let (s0, s1) = (s.start.max(a), (s.start + s.n).min(b));
                if s0 >= s1 || s.pic.is_some() {
                    continue;
                }
                let part: String = s.text.chars().skip(s0 - s.start).take(s1 - s0).collect();
                let style = CharStyle {
                    font: Some(s.font.name.clone()).filter(|n| n != "default"),
                    size: 0.0,
                    bold: s.font.style.contains(FontStyle::Bold),
                    italic: s.font.style.contains(FontStyle::Italic),
                    underline: s.link.is_none() && s.font.style.contains(FontStyle::Underline),
                    strike: s.font.style.contains(FontStyle::StrikeOut),
                    script: 0,
                    color: s.color,
                    back: s.back,
                    link: s.link.clone(),
                    hidden: false,
                };
                p.push_text(&part, &style);
            }
        }
        if let Some(p) = cur.take() {
            doc.blocks.push(Block::Para(p));
        }
        rtf_write::write(&doc)
    }

    /// Copies the selection: plain text, with RTF beside it.
    pub fn copy(&self, app: &mut App) -> bool {
        let t = self.selected_text(app);
        if t.is_empty() {
            return false;
        }
        let rtf = self.selected_rtf(app);
        app.set_clipboard_data(&[("text/plain", t.as_bytes()), ("text/rtf", rtf.as_bytes())]);
        true
    }

    fn fire_selection(&mut self, app: &mut App) {
        crate::fire!(self.on_selection_change, app, self, &mut ());
    }

    // ---- hit testing -------------------------------------------------------------

    /// The line and segment at a point (content space `x`, `y` already scrolled).
    fn hit_line<'a>(&self, l: &'a Laid, x: i32, y: i32) -> Option<&'a Line> {
        let mut best: Option<(&Line, i64)> = None;
        for line in &l.lines {
            let dy = if y < line.y {
                (line.y - y) as i64
            } else if y >= line.y + line.h {
                (y - (line.y + line.h) + 1) as i64
            } else {
                0
            };
            let dx = if x < line.col.0 {
                (line.col.0 - x) as i64
            } else if x >= line.col.1 {
                (x - line.col.1 + 1) as i64
            } else {
                0
            };
            let d = dy * 4096 + dx;
            if best.is_none_or(|(_, bd)| d < bd) {
                best = Some((line, d));
            }
        }
        best.map(|(l, _)| l)
    }

    /// The character offset nearest to a point of the client area.
    pub(super) fn offset_at(&self, m: &dyn TextMetrics, x: i32, y: i32) -> usize {
        let l = self.laid(m);
        let cy = y + self.scroll.get();
        let Some(line) = self.hit_line(&l, x, cy) else {
            return 0;
        };
        let Some(first) = line.segs.first() else {
            return line.start;
        };
        if x <= first.x {
            return line.start;
        }
        for s in &line.segs {
            if x < s.x + s.w {
                if s.pic.is_some() || s.n <= 1 {
                    return if x < s.x + s.w / 2 {
                        s.start
                    } else {
                        s.start + s.n
                    };
                }
                let mut prev = 0;
                for (k, (bi, ch)) in s.text.char_indices().enumerate() {
                    let end = bi + ch.len_utf8();
                    let w = m.text_width(&s.text[..end], &s.font);
                    if x < s.x + (prev + w) / 2 {
                        return s.start + k;
                    }
                    prev = w;
                }
                return s.start + s.n;
            }
        }
        // Past the last segment: before its line break.
        let last = line.segs.last().map_or(line.end, |s| s.start + s.n);
        if line.segs.last().is_some_and(|s| s.text == "\n") {
            last - 1
        } else {
            last
        }
    }

    fn link_at(&self, m: &dyn TextMetrics, x: i32, y: i32) -> Option<Rc<str>> {
        let l = self.laid(m);
        let cy = y + self.scroll.get();
        for line in &l.lines {
            if cy < line.y || cy >= line.y + line.h {
                continue;
            }
            for s in &line.segs {
                if let Some(u) = &s.link
                    && x >= s.x
                    && x < s.x + s.w
                {
                    return Some(u.clone());
                }
            }
        }
        None
    }

    fn on_bar(&self, laid: &Laid, x: i32) -> bool {
        !self.framed() && self.has_bar(laid) && x >= self.ctl.width() - BAR
    }

    fn thumb(&self, laid: &Laid) -> (i32, i32) {
        let h = self.inner_h();
        let total = laid.height.max(1);
        let th = (h * h / total).clamp(16, h);
        let top = (h - th) * self.scroll.get() / (total - h).max(1);
        (top, th)
    }
}

crate::impl_component!(RichView, class = "RichView", control = ctl);

impl Component for RichView {}

impl Control for RichView {
    fn accepts_children(&self) -> bool {
        false
    }
    fn handles_edit_commands(&self) -> bool {
        true
    }
    fn edit_command_enabled(&self, cmd: EditCommand) -> bool {
        match cmd {
            EditCommand::Copy => self.has_selection(),
            EditCommand::SelectAll => !self.doc.blocks.is_empty(),
            _ => false,
        }
    }
    fn edit_command(&mut self, app: &mut App, cmd: EditCommand) -> bool {
        match cmd {
            EditCommand::Copy => self.copy(app),
            EditCommand::SelectAll => {
                self.select_all(app);
                self.fire_selection(app);
                true
            }
            _ => false,
        }
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
                | VirtualKey::HOME
                | VirtualKey::END
        )
    }
    fn resize(&mut self, app: &mut App) {
        *self.laid.borrow_mut() = None;
        crate::fire!(self.ctl.on_resize, app, self, &mut ());
    }
    fn font_changed(&mut self, _app: &mut App) {
        *self.laid.borrow_mut() = None;
        self.ctl.invalidate();
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let h = self.inner_h();
        let is = |c: char| key == VirtualKey::from_char(c);
        if ctrl && is('c') {
            if self.copy(app) {
                args.key = None;
            }
            return;
        }
        if ctrl && is('a') {
            self.select_all(app);
            self.fire_selection(app);
            args.key = None;
            return;
        }
        let line = tokens::current().metrics.font_ui.max(12) * 2;
        match key {
            VirtualKey::UP => self.scroll_by(app, -line),
            VirtualKey::DOWN => self.scroll_by(app, line),
            VirtualKey::PRIOR => self.scroll_by(app, -(h - line).max(line)),
            VirtualKey::NEXT => self.scroll_by(app, (h - line).max(line)),
            VirtualKey::HOME => self.scroll_to(app, 0),
            VirtualKey::END => self.scroll_to(app, i32::MAX / 2),
            _ => return,
        }
        args.key = None;
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        args.x -= self.inset.get().0;
        args.y -= self.inset.get().1;
        if args.button != MouseButton::Left {
            return;
        }
        app.set_focus(self.ctl.base.id());
        let m = app.metrics();
        let l = self.laid(m);
        if self.on_bar(&l, args.x) {
            let (top, th) = self.thumb(&l);
            if args.y >= top && args.y < top + th {
                self.bar_drag = Some(args.y - top);
            } else {
                let page = self.inner_h() - 24;
                self.scroll_by(app, if args.y < top { -page } else { page });
            }
            return;
        }
        self.press_link = self.link_at(m, args.x, args.y);
        let off = self.offset_at(m, args.x, args.y);
        if args.shift.contains(ShiftKey::Shift) {
            self.caret = off;
        } else {
            self.anchor = off;
            self.caret = off;
        }
        self.dragging = true;
        self.ctl.invalidate();
        self.fire_selection(app);
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        args.x -= self.inset.get().0;
        args.y -= self.inset.get().1;
        let m = app.metrics();
        if let Some(grab) = self.bar_drag {
            let l = self.laid(m);
            let h = self.inner_h();
            let (_, th) = self.thumb(&l);
            let span = (h - th).max(1);
            let y = (args.y - grab).clamp(0, span);
            self.scroll.set(y * (l.height - h).max(0) / span);
            self.ctl.invalidate();
            return;
        }
        if self.dragging && args.shift.contains(ShiftKey::Left) {
            let off = self.offset_at(m, args.x, args.y);
            if off != self.caret {
                self.caret = off;
                if self.anchor != self.caret {
                    self.press_link = None;
                }
                self.ctl.invalidate();
                self.fire_selection(app);
            }
            let h = self.inner_h();
            if args.y < 0 {
                self.scroll_by(app, args.y.max(-60));
            } else if args.y > h {
                self.scroll_by(app, (args.y - h).min(60));
            }
            return;
        }
        let link = self.link_at(m, args.x, args.y);
        if link != self.hover_link {
            self.ctl.set_hint(link.as_deref().unwrap_or("").to_string());
            self.hover_link = link;
        }
        self.ctl.set_cursor(if self.hover_link.is_some() {
            Cursor::HandPoint
        } else {
            Cursor::IBeam
        });
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        args.x -= self.inset.get().0;
        args.y -= self.inset.get().1;
        self.bar_drag = None;
        self.dragging = false;
        if let Some(u) = self.press_link.take()
            && self.anchor == self.caret
            && self.link_at(app.metrics(), args.x, args.y).as_deref() == Some(&*u)
        {
            let mut a = RichLinkArgs {
                url: u.to_string(),
                handled: false,
            };
            crate::fire!(self.on_link_click, app, self, &mut a);
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if args.handled {
            return;
        }
        // (A notch is 120: three lines.  The thumb of the terminal sends 40 for a line.)
        let step = app.metrics().text_height(&self.ctl.font) * 3;
        let by = (args.delta * step / 120).abs().max(1) * args.delta.signum();
        self.scroll_by(app, -by);
        args.handled = true;
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let cell = c.character_cell().is_some();
        let back = if info.enabled {
            info.color
        } else {
            Color::BTN_FACE
        };
        let l = self.laid(&*c);
        let (ix, iy) = self.inset.get();
        let whole = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(whole, back);
        // A grid of cells: a frame (the skin colors it and puts the thumb on it) with the document inside.
        let outer = (ix, iy) != (0, 0);
        let old_origin = outer.then(|| {
            c.frame_rect(
                whole,
                crate::graphics::themed_color(
                    Color::Rgb(160, 160, 160),
                    Color::WINDOW,
                    Color::WINDOW_TEXT,
                    0.45,
                ),
            );
            c.set_origin(c.origin().offset(ix, iy))
        });
        let (w, h) = (self.inner_w(), self.inner_h());
        let scroll = self.scroll.get();
        let bar = self.has_bar(&l);
        let old = c.set_clip(Some(Rect::new(
            0,
            0,
            w - if bar && !outer { BAR } else { 0 },
            h,
        )));
        let (sa, sb) = self.selection();
        let base_color = if self.ctl.font.color == Color::DEFAULT {
            if info.enabled {
                Color::WINDOW_TEXT
            } else {
                Color::GRAY_TEXT
            }
        } else {
            self.ctl.font.color
        };
        let link_color = crate::graphics::themed_color(
            Color::Rgb(0, 102, 204),
            Color::System(SystemColor::HotLight),
            Color::WINDOW_TEXT,
            0.0,
        );
        let border = crate::graphics::themed_color(
            Color::Rgb(160, 160, 160),
            Color::WINDOW,
            Color::WINDOW_TEXT,
            0.45,
        );
        for r in &l.rects {
            c.frame_rect(r.offset(0, -scroll), border);
        }
        for line in &l.lines {
            let y = line.y - scroll;
            if y + line.h < 0 || y > h {
                continue;
            }
            if let Some((mx, text, mf)) = &line.marker {
                let th = c.text_height(mf);
                c.text_out(Point::new(*mx, y + line.h - th), text, mf, base_color);
            }
            for s in &line.segs {
                if s.n == 0 && s.pic.is_none() {
                    continue;
                }
                let x = s.x;
                if let Some((pic, img)) = &s.pic {
                    let r = Rect::new(x, y + line.h - s.h, x + s.w, y + line.h);
                    match img {
                        Some(i) => c.draw_image_ex(
                            r,
                            i,
                            Rect::new(0, 0, i.width, i.height),
                            255,
                            ImageFilter::Bilinear,
                        ),
                        None => {
                            c.frame_rect(r, border);
                            let label = match pic.format {
                                PicFormat::Metafile => "[picture]",
                                _ => "[image]",
                            };
                            c.text_rect(
                                r,
                                label,
                                &s.font,
                                Color::GRAY_TEXT,
                                Alignment::Center,
                                TextLayout::Center,
                            );
                        }
                    }
                    if s.start < sb && s.start + s.n > sa {
                        c.frame_rect(r.inflate(1, 1), Color::HIGHLIGHT);
                    }
                    continue;
                }
                if s.text == "\n" || s.text == "\t" {
                    // A tab may be inside a selection or a background.
                    if s.start < sb && s.start + s.n > sa && s.text == "\t" {
                        c.fill_rect(Rect::new(x, y, x + s.w, y + line.h), Color::HIGHLIGHT);
                    }
                    continue;
                }
                let th = s.h;
                let ty = y + line.h - th + s.dy;
                if let Some((r, g, b)) = s.back {
                    c.fill_rect(
                        Rect::new(x, y, x + s.w, y + line.h),
                        crate::styles::adapt(Color::Rgb(r, g, b)),
                    );
                }
                let color = match (s.link.is_some(), s.color) {
                    (true, _) => link_color,
                    (false, Some((r, g, b))) => crate::styles::adapt(Color::Rgb(r, g, b)),
                    _ => base_color,
                };
                let (s0, s1) = (s.start.max(sa), (s.start + s.n).min(sb));
                if s0 < s1 {
                    let x1 = x + c.text_width(&char_prefix(&s.text, s0 - s.start), &s.font);
                    let x2 = x + c.text_width(&char_prefix(&s.text, s1 - s.start), &s.font);
                    c.fill_rect(Rect::new(x1, y, x2, y + line.h), Color::HIGHLIGHT);
                }
                c.text_out(Point::new(x, ty), &s.text, &s.font, color);
                if s0 < s1 {
                    let x1 = x + c.text_width(&char_prefix(&s.text, s0 - s.start), &s.font);
                    let part: String = s.text.chars().skip(s0 - s.start).take(s1 - s0).collect();
                    c.text_out(Point::new(x1, ty), &part, &s.font, Color::HIGHLIGHT_TEXT);
                }
                // Underline and strike-out are the font's (the canvas draws them).
            }
        }
        c.set_clip(old);
        if bar && !cell {
            let (top, th) = self.thumb(&l);
            c.fill_rect(
                Rect::new(w - BAR, 0, w, h),
                crate::graphics::scroll_track_color(),
            );
            c.fill_rect(
                Rect::new(w - BAR + 3, top + 2, w - 3, top + th - 2),
                crate::graphics::scroll_thumb_color(self.bar_drag.is_some()),
            );
        }
        if let Some(o) = old_origin {
            c.set_origin(o);
        } else if !cell {
            c.frame_rect(
                Rect::bounds(0, 0, w, h),
                if info.focused {
                    Color::HIGHLIGHT
                } else {
                    border
                },
            );
        }
    }
}

/// The first `n` characters of `s`.
fn char_prefix(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}
