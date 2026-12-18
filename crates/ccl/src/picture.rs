//! Pictures: image files (`TPicture`, `TGraphic`, `TIcon`), their decoders
//! and encoders, and images compiled into the program by name.
//!
//! Decoding goes through a list of decoders that a program installs with
//! [`install_default_decoders`] (the controls that show pictures do it when
//! they are made), so a program without pictures links none of them:
//! - BMP, ICO and CUR are read by CCL itself;
//! - everything else by the platform: WIC on Windows, gdk-pixbuf with GTK
//!   (PNG, JPEG, GIF, TIFF, and WebP/HEIF/SVG where the system has codecs);
//! - and by pure-Rust codecs behind the `image-png`, `image-jpeg`,
//!   `image-gif`, `image-webp` and `image-svg` features (the `images`
//!   feature has the first three), for the text widgetset and other
//!   platforms.
//!
//! A decoded image keeps its file, so `.rfm` streaming writes the PNG (or
//! JPEG, ...) it came from with a format tag, as Lazarus does
//! (`Picture.Data = { 17 54506F727461626C65... }`).

use std::ops::Range;
use std::path::Path;
use std::sync::RwLock;

use crate::graphics::Image;

/// An image file format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    Bmp,
    Ico,
    Cur,
    WebP,
    Svg,
    Tiff,
}

impl ImageFormat {
    pub const ALL: [ImageFormat; 9] = [
        ImageFormat::Png,
        ImageFormat::Jpeg,
        ImageFormat::Gif,
        ImageFormat::Bmp,
        ImageFormat::Ico,
        ImageFormat::Cur,
        ImageFormat::WebP,
        ImageFormat::Svg,
        ImageFormat::Tiff,
    ];

    /// The usual file extension (lower case, no dot).
    pub fn extension(self) -> &'static str {
        match self {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpg",
            ImageFormat::Gif => "gif",
            ImageFormat::Bmp => "bmp",
            ImageFormat::Ico => "ico",
            ImageFormat::Cur => "cur",
            ImageFormat::WebP => "webp",
            ImageFormat::Svg => "svg",
            ImageFormat::Tiff => "tif",
        }
    }

    /// The format of a file name's extension.
    pub fn from_extension(ext: &str) -> Option<ImageFormat> {
        Some(
            match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
                "png" => ImageFormat::Png,
                "jpg" | "jpeg" | "jpe" | "jfif" => ImageFormat::Jpeg,
                "gif" => ImageFormat::Gif,
                "bmp" | "dib" => ImageFormat::Bmp,
                "ico" => ImageFormat::Ico,
                "cur" => ImageFormat::Cur,
                "webp" => ImageFormat::WebP,
                "svg" => ImageFormat::Svg,
                "tif" | "tiff" => ImageFormat::Tiff,
                _ => return None,
            },
        )
    }

    /// The Lazarus graphic class that streams this format
    /// (`TPortableNetworkGraphic`, ...).
    pub fn class_name(self) -> &'static str {
        match self {
            ImageFormat::Png => "TPortableNetworkGraphic",
            ImageFormat::Jpeg => "TJPEGImage",
            ImageFormat::Gif => "TGIFImage",
            ImageFormat::Bmp => "TBitmap",
            ImageFormat::Ico => "TIcon",
            ImageFormat::Cur => "TCursorImage",
            ImageFormat::WebP => "TWebPImage",
            ImageFormat::Svg => "TSVGImage",
            ImageFormat::Tiff => "TTiffImage",
        }
    }

    /// The file dialog filter of the readable formats.
    pub fn dialog_filter() -> &'static str {
        "Images|*.png;*.jpg;*.jpeg;*.gif;*.bmp;*.ico;*.cur;*.webp;*.svg;*.tif;*.tiff|All files|*.*"
    }
}

