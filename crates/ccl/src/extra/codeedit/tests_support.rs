//! Shared helpers of the code editor tests that paint or measure with a pixel canvas.

use super::*;
use crate::graphics::{
    Canvas, FillRule, Image, ImageFilter, PenStyle, PointF, RecordingCanvas, TextMetrics,
};

/// A pixel canvas (not a character grid) that records like
/// `RecordingCanvas`: 8 x 16 pixel glyphs.
#[derive(Default)]
pub(super) struct PixelCanvas(RecordingCanvas);

impl TextMetrics for PixelCanvas {
    fn text_extent(&self, text: &str, _font: &Font) -> Size {
        Size::new(text.chars().count() as i32 * 8, 16)
    }
}

impl Canvas for PixelCanvas {
    fn fill_rect(&mut self, r: Rect, color: Color) {
        self.0.fill_rect(r, color)
    }
    fn frame_rect(&mut self, r: Rect, color: Color) {
        self.0.frame_rect(r, color)
    }
    fn line(&mut self, from: Point, to: Point, color: Color, style: PenStyle) {
        self.0.line(from, to, color, style)
    }
    fn text_out(&mut self, pos: Point, text: &str, font: &Font, color: Color) {
        self.0.text_out(pos, text, font, color)
    }
    fn fill_path(&mut self, path: &[Vec<PointF>], color: Color, rule: FillRule) {
        self.0.fill_path(path, color, rule)
    }
    fn draw_image_ex(
        &mut self,
        dest: Rect,
        img: &Image,
        src: Rect,
        opacity: u8,
        filter: ImageFilter,
    ) {
        self.0.draw_image_ex(dest, img, src, opacity, filter)
    }
    fn text_out_rotated(&mut self, pos: Point, text: &str, font: &Font, color: Color, angle: i32) {
        self.0.text_out_rotated(pos, text, font, color, angle)
    }
    fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect> {
        self.0.set_clip(r)
    }
    fn set_origin(&mut self, origin: Point) -> Point {
        self.0.set_origin(origin)
    }
    fn origin(&self) -> Point {
        self.0.origin()
    }
}

pub(super) fn editor(lang: CodeLanguage, text: &str, w: i32, h: i32) -> (App, CodeEdit) {
    let app = App::headless();
    let mut e = CodeEdit::default();
    e.set_tab_width(4);
    e.set_language(lang);
    e.set_text(text);
    e.measure(&PixelCanvas::default(), &Font::default());
    e.ctl.set_bounds(0, 0, w, h);
    (app, e)
}

pub(super) fn p(line: usize, col: usize) -> TextPos {
    TextPos::new(line, col)
}

pub(super) fn paint(e: &CodeEdit) -> Vec<String> {
    let mut c = PixelCanvas::default();
    let info = PaintInfo {
        color: Color::WHITE,
        font: Font::default(),
        enabled: true,
        focused: true,
        client: Rect::new(0, 0, e.ctl.width(), e.ctl.height()),
    };
    e.paint(&mut c, &info);
    c.0.ops
}

pub(super) fn run(app: &mut App, e: &mut CodeEdit, a: EditorAction) {
    assert!(e.run_action(app, &a), "{a:?}");
}

pub(super) fn count_color(ops: &[String], kind: &str, color: Color) -> usize {
    let c = color.to_rfm();
    ops.iter()
        .filter(|o| o.starts_with(kind) && o.ends_with(&c))
        .count()
}
