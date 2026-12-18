//! Bundled vector icons (feature `icons`): the 1,900 Lucide icons
//! (<https://lucide.dev>, ISC license, `assets/icons/lucide/LICENSE`),
//! drawn crisply at any size and DPI in any color.
//!
//! ```ignore
//! // A program names the icons it uses (Final Forge writes this line into
//! // `main.rs` from the forms' `IconName`s): only these are linked.
//! ccl::icons::use_icons(&[&ccl::icons::lucide::SAVE, &ccl::icons::lucide::FOLDER_OPEN]);
//! speed_button.set_icon_name("save");            // a button's glyph
//! image_list.add_icon_name("folder-open");       // an image list item
//! ccl::icons::draw(c, r, &ccl::icons::lucide::BELL, Color::ACCENT, true);
//! ```
//!
//! An icon is a reference by name (`save`, `lucide:save`), optionally with
//! a color (`heart|clRed`, `star|#F5A623`; `clDefault` follows the text
//! color, so dark styles get light icons).  The pictures it makes are
//! ordinary [`Image`]s that remember their vector source (an SVG file),
//! so any control that draws an image draws it re-rendered for the
//! monitor's DPI and the current style (see
//! [`crate::graphics::vector_image`]), grayed when disabled, and `.rfm`
//! files store the SVG.
//!
//! Size: each icon is its own `static` of path data (150 bytes on
//! average), so a program links only the icons it names; the renderer
//! (path parser, strokes, antialiasing) is a few kilobytes and needs no
//! crate.  [`register_all`] links the whole set (about 300 KB), as Final
//! Forge's icon picker does.

pub mod lucide;
pub mod lucide_catalog;
mod raster;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::RwLock;

use crate::graphics::{Canvas, Image, ImageFilter};
use crate::picture::ImageFormat;
use crate::types::*;

/// An icon's vector data: its name and its elements' SVG path data on
/// Lucide's 24-unit grid (stroked 2 units wide, round caps and joins).
#[derive(Debug, PartialEq, Eq)]
pub struct IconData {
    name: &'static str,
    data: &'static str,
}

impl IconData {
    /// `data`: path data per element, joined by `;`, an `F` before an
    /// element that is filled as well as stroked.
    pub const fn new(name: &'static str, data: &'static str) -> IconData {
        IconData { name, data }
    }
    /// `save`, `folder-open`.
    pub fn name(&self) -> &'static str {
        self.name
    }
    /// The icon set (`lucide`).
    pub fn set(&self) -> &'static str {
        "lucide"
    }
    /// `lucide:save`.
    pub fn qualified_name(&self) -> String {
        format!("{}:{}", self.set(), self.name)
    }
    /// The path data (see [`IconData::new`]).
    pub fn data(&self) -> &'static str {
        self.data
    }
    /// The icon as an SVG file (`currentColor` strokes), as an `.svg` on
    /// disk or a picture in an `.rfm` holds it.
    pub fn to_svg(&self, size: i32, color: Color) -> String {
        svg_document(&self.qualified_name(), self.data, size, color, false)
    }
}

// ---------------------------------------------------------------------------
// The icons a program has
// ---------------------------------------------------------------------------

static REGISTERED: RwLock<Vec<&'static IconData>> = RwLock::new(Vec::new());
/// The whole set's lookup, once [`register_all`] linked it.
static FULL: std::sync::OnceLock<fn(&str) -> Option<&'static IconData>> =
    std::sync::OnceLock::new();

/// Makes `icon` findable by name ([`find`]): for icons named in `.rfm`
/// files (`IconName = 'save'`).
pub fn register(icon: &'static IconData) {
    install();
    let mut r = REGISTERED.write().unwrap_or_else(|e| e.into_inner());
    if !r.iter().any(|i| std::ptr::eq(*i, icon)) {
        r.push(icon);
    }
}