/// The format of an encoded image, from its first bytes.
pub fn sniff(bytes: &[u8]) -> Option<ImageFormat> {
    let b = bytes;
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some(ImageFormat::Gif)
    } else if b.starts_with(b"BM") && b.len() > 26 {
        Some(ImageFormat::Bmp)
    } else if b.starts_with(&[0, 0, 1, 0]) && b.len() > 6 {
        Some(ImageFormat::Ico)
    } else if b.starts_with(&[0, 0, 2, 0]) && b.len() > 6 {
        Some(ImageFormat::Cur)
    } else if b.len() > 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" {
        Some(ImageFormat::WebP)
    } else if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") {
        Some(ImageFormat::Tiff)
    } else {
        let head = &b[..b.len().min(1024)];
        let t = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
        let t = &t[t
            .iter()
            .position(|c| !c.is_ascii_whitespace())
            .unwrap_or(t.len())..];
        ((t.starts_with(b"<?xml") || t.starts_with(b"<svg") || t.starts_with(b"<!--"))
            && head.windows(4).any(|w| w == b"<svg"))
        .then_some(ImageFormat::Svg)
    }
}

// ---------------------------------------------------------------------------
// Decoders
// ---------------------------------------------------------------------------

/// Decodes an image file of a known format (`None`: not this decoder's).
pub type DecodeFn = fn(&[u8], ImageFormat) -> Option<Image>;
/// Decodes every frame of an animation (GIF, WebP).
pub type FramesFn = fn(&[u8], ImageFormat) -> Option<Vec<Frame>>;
/// Decodes an animation with its loop count (GIF, APNG, WebP).
pub type AnimationFn = fn(&[u8], ImageFormat) -> Option<Animation>;

/// One frame of an animation: the whole picture at that time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub image: Image,
    /// How long it shows, in milliseconds.
    pub delay_ms: u32,
}

static DECODERS: RwLock<Vec<DecodeFn>> = RwLock::new(Vec::new());
static FRAME_DECODERS: RwLock<Vec<FramesFn>> = RwLock::new(Vec::new());
static ANIMATION_DECODERS: RwLock<Vec<AnimationFn>> = RwLock::new(Vec::new());

/// An animated picture: its frames and how many times it plays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Animation {
    pub frames: Vec<Frame>,
    /// How many times the file says to play it (0: for ever).
    pub loops: u32,
}

/// Adds a decoder; the earlier ones are tried first.
pub fn register_decoder(f: DecodeFn) {
    let mut d = DECODERS.write().unwrap_or_else(|e| e.into_inner());
    if !d.iter().any(|g| std::ptr::fn_addr_eq(*g, f)) {
        d.push(f);
    }
}

/// Adds a decoder tried before every other: `ccl::icons`' reader of the
/// SVGs it makes (which needs no SVG library).
pub fn register_icon_decoder(f: DecodeFn) {
    let mut d = DECODERS.write().unwrap_or_else(|e| e.into_inner());
    if !d.iter().any(|g| std::ptr::fn_addr_eq(*g, f)) {
        d.insert(0, f);
    }
}

/// Adds an animation decoder.
pub fn register_frames_decoder(f: FramesFn) {
    let mut d = FRAME_DECODERS.write().unwrap_or_else(|e| e.into_inner());
    if !d.iter().any(|g| std::ptr::fn_addr_eq(*g, f)) {
        d.push(f);
    }
}

/// Adds an animation decoder that knows the loop count; tried before the
/// [`register_frames_decoder`] ones.
pub fn register_animation_decoder(f: AnimationFn) {
    let mut d = ANIMATION_DECODERS
        .write()
        .unwrap_or_else(|e| e.into_inner());
    if !d.iter().any(|g| std::ptr::fn_addr_eq(*g, f)) {
        d.push(f);
    }
}

