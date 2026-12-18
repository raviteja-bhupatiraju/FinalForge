//! Buttons with glyphs: `SpeedButton`, `BitBtn` (Lazarus `buttons.pp`)
//! and `ToggleBox`.
//!
//! They are drawn by CCL (a native push button cannot show an image list
//! glyph next to its caption without a visual-styles manifest), with the
//! same hot / pressed look as the tool buttons.

use crate::app::App;
use crate::comctrls::{down_fill, down_frame, hot_fill, hot_frame};
use crate::component::{Component, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, Image, PenStyle, TextMetrics};
use crate::imglist::ImageList;
use crate::messages::*;
use crate::stdctrls::CheckBoxState;
use crate::types::*;

/// How a button face is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FaceState {
    pub hot: bool,
    pub down: bool,
    /// Emphasized: the default button (an accent frame inside the face).
    /// The keyboard focus is a ring ([`crate::visuals::focus_ring`]).
    pub focused: bool,
    pub enabled: bool,
    /// Flat buttons show a face only when hot or down.
    pub flat: bool,
    /// How far the hover color has faded in, 0..=255
    /// ([`crate::visuals::HoverFade`]); 0 with `hot` set means fully hot.
    pub hot_level: u8,
}

impl FaceState {
    /// The default button's emphasized face (`focused` is its flag).
    fn default_look(&self) -> bool {
        self.focused && !self.flat
    }
    /// How hot, 0 to 1.
    fn hot_amount(&self) -> f64 {
        match (self.hot, self.hot_level) {
            (true, 0) => 1.0,
            (_, l) => f64::from(l) / 255.0,
        }
    }
}

/// A hover level (0 to 1) as [`FaceState::hot_level`].
pub fn hot_level(level: f64) -> u8 {
    (level.clamp(0.0, 1.0) * 255.0).round() as u8
}