/// Registers the icons a program uses (the line Final Forge keeps in
/// `main.rs` from the forms' icon names).
pub fn use_icons(icons: &[&'static IconData]) {
    for i in icons {
        register(i);
    }
}

/// Makes every icon findable, with its old names: links the whole set
/// (the icon picker; a program that wants any icon by name at run time).
pub fn register_all() {
    install();
    let _ = FULL.set(find_in_set);
}

/// Whether [`register_all`] was called.
pub fn all_registered() -> bool {
    FULL.get().is_some()
}

fn find_in_set(name: &str) -> Option<&'static IconData> {
    let i = lucide::ALL
        .binary_search_by(|d| d.name.cmp(name))
        .ok()
        .or_else(|| {
            let (_, now) = lucide_catalog::ALIASES
                .iter()
                .find(|(old, _)| *old == name)?;
            lucide::ALL.binary_search_by(|d| d.name.cmp(now)).ok()
        })?;
    Some(lucide::ALL[i])
}

/// The icon named `name` (`save`, `lucide:save`; case-insensitive):
/// a registered one, or with [`register_all`] any of the set.
pub fn find(name: &str) -> Option<&'static IconData> {
    let name = name.trim();
    let name = name.rsplit_once(':').map_or(name, |(_, n)| n);
    let lower;
    let name = if name.bytes().any(|b| b.is_ascii_uppercase()) {
        lower = name.to_ascii_lowercase();
        lower.as_str()
    } else {
        name
    };
    if let Some(i) = REGISTERED
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|i| i.name == name)
    {
        return Some(i);
    }
    FULL.get().and_then(|f| f(name))
}

/// The names of the registered icons (every icon's with [`register_all`]).
pub fn names() -> Vec<&'static str> {
    if all_registered() {
        return lucide::ALL.iter().map(|i| i.name).collect();
    }
    REGISTERED
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|i| i.name)
        .collect()
}

// ---------------------------------------------------------------------------
// Icon references
// ---------------------------------------------------------------------------

/// An icon reference as properties hold it: a name and a color
/// (`clDefault`: the text color of where it is drawn).  Its text form is
/// `name` or `name|color` (`heart|clRed`, `star|#F5A623`,
/// `bell|clAccent`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Icon {
    pub name: String,
    pub color: Color,
}

impl Icon {
    pub fn new(name: impl Into<String>) -> Icon {
        Icon {
            name: name.into(),
            color: Color::DEFAULT,
        }
    }
    pub fn with_color(mut self, color: Color) -> Icon {
        self.color = color;
        self
    }
    /// Reads `name`, `set:name` or either with `|color`.
    pub fn parse(spec: &str) -> Option<Icon> {
        let (name, color) = match spec.split_once('|') {
            Some((n, c)) => (n.trim(), parse_color(c.trim())?),
            None => (spec.trim(), Color::DEFAULT),
        };
        (!name.is_empty()).then(|| Icon {
            name: name.to_string(),
            color,
        })
    }
    /// The text form ([`Icon::parse`]).
    pub fn spec(&self) -> String {
        if self.color == Color::DEFAULT {
            self.name.clone()
        } else {
            format!("{}|{}", self.name, color_text(self.color))
        }
    }
    /// Its vector data, when the icon is registered.
    pub fn data(&self) -> Option<&'static IconData> {
        find(&self.name)
    }
}

/// `#RRGGBB` or an `.rfm` color (`clRed`, `clAccent`, `$00BBGGRR`).
pub fn parse_color(s: &str) -> Option<Color> {
    if let Some(hex) = s.strip_prefix('#') {
        let v = u32::from_str_radix(hex, 16)
            .ok()
            .filter(|_| hex.len() == 6)?;
        return Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
    }
    Color::from_rfm(s)
}

/// `#RRGGBB` for RGB colors, the name for system colors.
pub fn color_text(c: Color) -> String {
    match c {
        Color::Rgb(r, g, b) => format!("#{r:02X}{g:02X}{b:02X}"),
        Color::System(_) => c.to_rfm(),
    }
}

// ---------------------------------------------------------------------------
// Pixels
// ---------------------------------------------------------------------------

/// Most icon images kept (then the cache starts over).
const CACHE_MAX: usize = 768;

/// An icon's coverage mask (one byte a pixel).
type Mask = Rc<Vec<u8>>;

