//! More dialogs: `FontDialog`, `FindDialog`, `ReplaceDialog`,
//! `PrintDialog`, `PrinterSetupDialog`, `PageSetupDialog` and
//! `TaskDialog`, built from CCL controls (so they work on every
//! widgetset).  The find and replace dialogs stay open beside the text and
//! report through `OnFind` / `OnReplace`, as Delphi's do.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::app::App;
use crate::collection::{Collection, CollectionItem};
use crate::component::{Component, ComponentBase, ComponentId, Handle};
use crate::event::Event;
use crate::forms::Form;
use crate::graphics::Canvas;
use crate::printers::{PaperSize, PrinterOrientation, printer};
use crate::stdctrls::{
    Button, CheckBox, ComboBox, ComboBoxStyle, Edit, Label, ListBox, RadioButton,
};
use crate::types::*;

// ---- helpers ----------------------------------------------------------------

fn dialog_form(app: &mut App, caption: &str, w: i32, h: i32) -> ComponentId {
    // Not `create_form`: a dialog must never become the main form (freeing
    // it would end the application when there is none yet).
    let f = app.create::<Form>(None);
    let form = &mut app[f];
    form.form.set_caption(crate::bstr!(caption));
    form.form.set_border_style(FormBorderStyle::Dialog);
    form.form.set_position(Position::MainFormCenter);
    form.form.ctl.set_size(w, h);
    f.id()
}

/// Places dialog form `f` at `pos` (screen coordinates), when given.
fn place_at(app: &mut App, f: ComponentId, pos: Option<Point>) {
    if let Some(p) = pos
        && let Some(fm) = app.form_mut(f)
    {
        fm.form_mut().set_position(Position::Designed);
        fm.ctl_mut().set_position(p.x, p.y);
    }
}

/// `caption`, or `default` when it is empty.
fn or_default<'a>(caption: &'a str, default: &'a str) -> &'a str {
    if caption.is_empty() { default } else { caption }
}

fn label(app: &mut App, parent: ComponentId, text: &str, x: i32, y: i32) -> Handle<Label> {
    let l = app.create_control::<Label>(Some(parent), parent);
    app[l].set_caption(text);
    app[l].ctl.set_position(x, y);
    l
}

fn edit(app: &mut App, parent: ComponentId, text: &str, r: Rect) -> Handle<Edit> {
    let e = app.create_control::<Edit>(Some(parent), parent);
    app[e].set_text(text);
    app[e].ctl.set_bounds(r.left, r.top, r.width(), r.height());
    e
}

/// A control name from a caption (`&Find Next` is `FindNext`), so
/// scripts and tests can click the dialog's buttons.
fn name_of(caption: &str) -> String {
    caption
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

fn button(
    app: &mut App,
    parent: ComponentId,
    caption: &str,
    x: i32,
    y: i32,
    w: i32,
    result: ModalResult,
) -> Handle<Button> {
    let b = app.create_named::<Button>(Some(parent), &name_of(caption));
    app.set_parent(b.id(), Some(parent));
    app[b].set_caption(crate::bstr!(caption));
    app[b].ctl.set_bounds(x, y, w, 25);
    app[b].modal_result = result;
    app[b].default = result == ModalResult::Ok;
    app[b].cancel = result == ModalResult::Cancel;
    b
}

fn check(
    app: &mut App,
    parent: ComponentId,
    caption: &str,
    on: bool,
    x: i32,
    y: i32,
    w: i32,
) -> Handle<CheckBox> {
    let c = app.create_control::<CheckBox>(Some(parent), parent);
    app[c].set_caption(caption);
    app[c].set_checked(on);
    app[c].ctl.set_bounds(x, y, w, 20);
    c
}

fn radio(
    app: &mut App,
    parent: ComponentId,
    caption: &str,
    on: bool,
    x: i32,
    y: i32,
    w: i32,
) -> Handle<RadioButton> {
    let c = app.create_control::<RadioButton>(Some(parent), parent);
    app[c].set_caption(caption);
    app[c].set_checked(on);
    app[c].ctl.set_bounds(x, y, w, 20);
    c
}

fn combo(
    app: &mut App,
    parent: ComponentId,
    items: Vec<String>,
    index: i32,
    r: Rect,
) -> Handle<ComboBox> {
    let c = app.create_control::<ComboBox>(Some(parent), parent);
    app[c].set_style(ComboBoxStyle::DropDownList);
    app[c].items_mut().set_from_vec(items);
    app[c].set_item_index(index);
    app[c].ctl.set_bounds(r.left, r.top, r.width(), r.height());
    c
}

/// The fonts on this machine, sorted.
pub fn system_fonts() -> Vec<String> {
    let mut fonts: Vec<String> = platform_fonts().into_iter().map(|(n, _)| n).collect();
    if fonts.is_empty() {
        fonts = [
            "Arial",
            "Calibri",
            "Cambria",
            "Consolas",
            "Courier New",
            "Georgia",
            "Segoe UI",
            "Tahoma",
            "Times New Roman",
            "Verdana",
        ]
        .map(String::from)
        .to_vec();
    }
    fonts.sort_by_key(|f| f.to_lowercase());
    fonts.dedup();
    fonts
}

/// The fixed-pitch fonts on this machine, sorted (`fdFixedPitchOnly`).
pub fn fixed_pitch_fonts() -> Vec<String> {
    let mut fonts: Vec<String> = platform_fonts()
        .into_iter()
        .filter(|(_, fixed)| *fixed)
        .map(|(n, _)| n)
        .collect();
    if fonts.is_empty() {
        fonts = ["Consolas", "Courier New", "Lucida Console", "monospace"]
            .map(String::from)
            .to_vec();
    }
    fonts.sort_by_key(|f| f.to_lowercase());
    fonts.dedup();
    fonts
}

/// The installed font families and whether each is fixed-pitch.
#[cfg(windows)]
fn platform_fonts() -> Vec<(String, bool)> {
    use std::ffi::c_void;
    #[repr(C)]
    struct LogFontW {
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u8,
        underline: u8,
        strike: u8,
        charset: u8,
        out_precision: u8,
        clip_precision: u8,
        quality: u8,
        pitch: u8,
        face: [u16; 32],
    }
    unsafe extern "system" {
        fn GetDC(h: *mut c_void) -> *mut c_void;
        fn ReleaseDC(h: *mut c_void, dc: *mut c_void) -> i32;
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn EnumFontFamiliesExW(
            hdc: *mut c_void,
            lf: *const LogFontW,
            proc_: unsafe extern "system" fn(*const LogFontW, *const c_void, u32, isize) -> i32,
            lparam: isize,
            flags: u32,
        ) -> i32;
    }
    unsafe extern "system" fn each(
        lf: *const LogFontW,
        _tm: *const c_void,
        _kind: u32,
        lparam: isize,
    ) -> i32 {
        crate::fault::callback(|| 0, || unsafe { family(lf, lparam) })
    }
    unsafe fn family(lf: *const LogFontW, lparam: isize) -> i32 {
        let out = unsafe { &mut *(lparam as *mut Vec<(String, bool)>) };
        let face = unsafe { &(*lf).face };
        let n = face.iter().position(|c| *c == 0).unwrap_or(32);
        let name = String::from_utf16_lossy(&face[..n]);
        // FIXED_PITCH in the low bits of the pitch and family.
        let fixed = unsafe { (*lf).pitch } & 3 == 1;
        // `@Font` is the vertical variant.
        if !name.starts_with('@') {
            out.push((name, fixed));
        }
        1
    }
    let mut out: Vec<(String, bool)> = Vec::new();
    let lf = LogFontW {
        height: 0,
        width: 0,
        escapement: 0,
        orientation: 0,
        weight: 0,
        italic: 0,
        underline: 0,
        strike: 0,
        charset: 1,
        out_precision: 0,
        clip_precision: 0,
        quality: 0,
        pitch: 0,
        face: [0; 32],
    };
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        EnumFontFamiliesExW(
            dc,
            &lf,
            each,
            &mut out as *mut Vec<(String, bool)> as isize,
            0,
        );
        ReleaseDC(std::ptr::null_mut(), dc);
    }
    out
}

