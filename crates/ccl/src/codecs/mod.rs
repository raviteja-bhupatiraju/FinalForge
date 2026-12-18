//! Image codecs.  BMP, ICO/CUR and a PNG writer are CCL's own (small, no
//! dependencies); the others wrap pure-Rust crates behind features
//! (`image-png`, `image-jpeg`, `image-gif`, `image-webp`, `image-svg`).
//! Programs normally decode with the platform instead (see
//! [`crate::picture`]).

pub mod bmp;
#[cfg(feature = "image-gif")]
pub mod gif;
pub mod ico;
#[cfg(feature = "image-jpeg")]
pub mod jpeg;
pub mod png;
#[cfg(feature = "image-svg")]
pub mod svg;
#[cfg(feature = "image-webp")]
pub mod webp;

/// Little-endian readers over a byte slice (out of range reads 0).
pub(crate) fn u16le(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2)
        .map_or(0, |s| u16::from_le_bytes([s[0], s[1]]))
}
pub(crate) fn u32le(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4)
        .map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// The most pixels one decoded image may have (64 M pixels = 256 MB of
/// ARGB): sizes come from file headers and must not be trusted.
pub(crate) const MAX_IMAGE_PIXELS: u64 = 1 << 26;

/// Whether a `w` x `h` image is a size the decoders accept (CTRLS-01).
pub(crate) fn size_ok(w: u64, h: u64) -> bool {
    w > 0 && h > 0 && w <= 32768 && h <= 32768 && w * h <= MAX_IMAGE_PIXELS
}

/// The most an animation's decoded frames may take (each is a full canvas,
/// so a long one would be unbounded): decoding stops at the frame that
/// would pass it, keeping those before (the first always).
#[cfg(any(feature = "image-png", feature = "image-gif", feature = "image-webp"))]
pub(crate) const MAX_ANIMATION_BYTES: u64 = 512 << 20;

/// Whether one more frame of `w` x `h` fits beside `count` others under
/// [`MAX_ANIMATION_BYTES`].
#[cfg(any(feature = "image-png", feature = "image-gif", feature = "image-webp"))]
pub(crate) fn frame_fits(count: usize, w: i64, h: i64) -> bool {
    count == 0
        || (count as u64 + 1).saturating_mul(w.max(0) as u64 * h.max(0) as u64 * 4)
            <= MAX_ANIMATION_BYTES
}

/// An image from tightly packed RGBA bytes.
#[cfg(any(
    feature = "image-png",
    feature = "image-jpeg",
    feature = "image-gif",
    feature = "image-webp",
    feature = "image-svg"
))]
pub(crate) fn from_rgba(w: u32, h: u32, rgba: &[u8]) -> crate::graphics::Image {
    let mut img = crate::graphics::Image::new(w as i32, h as i32);
    for (p, &[r, g, b, a]) in img.pixels.iter_mut().zip(rgba.as_chunks::<4>().0) {
        *p = (a as u32) << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32;
    }
    img
}