thread_local! {
    /// The face drawn last is the accent one (a default button): its text is
    /// `on_accent`.
    static ACCENT_FACE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The color of the caption on the button face just drawn: `on_accent` on
/// a default button's accent face, else the usual text colors.
pub(crate) fn face_text_color(enabled: bool) -> Color {
    if crate::visuals::ml::on() {
        let on = ACCENT_FACE.with(std::cell::Cell::get);
        return match (enabled, on) {
            (false, _) => crate::visuals::ml::disabled(
                crate::visuals::ml::on_surface(),
                crate::visuals::ml::surface(),
            ),
            (true, true) => crate::visuals::ml::on_primary(),
            (true, false) => crate::visuals::ml::on_surface(),
        };
    }
    if enabled
        && ACCENT_FACE.with(std::cell::Cell::get)
        && let Some(t) = crate::visuals::chrome_tokens()
    {
        return t.on_accent;
    }
    if enabled {
        Color::BTN_TEXT
    } else {
        Color::GRAY_TEXT
    }
}

/// The Material 3 button face: a pill (at most 48 dp tall); the default button
/// is filled with the primary color, others are tonal, flat ones text buttons
/// with a state layer when hovered or pressed.
fn draw_material_face(c: &mut dyn Canvas, r: Rect, s: FaceState, hot: f64) {
    use crate::visuals::ml;
    let r = if r.height() > 48 {
        Rect::new(
            r.left,
            r.top + (r.height() - 48) / 2,
            r.right,
            r.top + (r.height() - 48) / 2 + 48,
        )
    } else {
        r
    };
    let rad = r.height() / 2;
    let layer = if s.down { 0.12 } else { 0.08 * hot };
    if !s.enabled {
        if !s.flat {
            ml::fill_rr(
                c,
                r,
                rad,
                crate::visuals::mix(ml::surface(), ml::on_surface(), 0.12),
            );
        }
        return;
    }
    if s.default_look() {
        ml::fill_rr(
            c,
            r,
            rad,
            crate::visuals::mix(ml::primary(), ml::on_primary(), layer),
        );
        ACCENT_FACE.with(|f| f.set(true));
    } else if s.flat {
        if layer > 0.0 {
            ml::fill_rr(
                c,
                r,
                rad,
                crate::visuals::mix(ml::surface(), ml::primary(), layer),
            );
        }
    } else {
        ml::fill_rr(
            c,
            r,
            rad,
            crate::visuals::mix(ml::tonal(), ml::on_surface(), layer),
        );
    }
}

/// The tokens' button face: rounded corners, a 1 px border token line, the
/// accent filling the default button, a faint tint when hot.
fn draw_chrome_face(
    c: &mut dyn Canvas,
    r: Rect,
    s: FaceState,
    hot: f64,
    t: &crate::styles::tokens::DesignTokens,
) {
    let radius = t.radius_small;
    if s.default_look() && s.enabled {
        let fill = if s.down {
            t.accent_pressed
        } else {
            crate::visuals::mix(t.accent, t.accent_hover, hot)
        };
        crate::visuals::fill_round(c, r, radius, fill);
        ACCENT_FACE.with(|f| f.set(true));
        return;
    }
    if !s.enabled && s.flat && !s.down {
        return;
    }
    let (fill, frame) = if !s.enabled {
        (t.face, t.border)
    } else if s.down {
        (t.accent_subtle, t.accent)
    } else if hot > 0.0 {
        let from = if s.flat {
            (t.face, t.face)
        } else {
            (t.face, t.border)
        };
        (
            crate::visuals::mix(from.0, t.hover, hot),
            crate::visuals::mix(from.1, t.border, hot),
        )
    } else if s.flat {
        return;
    } else {
        (t.face, t.border)
    };
    crate::visuals::fill_round(c, r, radius, fill);
    crate::visuals::stroke_round(c, r, radius, frame);
}

/// Draws a push button face (modern flat style).  High contrast: the
/// face color with a `clBtnText` frame (`clGrayText` disabled), a
/// `clHighlight` frame two pixels wide when hot or down.
pub fn draw_button_face(c: &mut dyn Canvas, r: Rect, s: FaceState) {
    if c.character_cell().is_some() {
        if !s.flat || s.down {
            c.frame_rect(r, Color::BTN_TEXT);
        }
        return;
    }
    let hot = if s.enabled { s.hot_amount() } else { 0.0 };
    if crate::visuals::hc() {
        let frame = if !s.enabled {
            Color::GRAY_TEXT
        } else if s.down || hot >= 0.5 {
            Color::HIGHLIGHT
        } else {
            Color::BTN_TEXT
        };
        if s.flat && !s.down && hot < 0.5 {
            return;
        }
        c.fill_rect(r, Color::BTN_FACE);
        c.frame_rect(r, frame);
        if s.enabled && (s.down || hot >= 0.5 || s.focused) {
            c.frame_rect(r.inflate(-1, -1), frame);
        }
        return;
    }
    ACCENT_FACE.with(|f| f.set(false));
    if crate::visuals::ml::on() {
        draw_material_face(c, r, s, hot);
        return;
    }
    if let Some(t) = crate::visuals::chrome_tokens() {
        draw_chrome_face(c, r, s, hot, &t);
        return;
    }
    let normal = (
        crate::graphics::themed_color(
            Color::Rgb(225, 225, 225),
            Color::BTN_FACE,
            Color::BTN_TEXT,
            0.1,
        ),
        crate::graphics::themed_color(
            Color::Rgb(173, 173, 173),
            Color::BTN_FACE,
            Color::BTN_TEXT,
            0.3,
        ),
    );
    let (fill, frame) = if !s.enabled && s.flat && !s.down {
        return;
    } else if !s.enabled {
        (
            crate::graphics::themed_color(
                Color::Rgb(204, 204, 204),
                Color::BTN_FACE,
                Color::BTN_TEXT,
                0.05,
            ),
            crate::graphics::themed_color(
                Color::Rgb(191, 191, 191),
                Color::BTN_FACE,
                Color::BTN_TEXT,
                0.15,
            ),
        )
    } else if s.down {
        (down_fill(), down_frame())
    } else if hot > 0.0 {
        let from = if s.flat {
            (Color::BTN_FACE, Color::BTN_FACE)
        } else {
            normal
        };
        (
            crate::visuals::mix(from.0, hot_fill(), hot),
            crate::visuals::mix(from.1, hot_frame(), hot),
        )
    } else if s.flat {
        return;
    } else {
        normal
    };
    c.fill_rect(r, fill);
    c.frame_rect(r, frame);
    if s.focused && !s.flat {
        c.frame_rect(r.inflate(-1, -1), down_frame());
    }
}

crate::ccl_enum! {
    /// `TButtonLayout`: where the glyph sits relative to the caption.
    pub enum ButtonLayout {
        GlyphLeft => "blGlyphLeft",
        GlyphRight => "blGlyphRight",
        GlyphTop => "blGlyphTop",
        GlyphBottom => "blGlyphBottom",
    }
}

/// Draws `glyph` and `caption` inside `r` in `layout`.  `margin` -1
/// centers them together; otherwise the glyph sits `margin` pixels from
/// its edge and the caption is centered in the space left.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_glyph_and_caption(
    c: &mut dyn Canvas,
    r: Rect,
    glyph: Option<&Image>,
    caption: &str,
    layout: ButtonLayout,
    spacing: i32,
    margin: i32,
    info: &PaintInfo,
    offset: i32,
) {
    let color = face_text_color(info.enabled);
    let coarse = c.character_cell().is_some();
    let glyph = glyph.filter(|_| !coarse);
    // In the Material look an icon of the default color takes the button's text color (a dark icon on a dark
    // surface would not show).
    #[cfg(feature = "icons")]
    let tinted = if crate::visuals::ml::on() && info.enabled {
        glyph.and_then(|g| {
            let i = crate::icons::image_icon(g).filter(|i| i.color == Color::DEFAULT)?;
            Some(crate::icons::icon_image(
                i.data()?,
                g.size().cx.max(1),
                color,
            ))
        })
    } else {
        None
    };
    #[cfg(feature = "icons")]
    let glyph = tinted.as_ref().or(glyph);
    let ts = if caption.is_empty() {
        Size::default()
    } else {
        c.text_extent(&crate::menus::split_accel(caption).0, &info.font)
    };
    let gs = glyph.map(|g| g.size()).unwrap_or_default();
    let gap = if glyph.is_some() && !caption.is_empty() {
        spacing
    } else {
        0
    };
    let (cx, cy) = (
        i32::midpoint(r.left, r.right) + offset,
        i32::midpoint(r.top, r.bottom) + offset,
    );
    let (gp, tp) = match layout {
        ButtonLayout::GlyphLeft | ButtonLayout::GlyphRight if margin >= 0 && glyph.is_some() => {
            if layout == ButtonLayout::GlyphLeft {
                let gx = r.left + margin + offset;
                let rest = Rect::new(gx + gs.cx + gap, r.top, r.right, r.bottom);
                // VCL: a caption `Spacing` after the glyph; centered in the
                // rest only with `Spacing = -1`.
                let tx = if spacing >= 0 {
                    rest.left
                } else {
                    i32::midpoint(rest.left, rest.right) - ts.cx / 2
                };
                (
                    Point::new(gx, cy - gs.cy / 2),
                    Point::new(tx, cy - ts.cy / 2),
                )
            } else {
                let gx = r.right - margin - gs.cx + offset;
                let rest = Rect::new(r.left, r.top, gx - gap, r.bottom);
                let tx = if spacing >= 0 {
                    rest.right - ts.cx
                } else {
                    i32::midpoint(rest.left, rest.right) - ts.cx / 2
                };
                (
                    Point::new(gx, cy - gs.cy / 2),
                    Point::new(tx, cy - ts.cy / 2),
                )
            }
        }
        ButtonLayout::GlyphTop | ButtonLayout::GlyphBottom if margin >= 0 && glyph.is_some() => {
            if layout == ButtonLayout::GlyphTop {
                let gy = r.top + margin + offset;
                let rest = Rect::new(r.left, gy + gs.cy + gap, r.right, r.bottom);
                (
                    Point::new(cx - gs.cx / 2, gy),
                    Point::new(
                        cx - ts.cx / 2,
                        i32::midpoint(rest.top, rest.bottom) - ts.cy / 2,
                    ),
                )
            } else {
                let gy = r.bottom - margin - gs.cy + offset;
                let rest = Rect::new(r.left, r.top, r.right, gy - gap);
                (
                    Point::new(cx - gs.cx / 2, gy),
                    Point::new(
                        cx - ts.cx / 2,
                        i32::midpoint(rest.top, rest.bottom) - ts.cy / 2,
                    ),
                )
            }
        }
        ButtonLayout::GlyphLeft | ButtonLayout::GlyphRight => {
            let total = gs.cx + gap + ts.cx;
            let x0 = cx - total / 2;
            if layout == ButtonLayout::GlyphLeft {
                (
                    Point::new(x0, cy - gs.cy / 2),
                    Point::new(x0 + gs.cx + gap, cy - ts.cy / 2),
                )
            } else {
                (
                    Point::new(x0 + ts.cx + gap, cy - gs.cy / 2),
                    Point::new(x0, cy - ts.cy / 2),
                )
            }
        }
        ButtonLayout::GlyphTop | ButtonLayout::GlyphBottom => {
            let total = gs.cy + gap + ts.cy;
            let y0 = cy - total / 2;
            if layout == ButtonLayout::GlyphTop {
                (
                    Point::new(cx - gs.cx / 2, y0),
                    Point::new(cx - ts.cx / 2, y0 + gs.cy + gap),
                )
            } else {
                (
                    Point::new(cx - gs.cx / 2, y0 + ts.cy + gap),
                    Point::new(cx - ts.cx / 2, y0),
                )
            }
        }
    };
    if let Some(g) = glyph {
        c.draw_image(gp, g);
    }
    if !caption.is_empty() {
        text_out_accel(c, tp, caption, &info.font, color);
    }
}