thread_local! {
    /// Coverage masks by (data hash, pixels).
    static MASKS: RefCell<HashMap<(u64, i32), Mask>> = RefCell::new(HashMap::new());
    /// Colored images by (data hash, pixels, ARGB).
    static IMAGES: RefCell<HashMap<(u64, i32, u32), Rc<Image>>> = RefCell::new(HashMap::new());
}

fn hash(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// The color an icon is drawn in: `clDefault` the window text color,
/// disabled the gray text color; in high contrast only system colors.
pub fn resolve_color(color: Color, enabled: bool) -> Color {
    if !enabled {
        return Color::GRAY_TEXT;
    }
    match color {
        c if c == Color::DEFAULT => Color::WINDOW_TEXT,
        Color::Rgb(..) if crate::visuals::hc() => Color::WINDOW_TEXT,
        c => c,
    }
}

fn argb(c: Color) -> u32 {
    let (r, g, b) = c.to_rgb_default();
    0xFF00_0000 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

/// Icon `data` rendered `px` device pixels square in `color` (resolved:
/// an RGB or system color), cached per size and color.
pub fn render_data(data: &str, px: i32, color: Color) -> Rc<Image> {
    let px = px.clamp(1, 1024);
    let key = hash(data);
    let argb = argb(color);
    if let Some(img) = IMAGES.with(|c| c.borrow().get(&(key, px, argb)).cloned()) {
        return img;
    }
    let mask = MASKS
        .with(|m| m.borrow().get(&(key, px)).cloned())
        .unwrap_or_else(|| {
            let mask = Rc::new(raster::coverage(data, px));
            MASKS.with(|m| {
                let mut m = m.borrow_mut();
                if m.len() >= CACHE_MAX {
                    m.clear();
                }
                m.insert((key, px), mask.clone());
            });
            mask
        });
    let mut img = Image::new(px, px);
    let rgb = argb & 0x00FF_FFFF;
    for (p, a) in img.pixels.iter_mut().zip(mask.iter()) {
        if *a > 0 {
            *p = u32::from(*a) << 24 | rgb;
        }
    }
    let img = Rc::new(img);
    IMAGES.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= CACHE_MAX {
            c.clear();
        }
        c.insert((key, px, argb), img.clone());
    });
    img
}

/// `icon` rendered `px` device pixels square in `color` (`clDefault`:
/// the window text color), grayed unless `enabled`.
pub fn render(icon: &IconData, px: i32, color: Color, enabled: bool) -> Rc<Image> {
    render_data(icon.data, px, resolve_color(color, enabled))
}

/// How many icon renderings are cached (masks, colored images).
pub fn cache_counts() -> (usize, usize) {
    (
        MASKS.with(|m| m.borrow().len()),
        IMAGES.with(|c| c.borrow().len()),
    )
}

/// Empties the raster caches.
pub fn clear_cache() {
    MASKS.with(|m| m.borrow_mut().clear());
    IMAGES.with(|c| c.borrow_mut().clear());
}

/// Draws `icon` centered in `r` (logical pixels; the largest square that
/// fits), rendered for the canvas' DPI: crisp at any scale.
pub fn draw(c: &mut dyn Canvas, r: Rect, icon: &IconData, color: Color, enabled: bool) {
    if c.character_cell().is_some() {
        if let Some(g) = crate::comctrls::cell_icons::glyph(icon.name()) {
            crate::comctrls::cell_icons::draw(c, r, g, resolve_color(color, enabled));
        }
        return;
    }
    draw_data(c, r, icon.data, resolve_color(color, enabled));
}

/// [`draw`] by name; `false` (nothing drawn) for an unknown icon.
pub fn draw_named(c: &mut dyn Canvas, r: Rect, name: &str, color: Color, enabled: bool) -> bool {
    match find(name) {
        Some(i) => {
            draw(c, r, i, color, enabled);
            true
        }
        None => false,
    }
}

