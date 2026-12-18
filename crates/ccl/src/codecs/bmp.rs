//! BMP files and device-independent bitmaps (also inside icons).

use super::{u16le, u32le};
use crate::graphics::Image;
use crate::picture::ImageFormat;

/// A decoder for [`crate::picture::register_decoder`]: `.bmp` files.
pub fn decode_file(bytes: &[u8], format: ImageFormat) -> Option<Image> {
    if format != ImageFormat::Bmp || !bytes.starts_with(b"BM") {
        return None;
    }
    let offset = u32le(bytes, 10) as usize;
    decode_dib(bytes.get(14..)?, offset.checked_sub(14), false)
}

/// A DIB: the header, palette and pixels (`pixels_at`: where the pixels
/// start, when known).  `icon`: the height counts the AND mask too, which
/// follows the colors and makes pixels transparent.
pub fn decode_dib(d: &[u8], pixels_at: Option<usize>, icon: bool) -> Option<Image> {
    let hsize = u32le(d, 0) as usize;
    let (w, h, bpp, compression, colors_used);
    if hsize == 12 {
        w = u16le(d, 4) as i32;
        h = u16le(d, 6) as i16 as i32;
        bpp = u16le(d, 10);
        compression = 0;
        colors_used = 0;
    } else if hsize >= 40 {
        w = u32le(d, 4) as i32;
        h = u32le(d, 8) as i32;
        bpp = u16le(d, 14);
        compression = u32le(d, 16);
        colors_used = u32le(d, 32) as usize;
    } else {
        return None;
    }
    let top_down = h < 0;
    // unsigned_abs: a height of i32::MIN must not overflow.
    let h = (if icon {
        h.unsigned_abs() / 2
    } else {
        h.unsigned_abs()
    })
    .min(i32::MAX as u32) as i32;
    if w <= 0 || h <= 0 || !super::size_ok(w as u64, h as u64) {
        return None;
    }
    // BI_RGB 0, BI_BITFIELDS 3, BI_ALPHABITFIELDS 6; RLE is left to the
    // platform decoders.
    if !matches!(compression, 0 | 3 | 6) {
        return None;
    }
    let mut masks = match bpp {
        16 => [0x7C00, 0x03E0, 0x001F, 0],
        _ => [0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000],
    };
    let mut after = hsize;
    if compression == 3 || compression == 6 {
        if hsize >= 52 {
            masks = [
                u32le(d, 40),
                u32le(d, 44),
                u32le(d, 48),
                if hsize >= 56 { u32le(d, 52) } else { 0 },
            ];
        } else {
            masks = [
                u32le(d, 40),
                u32le(d, 44),
                u32le(d, 48),
                if compression == 6 { u32le(d, 52) } else { 0 },
            ];
            after += if compression == 6 { 16 } else { 12 };
        }
    }
    let entry = if hsize == 12 { 3 } else { 4 };
    let palette_len = if bpp <= 8 {
        if colors_used > 0 {
            colors_used.min(256)
        } else {
            1 << bpp
        }
    } else {
        0
    };
    let palette: Vec<u32> = (0..palette_len)
        .map(|i| {
            let at = after + i * entry;
            0xFF00_0000
                | (*d.get(at + 2).unwrap_or(&0) as u32) << 16
                | (*d.get(at + 1).unwrap_or(&0) as u32) << 8
                | *d.get(at).unwrap_or(&0) as u32
        })
        .collect();
    let start = pixels_at.unwrap_or(after + palette_len * entry);
    let stride = (w as usize * bpp as usize).div_ceil(32) * 4;
    let rows = d.get(start..start + stride * h as usize)?;
    let channel = |v: u32, m: u32| -> u32 {
        if m == 0 {
            return 0xFF;
        }
        // In u64: a full 32-bit mask times 255 overflows u32.
        let shift = m.trailing_zeros();
        let max = u64::from(m >> shift);
        (u64::from((v & m) >> shift) * 255 / max.max(1)) as u32
    };
    let mut img = Image::new(w, h);
    let mut any_alpha = false;
    for y in 0..h as usize {
        let row = &rows[y * stride..(y + 1) * stride];
        let dy = if top_down { y } else { h as usize - 1 - y };
        for x in 0..w as usize {
            let px = match bpp {
                1 | 2 | 4 | 8 => {
                    let bits = bpp as usize;
                    let byte = row[x * bits / 8];
                    let idx = (byte >> (8 - bits - (x * bits) % 8)) & ((1 << bits) - 1) as u8;
                    *palette.get(idx as usize).unwrap_or(&0xFF00_0000)
                }
                16 => {
                    let v = u16le(row, x * 2) as u32;
                    0xFF00_0000
                        | channel(v, masks[0]) << 16
                        | channel(v, masks[1]) << 8
                        | channel(v, masks[2])
                }
                24 => {
                    0xFF00_0000
                        | (row[x * 3 + 2] as u32) << 16
                        | (row[x * 3 + 1] as u32) << 8
                        | row[x * 3] as u32
                }
                32 => {
                    let v = u32le(row, x * 4);
                    let a = if masks[3] != 0 {
                        channel(v, masks[3])
                    } else if compression == 0 {
                        v >> 24
                    } else {
                        0xFF
                    };
                    any_alpha |= a != 0;
                    a << 24
                        | channel(v, masks[0]) << 16
                        | channel(v, masks[1]) << 8
                        | channel(v, masks[2])
                }
                _ => return None,
            };
            img.pixels[dy * w as usize + x] = px;
        }
    }
    // 32-bit BI_RGB usually leaves the fourth byte 0: then it is opaque.
    if bpp == 32 && compression == 0 && !any_alpha {
        for p in &mut img.pixels {
            *p |= 0xFF00_0000;
        }
    }
    if icon {
        // The AND mask: 1 is transparent (unless the colors have alpha).
        let mstride = (w as usize).div_ceil(32) * 4;
        let mstart = start + stride * h as usize;
        if let Some(mask) = d.get(mstart..mstart + mstride * h as usize) {
            let has_alpha = bpp == 32 && any_alpha;
            for y in 0..h as usize {
                let dy = if top_down { y } else { h as usize - 1 - y };
                for x in 0..w as usize {
                    if !has_alpha && mask[y * mstride + x / 8] & (0x80 >> (x % 8)) != 0 {
                        img.pixels[dy * w as usize + x] = 0;
                    }
                }
            }
        }
    }
    Some(img)
}