/// Draws a caption at `p` the way a button shows it: `&x` underlines `x`
/// (the accelerator), `&&` is `&`.
pub(crate) fn text_out_accel(
    c: &mut dyn Canvas,
    p: Point,
    caption: &str,
    font: &Font,
    color: Color,
) {
    let (text, at) = crate::menus::split_accel(caption);
    c.text_out(p, &text, font, color);
    if let Some(at) = at {
        let end = at + text[at..].chars().next().map_or(0, char::len_utf8);
        let x = p.x + c.text_width(&text[..at], font);
        let w = c.text_width(&text[at..end], font);
        if c.character_cell().is_none() {
            let y = p.y + c.text_height(font) - 2;
            c.line(
                Point::new(x, y),
                Point::new(x + w, y),
                color,
                PenStyle::Solid,
            );
        } else {
            c.underline_span(Point::new(x, p.y), w);
        }
    }
}

crate::ccl_enum! {
    /// `TGlyphShowMode` (LCL): whether a button shows its glyph.
    pub enum GlyphShowMode {
        Always => "gsmAlways",
        Never => "gsmNever",
        Application => "gsmApplication",
        System => "gsmSystem",
    }
}

/// The glyph properties `SpeedButton` and `BitBtn` share: an own `Glyph`
/// strip of `NumGlyphs` frames (up, disabled, down, held down) and the
/// per-state image indexes into `Images`.
#[derive(Clone, Debug, PartialEq)]
pub struct ButtonGlyph {
    pub glyph: Option<Image>,
    pub num_glyphs: i32,
    pub margin: i32,
    pub hot_image_index: i32,
    pub pressed_image_index: i32,
    pub disabled_image_index: i32,
    pub selected_image_index: i32,
    pub show_mode: GlyphShowMode,
    /// `IconName`: a bundled icon (feature `icons`), drawn in the button's
    /// text color instead of `Glyph`.
    pub icon: crate::picture::IconRef,
}

impl Default for ButtonGlyph {
    fn default() -> Self {
        ButtonGlyph {
            glyph: None,
            num_glyphs: 1,
            margin: -1,
            hot_image_index: -1,
            pressed_image_index: -1,
            disabled_image_index: -1,
            selected_image_index: -1,
            show_mode: GlyphShowMode::Always,
            icon: crate::picture::IconRef::default(),
        }
    }
}

/// What a button looks like right now, for picking its glyph.
#[derive(Clone, Copy, Debug, Default)]
pub struct GlyphState {
    pub enabled: bool,
    pub hot: bool,
    pub pressed: bool,
    pub down: bool,
    pub focused: bool,
}

impl ButtonGlyph {
    /// Frame `i` of the `Glyph` strip (`NumGlyphs` frames side by side).
    pub fn frame(&self, i: i32) -> Option<Image> {
        let g = self.glyph.as_ref()?;
        let n = self.num_glyphs.clamp(1, 4);
        let w = g.width / n;
        if w <= 0 {
            return None;
        }
        let i = if i < n { i } else { 0 };
        let mut out = Image::new(w, g.height);
        for y in 0..g.height {
            for x in 0..w {
                out.set_pixel(x, y, g.pixel(i * w + x, y));
            }
        }
        Some(out)
    }
    /// The symbol a character canvas shows for the glyph: the `IconName`, else the image list's symbol for the
    /// state's image, else `fallback`.
    pub fn cell_symbol(
        &self,
        il: Option<&ImageList>,
        image_index: i32,
        fallback: Option<char>,
    ) -> Option<char> {
        if self.show_mode == GlyphShowMode::Never {
            return None;
        }
        crate::comctrls::cell_icons::glyph(self.icon.spec())
            .or_else(|| {
                il.filter(|_| image_index >= 0)
                    .and_then(|il| il.cell_glyph(image_index))
            })
            .or(fallback)
    }
    /// The image to draw: `Images[index for the state]`, else the `Glyph`
    /// frame for the state, else `fallback`.  Grayed when disabled and no
    /// disabled image is given.
    pub fn pick(
        &self,
        il: Option<&ImageList>,
        image_index: i32,
        st: GlyphState,
        fallback: Option<Image>,
    ) -> Option<Image> {
        if self.show_mode == GlyphShowMode::Never {
            return None;
        }
        if let Some(il) = il
            && image_index >= 0
        {
            let alt = if !st.enabled {
                self.disabled_image_index
            } else if st.pressed && st.hot {
                self.pressed_image_index
            } else if st.hot {
                self.hot_image_index
            } else if st.focused {
                self.selected_image_index
            } else {
                -1
            };
            if alt >= 0
                && let Some(img) = il.get(alt)
            {
                return Some(img.clone());
            }
            let img = il.get(image_index)?;
            return Some(if st.enabled {
                img.clone()
            } else {
                img.grayed()
            });
        }
        if let Some(img) = self.icon.image() {
            return Some(if st.enabled {
                img.clone()
            } else {
                img.grayed()
            });
        }
        if self.glyph.is_some() {
            let n = self.num_glyphs.clamp(1, 4);
            let frame = if !st.enabled && n >= 2 {
                1
            } else if st.down && n >= 4 {
                3
            } else if (st.down || (st.pressed && st.hot)) && n >= 3 {
                2
            } else {
                0
            };
            let img = self.frame(frame)?;
            return Some(if !st.enabled && n < 2 {
                img.grayed()
            } else {
                img
            });
        }
        fallback.map(|f| if st.enabled { f } else { f.grayed() })
    }
}

