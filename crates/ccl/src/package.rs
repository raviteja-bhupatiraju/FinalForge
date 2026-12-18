//! Component packages (Delphi's design-time packages): a crate of
//! components that Final Forge puts on its palette without being built
//! again.  The package is an ordinary crate with a `register_classes`
//! function; Final Forge builds a small design-time library around it
//! (`ccl::design_package!(my_widgets::register_classes);`) and talks to
//! that through a C interface: what classes there are, their properties
//! (values as `.rfm` text), and how they paint (drawing commands the IDE
//! replays).  Programs link the package as a normal dependency.
//!
//! One call does everything: `ccl_pkg_call(op, handle, a, b, measure,
//! ctx)` returns a UTF-8 string (freed with `ccl_pkg_free`) or null.

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::fmt::Write as _;

use crate::app::App;
use crate::component::{ClassRegistry, ComponentId};
use crate::controls::PaintInfo;
use crate::graphics::{Canvas, Image, PenStyle, TextMetrics};
use crate::reflect::PropKind;
use crate::types::*;

/// The interface's version; a library of another version is not loaded.
pub const ABI: u32 = 1;

/// What `ccl_pkg_call` is asked to do.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Lines `class \t type path \t control (1/0)`.
    Classes = 1,
    /// A new instance of class `a`: its handle as text.
    Create = 2,
    Destroy = 3,
    /// Lines `name \t kind \t stored (1/0)` of the object at path `a`
    /// (`""` for the component, `Font` for its font).
    Props = 4,
    /// Property `a` as `.rfm` text.
    Get = 5,
    /// Sets property `a` to `.rfm` text `b`: `""`, or `!` and why not.
    Set = 6,
    /// Lines: the identifiers enumeration property `a` can take.
    EnumValues = 7,
    /// Paints at the size and look in `a` (`width height enabled focused
    /// color \t font`): drawing commands.
    Paint = 8,
    /// The preferred size: `width height`, or null.
    PreferredSize = 9,
    /// Property metadata of the object at path `a`: lines of
    /// [`meta_line`] for the properties that have any (feature
    /// `prop-meta` of the library; null without).
    Meta = 10,
    /// Design-time verbs of the component: lines `id \t caption`.
    Verbs = 11,
    /// Runs design-time verb `a` with choice `b`: a reply in the form of
    /// [`encode_reply`], or null.
    Verb = 12,
}

/// Measures text for the library: `ctx`, the text, the font as
/// [`font_text`]; the width in the low 32 bits, the height in the high.
pub type MeasureFn =
    extern "C" fn(ctx: *mut c_void, text: *const c_char, font: *const c_char) -> u64;

pub type CallFn = unsafe extern "C" fn(
    op: u32,
    handle: u64,
    a: *const c_char,
    b: *const c_char,
    measure: Option<MeasureFn>,
    ctx: *mut c_void,
) -> *mut c_char;
pub type FreeFn = unsafe extern "C" fn(s: *mut c_char);
pub type AbiFn = extern "C" fn() -> u32;

// ---------------------------------------------------------------------------
// Text forms shared by both sides
// ---------------------------------------------------------------------------

/// `\t`, `\n`, `\r` and `\\` escaped, so fields and lines can be split
/// (`str::lines` would drop a `\r` before a line break).
pub fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

/// A font as one field: `name|size|color|styles`.
pub fn font_text(f: &Font) -> String {
    format!(
        "{}|{}|{}|{}",
        f.name.replace('|', " "),
        f.size,
        f.color.to_rfm(),
        f.style.idents().join(",")
    )
}

pub fn parse_font(s: &str) -> Font {
    let mut it = s.split('|');
    let mut f = Font {
        name: it.next().unwrap_or("default").to_string(),
        ..Font::default()
    };
    f.size = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    f.color = it
        .next()
        .and_then(Color::from_rfm)
        .unwrap_or(Color::DEFAULT);
    f.style = it
        .next()
        .and_then(|v| EnumSet::from_idents(v.split(',').filter(|s| !s.is_empty())))
        .unwrap_or_default();
    f
}