/// Installs CCL's decoders: the built-in BMP/ICO/CUR reader, the
/// pure-Rust codecs compiled in by features, then the platform's (WIC,
/// gdk-pixbuf).  Called by the loading functions here and when an `.rfm`
/// holds an image file (`Icon.Data`, `Glyph.Data`, `Picture.Data`); a
/// program that decodes pictures some other way calls it once.  The
/// animation decoders are separate ([`install_frame_decoders`]).
pub fn install_default_decoders() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // Icon images (`Icon.Data` in an .rfm holds the icon's SVG): their decoder needs no SVG library, and must be
        // there before the first icon is asked for by name.
        #[cfg(feature = "icons")]
        crate::icons::install();
        #[cfg(feature = "image-png")]
        register_decoder(crate::codecs::png::decode);
        #[cfg(feature = "image-jpeg")]
        register_decoder(crate::codecs::jpeg::decode);
        #[cfg(feature = "image-gif")]
        register_decoder(crate::codecs::gif::decode);
        #[cfg(feature = "image-webp")]
        register_decoder(crate::codecs::webp::decode);
        #[cfg(feature = "image-svg")]
        register_decoder(crate::codecs::svg::decode);
        register_decoder(crate::codecs::bmp::decode_file);
        register_decoder(crate::codecs::ico::decode);
        #[cfg(windows)]
        register_decoder(crate::widgetsets::win32::canvas::wic_decode);
        #[cfg(feature = "gtk")]
        register_decoder(crate::widgetsets::gtk::canvas::pixbuf_decode);
        #[cfg(feature = "qt")]
        register_decoder(crate::widgetsets::qt::canvas::qt_decode);
    });
}

/// Installs the still decoders and the animation (GIF, APNG, WebP)
/// decoders, for [`decode_animation`]: what an animating `Image` control
/// uses.
pub fn install_frame_decoders() {
    install_default_decoders();
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        #[cfg(feature = "image-gif")]
        register_animation_decoder(crate::codecs::gif::decode_animation);
        #[cfg(feature = "image-png")]
        register_animation_decoder(crate::codecs::png::decode_animation);
        #[cfg(feature = "image-webp")]
        register_animation_decoder(crate::codecs::webp::decode_animation);
        #[cfg(windows)]
        register_frames_decoder(crate::widgetsets::win32::canvas::wic_decode_frames);
    });
}

/// Decodes `bytes` of format `format` with the installed decoders.
pub fn decode_as(bytes: &[u8], format: ImageFormat) -> Option<Image> {
    let list: Vec<DecodeFn> = DECODERS.read().unwrap_or_else(|e| e.into_inner()).clone();
    list.into_iter()
        .find_map(|f| f(bytes, format).filter(|i| !i.is_empty()))
}

/// Decodes an image file (any format a decoder reads), keeping the file
/// for streaming.
pub fn decode(bytes: &[u8]) -> Result<Image, String> {
    install_default_decoders();
    let format = sniff(bytes).ok_or("not an image file (unknown format)")?;
    let img = decode_as(bytes, format)
        .ok_or_else(|| format!("no decoder for {format:?} images in this program"))?;
    let (data, payload) = tagged_data(format, bytes);
    Ok(img.with_encoded(format, data, payload))
}

/// Every frame of an animated image (GIF, APNG, WebP); `None` for a still
/// image or without an animation decoder.
pub fn decode_frames(bytes: &[u8]) -> Option<Vec<Frame>> {
    decode_animation(bytes).map(|a| a.frames)
}

/// An animated image's frames and loop count (GIF, APNG, WebP); `None`
/// for a still image or without an animation decoder.  The platform's
/// frame decoders (WIC's GIF frames) know no loop count: for ever.
pub fn decode_animation(bytes: &[u8]) -> Option<Animation> {
    install_frame_decoders();
    let format = sniff(bytes)?;
    let list: Vec<AnimationFn> = ANIMATION_DECODERS
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if let Some(a) = list
        .into_iter()
        .find_map(|f| f(bytes, format))
        .filter(|a| a.frames.len() > 1)
    {
        return Some(a);
    }
    let list: Vec<FramesFn> = FRAME_DECODERS
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    list.into_iter()
        .find_map(|f| f(bytes, format))
        .filter(|f| f.len() > 1)
        .map(|frames| Animation { frames, loops: 0 })
}

/// Whether files of `format` can hold an animation.
pub fn may_animate(format: ImageFormat) -> bool {
    matches!(
        format,
        ImageFormat::Gif | ImageFormat::Png | ImageFormat::WebP
    )
}