/// What a button shows on a character canvas: its caption led by the symbol of its glyph (a pixel canvas: unchanged).
fn cell_caption(
    c: &dyn Canvas,
    glyph: &ButtonGlyph,
    il: Option<&ImageList>,
    image_index: i32,
    fallback: Option<char>,
    caption: &str,
) -> String {
    if c.character_cell().is_none() {
        return caption.to_string();
    }
    crate::comctrls::cell_icons::captioned(glyph.cell_symbol(il, image_index, fallback), caption)
}

/// The symbol of a `TBitBtnKind` glyph.
fn kind_symbol(kind: BitBtnKind) -> Option<char> {
    let icon = match kind {
        BitBtnKind::Custom => return None,
        BitBtnKind::Ok | BitBtnKind::Yes | BitBtnKind::All | BitBtnKind::YesToAll => "check",
        BitBtnKind::Help => "circle-help",
        BitBtnKind::No | BitBtnKind::NoToAll => "ban",
        BitBtnKind::Cancel | BitBtnKind::Abort | BitBtnKind::Close => "x",
        BitBtnKind::Retry => "refresh-cw",
        BitBtnKind::Ignore => "play",
    };
    crate::comctrls::cell_icons::glyph(icon)
}

fn image_list_of(app: &App, images: Option<ComponentId>) -> Option<&ImageList> {
    images.and_then(|i| app.get::<ImageList>(i))
}

/// Draws a small down arrow centered in `r`.
fn draw_arrow(c: &mut dyn Canvas, r: Rect, color: Color) {
    let (ax, ay) = (
        i32::midpoint(r.left, r.right),
        i32::midpoint(r.top, r.bottom) - 1,
    );
    for i in 0..3 {
        c.line(
            Point::new(ax - 2 + i, ay + i),
            Point::new(ax + 3 - i, ay + i),
            color,
            PenStyle::Solid,
        );
    }
}

// ---------------------------------------------------------------------------
// SpeedButton
// ---------------------------------------------------------------------------

/// `SpeedButton`: a flat button that never takes the focus.  Buttons with
/// the same non-zero `GroupIndex` in a parent act like radio buttons;
/// `AllowAllUp` lets the down one be released.
#[derive(Debug)]
pub struct SpeedButton {
    pub(crate) ctl: ControlBase,
    pub(crate) group_index: i32,
    down: bool,
    pub(crate) all_up: bool,
    pub(crate) flat: bool,
    pub(crate) images: Option<ComponentId>,
    pub(crate) image_index: i32,
    pub(crate) show_caption: bool,
    pub(crate) layout: ButtonLayout,
    pub(crate) spacing: i32,
    pressed: bool,
    /// When `Down` was last set to true (see `DOWN_SEQ`); 0 when no
    /// release of the rest of the group is pending.
    down_seq: u64,
    pub(crate) glyph: ButtonGlyph,
    pub(crate) transparent: bool,
    pub(crate) drop_down_menu: Option<ComponentId>,
    /// The press began on the drop-down arrow.
    arrow_pressed: bool,
    /// The hover color fading in and out.
    hover: crate::visuals::HoverFade,
    /// `OnDropDownClick`: the arrow of a button with a `DropDownMenu` was
    /// clicked (before the menu shows).
    pub on_drop_down_click: Event<()>,
}

/// Orders `set_down(true)` calls, so that the latest one wins when the
/// group is made exclusive on the next idle cycle.
static DOWN_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl Default for SpeedButton {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(23, 22);
        ctl.tab_stop = false;
        SpeedButton {
            ctl,
            group_index: 0,
            down: false,
            all_up: false,
            flat: false,
            images: None,
            image_index: -1,
            show_caption: true,
            layout: ButtonLayout::GlyphLeft,
            spacing: 4,
            pressed: false,
            down_seq: 0,
            glyph: ButtonGlyph::default(),
            transparent: false,
            drop_down_menu: None,
            arrow_pressed: false,
            hover: crate::visuals::HoverFade::new(),
            on_drop_down_click: Event::new(),
        }
    }
}

impl SpeedButton {
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    crate::property! {
        /// `AllowAllUp`: the down button of a group can be released.
        all_up, set_all_up: bool;
        /// `Flat`: show the face only while hot or down.
        flat, set_flat: bool => Dirty::PAINT;
        /// `Images`: the image list the glyph comes from.
        images, set_images: Option<ComponentId> => Dirty::PAINT;
        /// `ImageIndex`: the glyph in `Images`; -1 for none.
        image_index, set_image_index: i32 => Dirty::PAINT;
        /// `ShowCaption`: draw the caption next to the glyph.
        show_caption, set_show_caption: bool => Dirty::PAINT;
        /// `Layout`: where the glyph sits relative to the caption.
        layout, set_layout: ButtonLayout => Dirty::PAINT;
        /// `Spacing`: the gap between glyph and caption.
        spacing, set_spacing: i32 => Dirty::PAINT;
        /// `Transparent`: an idle flat button shows its parent through.
        transparent, set_transparent: bool => Dirty::PAINT;
        /// `DropDownMenu`: a menu shown from an arrow at the right
        /// (`TJvArrowButton`).
        drop_down_menu, set_drop_down_menu: Option<ComponentId> => Dirty::PAINT;
    }
    /// The glyph properties (`Glyph`, `NumGlyphs`, `Margin`, state images).
    pub fn glyph(&self) -> &ButtonGlyph {
        &self.glyph
    }
    pub fn glyph_mut(&mut self) -> &mut ButtonGlyph {
        self.ctl.invalidate();
        &mut self.glyph
    }
    /// `IconName`.
    pub fn icon_name(&self) -> &str {
        self.glyph.icon.spec()
    }
    /// `IconName :=` (`save`, `heart|clRed`; `''`: none): a bundled icon
    /// (feature `icons`) in the button's text color.
    pub fn set_icon_name(&mut self, v: &str) {
        self.glyph_mut().icon.set(v, crate::picture::IconRef::SIZE);
    }
    /// The drop-down arrow's part of the button, with a `DropDownMenu`.
    pub fn arrow_rect(&self) -> Option<Rect> {
        self.drop_down_menu.map(|_| {
            Rect::new(
                self.ctl.width() - ARROW_WIDTH,
                0,
                self.ctl.width(),
                self.ctl.height(),
            )
        })
    }
    /// `OnDropDownClick`, then `DropDownMenu` under the button.
    pub fn drop_down(&mut self, app: &mut App) {
        crate::fire!(self.on_drop_down_click, app, self, &mut ());
        drop_down_menu(app, &self.ctl, self.drop_down_menu);
    }
    /// `GroupIndex`: buttons with the same non-zero index in a parent act
    /// like radio buttons.
    pub fn group_index(&self) -> i32 {
        self.group_index
    }
    /// `GroupIndex := n`; a button leaving all groups (0) comes up.
    pub fn set_group_index(&mut self, n: i32) {
        if n != self.group_index {
            self.group_index = n;
            if n == 0 && self.down {
                self.down = false;
                self.down_seq = 0;
            }
            self.ctl.invalidate();
        }
    }
    /// `Down`: the button is held down (only within a group).
    pub fn down(&self) -> bool {
        self.down
    }
    /// `Down`: only a grouped button stays down (Lazarus `SetDown`).  The
    /// other buttons of the group are released on the next idle cycle.
    pub fn set_down(&mut self, v: bool) {
        let v = v && self.group_index != 0;
        if v != self.down {
            self.down = v;
            self.down_seq = if v {
                DOWN_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            } else {
                0
            };
            self.ctl.invalidate();
        }
    }
    /// Releases the other buttons of the group in the same parent
    /// (`UpdateExclusive`).
    fn release_group(&self, app: &mut App) {
        let me = self.ctl.base.id();
        let Some(p) = self.ctl.parent() else { return };
        let sibs: Vec<ComponentId> = app
            .control(p)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default();
        for s in sibs {
            if s == me {
                continue;
            }
            if let Some(b) = app.get_mut::<SpeedButton>(s)
                && b.group_index == self.group_index
                && b.down
            {
                b.down = false;
                b.down_seq = 0;
                b.ctl.invalidate();
            }
        }
    }
}

