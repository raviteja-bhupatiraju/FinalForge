//! [`Style`]: a named palette, its metrics, named colors and per-class
//! palettes; read from and written to `.ccls` text (TOML or JSON).

use super::Palette;
use crate::types::{Color, EnumSet, EnumValue, SystemColor};
use crate::utils::SystemMetric;

crate::ccl_enum! {
    /// `TStyleElements` member: which parts of a control the style paints.
    /// A control without `seClient` paints its background (`clWindow`,
    /// `clBtnFace`...) with the platform's colors, without `seFont` its
    /// text, without `seBorder` its edges and 3D shadows.
    pub enum StyleElement {
        Font => "seFont",
        Client => "seClient",
        Border => "seBorder",
    }
}

/// `StyleElements` (default: all three).
pub type StyleElements = EnumSet<StyleElement>;

/// All three style elements (the default of `StyleElements`).
pub fn all_elements() -> StyleElements {
    EnumSet::of(&[
        StyleElement::Font,
        StyleElement::Client,
        StyleElement::Border,
    ])
}

/// Which [`StyleElement`] a system color belongs to.
pub fn element_of(s: SystemColor) -> StyleElement {
    use SystemColor as S;
    match s {
        S::BtnText
        | S::WindowText
        | S::MenuText
        | S::InfoText
        | S::HighlightText
        | S::GrayText
        | S::CaptionText
        | S::InactiveCaptionText
        | S::HotLight => StyleElement::Font,
        S::BtnShadow
        | S::BtnHighlight
        | S::DkShadow3D
        | S::Light3D
        | S::WindowFrame
        | S::ActiveBorder
        | S::InactiveBorder => StyleElement::Border,
        _ => StyleElement::Client,
    }
}

/// A style (`TCustomStyle`): see the [module](super) documentation.
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    /// The name `set_style` takes (`Windows11 Dark`).
    pub name: String,
    /// Whether it is a dark style: title bars and native controls follow.
    pub dark: bool,
    /// Free text (author, origin).
    pub description: String,
    pub(crate) palette: Palette,
    /// Colors of the style's own, by name (`Accent`, `Git.Added`).
    pub named: Vec<(String, Color)>,
    /// Per class name (`TabBar`, `StringGrid`; a leading `T` is ignored):
    /// colors that replace the palette's for controls of that class.
    pub(crate) classes: Vec<(String, Palette)>,
    /// Design values (`[design]`: `CornerRadius = 4`, `FontName =
    /// "Segoe UI"`), hints for owner-drawn controls and tools; see
    /// [`DESIGN_KEYS`] and [`StyleManager::design_value`](super::StyleManager::design_value).
    pub design: Vec<(String, String)>,
}

/// The design values a style can carry (`[design]`), with what they
/// mean.  Other keys are kept and written back as they are.
pub const DESIGN_KEYS: [(&str, &str); 7] = [
    (
        "Look",
        "`material`: drawn controls take the Material 3 look (needs the tokens' chrome); empty: the platform's",
    ),
    (
        "CornerRadius",
        "corner radius of buttons, edits and cards (logical pixels)",
    ),
    (
        "FocusRingWidth",
        "width of the keyboard focus ring (logical pixels)",
    ),
    (
        "Padding",
        "inner padding of buttons and edits (logical pixels)",
    ),
    (
        "ControlHeight",
        "height of buttons, edits and combo boxes (logical pixels)",
    ),
    ("FontName", "the user interface font face"),
    ("FontSize", "the user interface font size (points)"),
];

impl Style {
    /// An empty style (every color the platform's).
    pub fn new(name: impl Into<String>, dark: bool) -> Style {
        Style {
            name: name.into(),
            dark,
            description: String::new(),
            palette: Palette::default(),
            named: Vec::new(),
            classes: Vec::new(),
            design: Vec::new(),
        }
    }

    /// The palette (system colors and metrics).
    pub fn palette(&self) -> &Palette {
        &self.palette
    }
    pub fn palette_mut(&mut self) -> &mut Palette {
        &mut self.palette
    }

    /// The style's color for `s` (`None`: the platform's).
    pub fn color(&self, s: SystemColor) -> Option<Color> {
        self.palette.get(s)
    }
    /// Sets the color of `s`; builder form of [`Palette::set`].
    pub fn with_color(mut self, s: SystemColor, c: Color) -> Style {
        self.palette.set(s, Some(c));
        self
    }
    pub fn set_color(&mut self, s: SystemColor, c: Option<Color>) {
        self.palette.set(s, c);
    }

