//! Painting.

use crate::extra::codeedit::{EditorTheme, TokenKind};
use crate::graphics::{Canvas, FillRule, PenStyle, blend_colors, round_rect_path};
use crate::styles::design::contrast_ratio;
use crate::styles::tokens::{self, Tone};
use crate::types::*;

use super::layout::*;
use super::model::*;
use super::view::*;

/// The colors of a paint, from the theme and the design tokens.
pub struct Pal {
    pub bg: Color,
    pub fg: Color,
    pub muted: Color,
    pub link: Color,
    pub code_bg: Color,
    pub code_head: Color,
    pub border: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub table_head: Color,
    pub zebra: Color,
    pub sel: Color,
    pub sel_off: Color,
    pub focus: Color,
    pub hover: Color,
    pub tones: [Tone; 5],
    pub theme: EditorTheme,
    pub hc: bool,
}

impl Pal {
    pub fn new(theme: EditorTheme) -> Pal {
        let tk = tokens::current();
        let bg = theme.background;
        let fg = theme.foreground;
        let hc = tk.high_contrast;
        let muted = if hc { fg } else { blend_colors(fg, bg, 0.38) };
        let link = if contrast_ratio(tk.accent_text, bg) >= 4.5 {
            tk.accent_text
        } else {
            theme.link
        };
        let code_bg = theme.code_block_background;
        let border = if hc {
            fg
        } else if contrast_ratio(tk.border, bg) >= 1.2 {
            tk.border
        } else {
            blend_colors(bg, fg, 0.2)
        };
        Pal {
            bg,
            fg,
            muted,
            link,
            code_bg,
            code_head: blend_colors(code_bg, fg, 0.07),
            border,
            accent: tk.accent,
            on_accent: tk.on_accent,
            table_head: blend_colors(bg, fg, 0.11),
            zebra: blend_colors(bg, fg, 0.05),
            sel: theme.selection,
            sel_off: theme.selection_inactive,
            focus: tk.focus_ring,
            hover: blend_colors(code_bg, fg, 0.16),
            tones: [
                tk.severity.info,
                tk.severity.success,
                tk.severity.warning,
                tk.severity.error,
                tk.severity.hint,
            ],
            theme,
            hc,
        }
    }

    pub fn tone(&self, s: Sev) -> Tone {
        self.tones[match s {
            Sev::Info => 0,
            Sev::Success => 1,
            Sev::Warning => 2,
            Sev::Error => 3,
            Sev::Hint => 4,
        }]
    }

    pub fn color(&self, r: Role) -> Color {
        match r {
            Role::Fg => self.fg,
            Role::Muted => self.muted,
            Role::Link => self.link,
            Role::CodeBg => self.code_bg,
            Role::CodeHead => self.code_head,
            Role::Border => self.border,
            Role::Accent => self.accent,
            Role::TableHead => self.table_head,
            Role::Zebra => self.zebra,
            Role::Tone(s, t) => {
                let tone = self.tone(s);
                match t {
                    ToneRole::Text => tone.text,
                    ToneRole::Icon => tone.icon,
                    ToneRole::Bg => tone.background,
                }
            }
            Role::Token(k) => self.theme.token_style(k).color,
            Role::Abs(c) => c,
        }
    }
}

/// The color of a heading on a grid of character cells (it has no bigger type): the accent, lightened or darkened
/// toward the text until it reads at 4.5:1 on the page.
pub(super) fn heading_color(pal: &Pal) -> Color {
    let mut color = pal.accent;
    let mut k = 0;
    while contrast_ratio(color, pal.bg) < 6.0 && k < 20 {
        k += 1;
        color = blend_colors(pal.accent, pal.fg, k as f64 * 0.05);
    }
    color
}

fn fill_round(c: &mut dyn Canvas, r: Rect, color: Color, radius: i32) {
    if r.width() <= 0 || r.height() <= 0 {
        return;
    }
    if radius <= 1 {
        c.fill_rect(r, color);
    } else {
        let rad = (radius as f64)
            .min(r.height() as f64 / 2.0)
            .min(r.width() as f64 / 2.0);
        c.fill_path(
            &[round_rect_path(
                r.left as f64,
                r.top as f64,
                r.right as f64,
                r.bottom as f64,
                rad,
                rad,
            )],
            color,
            FillRule::NonZero,
        );
    }
}