#[cfg(not(windows))]
fn platform_fonts() -> Vec<(String, bool)> {
    let list = |pattern: &str| -> Vec<String> {
        let out = std::process::Command::new("fc-list")
            .args([pattern, "family"])
            .output();
        out.ok()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .filter_map(|l| l.split(',').next().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    };
    let mono = list(":spacing=mono");
    list(":")
        .into_iter()
        .map(|n| {
            let fixed = mono.contains(&n);
            (n, fixed)
        })
        .collect()
}

// ---- FontDialog --------------------------------------------------------------

crate::ccl_enum! {
    /// `FontDialog.Options`.
    pub enum FontDialogOption {
        Effects => "fdEffects",
        FixedPitchOnly => "fdFixedPitchOnly",
        ForceFontExist => "fdForceFontExist",
        NoFaceSel => "fdNoFaceSel",
        NoSizeSel => "fdNoSizeSel",
        NoStyleSel => "fdNoStyleSel",
        LimitSize => "fdLimitSize",
        ApplyButton => "fdApplyButton",
        TrueTypeOnly => "fdTrueTypeOnly",
        ScalableOnly => "fdScalableOnly",
        ShowHelp => "fdShowHelp",
    }
}
pub type FontDialogOptions = EnumSet<FontDialogOption>;

/// What the font dialog shows and allows (`FontDialog`'s properties).
#[derive(Clone, Debug)]
pub struct FontDialogParams {
    pub caption: String,
    pub options: FontDialogOptions,
    pub min_font_size: i32,
    pub max_font_size: i32,
    pub preview_text: String,
}

impl Default for FontDialogParams {
    fn default() -> Self {
        FontDialogParams {
            caption: "Font".into(),
            options: FontDialogOptions::of(&[FontDialogOption::Effects]),
            min_font_size: 0,
            max_font_size: 0,
            preview_text: String::new(),
        }
    }
}

/// `FontDialog`: a font, its style, size, effects and color.
#[derive(Debug)]
pub struct FontDialog {
    pub(crate) base: ComponentBase,
    pub(crate) font: Font,
    title: String,
    pub options: FontDialogOptions,
    /// `MinFontSize` / `MaxFontSize`: the sizes offered with `fdLimitSize`.
    pub min_font_size: i32,
    pub max_font_size: i32,
    /// `PreviewText`: the sample (empty: "AaBbYyZz 123").
    pub preview_text: String,
    /// `OnApplyClicked`: the Apply button (`fdApplyButton`); `Font` is the
    /// font shown.
    pub on_apply_clicked: Event<()>,
    pub on_show: Event<()>,
    pub on_close: Event<()>,
}

impl Default for FontDialog {
    fn default() -> Self {
        FontDialog {
            base: ComponentBase::default(),
            font: Font::default(),
            title: String::new(),
            options: FontDialogOptions::of(&[FontDialogOption::Effects]),
            min_font_size: 0,
            max_font_size: 0,
            preview_text: String::new(),
            on_apply_clicked: Event::new(),
            on_show: Event::new(),
            on_close: Event::new(),
        }
    }
}

impl FontDialog {
    /// `Font`: the initial font before `execute`, the chosen one after.
    pub fn font(&self) -> &Font {
        &self.font
    }
    pub fn font_mut(&mut self) -> &mut Font {
        &mut self.font
    }
    pub fn set_font(&mut self, f: Font) {
        self.font = f;
    }
    /// `Title`: the window caption (empty: "Font").
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn set_title(&mut self, s: impl Into<String>) {
        self.title = s.into();
    }
    pub fn params(&self) -> FontDialogParams {
        FontDialogParams {
            caption: if self.title.is_empty() {
                "Font".into()
            } else {
                self.title.clone()
            },
            options: self.options,
            min_font_size: self.min_font_size,
            max_font_size: self.max_font_size,
            preview_text: self.preview_text.clone(),
        }
    }
    pub fn execute(&mut self, app: &mut App) -> bool {
        crate::fire!(self.on_show, app, self, &mut ());
        let params = self.params();
        let initial = self.font.clone();
        // `OnApplyClicked` needs the dialog while the form runs.
        let cell = Rc::new(RefCell::new(std::mem::take(self)));
        let apply: Option<ApplyFn> =
            params
                .options
                .contains(FontDialogOption::ApplyButton)
                .then(|| {
                    let cell = cell.clone();
                    Rc::new(move |app: &mut App, f: &Font| {
                        let Ok(mut d) = cell.try_borrow_mut() else {
                            return;
                        };
                        d.font = f.clone();
                        let d = &mut *d;
                        crate::fire!(d.on_apply_clicked, app, d, &mut ());
                    }) as ApplyFn
                });
        let r = font_dialog_ex(app, &params, &initial, apply);
        std::mem::swap(self, &mut cell.borrow_mut());
        if let Some(f) = &r {
            self.font = f.clone();
        }
        crate::fire!(self.on_close, app, self, &mut ());
        r.is_some()
    }
}

crate::impl_component!(FontDialog, class = "FontDialog", base = base);
impl Component for FontDialog {}
crate::published! {
    impl FontDialog {
        @base base;
        Title: Str { get(s) s.title.clone(); set(s, v) s.title = v; }
        Font: Object (font);
        Options: Set { get(s) s.options; set(s, v) s.options = v; }
        MinFontSize: Int { get(s) s.min_font_size; set(s, v) s.min_font_size = v; }
        MaxFontSize: Int { get(s) s.max_font_size; set(s, v) s.max_font_size = v; }
        PreviewText: Str { get(s) s.preview_text.clone(); set(s, v) s.preview_text = v; }
        // The names of older forms; `Font.Name` / `Font.Size` now.
        #[nostore] FontName: Str { get(s) s.font.name.clone(); set(s, v) s.font.name = v; }
        #[nostore] FontSize: Int { get(s) s.font.size as i64; set(s, v) s.font.size = v; }
        OnApplyClicked: Event (on_apply_clicked);
        OnShow: Event (on_show);
        OnClose: Event (on_close);
    }
}

const SIZES: [i32; 16] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72];
const STYLES: [&str; 4] = ["Regular", "Italic", "Bold", "Bold Italic"];

/// The font dialog's Apply button: gets the font shown.
pub type ApplyFn = Rc<dyn Fn(&mut App, &Font)>;

/// The font dialog: the chosen font, `None` when canceled.
pub fn font_dialog(app: &mut App, caption: &str, initial: &Font) -> Option<Font> {
    font_dialog_ex(
        app,
        &FontDialogParams {
            caption: caption.to_string(),
            ..Default::default()
        },
        initial,
        None,
    )
}

/// The font dialog with its options; `apply` runs for the Apply button.
pub fn font_dialog_ex(
    app: &mut App,
    params: &FontDialogParams,
    initial: &Font,
    apply: Option<ApplyFn>,
) -> Option<Font> {
    let opts = params.options;
    let f = dialog_form(app, &params.caption, 480, 410);
    let fonts = Rc::new(if opts.contains(FontDialogOption::FixedPitchOnly) {
        fixed_pitch_fonts()
    } else {
        system_fonts()
    });
    let limit = opts.contains(FontDialogOption::LimitSize)
        && (params.min_font_size > 0 || params.max_font_size > 0);
    let (lo, hi) = if limit {
        (
            params.min_font_size.max(1),
            if params.max_font_size > 0 {
                params.max_font_size
            } else {
                500
            },
        )
    } else {
        (1, 500)
    };
    let sizes_list: Vec<i32> = SIZES
        .iter()
        .copied()
        .filter(|s| (lo..=hi).contains(s))
        .collect();
    let state = Rc::new(RefCell::new(initial.clone()));
    if state.borrow().size <= 0 {
        state.borrow_mut().size = 10;
    }
    let s = state.borrow().size.clamp(lo, hi.max(lo));
    state.borrow_mut().size = s;
    let effects = opts.contains(FontDialogOption::Effects);
    label(app, f, "&Font:", 12, 10);
    let filter = edit(app, f, &initial.name, Rect::bounds(12, 28, 200, 23));
    let names = app.create_control::<ListBox>(Some(f), f);
    app[names].ctl.set_bounds(12, 54, 200, 160);
    label(app, f, "Font st&yle:", 224, 10);
    let styles = app.create_control::<ListBox>(Some(f), f);
    app[styles]
        .items_mut()
        .set_from_vec(STYLES.map(String::from).to_vec());
    app[styles].ctl.set_bounds(224, 28, 130, 186);
    label(app, f, "&Size:", 366, 10);
    let size_edit = edit(app, f, &s.to_string(), Rect::bounds(366, 28, 100, 23));
    let sizes = app.create_control::<ListBox>(Some(f), f);
    app[sizes]
        .items_mut()
        .set_from_vec(sizes_list.iter().map(|s| s.to_string()).collect());
    app[sizes].ctl.set_bounds(366, 54, 100, 160);
    if opts.contains(FontDialogOption::NoFaceSel) {
        app[filter].ctl.set_enabled(false);
        app[names].ctl.set_enabled(false);
    }
    if opts.contains(FontDialogOption::NoStyleSel) {
        app[styles].ctl.set_enabled(false);
    }
    if opts.contains(FontDialogOption::NoSizeSel) {
        app[size_edit].ctl.set_enabled(false);
        app[sizes].ctl.set_enabled(false);
    }
    let effect_controls = effects.then(|| {
        let underline = check(
            app,
            f,
            "&Underline",
            initial.style.contains(FontStyle::Underline),
            12,
            224,
            120,
        );
        let strike = check(
            app,
            f,
            "Stri&keout",
            initial.style.contains(FontStyle::StrikeOut),
            12,
            248,
            120,
        );
        label(app, f, "&Color:", 150, 227);
        let color = app.create_control::<crate::colorbox::ColorBox>(Some(f), f);
        app[color].ctl.set_bounds(150, 244, 160, 23);
        app[color].set_selected(if initial.color == Color::DEFAULT {
            Color::BLACK
        } else {
            initial.color
        });
        (underline, strike, color)
    });
    label(app, f, "Sample:", 12, 280);
    let sample = app.create_control::<crate::extctrls::PaintBox>(Some(f), f);
    app[sample].ctl.set_bounds(12, 298, 454, 60);
    {
        let state = state.clone();
        let text = if params.preview_text.is_empty() {
            "AaBbYyZz 123".to_string()
        } else {
            params.preview_text.clone()
        };
        app[sample].on_paint = Some(Rc::new(
            move |c: &mut dyn Canvas, info: &crate::controls::PaintInfo| {
                let r = info.client;
                c.fill_rect(r, Color::WINDOW);
                c.frame_rect(r, Color::Rgb(160, 160, 160));
                let f = state.borrow().clone();
                c.text_rect(
                    r,
                    &text,
                    &f,
                    if f.color == Color::DEFAULT {
                        Color::WINDOW_TEXT
                    } else {
                        f.color
                    },
                    Alignment::Center,
                    TextLayout::Center,
                );
            },
        ));
    }
    let ok = button(
        app,
        f,
        "OK",
        if apply.is_some() { 212 } else { 300 },
        370,
        80,
        ModalResult::None,
    );
    app[ok].default = true;
    button(
        app,
        f,
        "Cancel",
        if apply.is_some() { 300 } else { 388 },
        370,
        80,
        ModalResult::Cancel,
    );
    if let Some(apply) = apply {
        let b = button(app, f, "&Apply", 388, 370, 80, ModalResult::None);
        let state = state.clone();
        app[b].ctl.on_click.set(move |app, _, _| {
            let font = state.borrow().clone();
            apply(app, &font);
        });
    }
    {
        // `fdForceFontExist`: only a font of the list.
        let (state, fonts) = (state.clone(), fonts.clone());
        let force = opts.contains(FontDialogOption::ForceFontExist);
        app[ok].ctl.on_click.set(move |app, _, _| {
            let name = state.borrow().name.clone();
            if force && !fonts.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                app.message_dlg(
                    "Font",
                    &format!("There is no font named \"{name}\"."),
                    MsgDlgType::Warning,
                    MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                );
                return;
            }
            if let Some(fm) = app.form_mut(f) {
                fm.set_modal_result(ModalResult::Ok);
            }
        });
    }
    // Fills the lists from the state (and the filter).
    let refresh = {
        let (state, fonts, sizes_list) = (state.clone(), fonts.clone(), sizes_list.clone());
        Rc::new(move |app: &mut App| {
            let q = app[filter].text().to_lowercase();
            let shown: Vec<String> = fonts
                .iter()
                .filter(|n| {
                    q.is_empty()
                        || n.to_lowercase().starts_with(&q)
                        || n.eq_ignore_ascii_case(&state.borrow().name)
                })
                .cloned()
                .collect();
            let at = shown
                .iter()
                .position(|n| n.eq_ignore_ascii_case(&state.borrow().name))
                .map_or(-1, |i| i as i32);
            if app[names].items().to_vec() != shown {
                app[names].items_mut().set_from_vec(shown);
            }
            app[names].set_item_index(at);
            let st = &state.borrow().style;
            let si = usize::from(st.contains(FontStyle::Italic))
                + 2 * usize::from(st.contains(FontStyle::Bold));
            app[styles].set_item_index(si as i32);
            let size = state.borrow().size;
            app[sizes].set_item_index(
                sizes_list
                    .iter()
                    .position(|s| *s == size)
                    .map_or(-1, |i| i as i32),
            );
            if let Some(c) = app.control_mut(sample.id()) {
                c.ctl_mut().invalidate();
            }
        })
    };
    {
        let (state, refresh) = (state.clone(), refresh.clone());
        app[names].on_selection_change.set(move |app, sender, _| {
            let Some(name) = sender
                .as_any()
                .downcast_ref::<ListBox>()
                .and_then(|l| l.selected_text().map(str::to_string))
            else {
                return;
            };
            state.borrow_mut().name = name;
            let r = refresh.clone();
            app.defer_until_back(sender.base().id(), move |app| r(app));
        });
    }
    {
        let refresh = refresh.clone();
        app[filter].on_change.set(move |app, sender, _| {
            let r = refresh.clone();
            app.defer_until_back(sender.base().id(), move |app| r(app));
        });
    }
    {
        let (state, refresh) = (state.clone(), refresh.clone());
        app[styles].on_selection_change.set(move |app, sender, _| {
            let i = sender
                .as_any()
                .downcast_ref::<ListBox>()
                .map_or(0, |l| l.item_index().max(0)) as usize;
            let mut s = state.borrow_mut();
            let keep: Vec<FontStyle> = [FontStyle::Underline, FontStyle::StrikeOut]
                .into_iter()
                .filter(|x| s.style.contains(*x))
                .collect();
            let mut all = keep;
            if i & 1 == 1 {
                all.push(FontStyle::Italic);
            }
            if i & 2 == 2 {
                all.push(FontStyle::Bold);
            }
            s.style = EnumSet::of(&all);
            drop(s);
            let r = refresh.clone();
            app.defer_until_back(sender.base().id(), move |app| r(app));
        });
    }
    {
        let (state, refresh) = (state.clone(), refresh.clone());
        app[sizes].on_selection_change.set(move |app, sender, _| {
            let Some(v) = sender
                .as_any()
                .downcast_ref::<ListBox>()
                .and_then(|l| l.selected_text().and_then(|t| t.parse::<i32>().ok()))
            else {
                return;
            };
            state.borrow_mut().size = v;
            let r = refresh.clone();
            app.defer_until_back(sender.base().id(), move |app| {
                app[size_edit].set_text(v.to_string());
                r(app);
            });
        });
    }
    {
        let (state, refresh) = (state.clone(), refresh.clone());
        app[size_edit].on_change.set(move |app, sender, _| {
            if let Some(v) = sender
                .as_any()
                .downcast_ref::<Edit>()
                .and_then(|e| e.text().trim().parse::<i32>().ok())
                .filter(|v| (lo..=hi).contains(v))
            {
                state.borrow_mut().size = v;
                let r = refresh.clone();
                app.defer_until_back(sender.base().id(), move |app| r(app));
            }
        });
    }
    if let Some((underline, strike, color)) = effect_controls {
        for (c, style) in [
            (underline, FontStyle::Underline),
            (strike, FontStyle::StrikeOut),
        ] {
            let (state, refresh) = (state.clone(), refresh.clone());
            app[c].on_change.set(move |app, sender, _| {
                let on = sender
                    .as_any()
                    .downcast_ref::<CheckBox>()
                    .is_some_and(|c| c.checked());
                let mut s = state.borrow_mut();
                let mut all: Vec<FontStyle> = [
                    FontStyle::Bold,
                    FontStyle::Italic,
                    FontStyle::Underline,
                    FontStyle::StrikeOut,
                ]
                .into_iter()
                .filter(|x| s.style.contains(*x) && *x != style)
                .collect();
                if on {
                    all.push(style);
                }
                s.style = EnumSet::of(&all);
                drop(s);
                let r = refresh.clone();
                app.defer_until_back(sender.base().id(), move |app| r(app));
            });
        }
        let (state, refresh) = (state.clone(), refresh.clone());
        app[color].on_change.set(move |app, sender, _| {
            if let Some(c) = sender
                .as_any()
                .downcast_ref::<crate::colorbox::ColorBox>()
                .map(|c| c.selected())
            {
                state.borrow_mut().color = c;
            }
            let r = refresh.clone();
            app.defer_until_back(sender.base().id(), move |app| r(app));
        });
    }
    refresh(app);
    app.sync();
    let r = app.show_modal(f);
    app.destroy(f);
    (r == ModalResult::Ok).then(|| state.borrow().clone())
}

