//! `Avatar` and `AvatarGroup`: a person as a picture or initials in a
//! circle (or a rounded square), with an optional presence dot; a group
//! stacks several, overlapping, with a "+N" bubble for the rest.
//!
//! Without a picture the avatar shows the initials of its `Caption` ("Ada
//! Lovelace" -> "AL") on a color picked from the name, so the same person
//! always gets the same color; the palette keeps white initials readable
//! (WCAG AA) on every color.

use crate::app::App;
use crate::collection::{Collection, CollectionItem};
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{
    Canvas, FillRule, Image, ImageFilter, PointF, TextMetrics, ellipse_path, round_rect_path,
};
use crate::messages::*;
use crate::types::*;

crate::ccl_enum! {
    /// `AvatarShape`.
    #[derive(Default)]
    pub enum AvatarShape {
        #[default]
        Circle => "ashCircle",
        RoundedSquare => "ashRoundedSquare",
    }
}

crate::ccl_enum! {
    /// `AvatarStatus`: the presence dot.
    #[derive(Default)]
    pub enum AvatarStatus {
        #[default]
        None => "astNone",
        Online => "astOnline",
        Away => "astAway",
        Busy => "astBusy",
        Offline => "astOffline",
    }
}

impl AvatarStatus {
    /// What a screen reader adds to the name.
    pub fn label(self) -> &'static str {
        match self {
            AvatarStatus::None => "",
            AvatarStatus::Online => "online",
            AvatarStatus::Away => "away",
            AvatarStatus::Busy => "busy",
            AvatarStatus::Offline => "offline",
        }
    }
}

/// The initials of `name`: the first letters of its first and last words
/// ("Ada Lovelace" -> "AL", "ada" -> "A"; an e-mail address: its first
/// letter).
pub fn initials(name: &str) -> String {
    let name = name.split('@').next().unwrap_or("");
    let words: Vec<&str> = name
        .split(|c: char| c.is_whitespace() || c == '.' || c == '_' || c == '-')
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .collect();
    let first = |w: &str| {
        w.chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().collect::<String>())
            .unwrap_or_default()
    };
    match words.as_slice() {
        [] => String::new(),
        [one] => first(one),
        [a, .., b] => first(a) + &first(b),
    }
}

/// The colors avatars are picked from: each keeps white text at a
/// contrast of 4.5:1 or more.
pub const AVATAR_PALETTE: [Color; 12] = [
    Color::Rgb(164, 38, 44),
    Color::Rgb(202, 80, 16),
    Color::Rgb(142, 86, 46),
    Color::Rgb(16, 124, 16),
    Color::Rgb(3, 116, 120),
    Color::Rgb(0, 99, 177),
    Color::Rgb(0, 91, 112),
    Color::Rgb(92, 46, 145),
    Color::Rgb(117, 84, 168),
    Color::Rgb(160, 36, 148),
    Color::Rgb(84, 98, 104),
    Color::Rgb(152, 0, 81),
];

/// The color of `name`'s avatar: the same name, the same color.
pub fn avatar_color(name: &str) -> Color {
    let mut h: u32 = 0x811c_9dc5;
    for b in name.trim().to_lowercase().bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
    let c = AVATAR_PALETTE[(h % AVATAR_PALETTE.len() as u32) as usize];
    // A shade deeper on a dark palette, so that it does not glare.
    if crate::styles::is_dark() {
        crate::graphics::blend_colors(c, Color::Rgb(0, 0, 0), 0.12)
    } else {
        c
    }
}

/// Black or white, whichever reads on `fill`.
fn text_on(fill: Color) -> Color {
    let (r, g, b) = crate::graphics::color_to_rgb(fill);
    if 0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b) > 165.0 {
        Color::Rgb(26, 26, 26)
    } else {
        Color::WHITE
    }
}

fn shape_path(r: Rect, shape: AvatarShape, inflate: f64) -> Vec<PointF> {
    let (l, t, rr, b) = (
        f64::from(r.left) - inflate,
        f64::from(r.top) - inflate,
        f64::from(r.right) + inflate,
        f64::from(r.bottom) + inflate,
    );
    match shape {
        AvatarShape::Circle => ellipse_path(l, t, rr, b),
        AvatarShape::RoundedSquare => {
            let rad = (f64::from(r.width()) * 0.22 + inflate).max(0.0);
            round_rect_path(l, t, rr, b, rad, rad)
        }
    }
}

