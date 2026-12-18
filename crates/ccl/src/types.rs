//! Basic value types shared by the whole library: geometry, colors, fonts,
//! enumerations and enumeration sets.
//!
//! Delphi/Lazarus expose most of these as RTTI-visible enumerations and
//! `set of` types so that the streaming system and the object inspector can
//! read and write them by name.  Rust has no RTTI, so every enumeration that
//! must be visible to the reflection layer is declared through [`crate::ccl_enum!`],
//! which also generates the textual names used by `.rfm` files
//! (`alClient`, `akLeft`, ...).  Sets are modeled by [`EnumSet`], a bit set
//! over such an enumeration.

use std::fmt;
use std::marker::PhantomData;

/// Declares an enumeration that implements [`EnumValue`].
///
/// ```ignore
/// ccl_enum! {
///     pub enum Align { None => "alNone", Top => "alTop", Client => "alClient" }
/// }
/// ```
#[macro_export]
macro_rules! ccl_enum {
    ($(#[$meta:meta])* pub enum $name:ident { $($(#[$vmeta:meta])* $variant:ident => $ident:literal),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($(#[$vmeta])* $variant),* }
        impl $crate::types::EnumValue for $name {
            const ALL: &'static [$name] = &[$($name::$variant),*];
            fn ident(self) -> &'static str {
                match self { $($name::$variant => $ident),* }
            }
            // The declaration order is the discriminant: no search of `ALL`
            // (sets test membership in paint and event paths).
            fn ord(self) -> usize {
                self as usize
            }
        }
        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str($crate::types::EnumValue::ident(*self))
            }
        }
    };
}

// ---------------------------------------------------------------------------
// Geometry
// ---------------------------------------------------------------------------

/// A point in logical pixels (`TPoint`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const fn new(x: i32, y: i32) -> Self {
        Point { x, y }
    }
    pub fn offset(self, dx: i32, dy: i32) -> Self {
        Point::new(self.x.saturating_add(dx), self.y.saturating_add(dy))
    }
}

/// A size in logical pixels (`TSize`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Size {
    pub cx: i32,
    pub cy: i32,
}

impl Size {
    pub const fn new(cx: i32, cy: i32) -> Self {
        Size { cx, cy }
    }
}

/// One character cell in logical pixels (8 x 24: a row is as high as a designed edit or button).  The terminal
/// widgetset's cell, and the default of `App::cell_size` for a widgetset without cells.
pub const CELL_SIZE: Size = Size::new(8, 24);

/// A rectangle with exclusive right/bottom edges (`TRect`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }
    /// `Bounds(ALeft, ATop, AWidth, AHeight)`.
    pub const fn bounds(left: i32, top: i32, width: i32, height: i32) -> Self {
        Rect {
            left,
            top,
            right: left.saturating_add(width),
            bottom: top.saturating_add(height),
        }
    }
    pub fn width(&self) -> i32 {
        self.right.saturating_sub(self.left)
    }
    pub fn height(&self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }
    pub fn size(&self) -> Size {
        Size::new(self.width(), self.height())
    }
    pub fn top_left(&self) -> Point {
        Point::new(self.left, self.top)
    }
    pub fn is_empty(&self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.left && p.x < self.right && p.y >= self.top && p.y < self.bottom
    }
    pub fn offset(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(
            self.left.saturating_add(dx),
            self.top.saturating_add(dy),
            self.right.saturating_add(dx),
            self.bottom.saturating_add(dy),
        )
    }
    /// `InflateRect` with negative values shrinks the rectangle.
    pub fn inflate(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(
            self.left.saturating_sub(dx),
            self.top.saturating_sub(dy),
            self.right.saturating_add(dx),
            self.bottom.saturating_add(dy),
        )
    }
    pub fn intersect(&self, other: &Rect) -> Rect {
        let r = Rect::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        );
        if r.is_empty() { Rect::default() } else { r }
    }
    pub fn union(&self, other: &Rect) -> Rect {
        if self.is_empty() {
            return *other;
        }
        if other.is_empty() {
            return *self;
        }
        Rect::new(
            self.left.min(other.left),
            self.top.min(other.top),
            self.right.max(other.right),
            self.bottom.max(other.bottom),
        )
    }
}

// ---------------------------------------------------------------------------
// Colors
// ---------------------------------------------------------------------------

/// A color (`TColor`).  Either an explicit RGB value or a *system color*
/// that the widgetset resolves at paint time (`clBtnFace`, `clWindow`, ...).
///
/// Delphi packs system colors into the high byte of a 32-bit integer; here
/// they are a proper enum variant so that a match can be exhaustive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Color {
    Rgb(u8, u8, u8),
    System(SystemColor),
}

ccl_enum! {
    /// Colors whose actual value depends on the platform theme (or on
    /// the active style, `ccl::styles`): every `clXxx` system color of
    /// Delphi and Lazarus.
    pub enum SystemColor {
        Default => "clDefault",
        None => "clNone",
        BtnFace => "clBtnFace",
        BtnText => "clBtnText",
        BtnShadow => "clBtnShadow",
        BtnHighlight => "clBtnHighlight",
        Window => "clWindow",
        WindowText => "clWindowText",
        Highlight => "clHighlight",
        HighlightText => "clHighlightText",
        GrayText => "clGrayText",
        InfoBk => "clInfoBk",
        InfoText => "clInfoText",
        Form => "clForm",
        Menu => "clMenu",
        MenuText => "clMenuText",
        ScrollBar => "clScrollBar",
        Background => "clBackground",
        ActiveCaption => "clActiveCaption",
        InactiveCaption => "clInactiveCaption",
        WindowFrame => "clWindowFrame",
        CaptionText => "clCaptionText",
        ActiveBorder => "clActiveBorder",
        InactiveBorder => "clInactiveBorder",
        AppWorkSpace => "clAppWorkSpace",
        InactiveCaptionText => "clInactiveCaptionText",
        DkShadow3D => "cl3DDkShadow",
        Light3D => "cl3DLight",
        HotLight => "clHotLight",
        GradientActiveCaption => "clGradientActiveCaption",
        GradientInactiveCaption => "clGradientInactiveCaption",
        MenuHighlight => "clMenuHighlight",
        MenuBar => "clMenuBar",
        /// The desktop's accent color (Windows' accent, the GTK theme's
        /// selection color; `clHighlight` in high contrast mode).
        Accent => "clAccent",
    }
}

