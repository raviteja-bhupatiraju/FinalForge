//! WebP through `image-webp` (`image-webp`), animations included.

use crate::graphics::Image;
use crate::picture::{Animation, Frame, ImageFormat};

/// The decoder's output (RGB or RGBA) as RGBA.
fn rgba(buf: Vec<u8>, alpha: bool) -> Vec<u8> {
    if alpha {
        buf
    } else {
        buf.chunks(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect()
    }
}

/// A decoder for [`crate::picture::register_decoder`]: a still image, or
/// an animation's first frame.
pub fn decode(bytes: &[u8], format: ImageFormat) -> Option<Image> {
    if format != ImageFormat::WebP {
        return None;
    }
    let mut dec = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (w, h) = dec.dimensions();
    if !super::size_ok(w.into(), h.into()) {
        return None;
    }
    let alpha = dec.has_alpha();
    let mut buf = vec![0; dec.output_buffer_size()?];
    if dec.is_animated() {
        dec.read_frame(&mut buf).ok()?;
    } else {
        dec.read_image(&mut buf).ok()?;
    }
    Some(super::from_rgba(w, h, &rgba(buf, alpha)))
}

/// An animated WebP: every frame (composed by the decoder) with its
/// delay, and how many times it plays (0: for ever).  `None` for a still
/// image.
pub fn decode_animation(bytes: &[u8], format: ImageFormat) -> Option<Animation> {
    if format != ImageFormat::WebP {
        return None;
    }
    let mut dec = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    if !dec.is_animated() {
        return None;
    }
    let (w, h) = dec.dimensions();
    if !super::size_ok(w.into(), h.into()) {
        return None;
    }
    let alpha = dec.has_alpha();
    let loops = match dec.loop_count() {
        image_webp::LoopCount::Forever => 0,
        image_webp::LoopCount::Times(n) => u32::from(n.get()),
    };
    let mut frames = Vec::new();
    let size = dec.output_buffer_size()?;
    for _ in 0..dec.num_frames() {
        if !super::frame_fits(frames.len(), w.into(), h.into()) {
            break;
        }
        let mut buf = vec![0; size];
        let Ok(delay) = dec.read_frame(&mut buf) else {
            break;
        };
        frames.push(Frame {
            image: super::from_rgba(w, h, &rgba(buf, alpha)),
            delay_ms: delay.max(crate::motion::MIN_FRAME_MS),
        });
    }
    (frames.len() > 1).then_some(Animation { frames, loops })
}

/// A lossless animated WebP of `frames` (all the size of the first),
/// playing `loops` times (0: for ever): each frame a VP8L bitstream from
/// `image-webp`'s encoder in an ANMF chunk.
pub fn encode_animation(frames: &[Frame], loops: u32) -> Vec<u8> {
    let Some(first) = frames.first() else {
        return Vec::new();
    };
    let (w, h) = (
        first.image.width.max(1) as u32,
        first.image.height.max(1) as u32,
    );
    let u24 = |v: u32| [v as u8, (v >> 8) as u8, (v >> 16) as u8];
    let chunk = |out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]| {
        out.extend(tag);
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        if data.len() % 2 == 1 {
            out.push(0);
        }
    };
    let mut body = b"WEBP".to_vec();
    let mut vp8x = vec![0x10 | 0x02, 0, 0, 0];
    vp8x.extend(u24(w - 1));
    vp8x.extend(u24(h - 1));
    chunk(&mut body, b"VP8X", &vp8x);
    let mut anim = vec![0, 0, 0, 0];
    anim.extend((loops.min(65535) as u16).to_le_bytes());
    chunk(&mut body, b"ANIM", &anim);
    for f in frames {
        let rgba: Vec<u8> = (0..h as i32)
            .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let p = f.image.pixel(x, y);
                [(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8]
            })
            .collect();
        let mut file = Vec::new();
        if image_webp::WebPEncoder::new(&mut file)
            .encode(&rgba, w, h, image_webp::ColorType::Rgba8)
            .is_err()
            || file.len() < 20
        {
            return Vec::new();
        }
        // The file is RIFF, size, WEBP, then the one VP8L chunk.
        let mut anmf = Vec::new();
        anmf.extend(u24(0));
        anmf.extend(u24(0));
        anmf.extend(u24(w - 1));
        anmf.extend(u24(h - 1));
        anmf.extend(u24(f.delay_ms.min(0xFF_FFFF)));
        // Not blended with the frame before, not disposed.
        anmf.push(0x02);
        anmf.extend(&file[12..]);
        chunk(&mut body, b"ANMF", &anmf);
    }
    let mut out = b"RIFF".to_vec();
    out.extend((body.len() as u32).to_le_bytes());
    out.extend(body);
    out
}
