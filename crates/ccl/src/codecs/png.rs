//! PNG.  Writing is always available: compressed by the `png` crate with
//! the `image-png` feature, else with stored (uncompressed) deflate
//! blocks, which every reader accepts.  Reading needs the feature or a
//! platform decoder.

use crate::graphics::Image;
#[cfg(feature = "image-png")]
use crate::picture::ImageFormat;

fn crc32(chunks: &[&[u8]]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *t = c;
    }
    let mut c = 0xFFFF_FFFFu32;
    for b in chunks.iter().flat_map(|c| c.iter()) {
        c = table[((c ^ *b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    out.extend(kind);
    out.extend(data);
    out.extend(crc32(&[kind, data]).to_be_bytes());
}

/// The scan lines of `img` as PNG wants them: filter byte 0, then RGBA.
fn raw_rows(img: &Image) -> Vec<u8> {
    let (w, h) = (img.width.max(0) as usize, img.height.max(0) as usize);
    let mut raw = Vec::with_capacity(h * (1 + w * 4));
    for y in 0..h {
        raw.push(0);
        for p in &img.pixels[y * w..(y + 1) * w] {
            raw.extend([(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]);
        }
    }
    raw
}

/// A PNG file of `img` (8-bit RGBA).
pub fn encode(img: &Image) -> Vec<u8> {
    #[cfg(feature = "image-png")]
    {
        let mut out = Vec::new();
        let ok = (|| -> Result<(), png::EncodingError> {
            let mut enc =
                png::Encoder::new(&mut out, img.width.max(0) as u32, img.height.max(0) as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header()?;
            let rgba: Vec<u8> = img
                .pixels
                .iter()
                .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8])
                .collect();
            w.write_image_data(&rgba)?;
            w.finish()
        })();
        if ok.is_ok() {
            return out;
        }
    }
    let raw = raw_rows(img);
    let mut z = vec![0x78, 0x01];
    let mut blocks = raw.chunks(65535).peekable();
    if blocks.peek().is_none() {
        z.extend([1, 0, 0, 0xFF, 0xFF]);
    }
    while let Some(b) = blocks.next() {
        z.push(u8::from(blocks.peek().is_none()));
        z.extend((b.len() as u16).to_le_bytes());
        z.extend((!(b.len() as u16)).to_le_bytes());
        z.extend(b);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for v in &raw {
        a = (a + *v as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend(((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend((img.width.max(0) as u32).to_be_bytes());
    ihdr.extend((img.height.max(0) as u32).to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// A decoder for [`crate::picture::register_decoder`] (`image-png`): the
/// default image (an APNG's still picture).
#[cfg(feature = "image-png")]
pub fn decode(bytes: &[u8], format: ImageFormat) -> Option<Image> {
    if format != ImageFormat::Png {
        return None;
    }
    let mut reader = reader(bytes)?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    Some(to_image(&buf, &info))
}

#[cfg(feature = "image-png")]
fn reader(bytes: &[u8]) -> Option<png::Reader<std::io::Cursor<&[u8]>>> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(
        png::Transformations::EXPAND | png::Transformations::STRIP_16 | png::Transformations::ALPHA,
    );
    let reader = dec.read_info().ok()?;
    let info = reader.info();
    // Before any buffer is sized from the header (CTRLS-01).
    super::size_ok(info.width.into(), info.height.into()).then_some(reader)
}

/// The decoded (sub)frame in `buf` as an image.
#[cfg(feature = "image-png")]
fn to_image(buf: &[u8], info: &png::OutputInfo) -> Image {
    let (w, h) = (info.width, info.height);
    let n = info.color_type.samples();
    let rgba: Vec<u8> = buf[..info.line_size * h as usize]
        .chunks(info.line_size)
        .flat_map(|row| {
            row[..w as usize * n]
                .chunks(n)
                .flat_map(|c| match n {
                    4 => [c[0], c[1], c[2], c[3]],
                    3 => [c[0], c[1], c[2], 255],
                    2 => [c[0], c[0], c[0], c[1]],
                    _ => [c[0], c[0], c[0], 255],
                })
                .collect::<Vec<u8>>()
        })
        .collect();
    super::from_rgba(w, h, &rgba)
}

/// An animated PNG (APNG): its frames, composed with their dispose and
/// blend operations, and how many times it plays (0: for ever).  `None`
/// for a still PNG.
#[cfg(feature = "image-png")]
pub fn decode_animation(bytes: &[u8], format: ImageFormat) -> Option<crate::picture::Animation> {
    use crate::picture::Frame;
    if format != ImageFormat::Png {
        return None;
    }
    let mut reader = reader(bytes)?;
    let actl = reader.info().animation_control?;
    let (w, h) = (reader.info().width as i32, reader.info().height as i32);
    let mut buf = vec![0; reader.output_buffer_size()?];
    let mut canvas = Image::new(w, h);
    let mut frames = Vec::new();
    // The default image is the first frame only when an fcTL comes before
    // it (it has no frame control otherwise).
    while frames.len() < actl.num_frames as usize {
        let Ok(out) = reader.next_frame(&mut buf) else {
            break;
        };
        let Some(fc) = reader.info().frame_control else {
            continue;
        };
        if !super::frame_fits(frames.len(), w.into(), h.into()) {
            break;
        }
        let piece = to_image(&buf, &out);
        let (x0, y0) = (fc.x_offset as i32, fc.y_offset as i32);
        let before = (fc.dispose_op == png::DisposeOp::Previous).then(|| canvas.clone());
        match fc.blend_op {
            png::BlendOp::Source => {
                for y in 0..piece.height {
                    for x in 0..piece.width {
                        canvas.set_pixel(x0 + x, y0 + y, piece.pixel(x, y));
                    }
                }
            }
            png::BlendOp::Over => canvas.blend(crate::types::Point::new(x0, y0), &piece, 255),
        }
        let den = if fc.delay_den == 0 {
            100
        } else {
            u32::from(fc.delay_den)
        };
        let delay_ms = (u32::from(fc.delay_num) * 1000 / den).max(crate::motion::MIN_FRAME_MS);
        frames.push(Frame {
            image: canvas.clone(),
            delay_ms,
        });
        match fc.dispose_op {
            png::DisposeOp::Background => {
                for y in y0..y0 + piece.height {
                    for x in x0..x0 + piece.width {
                        canvas.set_pixel(x, y, 0);
                    }
                }
            }
            png::DisposeOp::Previous => {
                if let Some(b) = before {
                    canvas = b;
                }
            }
            png::DisposeOp::None => {}
        }
    }
    (frames.len() > 1).then_some(crate::picture::Animation {
        frames,
        loops: actl.num_plays,
    })
}

/// An APNG of `frames` (all the size of the first), playing `loops`
/// times (0: for ever); the first frame is the still picture too.
#[cfg(feature = "image-png")]
pub fn encode_apng(frames: &[crate::picture::Frame], loops: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let Some(first) = frames.first() else {
        return out;
    };
    let (w, h) = (first.image.width.max(1), first.image.height.max(1));
    let ok = (|| -> Result<(), png::EncodingError> {
        let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_animated(frames.len() as u32, loops)?;
        let mut wr = enc.write_header()?;
        for f in frames {
            wr.set_frame_delay(f.delay_ms.min(65535) as u16, 1000)?;
            wr.set_dispose_op(png::DisposeOp::None)?;
            wr.set_blend_op(png::BlendOp::Source)?;
            let rgba: Vec<u8> = (0..h)
                .flat_map(|y| (0..w).map(move |x| (x, y)))
                .flat_map(|(x, y)| {
                    let p = f.image.pixel(x, y);
                    [(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8]
                })
                .collect();
            wr.write_image_data(&rgba)?;
        }
        wr.finish()
    })();
    if ok.is_err() {
        out.clear();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_png_is_well_formed() {
        let img = Image::filled(3, 2, 0xFF11_2233);
        let png = encode(&img);
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(&png[12..16], b"IHDR");
        assert!(png.ends_with(&[0xAE, 0x42, 0x60, 0x82]), "IEND's CRC");
    }

    #[cfg(feature = "image-png")]
    #[test]
    fn png_header_too_large_is_refused() {
        // CTRLS-01: a header claiming 60000 x 60000 must not size a buffer.
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend(60000u32.to_be_bytes());
        ihdr.extend(60000u32.to_be_bytes());
        ihdr.extend([8, 6, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &ihdr);
        chunk(&mut out, b"IDAT", &[0x78, 0x9c, 0x03, 0x00, 0, 0, 0, 1]);
        chunk(&mut out, b"IEND", &[]);
        assert!(decode(&out, ImageFormat::Png).is_none());
        assert!(decode_animation(&out, ImageFormat::Png).is_none());
    }
}