impl SystemColor {
    /// The number of system colors (the size of a style's palette).
    pub const COUNT: usize = 34;

    /// Per color, in declaration order: the `.rfm` integer index
    /// (`$80000000 or index`; 255: none), the `GetSysColor` index and the
    /// light default as `0xRRGGBB`.
    const TABLE: [(u8, u8, u32); SystemColor::COUNT] = [
        (255, 15, 0x000000), // Default (GetSysColor: the face color)
        (255, 15, 0x000000), // None
        (15, 15, 0xF0F0F0),
        (18, 18, 0x000000),
        (16, 16, 0xA0A0A0),
        (20, 20, 0xFFFFFF),
        (5, 5, 0xFFFFFF),
        (8, 8, 0x000000),
        (13, 13, 0x0078D7),
        (14, 14, 0xFFFFFF),
        (17, 17, 0x6D6D6D),
        (24, 24, 0xFFFFE1),
        (23, 23, 0x000000),
        (33, 15, 0xF0F0F0), // Form: LCL's own index, the face color
        (4, 4, 0xF0F0F0),
        (7, 7, 0x000000),
        (0, 0, 0xC8C8C8),
        (1, 1, 0x000000),
        (2, 2, 0x99B4D1),
        (3, 3, 0xBFCDDB),
        (6, 6, 0x646464),
        (9, 9, 0x000000),
        (10, 10, 0xB4B4B4),
        (11, 11, 0xF4F7FC),
        (12, 12, 0xABABAB),
        (19, 19, 0x434E54),
        (21, 21, 0x696969),
        (22, 22, 0xE3E3E3),
        (26, 26, 0x0066CC),
        (27, 27, 0xB9D1EA),
        (28, 28, 0xD7E4F2),
        (29, 29, 0x3399FF),
        (30, 30, 0xF0F0F0),
        (255, 13, 0x0078D4), // Accent: no .rfm integer; GetSysColor: the highlight
    ];

    /// The Windows `COLOR_xxx` index `GetSysColor` takes for it.
    pub fn sys_index(self) -> i32 {
        i32::from(Self::TABLE[self as usize].1)
    }

    /// The light default (Windows' standard palette) as `0xRRGGBB`.
    pub fn default_rgb(self) -> u32 {
        Self::TABLE[self as usize].2
    }

    /// The color as the active style paints it, else the light default,
    /// as `0xRRGGBB`.
    #[inline(never)]
    pub fn rgb(self) -> u32 {
        crate::styles::sys_rgb(self).unwrap_or_else(|| {
            if self == SystemColor::Accent {
                accent_rgb()
            } else {
                self.default_rgb()
            }
        })
    }
}