// ---- FindDialog, ReplaceDialog ------------------------------------------------

crate::ccl_enum! {
    /// `Options` of the find and replace dialogs (and what they report).
    pub enum FindOption {
        Down => "frDown",
        MatchCase => "frMatchCase",
        WholeWord => "frWholeWord",
        FindNext => "frFindNext",
        Replace => "frReplace",
        ReplaceAll => "frReplaceAll",
        HideMatchCase => "frHideMatchCase",
        HideWholeWord => "frHideWholeWord",
        HideUpDown => "frHideUpDown",
    }
}
pub type FindOptions = EnumSet<FindOption>;

/// `FindDialog` (and, with `replace`, `ReplaceDialog`): stays open; Find
/// Next fires `OnFind`, Replace and Replace All fire `OnReplace` with
/// `FindText`, `ReplaceText` and the `Options`.
#[derive(Debug)]
pub struct FindDialog {
    pub(crate) base: ComponentBase,
    pub find_text: String,
    pub replace_text: String,
    pub options: FindOptions,
    /// `Title`: the caption (empty: "Find" / "Replace").
    pub title: String,
    /// `Position` (`Left`, `Top`): where the dialog appears, in screen
    /// coordinates (`None`: beside the main form).
    pub position: Option<Point>,
    replace: bool,
    form: Option<ComponentId>,
    pub on_find: Event<()>,
    pub on_replace: Event<()>,
    pub on_close: Event<()>,
}

impl Default for FindDialog {
    fn default() -> Self {
        FindDialog {
            base: ComponentBase::default(),
            find_text: String::new(),
            replace_text: String::new(),
            options: FindOptions::of(&[FindOption::Down]),
            title: String::new(),
            position: None,
            replace: false,
            form: None,
            on_find: Event::new(),
            on_replace: Event::new(),
            on_close: Event::new(),
        }
    }
}

impl FindDialog {
    /// Shows the dialog (or brings it forward).
    pub fn execute(&mut self, app: &mut App) -> bool {
        if let Some(f) = self.form.filter(|f| app.exists(*f)) {
            app.show_form(f);
            return true;
        }
        let me = self.base.id();
        let h = if self.replace { 200 } else { 150 };
        let f = dialog_form(
            app,
            or_default(&self.title, if self.replace { "Replace" } else { "Find" }),
            430,
            h,
        );
        place_at(app, f, self.position);
        label(app, f, "Fi&nd what:", 12, 16);
        let what = edit(app, f, &self.find_text, Rect::bounds(100, 12, 220, 23));
        let with = self.replace.then(|| {
            label(app, f, "Re&place with:", 12, 48);
            edit(app, f, &self.replace_text, Rect::bounds(100, 44, 220, 23))
        });
        let y = if self.replace { 84 } else { 52 };
        let case = (!self.options.contains(FindOption::HideMatchCase)).then(|| {
            check(
                app,
                f,
                "Match &case",
                self.options.contains(FindOption::MatchCase),
                12,
                y,
                140,
            )
        });
        let word = (!self.options.contains(FindOption::HideWholeWord)).then(|| {
            check(
                app,
                f,
                "Match &whole word only",
                self.options.contains(FindOption::WholeWord),
                12,
                y + 24,
                180,
            )
        });
        let down = (!self.options.contains(FindOption::HideUpDown) && !self.replace).then(|| {
            let up = radio(
                app,
                f,
                "&Up",
                !self.options.contains(FindOption::Down),
                200,
                y,
                60,
            );
            let _ = up;
            radio(
                app,
                f,
                "&Down",
                self.options.contains(FindOption::Down),
                260,
                y,
                70,
            )
        });
        // Reads the controls into the dialog, then fires.
        let read = move |app: &mut App, extra: Option<FindOption>| {
            let text = app[what].text().to_string();
            let rep = with.map(|w| app[w].text().to_string());
            let flags: Vec<FindOption> = [
                (
                    case.is_some_and(|c| app[c].checked()),
                    FindOption::MatchCase,
                ),
                (
                    word.is_some_and(|c| app[c].checked()),
                    FindOption::WholeWord,
                ),
                (down.is_none_or(|d| app[d].checked()), FindOption::Down),
            ]
            .into_iter()
            .filter(|(on, _)| *on)
            .map(|(_, o)| o)
            .chain(extra)
            .collect();
            let apply = move |d: &mut FindDialog| {
                d.find_text = text;
                if let Some(r) = rep {
                    d.replace_text = r;
                }
                let hide: Vec<FindOption> = [
                    FindOption::HideMatchCase,
                    FindOption::HideWholeWord,
                    FindOption::HideUpDown,
                ]
                .into_iter()
                .filter(|o| d.options.contains(*o))
                .collect();
                d.options = FindOptions::of(&flags.iter().copied().chain(hide).collect::<Vec<_>>());
            };
            let replacing = matches!(
                extra,
                Some(FindOption::Replace) | Some(FindOption::ReplaceAll)
            );
            // The events' sender is the dialog component itself.
            if app.get::<ReplaceDialog>(me).is_some() {
                app.with_taken_as::<ReplaceDialog, _>(me, |app, r| {
                    apply(&mut r.dlg);
                    if replacing {
                        crate::fire!(r.dlg.on_replace, app, r, &mut ());
                    } else {
                        crate::fire!(r.dlg.on_find, app, r, &mut ());
                    }
                });
            } else {
                app.with_taken_as::<FindDialog, _>(me, |app, d| {
                    apply(d);
                    if replacing {
                        crate::fire!(d.on_replace, app, d, &mut ());
                    } else {
                        crate::fire!(d.on_find, app, d, &mut ());
                    }
                });
            }
        };
        let read = Rc::new(read);
        let buttons: Vec<(&str, Option<FindOption>)> = if self.replace {
            vec![
                ("&Find Next", Some(FindOption::FindNext)),
                ("&Replace", Some(FindOption::Replace)),
                ("Replace &All", Some(FindOption::ReplaceAll)),
            ]
        } else {
            vec![("&Find Next", Some(FindOption::FindNext))]
        };
        for (i, (caption, opt)) in buttons.into_iter().enumerate() {
            let b = button(
                app,
                f,
                caption,
                330,
                10 + i as i32 * 32,
                88,
                ModalResult::None,
            );
            if i == 0 {
                app[b].default = true;
            }
            let read = read.clone();
            app[b].ctl.on_click.set(move |app, _, _| read(app, opt));
        }
        let close = button(app, f, "Cancel", 330, h - 70, 88, ModalResult::None);
        app[close].cancel = true;
        app[close].ctl.on_click.set(move |app, _, _| {
            app.defer_until_back(me, move |app| {
                let form = app
                    .get::<FindDialog>(me)
                    .and_then(|d| d.form)
                    .or_else(|| app.get::<ReplaceDialog>(me).and_then(|d| d.dlg.form));
                if let Some(form) = form {
                    app.destroy(form);
                }
                if app.get::<ReplaceDialog>(me).is_some() {
                    app.with_taken_as::<ReplaceDialog, _>(me, |app, r| {
                        r.dlg.form = None;
                        crate::fire!(r.dlg.on_close, app, r, &mut ());
                    });
                } else {
                    app.with_taken_as::<FindDialog, _>(me, |app, d| {
                        d.form = None;
                        crate::fire!(d.on_close, app, d, &mut ());
                    });
                }
            });
        });
        self.form = Some(f);
        app.show_form(f);
        app.set_focus(what.id());
        true
    }
    /// `CloseDialog`.
    pub fn close_dialog(&mut self, app: &mut App) {
        if let Some(f) = self.form.take() {
            app.destroy(f);
        }
    }
    /// Whether the dialog is showing.
    pub fn is_open(&self, app: &App) -> bool {
        self.form.is_some_and(|f| app.exists(f))
    }
    /// `Position`: where the dialog appears (moves it when open).
    pub fn set_position(&mut self, app: &mut App, p: Option<Point>) {
        self.position = p;
        if let Some(f) = self.form.filter(|f| app.exists(*f)) {
            place_at(app, f, p);
        }
    }
}

