//! What the widgetset draws and runs itself, above the forms: message boxes,
//! popup menus, the menu bar and hints.  Everything here paints through the
//! `Canvas` trait, so it is tested without a window.

use std::time::{Duration, Instant};

use super::platform;
use crate::graphics::{Canvas, Image, ImageFilter, PenStyle};
use crate::menus::MenuEntry;
use crate::types::{
    Alignment, Color, Font, ModalResult, MsgDlgBtn, MsgDlgType, Point, Rect, Size, SystemColor,
    TextLayout, VirtualKey,
};

fn sys(c: SystemColor) -> Color {
    Color::System(c)
}

/// Mixes two colors (`t` of `b`).
pub(crate) fn mix(a: Color, b: Color, t: f32) -> Color {
    let (ar, ag, ab) = a.to_rgb_default();
    let (br, bg, bb) = b.to_rgb_default();
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color::Rgb(m(ar, br), m(ag, bg), m(ab, bb))
}

/// The caption without its `&` mnemonic markers.
pub fn plain(caption: &str) -> String {
    let mut out = String::new();
    let mut chars = caption.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if chars.peek() == Some(&'&') {
                out.push('&');
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Words of `text` on lines at most `width` wide.
pub fn wrap(c: &dyn Canvas, text: &str, font: &Font, width: i32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if c.text_width(&candidate, font) <= width || line.is_empty() {
                line = candidate;
            } else {
                lines.push(std::mem::take(&mut line));
                line = word.to_string();
            }
        }
        lines.push(line);
    }
    lines
}

// ---------------------------------------------------------------------------
// Material 3 look shared by the overlays
// ---------------------------------------------------------------------------

/// A Material type scale font: `px` in dp, `medium` for the 500 weight (Roboto Medium on Android).
pub(crate) fn font(px: f32, medium: bool) -> Font {
    let mut f = Font::default();
    if medium {
        f.name = "sans-serif-medium".into();
    }
    f.size = (px * 0.75).round() as i32;
    f
}

/// The colors of the overlays: the style's own roles when a Material style is installed, the system colors otherwise.
#[derive(Clone, Copy)]
pub(crate) struct Pal {
    /// The dialog and menu surface.
    pub surface: Color,
    pub on_surface: Color,
    pub variant: Color,
    pub primary: Color,
    pub on_primary: Color,
    pub outline: Color,
    pub inverse: Color,
    pub on_inverse: Color,
}

pub(crate) fn pal() -> Pal {
    let surface = mix(Color::FORM, Color::HIGHLIGHT, 0.08);
    Pal {
        surface,
        on_surface: Color::WINDOW_TEXT,
        variant: Color::GRAY_TEXT,
        primary: Color::HIGHLIGHT,
        on_primary: Color::HIGHLIGHT_TEXT,
        outline: mix(Color::FORM, Color::WINDOW_TEXT, 0.2),
        inverse: Color::WINDOW_TEXT,
        on_inverse: Color::FORM,
    }
}

/// Alpha of the scrim behind a modal surface: 32 percent black.
pub const SCRIM_ALPHA: u8 = 82;

/// A rounded rectangle: the filled shape, smooth edges.
pub(crate) fn round(c: &mut dyn Canvas, r: Rect, radius: i32, color: Color) {
    crate::visuals::fill_round(c, r, radius, color);
}

/// A soft elevation shadow of a rounded rectangle as an image of black with alpha: `blur` dp of falloff,
/// `alpha` at most.  Drawn at `r.inflate(blur, blur)` shifted down a little.
pub(crate) fn shadow_image(w: i32, h: i32, radius: i32, blur: i32, alpha: f32) -> Image {
    let (iw, ih) = (w + 2 * blur, h + 2 * blur);
    let mut img = Image::filled(iw, ih, 0);
    let (cx, cy) = (iw as f32 / 2.0, ih as f32 / 2.0);
    let (hw, hh) = (
        w as f32 / 2.0 - radius as f32,
        h as f32 / 2.0 - radius as f32,
    );
    for y in 0..ih {
        for x in 0..iw {
            let (dx, dy) = (
                (x as f32 + 0.5 - cx).abs() - hw,
                (y as f32 + 0.5 - cy).abs() - hh,
            );
            let d = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0)
                - radius as f32;
            let t = (1.0 - d / blur as f32).clamp(0.0, 1.0);
            let a = (alpha * t * t * (3.0 - 2.0 * t) * 255.0) as u32;
            if a > 0 {
                img.pixels[(y * iw + x) as usize] = a << 24;
            }
        }
    }
    img
}