/// A 32-bit DIB of `img`: header, bottom-up BGRA rows and (`icon`) an AND
/// mask.
pub fn encode_dib(img: &Image, icon: bool) -> Vec<u8> {
    let (w, h) = (img.width.max(0) as usize, img.height.max(0) as usize);
    let mstride = w.div_ceil(32) * 4;
    let mut out = Vec::with_capacity(40 + w * h * 4 + if icon { mstride * h } else { 0 });
    out.extend(40u32.to_le_bytes());
    out.extend((w as i32).to_le_bytes());
    out.extend(((h * if icon { 2 } else { 1 }) as i32).to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend([0u8; 4]); // BI_RGB
    out.extend(((w * h * 4) as u32).to_le_bytes());
    out.extend(2835i32.to_le_bytes());
    out.extend(2835i32.to_le_bytes());
    out.extend([0u8; 8]);
    for y in (0..h).rev() {
        for x in 0..w {
            let p = img.pixels[y * w + x];
            out.extend([p as u8, (p >> 8) as u8, (p >> 16) as u8, (p >> 24) as u8]);
        }
    }
    if icon {
        for y in (0..h).rev() {
            let mut row = vec![0u8; mstride];
            for x in 0..w {
                if img.pixels[y * w + x] >> 24 == 0 {
                    row[x / 8] |= 0x80 >> (x % 8);
                }
            }
            out.extend(row);
        }
    }
    out
}

/// A `.bmp` file of `img` (32 bits, with alpha).
pub fn encode(img: &Image) -> Vec<u8> {
    let dib = encode_dib(img, false);
    let mut out = Vec::with_capacity(14 + dib.len());
    out.extend(b"BM");
    out.extend(((14 + dib.len()) as u32).to_le_bytes());
    out.extend([0u8; 4]);
    out.extend(54u32.to_le_bytes());
    out.extend(dib);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let mut img = Image::new(3, 2);
        img.pixels = vec![
            0xFFFF_0000,
            0x8000_FF00,
            0,
            0xFF00_00FF,
            0xFF12_3456,
            0xFFFF_FFFF,
        ];
        let file = encode(&img);
        assert_eq!(decode_file(&file, ImageFormat::Bmp), Some(img));
    }

    #[test]
    fn reads_paletted_bitmaps() {
        // 2x2, 1 bit: palette black and white, rows bottom-up.
        let mut d = Vec::new();
        d.extend(40u32.to_le_bytes());
        d.extend(2i32.to_le_bytes());
        d.extend(2i32.to_le_bytes());
        d.extend(1u16.to_le_bytes());
        d.extend(1u16.to_le_bytes());
        d.extend([0u8; 24]);
        d.extend([0, 0, 0, 0, 255, 255, 255, 0]);
        d.extend([0b1000_0000, 0, 0, 0]); // bottom row: white, black
        d.extend([0b0100_0000, 0, 0, 0]); // top row: black, white
        let img = decode_dib(&d, None, false).unwrap();
        assert_eq!(
            img.pixels,
            vec![0xFF00_0000, 0xFFFF_FFFF, 0xFFFF_FFFF, 0xFF00_0000]
        );
    }

    #[test]
    fn hostile_headers_do_not_panic() {
        // Height i32::MIN, and a 32-bit BI_BITFIELDS with full-width masks.
        let mut d = Vec::new();
        d.extend(40u32.to_le_bytes());
        d.extend(1i32.to_le_bytes());
        d.extend(i32::MIN.to_le_bytes());
        d.extend(1u16.to_le_bytes());
        d.extend(32u16.to_le_bytes());
        d.extend(3u32.to_le_bytes());
        d.extend([0u8; 20]);
        assert_eq!(decode_dib(&d, None, true), None);
        d[8..12].copy_from_slice(&1i32.to_le_bytes());
        d.extend([0xFF; 12]);
        d.extend([0xFF; 4]);
        let img = decode_dib(&d, None, false).unwrap();
        assert_eq!(img.pixels, vec![0xFFFF_FFFF]);
    }
}