crate::impl_component!(FindDialog, class = "FindDialog", base = base);
impl Component for FindDialog {}
crate::published! {
    impl FindDialog {
        @base base;
        FindText: Str { get(s) s.find_text.clone(); set(s, v) s.find_text = v; }
        ReplaceText: Str { get(s) s.replace_text.clone(); set(s, v) s.replace_text = v; }
        Options: Set { get(s) s.options; set(s, v) s.options = v; }
        Title: Str { get(s) s.title.clone(); set(s, v) s.title = v; }
        Left: Int { get(s) s.position.map_or(-1, |p| p.x); set(s, v) s.position = if v < 0 { None } else { Some(Point::new(v, s.position.map_or(0, |p| p.y))) }; }
        Top: Int { get(s) s.position.map_or(-1, |p| p.y); set(s, v) s.position = if v < 0 { None } else { Some(Point::new(s.position.map_or(0, |p| p.x), v)) }; }
        OnFind: Event (on_find);
        OnReplace: Event (on_replace);
        OnClose: Event (on_close);
    }
}

/// `ReplaceDialog`.
#[derive(Debug)]
pub struct ReplaceDialog {
    /// The find dialog it is (`ReplaceText`, `OnReplace`, ...).
    pub dlg: FindDialog,
}

impl Default for ReplaceDialog {
    fn default() -> Self {
        ReplaceDialog {
            dlg: FindDialog {
                replace: true,
                ..FindDialog::default()
            },
        }
    }
}

impl ReplaceDialog {
    pub fn execute(&mut self, app: &mut App) -> bool {
        self.dlg.execute(app)
    }
}

crate::impl_component!(ReplaceDialog, class = "ReplaceDialog", base = dlg.base);
impl Component for ReplaceDialog {}
crate::published! { impl ReplaceDialog { @base dlg; } }

// ---- PrintDialog, PrinterSetupDialog, PageSetupDialog -------------------------------

crate::ccl_enum! {
    /// `PrintRange`.
    #[derive(Default)]
    pub enum PrintRange {
        #[default]
        AllPages => "prAllPages",
        PageNums => "prPageNums",
        Selection => "prSelection",
    }
}

crate::ccl_enum! {
    /// `PrintDialog.Options`.
    pub enum PrintDialogOption {
        PrintToFile => "poPrintToFile",
        PageNums => "poPageNums",
        Selection => "poSelection",
        Warning => "poWarning",
        Help => "poHelp",
        DisablePrintToFile => "poDisablePrintToFile",
    }
}
pub type PrintDialogOptions = EnumSet<PrintDialogOption>;

/// The entry of the printer list that saves a PDF file.
pub const SAVE_AS_PDF: &str = "Save as PDF file";

/// `PrintDialog`: the printer, copies and pages; `execute` sets up
/// `printer()` (a PDF file, when chosen, asked for here).
#[derive(Debug)]
pub struct PrintDialog {
    pub(crate) base: ComponentBase,
    pub copies: u32,
    pub from_page: u32,
    pub to_page: u32,
    pub min_page: u32,
    pub max_page: u32,
    pub print_range: PrintRange,
    pub collate: bool,
    /// `Title`: the caption (empty: "Print").
    pub title: String,
    /// `Options`: `poPrintToFile` shows "Print to file", `poSelection`
    /// offers the selection, `poDisablePrintToFile` grays the check box.
    pub options: PrintDialogOptions,
    /// `PrintToFile`: the "Print to file" check box (a PDF file is asked
    /// for, as with the "Save as PDF" printer).
    pub print_to_file: bool,
}

impl Default for PrintDialog {
    fn default() -> Self {
        PrintDialog {
            base: ComponentBase::default(),
            copies: 1,
            from_page: 1,
            to_page: 1,
            min_page: 1,
            max_page: 9999,
            print_range: PrintRange::AllPages,
            collate: false,
            title: String::new(),
            options: PrintDialogOptions::empty(),
            print_to_file: false,
        }
    }
}

impl PrintDialog {
    pub fn execute(&mut self, app: &mut App) -> bool {
        let f = dialog_form(app, or_default(&self.title, "Print"), 420, 270);
        let (names, index) = printer(|p| {
            p.refresh();
            (p.printers().to_vec(), p.printer_index())
        });
        let mut items = names.clone();
        items.push(SAVE_AS_PDF.into());
        label(app, f, "&Printer:", 12, 16);
        let which = combo(
            app,
            f,
            items,
            if index < 0 { names.len() as i32 } else { index },
            Rect::bounds(80, 12, 320, 23),
        );
        label(app, f, "&Copies:", 12, 52);
        let copies = edit(
            app,
            f,
            &self.copies.to_string(),
            Rect::bounds(80, 48, 60, 23),
        );
        let collate = check(app, f, "C&ollate", self.collate, 160, 50, 100);
        label(app, f, "Print range", 12, 86);
        let all = radio(
            app,
            f,
            "&All pages",
            self.print_range == PrintRange::AllPages,
            24,
            106,
            120,
        );
        let some = radio(
            app,
            f,
            "Pa&ges",
            self.print_range == PrintRange::PageNums,
            24,
            132,
            70,
        );
        let from = edit(
            app,
            f,
            &self.from_page.to_string(),
            Rect::bounds(100, 130, 50, 23),
        );
        label(app, f, "to", 158, 134);
        let to = edit(
            app,
            f,
            &self.to_page.to_string(),
            Rect::bounds(178, 130, 50, 23),
        );
        let _ = all;
        let selection = self
            .options
            .contains(PrintDialogOption::Selection)
            .then(|| {
                radio(
                    app,
                    f,
                    "&Selection",
                    self.print_range == PrintRange::Selection,
                    24,
                    158,
                    120,
                )
            });
        let to_file = self
            .options
            .contains(PrintDialogOption::PrintToFile)
            .then(|| {
                let c = check(app, f, "Print to fi&le", self.print_to_file, 260, 50, 140);
                if self.options.contains(PrintDialogOption::DisablePrintToFile) {
                    app[c].ctl.set_enabled(false);
                }
                c
            });
        button(app, f, "OK", 236, 196, 80, ModalResult::Ok);
        button(app, f, "Cancel", 324, 196, 80, ModalResult::Cancel);
        app.sync();
        let r = app.show_modal(f);
        let ok = r == ModalResult::Ok;
        if ok {
            self.copies = app[copies].text().trim().parse().unwrap_or(1).max(1);
            self.collate = app[collate].checked();
            self.print_range = if app[some].checked() {
                PrintRange::PageNums
            } else if selection.is_some_and(|s| app[s].checked()) {
                PrintRange::Selection
            } else {
                PrintRange::AllPages
            };
            self.print_to_file = to_file.is_some_and(|c| app[c].checked());
            // `clamp` panics on an inverted range (`MinPage` > `MaxPage`).
            let max_page = self.max_page.max(self.min_page);
            self.from_page = app[from]
                .text()
                .trim()
                .parse()
                .unwrap_or(self.min_page)
                .clamp(self.min_page, max_page);
            self.to_page = app[to]
                .text()
                .trim()
                .parse()
                .unwrap_or(max_page)
                .clamp(self.from_page, max_page);
        }
        let chosen = app[which].item_index();
        app.destroy(f);
        if !ok {
            return false;
        }
        let pdf = chosen < 0 || chosen as usize >= names.len() || self.print_to_file;
        let file = if pdf {
            let dlg = app.create::<crate::dialogs::SaveDialog>(None);
            app[dlg].dlg.filter = "PDF documents (*.pdf)|*.pdf".into();
            app[dlg].dlg.default_ext = "pdf".into();
            let f = app
                .with_taken_as::<crate::dialogs::SaveDialog, _>(dlg, |app, d| {
                    d.execute(app).then(|| d.dlg.file_name.clone())
                })
                .flatten();
            app.destroy(dlg);
            match f {
                Some(f) => Some(std::path::PathBuf::from(f)),
                None => return false,
            }
        } else {
            None
        };
        let copies = self.copies;
        printer(|p| {
            if !pdf {
                p.set_printer_index(chosen);
            }
            p.set_output_file(file);
            p.copies = copies;
        });
        true
    }
}

crate::impl_component!(PrintDialog, class = "PrintDialog", base = base);
impl Component for PrintDialog {}
crate::published! {
    impl PrintDialog {
        @base base;
        Copies: Int { get(s) s.copies as i64; set(s, v) s.copies = u32::max(v, 1); }
        FromPage: Int { get(s) s.from_page as i64; set(s, v) s.from_page = u32::max(v, 1); }
        ToPage: Int { get(s) s.to_page as i64; set(s, v) s.to_page = u32::max(v, 1); }
        MinPage: Int { get(s) s.min_page as i64; set(s, v) s.min_page = u32::max(v, 1); }
        MaxPage: Int { get(s) s.max_page as i64; set(s, v) s.max_page = u32::max(v, 1); }
        PrintRange: Ident { get(s) s.print_range; set(s, v) s.print_range = v; }
        Collate: Bool { get(s) s.collate; set(s, v) s.collate = v; }
        Title: Str { get(s) s.title.clone(); set(s, v) s.title = v; }
        Options: Set { get(s) s.options; set(s, v) s.options = v; }
        PrintToFile: Bool { get(s) s.print_to_file; set(s, v) s.print_to_file = v; }
    }
}

/// `PrinterSetupDialog`: the printer, the paper and the orientation.
#[derive(Debug, Default)]
pub struct PrinterSetupDialog {
    pub(crate) base: ComponentBase,
    /// `Title`: the caption (empty: "Print Setup").
    pub title: String,
}

/// The paper and orientation part of the setup dialogs: the controls.
fn paper_controls(
    app: &mut App,
    f: ComponentId,
    y: i32,
) -> (Handle<ComboBox>, Handle<RadioButton>, Handle<RadioButton>) {
    let papers = [
        PaperSize::A4,
        PaperSize::Letter,
        PaperSize::Legal,
        PaperSize::A5,
        PaperSize::A3,
    ];
    let (paper, orient) = printer(|p| (p.paper, p.orientation));
    label(app, f, "Pa&per:", 12, y + 4);
    let names: Vec<String> = papers
        .iter()
        .map(|p| {
            let (w, h) = p.points();
            format!(
                "{} ({} x {} mm)",
                p.ident().trim_start_matches("ps"),
                w * 254 / 720,
                h * 254 / 720
            )
        })
        .collect();
    let c = combo(
        app,
        f,
        names,
        papers.iter().position(|p| *p == paper).unwrap_or(0) as i32,
        Rect::bounds(100, y, 250, 23),
    );
    label(app, f, "Orientation:", 12, y + 40);
    let port = radio(
        app,
        f,
        "P&ortrait",
        orient == PrinterOrientation::Portrait,
        100,
        y + 38,
        90,
    );
    let land = radio(
        app,
        f,
        "&Landscape",
        orient == PrinterOrientation::Landscape,
        200,
        y + 38,
        110,
    );
    (c, port, land)
}