/// Draws the icon a reference names (`save`, `heart|clRed`) in `r`: in
/// the reference's color, else in `color` (the text color of where it
/// is: a selected item's highlight text, ...).  `false` when unknown.
pub fn draw_spec(c: &mut dyn Canvas, r: Rect, spec: &str, color: Color, enabled: bool) -> bool {
    let Some(icon) = Icon::parse(spec) else {
        return false;
    };
    let Some(data) = icon.data() else {
        return false;
    };
    let color = if icon.color == Color::DEFAULT {
        color
    } else {
        icon.color
    };
    draw(c, r, data, color, enabled);
    true
}

fn draw_data(c: &mut dyn Canvas, r: Rect, data: &str, color: Color) {
    if c.character_cell().is_some() || r.is_empty() {
        return;
    }
    let side = r.width().min(r.height());
    let sq = Rect::bounds(
        r.left + (r.width() - side) / 2,
        r.top + (r.height() - side) / 2,
        side,
        side,
    );
    let px = crate::dpi::mul_div(side, c.pixels_per_inch(), crate::dpi::DEFAULT_PPI);
    let img = render_data(data, px, color);
    c.draw_image_ex(
        sq,
        &img,
        Rect::new(0, 0, img.width, img.height),
        255,
        ImageFilter::Box,
    );
}

// ---------------------------------------------------------------------------
// Images that remember their icon
// ---------------------------------------------------------------------------

/// The attribute that marks an SVG made from an icon.
const MARK: &str = "data-ccl-icon=\"";

fn svg_document(qualified: &str, data: &str, size: i32, color: Color, disabled: bool) -> String {
    let mut s = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{size}\" height=\"{size}\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" {MARK}{qualified}\" data-ccl-color=\"{}\"{}>",
        color_text(color),
        if disabled {
            " data-ccl-state=\"disabled\""
        } else {
            ""
        }
    );
    for el in raster::elements(data) {
        s.push_str("<path d=\"");
        s.push_str(el.d);
        s.push_str(if el.filled {
            "\" fill=\"currentColor\"/>"
        } else {
            "\"/>"
        });
    }
    s.push_str("</svg>");
    s
}

/// What an icon image's SVG says: the path data, the color, disabled.
#[derive(Clone, Debug)]
struct Parsed {
    name: String,
    data: Rc<str>,
    color: Color,
    disabled: bool,
}

fn attr<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let at = s.find(&format!(" {name}=\""))? + name.len() + 3;
    let len = s[at..].find('"')?;
    Some(&s[at..at + len])
}

/// Reads an SVG made by [`IconData::to_svg`] (or [`icon_image`]).
fn parse_svg(svg: &str) -> Option<Parsed> {
    let head_end = svg.find('>')?;
    let head = &svg[..head_end];
    let name = attr(head, "data-ccl-icon")?.to_string();
    let color = attr(head, "data-ccl-color")
        .and_then(parse_color)
        .unwrap_or(Color::DEFAULT);
    let disabled = attr(head, "data-ccl-state") == Some("disabled");
    let mut data = String::new();
    let mut rest = &svg[head_end..];
    while let Some(i) = rest.find("<path") {
        let tag_end = rest[i..].find('>').map_or(rest.len(), |e| i + e);
        let tag = &rest[i..tag_end];
        if let Some(d) = attr(tag, "d") {
            if !data.is_empty() {
                data.push(';');
            }
            if tag.contains("fill=\"currentColor\"") {
                data.push('F');
            }
            data.push_str(d);
        }
        rest = &rest[tag_end..];
    }
    (!data.is_empty()).then(|| Parsed {
        name,
        data: data.into(),
        color,
        disabled,
    })
}

thread_local! {
    /// Parsed icon SVGs by a hash of their bytes and their length.  (Not by the bytes' address: a
    /// freed buffer's address is reused by the next one, and `chevron-left` and `chevron-right`
    /// are as long as each other, so a new Back button showed the old Next glyph.)
    static PARSED: RefCell<HashMap<(u64, usize), Option<Parsed>>> = RefCell::new(HashMap::new());
}