/// `pic` scaled to device pixels and cut to `shape`, with an antialiased
/// edge (drawn with `draw_image_ex`).
fn masked_picture(pic: &Image, r: Rect, shape: AvatarShape, scale: f64) -> Image {
    let (dw, dh) = (
        (f64::from(r.width()) * scale).round() as i32,
        (f64::from(r.height()) * scale).round() as i32,
    );
    // Cover the square, keeping the aspect ratio (the middle of the picture).
    let (pw, ph) = (pic.width.max(1), pic.height.max(1));
    let side = pw.min(ph);
    let src = Rect::bounds((pw - side) / 2, (ph - side) / 2, side, side);
    let filter = if side > dw {
        ImageFilter::Box
    } else {
        ImageFilter::Bilinear
    };
    let mut img = crate::graphics::resample(pic, src, dw, dh, filter);
    let path = shape_path(Rect::bounds(0, 0, dw, dh), shape, 0.0);
    let path: Vec<PointF> = path.into_iter().collect();
    let cov =
        crate::graphics::path_coverage(&[path], FillRule::NonZero, Rect::bounds(0, 0, dw, dh), 4);
    for (p, c) in img.pixels.iter_mut().zip(cov) {
        let a = ((*p >> 24) * u32::from(c) + 127) / 255;
        *p = (a << 24) | (*p & 0x00FF_FFFF);
    }
    img
}

/// The presence dot's colors: fill and whether hollow.
fn status_fill(s: AvatarStatus) -> Option<(Color, bool)> {
    let hc = crate::visuals::hc();
    Some(match s {
        AvatarStatus::None => return None,
        AvatarStatus::Online if hc => (Color::HIGHLIGHT, false),
        AvatarStatus::Away if hc => (Color::GRAY_TEXT, false),
        AvatarStatus::Busy if hc => (Color::WINDOW_TEXT, false),
        AvatarStatus::Offline if hc => (Color::WINDOW_TEXT, true),
        AvatarStatus::Online => (
            crate::styles::pick(Color::Rgb(16, 124, 16), Color::Rgb(84, 176, 84)),
            false,
        ),
        AvatarStatus::Away => (Color::Rgb(234, 163, 0), false),
        AvatarStatus::Busy => (
            crate::styles::pick(Color::Rgb(196, 43, 28), Color::Rgb(232, 72, 72)),
            false,
        ),
        AvatarStatus::Offline => (
            crate::graphics::themed_color(
                Color::Rgb(138, 136, 134),
                Color::BTN_FACE,
                Color::BTN_TEXT,
                0.55,
            ),
            true,
        ),
    })
}