/// Paints `shadow` (see [`shadow_image`]) around `r`.
pub(crate) fn draw_shadow(c: &mut dyn Canvas, r: Rect, shadow: &Image, blur: i32, dy: i32) {
    let dest = Rect::new(
        r.left - blur,
        r.top - blur + dy,
        r.right + blur,
        r.bottom + blur + dy,
    );
    c.draw_image_ex(
        dest,
        shadow,
        Rect::new(0, 0, shadow.width, shadow.height),
        255,
        ImageFilter::Nearest,
    );
}

/// The enter and exit of an overlay: eased progress over time.
#[derive(Clone, Debug)]
pub struct Motion {
    born: Instant,
    exit: Option<Instant>,
    enter_ms: u64,
    exit_ms: u64,
}

impl Motion {
    pub fn new(enter_ms: u64, exit_ms: u64) -> Motion {
        Motion {
            born: Instant::now(),
            exit: None,
            enter_ms,
            exit_ms,
        }
    }
    /// 0 (gone) to 1 (shown): rising while it enters, falling while it leaves.
    pub fn level(&self) -> f32 {
        match self.exit {
            Some(t) => {
                1.0 - platform::ease_out(
                    t.elapsed().as_millis() as f32 / self.exit_ms.max(1) as f32,
                )
            }
            None => platform::ease_out(
                self.born.elapsed().as_millis() as f32 / self.enter_ms.max(1) as f32,
            ),
        }
    }
    pub fn animating(&self) -> bool {
        match self.exit {
            Some(t) => t.elapsed() < Duration::from_millis(self.exit_ms),
            None => self.born.elapsed() < Duration::from_millis(self.enter_ms),
        }
    }
    pub fn begin_exit(&mut self) {
        if self.exit.is_none() {
            self.exit = Some(Instant::now());
        }
    }
    pub fn exit_ms(&self) -> u64 {
        self.exit_ms
    }
}

/// How an overlay's card is transformed while it animates: scaled about `anchor` and faded.
#[derive(Clone, Copy, Debug)]
pub struct Transform {
    pub anchor: Point,
    pub scale: f32,
    pub alpha: u8,
}

/// What an overlay needs of the pointer and keys.
pub trait Overlay {
    fn paint(&mut self, c: &mut dyn Canvas, extent: Size);
    fn pointer_down(&mut self, p: Point);
    fn pointer_up(&mut self, p: Point);
    fn pointer_move(&mut self, p: Point);
    fn key(&mut self, key: VirtualKey);
    /// A key with the modifiers held (Ctrl+L, Alt+Up); the default ignores them.
    fn key_with(&mut self, key: VirtualKey, _shift: crate::types::ShiftState) {
        self.key(key);
    }
    /// Text typed, pasted (Ctrl+V) or committed by an input method.
    fn text(&mut self, _text: &str) {}
    /// The overlay has its answer.
    fn finished(&self) -> bool;
    /// The scrim behind the card, drawn before (and not transformed with) [`Overlay::paint`].
    fn paint_scrim(&mut self, _c: &mut dyn Canvas, _extent: Size) {}
    fn motion(&self) -> Option<&Motion> {
        None
    }
    fn motion_mut(&mut self) -> Option<&mut Motion> {
        None
    }
    /// The enter/exit transform of the card now.
    fn transform(&self) -> Option<Transform> {
        None
    }
    fn animating(&self) -> bool {
        self.motion().is_some_and(Motion::animating)
    }
}