/// One property's metadata as a line of [`Op::Meta`]: `name category
/// description browsable default key editor filter`, tab separated and
/// escaped.
pub fn meta_line(name: &str, m: &crate::reflect::PropMeta) -> String {
    [
        name,
        m.category,
        m.description,
        if m.browsable { "1" } else { "0" },
        m.default_value.unwrap_or(""),
        if m.key { "1" } else { "0" },
        m.editor,
        m.filter,
    ]
    .iter()
    .map(|f| escape(f))
    .collect::<Vec<_>>()
    .join("\t")
}

/// A line of [`Op::Meta`]: the property's name and metadata.  `intern`
/// makes the texts `'static` (the caller keeps them for good).
pub fn parse_meta_line(
    line: &str,
    intern: &mut dyn FnMut(&str) -> &'static str,
) -> Option<(String, crate::reflect::PropMeta)> {
    let f: Vec<String> = line.split('\t').map(unescape).collect();
    if f.len() < 8 {
        return None;
    }
    let mut m = crate::reflect::PropMeta::EMPTY
        .category(intern(&f[1]))
        .description(intern(&f[2]))
        .browsable(f[3] != "0")
        .key(f[5] == "1")
        .editor(intern(&f[6]))
        .filter(intern(&f[7]));
    if !f[4].is_empty() {
        m = m.default(intern(&f[4]));
    }
    Some((f[0].clone(), m))
}

/// A design-time verb's reply as text: the first line is `!message`,
/// `?title` (then `shown \t value` lines) or `=message` (then `name \t
/// text` lines).
pub fn encode_reply(r: &crate::component::DesignVerbReply) -> String {
    use crate::component::DesignVerbReply as R;
    let pairs = |v: &[(String, String)]| {
        v.iter()
            .map(|(a, b)| format!("\n{}\t{}", escape(a), escape(b)))
            .collect::<String>()
    };
    match r {
        R::Message(m) => format!("!{}", escape(m)),
        R::Choose { title, items } => format!("?{}{}", escape(title), pairs(items)),
        R::Set { props, message } => format!("={}{}", escape(message), pairs(props)),
    }
}

pub fn decode_reply(text: &str) -> Option<crate::component::DesignVerbReply> {
    use crate::component::DesignVerbReply as R;
    let mut lines = text.split('\n');
    let head = lines.next()?;
    let pairs: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once('\t').map(|(a, b)| (unescape(a), unescape(b))))
        .collect();
    let rest = unescape(head.get(1..)?);
    match head.chars().next()? {
        '!' => Some(R::Message(rest)),
        '?' => Some(R::Choose {
            title: rest,
            items: pairs,
        }),
        '=' => Some(R::Set {
            props: pairs,
            message: rest,
        }),
        _ => None,
    }
}

pub fn kind_name(k: PropKind) -> String {
    format!("{k:?}")
}

pub fn parse_kind(s: &str) -> Option<PropKind> {
    use PropKind::*;
    [
        Bool, Int, Float, Str, Ident, Set, Color, ShortCut, Ref, Strings, Object, Collection,
        Event, Picture,
    ]
    .into_iter()
    .find(|k| format!("{k:?}") == s)
}

fn pen(p: PenStyle) -> &'static str {
    match p {
        PenStyle::Solid => "solid",
        PenStyle::Dash => "dash",
        PenStyle::Dot => "dot",
        PenStyle::Clear => "clear",
    }
}

fn parse_pen(s: &str) -> PenStyle {
    match s {
        "dash" => PenStyle::Dash,
        "dot" => PenStyle::Dot,
        "clear" => PenStyle::Clear,
        _ => PenStyle::Solid,
    }
}

fn rect_text(r: Rect) -> String {
    format!("{}\t{}\t{}\t{}", r.left, r.top, r.right, r.bottom)
}

// ---------------------------------------------------------------------------
// Recording (in the package library) and replaying (in the IDE)
// ---------------------------------------------------------------------------

/// A canvas that writes down what is drawn on it.
pub struct Recorder {
    pub commands: String,
    origin: Point,
    clip: Option<Rect>,
    measure: Option<(MeasureFn, *mut c_void)>,
}