thread_local! {
    /// The desktop's accent color as `0x01RRGGBB` (0: not known yet), per
    /// UI thread like the style's palette.
    static ACCENT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// The desktop's accent color as `0xRRGGBB` (`clAccent` when no style
/// sets it): what the widgetset reported ([`set_accent_rgb`]), else the
/// system's (Windows), else Windows' default blue.
pub fn accent_rgb() -> u32 {
    let v = ACCENT.with(std::cell::Cell::get);
    if v != 0 {
        return v & 0x00FF_FFFF;
    }
    #[cfg(windows)]
    let v = crate::widgetsets::win32::theme::accent_color().map_or(0, |c| {
        let (r, g, b) = c.to_rgb_default();
        0x0100_0000 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
    });
    let v = if v == 0 {
        0x0100_0000 | SystemColor::Accent.default_rgb()
    } else {
        v
    };
    ACCENT.with(|a| a.set(v));
    v & 0x00FF_FFFF
}

/// Sets (`Some(0xRRGGBB)`) or forgets (`None`: asks the system again) the
/// accent color `clAccent` resolves to; widgetsets call it when the
/// desktop's accent changes.
pub fn set_accent_rgb(v: Option<u32>) {
    ACCENT.with(|a| a.set(v.map_or(0, |v| 0x0100_0000 | (v & 0x00FF_FFFF))));
}

impl SystemColor {}

impl Color {
    pub const BLACK: Color = Color::Rgb(0, 0, 0);
    pub const WHITE: Color = Color::Rgb(255, 255, 255);
    pub const RED: Color = Color::Rgb(255, 0, 0);
    pub const GREEN: Color = Color::Rgb(0, 128, 0);
    pub const LIME: Color = Color::Rgb(0, 255, 0);
    pub const BLUE: Color = Color::Rgb(0, 0, 255);
    pub const YELLOW: Color = Color::Rgb(255, 255, 0);
    pub const GRAY: Color = Color::Rgb(128, 128, 128);
    pub const SILVER: Color = Color::Rgb(192, 192, 192);
    pub const NAVY: Color = Color::Rgb(0, 0, 128);
    pub const MAROON: Color = Color::Rgb(128, 0, 0);
    pub const OLIVE: Color = Color::Rgb(128, 128, 0);
    pub const PURPLE: Color = Color::Rgb(128, 0, 128);
    pub const TEAL: Color = Color::Rgb(0, 128, 128);
    pub const FUCHSIA: Color = Color::Rgb(255, 0, 255);
    pub const AQUA: Color = Color::Rgb(0, 255, 255);
    pub const MONEY_GREEN: Color = Color::Rgb(192, 220, 192);
    pub const SKY_BLUE: Color = Color::Rgb(166, 202, 240);
    pub const CREAM: Color = Color::Rgb(255, 251, 240);
    pub const MED_GRAY: Color = Color::Rgb(160, 160, 164);
    pub const DEFAULT: Color = Color::System(SystemColor::Default);
    pub const NONE: Color = Color::System(SystemColor::None);
    pub const BTN_FACE: Color = Color::System(SystemColor::BtnFace);
    pub const BTN_TEXT: Color = Color::System(SystemColor::BtnText);
    pub const WINDOW: Color = Color::System(SystemColor::Window);
    pub const WINDOW_TEXT: Color = Color::System(SystemColor::WindowText);
    pub const HIGHLIGHT: Color = Color::System(SystemColor::Highlight);
    pub const HIGHLIGHT_TEXT: Color = Color::System(SystemColor::HighlightText);
    pub const GRAY_TEXT: Color = Color::System(SystemColor::GrayText);
    pub const FORM: Color = Color::System(SystemColor::Form);
    /// `clAccent`: the desktop's accent color.
    pub const ACCENT: Color = Color::System(SystemColor::Accent);

    /// Resolves a system color to RGB: the active style's color
    /// (`ccl::styles`), else a default (Windows' light) palette.  Widgetsets
    /// use the platform theme for unstyled system colors instead.
    pub fn to_rgb_default(self) -> (u8, u8, u8) {
        match self {
            Color::Rgb(r, g, b) => (r, g, b),
            Color::System(s) => {
                let v = s.rgb();
                ((v >> 16) as u8, (v >> 8) as u8, v as u8)
            }
        }
    }

    /// LCL's named RGB colors (`Graphics.pp`); aliases come after the name
    /// that is written.
    const NAMED: [(&'static str, Color); 22] = [
        ("clBlack", Color::BLACK),
        ("clMaroon", Color::MAROON),
        ("clGreen", Color::GREEN),
        ("clOlive", Color::OLIVE),
        ("clNavy", Color::NAVY),
        ("clPurple", Color::PURPLE),
        ("clTeal", Color::TEAL),
        ("clGray", Color::GRAY),
        ("clSilver", Color::SILVER),
        ("clRed", Color::RED),
        ("clLime", Color::LIME),
        ("clYellow", Color::YELLOW),
        ("clBlue", Color::BLUE),
        ("clFuchsia", Color::FUCHSIA),
        ("clAqua", Color::AQUA),
        ("clWhite", Color::WHITE),
        ("clMoneyGreen", Color::MONEY_GREEN),
        ("clSkyBlue", Color::SKY_BLUE),
        ("clCream", Color::CREAM),
        ("clMedGray", Color::MED_GRAY),
        ("clLtGray", Color::SILVER),
        ("clDkGray", Color::GRAY),
    ];

    /// `clDefault` and `clNone` as integers.
    const CL_DEFAULT: u32 = 0x2000_0000;
    const CL_NONE: u32 = 0x1FFF_FFFF;
    /// `SYS_COLOR_BASE`: system colors are `$80000000 or COLOR_xxx`.
    const SYS_COLOR_BASE: u32 = 0x8000_0000;
    /// The textual form used in `.rfm` files: `clRed`-style names for the
    /// well-known constants, `$00BBGGRR` otherwise.
    pub fn to_rfm(self) -> String {
        match self {
            Color::System(s) => s.ident().to_string(),
            Color::Rgb(r, g, b) => match Self::NAMED.iter().find(|(_, c)| *c == self) {
                Some((n, _)) => n.to_string(),
                None => format!("${:02X}{:02X}{:02X}{:02X}", 0, b, g, r),
            },
        }
    }

    /// Reads a color name, `$00BBGGRR` or a (possibly negative) integer;
    /// the integer forms of `clDefault`, `clNone` and the system colors
    /// (`$8000000F` = `clBtnFace`) are understood.
    pub fn from_rfm(s: &str) -> Option<Color> {
        // Through an opaque function pointer: a loop, not 33 inlined and
        // unrolled comparisons.
        let ident = std::hint::black_box(
            <SystemColor as EnumValue>::ident as fn(SystemColor) -> &'static str,
        );
        if let Some(sys) = SystemColor::ALL
            .iter()
            .copied()
            .find(|v| ident(*v).eq_ignore_ascii_case(s))
        {
            return Some(Color::System(sys));
        }
        if let Some((_, c)) = Self::NAMED.iter().find(|(n, _)| n.eq_ignore_ascii_case(s)) {
            return Some(*c);
        }
        let v = match s.strip_prefix('$') {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => {
                let v: i64 = s.parse().ok()?;
                if v < i32::MIN as i64 || v > u32::MAX as i64 {
                    return None;
                }
                v as u32
            }
        };
        Self::from_int(v)
    }

    /// A `TColor` integer.
    pub fn from_int(v: u32) -> Option<Color> {
        match v {
            Self::CL_DEFAULT => Some(Color::DEFAULT),
            Self::CL_NONE => Some(Color::NONE),
            _ if v & Self::SYS_COLOR_BASE != 0 => {
                let index = v & !Self::SYS_COLOR_BASE;
                let i = SystemColor::TABLE
                    .iter()
                    .position(|(rfm, _, _)| u32::from(*rfm) == index && *rfm != 255)?;
                SystemColor::from_ord(i).map(Color::System)
            }
            // The high byte of `$02BBGGRR` (palette-relative) is ignored.
            _ => Some(Color::Rgb(
                (v & 0xff) as u8,
                ((v >> 8) & 0xff) as u8,
                ((v >> 16) & 0xff) as u8,
            )),
        }
    }
}

impl Default for Color {
    fn default() -> Self {
        Color::DEFAULT
    }
}

// ---------------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------------

ccl_enum! {
    pub enum FontStyle {
        Bold => "fsBold",
        Italic => "fsItalic",
        Underline => "fsUnderline",
        StrikeOut => "fsStrikeOut",
    }
}

/// `TFont`.  A plain value type: Delphi's `TFont` is a reference-counted
/// handle wrapper because of GDI; here the widgetset caches native fonts by
/// value, so `Font` can simply be `Clone`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Font {
    pub name: String,
    /// Point size; 0 means "platform default".
    pub size: i32,
    pub color: Color,
    pub style: EnumSet<FontStyle>,
}

impl Default for Font {
    fn default() -> Self {
        Font {
            name: "default".into(),
            size: 0,
            color: Color::DEFAULT,
            style: EnumSet::empty(),
        }
    }
}

impl Font {
    pub fn with_style(mut self, s: FontStyle) -> Self {
        self.style.include(s);
        self
    }
    pub fn is_default(&self) -> bool {
        *self == Font::default()
    }
}

// ---------------------------------------------------------------------------
// Enumeration support
// ---------------------------------------------------------------------------

/// An enumeration that the reflection layer can name.
pub trait EnumValue: Copy + Eq + 'static {
    /// All variants in declaration order.
    const ALL: &'static [Self];
    /// The `.rfm` identifier of this variant (e.g. `alClient`).
    fn ident(self) -> &'static str;
    /// Ordinal position (used for bit sets).
    fn ord(self) -> usize {
        Self::ALL.iter().position(|v| *v == self).unwrap_or(0)
    }
    fn from_ident(s: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|v| v.ident().eq_ignore_ascii_case(s))
    }
    fn from_ord(i: usize) -> Option<Self> {
        Self::ALL.get(i).copied()
    }
}