/// Draws one avatar into the square `r`.
/// `covered`: how much of the right edge the next avatar of a group hides
/// (the initials keep to the part that shows).
#[allow(clippy::too_many_arguments)]
fn paint_avatar(
    c: &mut dyn Canvas,
    r: Rect,
    name: &str,
    text: &str,
    picture: Option<&Image>,
    color: Color,
    shape: AvatarShape,
    status: AvatarStatus,
    covered: i32,
    info: &PaintInfo,
) {
    if c.character_cell().is_some() {
        let t = if text.is_empty() { "?" } else { text };
        c.text_out(
            Point::new(r.left, r.top),
            &format!("({t})"),
            &info.font,
            if info.enabled {
                Color::WINDOW_TEXT
            } else {
                Color::GRAY_TEXT
            },
        );
        return;
    }
    let hc = crate::visuals::hc();
    let old = c.set_antialias(true);
    match picture.filter(|p| !p.is_empty()) {
        Some(p) => {
            let scale = f64::from(c.pixels_per_inch()) / 96.0;
            let img = masked_picture(p, r, shape, scale);
            let full = Rect::new(0, 0, img.width, img.height);
            c.draw_image_ex(
                r,
                &img,
                full,
                if info.enabled { 255 } else { 128 },
                ImageFilter::Bilinear,
            );
            if hc {
                let outer = shape_path(r, shape, 0.0);
                let inner = shape_path(r, shape, -1.5);
                c.fill_path(&[outer, inner], Color::WINDOW_TEXT, FillRule::EvenOdd);
            }
        }
        None => {
            let (fill, fg) = if hc {
                (
                    Color::WINDOW,
                    if info.enabled {
                        Color::WINDOW_TEXT
                    } else {
                        Color::GRAY_TEXT
                    },
                )
            } else {
                let fill = if color == Color::DEFAULT {
                    avatar_color(name)
                } else {
                    color
                };
                let fill = if info.enabled {
                    fill
                } else {
                    crate::graphics::blend_colors(fill, info.color, 0.55)
                };
                (fill, text_on(fill))
            };
            c.fill_path(&[shape_path(r, shape, 0.0)], fill, FillRule::NonZero);
            if hc {
                let inner = shape_path(r, shape, -1.5);
                c.fill_path(
                    &[shape_path(r, shape, 0.0), inner],
                    Color::WINDOW_TEXT,
                    FillRule::EvenOdd,
                );
            }
            if !text.is_empty() {
                let mut font = info.font.clone().with_style(FontStyle::Bold);
                // About 40 % of the circle tall.
                font.size = ((f64::from(r.height()) * if covered > 0 { 0.3 } else { 0.34 } * 72.0
                    / 96.0)
                    .round() as i32)
                    .max(6);
                let tr = Rect::new(r.left, r.top, r.right - covered, r.bottom);
                c.text_rect(tr, text, &font, fg, Alignment::Center, TextLayout::Center);
            } else {
                crate::iconhook::draw_icon(
                    c,
                    "user",
                    r.inflate(-r.width() / 5, -r.height() / 5),
                    fg,
                );
            }
        }
    }
    if let Some((fill, hollow)) = status_fill(status) {
        // The dot (with its ring in the background color) inside the
        // avatar's square, on the circle's edge at the bottom right.
        let d = ((r.width() as f64) * 0.3).round().max(8.0);
        let (x, y) = (f64::from(r.right) - d, f64::from(r.bottom) - d);
        let ring = (d / 7.0).clamp(1.5, 3.0);
        c.fill_path(
            &[ellipse_path(x, y, x + d, y + d)],
            info.color,
            FillRule::NonZero,
        );
        let (x, y, d) = (x + ring, y + ring, d - 2.0 * ring);
        if hollow {
            let w = (d / 5.0).max(1.5);
            c.fill_path(
                &[
                    ellipse_path(x, y, x + d, y + d),
                    ellipse_path(x + w, y + w, x + d - w, y + d - w),
                ],
                fill,
                FillRule::EvenOdd,
            );
        } else {
            c.fill_path(&[ellipse_path(x, y, x + d, y + d)], fill, FillRule::NonZero);
        }
    }
    c.set_antialias(old);
}

// ---------------------------------------------------------------------------
// Avatar
// ---------------------------------------------------------------------------

/// `Avatar`: `Picture` if set, else the initials of `Caption` (or
/// `Initials`) on `Color` (`clDefault`: picked from the name).
#[derive(Debug)]
pub struct Avatar {
    pub ctl: ControlBase,
    picture: Option<Image>,
    pub(crate) initials: String,
    pub(crate) avatar_color: Color,
    pub(crate) shape: AvatarShape,
    pub(crate) status: AvatarStatus,
}

impl Default for Avatar {
    fn default() -> Self {
        Avatar {
            ctl: ControlBase::with_size(40, 40),
            picture: None,
            initials: String::new(),
            avatar_color: Color::DEFAULT,
            shape: AvatarShape::Circle,
            status: AvatarStatus::None,
        }
    }
}