/// `LoadFromFile`.
pub fn load_image(path: impl AsRef<Path>) -> Result<Image, String> {
    let path = path.as_ref();
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    decode(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Encodes `img` as `format`.  An image still holding the file it came
/// from in that format is written as it was.  PNG, BMP and ICO are always
/// available (PNG compressed with the `image-png` feature, else stored).
pub fn encode(img: &Image, format: ImageFormat) -> Result<Vec<u8>, String> {
    if let Some(e) = img.encoded()
        && e.format == format
    {
        return Ok(e.bytes().to_vec());
    }
    match format {
        ImageFormat::Png => Ok(crate::codecs::png::encode(img)),
        ImageFormat::Bmp => Ok(crate::codecs::bmp::encode(img)),
        ImageFormat::Ico => Ok(crate::codecs::ico::encode(std::slice::from_ref(img))),
        f => Err(format!("cannot write {f:?} images")),
    }
}

/// `SaveToFile`: the format from the extension (PNG when there is none).
pub fn save_image(img: &Image, path: impl AsRef<Path>) -> Result<(), String> {
    let path = path.as_ref();
    let format = path
        .extension()
        .and_then(|e| e.to_str())
        .and_then(ImageFormat::from_extension)
        .unwrap_or(ImageFormat::Png);
    let bytes = encode(img, format)?;
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

// ---------------------------------------------------------------------------
// .rfm data
// ---------------------------------------------------------------------------

/// `bytes` as Lazarus streams a picture: the class name (a short string),
/// the size (32 bits) and the file; with the file's range in it.
pub fn tagged_data(format: ImageFormat, bytes: &[u8]) -> (Vec<u8>, Range<usize>) {
    let name = format.class_name();
    let mut out = Vec::with_capacity(bytes.len() + name.len() + 5);
    out.push(name.len() as u8);
    out.extend(name.as_bytes());
    out.extend((bytes.len() as u32).to_le_bytes());
    let start = out.len();
    out.extend(bytes);
    let end = out.len();
    (out, start..end)
}

/// Finds the image file in `.rfm`/`.lfm`/`.dfm` picture data: a file as it
/// is, one after its size (Delphi's `TBitmap`), or either after a class
/// name (Lazarus' `TPicture`).
fn unwrap_data(data: &[u8]) -> Option<(ImageFormat, Range<usize>)> {
    let sized = |at: usize| -> Option<(ImageFormat, Range<usize>)> {
        let rest = data.get(at..)?;
        if let Some(f) = sniff(rest) {
            return Some((f, at..data.len()));
        }
        let n = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        let body = rest.get(4..4 + n)?;
        sniff(body).map(|f| (f, at + 4..at + 4 + n))
    };
    if let Some(found) = sized(0) {
        return Some(found);
    }
    let n = *data.first()? as usize;
    let name = data.get(1..1 + n)?;
    if n >= 2 && name[0] == b'T' && name.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_') {
        return sized(1 + n);
    }
    None
}

/// What [`Image::from_data`] does with data that is not CCL's own pixel
/// runs: a resource reference (`RCLR` + name) or an image file.
pub(crate) fn from_rfm_data(data: &[u8]) -> Option<Image> {
    if let Some(name) = data.strip_prefix(b"RCLR") {
        install_default_decoders();
        let name = std::str::from_utf8(name).ok()?;
        let Some(bytes) = resource(name) else {
            return Some(Image::default());
        };
        let format = sniff(bytes)?;
        let img = decode_as(bytes, format).unwrap_or_default();
        return Some(
            img.with_encoded(format, data.to_vec(), data.len()..data.len())
                .with_resource(bytes),
        );
    }
    let (format, range) = unwrap_data(data)?;
    // An image file in an `.rfm` (a form's icon, a glyph): every program
    // that loads forms can show one, so the still decoders are installed
    // here (about 8 KB on Windows: BMP/ICO and WIC).
    install_default_decoders();
    let img = decode_as(&data[range.clone()], format).unwrap_or_default();
    Some(img.with_encoded(format, data.to_vec(), range))
}

// ---------------------------------------------------------------------------
// Resources
// ---------------------------------------------------------------------------

static RESOURCES: RwLock<Vec<(String, &'static [u8])>> = RwLock::new(Vec::new());

/// Registers an image file compiled into the program under `name`, for
/// `LoadFromResourceName` and `.rfm` pictures that name it.  See
/// [`crate::include_image!`].
pub fn register_resource(name: &str, bytes: &'static [u8]) {
    let mut r = RESOURCES.write().unwrap_or_else(|e| e.into_inner());
    match r.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
        Some(slot) => slot.1 = bytes,
        None => r.push((name.to_string(), bytes)),
    }
}

/// The bytes of resource `name`.
pub fn resource(name: &str) -> Option<&'static [u8]> {
    RESOURCES
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, b)| *b)
}