// ---------------------------------------------------------------------------
// Message box
// ---------------------------------------------------------------------------

fn button_caption(b: MsgDlgBtn) -> &'static str {
    match b {
        MsgDlgBtn::Yes => "Yes",
        MsgDlgBtn::No => "No",
        MsgDlgBtn::Ok => "OK",
        MsgDlgBtn::Cancel => "Cancel",
        MsgDlgBtn::Abort => "Abort",
        MsgDlgBtn::Retry => "Retry",
        MsgDlgBtn::Ignore => "Ignore",
        MsgDlgBtn::All => "All",
        MsgDlgBtn::NoToAll => "No to All",
        MsgDlgBtn::YesToAll => "Yes to All",
        MsgDlgBtn::Close => "Close",
    }
}

/// `MessageDlg` as a Material 3 alert dialog: a 28 dp card with a headline, supporting text and text buttons
/// at the right, over a 32 percent scrim; it fades and grows in, and fades out.
pub struct MessageBox {
    caption: String,
    message: String,
    kind: MsgDlgType,
    buttons: Vec<MsgDlgBtn>,
    default: usize,
    /// A key was used: only then the default button shows the key focus (a finger's dialog has none).
    keys: bool,
    hot: Option<usize>,
    pressed: Option<usize>,
    result: Option<ModalResult>,
    button_rects: Vec<Rect>,
    card: Rect,
    motion: Motion,
    shadow: Option<Image>,
}

impl MessageBox {
    pub fn new(
        caption: &str,
        message: &str,
        kind: MsgDlgType,
        buttons: Vec<MsgDlgBtn>,
        default: Option<MsgDlgBtn>,
    ) -> Self {
        let default = default
            .and_then(|d| buttons.iter().position(|b| *b == d))
            .unwrap_or(0);
        MessageBox {
            caption: caption.to_string(),
            message: message.to_string(),
            kind,
            buttons,
            default,
            keys: false,
            hot: None,
            pressed: None,
            result: None,
            button_rects: Vec::new(),
            card: Rect::default(),
            motion: Motion::new(200, 120),
            shadow: None,
        }
    }
    pub fn result(&self) -> Option<ModalResult> {
        self.result
    }
    fn hit(&self, p: Point) -> Option<usize> {
        self.button_rects.iter().position(|r| r.contains(p))
    }
    fn dismiss_result(&self) -> Option<ModalResult> {
        let find = |b: MsgDlgBtn| self.buttons.contains(&b).then(|| b.modal_result());
        find(MsgDlgBtn::Cancel)
            .or_else(|| find(MsgDlgBtn::No))
            .or_else(|| find(MsgDlgBtn::Close))
            .or_else(|| find(MsgDlgBtn::Ok))
            .or_else(|| {
                if self.buttons.len() == 1 {
                    Some(self.buttons[0].modal_result())
                } else {
                    None
                }
            })
    }
    /// The size of the card for `extent` and what is in it (headline lines, text lines).
    fn measure(&self, c: &dyn Canvas, extent: Size) -> (Rect, Vec<String>, Vec<i32>, i32, i32) {
        let body = font(14.0, false);
        let head = font(24.0, false);
        let label = font(14.0, true);
        let w = (extent.cx - 48).clamp(
            platform::DIALOG_MIN_WIDTH.min(extent.cx - 16),
            platform::DIALOG_MAX_WIDTH,
        );
        let inner = w - 2 * platform::DIALOG_PADDING;
        let lines = wrap(c, &self.message, &body, inner);
        let lh = (c.text_height(&body) + 6).max(20);
        let head_h = if self.caption.is_empty() {
            0
        } else {
            (c.text_height(&head) + 8).max(32) + 16
        };
        let widths: Vec<i32> = self
            .buttons
            .iter()
            .map(|b| (c.text_width(button_caption(*b), &label) + 24).max(64))
            .collect();
        let (_, rows) = platform::button_row(0, w, 0, &widths);
        let btn_h = rows * platform::DIALOG_BUTTON_H + (rows - 1) * 4;
        let h = platform::DIALOG_PADDING
            + head_h
            + lines.len() as i32 * lh
            + 24
            + btn_h
            + platform::DIALOG_PADDING;
        (platform::dialog_card(extent, h), lines, widths, lh, head_h)
    }
}