/// A `set of E` over an [`EnumValue`] with at most 64 variants.
pub struct EnumSet<E: EnumValue> {
    bits: u64,
    _m: PhantomData<E>,
}

impl<E: EnumValue> Clone for EnumSet<E> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<E: EnumValue> Copy for EnumSet<E> {}
impl<E: EnumValue> PartialEq for EnumSet<E> {
    fn eq(&self, o: &Self) -> bool {
        self.bits == o.bits
    }
}
impl<E: EnumValue> Eq for EnumSet<E> {}
impl<E: EnumValue> std::hash::Hash for EnumSet<E> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.bits.hash(state);
    }
}
impl<E: EnumValue> Default for EnumSet<E> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<E: EnumValue> EnumSet<E> {
    /// CCLCORE-19: a set over more than 64 variants does not compile.
    const CHECK: () = assert!(E::ALL.len() <= 64, "EnumSet holds at most 64 variants");

    /// The bit of `v`; zero for an ordinal a 64-bit set cannot hold.
    fn bit(v: E) -> u64 {
        1u64.checked_shl(v.ord() as u32).unwrap_or(0)
    }

    pub const fn empty() -> Self {
        let () = Self::CHECK;
        EnumSet {
            bits: 0,
            _m: PhantomData,
        }
    }
    pub fn all() -> Self {
        let mut s = Self::empty();
        for v in E::ALL {
            s.include(*v);
        }
        s
    }
    pub fn of(items: &[E]) -> Self {
        let mut s = Self::empty();
        for v in items {
            s.include(*v);
        }
        s
    }
    pub fn include(&mut self, v: E) {
        self.bits |= Self::bit(v);
    }
    pub fn exclude(&mut self, v: E) {
        self.bits &= !Self::bit(v);
    }
    pub fn with(mut self, v: E) -> Self {
        self.include(v);
        self
    }
    pub fn without(mut self, v: E) -> Self {
        self.exclude(v);
        self
    }
    pub fn contains(&self, v: E) -> bool {
        self.bits & Self::bit(v) != 0
    }
    pub fn is_empty(&self) -> bool {
        self.bits == 0
    }
    pub fn iter(&self) -> impl Iterator<Item = E> + '_ {
        E::ALL.iter().copied().filter(move |v| self.contains(*v))
    }
    pub fn idents(&self) -> Vec<String> {
        self.iter().map(|v| v.ident().to_string()).collect()
    }
    pub fn from_idents<'a, I: IntoIterator<Item = &'a str>>(names: I) -> Option<Self> {
        let mut s = Self::empty();
        for n in names {
            s.include(E::from_ident(n)?);
        }
        Some(s)
    }
}

impl<E: EnumValue> fmt::Debug for EnumSet<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}]", self.idents().join(", "))
    }
}

// ---------------------------------------------------------------------------
// Control-related enumerations
// ---------------------------------------------------------------------------

ccl_enum! {
    /// `TAlign`.
    pub enum Align {
        None => "alNone",
        Top => "alTop",
        Bottom => "alBottom",
        Left => "alLeft",
        Right => "alRight",
        Client => "alClient",
        Custom => "alCustom",
    }
}

ccl_enum! {
    /// `TAnchorKind`.
    pub enum AnchorKind {
        Top => "akTop",
        Left => "akLeft",
        Right => "akRight",
        Bottom => "akBottom",
    }
}
pub type Anchors = EnumSet<AnchorKind>;

impl AnchorKind {
    pub fn opposite(self) -> AnchorKind {
        match self {
            AnchorKind::Top => AnchorKind::Bottom,
            AnchorKind::Bottom => AnchorKind::Top,
            AnchorKind::Left => AnchorKind::Right,
            AnchorKind::Right => AnchorKind::Left,
        }
    }
    pub fn is_horizontal(self) -> bool {
        matches!(self, AnchorKind::Left | AnchorKind::Right)
    }
}

ccl_enum! {
    /// `TAnchorSideReference`: which side of the sibling an [`AnchorKind`] is
    /// glued to.
    pub enum AnchorSideReference {
        Top => "asrTop",
        Bottom => "asrBottom",
        Center => "asrCenter",
    }
}

ccl_enum! {
    pub enum Alignment {
        LeftJustify => "taLeftJustify",
        RightJustify => "taRightJustify",
        Center => "taCenter",
    }
}

ccl_enum! {
    pub enum TextLayout {
        Top => "tlTop",
        Center => "tlCenter",
        Bottom => "tlBottom",
    }
}

ccl_enum! {
    pub enum BorderStyle {
        None => "bsNone",
        Single => "bsSingle",
    }
}

ccl_enum! {
    pub enum BevelKind {
        None => "bvNone",
        Lowered => "bvLowered",
        Raised => "bvRaised",
        Space => "bvSpace",
    }
}

ccl_enum! {
    pub enum FormBorderStyle {
        None => "bsNone",
        Single => "bsSingle",
        Sizeable => "bsSizeable",
        Dialog => "bsDialog",
        ToolWindow => "bsToolWindow",
        SizeToolWin => "bsSizeToolWin",
    }
}

ccl_enum! {
    /// `FormStyle`: an ordinary form, the frame of an MDI application
    /// (its client area holds the child forms), one of those children, or
    /// a form that stays above the others.
    pub enum FormStyle {
        Normal => "fsNormal",
        MDIForm => "fsMDIForm",
        MDIChild => "fsMDIChild",
        StayOnTop => "fsStayOnTop",
    }
}

ccl_enum! {
    pub enum WindowState {
        Normal => "wsNormal",
        Minimized => "wsMinimized",
        Maximized => "wsMaximized",
        FullScreen => "wsFullScreen",
    }
}

