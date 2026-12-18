//! JPEG through `zune-jpeg` (`image-jpeg`).

use crate::graphics::Image;
use crate::picture::ImageFormat;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// A decoder for [`crate::picture::register_decoder`].
pub fn decode(bytes: &[u8], format: ImageFormat) -> Option<Image> {
    if format != ImageFormat::Jpeg {
        return None;
    }
    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut dec = zune_jpeg::JpegDecoder::new_with_options(std::io::Cursor::new(bytes), opts);
    let rgba = dec.decode().ok()?;
    let info = dec.info()?;
    Some(super::from_rgba(
        info.width as u32,
        info.height as u32,
        &rgba,
    ))
}
