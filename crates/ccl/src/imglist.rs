//! `ImageList`: a list of equally sized images referenced by index from
//! tool buttons, tree nodes and tabs.

use crate::component::{Component, ComponentBase};
use crate::graphics::{Canvas, Image, ImageFilter};
use crate::types::*;

crate::ccl_enum! {
    /// `TDrawingStyle`: how `Draw` blends an image with the highlight.
    pub enum DrawingStyle {
        Focus => "dsFocus",
        Selected => "dsSelected",
        Normal => "dsNormal",
        Transparent => "dsTransparent",
    }
}

/// `ImageList`.  Images are added in code (`add`, `add_from_file`,
/// `add_sliced`, `add_class_glyph`, ...) and stream as one strip
/// (`Bitmap.Data`), with their names.
#[derive(Debug)]
pub struct ImageList {
    pub(crate) base: ComponentBase,
    pub width: i32,
    pub height: i32,
    images: Vec<Image>,
    /// A name per image (empty when unnamed).
    names: Vec<String>,
    /// The bundled icon each image was made from (`save`, `heart|clRed`;
    /// empty for other images): `Icons`, re-rendered at every DPI.
    icons: Vec<String>,
    /// The one-cell symbol a character-cell canvas draws for each image (`'\0'`: none; see [`ImageList::cell_glyph`]).
    cells: Vec<char>,
    /// `Overlay`: the images used as overlays 0..15.
    overlays: [i32; 16],
    pub(crate) drawing_style: DrawingStyle,
    /// Larger versions of the images, per index, for higher DPIs (Delphi's
    /// `TImageCollection` sizes): see [`ImageList::image_for_ppi`].
    variants: Vec<Vec<Image>>,
}

impl Default for ImageList {
    fn default() -> Self {
        ImageList {
            base: ComponentBase::default(),
            width: 16,
            height: 16,
            images: Vec::new(),
            names: Vec::new(),
            icons: Vec::new(),
            cells: Vec::new(),
            overlays: [-1; 16],
            drawing_style: DrawingStyle::Normal,
            variants: Vec::new(),
        }
    }
}

