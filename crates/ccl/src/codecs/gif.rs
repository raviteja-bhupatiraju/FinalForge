//! GIF through the `gif` crate (`image-gif`), animations included: their
//! frames, delays and loop count (the NETSCAPE2.0 extension), and an
//! animation writer.

use crate::graphics::Image;
use crate::picture::{Animation, Frame, ImageFormat};

/// A decoder for [`crate::picture::register_decoder`]: the first frame.
pub fn decode(bytes: &[u8], format: ImageFormat) -> Option<Image> {
    decode_frames(bytes, format)
        .and_then(|f| f.into_iter().next())
        .map(|f| f.image)
}

/// Every frame, composed onto the logical screen as a viewer shows it.
pub fn decode_frames(bytes: &[u8], format: ImageFormat) -> Option<Vec<Frame>> {
    decode_animation(bytes, format).map(|a| a.frames)
}

/// The animation: every frame composed onto the logical screen, and how
/// many times it plays.  A GIF without the looping extension plays once;
/// the extension's count is the repeats after the first play (0: for
/// ever), as browsers read it.
pub fn decode_animation(bytes: &[u8], format: ImageFormat) -> Option<Animation> {
    if format != ImageFormat::Gif {
        return None;
    }
    let mut opts = gif::DecodeOptions::new();
    opts.set_color_output(gif::ColorOutput::RGBA);
    let mut dec = opts.read_info(std::io::Cursor::new(bytes)).ok()?;
    let (w, h) = (dec.width() as i32, dec.height() as i32);
    // A hostile logical screen (up to 65535 squared) would allocate GBs.
    if !super::size_ok(w as u64, h as u64) {
        return None;
    }
    let mut screen = Image::new(w, h);
    let mut frames = Vec::new();
    while let Ok(Some(f)) = dec.read_next_frame() {
        if !super::frame_fits(frames.len(), w.into(), h.into()) {
            break;
        }
        let before = (f.dispose == gif::DisposalMethod::Previous).then(|| screen.clone());
        let piece = super::from_rgba(f.width as u32, f.height as u32, &f.buffer);
        screen.blend(
            crate::types::Point::new(f.left as i32, f.top as i32),
            &piece,
            255,
        );
        frames.push(Frame {
            image: screen.clone(),
            delay_ms: (f.delay as u32 * 10).max(20),
        });
        match f.dispose {
            gif::DisposalMethod::Background => {
                // In i32: top + height may exceed u16.
                let (top, left) = (i32::from(f.top), i32::from(f.left));
                for y in top..(top + i32::from(f.height)).min(h) {
                    for x in left..(left + i32::from(f.width)).min(w) {
                        screen.set_pixel(x, y, 0);
                    }
                }
            }
            gif::DisposalMethod::Previous => {
                if let Some(b) = before {
                    screen = b;
                }
            }
            _ => {}
        }
    }
    // The extension is read with the first frame's blocks.
    let loops = match dec.repeat() {
        gif::Repeat::Infinite => 0,
        gif::Repeat::Finite(n) => u32::from(n) + 1,
    };
    (!frames.is_empty()).then_some(Animation { frames, loops })
}

/// A GIF of `frames` (all the size of the first; colors quantized per
/// frame), playing `loops` times (0: for ever).
pub fn encode_animation(frames: &[Frame], loops: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let Some(first) = frames.first() else {
        return out;
    };
    let (w, h) = (
        first.image.width.clamp(1, 65535) as u16,
        first.image.height.clamp(1, 65535) as u16,
    );
    let ok = (|| -> Result<(), gif::EncodingError> {
        let mut enc = gif::Encoder::new(&mut out, w, h, &[])?;
        if frames.len() > 1 {
            enc.set_repeat(match loops {
                0 => gif::Repeat::Infinite,
                n => gif::Repeat::Finite((n - 1).min(65535) as u16),
            })?;
        }
        for f in frames {
            let mut rgba: Vec<u8> = (0..i32::from(h))
                .flat_map(|y| (0..i32::from(w)).map(move |x| (x, y)))
                .flat_map(|(x, y)| {
                    let p = f.image.pixel(x, y);
                    [(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8]
                })
                .collect();
            let mut frame = gif::Frame::from_rgba_speed(w, h, &mut rgba, 10);
            frame.delay = (f.delay_ms / 10).min(65535) as u16;
            frame.dispose = gif::DisposalMethod::Background;
            enc.write_frame(&frame)?;
        }
        Ok(())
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
    fn gif_logical_screen_too_large_is_refused() {
        // CTRLS-01: a 16384 x 16384 logical screen is 1 GiB of pixels.
        let mut g = b"GIF89a".to_vec();
        g.extend(16384u16.to_le_bytes());
        g.extend(16384u16.to_le_bytes());
        g.extend([0, 0, 0, 0x3B]);
        assert!(decode_animation(&g, ImageFormat::Gif).is_none());
        assert!(decode(&g, ImageFormat::Gif).is_none());
    }
}