fn ring(c: &mut dyn Canvas, r: Rect, color: Color, radius: i32) {
    if r.width() <= 2 || r.height() <= 2 {
        return;
    }
    if radius <= 1 {
        c.frame_rect(r, color);
        return;
    }
    let rad = (radius as f64)
        .min(r.height() as f64 / 2.0)
        .min(r.width() as f64 / 2.0);
    let outer = round_rect_path(
        r.left as f64,
        r.top as f64,
        r.right as f64,
        r.bottom as f64,
        rad,
        rad,
    );
    let inner = round_rect_path(
        r.left as f64 + 1.0,
        r.top as f64 + 1.0,
        r.right as f64 - 1.0,
        r.bottom as f64 - 1.0,
        (rad - 1.0).max(0.0),
        (rad - 1.0).max(0.0),
    );
    c.fill_path(&[outer, inner], color, FillRule::EvenOdd);
}

#[cfg(feature = "icons")]
pub(super) fn draw_icon(c: &mut dyn Canvas, r: Rect, name: &str, color: Color) {
    use crate::icons::{self, lucide};
    let d = match name {
        "info" => &lucide::INFO,
        "lightbulb" => &lucide::LIGHTBULB,
        "message-square-warning" => &lucide::MESSAGE_SQUARE_WARNING,
        "triangle-alert" => &lucide::TRIANGLE_ALERT,
        "octagon-alert" => &lucide::OCTAGON_ALERT,
        "copy" => &lucide::COPY,
        "corner-down-left" => &lucide::CORNER_DOWN_LEFT,
        "file-pen" => &lucide::FILE_PEN,
        "check" => &lucide::CHECK,
        _ => return,
    };
    icons::draw(c, r, d, color, true);
}

/// Without the `icons` feature a small square stands in for the icon.
#[cfg(not(feature = "icons"))]
pub(super) fn draw_icon(c: &mut dyn Canvas, r: Rect, name: &str, color: Color) {
    if name == "check" {
        c.fill_rect(
            Rect::new(r.left + 3, r.top + 6, r.right - 3, r.top + 8),
            color,
        );
    } else {
        c.frame_rect(r.inflate(-2, -2), color);
    }
}

impl MarkdownView {
    pub(super) fn pal(&self) -> Pal {
        Pal::new(self.paint_theme())
    }