/// The width of a speed button's drop-down arrow.
const ARROW_WIDTH: i32 = 12;

/// Pops `menu` up under the control `ctl` (which may be taken out of the
/// registry, so the position is found through its parent).
fn drop_down_menu(app: &mut App, ctl: &ControlBase, menu: Option<ComponentId>) {
    let Some(menu) = menu.filter(|m| app.exists(*m)) else {
        return;
    };
    let Some(parent) = ctl.parent() else { return };
    let Some(form) = app.nearest_form(parent) else {
        return;
    };
    let b = ctl.bounds();
    let at = app.client_to_form(parent, Point::new(b.left, b.bottom));
    app.popup(menu, form, at, Some(ctl.base.id()));
}

crate::impl_component!(SpeedButton, class = "SpeedButton", control = ctl);
impl Component for SpeedButton {
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove {
            if self.images == Some(component) {
                self.images = None;
            }
            if self.drop_down_menu == Some(component) {
                self.drop_down_menu = None;
            }
        }
    }
    fn wants_idle(&self) -> bool {
        self.down_seq != 0
    }
    fn idle(&mut self, app: &mut App) {
        let seq = std::mem::take(&mut self.down_seq);
        if !self.down || seq == 0 {
            return;
        }
        // A sibling put down later wins.
        let me = self.ctl.base.id();
        let sibs: Vec<ComponentId> = self
            .ctl
            .parent()
            .and_then(|p| app.control(p))
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default();
        let newer = sibs.iter().any(|s| {
            *s != me
                && app.get::<SpeedButton>(*s).is_some_and(|b| {
                    b.group_index == self.group_index && b.down && b.down_seq > seq
                })
        });
        if newer {
            self.down = false;
            self.ctl.invalidate();
        } else {
            self.release_group(app);
        }
    }
}

impl Control for SpeedButton {
    fn accepts_children(&self) -> bool {
        false
    }
    fn can_focus(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        if args.button == MouseButton::Left {
            self.pressed = true;
            self.arrow_pressed = self
                .arrow_rect()
                .is_some_and(|r| r.contains(Point::new(args.x, args.y)));
            self.ctl.invalidate();
        }
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        if self.pressed {
            self.pressed = false;
            self.ctl.invalidate();
        }
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn mouse_enter(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, Some(0));
        crate::fire!(self.ctl.on_mouse_enter, app, self, &mut ());
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, None);
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn click(&mut self, app: &mut App) {
        if std::mem::take(&mut self.arrow_pressed) {
            self.drop_down(app);
            return;
        }
        if self.group_index != 0 {
            if !self.down {
                self.release_group(app);
                self.down = true;
                self.down_seq = 0;
                self.ctl.invalidate();
            } else if self.all_up {
                self.down = false;
                self.ctl.invalidate();
            }
        }
        if let Some(action) = self.ctl.action
            && !self.ctl.on_click.is_assigned()
        {
            app.execute_action(action);
            return;
        }
        crate::fire!(self.ctl.on_click, app, self, &mut ());
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        let hot = self.ctl.mouse_over && info.enabled;
        let down = (self.pressed && hot && !self.arrow_pressed) || self.down;
        if !(self.transparent && self.flat && !hot && !down) {
            c.fill_rect(r, info.color);
        }
        draw_button_face(
            c,
            r,
            FaceState {
                down,
                enabled: info.enabled,
                flat: self.flat,
                hot_level: hot_level(self.hover.level(0)),
                ..Default::default()
            },
        );
        let st = GlyphState {
            enabled: info.enabled,
            hot,
            pressed: self.pressed,
            down: self.down,
            focused: false,
        };
        let glyph = self
            .glyph
            .pick(image_list_of(app, self.images), self.image_index, st, None);
        let caption = if self.show_caption {
            self.ctl.caption()
        } else {
            ""
        };
        let caption = &cell_caption(
            c,
            &self.glyph,
            image_list_of(app, self.images),
            self.image_index,
            None,
            caption,
        );
        let mut content = r;
        if let Some(ar) = self.arrow_rect() {
            let color = if info.enabled {
                Color::BTN_TEXT
            } else {
                Color::GRAY_TEXT
            };
            if c.character_cell().is_some() {
                c.text_rect(
                    ar,
                    "▾",
                    &info.font,
                    color,
                    Alignment::Center,
                    TextLayout::Center,
                );
            } else {
                if self.pressed && hot && self.arrow_pressed {
                    draw_button_face(
                        c,
                        ar,
                        FaceState {
                            hot,
                            down: true,
                            enabled: true,
                            ..Default::default()
                        },
                    );
                } else if hot || !self.flat {
                    c.line(
                        Point::new(ar.left, ar.top + 3),
                        Point::new(ar.left, ar.bottom - 4),
                        crate::graphics::themed_color(
                            Color::Rgb(173, 173, 173),
                            Color::BTN_FACE,
                            Color::BTN_TEXT,
                            0.3,
                        ),
                        PenStyle::Solid,
                    );
                }
                draw_arrow(c, ar, color);
            }
            content.right = ar.left;
        }
        draw_glyph_and_caption(
            c,
            content,
            glyph.as_ref(),
            caption,
            self.layout,
            self.spacing,
            self.glyph.margin,
            info,
            i32::from(down),
        );
    }
}