    /// A named color of the style (`Accent`), case-insensitive.
    pub fn named_color(&self, name: &str) -> Option<Color> {
        self.named
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, c)| *c)
    }
    pub fn set_named_color(&mut self, name: &str, c: Color) {
        match self
            .named
            .iter_mut()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
        {
            Some(e) => e.1 = c,
            None => self.named.push((name.to_string(), c)),
        }
    }

    /// A design value (`CornerRadius`), case-insensitive.
    pub fn design_value(&self, key: &str) -> Option<&str> {
        self.design
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }
    /// A design value as a number.
    pub fn design_int(&self, key: &str) -> Option<i32> {
        self.design_value(key).and_then(|v| v.trim().parse().ok())
    }
    /// Sets (`Some`) or removes a design value.
    pub fn set_design_value(&mut self, key: &str, value: Option<&str>) {
        let i = self
            .design
            .iter()
            .position(|(k, _)| k.eq_ignore_ascii_case(key));
        match (i, value) {
            (Some(i), Some(v)) => self.design[i].1 = v.to_string(),
            (None, Some(v)) => self.design.push((key.to_string(), v.to_string())),
            (Some(i), None) => {
                self.design.remove(i);
            }
            (None, None) => {}
        }
    }

    /// The style's metric `m` (`None`: the platform's).
    pub fn metric(&self, m: SystemMetric) -> Option<i32> {
        self.palette.metric(m)
    }

    /// The palette of class `class` (`None`: the class has none of its own).
    pub fn class_palette(&self, class: &str) -> Option<&Palette> {
        let class = strip_t(class);
        self.classes
            .iter()
            .find(|(c, _)| strip_t(c).eq_ignore_ascii_case(class))
            .map(|(_, p)| p)
    }
    /// Sets one color of class `class`'s palette.
    pub fn set_class_color(&mut self, class: &str, s: SystemColor, c: Color) {
        let key = strip_t(class);
        let i = match self
            .classes
            .iter()
            .position(|(n, _)| strip_t(n).eq_ignore_ascii_case(key))
        {
            Some(i) => i,
            None => {
                self.classes.push((key.to_string(), Palette::default()));
                self.classes.len() - 1
            }
        };
        // A system color named as the value means the style's own.
        let c = match c {
            Color::System(o) => self.palette.get(o).unwrap_or(c),
            c => c,
        };
        self.classes[i].1.set(s, Some(c));
    }
    /// The classes with a palette of their own.
    pub fn classes(&self) -> impl Iterator<Item = &str> {
        self.classes.iter().map(|(c, _)| c.as_str())
    }
    pub fn has_class_palettes(&self) -> bool {
        !self.classes.is_empty()
    }
    /// Removes every per-class palette.
    pub fn clear_class_palettes(&mut self) {
        self.classes.clear();
    }

    /// Reads a `.ccls` style (TOML, or JSON when the text starts with `{`).
    ///
    /// ```toml
    /// name = "My Dark"
    /// dark = true
    /// [colors]
    /// clBtnFace = "#202020"        # #RRGGBB, $00BBGGRR, clRed, rgb(1, 2, 3)
    /// clWindow = "#1C1C1C"
    /// clForm = "clBtnFace"         # another system color of the style
    /// [metrics]
    /// smScrollBarWidth = 12
    /// [named]
    /// Accent = "#4CC2FF"
    /// [class.TabBar]
    /// clBtnFace = "#2B2B2B"
    /// ```
    pub fn parse(text: &str) -> Result<Style, String> {
        let entries = super::parse::entries(text)?;
        let mut st = Style::new("", false);
        // System colors naming other system colors resolve after the rest.
        let mut later: Refs = Vec::new();
        for (section, key, value) in entries {
            let sec = section.as_str();
            let class = sec
                .strip_prefix("class.")
                .or_else(|| sec.strip_prefix("classes."));
            match (sec, key.as_str()) {
                ("", "name") => st.name = value,
                ("", "dark") => {
                    st.dark =
                        parse_bool(&value).ok_or_else(|| format!("dark: not a boolean: {value}"))?
                }
                ("", "description") => st.description = value,
                ("", k) if k.starts_with("cl") => set_sys(&mut st, None, k, &value, &mut later)?,
                ("colors" | "colours", k) => set_sys(&mut st, None, k, &value, &mut later)?,
                ("metrics", k) => {
                    let m = SystemMetric::from_ident(k)
                        .or_else(|| SystemMetric::from_ident(&format!("sm{k}")))
                        .ok_or_else(|| format!("unknown metric {k}"))?;
                    let v = value
                        .trim()
                        .parse::<i32>()
                        .map_err(|_| format!("{k}: not a number: {value}"))?;
                    st.palette.set_metric(m, Some(v));
                }
                ("design", k) => st.set_design_value(k, Some(&value)),
                ("named", k) => {
                    let c =
                        parse_color(&value).ok_or_else(|| format!("{k}: not a color: {value}"))?;
                    st.set_named_color(k, c);
                }
                _ if class.is_some() => {
                    set_sys(&mut st, class.map(str::to_string), &key, &value, &mut later)?
                }
                _ => {}
            }
        }
        // The style's own colors first, each after the one it names
        // (whatever their order in the file), then the classes' (which name
        // the style's).
        let (own, classes): (Vec<_>, Vec<_>) =
            later.into_iter().partition(|(class, _, _)| class.is_none());
        let refs: Vec<(SystemColor, SystemColor)> =
            own.into_iter().map(|(_, s, from)| (s, from)).collect();
        let mut done = vec![false; refs.len()];
        for i in 0..refs.len() {
            resolve_ref(&mut st.palette, &refs, &mut done, i, 0)?;
        }
        for (class, s, from) in classes {
            let c = st.palette.get(from).unwrap_or(Color::System(from));
            st.set_class_color(class.as_deref().unwrap_or_default(), s, c);
        }
        if st.name.is_empty() {
            return Err("the style has no name".into());
        }
        Ok(st)
    }

    /// [`Style::parse`] on UTF-8 bytes (an embedded `.ccls`).
    pub fn from_bytes(bytes: &[u8]) -> Result<Style, String> {
        Style::parse(std::str::from_utf8(bytes).map_err(|e| e.to_string())?)
    }

    /// Reads a `.ccls` file.
    pub fn load(path: impl AsRef<std::path::Path>) -> Result<Style, String> {
        let p = path.as_ref();
        Style::parse(&std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?)
    }

    /// The style as `.ccls` TOML text ([`Style::parse`] reads it back).
    pub fn to_toml(&self) -> String {
        let mut out = format!("name = {}\ndark = {}\n", quote(&self.name), self.dark);
        if !self.description.is_empty() {
            out += &format!("description = {}\n", quote(&self.description));
        }
        out += "\n[colors]\n";
        write_palette(&mut out, &self.palette);
        if self.palette.metrics.iter().any(|v| *v != i32::MIN) {
            out += "\n[metrics]\n";
            for m in SystemMetric::ALL {
                if let Some(v) = self.palette.metric(*m) {
                    out += &format!("{} = {v}\n", m.ident());
                }
            }
        }
        if !self.named.is_empty() {
            out += "\n[named]\n";
            for (n, c) in &self.named {
                let key = if n
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
                {
                    n.clone()
                } else {
                    quote(n)
                };
                out += &format!("{key} = {}\n", quote(&hex(*c)));
            }
        }
        if !self.design.is_empty() {
            out += "\n[design]\n";
            for (k, v) in &self.design {
                let num = v.trim() == v && v.parse::<i64>().is_ok();
                out += &format!(
                    "{} = {}\n",
                    toml_key(k),
                    if num { v.clone() } else { quote(v) }
                );
            }
        }
        for (class, p) in &self.classes {
            out += &format!("\n[class.{class}]\n");
            write_palette(&mut out, p);
        }
        out
    }

    /// The style as `.ccls` JSON text ([`Style::parse`] reads it back).
    pub fn to_json(&self) -> String {
        fn obj(pairs: &[(String, String)], indent: &str) -> String {
            let body: Vec<String> = pairs
                .iter()
                .map(|(k, v)| format!("{indent}  {}: {v}", quote(k)))
                .collect();
            format!("{{\n{}\n{indent}}}", body.join(",\n"))
        }
        fn colors(p: &Palette) -> Vec<(String, String)> {
            SystemColor::ALL
                .iter()
                .filter_map(|s| p.get(*s).map(|c| (s.ident().to_string(), quote(&hex(c)))))
                .collect()
        }
        let mut top: Vec<(String, String)> = vec![
            ("name".into(), quote(&self.name)),
            ("dark".into(), self.dark.to_string()),
        ];
        if !self.description.is_empty() {
            top.push(("description".into(), quote(&self.description)));
        }
        top.push(("colors".into(), obj(&colors(&self.palette), "  ")));
        let metrics: Vec<(String, String)> = SystemMetric::ALL
            .iter()
            .filter_map(|m| {
                self.palette
                    .metric(*m)
                    .map(|v| (m.ident().to_string(), v.to_string()))
            })
            .collect();
        if !metrics.is_empty() {
            top.push(("metrics".into(), obj(&metrics, "  ")));
        }
        if !self.named.is_empty() {
            top.push((
                "named".into(),
                obj(
                    &self
                        .named
                        .iter()
                        .map(|(n, c)| (n.clone(), quote(&hex(*c))))
                        .collect::<Vec<_>>(),
                    "  ",
                ),
            ));
        }
        if !self.design.is_empty() {
            top.push((
                "design".into(),
                obj(
                    &self
                        .design
                        .iter()
                        .map(|(k, v)| (k.clone(), quote(v)))
                        .collect::<Vec<_>>(),
                    "  ",
                ),
            ));
        }
        if !self.classes.is_empty() {
            let cls: Vec<(String, String)> = self
                .classes
                .iter()
                .map(|(c, p)| (c.clone(), obj(&colors(p), "    ")))
                .collect();
            top.push(("class".into(), obj(&cls, "  ")));
        }
        obj(&top, "") + "\n"
    }
}