fn apply_paper(app: &App, c: Handle<ComboBox>, land: Handle<RadioButton>) {
    let papers = [
        PaperSize::A4,
        PaperSize::Letter,
        PaperSize::Legal,
        PaperSize::A5,
        PaperSize::A3,
    ];
    let i = app[c].item_index().max(0) as usize;
    let landscape = app[land].checked();
    printer(|p| {
        p.paper = papers[i.min(papers.len() - 1)];
        p.orientation = if landscape {
            PrinterOrientation::Landscape
        } else {
            PrinterOrientation::Portrait
        };
    });
}

impl PrinterSetupDialog {
    pub fn execute(&mut self, app: &mut App) -> bool {
        let f = dialog_form(app, or_default(&self.title, "Print Setup"), 400, 210);
        let (names, index) = printer(|p| (p.printers().to_vec(), p.printer_index()));
        label(app, f, "&Printer:", 12, 16);
        let which = combo(app, f, names, index, Rect::bounds(100, 12, 280, 23));
        let (paper, _, land) = paper_controls(app, f, 50);
        button(app, f, "OK", 216, 140, 80, ModalResult::Ok);
        button(app, f, "Cancel", 304, 140, 80, ModalResult::Cancel);
        app.sync();
        let ok = app.show_modal(f) == ModalResult::Ok;
        if ok {
            let i = app[which].item_index();
            printer(|p| p.set_printer_index(i));
            apply_paper(app, paper, land);
        }
        app.destroy(f);
        ok
    }
}

crate::impl_component!(
    PrinterSetupDialog,
    class = "PrinterSetupDialog",
    base = base
);
impl Component for PrinterSetupDialog {}
crate::published! {
    impl PrinterSetupDialog {
        @base base;
        Title: Str { get(s) s.title.clone(); set(s, v) s.title = v; }
    }
}

crate::ccl_enum! {
    /// `PageSetupDialog.Units`: how the margins are shown in the dialog
    /// (they are kept in points).
    #[derive(Default)]
    pub enum PageMeasureUnits {
        #[default]
        Default => "pmDefault",
        Millimeters => "pmMillimeters",
        Inches => "pmInches",
    }
}

crate::ccl_enum! {
    /// `PageSetupDialog.Options`.
    pub enum PageSetupDialogOption {
        DisableMargins => "psoDisableMargins",
        DisableOrientation => "psoDisableOrientation",
        DisablePaper => "psoDisablePaper",
        DisablePrinter => "psoDisablePrinter",
        MinMargins => "psoMinMargins",
    }
}
pub type PageSetupDialogOptions = EnumSet<PageSetupDialogOption>;

/// `PageSetupDialog`: the paper, the orientation and the margins (in
/// points; the program draws within them).
#[derive(Debug)]
pub struct PageSetupDialog {
    pub(crate) base: ComponentBase,
    pub margin_left: i32,
    pub margin_top: i32,
    pub margin_right: i32,
    pub margin_bottom: i32,
    /// `MinMarginLeft` ... (points): with `psoMinMargins`, smaller margins
    /// typed in are raised to these.
    pub min_margin_left: i32,
    pub min_margin_top: i32,
    pub min_margin_right: i32,
    pub min_margin_bottom: i32,
    pub units: PageMeasureUnits,
    pub options: PageSetupDialogOptions,
    /// `Title`: the caption (empty: "Page Setup").
    pub title: String,
}

impl Default for PageSetupDialog {
    fn default() -> Self {
        PageSetupDialog {
            base: ComponentBase::default(),
            margin_left: 72,
            margin_top: 72,
            margin_right: 72,
            margin_bottom: 72,
            min_margin_left: 0,
            min_margin_top: 0,
            min_margin_right: 0,
            min_margin_bottom: 0,
            units: PageMeasureUnits::Default,
            options: PageSetupDialogOptions::empty(),
            title: String::new(),
        }
    }
}

impl PageSetupDialog {
    /// The printable area of a page within the margins (points).
    pub fn page_rect(&self) -> Rect {
        let (w, h) = printer(|p| (p.page_width(), p.page_height()));
        Rect::new(
            self.margin_left,
            self.margin_top,
            w - self.margin_right,
            h - self.margin_bottom,
        )
    }
    pub fn execute(&mut self, app: &mut App) -> bool {
        let f = dialog_form(app, or_default(&self.title, "Page Setup"), 400, 250);
        let (paper, port, land) = paper_controls(app, f, 12);
        if self.options.contains(PageSetupDialogOption::DisablePaper) {
            app[paper].ctl.set_enabled(false);
        }
        if self
            .options
            .contains(PageSetupDialogOption::DisableOrientation)
        {
            app[port].ctl.set_enabled(false);
            app[land].ctl.set_enabled(false);
        }
        let inches = self.units == PageMeasureUnits::Inches;
        label(
            app,
            f,
            if inches {
                "Margins (inches):"
            } else {
                "Margins (mm):"
            },
            12,
            96,
        );
        let shown = |pt: i32| {
            if inches {
                format!("{}", (pt as f64 / 72.0 * 100.0).round() / 100.0)
            } else {
                (pt * 254 / 720).to_string()
            }
        };
        let fields = [
            ("Left", self.margin_left, 100, 116),
            ("Right", self.margin_right, 250, 116),
            ("Top", self.margin_top, 100, 148),
            ("Bottom", self.margin_bottom, 250, 148),
        ];
        let mut edits = Vec::new();
        for (name, v, x, y) in fields {
            label(app, f, name, x - 50, y + 4);
            let e = edit(app, f, &shown(v), Rect::bounds(x, y, 60, 23));
            if self.options.contains(PageSetupDialogOption::DisableMargins) {
                app[e].ctl.set_enabled(false);
            }
            edits.push(e);
        }
        button(app, f, "OK", 216, 186, 80, ModalResult::Ok);
        button(app, f, "Cancel", 304, 186, 80, ModalResult::Cancel);
        app.sync();
        let ok = app.show_modal(f) == ModalResult::Ok;
        if ok {
            apply_paper(app, paper, land);
            let per_unit = if inches { 72.0 } else { 720.0 / 254.0 };
            let min = self.options.contains(PageSetupDialogOption::MinMargins);
            let pt = |app: &App, e: Handle<Edit>, old: i32, lo: i32| {
                let v = app[e]
                    .text()
                    .trim()
                    .parse::<f64>()
                    .map_or(old, |v| (v * per_unit).round() as i32);
                if min { v.max(lo) } else { v }
            };
            self.margin_left = pt(app, edits[0], self.margin_left, self.min_margin_left);
            self.margin_right = pt(app, edits[1], self.margin_right, self.min_margin_right);
            self.margin_top = pt(app, edits[2], self.margin_top, self.min_margin_top);
            self.margin_bottom = pt(app, edits[3], self.margin_bottom, self.min_margin_bottom);
        }
        app.destroy(f);
        ok
    }
}

crate::impl_component!(PageSetupDialog, class = "PageSetupDialog", base = base);
impl Component for PageSetupDialog {}
crate::published! {
    impl PageSetupDialog {
        @base base;
        MarginLeft: Int { get(s) s.margin_left as i64; set(s, v) s.margin_left = v; }
        MarginTop: Int { get(s) s.margin_top as i64; set(s, v) s.margin_top = v; }
        MarginRight: Int { get(s) s.margin_right as i64; set(s, v) s.margin_right = v; }
        MarginBottom: Int { get(s) s.margin_bottom as i64; set(s, v) s.margin_bottom = v; }
        MinMarginLeft: Int { get(s) s.min_margin_left; set(s, v) s.min_margin_left = v; }
        MinMarginTop: Int { get(s) s.min_margin_top; set(s, v) s.min_margin_top = v; }
        MinMarginRight: Int { get(s) s.min_margin_right; set(s, v) s.min_margin_right = v; }
        MinMarginBottom: Int { get(s) s.min_margin_bottom; set(s, v) s.min_margin_bottom = v; }
        Units: Ident { get(s) s.units; set(s, v) s.units = v; }
        Options: Set { get(s) s.options; set(s, v) s.options = v; }
        Title: Str { get(s) s.title.clone(); set(s, v) s.title = v; }
    }
}

// ---- TaskDialog ------------------------------------------------------------------

crate::ccl_enum! {
    /// `MainIcon`, `FooterIcon`.
    #[derive(Default)]
    pub enum TaskDialogIcon {
        None => "tdiNone",
        #[default]
        Information => "tdiInformation",
        Warning => "tdiWarning",
        Error => "tdiError",
        Shield => "tdiShield",
        Question => "tdiQuestion",
    }
}

crate::ccl_enum! {
    /// `CommonButtons`, `DefaultButton`.
    #[derive(Default)]
    pub enum TaskDialogCommonButton {
        #[default]
        Ok => "tcbOk",
        Yes => "tcbYes",
        No => "tcbNo",
        Cancel => "tcbCancel",
        Retry => "tcbRetry",
        Close => "tcbClose",
    }
}
pub type TaskDialogCommonButtons = EnumSet<TaskDialogCommonButton>;

crate::ccl_enum! {
    /// `Flags`.
    pub enum TaskDialogFlag {
        EnableHyperlinks => "tfEnableHyperlinks",
        AllowDialogCancellation => "tfAllowDialogCancellation",
        UseCommandLinks => "tfUseCommandLinks",
        ExpandFooterArea => "tfExpandFooterArea",
        ExpandedByDefault => "tfExpandedByDefault",
        VerificationFlagChecked => "tfVerificationFlagChecked",
        ShowProgressBar => "tfShowProgressBar",
        ShowMarqueeProgressBar => "tfShowMarqueeProgressBar",
        CallbackTimer => "tfCallbackTimer",
        PositionRelativeToWindow => "tfPositionRelativeToWindow",
        NoDefaultRadioButton => "tfNoDefaultRadioButton",
    }
}
pub type TaskDialogFlags = EnumSet<TaskDialogFlag>;

crate::ccl_enum! {
    /// `ProgressBar.State`.
    #[derive(Default)]
    pub enum TaskDialogProgressState {
        #[default]
        Normal => "pbsNormal",
        Error => "pbsError",
        Paused => "pbsPaused",
    }
}

/// `TaskDialog.ProgressBar` (shown with `tfShowProgressBar` or
/// `tfShowMarqueeProgressBar`).  Changes made while the dialog is open
/// (from `OnTimer`, `OnButtonClicked`, ...) show at once.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskDialogProgressBar {
    pub min: i32,
    pub max: i32,
    pub position: i32,
    pub state: TaskDialogProgressState,
    /// Milliseconds per step of the marquee.
    pub marquee_speed: i32,
}