ccl_enum! {
    pub enum Position {
        Designed => "poDesigned",
        Default => "poDefault",
        DefaultPosOnly => "poDefaultPosOnly",
        DefaultSizeOnly => "poDefaultSizeOnly",
        ScreenCenter => "poScreenCenter",
        DesktopCenter => "poDesktopCenter",
        MainFormCenter => "poMainFormCenter",
        OwnerFormCenter => "poOwnerFormCenter",
    }
}

ccl_enum! {
    /// `TModalResult`.  Delphi uses plain integers; an enum is exhaustive.
    pub enum ModalResult {
        None => "mrNone",
        Ok => "mrOk",
        Cancel => "mrCancel",
        Abort => "mrAbort",
        Retry => "mrRetry",
        Ignore => "mrIgnore",
        Yes => "mrYes",
        No => "mrNo",
        All => "mrAll",
        NoToAll => "mrNoToAll",
        YesToAll => "mrYesToAll",
        Close => "mrClose",
    }
}

ccl_enum! {
    /// `TCloseAction`.
    pub enum CloseAction {
        None => "caNone",
        Hide => "caHide",
        Free => "caFree",
        Minimize => "caMinimize",
    }
}

ccl_enum! {
    pub enum MouseButton {
        Left => "mbLeft",
        Right => "mbRight",
        Middle => "mbMiddle",
        Extra1 => "mbExtra1",
        Extra2 => "mbExtra2",
    }
}

ccl_enum! {
    pub enum ShiftKey {
        Shift => "ssShift",
        Alt => "ssAlt",
        Ctrl => "ssCtrl",
        Left => "ssLeft",
        Right => "ssRight",
        Middle => "ssMiddle",
        Double => "ssDouble",
        Meta => "ssMeta",
    }
}
pub type ShiftState = EnumSet<ShiftKey>;

ccl_enum! {
    /// `TChildControlResizeStyle`.
    pub enum ChildControlResizeStyle {
        Anchor => "crsAnchorAligning",
        Scale => "crsScaleChildsToParent",
        Homogenous => "crsHomogenousChildResize",
        SameSize => "crsSameSize",
    }
}

ccl_enum! {
    /// `TControlChildrenLayout`.
    pub enum ControlChildrenLayout {
        None => "cclNone",
        LeftToRightThenTopToBottom => "cclLeftToRightThenTopToBottom",
        TopToBottomThenLeftToRight => "cclTopToBottomThenLeftToRight",
    }
}

ccl_enum! {
    pub enum Cursor {
        Default => "crDefault",
        Arrow => "crArrow",
        Cross => "crCross",
        IBeam => "crIBeam",
        HourGlass => "crHourGlass",
        HandPoint => "crHandPoint",
        No => "crNo",
        SizeAll => "crSizeAll",
        SizeNESW => "crSizeNESW",
        SizeNS => "crSizeNS",
        SizeNWSE => "crSizeNWSE",
        SizeWE => "crSizeWE",
        HSplit => "crHSplit",
        VSplit => "crVSplit",
        Drag => "crDrag",
        // Package F: more shapes, and slots for cursors made from an image
        // (`App::set_cursor_image`).
        NoDrop => "crNoDrop",
        MultiDrag => "crMultiDrag",
        AppStart => "crAppStart",
        Help => "crHelp",
        UpArrow => "crUpArrow",
        SqlWait => "crSQLWait",
        Custom1 => "crCustom1",
        Custom2 => "crCustom2",
        Custom3 => "crCustom3",
        Custom4 => "crCustom4",
    }

}

ccl_enum! {
    pub enum MsgDlgType {
        Warning => "mtWarning",
        Error => "mtError",
        Information => "mtInformation",
        Confirmation => "mtConfirmation",
        Custom => "mtCustom",
    }
}

ccl_enum! {
    pub enum MsgDlgBtn {
        Yes => "mbYes",
        No => "mbNo",
        Ok => "mbOK",
        Cancel => "mbCancel",
        Abort => "mbAbort",
        Retry => "mbRetry",
        Ignore => "mbIgnore",
        All => "mbAll",
        NoToAll => "mbNoToAll",
        YesToAll => "mbYesToAll",
        Close => "mbClose",
    }
}
pub type MsgDlgButtons = EnumSet<MsgDlgBtn>;

impl MsgDlgBtn {
    pub fn modal_result(self) -> ModalResult {
        match self {
            MsgDlgBtn::Yes => ModalResult::Yes,
            MsgDlgBtn::No => ModalResult::No,
            MsgDlgBtn::Ok => ModalResult::Ok,
            MsgDlgBtn::Cancel => ModalResult::Cancel,
            MsgDlgBtn::Abort => ModalResult::Abort,
            MsgDlgBtn::Retry => ModalResult::Retry,
            MsgDlgBtn::Ignore => ModalResult::Ignore,
            MsgDlgBtn::All => ModalResult::All,
            MsgDlgBtn::NoToAll => ModalResult::NoToAll,
            MsgDlgBtn::YesToAll => ModalResult::YesToAll,
            MsgDlgBtn::Close => ModalResult::Close,
        }
    }
}

/// Virtual key codes (`VK_*`).  Only a practical subset; the type is open so
/// widgetsets can pass through anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VirtualKey(pub u16);

impl VirtualKey {
    pub const BACK: VirtualKey = VirtualKey(0x08);
    pub const TAB: VirtualKey = VirtualKey(0x09);
    pub const RETURN: VirtualKey = VirtualKey(0x0D);
    pub const SHIFT: VirtualKey = VirtualKey(0x10);
    pub const CONTROL: VirtualKey = VirtualKey(0x11);
    pub const ESCAPE: VirtualKey = VirtualKey(0x1B);
    pub const SPACE: VirtualKey = VirtualKey(0x20);
    pub const PRIOR: VirtualKey = VirtualKey(0x21);
    pub const NEXT: VirtualKey = VirtualKey(0x22);
    pub const END: VirtualKey = VirtualKey(0x23);
    pub const HOME: VirtualKey = VirtualKey(0x24);
    pub const LEFT: VirtualKey = VirtualKey(0x25);
    pub const UP: VirtualKey = VirtualKey(0x26);
    pub const RIGHT: VirtualKey = VirtualKey(0x27);
    pub const DOWN: VirtualKey = VirtualKey(0x28);
    pub const INSERT: VirtualKey = VirtualKey(0x2D);
    pub const DELETE: VirtualKey = VirtualKey(0x2E);
    pub const F1: VirtualKey = VirtualKey(0x70);
    pub const OEM_1: VirtualKey = VirtualKey(0xBA);
    pub const OEM_PLUS: VirtualKey = VirtualKey(0xBB);
    pub const OEM_COMMA: VirtualKey = VirtualKey(0xBC);
    pub const OEM_MINUS: VirtualKey = VirtualKey(0xBD);
    pub const OEM_PERIOD: VirtualKey = VirtualKey(0xBE);
    pub const OEM_2: VirtualKey = VirtualKey(0xBF);
    pub const OEM_3: VirtualKey = VirtualKey(0xC0);
    pub const OEM_4: VirtualKey = VirtualKey(0xDB);
    pub const OEM_5: VirtualKey = VirtualKey(0xDC);
    pub const OEM_6: VirtualKey = VirtualKey(0xDD);
    pub const OEM_7: VirtualKey = VirtualKey(0xDE);