/// The names of the registered resources.
pub fn resource_names() -> Vec<String> {
    RESOURCES
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|(n, _)| n.clone())
        .collect()
}

/// `LoadFromResourceName`: resource `name` decoded.  It streams as a
/// reference (`RCLR` and the name), not as pixels.
pub fn resource_image(name: &str) -> Result<Image, String> {
    install_default_decoders();
    let bytes = resource(name).ok_or_else(|| format!("no image resource named {name:?}"))?;
    let format = sniff(bytes).ok_or_else(|| format!("resource {name:?} is not an image"))?;
    let img = decode_as(bytes, format).unwrap_or_default();
    let mut data = b"RCLR".to_vec();
    data.extend(name.as_bytes());
    let len = data.len();
    Ok(img
        .with_encoded(format, data, len..len)
        .with_resource(bytes))
}

/// Compiles an image file into the program and registers it under a name
/// (`LoadFromResourceName`, `.rfm` pictures that reference it):
///
/// ```ignore
/// ccl::include_image!("logo", "../res/logo.png");
/// let img = ccl::picture::resource_image("logo")?;
/// ```
#[macro_export]
macro_rules! include_image {
    ($name:expr, $path:expr) => {
        $crate::picture::register_resource($name, include_bytes!($path))
    };
}

impl Image {
    /// Remembers that the file of this image is the resource `bytes`.
    fn with_resource(mut self, bytes: &'static [u8]) -> Image {
        if let Some(e) = self.encoded.as_mut() {
            std::sync::Arc::make_mut(e).resource = Some(bytes);
        }
        self
    }
    /// `LoadFromFile`.
    pub fn load_from_file(path: impl AsRef<Path>) -> Result<Image, String> {
        load_image(path)
    }
    /// `SaveToFile` (format by extension).
    pub fn save_to_file(&self, path: impl AsRef<Path>) -> Result<(), String> {
        save_image(self, path)
    }
    /// The image as a PNG file.
    pub fn save_png(&self) -> Vec<u8> {
        encode(self, ImageFormat::Png).unwrap_or_default()
    }
    /// `TGraphic.Transparent`: some pixel is not opaque.
    pub fn transparent(&self) -> bool {
        self.pixels.iter().any(|p| p >> 24 != 0xFF)
    }
}

// ---------------------------------------------------------------------------
// TPicture, TGraphic, TIcon
// ---------------------------------------------------------------------------

/// `TGraphic`'s surface.
pub trait Graphic {
    fn width(&self) -> i32;
    fn height(&self) -> i32;
    /// `Empty`.
    fn empty(&self) -> bool {
        self.width() <= 0 || self.height() <= 0
    }
    /// `Transparent`: drawn with its alpha channel.
    fn transparent(&self) -> bool;
    /// The image drawn for this graphic at `size` (the nearest an icon
    /// has).
    fn image_for(&self, size: i32) -> Option<&Image>;
}

impl Graphic for Image {
    fn width(&self) -> i32 {
        self.width
    }
    fn height(&self) -> i32 {
        self.height
    }
    fn transparent(&self) -> bool {
        Image::transparent(self)
    }
    fn image_for(&self, _size: i32) -> Option<&Image> {
        (!self.is_empty()).then_some(self)
    }
}

