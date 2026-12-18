//! The vertical scroll bar custom-drawn controls (`StringGrid`, `DrawGrid`,
//! `ListView`) share: track and thumb geometry, the paint and the mapping
//! of a drag back to a first row (CTRLS-07).  All arithmetic is in `i64`.

use crate::graphics::{Canvas, scroll_thumb_color, scroll_track_color};
use crate::types::Rect;

/// Track and thumb of one bar, in the control's client coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BarGeom {
    pub track: Rect,
    pub thumb: Rect,
}

/// The bar down the right edge of `client`, `width` wide (16 pixels, a character cell in a terminal),
/// starting `top_inset` pixels down (below a header).  `range` is how far the first row can move
/// (rows - page), `page` the rows shown, `top` the first row's offset within `0..=range`.  `None` when
/// everything fits.
pub(crate) fn geom_w(
    client: Rect,
    top_inset: i32,
    width: i32,
    range: usize,
    page: usize,
    top: usize,
) -> Option<BarGeom> {
    if range == 0 {
        return None;
    }
    let track = Rect::new(
        client.right - width,
        client.top + top_inset,
        client.right,
        client.bottom,
    );
    let len = i64::from(track.height());
    if len <= 0 || track.width() <= 0 {
        return None;
    }
    let total = range as i64 + page.max(1) as i64;
    let th = (len * page.max(1) as i64 / total).max(i64::from(width).min(len));
    let top = top.min(range) as i64;
    let ty = (len - th) * top / range as i64;
    let (ty, th) = (ty as i32, th as i32);
    Some(BarGeom {
        track,
        thumb: Rect::new(track.left, track.top + ty, track.right, track.top + ty + th),
    })
}

/// The bar along the bottom edge of `client`, starting `left_inset` pixels in (right of fixed
/// columns).  `range` is how far the first column (or pixel) can move, `page` what is shown, `pos` where
/// it is.  `None` when everything fits.
pub(crate) fn hgeom(
    client: Rect,
    left_inset: i32,
    height: i32,
    range: usize,
    page: usize,
    pos: usize,
) -> Option<BarGeom> {
    if range == 0 {
        return None;
    }
    let track = Rect::new(
        client.left + left_inset,
        client.bottom - height,
        client.right,
        client.bottom,
    );
    let len = i64::from(track.width());
    if len <= 0 || track.height() <= 0 {
        return None;
    }
    let total = range as i64 + page.max(1) as i64;
    let tw = (len * page.max(1) as i64 / total).max(i64::from(height).min(len));
    let pos = pos.min(range) as i64;
    let tx = ((len - tw) * pos / range as i64) as i32;
    let tw = tw as i32;
    Some(BarGeom {
        track,
        thumb: Rect::new(
            track.left + tx,
            track.top,
            track.left + tx + tw,
            track.bottom,
        ),
    })
}

/// The first column's (or pixel) offset for a horizontal thumb whose left edge is `x` pixels right of
/// the track's left edge.
pub(crate) fn left_from_drag(g: &BarGeom, range: usize, x: i32) -> usize {
    let span = i64::from((g.track.width() - g.thumb.width()).max(1));
    let x = i64::from(x).clamp(0, span);
    ((x * range as i64 + span / 2) / span) as usize
}

/// Paints a horizontal bar.
pub(crate) fn paint_h(c: &mut dyn Canvas, g: &BarGeom, pressed: bool) {
    c.fill_rect(g.track, scroll_track_color());
    c.fill_rect(g.thumb.inflate(-1, -3), scroll_thumb_color(pressed));
}

/// The first row's offset for a thumb whose top is `y` pixels below the
/// track's top.
pub(crate) fn top_from_drag(g: &BarGeom, range: usize, y: i32) -> usize {
    let span = i64::from((g.track.height() - g.thumb.height()).max(1));
    let y = i64::from(y).clamp(0, span);
    ((y * range as i64 + span / 2) / span) as usize
}

/// Paints the bar.
pub(crate) fn paint(c: &mut dyn Canvas, g: &BarGeom, pressed: bool) {
    c.fill_rect(g.track, scroll_track_color());
    c.fill_rect(g.thumb.inflate(-3, -1), scroll_thumb_color(pressed));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thumb_follows_the_position() {
        let client = Rect::new(0, 0, 100, 200);
        assert!(geom_w(client, 0, 16, 0, 10, 0).is_none());
        let top = geom_w(client, 20, 16, 90, 10, 0).unwrap();
        assert_eq!(top.thumb.top, top.track.top);
        let end = geom_w(client, 20, 16, 90, 10, 90).unwrap();
        assert_eq!(end.thumb.bottom, end.track.bottom);
        assert_eq!(top_from_drag(&end, 90, i32::MAX), 90);
        assert_eq!(top_from_drag(&end, 90, 0), 0);
    }

    #[test]
    fn the_horizontal_thumb_follows_the_position() {
        let client = Rect::new(0, 0, 200, 100);
        assert!(hgeom(client, 0, 16, 0, 10, 0).is_none());
        let start = hgeom(client, 30, 16, 40, 10, 0).unwrap();
        assert_eq!(start.thumb.left, start.track.left);
        let end = hgeom(client, 30, 16, 40, 10, 40).unwrap();
        assert_eq!(end.thumb.right, end.track.right);
        assert_eq!(left_from_drag(&end, 40, i32::MAX), 40);
        assert_eq!(left_from_drag(&end, 40, 0), 0);
    }
}