impl Default for TaskDialogProgressBar {
    fn default() -> Self {
        TaskDialogProgressBar {
            min: 0,
            max: 100,
            position: 0,
            state: TaskDialogProgressState::Normal,
            marquee_speed: 0,
        }
    }
}

crate::published! {
    impl TaskDialogProgressBar {
        Min: Int (min);
        Max: Int (max);
        Position: Int (position);
        State: Ident (state);
        MarqueeSpeed: Int (marquee_speed);
    }
}

/// A button of `Buttons` (or a choice of `RadioButtons`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TaskDialogButton {
    pub caption: String,
    /// What `execute` gives as `ModalResult` (100 + its index when 0).
    pub modal_result: i32,
    /// With `UseCommandLinks`: the line under the caption.
    pub command_link_hint: String,
    pub default: bool,
}

impl CollectionItem for TaskDialogButton {
    fn display_name(&self) -> String {
        if self.caption.is_empty() {
            "TaskDialogButton".into()
        } else {
            self.caption.clone()
        }
    }
}

crate::published! {
    impl TaskDialogButton {
        Caption: Str (caption);
        ModalResult: Int (modal_result);
        CommandLinkHint: Str (command_link_hint);
        Default: Bool (default);
    }
}

/// `OnButtonClicked`: the button's `ModalResult` (a custom button's own,
/// or the common button's `ModalResult` value); clear `can_close` to keep
/// the dialog open.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskDialogButtonArgs {
    pub modal_result: i32,
    pub can_close: bool,
}

/// `OnTimer`: milliseconds since the dialog opened (or since the last
/// reset); set `reset` to count from zero again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskDialogTimerArgs {
    pub tick_count: u32,
    pub reset: bool,
}

/// `TaskDialog`: a message with a main instruction, more text that can
/// be shown, buttons (common ones, or custom ones as command links),
/// choices, a "don't ask again" check box, a progress bar and hyperlinks.
#[derive(Debug)]
pub struct TaskDialog {
    pub(crate) base: ComponentBase,
    pub caption: String,
    /// `Title`: the main instruction (large).
    pub title: String,
    pub text: String,
    pub expanded_text: String,
    pub footer_text: String,
    pub verification_text: String,
    /// `ExpandButtonCaption` / `CollapseButtonCaption`: the details
    /// toggle (empty: "Show details" / "Hide details").
    pub expand_button_caption: String,
    pub collapse_button_caption: String,
    pub main_icon: TaskDialogIcon,
    pub footer_icon: TaskDialogIcon,
    /// `CustomMainIcon` / `CustomFooterIcon`: shown instead of the icons.
    pub custom_main_icon: Option<crate::graphics::Image>,
    pub custom_footer_icon: Option<crate::graphics::Image>,
    pub common_buttons: TaskDialogCommonButtons,
    /// `DefaultButton`: the common button Enter presses (a custom button
    /// with `Default` wins).
    pub default_button: TaskDialogCommonButton,
    pub flags: TaskDialogFlags,
    progress_bar: TaskDialogProgressBar,
    buttons: Collection<TaskDialogButton>,
    radio_buttons: Collection<TaskDialogButton>,
    pub use_command_links: bool,
    /// After `execute`: the button chosen (a custom one's `ModalResult`).
    pub modal_result: i32,
    /// The choice of `RadioButtons` (-1: none); while open too.
    pub radio_button: i32,
    pub verification_checked: bool,
    /// Whether the expanded text shows (while open and after).
    pub expanded: bool,
    /// `URL`: the link of the hyperlink being clicked (`OnHyperlinkClicked`).
    pub url: String,
    pub on_button_clicked: Event<TaskDialogButtonArgs>,
    pub on_radio_button_clicked: Event<()>,
    pub on_verification_clicked: Event<()>,
    pub on_expanded: Event<()>,
    pub on_hyperlink_clicked: Event<()>,
    pub on_timer: Event<TaskDialogTimerArgs>,
    pub on_dialog_created: Event<()>,
    pub on_dialog_destroyed: Event<()>,
    /// While open: the dialog's form.
    form: Option<ComponentId>,
}

impl Default for TaskDialog {
    fn default() -> Self {
        TaskDialog {
            base: ComponentBase::default(),
            caption: String::new(),
            title: String::new(),
            text: String::new(),
            expanded_text: String::new(),
            footer_text: String::new(),
            verification_text: String::new(),
            expand_button_caption: String::new(),
            collapse_button_caption: String::new(),
            main_icon: TaskDialogIcon::Information,
            footer_icon: TaskDialogIcon::None,
            custom_main_icon: None,
            custom_footer_icon: None,
            common_buttons: TaskDialogCommonButtons::of(&[TaskDialogCommonButton::Ok]),
            default_button: TaskDialogCommonButton::Ok,
            flags: TaskDialogFlags::of(&[TaskDialogFlag::AllowDialogCancellation]),
            progress_bar: TaskDialogProgressBar::default(),
            buttons: Collection::new(),
            radio_buttons: Collection::new(),
            use_command_links: false,
            modal_result: 0,
            radio_button: -1,
            verification_checked: false,
            expanded: false,
            url: String::new(),
            on_button_clicked: Event::new(),
            on_radio_button_clicked: Event::new(),
            on_verification_clicked: Event::new(),
            on_expanded: Event::new(),
            on_hyperlink_clicked: Event::new(),
            on_timer: Event::new(),
            on_dialog_created: Event::new(),
            on_dialog_destroyed: Event::new(),
            form: None,
        }
    }
}

/// `ModalResult` values of the common buttons (as `ModalResult`'s).
fn common_result(b: TaskDialogCommonButton) -> (ModalResult, &'static str) {
    let (r, caption) = english_common_result(b);
    (r, crate::bstr!(caption))
}

#[inline]
fn english_common_result(b: TaskDialogCommonButton) -> (ModalResult, &'static str) {
    match b {
        TaskDialogCommonButton::Ok => (ModalResult::Ok, "OK"),
        TaskDialogCommonButton::Yes => (ModalResult::Yes, "&Yes"),
        TaskDialogCommonButton::No => (ModalResult::No, "&No"),
        TaskDialogCommonButton::Cancel => (ModalResult::Cancel, "Cancel"),
        TaskDialogCommonButton::Retry => (ModalResult::Retry, "&Retry"),
        TaskDialogCommonButton::Close => (ModalResult::Close, "&Close"),
    }
}

/// Splits `<a href="url">text</a>` out of `s`: the text without the tags,
/// and the links (url, text).
pub fn split_hyperlinks(s: &str) -> (String, Vec<(String, String)>) {
    let mut plain = String::new();
    let mut links = Vec::new();
    let mut rest = s;
    // The first of either case (`<A` later in the text must not hide an `<a` before it).
    let first = |s: &str, lower: &str, upper: &str| match (s.find(lower), s.find(upper)) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    while let Some(i) = first(rest, "<a ", "<A ") {
        plain.push_str(&rest[..i]);
        let tag_end = match rest[i..].find('>') {
            Some(e) => i + e,
            None => break,
        };
        let tag = &rest[i..tag_end];
        let href = tag
            .split_once("href=")
            .map(|(_, v)| v.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
            .unwrap_or_default();
        let after = &rest[tag_end + 1..];
        let (text, next) = match first(after, "</a>", "</A>") {
            Some(e) => (&after[..e], &after[e + 4..]),
            None => (after, ""),
        };
        plain.push_str(text);
        links.push((
            if href.is_empty() {
                text.to_string()
            } else {
                href
            },
            text.to_string(),
        ));
        rest = next;
    }
    plain.push_str(rest);
    (plain, links)
}

/// Runs `pick`'s event of the open dialog in `cell` (skipped while
/// another of its handlers runs).  `false` when skipped.
fn fire_task<A: 'static>(
    cell: &Rc<RefCell<TaskDialog>>,
    app: &mut App,
    pick: fn(&mut TaskDialog) -> &mut Event<A>,
    args: &mut A,
) -> bool {
    let Ok(mut d) = cell.try_borrow_mut() else {
        return false;
    };
    let d = &mut *d;
    let ev = std::mem::take(pick(d));
    if ev.is_assigned() {
        ev.fire(app, d, args);
    }
    pick(d).restore(ev);
    true
}

/// The controls of an open task dialog that follow its properties.
#[derive(Clone, Copy)]
struct TaskControls {
    progress: Option<Handle<crate::extctrls::ProgressBar>>,
}

impl TaskControls {
    /// Shows what handlers changed (the progress bar).
    fn refresh(&self, app: &mut App, d: &TaskDialog) {
        if let Some(p) = self.progress
            && app.exists(p.id())
        {
            let pb = &d.progress_bar;
            let marquee = d.flags.contains(TaskDialogFlag::ShowMarqueeProgressBar);
            let bar = &mut app[p];
            if !marquee {
                bar.set_min(pb.min);
                bar.set_max(pb.max.max(pb.min));
                bar.set_position(pb.position);
            }
        }
    }
}

impl TaskDialog {
    pub fn buttons(&self) -> &Collection<TaskDialogButton> {
        &self.buttons
    }
    pub fn buttons_mut(&mut self) -> &mut Collection<TaskDialogButton> {
        &mut self.buttons
    }
    pub fn radio_buttons(&self) -> &Collection<TaskDialogButton> {
        &self.radio_buttons
    }
    pub fn radio_buttons_mut(&mut self) -> &mut Collection<TaskDialogButton> {
        &mut self.radio_buttons
    }
    /// `ProgressBar`.
    pub fn progress_bar(&self) -> &TaskDialogProgressBar {
        &self.progress_bar
    }
    pub fn progress_bar_mut(&mut self) -> &mut TaskDialogProgressBar {
        &mut self.progress_bar
    }
    /// `Handle`: the dialog's form while it is open.
    pub fn form(&self) -> Option<ComponentId> {
        self.form
    }
    /// Adds a custom button; its result.
    pub fn add_button(&mut self, caption: &str, modal_result: i32) -> i32 {
        let n = self.buttons.len() as i32;
        let b = self.buttons.add();
        b.caption = caption.to_string();
        b.modal_result = if modal_result == 0 {
            100 + n
        } else {
            modal_result
        };
        b.modal_result
    }
    /// Adds a choice to `RadioButtons`; its index.
    pub fn add_radio_button(&mut self, caption: &str) -> usize {
        self.radio_buttons.add().caption = caption.to_string();
        self.radio_buttons.len() - 1
    }

    /// Shows the dialog; `true` unless it was canceled.  The events fire
    /// with the dialog as sender while it is open.
    pub fn execute(&mut self, app: &mut App) -> bool {
        // The handlers need the dialog while the form runs: it moves into
        // a cell for that time and back afterwards.
        let cell = Rc::new(RefCell::new(std::mem::take(self)));
        let r = Self::run(&cell, app);
        std::mem::swap(self, &mut cell.borrow_mut());
        r
    }

