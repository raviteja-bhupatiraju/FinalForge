//! Icon (`.ico`) and cursor (`.cur`) files: several sizes, each a DIB or
//! a PNG.

use super::{u16le, u32le};
use crate::graphics::Image;
use crate::picture::ImageFormat;

/// Every image of an icon file, in file order.
pub fn decode_all(bytes: &[u8]) -> Vec<Image> {
    let kind = u16le(bytes, 2);
    if u16le(bytes, 0) != 0 || !(kind == 1 || kind == 2) {
        return Vec::new();
    }
    // At most 64 entries, and a pixel budget: every entry may point at the
    // same hostile image (CTRLS-01).
    let count = (u16le(bytes, 4) as usize).min(64);
    let mut budget = super::MAX_IMAGE_PIXELS;
    (0..count)
        .map_while(|i| {
            let e = 6 + i * 16;
            let (size, offset) = (u32le(bytes, e + 8) as usize, u32le(bytes, e + 12) as usize);
            let Some(body) = offset
                .checked_add(size)
                .and_then(|end| bytes.get(offset..end))
            else {
                return Some(None);
            };
            let img = if body.starts_with(b"\x89PNG") {
                crate::picture::decode_as(body, ImageFormat::Png)
            } else {
                super::bmp::decode_dib(body, None, true)
            };
            // An entry that cannot be read is skipped, not the end.
            let Some(img) = img else { return Some(None) };
            let px = img.width.max(0) as u64 * img.height.max(0) as u64;
            budget = budget.checked_sub(px)?;
            Some(Some(img))
        })
        .flatten()
        .collect()
}

/// A decoder for [`crate::picture::register_decoder`]: the largest image
/// of an icon or cursor.
pub fn decode(bytes: &[u8], format: ImageFormat) -> Option<Image> {
    if !matches!(format, ImageFormat::Ico | ImageFormat::Cur) {
        return None;
    }
    decode_all(bytes)
        .into_iter()
        .max_by_key(|i| i64::from(i.width) * i64::from(i.height))
}

/// An `.ico` file of `images` (32-bit DIBs).
pub fn encode(images: &[Image]) -> Vec<u8> {
    let dibs: Vec<Vec<u8>> = images
        .iter()
        .map(|i| super::bmp::encode_dib(i, true))
        .collect();
    let mut out = Vec::new();
    out.extend([0, 0, 1, 0]);
    out.extend((images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len();
    for (img, dib) in images.iter().zip(&dibs) {
        let dim = |v: i32| if v >= 256 { 0 } else { v as u8 };
        out.extend([dim(img.width), dim(img.height), 0, 0]);
        out.extend(1u16.to_le_bytes());
        out.extend(32u16.to_le_bytes());
        out.extend((dib.len() as u32).to_le_bytes());
        out.extend((offset as u32).to_le_bytes());
        offset += dib.len();
    }
    for dib in dibs {
        out.extend(dib);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_round_trip() {
        let mut a = Image::new(16, 16);
        a.set_pixel(3, 4, 0xFFFF_0000);
        let mut b = Image::new(32, 32);
        b.set_pixel(0, 0, 0x80FF_FFFF);
        let file = encode(&[a.clone(), b.clone()]);
        assert_eq!(decode_all(&file), vec![a, b.clone()]);
        assert_eq!(decode(&file, ImageFormat::Ico), Some(b));
    }

    #[test]
    fn ico_entry_too_large_is_refused() {
        // CTRLS-01: 65535 entries all pointing at the same image.
        let one = encode(&[Image::filled(2, 2, 0xFF00_0000)]);
        let (entry, body) = (&one[6..22], &one[22..]);
        let mut f = vec![0, 0, 1, 0, 0xFF, 0xFF];
        let off = (6 + 16 * 65535) as u32;
        for _ in 0..65535 {
            let mut e = entry.to_vec();
            e[12..16].copy_from_slice(&off.to_le_bytes());
            f.extend(e);
        }
        f.extend(body);
        assert!(decode_all(&f).len() <= 64);
        assert!(decode(&f, ImageFormat::Ico).is_some());
    }
}