    /// Punctuation keys of a US layout and their `VK_OEM_*` codes (the
    /// first entry for a code is the one displayed).
    const OEM_CHARS: [(char, VirtualKey); 12] = [
        (';', VirtualKey::OEM_1),
        ('+', VirtualKey::OEM_PLUS),
        ('=', VirtualKey::OEM_PLUS),
        (',', VirtualKey::OEM_COMMA),
        ('-', VirtualKey::OEM_MINUS),
        ('.', VirtualKey::OEM_PERIOD),
        ('/', VirtualKey::OEM_2),
        ('`', VirtualKey::OEM_3),
        ('[', VirtualKey::OEM_4),
        ('\\', VirtualKey::OEM_5),
        (']', VirtualKey::OEM_6),
        ('\'', VirtualKey::OEM_7),
    ];

    /// The key that types `c`: letters and digits are their own codes,
    /// punctuation maps to `VK_OEM_*` (so `'.'` is not `VK_DELETE`).
    pub fn from_char(c: char) -> VirtualKey {
        if let Some((_, k)) = Self::OEM_CHARS.iter().find(|(ch, _)| *ch == c) {
            return *k;
        }
        VirtualKey(c.to_ascii_uppercase() as u16)
    }

    /// The character printed on the key, for display (`VK_OEM_PERIOD` is `.`).
    pub fn to_char(self) -> Option<char> {
        if let Some((c, _)) = Self::OEM_CHARS.iter().find(|(_, k)| *k == self) {
            return Some(*c);
        }
        match self.0 {
            0x30..=0x39 | 0x41..=0x5A => char::from_u32(self.0 as u32),
            _ => None,
        }
    }
}

/// `TShortCut`: a key plus modifiers, or a chord of two such strokes
/// (`Ctrl+K Ctrl+C`: the first, then the second).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ShortCut {
    pub key: Option<VirtualKey>,
    pub shift: ShiftState,
    /// A chord's second stroke.
    pub then: Option<(VirtualKey, ShiftState)>,
}

impl ShortCut {
    pub fn new(key: VirtualKey, shift: ShiftState) -> Self {
        ShortCut {
            key: Some(key),
            shift,
            then: None,
        }
    }
    pub fn none() -> Self {
        ShortCut::default()
    }
    /// The chord `first` then `second` (their own second strokes are
    /// ignored).
    pub fn chord(first: ShortCut, second: ShortCut) -> Self {
        ShortCut {
            key: first.key,
            shift: first.shift,
            then: second.key.map(|k| (k, second.shift)),
        }
    }
    /// A chord of two strokes.
    pub fn is_chord(&self) -> bool {
        self.key.is_some() && self.then.is_some()
    }
    /// The first stroke alone.
    pub fn first(&self) -> ShortCut {
        ShortCut {
            then: None,
            ..*self
        }
    }
    /// A chord's second stroke.
    pub fn second(&self) -> Option<ShortCut> {
        self.then.map(|(k, s)| ShortCut::new(k, s))
    }
    /// Parses `Ctrl+S`, `Shift+F1`, `Esc`, `Ctrl++`, `Ctrl+.`, ...  An
    /// empty string is no shortcut; modifiers without a key are invalid.
    /// Two strokes separated by a blank (or `, `) are a chord: `Ctrl+K
    /// Ctrl+C`, `Ctrl+K, Ctrl+C`, `Ctrl+Alt+M 1`.
    pub fn parse(s: &str) -> Option<ShortCut> {
        let parts: Vec<&str> = s.split_whitespace().collect();
        if let [a, b] = parts[..] {
            let a = if a.len() > 1 && a.ends_with(',') && !a.ends_with("+,") {
                &a[..a.len() - 1]
            } else {
                a
            };
            if let (Some(x), Some(y)) = (Self::parse_stroke(a), Self::parse_stroke(b))
                && x.key.is_some()
                && y.key.is_some()
            {
                return Some(ShortCut::chord(x, y));
            }
        }
        Self::parse_stroke(s)
    }