impl Recorder {
    pub fn new(measure: Option<MeasureFn>, ctx: *mut c_void) -> Self {
        Recorder {
            commands: String::new(),
            origin: Point::new(0, 0),
            clip: None,
            measure: measure.map(|m| (m, ctx)),
        }
    }
    fn push(&mut self, fields: &[String]) {
        self.commands.push_str(&fields.join("\t"));
        self.commands.push('\n');
    }
}

impl TextMetrics for Recorder {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        match self.measure {
            Some((m, ctx)) => {
                let (t, f) = (
                    CString::new(text.replace('\0', "")).unwrap_or_default(),
                    CString::new(font_text(font)).unwrap_or_default(),
                );
                let packed = m(ctx, t.as_ptr(), f.as_ptr());
                Size::new((packed & 0xFFFF_FFFF) as i32, (packed >> 32) as i32)
            }
            None => Size::new(text.chars().count() as i32 * 7, 16),
        }
    }
}

impl Canvas for Recorder {
    fn fill_rect(&mut self, r: Rect, color: Color) {
        self.push(&["R".into(), rect_text(r), color.to_rfm()]);
    }
    fn frame_rect(&mut self, r: Rect, color: Color) {
        self.push(&["F".into(), rect_text(r), color.to_rfm()]);
    }
    fn line(&mut self, from: Point, to: Point, color: Color, style: PenStyle) {
        self.push(&[
            "L".into(),
            format!("{}\t{}\t{}\t{}", from.x, from.y, to.x, to.y),
            color.to_rfm(),
            pen(style).into(),
        ]);
    }
    fn text_out(&mut self, pos: Point, text: &str, font: &Font, color: Color) {
        self.push(&[
            "T".into(),
            format!("{}\t{}", pos.x, pos.y),
            escape(&font_text(font)),
            color.to_rfm(),
            escape(text),
        ]);
    }
    fn text_rect(
        &mut self,
        r: Rect,
        text: &str,
        font: &Font,
        color: Color,
        halign: Alignment,
        valign: TextLayout,
    ) {
        self.push(&[
            "X".into(),
            rect_text(r),
            escape(&font_text(font)),
            color.to_rfm(),
            halign.ident().into(),
            valign.ident().into(),
            escape(text),
        ]);
    }
    fn frame_3d(&mut self, r: Rect, raised: bool, width: i32) {
        self.push(&[
            "D".into(),
            rect_text(r),
            u8::from(raised).to_string(),
            width.to_string(),
        ]);
    }
    fn set_clip(&mut self, r: Option<Rect>) -> Option<Rect> {
        self.push(&["C".into(), r.map_or_else(|| "-".to_string(), rect_text)]);
        std::mem::replace(&mut self.clip, r)
    }
    fn set_origin(&mut self, origin: Point) -> Point {
        self.push(&["O".into(), format!("{}\t{}", origin.x, origin.y)]);
        std::mem::replace(&mut self.origin, origin)
    }
    fn origin(&self) -> Point {
        self.origin
    }
    fn draw_image(&mut self, pos: Point, img: &Image) {
        let s = img.size();
        let mut pixels = String::with_capacity(img.pixels.len() * 8);
        for (x, y) in (0..s.cy).flat_map(|y| (0..s.cx).map(move |x| (x, y))) {
            let _ = write!(pixels, "{:08x}", img.pixel(x, y));
        }
        self.push(&[
            "I".into(),
            format!("{}\t{}\t{}\t{}", pos.x, pos.y, s.cx, s.cy),
            pixels,
        ]);
    }
}