crate::published! {
    impl SpeedButton {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        GroupIndex: Int (group_index, set_group_index);
        Down: Bool { get(s) s.down; set(s, v) s.set_down(v); }
        AllowAllUp: Bool (all_up, set_all_up);
        Flat: Bool (flat, set_flat);
        Images: Ref (images, set_images);
        ImageIndex: Int (image_index, set_image_index);
        ShowCaption: Bool (show_caption, set_show_caption);
        Layout: Ident (layout, set_layout);
        Spacing: Int (spacing, set_spacing);
        Glyph: Picture { get(s) s.glyph.glyph.clone(); set(s, v) s.glyph_mut().glyph = v; }
        IconName: Str { get(s) s.glyph.icon.spec().to_string(); set(s, v) s.glyph_mut().icon.set(&v, crate::picture::IconRef::SIZE); }
        NumGlyphs: Int { get(s) s.glyph.num_glyphs; set(s, v) s.glyph_mut().num_glyphs = v; }
        Margin: Int { get(s) s.glyph.margin; set(s, v) s.glyph_mut().margin = v; }
        HotImageIndex: Int { get(s) s.glyph.hot_image_index; set(s, v) s.glyph_mut().hot_image_index = v; }
        PressedImageIndex: Int { get(s) s.glyph.pressed_image_index; set(s, v) s.glyph_mut().pressed_image_index = v; }
        DisabledImageIndex: Int { get(s) s.glyph.disabled_image_index; set(s, v) s.glyph_mut().disabled_image_index = v; }
        SelectedImageIndex: Int { get(s) s.glyph.selected_image_index; set(s, v) s.glyph_mut().selected_image_index = v; }
        GlyphShowMode: Ident { get(s) s.glyph.show_mode; set(s, v) s.glyph_mut().show_mode = v; }
        Transparent: Bool (transparent, set_transparent);
        DropDownMenu: Ref (drop_down_menu, set_drop_down_menu);
        OnDropDownClick: Event (on_drop_down_click);
    }
}

// ---------------------------------------------------------------------------
// BitBtn
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// `TBitBtnKind`: a standard button with caption, glyph and modal result.
    pub enum BitBtnKind {
        Custom => "bkCustom",
        Ok => "bkOK",
        Cancel => "bkCancel",
        Help => "bkHelp",
        Yes => "bkYes",
        No => "bkNo",
        Close => "bkClose",
        Abort => "bkAbort",
        Retry => "bkRetry",
        Ignore => "bkIgnore",
        All => "bkAll",
        NoToAll => "bkNoToAll",
        YesToAll => "bkYesToAll",
    }
}

impl BitBtnKind {
    /// The caption and modal result Lazarus gives the kind.
    pub fn defaults(self) -> (&'static str, ModalResult) {
        match self {
            BitBtnKind::Custom => ("", ModalResult::None),
            BitBtnKind::Ok => ("&OK", ModalResult::Ok),
            BitBtnKind::Cancel => ("Cancel", ModalResult::Cancel),
            BitBtnKind::Help => ("&Help", ModalResult::None),
            BitBtnKind::Yes => ("&Yes", ModalResult::Yes),
            BitBtnKind::No => ("&No", ModalResult::No),
            BitBtnKind::Close => ("&Close", ModalResult::Close),
            BitBtnKind::Abort => ("Abort", ModalResult::Abort),
            BitBtnKind::Retry => ("&Retry", ModalResult::Retry),
            BitBtnKind::Ignore => ("&Ignore", ModalResult::Ignore),
            BitBtnKind::All => ("&All", ModalResult::All),
            BitBtnKind::NoToAll => ("No to all", ModalResult::NoToAll),
            BitBtnKind::YesToAll => ("Yes to &all", ModalResult::YesToAll),
        }
    }
}

const CHECK: [&str; 16] = [
    "................",
    "................",
    "................",
    "............GG..",
    "...........GGG..",
    "..........GGG...",
    ".........GGG....",
    "..GG....GGG.....",
    "..GGG..GGG......",
    "...GGGGGG.......",
    "....GGGG........",
    ".....GG.........",
    "................",
    "................",
    "................",
    "................",
];

const QUESTION: [&str; 16] = [
    "................",
    ".....bbbbbb.....",
    "....bb....bb....",
    "....bb....bb....",
    "..........bb....",
    ".........bb.....",
    "........bb......",
    ".......bb.......",
    ".......bb.......",
    ".......bb.......",
    "................",
    ".......bb.......",
    ".......bb.......",
    "................",
    "................",
    "................",
];

const NO_ENTRY: [&str; 16] = [
    "................",
    ".....rrrrrr.....",
    "...rrr....rrr...",
    "..rr......rrr...",
    "..r......rr.r...",
    ".rr.....rr..rr..",
    ".r.....rr....r..",
    ".r....rr.....r..",
    ".r...rr......r..",
    ".rr.rr......rr..",
    "..rrr.......r...",
    "..rrr......rr...",
    "...rrr....rrr...",
    ".....rrrrrr.....",
    "................",
    "................",
];

/// The glyph of a `TBitBtnKind`.
pub fn kind_glyph(kind: BitBtnKind) -> Option<Image> {
    let pal: &[(char, u32)] = &[('G', 0xFF2E_9E44), ('b', 0xFF2B_6CC4), ('r', 0xFFD0_3A2F)];
    Some(match kind {
        BitBtnKind::Custom => return None,
        BitBtnKind::Ok | BitBtnKind::Yes | BitBtnKind::All | BitBtnKind::YesToAll => {
            Image::from_art(&CHECK, pal)
        }
        BitBtnKind::Help => Image::from_art(&QUESTION, pal),
        BitBtnKind::No | BitBtnKind::NoToAll => Image::from_art(&NO_ENTRY, pal),
        BitBtnKind::Cancel | BitBtnKind::Abort | BitBtnKind::Close => crate::glyphs::delete_glyph(),
        BitBtnKind::Retry => crate::glyphs::redo_glyph(),
        BitBtnKind::Ignore => crate::glyphs::run_glyph(),
    })
}