impl ImageList {
    crate::property! {
        /// `Width`: the width of every image.
        width, set_width: i32;
        /// `Height`: the height of every image.
        height, set_height: i32;
    }
    pub fn drawing_style(&self) -> DrawingStyle {
        self.drawing_style
    }
    /// `DrawingStyle`: how [`ImageList::draw`] draws.
    pub fn set_drawing_style(&mut self, v: DrawingStyle) {
        self.drawing_style = v;
    }
    pub fn count(&self) -> usize {
        self.images.len()
    }
    /// Appends `img` and returns its index.
    pub fn add(&mut self, img: Image) -> i32 {
        self.images.push(img);
        self.names.push(String::new());
        self.icons.push(String::new());
        self.cells.push('\0');
        self.images.len() as i32 - 1
    }
    /// Appends a bundled icon (`save`, `lucide:save`, `heart|clRed`; feature
    /// `icons`), named after it: drawn sharp at any DPI in the style's
    /// colors.  -1 when the icon is not registered (or without `icons`).
    pub fn add_icon_name(&mut self, spec: &str) -> i32 {
        let Some(img) = self.icon_image(spec) else {
            return -1;
        };
        let name = spec
            .split('|')
            .next()
            .unwrap_or(spec)
            .rsplit(':')
            .next()
            .unwrap_or(spec)
            .trim()
            .to_string();
        let i = self.add_named(&name, img);
        self.icons[i as usize] = spec.trim().to_string();
        self.set_cell_glyph(i, crate::comctrls::cell_icons::glyph(spec).unwrap_or('\0'));
        i
    }
    /// The icon image `index` was made from (`''`: not an icon).
    pub fn icon(&self, index: i32) -> &str {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.icons.get(i))
            .map_or("", |s| s.as_str())
    }
    /// Makes image `index` bundled icon `spec` (`''`: keeps the picture,
    /// forgets the icon).  Whether it is an icon now.
    pub fn set_icon(&mut self, index: i32, spec: &str) -> bool {
        let Ok(i) = usize::try_from(index) else {
            return false;
        };
        if i >= self.images.len() {
            return false;
        }
        self.icons.resize(self.images.len(), String::new());
        self.icons[i] = spec.trim().to_string();
        match self.icon_image(spec) {
            Some(img) => {
                self.images[i] = img;
                if let Some(v) = self.variants.get_mut(i) {
                    v.clear();
                }
                true
            }
            None => false,
        }
    }
    /// The picture of icon `spec` at the list's size.
    fn icon_image(&self, spec: &str) -> Option<Image> {
        if spec.trim().is_empty() {
            return None;
        }
        #[cfg(feature = "icons")]
        {
            crate::icons::spec_image(spec, self.width.min(self.height).max(1))
        }
        #[cfg(not(feature = "icons"))]
        {
            None
        }
    }
    /// Re-renders the icon images (after `Icons` or the size changed).
    fn refresh_icons(&mut self) {
        let specs = std::mem::take(&mut self.icons);
        for (i, spec) in specs.iter().enumerate() {
            if let (Some(img), true) = (self.icon_image(spec), i < self.images.len()) {
                self.images[i] = img;
            }
        }
        self.icons = specs;
        self.icons.resize(self.images.len(), String::new());
    }
    /// Appends `img` named `name` (`AddImage` with a name, as an image
    /// collection does).
    pub fn add_named(&mut self, name: &str, img: Image) -> i32 {
        let i = self.add(img);
        self.names[i as usize] = name.to_string();
        i
    }
    /// `AddMasked`: `img` with the pixels of `mask` made transparent.
    pub fn add_masked(&mut self, img: &Image, mask: Color) -> i32 {
        self.add(img.masked(mask))
    }
    /// `AddIcon`: the size of `icon` nearest the list's.
    pub fn add_icon(&mut self, icon: &crate::picture::Icon) -> i32 {
        match icon.best(self.width) {
            Some(img) => self.add(self.fitted(img)),
            None => -1,
        }
    }
    /// `AddSliced`: `img` cut into `columns` x `rows` images, row by row;
    /// returns the index of the first.
    pub fn add_sliced(&mut self, img: &Image, columns: i32, rows: i32) -> i32 {
        let (columns, rows) = (columns.max(1), rows.max(1));
        let (w, h) = (img.width / columns, img.height / rows);
        let first = self.images.len() as i32;
        for r in 0..rows {
            for c in 0..columns {
                let part = img.sub_image(Rect::bounds(c * w, r * h, w, h));
                let part = self.fitted(&part);
                self.add(part);
            }
        }
        first
    }
    /// `AddFromFile` (any format a decoder reads): a strip as wide as
    /// several images is sliced, anything else scaled to the list's size.
    /// Returns the index of the first image added.
    pub fn add_from_file(&mut self, path: impl AsRef<std::path::Path>) -> Result<i32, String> {
        let img = crate::picture::load_image(path)?;
        Ok(self.add_strip(&img))
    }
    /// Adds `img`, sliced when it is a strip of images the list's height.
    pub fn add_strip(&mut self, img: &Image) -> i32 {
        let (w, h) = (self.width.max(1), self.height.max(1));
        if img.height == h && img.width > w && img.width % w == 0 {
            self.add_sliced(img, img.width / w, 1)
        } else {
            let fitted = self.fitted(img);
            self.add(fitted)
        }
    }
    /// `img` at the list's size (smoothly scaled when it differs).
    fn fitted(&self, img: &Image) -> Image {
        let (w, h) = (self.width.max(1), self.height.max(1));
        if img.width == w && img.height == h {
            img.clone()
        } else {
            img.scaled_smooth(w, h)
        }
    }
    /// Appends the built-in glyph of a component class.
    pub fn add_class_glyph(&mut self, class_name: &str) -> i32 {
        self.add(crate::glyphs::class_glyph(class_name))
    }
    /// `set_cell_glyph(index, g)`: the symbol a character-cell canvas draws for image `index` (`'\0'`: none).
    pub fn set_cell_glyph(&mut self, index: i32, g: char) {
        self.cells.resize(self.images.len(), '\0');
        if let Some(slot) = usize::try_from(index)
            .ok()
            .and_then(|i| self.cells.get_mut(i))
        {
            *slot = g;
        }
    }
    /// The symbol a character-cell canvas draws for image `index`: the one set for it, else that of the bundled icon it
    /// was made from.
    pub fn cell_glyph(&self, index: i32) -> Option<char> {
        let set = usize::try_from(index).ok().and_then(|i| self.cells.get(i));
        set.copied()
            .filter(|g| *g != '\0')
            .or_else(|| crate::comctrls::cell_icons::glyph(self.icon(index)))
    }
    /// Appends a built-in IDE command glyph (an empty image if unknown).
    pub fn add_command_glyph(&mut self, name: &str) -> i32 {
        let img = crate::glyphs::command_glyph(name)
            .unwrap_or_else(|| Image::new(self.width, self.height));
        let i = self.add(img);
        self.set_cell_glyph(i, crate::comctrls::cell_icons::glyph(name).unwrap_or('\0'));
        i
    }
    pub fn get(&self, index: i32) -> Option<&Image> {
        let i = usize::try_from(index).ok()?;
        self.images.get(i)
    }
    /// `GetBitmap`: a copy of image `index`.
    pub fn get_bitmap(&self, index: i32) -> Option<Image> {
        self.get(index).cloned()
    }
    /// `GetIcon`: image `index` as an icon.
    pub fn get_icon(&self, index: i32) -> Option<crate::picture::Icon> {
        self.get(index).map(|i| crate::picture::Icon {
            images: vec![i.clone()],
        })
    }
    /// The name of image `index` (empty when unnamed).
    pub fn name(&self, index: i32) -> &str {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.names.get(i))
            .map_or("", |s| s.as_str())
    }
    pub fn set_name(&mut self, index: i32, name: &str) {
        if let Some(slot) = usize::try_from(index)
            .ok()
            .and_then(|i| self.names.get_mut(i))
        {
            *slot = name.to_string();
        }
    }
    /// The index of the image named `name` (case-insensitive), or -1.
    pub fn index_of_name(&self, name: &str) -> i32 {
        self.names
            .iter()
            .position(|n| !n.is_empty() && n.eq_ignore_ascii_case(name))
            .map_or(-1, |i| i as i32)
    }
    pub fn clear(&mut self) {
        self.images.clear();
        self.names.clear();
        self.icons.clear();
        self.cells.clear();
        self.variants.clear();
    }
    /// Adds a larger version of image `index` (24x24 or 32x32 for a 16x16
    /// list, ...), drawn instead of scaling the image up on a monitor
    /// whose DPI wants about that size.
    pub fn add_variant(&mut self, index: i32, img: Image) {
        let Ok(i) = usize::try_from(index) else {
            return;
        };
        if i < self.images.len() {
            if self.variants.len() <= i {
                self.variants.resize_with(i + 1, Vec::new);
            }
            self.variants[i].push(img);
        }
    }
    /// The version of image `index` that suits `ppi` best: the smallest at
    /// least `Width * ppi / 96` wide, else the largest (the image itself
    /// at 96 PPI or without larger versions).
    pub fn image_for_ppi(&self, index: i32, ppi: i32) -> Option<&Image> {
        let base = self.get(index)?;
        let want = crate::dpi::mul_div(self.width, ppi, crate::dpi::DEFAULT_PPI);
        let mut best = base;
        for v in self.variants.get(index as usize).into_iter().flatten() {
            let (b, w) = (best.width, v.width);
            if (b < want && w > b) || (w >= want && w < b) {
                best = v;
            }
        }
        Some(best)
    }
    /// All the images side by side, each `Width` x `Height`: how the list
    /// is streamed (`Bitmap.Data`), as Delphi streams its image lists.
    pub fn strip(&self) -> Option<Image> {
        if self.images.is_empty() {
            return None;
        }
        let (w, h) = (self.width.max(1), self.height.max(1));
        let mut out = Image::new(w * self.images.len() as i32, h);
        for (i, img) in self.images.iter().enumerate() {
            let scaled;
            let img = if img.width == w && img.height == h {
                img
            } else {
                scaled = img.scaled(w, h);
                &scaled
            };
            for y in 0..h {
                for x in 0..w {
                    out.set_pixel(i as i32 * w + x, y, img.pixel(x, y));
                }
            }
        }
        Some(out)
    }
    /// The images from a strip made by [`ImageList::strip`].
    pub fn set_strip(&mut self, strip: Option<Image>) {
        let names = std::mem::take(&mut self.names);
        self.images.clear();
        self.variants.clear();
        let Some(strip) = strip else { return };
        let (w, h) = (self.width.max(1), self.height.max(1));
        for i in 0..strip.width / w {
            let mut img = Image::new(w, h);
            for y in 0..h.min(strip.height) {
                for x in 0..w {
                    img.set_pixel(x, y, strip.pixel(i * w + x, y));
                }
            }
            self.images.push(img);
        }
        self.names = names;
        self.names.resize(self.images.len(), String::new());
        self.cells.resize(self.images.len(), '\0');
        self.refresh_icons();
    }
    /// Replaces image `index`.
    pub fn replace(&mut self, index: usize, img: Image) {
        if let Some(slot) = self.images.get_mut(index) {
            *slot = img;
        }
        if let Some(slot) = self.icons.get_mut(index) {
            slot.clear();
        }
        self.set_cell_glyph(index as i32, '\0');
        if let Some(v) = self.variants.get_mut(index) {
            v.clear();
        }
    }
    /// `Insert`: `img` at `index` (appended past the end).
    pub fn insert(&mut self, index: usize, img: Image) {
        let i = index.min(self.images.len());
        self.images.insert(i, img);
        self.names.insert(i, String::new());
        self.icons.resize(self.images.len() - 1, String::new());
        self.icons.insert(i, String::new());
        self.cells.resize(self.images.len() - 1, '\0');
        self.cells.insert(i, '\0');
        if i < self.variants.len() {
            self.variants.insert(i, Vec::new());
        }
    }
    /// `Move`: image `from` to position `to`.
    pub fn move_image(&mut self, from: usize, to: usize) {
        if from < self.images.len() && to < self.images.len() {
            let img = self.images.remove(from);
            self.images.insert(to, img);
            let n = self.names.remove(from);
            self.names.insert(to, n);
            self.icons.resize(self.images.len(), String::new());
            let ic = self.icons.remove(from);
            self.icons.insert(to, ic);
            self.cells.resize(self.images.len(), '\0');
            let g = self.cells.remove(from);
            self.cells.insert(to, g);
            if !self.variants.is_empty() {
                self.variants.resize_with(self.images.len(), Vec::new);
                let v = self.variants.remove(from);
                self.variants.insert(to, v);
            }
        }
    }
    /// Removes image `index`.
    pub fn delete(&mut self, index: usize) {
        if index < self.images.len() {
            self.images.remove(index);
            self.names.remove(index);
            if index < self.icons.len() {
                self.icons.remove(index);
            }
            if index < self.cells.len() {
                self.cells.remove(index);
            }
            if index < self.variants.len() {
                self.variants.remove(index);
            }
        }
    }
    /// `Overlay`: makes image `index` overlay `overlay` (0-15).
    pub fn set_overlay(&mut self, index: i32, overlay: usize) {
        if let Some(slot) = self.overlays.get_mut(overlay) {
            *slot = index;
        }
    }
    /// The image of overlay `overlay`, or -1.
    pub fn overlay(&self, overlay: usize) -> i32 {
        self.overlays.get(overlay).copied().unwrap_or(-1)
    }
    /// The width an image takes before a caption: two cells (symbol and space) on a character grid, else the image and a gap.
    pub fn slot(&self, m: &dyn crate::graphics::TextMetrics) -> i32 {
        m.character_cell().map_or(self.width + 4, |c| c.cx * 2)
    }
    /// `Draw`: paints image `index` at `pos`, grayed when `enabled` is
    /// false, blended with the highlight by `DrawingStyle`.
    pub fn draw(&self, c: &mut dyn Canvas, pos: Point, index: i32, enabled: bool) {
        self.draw_styled(c, pos, index, self.drawing_style, enabled);
    }
    /// `Draw` with an explicit drawing style.
    pub fn draw_styled(
        &self,
        c: &mut dyn Canvas,
        pos: Point,
        index: i32,
        style: DrawingStyle,
        enabled: bool,
    ) {
        if c.character_cell().is_some() {
            if let Some(g) = self.cell_glyph(index) {
                let ink = if enabled {
                    Color::WINDOW_TEXT
                } else {
                    Color::GRAY_TEXT
                };
                crate::comctrls::cell_icons::draw(
                    c,
                    Rect::bounds(pos.x, pos.y, self.width, self.height),
                    g,
                    ink,
                );
            }
            return;
        }
        let ppi = c.pixels_per_inch();
        let Some(img) = self.image_for_ppi(index, ppi) else {
            return;
        };
        let variant = self.get(index).is_some_and(|b| !std::ptr::eq(b, img));
        let blend = match style {
            DrawingStyle::Selected => 128,
            DrawingStyle::Focus => 64,
            _ => 0,
        };
        let changed;
        let img = if !enabled {
            changed = img.grayed();
            &changed
        } else if blend > 0 {
            let (r, g, b) = Color::HIGHLIGHT.to_rgb_default();
            let mut tinted = img.clone();
            for p in &mut tinted.pixels {
                let mix = |v: u32, h: u8| (v * (255 - blend) + h as u32 * blend) / 255;
                *p = (*p & 0xFF00_0000)
                    | mix((*p >> 16) & 0xFF, r) << 16
                    | mix((*p >> 8) & 0xFF, g) << 8
                    | mix(*p & 0xFF, b);
            }
            changed = tinted;
            &changed
        } else {
            img
        };
        // A dark style: black strokes made light.
        let adapted = crate::styles::adapt_image(img);
        let img = adapted.as_deref().unwrap_or(img);
        if variant {
            // A larger version (`add_variant`): drawn into the list's size,
            // device pixels one to one at the DPI it was chosen for.
            let filter =
                if img.width > crate::dpi::mul_div(self.width, ppi, crate::dpi::DEFAULT_PPI) {
                    ImageFilter::Box
                } else {
                    ImageFilter::Bilinear
                };
            c.draw_image_ex(
                Rect::bounds(pos.x, pos.y, self.width, self.height),
                img,
                Rect::new(0, 0, img.width, img.height),
                255,
                filter,
            );
        } else {
            c.draw_image(pos, img);
        }
    }
    /// `DrawOverlay`: image `index`, then overlay `overlay`'s image on it.
    pub fn draw_overlay(
        &self,
        c: &mut dyn Canvas,
        pos: Point,
        index: i32,
        overlay: usize,
        enabled: bool,
    ) {
        self.draw(c, pos, index, enabled);
        let o = self.overlay(overlay);
        if o >= 0 {
            self.draw(c, pos, o, enabled);
        }
    }
    /// `StretchDraw` of image `index` into `r`.
    pub fn stretch_draw(&self, c: &mut dyn Canvas, r: Rect, index: i32) {
        if let Some(img) = self.get(index) {
            let filter = if r.width() < img.width {
                ImageFilter::Box
            } else {
                ImageFilter::Bilinear
            };
            c.draw_image_ex(r, img, Rect::new(0, 0, img.width, img.height), 255, filter);
        }
    }
}

crate::impl_component!(ImageList, class = "ImageList", base = base);

impl Component for ImageList {}

crate::published! {
    impl ImageList {
        @base base;
        Width: Int (width, set_width);
        Height: Int (height, set_height);
        DrawingStyle: Ident (drawing_style, set_drawing_style);
        Bitmap: Picture { get(s) s.strip(); set(s, v) s.set_strip(v); }
        Names: Strings { get(s) if s.names.iter().all(|n| n.is_empty()) { Vec::new() } else { s.names.clone() }; set(s, v) { s.names = v; let n = s.images.len().max(s.names.len()); s.names.resize(n, String::new()); }; }
        Icons: Strings { get(s) if s.icons.iter().all(|n| n.is_empty()) { Vec::new() } else { s.icons.clone() }; set(s, v) { s.icons = v; s.refresh_icons(); }; }
        #[nostore] Count: Int { get(s) s.images.len(); set(s, v) { let _: (i64, &mut ImageList) = (v, s); }; }
    }
}