fn toml_key(k: &str) -> String {
    if !k.is_empty()
        && k.chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        k.to_string()
    } else {
        quote(k)
    }
}

fn write_palette(out: &mut String, p: &Palette) {
    for s in SystemColor::ALL {
        if let Some(c) = p.get(*s) {
            *out += &format!("{} = {}\n", s.ident(), quote(&hex(c)));
        }
    }
}

fn strip_t(class: &str) -> &str {
    match class.strip_prefix('T') {
        Some(rest) if rest.starts_with(|c: char| c.is_ascii_uppercase()) => rest,
        _ => class,
    }
}

type Refs = Vec<(Option<String>, SystemColor, SystemColor)>;

fn set_sys(
    st: &mut Style,
    class: Option<String>,
    key: &str,
    value: &str,
    later: &mut Refs,
) -> Result<(), String> {
    let s = SystemColor::from_ident(key)
        .or_else(|| SystemColor::from_ident(&format!("cl{key}")))
        .ok_or_else(|| format!("unknown system color {key}"))?;
    let c = parse_color(value).ok_or_else(|| format!("{key}: not a color: {value}"))?;
    // The last setting of a color wins, a reference or not.
    later.retain(|(cl, x, _)| !(*x == s && *cl == class));
    match (c, class) {
        (Color::System(from), class) => later.push((class, s, from)),
        (c, None) => st.palette.set(s, Some(c)),
        (c, Some(cl)) => st.set_class_color(&cl, s, c),
    }
    Ok(())
}