    fn parse_stroke(s: &str) -> Option<ShortCut> {
        let mut rest = s.trim();
        if rest.is_empty() {
            return Some(ShortCut::none());
        }
        let mut shift = ShiftState::empty();
        // Leading `Modifier+` prefixes; what remains is the key name, which
        // may itself be `+`.
        while let Some(plus) = rest.find('+').filter(|p| *p > 0) {
            // `Num+` is a key, not a modifier.
            if numpad_key(rest.trim()).is_some() {
                break;
            }
            let m = match rest[..plus].trim().to_ascii_lowercase().as_str() {
                "ctrl" => ShiftKey::Ctrl,
                "shift" => ShiftKey::Shift,
                "alt" => ShiftKey::Alt,
                "meta" | "cmd" => ShiftKey::Meta,
                _ => return None,
            };
            shift.include(m);
            rest = rest[plus + 1..].trim_start();
        }
        let p = rest.trim_end();
        let key = match p.to_ascii_lowercase().as_str() {
            "" | "ctrl" | "shift" | "alt" | "meta" | "cmd" => return None,
            "esc" | "escape" => VirtualKey::ESCAPE,
            "enter" | "return" => VirtualKey::RETURN,
            "tab" => VirtualKey::TAB,
            "space" => VirtualKey::SPACE,
            "bksp" | "backspace" | "back" => VirtualKey::BACK,
            "ins" | "insert" => VirtualKey::INSERT,
            "del" | "delete" => VirtualKey::DELETE,
            "home" => VirtualKey::HOME,
            "end" => VirtualKey::END,
            "pgup" | "pageup" | "prior" => VirtualKey::PRIOR,
            "pgdn" | "pagedown" | "next" => VirtualKey::NEXT,
            "up" => VirtualKey::UP,
            "down" => VirtualKey::DOWN,
            "left" => VirtualKey::LEFT,
            "right" => VirtualKey::RIGHT,
            other if numpad_key(other).is_some() => numpad_key(other).unwrap(),
            other => {
                let f = other
                    .strip_prefix('f')
                    .and_then(|n| n.parse::<u16>().ok())
                    .filter(|n| (1..=24).contains(n));
                if let Some(n) = f {
                    VirtualKey(VirtualKey::F1.0 + n - 1)
                } else if let Some(n) = other
                    .strip_prefix('#')
                    .filter(|n| !n.is_empty())
                    .and_then(|n| n.parse::<u16>().ok())
                {
                    // Keys without a name are displayed as `#code`.
                    VirtualKey(n)
                } else {
                    let mut chars = p.chars();
                    match (chars.next(), chars.next()) {
                        (Some(c), None)
                            if c.is_ascii_alphanumeric()
                                || VirtualKey::OEM_CHARS.iter().any(|(k, _)| *k == c) =>
                        {
                            VirtualKey::from_char(c)
                        }
                        _ => return None,
                    }
                }
            }
        };
        Some(ShortCut::new(key, shift))
    }

    /// A Lazarus/Delphi integer `TShortCut`: the virtual key in the low byte,
    /// `scShift` = `$2000`, `scCtrl` = `$4000`, `scAlt` = `$8000`
    /// (`scMeta` = `$1000`).  0 is no shortcut.
    pub fn from_int(v: i64) -> Option<ShortCut> {
        if !(0..=0xFFFF).contains(&v) {
            return None;
        }
        let v = v as u16;
        if v == 0 {
            return Some(ShortCut::none());
        }
        let key = v & 0xFF;
        if key == 0 {
            return None;
        }
        let mut shift = ShiftState::empty();
        for (bit, k) in Self::INT_BITS {
            if v & bit != 0 {
                shift.include(k);
            }
        }
        Some(ShortCut::new(VirtualKey(key), shift))
    }

    /// The integer form read by [`ShortCut::from_int`] (a chord's first
    /// stroke: the integer has no room for the second).
    pub fn to_int(&self) -> i64 {
        let Some(k) = self.key else { return 0 };
        let mut v = k.0 & 0xFF;
        for (bit, s) in Self::INT_BITS {
            if self.shift.contains(s) {
                v |= bit;
            }
        }
        v as i64
    }

    const INT_BITS: [(u16, ShiftKey); 4] = [
        (0x1000, ShiftKey::Meta),
        (0x2000, ShiftKey::Shift),
        (0x4000, ShiftKey::Ctrl),
        (0x8000, ShiftKey::Alt),
    ];

    /// Whether one stroke is this (single-stroke) shortcut; a chord never
    /// matches a single stroke.
    pub fn matches(&self, key: VirtualKey, shift: ShiftState) -> bool {
        self.then.is_none() && self.stroke_matches(key, shift)
    }

    /// Whether the stroke is a chord's first.
    pub fn starts_chord(&self, key: VirtualKey, shift: ShiftState) -> bool {
        self.then.is_some() && self.stroke_matches(key, shift)
    }

    /// Whether `first` then the stroke is this chord.
    pub fn matches_chord(&self, first: ShortCut, key: VirtualKey, shift: ShiftState) -> bool {
        let Some((k2, s2)) = self.then else {
            return false;
        };
        first
            .key
            .is_some_and(|k| self.stroke_matches(k, first.shift))
            && ShortCut::new(k2, s2).stroke_matches(key, shift)
    }

    fn stroke_matches(&self, key: VirtualKey, shift: ShiftState) -> bool {
        let mods = ShiftState::of(&[
            ShiftKey::Ctrl,
            ShiftKey::Shift,
            ShiftKey::Alt,
            ShiftKey::Meta,
        ]);
        let want = ShiftState {
            bits: self.shift.bits & mods.bits,
            _m: PhantomData,
        };
        let have = ShiftState {
            bits: shift.bits & mods.bits,
            _m: PhantomData,
        };
        self.key == Some(key) && want == have
    }
}

/// The number pad's keys, `VK_NUMPAD0` (0x60) to `VK_DIVIDE` (0x6F;
/// 0x6C, the separator, has no name).
const NUMPAD_NAMES: [&str; 16] = [
    "Num0", "Num1", "Num2", "Num3", "Num4", "Num5", "Num6", "Num7", "Num8", "Num9", "Num*", "Num+",
    "", "Num-", "Num.", "Num/",
];

/// The number pad key named `name` (`Num+`, `num0`).
fn numpad_key(name: &str) -> Option<VirtualKey> {
    NUMPAD_NAMES
        .iter()
        .position(|n| !n.is_empty() && n.eq_ignore_ascii_case(name))
        .map(|i| VirtualKey(0x60 + i as u16))
}