/// `TIcon`: one picture in several sizes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Icon {
    pub images: Vec<Image>,
}

impl Icon {
    /// The sizes of an `.ico`/`.cur` file.
    pub fn from_bytes(bytes: &[u8]) -> Result<Icon, String> {
        install_default_decoders();
        let images = crate::codecs::ico::decode_all(bytes);
        if images.is_empty() {
            return Err("not an icon file".into());
        }
        Ok(Icon { images })
    }
    pub fn load_from_file(path: impl AsRef<Path>) -> Result<Icon, String> {
        let path = path.as_ref();
        Icon::from_bytes(&std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?)
    }
    /// The `.ico` file of all the sizes.
    pub fn to_bytes(&self) -> Vec<u8> {
        crate::codecs::ico::encode(&self.images)
    }
    /// The size nearest `size` (the smallest at least as large, else the
    /// largest).
    pub fn best(&self, size: i32) -> Option<&Image> {
        let mut by_size: Vec<&Image> = self.images.iter().collect();
        by_size.sort_by_key(|i| i.width);
        by_size
            .iter()
            .find(|i| i.width >= size)
            .or(by_size.last())
            .copied()
    }
}

impl Graphic for Icon {
    fn width(&self) -> i32 {
        self.best(i32::MAX).map_or(0, |i| i.width)
    }
    fn height(&self) -> i32 {
        self.best(i32::MAX).map_or(0, |i| i.height)
    }
    fn transparent(&self) -> bool {
        true
    }
    fn image_for(&self, size: i32) -> Option<&Image> {
        self.best(size)
    }
}

/// `TPicture`: an image with the file it came from, and the frames of an
/// animation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picture {
    image: Option<Image>,
    frames: Vec<Frame>,
    loops: u32,
}

impl Picture {
    pub fn new() -> Self {
        Picture::default()
    }
    /// A picture of `img` (`Assign`); an animated GIF, APNG or WebP gets
    /// its frames.
    pub fn from_image(img: Image) -> Self {
        let anim = img
            .encoded()
            .filter(|e| may_animate(e.format))
            .and_then(|e| decode_animation(e.bytes()))
            .unwrap_or_default();
        Picture {
            image: Some(img),
            frames: anim.frames,
            loops: anim.loops,
        }
    }
    /// `Graphic`: the image (the first frame of an animation).
    pub fn graphic(&self) -> Option<&Image> {
        self.image.as_ref()
    }
    pub fn set_graphic(&mut self, img: Option<Image>) {
        *self = img.map(Picture::from_image).unwrap_or_default();
    }
    pub fn into_image(self) -> Option<Image> {
        self.image
    }
    pub fn width(&self) -> i32 {
        self.image.as_ref().map_or(0, |i| i.width)
    }
    pub fn height(&self) -> i32 {
        self.image.as_ref().map_or(0, |i| i.height)
    }
    pub fn is_empty(&self) -> bool {
        self.image.as_ref().is_none_or(|i| i.is_empty())
    }
    /// The file format, when the picture came from a file.
    pub fn format(&self) -> Option<ImageFormat> {
        self.image.as_ref().and_then(|i| i.format())
    }
    /// The frames of an animation (empty for a still picture).
    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }
    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }
    /// How many times the animation plays, as its file says (0: for ever).
    pub fn loop_count(&self) -> u32 {
        self.loops
    }
    /// `LoadFromFile`.
    pub fn load_from_file(&mut self, path: impl AsRef<Path>) -> Result<(), String> {
        *self = Picture::from_image(load_image(path)?);
        Ok(())
    }
    /// `LoadFromStream`.
    pub fn load_from_stream(&mut self, r: &mut dyn std::io::Read) -> Result<(), String> {
        let mut bytes = Vec::new();
        r.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        *self = Picture::from_image(decode(&bytes)?);
        Ok(())
    }
    /// `LoadFromResourceName`.
    pub fn load_from_resource_name(&mut self, name: &str) -> Result<(), String> {
        *self = Picture::from_image(resource_image(name)?);
        Ok(())
    }
    /// `SaveToFile`: the format from the extension.
    pub fn save_to_file(&self, path: impl AsRef<Path>) -> Result<(), String> {
        save_image(self.image.as_ref().ok_or("the picture is empty")?, path)
    }
    /// `SaveToStream` in `format`.
    pub fn save_to_stream(
        &self,
        w: &mut dyn std::io::Write,
        format: ImageFormat,
    ) -> Result<(), String> {
        let bytes = encode(self.image.as_ref().ok_or("the picture is empty")?, format)?;
        w.write_all(&bytes).map_err(|e| e.to_string())
    }
}