impl Avatar {
    crate::property! {
        /// `Initials`: shown instead of those of `Caption`.
        initials, set_initials: String => Dirty::PAINT;
        /// `Color`: the background of the initials (`clDefault`: from the name).
        avatar_color, set_avatar_color: Color => Dirty::PAINT;
        /// `Shape`: circle or rounded square.
        shape, set_shape: AvatarShape => Dirty::PAINT;
        /// `Status`: the presence dot.
        status, set_status: AvatarStatus => Dirty::PAINT;
    }
    pub fn picture(&self) -> Option<&Image> {
        self.picture.as_ref()
    }
    /// `Picture`.
    pub fn set_picture(&mut self, p: Option<Image>) {
        self.picture = p;
        self.ctl.invalidate();
    }
    /// The initials shown.
    pub fn display_initials(&self) -> String {
        if self.initials.is_empty() {
            initials(self.ctl.caption())
        } else {
            self.initials.clone()
        }
    }
    /// The background color of the initials.
    pub fn display_color(&self) -> Color {
        if self.avatar_color == Color::DEFAULT {
            avatar_color(self.ctl.caption())
        } else {
            self.avatar_color
        }
    }
    /// The avatar's square (client coordinates).
    pub fn avatar_rect(&self) -> Rect {
        let d = self.ctl.width().min(self.ctl.height());
        Rect::bounds(
            (self.ctl.width() - d) / 2,
            (self.ctl.height() - d) / 2,
            d,
            d,
        )
    }
}

crate::impl_component!(Avatar, class = "Avatar", control = ctl);
impl Component for Avatar {}

impl Control for Avatar {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        c.fill_rect(
            Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
            info.color,
        );
        let designing = self.ctl.base.is_designing()
            && self.ctl.caption().is_empty()
            && self.initials.is_empty();
        let name = if designing {
            "Ada Lovelace"
        } else {
            self.ctl.caption()
        };
        let text = if designing {
            initials(name)
        } else {
            self.display_initials()
        };
        paint_avatar(
            c,
            self.avatar_rect(),
            name,
            &text,
            self.picture.as_ref(),
            self.avatar_color,
            self.shape,
            self.status,
            0,
            info,
        );
    }
}

crate::published! {
    impl Avatar {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        Picture: Picture (picture, set_picture);
        Initials: Str (initials, set_initials);
        Color: Color (avatar_color, set_avatar_color);
        Shape: Ident (shape, set_shape);
        Status: Ident (status, set_status);
    }
}

// ---------------------------------------------------------------------------
// AvatarGroup
// ---------------------------------------------------------------------------

/// One person of an [`AvatarGroup`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AvatarItem {
    pub name: String,
    pub picture: Option<Image>,
    pub status: AvatarStatus,
}

impl AvatarItem {
    pub fn new(name: impl Into<String>) -> Self {
        AvatarItem {
            name: name.into(),
            ..Default::default()
        }
    }
}

impl CollectionItem for AvatarItem {
    fn display_name(&self) -> String {
        self.name.clone()
    }
}

crate::published! {
    impl AvatarItem {
        Name: Str (name);
        Picture: Picture (picture);
        Status: Ident (status);
    }
}

/// `OnItemClick` of an [`AvatarGroup`]: the person (-1: the "+N" bubble).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AvatarClickArgs {
    pub index: i32,
}

/// `AvatarGroup`: the avatars of `Items` side by side, each overlapping
/// the one before by `Overlap` with a ring in the background color
/// between them; past `MaxVisible` a "+N" bubble stands for the rest.
#[derive(Debug)]
pub struct AvatarGroup {
    pub ctl: ControlBase,
    items: Collection<AvatarItem>,
    pub(crate) avatar_size: i32,
    pub(crate) overlap: i32,
    pub(crate) max_visible: i32,
    pub(crate) shape: AvatarShape,
    pub on_item_click: Event<AvatarClickArgs>,
}

impl Default for AvatarGroup {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(150, 36);
        ctl.auto_size = true;
        AvatarGroup {
            ctl,
            items: Collection::new(),
            avatar_size: 32,
            overlap: 8,
            max_visible: 5,
            shape: AvatarShape::Circle,
            on_item_click: Event::new(),
        }
    }
}

/// The ring between overlapping avatars.
const RING: i32 = 2;