impl Overlay for MessageBox {
    fn paint_scrim(&mut self, c: &mut dyn Canvas, extent: Size) {
        shade(
            c,
            Rect::new(0, 0, extent.cx, extent.cy),
            (SCRIM_ALPHA as f32 * self.motion.level()) as u8,
        );
    }
    fn paint(&mut self, c: &mut dyn Canvas, extent: Size) {
        let p = pal();
        let (card, lines, widths, lh, head_h) = self.measure(c, extent);
        self.card = card;
        if self
            .shadow
            .as_ref()
            .is_none_or(|s| s.width != card.width() + 32)
        {
            self.shadow = Some(shadow_image(
                card.width(),
                card.height(),
                platform::DIALOG_RADIUS,
                16,
                0.28,
            ));
        }
        if let Some(sh) = &self.shadow {
            draw_shadow(c, card, sh, 16, 6);
        }
        round(c, card, platform::DIALOG_RADIUS, p.surface);
        let mut y = card.top + platform::DIALOG_PADDING;
        let x = card.left + platform::DIALOG_PADDING;
        if !self.caption.is_empty() {
            let head = font(24.0, false);
            // An error or warning colors the headline; the other kinds keep the surface's text color.
            let color = match self.kind {
                MsgDlgType::Error => {
                    crate::styles::StyleManager::named_color("Error", Color::Rgb(0xB3, 0x26, 0x1E))
                }
                _ => p.on_surface,
            };
            let hh = (head_h - 16).max(1);
            c.text_rect(
                Rect::new(x, y, card.right - platform::DIALOG_PADDING, y + hh),
                &self.caption,
                &head,
                color,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            y += head_h;
        }
        let body = font(14.0, false);
        for l in &lines {
            c.text_rect(
                Rect::new(x, y, card.right - platform::DIALOG_PADDING, y + lh),
                l,
                &body,
                p.variant,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            y += lh;
        }
        y += 24;
        // Text buttons, right-aligned.
        let (rects, _) = platform::button_row(card.left, card.right, y, &widths);
        let label = font(14.0, true);
        for (i, b) in self.buttons.iter().enumerate() {
            let r = rects[i];
            let down = self.pressed == Some(i) && self.hot == Some(i);
            let layer = if down {
                0.12
            } else if self.hot == Some(i) || (self.default == i && self.hot.is_none() && false) {
                0.08
            } else {
                0.0
            };
            if layer > 0.0 {
                round(c, r, 20, mix(p.surface, p.primary, layer));
            }
            c.text_rect(
                r,
                button_caption(*b),
                &label,
                p.primary,
                Alignment::Center,
                TextLayout::Center,
            );
            if self.keys && self.default == i && self.hot.is_none() && self.pressed.is_none() {
                // The key focus: the outline of the default button while the keyboard drives the dialog.
                crate::visuals::stroke_round(c, r, 20, mix(p.surface, p.primary, 0.5));
            }
        }
        self.button_rects = rects;
    }
    fn pointer_down(&mut self, p: Point) {
        self.pressed = self.hit(p);
        self.hot = self.pressed;
    }
    fn pointer_up(&mut self, p: Point) {
        if let (Some(a), Some(b)) = (self.pressed.take(), self.hit(p))
            && a == b
        {
            self.result = Some(self.buttons[a].modal_result());
        }
    }
    fn pointer_move(&mut self, p: Point) {
        self.hot = self.hit(p);
    }
    fn key(&mut self, key: VirtualKey) {
        self.keys = true;
        match key {
            VirtualKey::RETURN | VirtualKey::SPACE => {
                self.result = self.buttons.get(self.default).map(|b| b.modal_result())
            }
            VirtualKey::ESCAPE => self.result = self.dismiss_result(),
            VirtualKey::LEFT | VirtualKey::UP => self.default = self.default.saturating_sub(1),
            VirtualKey::RIGHT | VirtualKey::DOWN | VirtualKey::TAB => {
                self.default = (self.default + 1).min(self.buttons.len().saturating_sub(1))
            }
            _ => {}
        }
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
        let l = self.motion.level();
        (l < 1.0).then(|| {
            let (_, scale, alpha) = platform::dialog_enter((l * 1000.0) as u64, 1000);
            Transform {
                anchor: Point::new(
                    self.card.left + self.card.width() / 2,
                    self.card.top + self.card.height() / 2,
                ),
                scale,
                alpha: (alpha * 255.0) as u8,
            }
        })
    }
}

/// Fills `r` with black at `alpha` (0-255): scrims and shadows.  Canvases blend an image with its
/// opacity, so a one pixel image stretched over `r` does it on every canvas.
pub fn shade(c: &mut dyn Canvas, r: Rect, alpha: u8) {
    let px = crate::graphics::Image::filled(1, 1, 0xFF00_0000);
    c.draw_image_ex(
        r,
        &px,
        Rect::new(0, 0, 1, 1),
        alpha,
        crate::graphics::ImageFilter::Nearest,
    );
}

// ---------------------------------------------------------------------------
// Popup menus and the menu bar
// ---------------------------------------------------------------------------

/// A menu item as the popup shows it.
#[derive(Clone, Debug)]
pub struct Item {
    pub id: crate::component::ComponentId,
    pub caption: String,
    pub shortcut: String,
    pub checked: bool,
    pub enabled: bool,
    pub separator: bool,
    /// Index of its first child in the flat list, when it has children.
    pub children: Vec<usize>,
}

/// The tree of items under depth-0 entries, as flat storage plus child lists.
#[derive(Clone, Debug, Default)]
pub struct MenuTree {
    pub items: Vec<Item>,
    pub roots: Vec<usize>,
}

impl MenuTree {
    pub fn from_entries(entries: &[MenuEntry]) -> MenuTree {
        let mut t = MenuTree::default();
        let mut stack: Vec<usize> = Vec::new();
        for e in entries {
            let idx = t.items.len();
            t.items.push(Item {
                id: e.id,
                caption: plain(&e.caption),
                shortcut: e.shortcut.clone(),
                checked: e.checked,
                enabled: e.enabled,
                separator: e.separator,
                children: Vec::new(),
            });
            stack.truncate(e.depth);
            match stack.last() {
                Some(&p) => t.items[p].children.push(idx),
                None => t.roots.push(idx),
            }
            stack.push(idx);
        }
        t
    }
}

struct Panel {
    items: Vec<usize>,
    rect: Rect,
    /// The row under the pointer or key.
    hot: Option<usize>,
}

/// A popup menu: panels opening to the side, as many deep as the hot items.
pub struct PopupMenu {
    tree: MenuTree,
    panels: Vec<Panel>,
    at: Point,
    /// Where the popup may not cover (a menu bar button), when it opens under it.
    chosen: Option<crate::component::ComponentId>,
    cancelled: bool,
    row_h: i32,
    laid_out: bool,
    motion: Motion,
    shadow: Option<Image>,
}

impl PopupMenu {
    pub fn new(tree: MenuTree, roots: Vec<usize>, at: Point, touch: bool) -> Self {
        let panels = vec![Panel {
            items: roots,
            rect: Rect::default(),
            hot: None,
        }];
        PopupMenu {
            tree,
            panels,
            at,
            chosen: None,
            cancelled: false,
            row_h: if touch { 48 } else { 28 },
            laid_out: false,
            motion: Motion::new(150, 90),
            shadow: None,
        }
    }
    pub fn chosen(&self) -> Option<crate::component::ComponentId> {
        self.chosen
    }
    pub fn cancelled(&self) -> bool {
        self.cancelled
    }
    fn item_h(&self, it: &Item) -> i32 {
        if it.separator { 9 } else { self.row_h }
    }
    fn layout(&mut self, c: &dyn Canvas, extent: Size) {
        let font = self.text_font();
        for level in 0..self.panels.len() {
            let items = self.panels[level].items.clone();
            let mut w = if self.row_h >= 48 { 112 } else { 120 };
            let mut h = 8;
            for &i in &items {
                let it = &self.tree.items[i];
                h += self.item_h(it);
                if !it.separator {
                    let sc = if it.shortcut.is_empty() {
                        0
                    } else {
                        c.text_width(&it.shortcut, &font) + 24
                    };
                    w = w.max(
                        c.text_width(&it.caption, &font)
                            + sc
                            + if self.row_h >= 48 { 72 } else { 56 },
                    );
                }
            }
            let (mut x, mut y) = if level == 0 {
                (self.at.x, self.at.y)
            } else {
                let parent = &self.panels[level - 1];
                let row_top = parent.rect.top
                    + 4
                    + parent
                        .items
                        .iter()
                        .take_while(|&&k| Some(k) != parent.hot.map(|h| parent.items[h]))
                        .map(|&k| self.item_h(&self.tree.items[k]))
                        .sum::<i32>();
                (parent.rect.right - 2, row_top - 4)
            };
            if x + w > extent.cx {
                x = if level == 0 {
                    (extent.cx - w).max(0)
                } else {
                    (self.panels[level - 1].rect.left - w + 2).max(0)
                };
            }
            if y + h > extent.cy {
                y = (extent.cy - h).max(0);
            }
            self.panels[level].rect = Rect::bounds(x, y, w, h);
        }
        self.laid_out = true;
    }
    /// The text of the rows: 16 dp body text on a phone.
    fn text_font(&self) -> Font {
        if self.row_h >= 48 {
            font(16.0, false)
        } else {
            Font::default()
        }
    }
    fn row_at(&self, level: usize, p: Point) -> Option<usize> {
        let panel = &self.panels[level];
        if !panel.rect.contains(p) {
            return None;
        }
        let mut y = panel.rect.top + 4;
        for (n, &i) in panel.items.iter().enumerate() {
            let h = self.item_h(&self.tree.items[i]);
            if p.y >= y && p.y < y + h {
                return Some(n);
            }
            y += h;
        }
        None
    }
    fn open_child(&mut self, level: usize) {
        self.panels.truncate(level + 1);
        let hot = self.panels[level].hot;
        if let Some(h) = hot {
            let item = self.panels[level].items[h];
            let kids = self.tree.items[item].children.clone();
            if !kids.is_empty() && self.tree.items[item].enabled {
                self.panels.push(Panel {
                    items: kids,
                    rect: Rect::default(),
                    hot: None,
                });
            }
        }
        self.laid_out = false;
    }
}

impl Overlay for PopupMenu {
    fn paint(&mut self, c: &mut dyn Canvas, extent: Size) {
        if !self.laid_out {
            self.layout(c, extent);
        }
        let p = pal();
        let font = self.text_font();
        let touch = self.row_h >= 48;
        let radius = if touch { 12 } else { 4 };
        for panel in &self.panels {
            let r = panel.rect;
            if self
                .shadow
                .as_ref()
                .is_none_or(|s| s.width != r.width() + 16 || s.height != r.height() + 16)
            {
                self.shadow = Some(shadow_image(r.width(), r.height(), radius, 8, 0.30));
            }
            if let Some(sh) = &self.shadow {
                draw_shadow(c, r, sh, 8, 3);
            }
            round(c, r, radius, p.surface);
            let mut y = r.top + 4;
            for (n, &i) in panel.items.iter().enumerate() {
                let it = &self.tree.items[i];
                let h = self.item_h(it);
                let row = Rect::bounds(r.left, y, r.width(), h);
                if it.separator {
                    c.line(
                        Point::new(row.left + 12, y + 4),
                        Point::new(row.right - 12, y + 4),
                        p.outline,
                        PenStyle::Solid,
                    );
                } else {
                    let hot = panel.hot == Some(n) && it.enabled;
                    if hot {
                        c.fill_rect(row, mix(p.surface, p.on_surface, 0.10));
                    }
                    let fg = if !it.enabled {
                        mix(p.surface, p.on_surface, 0.38)
                    } else {
                        p.on_surface
                    };
                    let pad = if touch { 16 } else { 12 };
                    if it.checked {
                        c.text_rect(
                            Rect::bounds(row.left, y, 28, h),
                            "\u{2713}",
                            &font,
                            p.primary,
                            Alignment::Center,
                            TextLayout::Center,
                        );
                    }
                    c.text_rect(
                        Rect::new(
                            row.left + if touch { 16 } else { 28 },
                            y,
                            row.right - pad,
                            y + h,
                        ),
                        &it.caption,
                        &font,
                        fg,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                    if !it.children.is_empty() {
                        c.text_rect(
                            Rect::new(row.left, y, row.right - pad, y + h),
                            "\u{203A}",
                            &font,
                            p.variant,
                            Alignment::RightJustify,
                            TextLayout::Center,
                        );
                    } else if !it.shortcut.is_empty() {
                        c.text_rect(
                            Rect::new(row.left, y, row.right - pad, y + h),
                            &it.shortcut,
                            &font,
                            p.variant,
                            Alignment::RightJustify,
                            TextLayout::Center,
                        );
                    }
                }
                y += h;
            }
        }
    }
    fn motion(&self) -> Option<&Motion> {
        Some(&self.motion)
    }
    fn motion_mut(&mut self) -> Option<&mut Motion> {
        Some(&mut self.motion)
    }
    fn transform(&self) -> Option<Transform> {
        let l = self.motion.level();
        (l < 1.0 && self.laid_out).then(|| {
            let r = self.panels[0].rect;
            // Grows from the corner it opened at.
            let right = self.at.x > r.left + r.width() / 2;
            Transform {
                anchor: Point::new(if right { r.right } else { r.left }, r.top),
                scale: 0.9 + 0.1 * l,
                alpha: ((l * 1.6).min(1.0) * 255.0) as u8,
            }
        })
    }
    fn pointer_down(&mut self, p: Point) {
        if !self.panels.iter().any(|pn| pn.rect.contains(p)) {
            self.cancelled = true;
        }
    }
    fn pointer_up(&mut self, p: Point) {
        if !self.laid_out {
            return;
        }
        for level in (0..self.panels.len()).rev() {
            if let Some(n) = self.row_at(level, p) {
                let i = self.panels[level].items[n];
                let it = &self.tree.items[i];
                if it.enabled && !it.separator {
                    if it.children.is_empty() {
                        self.chosen = Some(it.id);
                    } else {
                        self.panels[level].hot = Some(n);
                        self.open_child(level);
                    }
                }
                return;
            }
        }
    }
    fn pointer_move(&mut self, p: Point) {
        if !self.laid_out {
            return;
        }
        for level in (0..self.panels.len()).rev() {
            if self.panels[level].rect.contains(p) {
                if let Some(n) = self.row_at(level, p)
                    && self.panels[level].hot != Some(n)
                {
                    self.panels[level].hot = Some(n);
                    self.open_child(level);
                }
                return;
            }
        }
    }
    fn key(&mut self, key: VirtualKey) {
        let level = self.panels.len() - 1;
        let count = self.panels[level].items.len();
        let step =
            |from: Option<usize>, dir: i32, items: &[usize], tree: &MenuTree| -> Option<usize> {
                let n = items.len() as i32;
                let mut i = from.map_or(if dir > 0 { -1 } else { n }, |v| v as i32);
                for _ in 0..n {
                    i = (i + dir).rem_euclid(n);
                    let it = &tree.items[items[i as usize]];
                    if !it.separator && it.enabled {
                        return Some(i as usize);
                    }
                }
                None
            };
        match key {
            VirtualKey::ESCAPE => {
                if level == 0 {
                    self.cancelled = true;
                } else {
                    self.panels.truncate(level);
                    self.laid_out = false;
                }
            }
            VirtualKey::DOWN | VirtualKey::UP if count > 0 => {
                let dir = if key == VirtualKey::DOWN { 1 } else { -1 };
                let items = self.panels[level].items.clone();
                self.panels[level].hot = step(self.panels[level].hot, dir, &items, &self.tree);
            }
            VirtualKey::RIGHT => {
                if let Some(h) = self.panels[level].hot
                    && !self.tree.items[self.panels[level].items[h]]
                        .children
                        .is_empty()
                {
                    self.open_child(level);
                    let child = self.panels.len() - 1;
                    if child > level {
                        let items = self.panels[child].items.clone();
                        self.panels[child].hot = step(None, 1, &items, &self.tree);
                    }
                }
            }
            VirtualKey::LEFT if level > 0 => {
                self.panels.truncate(level);
                self.laid_out = false;
            }
            VirtualKey::RETURN | VirtualKey::SPACE => {
                if let Some(h) = self.panels[level].hot {
                    let it = &self.tree.items[self.panels[level].items[h]];
                    if it.children.is_empty() && it.enabled {
                        self.chosen = Some(it.id);
                    } else {
                        self.open_child(level);
                    }
                }
            }
            _ => {}
        }
    }
    fn finished(&self) -> bool {
        self.chosen.is_some() || self.cancelled
    }
}

/// The height of a form's menu bar.
pub const MENU_BAR_HEIGHT: i32 = 32;

/// Draws a menu bar of `captions` in `area` and returns the rectangles of the entries.
pub fn paint_menu_bar(
    c: &mut dyn Canvas,
    area: Rect,
    captions: &[(String, bool)],
    open: Option<usize>,
) -> Vec<Rect> {
    let font = Font::default();
    c.fill_rect(area, sys(SystemColor::MenuBar));
    c.line(
        Point::new(area.left, area.bottom - 1),
        Point::new(area.right, area.bottom - 1),
        sys(SystemColor::BtnShadow),
        PenStyle::Solid,
    );
    let mut x = area.left + 4;
    let mut rects = Vec::new();
    for (i, (cap, enabled)) in captions.iter().enumerate() {
        let w = c.text_width(cap, &font) + 20;
        let r = Rect::bounds(x, area.top + 2, w, area.height() - 4);
        if open == Some(i) {
            c.fill_rect(r, sys(SystemColor::Highlight));
        }
        let fg = if !enabled {
            sys(SystemColor::GrayText)
        } else if open == Some(i) {
            sys(SystemColor::HighlightText)
        } else {
            sys(SystemColor::MenuText)
        };
        c.text_rect(r, cap, &font, fg, Alignment::Center, TextLayout::Center);
        rects.push(r);
        x += w;
    }
    rects
}

/// A hint ("tooltip") for `anchor` (in `extent`'s coordinates), beside its owner and inside `extent`.
pub fn paint_hint(
    c: &mut dyn Canvas,
    extent: Size,
    anchor: &crate::hintplace::HintAnchor,
    text: &str,
) {
    let font = Font::default();
    let lines = wrap(c, text, &font, (extent.cx - 24).min(320));
    let w = lines
        .iter()
        .map(|l| c.text_width(l, &font))
        .max()
        .unwrap_or(0)
        + 16;
    let lh = c.text_height(&font);
    let h = lines.len() as i32 * lh + 10;
    let screen = Rect::new(4, 0, extent.cx - 4, extent.cy);
    let r = crate::hintplace::place(
        anchor,
        Size::new(w, h),
        screen,
        crate::hintplace::GAP,
        crate::hintplace::POINTER_HEIGHT,
    );
    let (x, y) = (r.left, r.top);
    c.fill_rect(r, sys(SystemColor::InfoBk));
    c.frame_rect(r, sys(SystemColor::WindowFrame));
    for (i, l) in lines.iter().enumerate() {
        c.text_out(
            Point::new(x + 8, y + 5 + i as i32 * lh),
            l,
            &font,
            sys(SystemColor::InfoText),
        );
    }
}