impl Graphic for Picture {
    fn width(&self) -> i32 {
        Picture::width(self)
    }
    fn height(&self) -> i32 {
        Picture::height(self)
    }
    fn transparent(&self) -> bool {
        self.image.as_ref().is_some_and(|i| i.transparent())
    }
    fn image_for(&self, _size: i32) -> Option<&Image> {
        self.image.as_ref()
    }
}

// ---------------------------------------------------------------------------
// IconName
// ---------------------------------------------------------------------------

/// An `IconName` property (`save`, `lucide:save`, `heart|clRed`): the
/// reference as streamed, and with feature `icons` its picture, an icon
/// image that every canvas draws sharp at its DPI in the style's colors.
/// Without the feature (or for an icon the program did not register) the
/// name is kept and nothing is drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IconRef {
    spec: String,
    image: Option<Image>,
}

impl IconRef {
    /// The size icons are drawn at on buttons, menu items and tabs.
    pub const SIZE: i32 = 16;
    pub fn new(spec: &str) -> IconRef {
        let mut r = IconRef::default();
        r.set(spec, IconRef::SIZE);
        r
    }
    /// The reference (`''`: none).
    pub fn spec(&self) -> &str {
        &self.spec
    }
    pub fn is_empty(&self) -> bool {
        self.spec.is_empty()
    }
    /// Sets the reference, making its picture `size` logical pixels square.
    pub fn set(&mut self, spec: &str, size: i32) {
        self.spec = spec.trim().to_string();
        #[cfg(feature = "icons")]
        {
            self.image = if self.spec.is_empty() {
                None
            } else {
                crate::icons::spec_image(&self.spec, size)
            };
        }
        #[cfg(not(feature = "icons"))]
        {
            let _ = size;
            self.image = None;
        }
    }
    /// The picture, when there is one.
    pub fn image(&self) -> Option<&Image> {
        self.image.as_ref()
    }
}

pub(crate) fn register_classes(_classes: &mut crate::component::ClassRegistry) {
    install_default_decoders();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_formats() {
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\nxxxx"), Some(ImageFormat::Png));
        assert_eq!(sniff(b"GIF89a...."), Some(ImageFormat::Gif));
        assert_eq!(
            sniff(b"<?xml version='1.0'?><svg></svg>"),
            Some(ImageFormat::Svg)
        );
        assert_eq!(sniff(b"hello"), None);
    }

    #[test]
    fn unwraps_lazarus_and_delphi_data() {
        let png = b"\x89PNG\r\n\x1a\n0123456789";
        let (data, range) = tagged_data(ImageFormat::Png, png);
        assert_eq!(unwrap_data(&data), Some((ImageFormat::Png, range.clone())));
        assert_eq!(&data[range], png);
        // Delphi's TBitmap: size then the file.
        let mut bmp = vec![0u8; 4];
        let file = [b"BM".as_slice(), &[0u8; 40]].concat();
        bmp[..4].copy_from_slice(&(file.len() as u32).to_le_bytes());
        bmp.extend(&file);
        assert_eq!(unwrap_data(&bmp).map(|x| x.0), Some(ImageFormat::Bmp));
        assert_eq!(unwrap_data(&[0x0A, 0x0B, 0x0C, 0x0E]), None);
    }
}