    fn run(cell: &Rc<RefCell<TaskDialog>>, app: &mut App) -> bool {
        let d = cell.borrow();
        let w = 460;
        let caption = if d.caption.is_empty() {
            app.title.clone()
        } else {
            d.caption.clone()
        };
        let f = dialog_form(app, &caption, w, 200);
        if !d.flags.contains(TaskDialogFlag::PositionRelativeToWindow)
            && let Some(fm) = app.form_mut(f)
        {
            fm.form_mut().set_position(Position::ScreenCenter);
        }
        let links_on = d.flags.contains(TaskDialogFlag::EnableHyperlinks);
        let strip = |s: &str| {
            if links_on {
                split_hyperlinks(s)
            } else {
                (s.to_string(), Vec::new())
            }
        };
        let (text, mut links) = strip(&d.text);
        let (expanded_text, expanded_links) = strip(&d.expanded_text);
        let (footer_text, footer_links) = strip(&d.footer_text);
        links.extend(footer_links);
        let font = Font::default();
        let big = Font {
            size: 12,
            ..Font::default()
        }
        .with_style(FontStyle::Bold);
        let text_w = w - 90;
        // The heights of the texts, measured first.
        let (lh, title_h, text_h, expanded_h) = {
            let m = app.metrics();
            let lines =
                |s: &str, f: &Font| crate::stdctrls::wrap_text(s, text_w, m, f).len() as i32;
            let lh = m.text_height(&font);
            (
                lh,
                if d.title.is_empty() {
                    0
                } else {
                    lines(&d.title, &big) * m.text_height(&big) + 8
                },
                if text.is_empty() {
                    0
                } else {
                    lines(&text, &font) * lh + 8
                },
                lines(&expanded_text, &font) * lh
                    + 8
                    + if expanded_links.is_empty() { 0 } else { lh + 4 },
            )
        };
        let icon_glyph = |i: TaskDialogIcon| match i {
            TaskDialogIcon::None => "",
            TaskDialogIcon::Information => "i",
            TaskDialogIcon::Warning => "!",
            TaskDialogIcon::Error => "x",
            TaskDialogIcon::Shield => "#",
            TaskDialogIcon::Question => "?",
        };
        let icon_color = |i: TaskDialogIcon| match i {
            TaskDialogIcon::Warning => Color::Rgb(200, 130, 0),
            TaskDialogIcon::Error => Color::Rgb(200, 30, 30),
            TaskDialogIcon::Shield => Color::Rgb(30, 120, 30),
            _ => Color::Rgb(0, 90, 180),
        };
        let has_icon = d.custom_main_icon.is_some() || d.main_icon != TaskDialogIcon::None;
        if let Some(img) = &d.custom_main_icon {
            let i = app.create_control::<crate::extctrls::ImageControl>(Some(f), f);
            app[i].set_picture(Some(img.clone()));
            app[i]
                .ctl
                .set_bounds(16, 12, img.width.min(40), img.height.min(40));
        } else if has_icon {
            let i = label(app, f, icon_glyph(d.main_icon), 22, 14);
            app[i].ctl.set_font(
                Font {
                    size: 20,
                    color: icon_color(d.main_icon),
                    ..Font::default()
                }
                .with_style(FontStyle::Bold),
            );
        }
        let mut y = 12;
        let x = if has_icon { 64 } else { 16 };
        let wrapped = |app: &mut App, text: &str, font: &Font, y: i32, h: i32| {
            let l = label(app, f, text, x, y);
            let l2 = &mut app[l];
            l2.set_word_wrap(true);
            l2.ctl.set_auto_size(false);
            l2.ctl.set_bounds(x, y, text_w, h);
            l2.ctl.set_font(font.clone());
            l
        };
        if !d.title.is_empty() {
            wrapped(
                app,
                &d.title,
                &Font {
                    color: Color::Rgb(0, 51, 153),
                    ..big.clone()
                },
                y,
                title_h,
            );
            y += title_h;
        }
        if !text.is_empty() {
            wrapped(app, &text, &font, y, text_h);
            y += text_h;
        }
        // Hyperlinks: one link label each, under the text.
        let link_labels = |app: &mut App, links: &[(String, String)], y: i32| -> Vec<ComponentId> {
            let mut lx = x;
            let mut out = Vec::new();
            for (href, t) in links {
                let l = label(app, f, t, lx, y);
                app[l].ctl.set_font(
                    Font {
                        color: Color::Rgb(0, 102, 204),
                        ..Font::default()
                    }
                    .with_style(FontStyle::Underline),
                );
                app[l].ctl.set_cursor(Cursor::HandPoint);
                lx += app.metrics().text_width(t, &font) + 16;
                let (cell, href) = (cell.clone(), href.clone());
                app[l].ctl.on_click.set(move |app, _, _| {
                    if let Ok(mut d) = cell.try_borrow_mut() {
                        d.url = href.clone();
                    }
                    fire_task(&cell, app, |d| &mut d.on_hyperlink_clicked, &mut ());
                });
                out.push(l.id());
            }
            out
        };
        let text_links: Vec<(String, String)> = links.clone();
        if !text_links.is_empty() {
            link_labels(app, &text_links, y);
            y += lh + 8;
        }
        // The expanded text, behind a toggle.
        let start_expanded = d.flags.contains(TaskDialogFlag::ExpandedByDefault);
        let expand_caption = if d.expand_button_caption.is_empty() {
            "Show &details".to_string()
        } else {
            d.expand_button_caption.clone()
        };
        let collapse_caption = if d.collapse_button_caption.is_empty() {
            "Hide &details".to_string()
        } else {
            d.collapse_button_caption.clone()
        };
        let mut expanded_parts: Vec<ComponentId> = Vec::new();
        type Toggle = Rc<dyn Fn(&mut App, bool, bool)>;
        let mut expand_now: Option<(Toggle, Rc<Cell<bool>>)> = None;
        let toggle_y = y;
        if !expanded_text.is_empty() {
            let l = wrapped(app, &expanded_text, &font, y + 26, expanded_h);
            expanded_parts.push(l.id());
            if !expanded_links.is_empty() {
                expanded_parts.extend(link_labels(
                    app,
                    &expanded_links,
                    y + 26 + expanded_h - lh - 4,
                ));
            }
            y += 30;
        }
        // Choices.
        let no_default_radio = d.flags.contains(TaskDialogFlag::NoDefaultRadioButton);
        let radios: Vec<Handle<RadioButton>> = d
            .radio_buttons
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let on = !no_default_radio
                    && (r.default || (i == 0 && !d.radio_buttons.iter().any(|r| r.default)));
                radio(app, f, &r.caption, on, x, y + i as i32 * 24, text_w)
            })
            .collect();
        y += radios.len() as i32 * 24 + if radios.is_empty() { 0 } else { 6 };
        // The progress bar.
        let show_progress = d.flags.contains(TaskDialogFlag::ShowProgressBar)
            || d.flags.contains(TaskDialogFlag::ShowMarqueeProgressBar);
        let progress = show_progress.then(|| {
            let p = app.create_control::<crate::extctrls::ProgressBar>(Some(f), f);
            app[p].ctl.set_bounds(x, y, text_w, 16);
            y += 24;
            p
        });
        let controls = TaskControls { progress };
        // A button press: OnButtonClicked may keep the dialog open.
        let result = Rc::new(Cell::new(0i32));
        let press = {
            let (cell, result) = (cell.clone(), result.clone());
            Rc::new(move |app: &mut App, mr: i32, common: Option<ModalResult>| {
                let mut args = TaskDialogButtonArgs {
                    modal_result: mr,
                    can_close: true,
                };
                fire_task(&cell, app, |d| &mut d.on_button_clicked, &mut args);
                if let Ok(d) = cell.try_borrow() {
                    controls.refresh(app, &d);
                }
                if args.can_close {
                    result.set(mr);
                    if let Some(fm) = app.form_mut(f) {
                        fm.set_modal_result(common.unwrap_or(ModalResult::Ok));
                    }
                }
            })
        };
        // Command links (big buttons in a column).
        let command_links =
            d.use_command_links || d.flags.contains(TaskDialogFlag::UseCommandLinks);
        let custom_default = d.buttons.iter().any(|b| b.default);
        if command_links {
            for b in d.buttons.iter() {
                let h = if b.command_link_hint.is_empty() {
                    30
                } else {
                    44
                };
                let btn = app.create_named::<Button>(Some(f), &name_of(&b.caption));
                app.set_parent(btn.id(), Some(f));
                let caption = if b.command_link_hint.is_empty() {
                    format!("→  {}", b.caption)
                } else {
                    format!("→  {}\n     {}", b.caption, b.command_link_hint)
                };
                app[btn].set_caption(caption);
                app[btn].ctl.set_bounds(x, y, text_w, h);
                app[btn].default = b.default;
                let (press, mr) = (press.clone(), b.modal_result);
                app[btn]
                    .ctl
                    .on_click
                    .set(move |app, _, _| press(app, mr, None));
                y += h + 6;
            }
        }
        // The toggle for the expanded text.
        if !expanded_text.is_empty() {
            let t = app.create_named::<Button>(Some(f), "Details");
            app.set_parent(t.id(), Some(f));
            app[t].set_caption(expand_caption.as_str());
            app[t].ctl.set_bounds(x, toggle_y, 110, 22);
            let (cell, parts, ec, cc) = (
                cell.clone(),
                expanded_parts.clone(),
                expand_caption.clone(),
                collapse_caption.clone(),
            );
            let h = expanded_h;
            let toggle: Toggle = Rc::new(move |app: &mut App, on: bool, fire: bool| {
                for p in &parts {
                    if let Some(c) = app.control_mut(*p) {
                        c.ctl_mut().set_visible(on);
                    }
                }
                app[t].set_caption(if on { cc.as_str() } else { ec.as_str() });
                // Everything below the toggle moves by the text's height.
                let below: Vec<ComponentId> = app
                    .control(f)
                    .map(|fc| fc.ctl().children().to_vec())
                    .unwrap_or_default();
                for c in below {
                    if parts.contains(&c) || c == t.id() {
                        continue;
                    }
                    if let Some(ctl) = app.control_mut(c) {
                        let b = ctl.ctl().bounds();
                        if b.top > toggle_y {
                            ctl.ctl_mut().set_bounds(
                                b.left,
                                b.top + if on { h } else { -h },
                                b.width(),
                                b.height(),
                            );
                        }
                    }
                }
                if let Some(fm) = app.form_mut(f) {
                    let b = fm.ctl().bounds();
                    fm.ctl_mut()
                        .set_size(b.width(), b.height() + if on { h } else { -h });
                }
                if let Ok(mut d) = cell.try_borrow_mut() {
                    d.expanded = on;
                }
                if fire {
                    fire_task(&cell, app, |d| &mut d.on_expanded, &mut ());
                }
            });
            for p in &expanded_parts {
                if let Some(c) = app.control_mut(*p) {
                    c.ctl_mut().set_visible(false);
                }
            }
            let shown = Rc::new(Cell::new(false));
            {
                let (toggle, shown) = (toggle.clone(), shown.clone());
                app[t].ctl.on_click.set(move |app, _, _| {
                    shown.set(!shown.get());
                    toggle(app, shown.get(), true);
                });
            }
            if start_expanded {
                // Laid out collapsed first; expanding moves what follows.
                expand_now = Some((toggle.clone(), shown.clone()));
            }
        }
        // The verification check box.
        let verify = (!d.verification_text.is_empty()).then(|| {
            let on =
                d.verification_checked || d.flags.contains(TaskDialogFlag::VerificationFlagChecked);
            let c = check(app, f, &d.verification_text, on, 16, y + 10, 220);
            let cell = cell.clone();
            app[c].on_change.set(move |app, sender, _| {
                let on = sender
                    .as_any()
                    .downcast_ref::<CheckBox>()
                    .is_some_and(|c| c.checked());
                if let Ok(mut d) = cell.try_borrow_mut() {
                    d.verification_checked = on;
                }
                fire_task(&cell, app, |d| &mut d.on_verification_clicked, &mut ());
            });
            c
        });
        for (i, r) in radios.iter().enumerate() {
            let cell = cell.clone();
            app[*r].on_change.set(move |app, sender, _| {
                if !sender
                    .as_any()
                    .downcast_ref::<RadioButton>()
                    .is_some_and(|r| r.checked())
                {
                    return;
                }
                if let Ok(mut d) = cell.try_borrow_mut() {
                    d.radio_button = i as i32;
                }
                fire_task(&cell, app, |d| &mut d.on_radio_button_clicked, &mut ());
            });
        }
        // The row of buttons at the bottom right.
        let mut row: Vec<(String, i32, Option<ModalResult>, bool, bool)> = Vec::new();
        if !command_links {
            for b in d.buttons.iter() {
                row.push((b.caption.clone(), b.modal_result, None, b.default, true));
            }
        }
        for c in [
            TaskDialogCommonButton::Ok,
            TaskDialogCommonButton::Yes,
            TaskDialogCommonButton::No,
            TaskDialogCommonButton::Retry,
            TaskDialogCommonButton::Cancel,
            TaskDialogCommonButton::Close,
        ] {
            if d.common_buttons.contains(c) {
                let (mr, cap) = common_result(c);
                row.push((
                    cap.to_string(),
                    mr as i32,
                    Some(mr),
                    !custom_default && d.default_button == c,
                    true,
                ));
            }
        }
        if row.is_empty() && !command_links {
            row.push((
                "OK".into(),
                ModalResult::Ok as i32,
                Some(ModalResult::Ok),
                true,
                true,
            ));
        }
        if !row.iter().any(|r| r.3)
            && !custom_default
            && let Some(first) = row.first_mut()
        {
            first.3 = true;
        }
        let has_cancel = row.iter().any(|r| r.2 == Some(ModalResult::Cancel));
        let by = y + 8;
        let mut bx = w - 16;
        for (cap, mr, common, default, _) in row.iter().rev() {
            bx -= 82;
            let btn = app.create_named::<Button>(Some(f), &name_of(cap));
            app.set_parent(btn.id(), Some(f));
            app[btn].set_caption(cap.as_str());
            app[btn].ctl.set_bounds(bx, by, 76, 26);
            app[btn].default = *default;
            app[btn].cancel = *common == Some(ModalResult::Cancel);
            let (press, mr, common) = (press.clone(), *mr, *common);
            app[btn]
                .ctl
                .on_click
                .set(move |app, _, _| press(app, mr, common));
        }
        let mut height = by + 26 + 16 + 30;
        if !footer_text.is_empty() {
            let fx = if d.footer_icon != TaskDialogIcon::None || d.custom_footer_icon.is_some() {
                36
            } else {
                16
            };
            if let Some(img) = &d.custom_footer_icon {
                let i = app.create_control::<crate::extctrls::ImageControl>(Some(f), f);
                app[i].set_picture(Some(img.clone()));
                app[i]
                    .ctl
                    .set_bounds(14, by + 38, img.width.min(16), img.height.min(16));
            } else if d.footer_icon != TaskDialogIcon::None {
                let i = label(app, f, icon_glyph(d.footer_icon), 18, by + 40);
                app[i].ctl.set_font(
                    Font {
                        color: icon_color(d.footer_icon),
                        ..Font::default()
                    }
                    .with_style(FontStyle::Bold),
                );
            }
            let l = label(app, f, &footer_text, fx, by + 40);
            app[l].ctl.set_font(Font {
                color: Color::GRAY_TEXT,
                ..Font::default()
            });
            height += lh + 8;
        }
        if let Some(fm) = app.form_mut(f) {
            fm.ctl_mut().set_size(w, height);
        }
        // Closing the window (Esc, the close box) is a Cancel, and only
        // allowed with tfAllowDialogCancellation or a Cancel button.
        let can_cancel = has_cancel || d.flags.contains(TaskDialogFlag::AllowDialogCancellation);
        app.form_mut(f)
            .expect("dialog form")
            .form_mut()
            .on_close_query
            .set(move |_, _, a: &mut crate::messages::CloseQueryArgs| {
                if !can_cancel {
                    a.can_close = false;
                }
            });
        // The timer: OnTimer and the marquee.
        let timer_on = d.flags.contains(TaskDialogFlag::CallbackTimer)
            || d.flags.contains(TaskDialogFlag::ShowMarqueeProgressBar);
        let marquee = d.flags.contains(TaskDialogFlag::ShowMarqueeProgressBar);
        let marquee_ms = if d.progress_bar.marquee_speed > 0 {
            d.progress_bar.marquee_speed as u32
        } else {
            50
        };
        let callback = d.flags.contains(TaskDialogFlag::CallbackTimer);
        drop(d);
        if timer_on {
            let t = app.create::<crate::extctrls::Timer>(Some(f));
            app[t].set_interval(if marquee { marquee_ms.min(200) } else { 200 });
            let started = Rc::new(Cell::new(std::time::Instant::now()));
            let cell = cell.clone();
            app[t].on_timer.set(move |app, _, _| {
                if callback {
                    let mut args = TaskDialogTimerArgs {
                        tick_count: started.get().elapsed().as_millis().min(u32::MAX as u128)
                            as u32,
                        reset: false,
                    };
                    fire_task(&cell, app, |d| &mut d.on_timer, &mut args);
                    if args.reset {
                        started.set(std::time::Instant::now());
                    }
                }
                if let Some(p) = controls.progress
                    && marquee
                    && app.exists(p.id())
                {
                    let bar = &mut app[p];
                    let next = if bar.position() >= bar.max() {
                        bar.min()
                    } else {
                        bar.position() + (bar.max() - bar.min()).max(1) / 20
                    };
                    bar.set_position(next);
                }
                if let Ok(d) = cell.try_borrow() {
                    controls.refresh(app, &d);
                }
            });
        }
        if let Ok(mut d) = cell.try_borrow_mut() {
            d.form = Some(f);
            d.expanded = false;
            d.radio_button = radios
                .iter()
                .position(|r| app[*r].checked())
                .map_or(-1, |i| i as i32);
            d.verification_checked = verify.is_some_and(|v| app[v].checked());
            controls.refresh(app, &d);
        }
        if let Some((toggle, shown)) = expand_now {
            shown.set(true);
            toggle(app, true, false);
        }
        fire_task(cell, app, |d| &mut d.on_dialog_created, &mut ());
        app.sync();
        let r = app.show_modal(f);
        let verification = verify.is_some_and(|v| app[v].checked());
        let radio_button = radios
            .iter()
            .position(|r| app[*r].checked())
            .map_or(-1, |i| i as i32);
        app.destroy(f);
        {
            let mut d = cell.borrow_mut();
            d.verification_checked = verification;
            d.radio_button = radio_button;
            d.form = None;
            d.modal_result = if result.get() != 0 {
                result.get()
            } else {
                r as i32
            };
        }
        fire_task(cell, app, |d| &mut d.on_dialog_destroyed, &mut ());
        r != ModalResult::Cancel && r != ModalResult::None
    }
}