/// Draws recorded `commands` on `c`.
pub fn replay(commands: &str, c: &mut dyn Canvas) {
    for line in commands.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let int = |i: usize| f.get(i).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
        let rect = |i: usize| Rect::new(int(i), int(i + 1), int(i + 2), int(i + 3));
        let color = |i: usize| {
            f.get(i)
                .and_then(|v| Color::from_rfm(v))
                .unwrap_or(Color::DEFAULT)
        };
        let text = |i: usize| f.get(i).map(|v| unescape(v)).unwrap_or_default();
        match f.first().copied() {
            Some("R") => c.fill_rect(rect(1), color(5)),
            Some("F") => c.frame_rect(rect(1), color(5)),
            Some("L") => c.line(
                Point::new(int(1), int(2)),
                Point::new(int(3), int(4)),
                color(5),
                parse_pen(f.get(6).copied().unwrap_or_default()),
            ),
            Some("T") => c.text_out(
                Point::new(int(1), int(2)),
                &text(5),
                &parse_font(&text(3)),
                color(4),
            ),
            Some("X") => {
                let halign = f
                    .get(7)
                    .and_then(|v| Alignment::from_ident(v))
                    .unwrap_or(Alignment::LeftJustify);
                let valign = f
                    .get(8)
                    .and_then(|v| TextLayout::from_ident(v))
                    .unwrap_or(TextLayout::Top);
                c.text_rect(
                    rect(1),
                    &text(9),
                    &parse_font(&text(5)),
                    color(6),
                    halign,
                    valign,
                );
            }
            Some("D") => c.frame_3d(rect(1), int(5) != 0, int(6)),
            Some("C") => {
                c.set_clip((f.get(1) != Some(&"-")).then(|| rect(1)));
            }
            Some("O") => {
                c.set_origin(Point::new(int(1), int(2)));
            }
            Some("I") => {
                let (w, h) = (int(3), int(4));
                let mut img = Image::new(w, h);
                let hex = f.get(5).copied().unwrap_or_default();
                for (i, chunk) in hex
                    .as_bytes()
                    .chunks(8)
                    .enumerate()
                    .take(w.max(0) as usize * h.max(0) as usize)
                {
                    let px = std::str::from_utf8(chunk)
                        .ok()
                        .and_then(|s| u32::from_str_radix(s, 16).ok())
                        .unwrap_or(0);
                    img.set_pixel(i as i32 % w.max(1), i as i32 / w.max(1), px);
                }
                c.draw_image(Point::new(int(1), int(2)), &img);
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// The package library's side
// ---------------------------------------------------------------------------

thread_local! {
    /// The package library's application: its components' home.
    static HOST: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

fn out(s: String) -> *mut c_char {
    CString::new(s.replace('\0', "")).map_or(std::ptr::null_mut(), CString::into_raw)
}

/// Answers one call (what `design_package!`'s `ccl_pkg_call` does).
///
/// # Safety
/// `a` and `b` are null or NUL-terminated strings.
pub unsafe fn call(
    register: fn(&mut ClassRegistry),
    op: u32,
    handle: u64,
    a: *const c_char,
    b: *const c_char,
    measure: Option<MeasureFn>,
    ctx: *mut c_void,
) -> *mut c_char {
    let (a, b) = (cstr(a), cstr(b));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        HOST.with(|host| {
            let mut host = host.borrow_mut();
            let app = host.get_or_insert_with(|| {
                let mut app = App::lean(Box::new(crate::widgetset::NoGui::new()));
                register(&mut app.classes);
                app
            });
            let r = answer(
                app,
                op,
                ComponentId::from_bits(handle),
                &a,
                &b,
                measure,
                ctx,
            );
            // The headless widgetset logs every sync and nothing reads this
            // one's log: it would grow for as long as the IDE runs.
            if let Some(ws) = app.widgetset_as::<crate::widgetset::NoGui>() {
                ws.log.clear();
            }
            r
        })
    }));
    match r {
        Ok(Some(s)) => out(s),
        Ok(None) => std::ptr::null_mut(),
        Err(p) => out(format!(
            "!panic: {}",
            p.downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default()
        )),
    }
}

fn answer(
    app: &mut App,
    op: u32,
    id: ComponentId,
    a: &str,
    b: &str,
    measure: Option<MeasureFn>,
    ctx: *mut c_void,
) -> Option<String> {
    let reflect = |app: &App, path: &str| -> Option<Vec<crate::reflect::PropInfo>> {
        let c = app.get_dyn(id)?;
        let obj =
            crate::reflect::resolve_path(c.as_component() as &dyn crate::reflect::Reflect, path)?;
        Some(obj.prop_list())
    };
    match op {
        x if x == Op::Classes as u32 => {
            let names: Vec<String> = app
                .classes
                .names()
                .iter()
                .filter(|n| !n.eq_ignore_ascii_case("Form"))
                .cloned()
                .collect();
            Some(
                names
                    .iter()
                    .map(|n| {
                        let control = app
                            .classes
                            .construct(n)
                            .is_some_and(|c| c.as_control().is_some());
                        format!(
                            "{n}\t{}\t{}",
                            app.classes.type_path(n).unwrap_or_default(),
                            u8::from(control)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        }
        x if x == Op::Create as u32 => {
            let mut c = app.classes.construct(a)?;
            // Everything the design library makes is being designed (`csDesigning`): a chart
            // shows sample data, a timer stays quiet.
            c.base_mut()
                .state
                .include(crate::component::ComponentStateFlag::Designing);
            Some(app.insert_boxed(c, None).to_bits().to_string())
        }
        x if x == Op::Destroy as u32 => {
            app.destroy(id);
            None
        }
        x if x == Op::Props as u32 => {
            let props = reflect(app, a)?;
            // An event's argument type is the fourth field (the component's
            // own events only: a sub-object's are not bound here).
            let lines: Vec<String> = props
                .iter()
                .map(|p| {
                    let args = if p.kind == PropKind::Event && a.is_empty() {
                        app.get_dyn_mut(id)
                            .and_then(|c| crate::event::args_type_of(c, p.name))
                            .unwrap_or("()")
                    } else {
                        ""
                    };
                    format!(
                        "{}\t{}\t{}\t{args}",
                        p.name,
                        kind_name(p.kind),
                        u8::from(p.stored)
                    )
                })
                .collect();
            Some(lines.join("\n"))
        }
        x if x == Op::Get as u32 => app
            .get_dyn(id)?
            .get_path(a)
            .map(|v| crate::rfm::value_text(&v)),
        x if x == Op::Set as u32 => {
            let v = crate::rfm::parse_value(b).map_err(|e| e.to_string());
            let r = v.and_then(|v| {
                app.get_dyn_mut(id)
                    .ok_or_else(|| "no such component".to_string())?
                    .set_path(a, v)
                    .map_err(|e| e.to_string())
            });
            app.sync();
            Some(r.err().map(|e| format!("!{e}")).unwrap_or_default())
        }
        x if x == Op::EnumValues as u32 => {
            let c = app.get_dyn(id)?;
            let (obj, name) = match a.rsplit_once('.') {
                Some((prefix, name)) => (
                    crate::reflect::resolve_path(
                        c.as_component() as &dyn crate::reflect::Reflect,
                        prefix,
                    )?,
                    name,
                ),
                None => (c.as_component() as &dyn crate::reflect::Reflect, a),
            };
            Some(obj.enum_values(name)?.join("\n"))
        }
        #[cfg(feature = "prop-meta")]
        x if x == Op::Meta as u32 => {
            let c = app.get_dyn(id)?;
            let obj =
                crate::reflect::resolve_path(c.as_component() as &dyn crate::reflect::Reflect, a)?;
            let lines: Vec<String> = obj
                .prop_list()
                .iter()
                .filter_map(|p| obj.prop_meta(p.name).map(|m| meta_line(p.name, &m)))
                .collect();
            Some(lines.join("\n"))
        }
        x if x == Op::Verbs as u32 => {
            let verbs = app.get_dyn(id)?.design_verbs();
            Some(
                verbs
                    .iter()
                    .map(|(i, c)| format!("{}\t{}", escape(i), escape(c)))
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        }
        x if x == Op::Verb as u32 => {
            let reply = app.get_dyn_mut(id)?.design_verb(a, b)?;
            app.sync();
            Some(encode_reply(&reply))
        }
        x if x == Op::PreferredSize as u32 => {
            let rec = Recorder::new(measure, ctx);
            let s = app.control(id)?.preferred_size(&rec)?;
            Some(format!("{} {}", s.cx, s.cy))
        }
        x if x == Op::Paint as u32 => {
            let mut f = a.splitn(2, '\t');
            let nums: Vec<&str> = f.next()?.split(' ').collect();
            let font = parse_font(&unescape(f.next().unwrap_or_default()));
            let n = |i: usize| nums.get(i).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
            let color = nums
                .get(4)
                .and_then(|v| Color::from_rfm(v))
                .unwrap_or(Color::BTN_FACE);
            if let Some(c) = app.control_mut(id) {
                c.ctl_mut().set_size(n(0), n(1));
            }
            app.sync();
            let mut rec = Recorder::new(measure, ctx);
            let info = PaintInfo {
                color,
                font,
                enabled: n(2) != 0,
                focused: n(3) != 0,
                client: Rect::new(0, 0, n(0), n(1)),
            };
            let c = app.control(id)?;
            c.paint_with_app(app, &mut rec, &info);
            Some(rec.commands)
        }
        _ => None,
    }
}

/// Frees a string `ccl_pkg_call` returned.
///
/// # Safety
/// `s` came from [`call`] and is freed once.
pub unsafe fn free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}

/// Makes a crate a component package's design-time library: give it the
/// package's class registration.
///
/// ```ignore
/// ccl::design_package!(my_widgets::register_classes);
/// ```
#[macro_export]
macro_rules! design_package {
    ($register:path) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn ccl_pkg_abi() -> u32 {
            $crate::package::ABI
        }
        /// # Safety
        /// See [`ccl::package::call`].
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn ccl_pkg_call(
            op: u32,
            handle: u64,
            a: *const ::std::ffi::c_char,
            b: *const ::std::ffi::c_char,
            measure: ::std::option::Option<$crate::package::MeasureFn>,
            ctx: *mut ::std::ffi::c_void,
        ) -> *mut ::std::ffi::c_char {
            unsafe { $crate::package::call($register, op, handle, a, b, measure, ctx) }
        }
        /// # Safety
        /// See [`ccl::package::free`].
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn ccl_pkg_free(s: *mut ::std::ffi::c_char) {
            unsafe { $crate::package::free(s) }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawing_round_trips_through_text() {
        let mut rec = Recorder::new(None, std::ptr::null_mut());
        let font = Font {
            name: "Segoe UI".into(),
            size: 9,
            color: Color::BTN_TEXT,
            style: EnumSet::of(&[FontStyle::Bold]),
        };
        rec.fill_rect(Rect::new(1, 2, 30, 40), Color::Rgb(10, 20, 30));
        rec.text_rect(
            Rect::new(0, 0, 50, 20),
            "a\tb\nc",
            &font,
            Color::WINDOW_TEXT,
            Alignment::Center,
            TextLayout::Center,
        );
        rec.line(
            Point::new(0, 0),
            Point::new(5, 5),
            Color::GRAY,
            PenStyle::Dot,
        );
        let mut again = Recorder::new(None, std::ptr::null_mut());
        replay(&rec.commands, &mut again);
        assert_eq!(
            again.commands, rec.commands,
            "replaying records the same drawing"
        );
        assert_eq!(parse_font(&font_text(&font)), font);
        assert_eq!(unescape(&escape("x\\t\ty\nz")), "x\\t\ty\nz");
    }

    #[test]
    fn verb_replies_round_trip() {
        use crate::component::DesignVerbReply as R;
        for r in [
            R::Message("none\nfound".into()),
            R::Choose {
                title: "Pick".into(),
                items: vec![("3.12 (a\tb)".into(), "/usr/bin/python3.12".into())],
            },
            R::Set {
                props: vec![("DllName".into(), "'x'".into())],
                message: "done".into(),
            },
        ] {
            assert_eq!(decode_reply(&encode_reply(&r)), Some(r));
        }
        assert_eq!(decode_reply(""), None);
    }

    #[test]
    fn meta_lines_round_trip() {
        let m = crate::reflect::PropMeta::EMPTY
            .category("Misc")
            .editor("file")
            .filter("A|*.a")
            .key(true);
        let line = meta_line("Lib", &m);
        let (name, back) =
            parse_meta_line(&line, &mut |s| Box::leak(s.to_string().into_boxed_str())).unwrap();
        assert_eq!(name, "Lib");
        assert_eq!(back, m);
        assert_eq!(back.path_editor(), Some(crate::reflect::PathEditor::File));
    }
}