/// `BitBtn`: a push button with a glyph.  `Kind` sets a standard caption,
/// glyph and modal result.
#[derive(Debug)]
pub struct BitBtn {
    pub(crate) ctl: ControlBase,
    kind: BitBtnKind,
    pub(crate) default: bool,
    pub(crate) cancel: bool,
    pub(crate) modal_result: ModalResult,
    pub(crate) images: Option<ComponentId>,
    pub(crate) image_index: i32,
    pub(crate) layout: ButtonLayout,
    pub(crate) spacing: i32,
    pressed: bool,
    pub(crate) glyph: ButtonGlyph,
    hover: crate::visuals::HoverFade,
}

impl Default for BitBtn {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(75, 30);
        ctl.tab_stop = true;
        BitBtn {
            ctl,
            kind: BitBtnKind::Custom,
            default: false,
            cancel: false,
            modal_result: ModalResult::None,
            images: None,
            image_index: -1,
            layout: ButtonLayout::GlyphLeft,
            spacing: 4,
            pressed: false,
            glyph: ButtonGlyph::default(),
            hover: crate::visuals::HoverFade::new(),
        }
    }
}

impl BitBtn {
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    crate::property! {
        /// `Default`: Enter on the form clicks this button.
        default, set_default: bool => Dirty::PAINT;
        /// `Cancel`: Escape on the form clicks this button.
        cancel, set_cancel: bool;
        /// `ModalResult`: closes a modal form with this result when clicked.
        modal_result, set_modal_result: ModalResult;
        /// `Images`: the image list the glyph comes from.
        images, set_images: Option<ComponentId> => Dirty::PAINT;
        /// `ImageIndex`: the glyph in `Images`; -1 uses the `Kind` glyph.
        image_index, set_image_index: i32 => Dirty::PAINT | Dirty::LAYOUT;
        /// `Layout`: where the glyph sits relative to the caption.
        layout, set_layout: ButtonLayout => Dirty::PAINT;
        /// `Spacing`: the gap between glyph and caption.
        spacing, set_spacing: i32 => Dirty::PAINT;
    }
    /// The glyph properties (`Glyph`, `NumGlyphs`, `Margin`, state images).
    pub fn glyph(&self) -> &ButtonGlyph {
        &self.glyph
    }
    pub fn glyph_mut(&mut self) -> &mut ButtonGlyph {
        self.ctl.invalidate();
        &mut self.glyph
    }
    /// `IconName`.
    pub fn icon_name(&self) -> &str {
        self.glyph.icon.spec()
    }
    /// `IconName :=` (`save`, `heart|clRed`; `''`: none): a bundled icon
    /// (feature `icons`) in the button's text color.
    pub fn set_icon_name(&mut self, v: &str) {
        self.glyph_mut().icon.set(v, crate::picture::IconRef::SIZE);
    }
    /// `Kind`: the standard button this is (caption, glyph, modal result).
    pub fn kind(&self) -> BitBtnKind {
        self.kind
    }
    /// `Kind`: also sets the caption (unless one was set for another
    /// purpose), the modal result, and `Default` / `Cancel` for OK and
    /// Cancel, as Lazarus does.
    pub fn set_kind(&mut self, kind: BitBtnKind) {
        let (old_caption, _) = self.kind.defaults();
        let (caption, result) = kind.defaults();
        if self.ctl.caption().is_empty()
            || self.ctl.caption() == old_caption
            || self.ctl.caption() == self.ctl.base.name()
        {
            self.ctl.set_caption(caption);
        }
        if kind != BitBtnKind::Custom {
            self.modal_result = result;
        }
        match kind {
            BitBtnKind::Ok | BitBtnKind::Yes => self.default = true,
            BitBtnKind::Cancel | BitBtnKind::No => self.cancel = true,
            _ => {}
        }
        self.kind = kind;
        self.ctl.invalidate();
    }
}

crate::impl_component!(BitBtn, class = "BitBtn", control = ctl);
impl Component for BitBtn {
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.images == Some(component) {
            self.images = None;
        }
    }
}

impl Control for BitBtn {
    fn accepts_children(&self) -> bool {
        false
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        let e = m.text_extent(self.ctl.text(), self.ctl.font());
        let glyph =
            self.kind != BitBtnKind::Custom || self.image_index >= 0 || self.glyph.glyph.is_some();
        Some(Size::new(
            e.cx + 16 + if glyph { 20 } else { 0 },
            (e.cy + 10).max(25),
        ))
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        if args.button == MouseButton::Left {
            self.pressed = true;
            self.ctl.invalidate();
        }
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        if self.pressed {
            self.pressed = false;
            self.ctl.invalidate();
        }
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn mouse_enter(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, Some(0));
        crate::fire!(self.ctl.on_mouse_enter, app, self, &mut ());
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, None);
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        if args.key == Some(VirtualKey::SPACE) {
            args.key = None;
            self.click(app);
        }
    }
    fn click(&mut self, app: &mut App) {
        if self.modal_result != ModalResult::None
            && let Some(form) = self.ctl.parent().and_then(|p| app.nearest_form(p))
            && let Some(f) = app.form_mut(form)
        {
            f.form_mut().set_modal_result(self.modal_result);
        }
        if let Some(action) = self.ctl.action
            && !self.ctl.on_click.is_assigned()
        {
            app.execute_action(action);
            return;
        }
        crate::fire!(self.ctl.on_click, app, self, &mut ());
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let hot = self.ctl.mouse_over && info.enabled;
        let down = self.pressed && hot;
        draw_button_face(
            c,
            r,
            FaceState {
                down,
                focused: self.default,
                enabled: info.enabled,
                hot_level: hot_level(self.hover.level(0)),
                ..Default::default()
            },
        );
        crate::visuals::focus_ring(c, info, r, crate::visuals::chrome_radius());
        let st = GlyphState {
            enabled: info.enabled,
            hot,
            pressed: self.pressed,
            down: false,
            focused: info.focused,
        };
        let glyph = self.glyph.pick(
            image_list_of(app, self.images),
            self.image_index,
            st,
            kind_glyph(self.kind),
        );
        let caption = self.ctl.caption().replace('&', "");
        let caption = &cell_caption(
            c,
            &self.glyph,
            image_list_of(app, self.images),
            self.image_index,
            kind_symbol(self.kind),
            &caption,
        );
        draw_glyph_and_caption(
            c,
            r,
            glyph.as_ref(),
            caption,
            self.layout,
            self.spacing,
            self.glyph.margin,
            info,
            i32::from(down),
        );
    }
}