/// The icon behind `img`, if it is an icon image whose pixels are as made.
fn parsed(img: &Image) -> Option<Parsed> {
    let e = img.encoded()?;
    if e.format != ImageFormat::Svg {
        return None;
    }
    let bytes = e.bytes();
    let key = (
        bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)
        }),
        bytes.len(),
    );
    if let Some(p) = PARSED.with(|c| c.borrow().get(&key).cloned()) {
        return p;
    }
    let p = std::str::from_utf8(bytes)
        .ok()
        .filter(|s| s.contains(MARK))
        .and_then(parse_svg);
    PARSED.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= CACHE_MAX {
            c.clear();
        }
        c.insert(key, p.clone());
    });
    p
}

/// An `Image` of icon `icon` `size` logical pixels square that remembers
/// its icon: drawn on any canvas it is re-rendered for the DPI and the
/// style's colors; grayed ([`Image::grayed`]) it stays an icon.  Its
/// pixels are the 96 PPI rendering.
pub fn icon_image(icon: &IconData, size: i32, color: Color) -> Image {
    install();
    let size = size.max(1);
    let svg = svg_document(&icon.qualified_name(), icon.data, size, color, false);
    let img = render_data(icon.data, size, resolve_color(color, true));
    let len = svg.len();
    (*img)
        .clone()
        .with_encoded(ImageFormat::Svg, svg.into_bytes(), 0..len)
}

/// [`icon_image`] of the icon a reference (`save`, `heart|clRed`) names;
/// `None` when it is not registered.
pub fn spec_image(spec: &str, size: i32) -> Option<Image> {
    let icon = Icon::parse(spec)?;
    Some(icon_image(icon.data()?, size, icon.color))
}

/// The icon name and color an icon image was made from.
pub fn image_icon(img: &Image) -> Option<Icon> {
    let p = parsed(img)?;
    let name = p.name.rsplit(':').next().unwrap_or(&p.name).to_string();
    Some(Icon {
        name,
        color: p.color,
    })
}

/// [`crate::graphics::VectorHooks::render`]: an icon image drawn at `w` x
/// `h` device pixels, in the colors of now.
fn render_hook(img: &Image, w: i32, h: i32) -> Option<Rc<Image>> {
    let p = parsed(img)?;
    let px = w.min(h).max(1);
    let color = resolve_color(p.color, !p.disabled);
    let out = render_data(&p.data, px, color);
    if w == h {
        return Some(out);
    }
    // Not square: centered on a transparent image of that size.
    let mut framed = Image::new(w, h);
    framed.blend(Point::new((w - px) / 2, (h - px) / 2), &out, 255);
    Some(Rc::new(framed))
}

/// [`crate::graphics::VectorHooks::grayed`]: the disabled look of an icon
/// image, still an icon.
fn grayed_hook(img: &Image) -> Option<Image> {
    let p = parsed(img)?;
    let size = img.width.min(img.height).max(1);
    let svg = svg_document(&p.name, &p.data, size, p.color, true);
    let px = render_data(&p.data, size, resolve_color(p.color, false));
    let len = svg.len();
    Some(
        (*px)
            .clone()
            .with_encoded(ImageFormat::Svg, svg.into_bytes(), 0..len),
    )
}

/// A decoder for icon SVGs (`.rfm` pictures made from icons): no
/// registration needed, the SVG holds the paths.
pub fn decode(bytes: &[u8], format: ImageFormat) -> Option<Image> {
    if format != ImageFormat::Svg {
        return None;
    }
    let svg = std::str::from_utf8(bytes)
        .ok()
        .filter(|s| s.contains(MARK))?;
    let p = parse_svg(svg)?;
    let size = attr(&svg[..svg.find('>')?], "width")
        .and_then(|w| w.parse().ok())
        .unwrap_or(16);
    let color = resolve_color(p.color, !p.disabled);
    Some((*render_data(&p.data, size, color)).clone())
}

/// Installs the vector hooks and the icon SVG decoder (idempotent; every
/// entry point here calls it).
pub fn install() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        crate::graphics::set_vector_hooks(crate::graphics::VectorHooks {
            render: render_hook,
            grayed: grayed_hook,
        });
        crate::picture::register_icon_decoder(decode);
    });
}