impl fmt::Display for ShortCut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(key) = self.key else { return Ok(()) };
        if let Some(second) = self.second() {
            return write!(f, "{} {second}", self.first());
        }
        let mut parts: Vec<String> = Vec::new();
        if self.shift.contains(ShiftKey::Ctrl) {
            parts.push("Ctrl".into());
        }
        if self.shift.contains(ShiftKey::Shift) {
            parts.push("Shift".into());
        }
        if self.shift.contains(ShiftKey::Alt) {
            parts.push("Alt".into());
        }
        if self.shift.contains(ShiftKey::Meta) {
            parts.push("Meta".into());
        }
        let k = match key {
            VirtualKey::ESCAPE => "Esc".to_string(),
            VirtualKey::RETURN => "Enter".to_string(),
            VirtualKey::TAB => "Tab".to_string(),
            VirtualKey::SPACE => "Space".to_string(),
            VirtualKey::BACK => "BkSp".to_string(),
            VirtualKey::INSERT => "Ins".to_string(),
            VirtualKey::DELETE => "Del".to_string(),
            VirtualKey::PRIOR => "PgUp".to_string(),
            VirtualKey::NEXT => "PgDn".to_string(),
            VirtualKey::HOME => "Home".to_string(),
            VirtualKey::END => "End".to_string(),
            VirtualKey::UP => "Up".to_string(),
            VirtualKey::DOWN => "Down".to_string(),
            VirtualKey::LEFT => "Left".to_string(),
            VirtualKey::RIGHT => "Right".to_string(),
            VirtualKey(n @ 0x60..=0x6F) if n != 0x6C => {
                NUMPAD_NAMES[(n - 0x60) as usize].to_string()
            }
            VirtualKey(n) if (VirtualKey::F1.0..VirtualKey::F1.0 + 24).contains(&n) => {
                format!("F{}", n - VirtualKey::F1.0 + 1)
            }
            VirtualKey(n) => key
                .to_char()
                .map_or_else(|| format!("#{n}"), |c| c.to_string()),
        };
        parts.push(k);
        f.write_str(&parts.join("+"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enum_sets() {
        let mut a = Anchors::of(&[AnchorKind::Left, AnchorKind::Top]);
        assert!(a.contains(AnchorKind::Left));
        assert!(!a.contains(AnchorKind::Right));
        a.include(AnchorKind::Right);
        assert_eq!(a.idents(), vec!["akTop", "akLeft", "akRight"]);
        assert_eq!(
            Anchors::from_idents(["akLeft", "akBottom"]).unwrap(),
            Anchors::of(&[AnchorKind::Bottom, AnchorKind::Left])
        );
        assert!(Anchors::from_idents(["akNope"]).is_none());
    }

    #[test]
    fn colours_convert_to_and_from_rfm_text() {
        assert_eq!(Color::from_rfm("clRed"), Some(Color::RED));
        assert_eq!(Color::from_rfm("$00FF8000"), Some(Color::Rgb(0, 128, 255)));
        assert_eq!(Color::Rgb(0, 128, 255).to_rfm(), "$00FF8000");
        assert_eq!(
            Color::from_rfm(&Color::BTN_FACE.to_rfm()),
            Some(Color::BTN_FACE)
        );
        assert_eq!(Color::from_rfm("clTeal"), Some(Color::Rgb(0, 128, 128)));
        assert_eq!(
            Color::from_rfm("clSkyBlue"),
            Some(Color::Rgb(166, 202, 240))
        );
        assert_eq!(Color::Rgb(255, 0, 255).to_rfm(), "clFuchsia");
        assert_eq!(Color::from_rfm("$8000000F"), Some(Color::BTN_FACE));
        assert_eq!(Color::from_rfm("-2147483633"), Some(Color::BTN_FACE));
        assert_eq!(Color::from_rfm("536870912"), Some(Color::DEFAULT));
    }

    #[test]
    fn shortcuts_parse_print_and_match_modifiers() {
        let sc = ShortCut::parse("Ctrl+Shift+S").unwrap();
        assert_eq!(sc.to_string(), "Ctrl+Shift+S");
        assert!(sc.matches(
            VirtualKey::from_char('s'),
            ShiftState::of(&[ShiftKey::Ctrl, ShiftKey::Shift])
        ));
        assert!(!sc.matches(
            VirtualKey::from_char('s'),
            ShiftState::of(&[ShiftKey::Ctrl])
        ));
        assert_eq!(ShortCut::parse("F5").unwrap().to_string(), "F5");
        assert_eq!(
            ShortCut::parse("Esc").unwrap().key,
            Some(VirtualKey::ESCAPE)
        );
        assert_eq!(
            ShortCut::parse("Shift + F1").unwrap().to_string(),
            "Shift+F1"
        );
    }

    #[test]
    fn chord_shortcuts() {
        let ctrl = ShiftState::of(&[ShiftKey::Ctrl]);
        let sc = ShortCut::parse("Ctrl+K Ctrl+C").unwrap();
        assert!(sc.is_chord());
        assert_eq!(sc.to_string(), "Ctrl+K Ctrl+C");
        assert_eq!(ShortCut::parse("Ctrl+K, Ctrl+C"), Some(sc));
        assert!(
            !sc.matches(VirtualKey::from_char('k'), ctrl),
            "a chord is not its first stroke"
        );
        assert!(sc.starts_chord(VirtualKey::from_char('k'), ctrl));
        assert!(sc.matches_chord(
            ShortCut::new(VirtualKey::from_char('k'), ctrl),
            VirtualKey::from_char('c'),
            ctrl
        ));
        assert!(!sc.matches_chord(
            ShortCut::new(VirtualKey::from_char('k'), ctrl),
            VirtualKey::from_char('c'),
            ShiftState::empty()
        ));
        assert_eq!(sc.first().to_string(), "Ctrl+K");
        assert_eq!(sc.second().unwrap().to_string(), "Ctrl+C");
        assert_eq!(
            ShortCut::parse("Ctrl+Alt+M 1").unwrap().to_string(),
            "Ctrl+Alt+M 1"
        );
        assert_eq!(ShortCut::parse("Ctrl+, X").unwrap().to_string(), "Ctrl+, X");
        assert!(ShortCut::parse("Ctrl+K Nope").is_none());
        assert_eq!(
            ShortCut::parse("Ctrl+Num+").unwrap().key,
            Some(VirtualKey(0x6B))
        );
        assert_eq!(
            ShortCut::parse("Ctrl+Shift+Num/").unwrap().to_string(),
            "Ctrl+Shift+Num/"
        );
        assert_eq!(
            ShortCut::parse("Ctrl+Num0").unwrap().to_string(),
            "Ctrl+Num0"
        );
    }

    #[test]
    fn rect_width_contains_and_intersect() {
        let r = Rect::bounds(10, 10, 100, 50);
        assert_eq!(r.width(), 100);
        assert!(r.contains(Point::new(10, 10)));
        assert!(!r.contains(Point::new(110, 10)));
        assert_eq!(
            r.intersect(&Rect::bounds(50, 0, 100, 20)),
            Rect::new(50, 10, 110, 20)
        );
    }
}