impl AvatarGroup {
    crate::property! {
        /// `AvatarSize`: each avatar's diameter.
        avatar_size, set_avatar_size: i32 => Dirty::PAINT | Dirty::CONTENT;
        /// `Overlap`: how far each avatar covers the one before.
        overlap, set_overlap: i32 => Dirty::PAINT | Dirty::CONTENT;
        /// `MaxVisible`: avatars shown before "+N" (0: all).
        max_visible, set_max_visible: i32 => Dirty::PAINT | Dirty::CONTENT;
        /// `Shape`.
        shape, set_shape: AvatarShape => Dirty::PAINT;
    }
    pub fn items(&self) -> &Collection<AvatarItem> {
        &self.items
    }
    pub fn items_mut(&mut self) -> &mut Collection<AvatarItem> {
        self.ctl.mark_dirty(Dirty::PAINT | Dirty::CONTENT);
        &mut self.items
    }
    /// Adds a person; the index.
    pub fn add(&mut self, name: impl Into<String>) -> usize {
        self.items_mut().push(AvatarItem::new(name))
    }
    /// How many avatars show, and how many the "+N" bubble stands for.
    pub fn visible_counts(&self) -> (usize, usize) {
        let n = self.items.len();
        let max = if self.max_visible <= 0 {
            n
        } else {
            self.max_visible as usize
        };
        if n > max {
            // The bubble takes the last place.
            let shown = max.saturating_sub(1).max(1).min(n);
            (shown, n - shown)
        } else {
            (n, 0)
        }
    }
    /// The squares of the avatars shown, then the bubble's (client
    /// coordinates).
    pub fn slot_rects(&self) -> Vec<Rect> {
        let (shown, more) = self.visible_counts();
        let s = self.avatar_size.max(8);
        let step = (s - self.overlap).max(1);
        let top = (self.ctl.height() - s) / 2;
        (0..shown + usize::from(more > 0))
            .map(|i| Rect::bounds(RING + i as i32 * step, top, s, s))
            .collect()
    }
    /// The person at a point (-1: the bubble), the topmost (later ones
    /// cover earlier ones).
    pub fn item_at(&self, x: i32, y: i32) -> Option<i32> {
        let (shown, _) = self.visible_counts();
        let p = Point::new(x, y);
        self.slot_rects()
            .iter()
            .enumerate()
            .rev()
            .find(|(_, r)| r.contains(p))
            .map(|(i, _)| if i >= shown { -1 } else { i as i32 })
    }
}

crate::impl_component!(AvatarGroup, class = "AvatarGroup", control = ctl);
impl Component for AvatarGroup {}