// ---------------------------------------------------------------------------
// Search (the picker)
// ---------------------------------------------------------------------------

/// The search keywords of an icon of the set (empty for others).
pub fn tags(name: &str) -> &'static str {
    lucide::ALL
        .binary_search_by(|d| d.name.cmp(name))
        .ok()
        .map_or("", |i| lucide_catalog::TAGS[i])
}

/// The icons of the whole set matching `query` (words, all of which must
/// appear in the name or the keywords), best first: whole-name matches,
/// then name prefixes, then names containing the words, then keywords.
/// An empty query lists every icon.
pub fn search(query: &str) -> Vec<&'static IconData> {
    let words: Vec<String> = query
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .map(|w| w.to_ascii_lowercase())
        .collect();
    if words.is_empty() {
        return lucide::ALL.to_vec();
    }
    let joined = words.join("-");
    let mut scored: Vec<(u8, &'static IconData)> = Vec::new();
    for (i, icon) in lucide::ALL.iter().enumerate() {
        let tags = lucide_catalog::TAGS[i];
        let in_name = |w: &str| icon.name.contains(w);
        if !words.iter().all(|w| {
            in_name(w)
                || tags.split(' ').any(|t| t.starts_with(w.as_str()))
                || tags.contains(w.as_str())
        }) {
            continue;
        }
        let score = if icon.name == joined {
            0
        } else if icon.name.starts_with(&joined) {
            1
        } else if words.iter().all(|w| in_name(w)) {
            2
        } else {
            3
        };
        scored.push((score, icon));
    }
    // Old names find the icon they became.
    for (old, now) in lucide_catalog::ALIASES {
        if words.iter().all(|w| old.contains(w.as_str()))
            && let Some(i) = find_in_set(now)
            && !scored.iter().any(|(_, d)| std::ptr::eq(*d, i))
        {
            scored.push((2, i));
        }
    }
    scored.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.name.len().cmp(&b.1.name.len()))
            .then(a.1.name.cmp(b.1.name))
    });
    scored.into_iter().map(|(_, d)| d).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_set_is_sorted_and_unique() {
        assert!(lucide::ALL.windows(2).all(|w| w[0].name < w[1].name));
        assert_eq!(lucide::ALL.len(), lucide_catalog::TAGS.len());
    }

    #[test]
    fn every_icon_parses() {
        for icon in lucide::ALL {
            for el in raster::elements(icon.data) {
                let mut segs = Vec::new();
                raster::parse_path(el.d, &mut segs);
                assert!(!segs.is_empty(), "{}: {}", icon.name, el.d);
            }
        }
    }

    #[test]
    fn svg_round_trip() {
        let svg = lucide::SAVE.to_svg(16, Color::ACCENT);
        let p = parse_svg(&svg).unwrap();
        assert_eq!(&*p.data, lucide::SAVE.data);
        assert_eq!(p.name, "lucide:save");
        assert_eq!(p.color, Color::ACCENT);
    }

    /// A new icon image whose SVG bytes land where a freed one's were must still draw its own
    /// glyph (the parse cache was keyed by the bytes' address; the tour's Back showed Next's).
    #[test]
    fn icons_made_one_after_another_keep_their_own_glyph() {
        install();
        let want_left = render_data(
            lucide::CHEVRON_LEFT.data,
            16,
            resolve_color(Color::DEFAULT, true),
        );
        let want_right = render_data(
            lucide::CHEVRON_RIGHT.data,
            16,
            resolve_color(Color::DEFAULT, true),
        );
        assert_ne!(want_left.pixels, want_right.pixels);
        for _ in 0..300 {
            for (icon, want) in [
                (&lucide::CHEVRON_LEFT, &want_left),
                (&lucide::CHEVRON_RIGHT, &want_right),
                (&lucide::CHEVRON_LEFT, &want_left),
            ] {
                let img = icon_image(icon, 16, Color::DEFAULT);
                let drawn = crate::graphics::vector_image(&img, 16, 16).expect("an icon image");
                assert_eq!(drawn.pixels, want.pixels, "{}", icon.name);
            }
        }
    }
}