crate::published! {
    impl BitBtn {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        Kind: Ident { get(s) s.kind; set(s, v) s.set_kind(v); }
        Default: Bool (default, set_default);
        Cancel: Bool (cancel, set_cancel);
        ModalResult: Ident (modal_result, set_modal_result);
        Images: Ref (images, set_images);
        ImageIndex: Int (image_index, set_image_index);
        Layout: Ident (layout, set_layout);
        Spacing: Int (spacing, set_spacing);
        Glyph: Picture { get(s) s.glyph.glyph.clone(); set(s, v) s.glyph_mut().glyph = v; }
        IconName: Str { get(s) s.glyph.icon.spec().to_string(); set(s, v) s.glyph_mut().icon.set(&v, crate::picture::IconRef::SIZE); }
        NumGlyphs: Int { get(s) s.glyph.num_glyphs; set(s, v) s.glyph_mut().num_glyphs = v; }
        Margin: Int { get(s) s.glyph.margin; set(s, v) s.glyph_mut().margin = v; }
        HotImageIndex: Int { get(s) s.glyph.hot_image_index; set(s, v) s.glyph_mut().hot_image_index = v; }
        PressedImageIndex: Int { get(s) s.glyph.pressed_image_index; set(s, v) s.glyph_mut().pressed_image_index = v; }
        DisabledImageIndex: Int { get(s) s.glyph.disabled_image_index; set(s, v) s.glyph_mut().disabled_image_index = v; }
        SelectedImageIndex: Int { get(s) s.glyph.selected_image_index; set(s, v) s.glyph_mut().selected_image_index = v; }
        GlyphShowMode: Ident { get(s) s.glyph.show_mode; set(s, v) s.glyph_mut().show_mode = v; }
    }
}

// ---------------------------------------------------------------------------
// ToggleBox
// ---------------------------------------------------------------------------

/// `ToggleBox`: a push button that stays down while checked.
#[derive(Debug)]
pub struct ToggleBox {
    pub(crate) ctl: ControlBase,
    state: CheckBoxState,
    pub(crate) allow_grayed: bool,
    pressed: bool,
    hover: crate::visuals::HoverFade,
    pub on_change: Event<()>,
}

impl Default for ToggleBox {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(90, 25);
        ctl.tab_stop = true;
        ToggleBox {
            ctl,
            state: CheckBoxState::Unchecked,
            allow_grayed: false,
            pressed: false,
            hover: crate::visuals::HoverFade::new(),
            on_change: Event::new(),
        }
    }
}

impl ToggleBox {
    pub fn caption(&self) -> &str {
        self.ctl.caption()
    }
    pub fn set_caption(&mut self, s: impl Into<String>) {
        self.ctl.set_caption(s);
    }
    crate::property! {
        /// `AllowGrayed`: a click cycles through the grayed state too.
        allow_grayed, set_allow_grayed: bool;
    }
    /// `Checked`: the button is down.
    pub fn checked(&self) -> bool {
        self.state == CheckBoxState::Checked
    }
    pub fn set_checked(&mut self, v: bool) {
        self.set_state(if v {
            CheckBoxState::Checked
        } else {
            CheckBoxState::Unchecked
        });
    }
    pub fn state(&self) -> CheckBoxState {
        self.state
    }
    pub fn set_state(&mut self, s: CheckBoxState) {
        if s != self.state {
            self.state = s;
            self.ctl.invalidate();
        }
    }
}

crate::impl_component!(ToggleBox, class = "ToggleBox", control = ctl);
impl Component for ToggleBox {}

impl Control for ToggleBox {
    fn accepts_children(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        if args.button == MouseButton::Left {
            self.pressed = true;
            self.ctl.invalidate();
        }
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        if self.pressed {
            self.pressed = false;
            self.ctl.invalidate();
        }
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn mouse_enter(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, Some(0));
        crate::fire!(self.ctl.on_mouse_enter, app, self, &mut ());
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, None);
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        if args.key == Some(VirtualKey::SPACE) {
            args.key = None;
            self.click(app);
        }
    }
    fn click(&mut self, app: &mut App) {
        let next = match self.state {
            CheckBoxState::Unchecked => CheckBoxState::Checked,
            CheckBoxState::Checked if self.allow_grayed => CheckBoxState::Grayed,
            _ => CheckBoxState::Unchecked,
        };
        self.set_state(next);
        crate::fire!(self.on_change, app, self, &mut ());
        crate::fire!(self.ctl.on_click, app, self, &mut ());
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let hot = self.ctl.mouse_over && info.enabled;
        let down = self.state != CheckBoxState::Unchecked || (self.pressed && hot);
        draw_button_face(
            c,
            r,
            FaceState {
                down,
                enabled: info.enabled,
                hot_level: hot_level(self.hover.level(0)),
                ..Default::default()
            },
        );
        crate::visuals::focus_ring(c, info, r, crate::visuals::chrome_radius());
        if self.state == CheckBoxState::Grayed && c.character_cell().is_none() {
            for y in (r.top + 2..r.bottom - 2).step_by(2) {
                c.line(
                    Point::new(r.left + 2, y),
                    Point::new(r.right - 3, y),
                    crate::graphics::themed_color(
                        Color::Rgb(200, 200, 200),
                        Color::BTN_FACE,
                        Color::BTN_TEXT,
                        0.3,
                    ),
                    PenStyle::Dot,
                );
            }
        }
        let color = if info.enabled {
            Color::BTN_TEXT
        } else {
            Color::GRAY_TEXT
        };
        // `&x` marks the accelerator, as on a button.
        let caption = if c.character_cell().is_some() && self.checked() {
            format!("[{}]", self.ctl.caption())
        } else {
            self.ctl.caption().to_string()
        };
        let size = c.text_extent(&crate::menus::split_accel(&caption).0, &info.font);
        let r = r.offset(i32::from(down), i32::from(down));
        let p = Point::new(
            i32::midpoint(r.left, r.right) - size.cx / 2,
            i32::midpoint(r.top, r.bottom) - size.cy / 2,
        );
        text_out_accel(c, p, &caption, &info.font, color);
    }
}

crate::published! {
    impl ToggleBox {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        Checked: Bool { get(s) s.checked(); set(s, v) s.set_checked(v); }
        State: Ident { get(s) s.state; set(s, v) s.set_state(v); }
        AllowGrayed: Bool (allow_grayed, set_allow_grayed);
        OnChange: Event (on_change);
    }
}