crate::impl_component!(TaskDialog, class = "TaskDialog", base = base);
impl Component for TaskDialog {}
crate::published! {
    impl TaskDialog {
        @base base;
        Caption: Str { get(s) s.caption.clone(); set(s, v) s.caption = v; }
        Title: Str { get(s) s.title.clone(); set(s, v) s.title = v; }
        Text: Str { get(s) s.text.clone(); set(s, v) s.text = v; }
        ExpandedText: Str { get(s) s.expanded_text.clone(); set(s, v) s.expanded_text = v; }
        ExpandButtonCaption: Str { get(s) s.expand_button_caption.clone(); set(s, v) s.expand_button_caption = v; }
        CollapseButtonCaption: Str { get(s) s.collapse_button_caption.clone(); set(s, v) s.collapse_button_caption = v; }
        FooterText: Str { get(s) s.footer_text.clone(); set(s, v) s.footer_text = v; }
        VerificationText: Str { get(s) s.verification_text.clone(); set(s, v) s.verification_text = v; }
        MainIcon: Ident { get(s) s.main_icon; set(s, v) s.main_icon = v; }
        FooterIcon: Ident { get(s) s.footer_icon; set(s, v) s.footer_icon = v; }
        CustomMainIcon: Picture (custom_main_icon);
        CustomFooterIcon: Picture (custom_footer_icon);
        CommonButtons: Set { get(s) s.common_buttons; set(s, v) s.common_buttons = v; }
        DefaultButton: Ident { get(s) s.default_button; set(s, v) s.default_button = v; }
        Flags: Set { get(s) s.flags; set(s, v) s.flags = v; }
        ProgressBar: Object (progress_bar);
        Buttons: Collection (buttons);
        RadioButtons: Collection (radio_buttons);
        UseCommandLinks: Bool { get(s) s.use_command_links; set(s, v) s.use_command_links = v; }
        OnButtonClicked: Event (on_button_clicked);
        OnRadioButtonClicked: Event (on_radio_button_clicked);
        OnVerificationClicked: Event (on_verification_clicked);
        OnExpanded: Event (on_expanded);
        OnHyperlinkClicked: Event (on_hyperlink_clicked);
        OnTimer: Event (on_timer);
        OnDialogCreated: Event (on_dialog_created);
        OnDialogDestroyed: Event (on_dialog_destroyed);
    }
}

pub fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<FontDialog>();
    classes.register::<FindDialog>();
    classes.register::<ReplaceDialog>();
    classes.register::<PrintDialog>();
    classes.register::<PrinterSetupDialog>();
    classes.register::<PageSetupDialog>();
    classes.register::<TaskDialog>();
    crate::event::register_args_type::<TaskDialogButtonArgs>("ccl::extdlgs::TaskDialogButtonArgs");
    crate::event::register_args_type::<TaskDialogTimerArgs>("ccl::extdlgs::TaskDialogTimerArgs");
}

#[cfg(test)]
mod tests {
    #[test]
    fn hyperlinks_split_in_either_case() {
        let (plain, links) = super::split_hyperlinks("<A href=\"x\">X</A> and <a href=\"y\">Y</a>");
        assert_eq!(plain, "X and Y");
        assert_eq!(
            links,
            vec![
                ("x".to_string(), "X".to_string()),
                ("y".to_string(), "Y".to_string())
            ]
        );
    }
}