    pub(super) fn paint_all(&self, c: &mut dyn Canvas) {
        self.refresh_inset(&*c);
        let pal = self.pal();
        let (ix, iy) = self.inset.get();
        let whole = Rect::new(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(whole, pal.bg);
        if (ix, iy) == (0, 0) {
            self.paint_inside(c, &pal);
            return;
        }
        // A grid of cells: a frame (the skin colors it and puts the thumb on it) with the document inside.
        c.frame_rect(whole, pal.border);
        let old = c.set_origin(c.origin().offset(ix, iy));
        self.paint_inside(c, &pal);
        c.set_origin(old);
    }

    fn paint_inside(&self, c: &mut dyn Canvas, pal: &Pal) {
        let (w, h) = (self.ctl.width() - 2 * self.inset.get().0, self.view_h());
        if self.items.is_empty() {
            return;
        }
        if self.stale.replace(false) {
            self.sync_with(&*c);
        }
        let env = self.env_for(&*c);
        let vis = self.layout_view(&*c, &env, h);
        let old = c.set_clip(Some(Rect::new(0, 0, w, h)));
        let focused = self.ctl.focused();
        for v in &vis {
            self.paint_block(c, &env, pal, v, w, focused);
        }
        c.set_clip(old);
    }

    fn paint_block(
        &self,
        c: &mut dyn Canvas,
        env: &Env,
        pal: &Pal,
        v: &Vis,
        w: i32,
        focused: bool,
    ) {
        let laid = &v.laid;
        let gx = self.gutter;
        let hs = self.hs_offset(v.item, v.block, laid);
        let sx = |scroll: bool| gx - if scroll { hs } else { 0 };
        let block_clip = Rect::new(gx, v.y, gx + laid.width, v.y + laid.height);
        let outer_clip = Rect::new(0, 0, w, self.view_h());
        for op in &laid.ops {
            match op {
                Op::Bleed { y0, y1, role } => {
                    c.fill_rect(Rect::new(0, v.y + y0, w, v.y + y1), pal.color(*role))
                }
                Op::Fill {
                    r,
                    role,
                    radius,
                    scroll,
                } => {
                    if *scroll {
                        c.set_clip(Some(block_clip));
                    }
                    fill_round(c, r.offset(sx(*scroll), v.y), pal.color(*role), *radius);
                    if *scroll {
                        c.set_clip(Some(outer_clip));
                    }
                }
                Op::Frame {
                    r,
                    role,
                    radius,
                    scroll,
                } => {
                    if *scroll {
                        c.set_clip(Some(block_clip));
                    }
                    ring(c, r.offset(sx(*scroll), v.y), pal.color(*role), *radius);
                    if *scroll {
                        c.set_clip(Some(outer_clip));
                    }
                }
                Op::Line {
                    x0,
                    y0,
                    x1,
                    y1,
                    role,
                    scroll,
                } => {
                    if *scroll {
                        c.set_clip(Some(block_clip));
                    }
                    let (ox, oy) = (sx(*scroll), v.y);
                    // Lines are one pixel wide, at the edge between cells.
                    if y0 == y1 {
                        c.fill_rect(
                            Rect::new(x0 + ox, y0 + oy, x1 + ox, y0 + oy + 1),
                            pal.color(*role),
                        );
                    } else {
                        c.fill_rect(
                            Rect::new(x0 + ox, y0 + oy, x0 + ox + 1, y1 + oy),
                            pal.color(*role),
                        );
                    }
                    if *scroll {
                        c.set_clip(Some(outer_clip));
                    }
                }
                Op::Icon { r, name, role } => {
                    draw_icon(c, r.offset(gx, v.y), name, pal.color(*role));
                }
                Op::Check { r, checked, scroll } => {
                    let r = r.offset(sx(*scroll), v.y);
                    if *checked {
                        fill_round(c, r, pal.accent, 3);
                        draw_icon(c, r.inflate(-1, -1), "check", pal.on_accent);
                    } else {
                        ring(c, r, pal.muted, 3);
                    }
                }
                Op::Glyph { y, kind, color } => {
                    self.paint_glyph(c, env, pal, *kind, *color, v.y + y)
                }
                Op::Text {
                    x,
                    y,
                    text,
                    face,
                    role,
                } => {
                    c.text_out(
                        Point::new(x + gx, v.y + y),
                        text,
                        env.fonts.get(*face),
                        pal.color(*role),
                    );
                }
            }
        }
        // The selection under the text.
        if let Some((a, b)) = self.selection()
            && a != b
            && (v.item, v.block) >= (a.item, a.block)
            && (v.item, v.block) <= (b.item, b.block)
        {
            let from = if (v.item, v.block) == (a.item, a.block) {
                a.ch
            } else {
                0
            };
            let to = if (v.item, v.block) == (b.item, b.block) {
                b.ch
            } else {
                usize::MAX
            };
            let color = if focused { pal.sel } else { pal.sel_off };
            c.set_clip(Some(block_clip.union_vertical(v.y, laid.height)));
            for leaf in &laid.leaves {
                if (leaf.end < from)
                    || (to != usize::MAX && leaf.start > to)
                    || (leaf.y + v.y + leaf.h < 0)
                    || (leaf.y + v.y > self.view_h())
                {
                    continue;
                }
                let s = from.max(leaf.start);
                let e = if to == usize::MAX {
                    leaf.end
                } else {
                    to.min(leaf.end)
                };
                let continues = to == usize::MAX || to > leaf.end;
                if e <= s && !(leaf.start == leaf.end && continues && from <= leaf.start) {
                    continue;
                }
                let x0 = leaf.x + self.x_of(&*c, env, leaf, s - leaf.start);
                let mut x1 = leaf.x + self.x_of(&*c, env, leaf, e - leaf.start);
                // The line break inside the selection shows as a little tail.
                if continues && leaf.draw {
                    x1 += 4;
                }
                if x1 <= x0 {
                    x1 = x0 + 4;
                }
                let r = Rect::new(
                    x0 + sx(leaf.scroll),
                    v.y + leaf.y,
                    x1 + sx(leaf.scroll),
                    v.y + leaf.y + leaf.h,
                );
                c.fill_rect(r, color);
            }
            c.set_clip(Some(outer_clip));
        }
        // The text.
        let hover = self.hover.borrow().clone();
        for (li, leaf) in laid.leaves.iter().enumerate() {
            if !leaf.draw {
                continue;
            }
            let ly = v.y + leaf.y;
            if ly + leaf.h < 0 || ly > self.view_h() {
                continue;
            }
            if leaf.scroll {
                c.set_clip(Some(block_clip));
            }
            let lx = sx(leaf.scroll) + leaf.x;
            for (ri, run) in leaf.runs.iter().enumerate() {
                let mut face = run.style.face;
                let mut color = pal.color(run.style.role);
                if let Role::Token(k) = run.style.role
                    && pal.theme.token_style(k).bold
                {
                    face = Face::MonoBold;
                }
                let x = lx + run.x;
                if let Some(bg) = run.style.bg {
                    if c.character_cell().is_some() {
                        // (A code span on a grid of cells is whole cells.)
                        c.fill_rect(Rect::new(x, ly, x + run.w, ly + leaf.h), pal.color(bg));
                    } else {
                        fill_round(
                            c,
                            Rect::new(x - 2, ly + 1, x + run.w + 2, ly + leaf.h - 1),
                            pal.color(bg),
                            3,
                        );
                    }
                }
                if leaf.heading > 0 && c.character_cell().is_some() {
                    // (A heading on a grid of cells has no bigger type: it has the accent.)
                    color = heading_color(pal);
                }
                let hovered_link =
                    run.style.link.is_some() && hover.link == Some((v.item, v.block, li, ri));
                if hovered_link {
                    color = pal.link;
                }
                c.text_out(
                    Point::new(x, ly + leaf.base - env.asc[face.index()]),
                    &run.text,
                    env.fonts.get(face),
                    color,
                );
                if run.style.underline {
                    // (On a grid of cells the underline is the bottom of the row: the strike is its middle.)
                    let uy = if c.character_cell().is_some() {
                        ly + leaf.h - 2
                    } else {
                        ly + leaf.base + 2
                    };
                    c.fill_rect(Rect::new(x, uy, x + run.w, uy + 1), color);
                }
                if run.style.strike {
                    let sy = ly + leaf.h / 2;
                    c.fill_rect(Rect::new(x, sy, x + run.w, sy + 1), color);
                }
                if focused
                    && self.focus
                        == Some(Focus::Link {
                            item: v.item,
                            block: v.block,
                            leaf: li,
                            run: ri,
                        })
                {
                    ring(
                        c,
                        Rect::new(x - 2, ly, x + run.w + 2, ly + leaf.h),
                        pal.focus,
                        3,
                    );
                }
            }
            if leaf.scroll {
                c.set_clip(Some(outer_clip));
            }
        }
        // Buttons.
        for (bi, b) in laid.buttons.iter().enumerate() {
            let r = b.r.offset(gx, v.y);
            let hot = hover.button == Some((v.item, v.block, bi));
            let down = matches!(self.press, Some(Press::Button(i, k, j)) if (i, k, j) == (v.item, v.block, bi))
                && hot;
            let text_color = if hot { pal.fg } else { pal.muted };
            if b.icon.is_none() {
                // "Show more": a framed button.
                if hot {
                    fill_round(c, r, pal.hover, 4);
                }
                ring(c, r, pal.border, 4);
                let tw = c.text_width(&b.label, &env.fonts.f[0]);
                c.text_out(
                    Point::new(
                        r.left + (r.width() - tw) / 2,
                        r.top + (r.height() - env.th[0]) / 2,
                    ),
                    &b.label,
                    &env.fonts.f[0],
                    pal.fg,
                );
            } else {
                if hot || down {
                    fill_round(
                        c,
                        r,
                        if down {
                            blend_colors(pal.hover, pal.fg, 0.12)
                        } else {
                            pal.hover
                        },
                        4,
                    );
                }
                let ic = Rect::new(
                    r.left + 6,
                    r.top + (r.height() - 12) / 2,
                    r.left + 18,
                    r.top + (r.height() - 12) / 2 + 12,
                );
                if let Some(n) = b.icon {
                    draw_icon(c, ic, n, text_color);
                }
                if r.width() > 30 {
                    c.text_out(
                        Point::new(ic.right + 4, r.top + (r.height() - env.th[0]) / 2),
                        &b.label,
                        &env.fonts.f[0],
                        text_color,
                    );
                }
            }
            if focused
                && self.focus
                    == Some(Focus::Button {
                        item: v.item,
                        block: v.block,
                        idx: bi,
                    })
            {
                ring(c, r.inflate(1, 1), pal.focus, 4);
            }
        }
        // The sideways scroll bar of a wide table or code block.
        if laid.scrolls() {
            let ty = v.y + laid.height - 5;
            let track = Rect::new(gx, ty, gx + laid.width, ty + 4);
            fill_round(c, track, blend_colors(pal.bg, pal.fg, 0.07), 2);
            let tw =
                ((laid.width as i64 * laid.width as i64) / laid.content_w.max(1) as i64) as i32;
            let tw = tw.max(24);
            let span = laid.width - tw;
            let max = (laid.content_w - laid.width).max(1);
            let tx = gx + (span as i64 * hs as i64 / max as i64) as i32;
            fill_round(
                c,
                Rect::new(tx, ty, tx + tw, ty + 4),
                blend_colors(pal.bg, pal.fg, 0.35),
                2,
            );
        }
    }

    fn paint_glyph(
        &self,
        c: &mut dyn Canvas,
        env: &Env,
        pal: &Pal,
        kind: RowGlyph,
        color: Color,
        y: i32,
    ) {
        let cx = (self.gutter / 2).max(5);
        match kind {
            RowGlyph::Dot => c.fill_ellipse(Rect::new(cx - 3, y - 3, cx + 4, y + 4), color),
            RowGlyph::Ring => {
                c.fill_ellipse(Rect::new(cx - 4, y - 4, cx + 5, y + 5), color);
                c.fill_ellipse(Rect::new(cx - 2, y - 2, cx + 3, y + 3), pal.bg);
            }
            RowGlyph::Square => c.fill_rect(Rect::new(cx - 3, y - 3, cx + 4, y + 4), color),
            RowGlyph::Diamond => c.fill_polygon(
                &[
                    Point::new(cx, y - 5),
                    Point::new(cx + 5, y),
                    Point::new(cx, y + 5),
                    Point::new(cx - 5, y),
                ],
                color,
            ),
            RowGlyph::Run => c.fill_polygon(
                &[
                    Point::new(cx - 3, y - 5),
                    Point::new(cx + 5, y),
                    Point::new(cx - 3, y + 5),
                ],
                color,
            ),
            RowGlyph::Char(ch) => {
                let mut b = [0u8; 4];
                let s = ch.encode_utf8(&mut b);
                let f = &env.fonts.f[Face::Bold.index()];
                let tw = c.text_width(s, f);
                c.text_out(Point::new(cx - tw / 2, y - env.th[1] / 2), s, f, color);
            }
        }
        let _ = PenStyle::Solid;
        let _ = TokenKind::Text;
    }
}

trait RectExt {
    fn union_vertical(self, y: i32, h: i32) -> Rect;
}

impl RectExt for Rect {
    /// The rectangle widened to the whole view width, `h` tall at `y`.
    fn union_vertical(self, y: i32, h: i32) -> Rect {
        Rect::new(0, y, self.right.max(self.left) + 4096, y + h)
    }
}