/// Sets the color of reference `refs[i]` (`clForm = "clBtnFace"`) after
/// the color it names, when that is a reference too; an error for a
/// cycle (`clA = "clB"`, `clB = "clA"`).
fn resolve_ref(
    p: &mut Palette,
    refs: &[(SystemColor, SystemColor)],
    done: &mut [bool],
    i: usize,
    depth: usize,
) -> Result<(), String> {
    if done[i] {
        return Ok(());
    }
    let (s, from) = refs[i];
    // A chain longer than there are references goes round in a circle.
    if depth >= refs.len() {
        return Err(format!(
            "{}: the system colors it names refer to each other in a circle",
            s.ident()
        ));
    }
    if let Some(j) = refs.iter().position(|(x, _)| *x == from) {
        resolve_ref(p, refs, done, j, depth + 1)?;
    }
    p.set(s, Some(Color::System(from)));
    done[i] = true;
    Ok(())
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

/// `#RRGGBB`, `#RGB`, `rgb(r, g, b)`, or an `.rfm` color (`clRed`,
/// `clBtnFace`, `$00BBGGRR`).
pub fn parse_color(v: &str) -> Option<Color> {
    let v = v.trim();
    if let Some(h) = v.strip_prefix('#') {
        let n = u32::from_str_radix(h, 16).ok()?;
        return match h.len() {
            6 => Some(Color::Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)),
            3 => {
                let d = |x: u32| ((x & 0xF) * 17) as u8;
                Some(Color::Rgb(d(n >> 8), d(n >> 4), d(n)))
            }
            _ => None,
        };
    }
    if let Some(args) = v.strip_prefix("rgb(").and_then(|r| r.strip_suffix(')')) {
        let mut it = args.split(',').map(|p| p.trim().parse::<u8>());
        let (r, g, b) = (it.next()?.ok()?, it.next()?.ok()?, it.next()?.ok()?);
        return it.next().is_none().then_some(Color::Rgb(r, g, b));
    }
    Color::from_rfm(v)
}

/// `#RRGGBB` (system colors as their light default).
pub fn hex(c: Color) -> String {
    let (r, g, b) = match c {
        Color::Rgb(r, g, b) => (r, g, b),
        Color::System(s) => {
            let v = s.default_rgb();
            ((v >> 16) as u8, (v >> 8) as u8, v as u8)
        }
    };
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