impl Control for AvatarGroup {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn preferred_size(&self, _m: &dyn TextMetrics) -> Option<Size> {
        let n = self.slot_rects().len().max(1) as i32;
        let s = self.avatar_size.max(8);
        Some(Size::new(
            2 * RING + s + (n - 1) * (s - self.overlap).max(1),
            s + 2 * RING,
        ))
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        if args.button == MouseButton::Left
            && let Some(i) = self.item_at(args.x, args.y)
        {
            let mut a = AvatarClickArgs { index: i };
            crate::fire!(self.on_item_click, app, self, &mut a);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        c.fill_rect(
            Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
            info.color,
        );
        let sample: Vec<AvatarItem>;
        let (items, rects, more) = if self.items.is_empty() && self.ctl.base.is_designing() {
            sample = [
                "Ada Lovelace",
                "Alan Turing",
                "Grace Hopper",
                "Linus Torvalds",
            ]
            .iter()
            .map(|n| AvatarItem::new(*n))
            .collect();
            let mut g = AvatarGroup {
                avatar_size: self.avatar_size,
                overlap: self.overlap,
                max_visible: self.max_visible,
                ..AvatarGroup::default()
            };
            g.ctl.set_size(self.ctl.width(), self.ctl.height());
            for it in &sample {
                g.items.push(it.clone());
            }
            (sample.clone(), g.slot_rects(), g.visible_counts().1)
        } else {
            (
                self.items.iter().cloned().collect(),
                self.slot_rects(),
                self.visible_counts().1,
            )
        };
        if c.character_cell().is_some() {
            let mut s: Vec<String> = items
                .iter()
                .take(rects.len() - usize::from(more > 0))
                .map(|i| initials(&i.name))
                .collect();
            if more > 0 {
                s.push(format!("+{more}"));
            }
            c.text_out(
                Point::new(0, 0),
                &s.join(" "),
                &info.font,
                Color::WINDOW_TEXT,
            );
            return;
        }
        let hc = crate::visuals::hc();
        for (i, r) in rects.iter().enumerate() {
            // The ring that separates it from the one it covers.
            let old = c.set_antialias(true);
            c.fill_path(
                &[shape_path(*r, self.shape, f64::from(RING))],
                info.color,
                FillRule::NonZero,
            );
            c.set_antialias(old);
            match items
                .get(i)
                .filter(|_| i < rects.len() - usize::from(more > 0))
            {
                Some(it) => {
                    let covered = if i + 1 < rects.len() {
                        (self.overlap + RING).max(0)
                    } else {
                        1
                    };
                    paint_avatar(
                        c,
                        *r,
                        &it.name,
                        &initials(&it.name),
                        it.picture.as_ref(),
                        Color::DEFAULT,
                        self.shape,
                        it.status,
                        covered,
                        info,
                    )
                }
                None => {
                    let fill = crate::graphics::themed_color(
                        Color::Rgb(225, 226, 230),
                        Color::BTN_FACE,
                        Color::BTN_TEXT,
                        0.2,
                    );
                    let old = c.set_antialias(true);
                    c.fill_path(
                        &[shape_path(*r, self.shape, 0.0)],
                        if hc { Color::WINDOW } else { fill },
                        FillRule::NonZero,
                    );
                    if hc {
                        c.fill_path(
                            &[
                                shape_path(*r, self.shape, 0.0),
                                shape_path(*r, self.shape, -1.5),
                            ],
                            Color::WINDOW_TEXT,
                            FillRule::EvenOdd,
                        );
                    }
                    c.set_antialias(old);
                    let mut font = info.font.clone().with_style(FontStyle::Bold);
                    font.size =
                        ((f64::from(r.height()) * 0.32 * 72.0 / 96.0).round() as i32).max(6);
                    let fg = if !info.enabled {
                        Color::GRAY_TEXT
                    } else {
                        Color::WINDOW_TEXT
                    };
                    c.text_rect(
                        *r,
                        &format!("+{more}"),
                        &font,
                        fg,
                        Alignment::Center,
                        TextLayout::Center,
                    );
                }
            }
        }
    }
}

crate::published! {
    impl AvatarGroup {
        @base ctl;
        Items: Collection (items);
        AvatarSize: Int (avatar_size, set_avatar_size);
        Overlap: Int (overlap, set_overlap);
        MaxVisible: Int (max_visible, set_max_visible);
        Shape: Ident (shape, set_shape);
        AutoSize: Bool { get(s) s.ctl.auto_size(); set(s, v) s.ctl.set_auto_size(v); }
        OnItemClick: Event (on_item_click);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    crate::event::register_args_type::<AvatarClickArgs>("ccl::avatar::AvatarClickArgs");
    classes.register::<Avatar>();
    classes.register::<AvatarGroup>();
}

/// "Ada Lovelace, online".
#[cfg_attr(not(feature = "accessibility"), allow(dead_code))]
fn spoken(name: &str, status: AvatarStatus) -> String {
    if status == AvatarStatus::None || name.is_empty() {
        name.to_string()
    } else {
        format!("{name}, {}", status.label())
    }
}

#[cfg(feature = "accessibility")]
pub(crate) fn register_accessibility() {
    use crate::access::tree::{AccessibleItem, set_class_accessible_items};
    use crate::access::{AccessibleRole as R, set_class_accessible_info};
    set_class_accessible_info::<Avatar>(|a, _app, info| {
        info.name = spoken(a.ctl.caption(), a.status);
    });
    set_class_accessible_info::<AvatarGroup>(|g, _app, info| {
        if info.name.is_empty() {
            info.name = format!("{} people", g.items.len());
        }
    });
    set_class_accessible_items::<AvatarGroup>(|g, _app, out| {
        let (shown, more) = g.visible_counts();
        let rects = g.slot_rects();
        for (i, it) in g.items.iter().take(shown).enumerate() {
            out.push(
                AccessibleItem::new(i as u32, R::Graphic, spoken(&it.name, it.status))
                    .with_bounds(rects.get(i).copied().unwrap_or_default()),
            );
        }
        if more > 0 {
            let names: Vec<&str> = g
                .items
                .iter()
                .skip(shown)
                .map(|i| i.name.as_str())
                .collect();
            let mut it = AccessibleItem::new(shown as u32, R::StaticText, format!("{more} more"))
                .with_bounds(rects.get(shown).copied().unwrap_or_default());
            it.description = names.join(", ");
            out.push(it);
        }
    });
}
