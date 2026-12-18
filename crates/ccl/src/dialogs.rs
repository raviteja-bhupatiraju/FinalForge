//! Dialogs: `OpenDialog`, `SaveDialog`, `ColorDialog`,
//! `SelectDirectoryDialog`, and the dialog functions (`InputBox`,
//! `InputQuery` with several fields, `PasswordBox`, `InputCombo`,
//! `QuestionDlg`, `MessageDlgPos`, `SelectDirectory`, `PromptForFileName`;
//! `MessageDlg`/`ShowMessage` live on `App`).
//!
//! The file and color dialogs are components whose `execute` asks the
//! widgetset for the native dialog.  The prompts are built from ordinary
//! CCL controls and a modal form, so they work on every widgetset.

use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId, Handle};
use crate::controls::SizeConstraints;
use crate::event::Event;
use crate::forms::{Form, FormAccess};
use crate::stdctrls::{Button, ComboBox, ComboBoxStyle, Edit, Label};
use crate::strings::Strings;
use crate::types::*;
use crate::widgetset::FileDialogParams;

crate::ccl_enum! {
    pub enum OpenOption {
        AllowMultiSelect => "ofAllowMultiSelect",
        FileMustExist => "ofFileMustExist",
        PathMustExist => "ofPathMustExist",
        OverwritePrompt => "ofOverwritePrompt",
        EnableSizing => "ofEnableSizing",
        NoChangeDir => "ofNoChangeDir",
    }
}
pub type OpenOptions = EnumSet<OpenOption>;

crate::ccl_enum! {
    /// `OptionsEx`.
    pub enum OpenOptionEx {
        NoPlacesBar => "ofExNoPlacesBar",
    }
}
pub type OpenOptionsEx = EnumSet<OpenOptionEx>;

/// `OnCanClose`: clear `can_close` to reject the chosen file (the dialog
/// shows again).
#[derive(Clone, Debug, PartialEq)]
pub struct CanCloseArgs {
    pub can_close: bool,
}

/// Fields shared by `OpenDialog` and `SaveDialog`.
#[derive(Debug)]
pub struct FileDialogBase {
    pub(crate) base: ComponentBase,
    pub title: String,
    pub filter: String,
    pub(crate) filter_index: i32,
    pub initial_dir: String,
    pub file_name: String,
    pub default_ext: String,
    pub options: OpenOptions,
    pub options_ex: OpenOptionsEx,
    /// `HistoryList`: files offered before (kept by the program; `execute`
    /// adds the chosen ones to the front).
    pub history_list: Strings,
    /// All chosen files after `execute` (multi-select).
    pub files: Strings,
    pub on_show: Event<()>,
    pub on_close: Event<()>,
    pub on_can_close: Event<CanCloseArgs>,
    /// `OnSelectionChange` / `OnFolderChange`: the native dialogs report
    /// only the final choice, so these fire once, after it, when the file
    /// (folder) differs from the one proposed.
    pub on_selection_change: Event<()>,
    pub on_folder_change: Event<()>,
}

impl Default for FileDialogBase {
    fn default() -> Self {
        FileDialogBase {
            base: ComponentBase::default(),
            title: String::new(),
            filter: String::new(),
            filter_index: 1,
            initial_dir: String::new(),
            file_name: String::new(),
            default_ext: String::new(),
            options: OpenOptions::of(&[OpenOption::EnableSizing]),
            options_ex: OpenOptionsEx::empty(),
            history_list: Strings::new(),
            files: Strings::new(),
            on_show: Event::new(),
            on_close: Event::new(),
            on_can_close: Event::new(),
            on_selection_change: Event::new(),
            on_folder_change: Event::new(),
        }
    }
}

impl FileDialogBase {
    crate::property! {
        /// `Title`: the dialog's window caption.
        title, set_title: String;
        /// `Filter`: `Description|*.ext|...` pairs offered as file types.
        filter, set_filter: String;
        /// `FilterIndex`: the selected filter, 1-based.
        filter_index, set_filter_index: i32;
        /// `InitialDir`: the folder shown first.
        initial_dir, set_initial_dir: String;
        /// `FileName`: the proposed name before `execute`, the chosen one
        /// after.
        file_name, set_file_name: String;
        /// `DefaultExt`: appended to a name typed without an extension.
        default_ext, set_default_ext: String;
        /// `Options`: multi-select, must-exist, overwrite prompt, ...
        options, set_options: OpenOptions;
    }
    /// `Files`: all chosen files after `execute` (multi-select).
    pub fn files(&self) -> &Strings {
        &self.files
    }
    fn params(&self, save: bool) -> FileDialogParams {
        FileDialogParams {
            title: self.title.clone(),
            filter: self.filter.clone(),
            filter_index: self.filter_index,
            initial_dir: self.initial_dir.clone(),
            file_name: self.file_name.clone(),
            default_ext: self.default_ext.clone(),
            multi_select: self.options.contains(OpenOption::AllowMultiSelect),
            must_exist: self.options.contains(OpenOption::FileMustExist),
            overwrite_prompt: self.options.contains(OpenOption::OverwritePrompt),
            save,
        }
    }
    /// Runs the native dialog once (no events).  `true` when the user
    /// chose a file.
    pub fn execute(&mut self, app: &mut App, save: bool) -> bool {
        let params = self.params(save);
        match app.with_ws(|app, ws| ws.file_dialog(app, &params)) {
            Some(files) if !files.is_empty() => {
                self.file_name = files[0].clone();
                self.files = Strings::from(files);
                true
            }
            _ => false,
        }
    }
}

/// Fires the event `pick` of `dlg`'s `FileDialogBase` with `dlg` as sender.
fn fire_file<T: Component, A: 'static>(
    app: &mut App,
    dlg: &mut T,
    base: fn(&mut T) -> &mut FileDialogBase,
    pick: fn(&mut FileDialogBase) -> &mut Event<A>,
    args: &mut A,
) {
    let ev = std::mem::take(pick(base(dlg)));
    if ev.is_assigned() {
        ev.fire(app, dlg, args);
    }
    pick(base(dlg)).restore(ev);
}

/// `Execute` of the open and save dialogs: `OnShow`, the dialog (again
/// while `OnCanClose` refuses), the change events, `OnClose`.
fn run_file_dialog<T: Component>(
    app: &mut App,
    dlg: &mut T,
    base: fn(&mut T) -> &mut FileDialogBase,
    save: bool,
) -> bool {
    fire_file(app, dlg, base, |b| &mut b.on_show, &mut ());
    let proposed = base(dlg).file_name.clone();
    let folder_of = |f: &str| {
        std::path::Path::new(f)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let ok = loop {
        if !base(dlg).execute(app, save) {
            break false;
        }
        let mut args = CanCloseArgs { can_close: true };
        fire_file(app, dlg, base, |b| &mut b.on_can_close, &mut args);
        if args.can_close {
            break true;
        }
    };
    if ok {
        let b = base(dlg);
        for f in b.files.to_vec().into_iter().rev() {
            if let Some(i) = b.history_list.index_of(&f) {
                b.history_list.delete(i);
            }
            b.history_list.insert(0, f);
        }
        let chosen = b.file_name.clone();
        let start = if proposed.is_empty() {
            b.initial_dir.clone()
        } else {
            folder_of(&proposed)
        };
        if chosen != proposed {
            fire_file(app, dlg, base, |b| &mut b.on_selection_change, &mut ());
        }
        if !start.is_empty() && folder_of(&chosen) != start {
            fire_file(app, dlg, base, |b| &mut b.on_folder_change, &mut ());
        }
    }
    fire_file(app, dlg, base, |b| &mut b.on_close, &mut ());
    ok
}

crate::published! {
    impl FileDialogBase {
        @base base;
        Title: Str (title, set_title);
        Filter: Str (filter, set_filter);
        FilterIndex: Int (filter_index, set_filter_index);
        #[meta(editor = "folder")] InitialDir: Str (initial_dir, set_initial_dir);
        #[meta(editor = "file")] FileName: Str (file_name, set_file_name);
        DefaultExt: Str (default_ext, set_default_ext);
        Options: Set (options, set_options);
        OptionsEx: Set { get(s) s.options_ex; set(s, v) s.options_ex = v; }
        HistoryList: Strings { get(s) s.history_list.to_vec(); set(s, v) s.history_list.set_from_vec(v); }
        OnShow: Event (on_show);
        OnClose: Event (on_close);
        OnCanClose: Event (on_can_close);
        OnSelectionChange: Event (on_selection_change);
        OnFolderChange: Event (on_folder_change);
    }
}

/// `FileDialogBase`'s properties on `OpenDialog` / `SaveDialog`.
macro_rules! file_dialog_accessors {
    ($ty:ty) => {
        impl $ty {
            /// `Title`: the dialog's window caption.
            pub fn title(&self) -> &str {
                self.dlg.title()
            }
            /// `Title`: the dialog's window caption.
            pub fn set_title(&mut self, s: impl Into<String>) {
                self.dlg.set_title(s)
            }
            /// `Filter`: `Description|*.ext|...` pairs offered as file types.
            pub fn filter(&self) -> &str {
                self.dlg.filter()
            }
            /// `Filter`: `Description|*.ext|...` pairs offered as file types.
            pub fn set_filter(&mut self, s: impl Into<String>) {
                self.dlg.set_filter(s)
            }
            /// `FilterIndex`: the selected filter, 1-based.
            pub fn filter_index(&self) -> i32 {
                self.dlg.filter_index()
            }
            /// `FilterIndex`: the selected filter, 1-based.
            pub fn set_filter_index(&mut self, v: i32) {
                self.dlg.set_filter_index(v)
            }
            /// `InitialDir`: the folder shown first.
            pub fn initial_dir(&self) -> &str {
                self.dlg.initial_dir()
            }
            /// `InitialDir`: the folder shown first.
            pub fn set_initial_dir(&mut self, s: impl Into<String>) {
                self.dlg.set_initial_dir(s)
            }
            /// `FileName`: the proposed name before `execute`, the chosen
            /// one after.
            pub fn file_name(&self) -> &str {
                self.dlg.file_name()
            }
            /// `FileName`: the proposed name before `execute`, the chosen
            /// one after.
            pub fn set_file_name(&mut self, s: impl Into<String>) {
                self.dlg.set_file_name(s)
            }
            /// `DefaultExt`: appended to a name typed without an extension.
            pub fn default_ext(&self) -> &str {
                self.dlg.default_ext()
            }
            /// `DefaultExt`: appended to a name typed without an extension.
            pub fn set_default_ext(&mut self, s: impl Into<String>) {
                self.dlg.set_default_ext(s)
            }
            /// `Options`: multi-select, must-exist, overwrite prompt, ...
            pub fn options(&self) -> OpenOptions {
                self.dlg.options()
            }
            /// `Options`: multi-select, must-exist, overwrite prompt, ...
            pub fn set_options(&mut self, v: OpenOptions) {
                self.dlg.set_options(v)
            }
            /// `Files`: all chosen files after `execute` (multi-select).
            pub fn files(&self) -> &Strings {
                self.dlg.files()
            }
            /// `HistoryList`: files offered before, newest first.
            pub fn history_list(&self) -> &Strings {
                &self.dlg.history_list
            }
            pub fn history_list_mut(&mut self) -> &mut Strings {
                &mut self.dlg.history_list
            }
        }
    };
}

/// `OpenDialog`.
#[derive(Debug, Default)]
pub struct OpenDialog {
    pub dlg: FileDialogBase,
}

impl OpenDialog {
    pub fn execute(&mut self, app: &mut App) -> bool {
        run_file_dialog(app, self, |d| &mut d.dlg, false)
    }
}

file_dialog_accessors!(OpenDialog);

crate::impl_component!(OpenDialog, class = "OpenDialog", base = dlg.base);
impl Component for OpenDialog {}
crate::published! { impl OpenDialog { @base dlg; } }

/// `SaveDialog`.
#[derive(Debug, Default)]
pub struct SaveDialog {
    pub dlg: FileDialogBase,
}

impl SaveDialog {
    pub fn execute(&mut self, app: &mut App) -> bool {
        run_file_dialog(app, self, |d| &mut d.dlg, true)
    }
}

file_dialog_accessors!(SaveDialog);

crate::impl_component!(SaveDialog, class = "SaveDialog", base = dlg.base);
impl Component for SaveDialog {}
crate::published! { impl SaveDialog { @base dlg; } }

// ---- ColorDialog -------------------------------------------------------------

crate::ccl_enum! {
    /// `ColorDialog.Options`.
    pub enum ColorDialogOption {
        FullOpen => "cdFullOpen",
        PreventFullOpen => "cdPreventFullOpen",
        ShowHelp => "cdShowHelp",
        SolidColor => "cdSolidColor",
        AnyColor => "cdAnyColor",
    }
}
pub type ColorDialogOptions = EnumSet<ColorDialogOption>;

/// What a native color dialog gets (`Widgetset::color_dialog_ex`); the
/// custom colors come back changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColorDialogParams {
    pub title: String,
    pub color: Color,
    /// The custom colors (up to 16).
    pub custom_colors: Vec<Color>,
    pub options: ColorDialogOptions,
}

/// `ColorDialog`.
#[derive(Debug)]
pub struct ColorDialog {
    pub(crate) base: ComponentBase,
    pub color: Color,
    /// `Title`: the caption (where the platform shows one).
    pub title: String,
    /// `CustomColors`: `ColorA=RRGGBB` ... `ColorP=RRGGBB` lines (hex as
    /// in Delphi, blue-green-red order of a `TColor` is not used).
    pub custom_colors: Strings,
    pub options: ColorDialogOptions,
    pub on_show: Event<()>,
    pub on_close: Event<()>,
}

impl Default for ColorDialog {
    fn default() -> Self {
        ColorDialog {
            base: ComponentBase::default(),
            color: Color::BLACK,
            title: String::new(),
            custom_colors: Strings::new(),
            options: ColorDialogOptions::empty(),
            on_show: Event::new(),
            on_close: Event::new(),
        }
    }
}

/// The colors of `CustomColors` lines (`ColorA=FF8000`); missing ones are
/// white.
pub fn parse_custom_colors(lines: &Strings) -> Vec<Color> {
    let mut out = vec![Color::WHITE; 16];
    for l in lines.iter() {
        let Some((k, v)) = l.split_once('=') else {
            continue;
        };
        let k = k.trim();
        let Some(c) = k
            .strip_prefix("Color")
            .and_then(|c| c.chars().next())
            .filter(|c| c.is_ascii_uppercase())
        else {
            continue;
        };
        let i = (c as u8 - b'A') as usize;
        let hex = v.trim().trim_start_matches('#').trim_start_matches('$');
        if i < 16
            && let Ok(n) = u32::from_str_radix(hex, 16)
        {
            out[i] = Color::Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8);
        }
    }
    out
}

/// `CustomColors` lines for `colors`.
pub fn format_custom_colors(colors: &[Color]) -> Vec<String> {
    colors
        .iter()
        .take(16)
        .enumerate()
        .map(|(i, c)| {
            let (r, g, b) = c.to_rgb_default();
            format!(
                "Color{}={:02X}{:02X}{:02X}",
                (b'A' + i as u8) as char,
                r,
                g,
                b
            )
        })
        .collect()
}

impl ColorDialog {
    crate::property! {
        /// `Color`: the initial color before `execute`, the chosen one after.
        color, set_color: Color;
    }
    pub fn execute(&mut self, app: &mut App) -> bool {
        crate::fire!(self.on_show, app, self, &mut ());
        let mut params = ColorDialogParams {
            title: self.title.clone(),
            color: self.color,
            custom_colors: parse_custom_colors(&self.custom_colors),
            options: self.options,
        };
        let had_custom = !self.custom_colors.is_empty();
        let r = app.with_ws(|app, ws| ws.color_dialog_ex(app, &mut params));
        if had_custom || params.custom_colors.iter().any(|c| *c != Color::WHITE) {
            self.custom_colors
                .set_from_vec(format_custom_colors(&params.custom_colors));
        }
        if let Some(c) = r {
            self.color = c;
        }
        crate::fire!(self.on_close, app, self, &mut ());
        r.is_some()
    }
}

crate::impl_component!(ColorDialog, class = "ColorDialog", base = base);
impl Component for ColorDialog {}
crate::published! {
    impl ColorDialog {
        @base base;
        Color: Color (color, set_color);
        Title: Str { get(s) s.title.clone(); set(s, v) s.title = v; }
        CustomColors: Strings { get(s) s.custom_colors.to_vec(); set(s, v) s.custom_colors.set_from_vec(v); }
        Options: Set { get(s) s.options; set(s, v) s.options = v; }
        OnShow: Event (on_show);
        OnClose: Event (on_close);
    }
}

// ---- SelectDirectoryDialog ----------------------------------------------------

/// `SelectDirectoryDialog`: picks a folder (several with
/// `ofAllowMultiSelect`, where the platform can).
#[derive(Debug, Default)]
pub struct SelectDirectoryDialog {
    pub(crate) base: ComponentBase,
    pub title: String,
    pub(crate) initial_dir: String,
    /// The chosen folder after `execute`.
    pub file_name: String,
    pub options: OpenOptions,
    /// `Files`: every chosen folder after `execute`.
    pub files: Strings,
    pub(crate) purpose: String,
    pub(crate) places: Strings,
    pub on_show: Event<()>,
    pub on_close: Event<()>,
}

impl SelectDirectoryDialog {
    crate::property! {
        /// `Title`: the dialog's prompt.
        title, set_title: String;
        /// `InitialDir`: the folder shown first.
        initial_dir, set_initial_dir: String;
        /// `FileName`: the chosen folder after `execute`.
        file_name, set_file_name: String;
        /// `Purpose`: what the folder is for ("open-project"); the recent folders and the system dialog's last
        /// folder are kept per purpose.
        purpose, set_purpose: String;
    }
    /// The places added to the dialog's navigation pane.
    pub fn places(&self) -> Vec<String> {
        self.places.to_vec()
    }
    /// `Places`: folders added to the dialog's navigation pane (project roots, recent projects).
    pub fn set_places(&mut self, places: Vec<String>) {
        self.places.set_from_vec(places);
    }
    pub fn execute(&mut self, app: &mut App) -> bool {
        crate::fire!(self.on_show, app, self, &mut ());
        let title = if self.title.is_empty() {
            "Select a folder".to_string()
        } else {
            self.title.clone()
        };
        let start = if self.file_name.is_empty() {
            self.initial_dir.clone()
        } else {
            self.file_name.clone()
        };
        let multi = self.options.contains(OpenOption::AllowMultiSelect);
        let params = crate::folder_picker::FolderDialogParams {
            title,
            initial: start,
            multi,
            purpose: self.purpose.clone(),
            places: self.places.to_vec(),
        };
        let r = match crate::folder_picker::run(app, &params) {
            Some(d) => {
                self.file_name = d[0].clone();
                self.files = Strings::from(d);
                true
            }
            _ => false,
        };
        crate::fire!(self.on_close, app, self, &mut ());
        r
    }
}

crate::impl_component!(
    SelectDirectoryDialog,
    class = "SelectDirectoryDialog",
    base = base
);
impl Component for SelectDirectoryDialog {}
crate::published! {
    impl SelectDirectoryDialog {
        @base base;
        Title: Str (title, set_title);
        #[meta(editor = "folder")] InitialDir: Str (initial_dir, set_initial_dir);
        #[meta(editor = "folder")] FileName: Str (file_name, set_file_name);
        Purpose: Str (purpose, set_purpose);
        Places: Strings { get(s) s.places.to_vec(); set(s, v) s.places.set_from_vec(v); }
        Options: Set { get(s) s.options; set(s, v) s.options = v; }
        OnShow: Event (on_show);
        OnClose: Event (on_close);
    }
}

pub fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<OpenDialog>();
    classes.register::<SaveDialog>();
    classes.register::<ColorDialog>();
    classes.register::<SelectDirectoryDialog>();
    crate::event::register_args_type::<CanCloseArgs>("ccl::dialogs::CanCloseArgs");
}

// ---- prompts built from controls ------------------------------------------------

/// A modal prompt form: caption, size, OK/Cancel at the bottom right.
fn prompt_form(app: &mut App, caption: &str, w: i32, h: i32) -> ComponentId {
    let form = app.create::<Form>(None);
    let fid = form.id();
    {
        let f = app.get_mut::<Form>(form).unwrap();
        f.form.set_caption(caption);
        f.form.set_border_style(FormBorderStyle::Dialog);
        f.form.set_position(Position::ScreenCenter);
        f.form.ctl.set_size(w, h);
        f.form.ctl.set_constraints(SizeConstraints {
            min_width: 200,
            ..Default::default()
        });
    }
    fid
}

fn prompt_label(app: &mut App, f: ComponentId, text: &str, x: i32, y: i32) -> Handle<Label> {
    let l = app.create_control::<Label>(Some(f), f);
    let lb = app.get_mut::<Label>(l).unwrap();
    lb.set_caption(text);
    lb.ctl.set_position(x, y);
    l
}

fn ok_cancel(app: &mut App, f: ComponentId, w: i32, y: i32) {
    for (i, (caption, result)) in [("OK", ModalResult::Ok), ("Cancel", ModalResult::Cancel)]
        .into_iter()
        .enumerate()
    {
        let b = app.create_control::<Button>(Some(f), f);
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.set_caption(crate::bstr!(caption));
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.modal_result = result;
        btn.ctl.set_bounds(w - 166 + i as i32 * 83, y, 75, 25);
        btn.ctl
            .set_anchors(Anchors::of(&[AnchorKind::Right, AnchorKind::Bottom]));
    }
}

/// `InputQuery`: a modal prompt with an edit box.  Returns `true` and
/// updates `value` when the user pressed OK.
pub fn input_query(app: &mut App, caption: &str, prompt: &str, value: &mut String) -> bool {
    let mut values = [std::mem::take(value)];
    let ok = input_query_multi(app, caption, &[prompt], &mut values);
    *value = std::mem::take(&mut values[0]);
    ok
}

/// `InputQuery` with several fields: one edit per prompt.  A prompt that
/// starts with a control character (`"\u{1}Password:"`, as in Delphi) gets
/// a masked edit.  On OK the values are updated and `true` returned.
pub fn input_query_multi(
    app: &mut App,
    caption: &str,
    prompts: &[&str],
    values: &mut [String],
) -> bool {
    let w = 320;
    let rows = prompts.len().max(1) as i32;
    let fid = prompt_form(app, caption, w, 64 + rows * 52);
    let mut edits = Vec::new();
    for (i, prompt) in prompts.iter().enumerate() {
        let masked = prompt.starts_with(|c: char| c < ' ');
        let text = prompt.trim_start_matches(|c: char| c < ' ');
        let y = 8 + i as i32 * 52;
        prompt_label(app, fid, text, 8, y);
        let edit = app.create_control::<Edit>(Some(fid), fid);
        let e = app.get_mut::<Edit>(edit).unwrap();
        e.set_text(values.get(i).cloned().unwrap_or_default());
        if masked {
            e.set_password_char(Some('*'));
        }
        e.ctl.set_bounds(8, y + 24, w - 16, 23);
        e.ctl.set_anchors(Anchors::of(&[
            AnchorKind::Left,
            AnchorKind::Top,
            AnchorKind::Right,
        ]));
        edits.push(edit);
    }
    ok_cancel(app, fid, w, 16 + rows * 52);
    if let Some(first) = edits.first() {
        app.get_mut::<Form>(Handle::<Form>::from_id(fid))
            .unwrap()
            .form_mut()
            .active_control = Some(first.id());
    }
    let result = app.show_modal(fid);
    let texts: Vec<String> = edits
        .iter()
        .map(|e| {
            app.get::<Edit>(*e)
                .map(|e| e.text().to_string())
                .unwrap_or_default()
        })
        .collect();
    app.destroy(fid);
    if result != ModalResult::Ok {
        return false;
    }
    for (v, t) in values.iter_mut().zip(texts) {
        *v = t;
    }
    true
}

/// `InputBox`: like [`input_query`] but returns the default on cancel.
pub fn input_box(app: &mut App, caption: &str, prompt: &str, default: &str) -> String {
    let mut v = default.to_string();
    input_query(app, caption, prompt, &mut v);
    v
}

/// `PasswordBox`: a masked prompt; empty on cancel.
pub fn password_box(app: &mut App, caption: &str, prompt: &str) -> String {
    let mut v = [String::new()];
    let p = format!("\u{1}{prompt}");
    if input_query_multi(app, caption, &[&p], &mut v) {
        std::mem::take(&mut v[0])
    } else {
        String::new()
    }
}

/// `InputCombo`: a choice from `items`; its index, -1 on cancel.
pub fn input_combo(app: &mut App, caption: &str, prompt: &str, items: &[&str]) -> i32 {
    match combo_prompt(app, caption, prompt, items, false) {
        Some((i, _)) => i,
        None => -1,
    }
}

/// `InputComboEx`: a choice from `items` or (with `allow_custom`) a typed
/// text; empty on cancel.
pub fn input_combo_ex(
    app: &mut App,
    caption: &str,
    prompt: &str,
    items: &[&str],
    allow_custom: bool,
) -> String {
    combo_prompt(app, caption, prompt, items, allow_custom)
        .map(|(_, t)| t)
        .unwrap_or_default()
}

fn combo_prompt(
    app: &mut App,
    caption: &str,
    prompt: &str,
    items: &[&str],
    allow_custom: bool,
) -> Option<(i32, String)> {
    let w = 320;
    let fid = prompt_form(app, caption, w, 120);
    prompt_label(app, fid, prompt, 8, 8);
    let combo = app.create_control::<ComboBox>(Some(fid), fid);
    {
        let c = app.get_mut::<ComboBox>(combo).unwrap();
        c.set_style(if allow_custom {
            ComboBoxStyle::DropDown
        } else {
            ComboBoxStyle::DropDownList
        });
        c.items_mut()
            .set_from_vec(items.iter().map(|s| s.to_string()).collect());
        if !items.is_empty() {
            c.set_item_index(0);
        }
        c.ctl.set_bounds(8, 32, w - 16, 23);
    }
    ok_cancel(app, fid, w, 80);
    app.get_mut::<Form>(Handle::<Form>::from_id(fid))
        .unwrap()
        .form_mut()
        .active_control = Some(combo.id());
    let result = app.show_modal(fid);
    let chosen = app
        .get::<ComboBox>(combo)
        .map(|c| (c.item_index(), c.text().to_string()));
    app.destroy(fid);
    if result != ModalResult::Ok {
        return None;
    }
    chosen
}

/// The form of a running `input_query`, for tests and scripted widgetsets:
/// the edit is the first `Edit` on the active modal form.
pub fn active_input_edit(app: &App) -> Option<crate::component::Handle<Edit>> {
    active_input_edits(app).into_iter().next()
}

/// Every edit of the active prompt form, top to bottom.
pub fn active_input_edits(app: &App) -> Vec<crate::component::Handle<Edit>> {
    let Some(f) = app.screen.active_form() else {
        return Vec::new();
    };
    let Some(fc) = app.control(f) else {
        return Vec::new();
    };
    fc.ctl()
        .children()
        .iter()
        .copied()
        .filter(|c| app.get::<Edit>(*c).is_some())
        .map(|id| id.typed())
        .collect()
}

// ---- message dialogs ---------------------------------------------------------------

/// The caption a button of `MessageDlg` shows (in the UI culture with
/// feature `i18n`).
pub fn button_caption(b: MsgDlgBtn) -> &'static str {
    crate::bstr!(english_button_caption(b))
}

#[inline]
fn english_button_caption(b: MsgDlgBtn) -> &'static str {
    match b {
        MsgDlgBtn::Yes => "&Yes",
        MsgDlgBtn::No => "&No",
        MsgDlgBtn::Ok => "OK",
        MsgDlgBtn::Cancel => "Cancel",
        MsgDlgBtn::Abort => "&Abort",
        MsgDlgBtn::Retry => "&Retry",
        MsgDlgBtn::Ignore => "&Ignore",
        MsgDlgBtn::All => "&All",
        MsgDlgBtn::NoToAll => "N&o to All",
        MsgDlgBtn::YesToAll => "Yes to &All",
        MsgDlgBtn::Close => "&Close",
    }
}

fn type_caption(t: MsgDlgType) -> &'static str {
    crate::bstr!(english_type_caption(t))
}

#[inline]
fn english_type_caption(t: MsgDlgType) -> &'static str {
    match t {
        MsgDlgType::Warning => "Warning",
        MsgDlgType::Error => "Error",
        MsgDlgType::Information => "Information",
        MsgDlgType::Confirmation => "Confirm",
        MsgDlgType::Custom => "",
    }
}

/// `CreateMessageDialog`: the message form (not shown yet) with a button
/// per `(caption, result)`; `default` is the result Enter gives.  Show it
/// with `app.show_modal` and destroy it afterwards.  The buttons are named
/// after their captions (`&Save` is `Save`).
pub fn create_message_dialog(
    app: &mut App,
    caption: &str,
    msg: &str,
    dlg_type: MsgDlgType,
    buttons: &[(String, ModalResult)],
    default: Option<ModalResult>,
) -> ComponentId {
    let caption = if caption.is_empty() {
        type_caption(dlg_type).to_string()
    } else {
        caption.to_string()
    };
    let font = Font::default();
    let (text_w, lines, lh) = {
        let m = app.metrics();
        let lines = crate::stdctrls::wrap_text(msg, 340, m, &font).len().max(1) as i32;
        (340, lines, m.text_height(&font))
    };
    let icon = match dlg_type {
        MsgDlgType::Warning => "!",
        MsgDlgType::Error => "x",
        MsgDlgType::Information => "i",
        MsgDlgType::Confirmation => "?",
        MsgDlgType::Custom => "",
    };
    let x = if icon.is_empty() { 16 } else { 60 };
    let bw = 82;
    let w = (x + text_w + 16).max(buttons.len() as i32 * bw + 32);
    let text_h = lines * lh;
    let by = 16 + text_h.max(32) + 16;
    let fid = prompt_form(app, &caption, w, by + 25 + 16 + 30);
    if !icon.is_empty() {
        let l = prompt_label(app, fid, icon, 22, 14);
        let color = match dlg_type {
            MsgDlgType::Warning => Color::Rgb(200, 130, 0),
            MsgDlgType::Error => Color::Rgb(200, 30, 30),
            _ => Color::Rgb(0, 90, 180),
        };
        app.get_mut::<Label>(l).unwrap().ctl.set_font(
            Font {
                size: 20,
                color,
                ..Font::default()
            }
            .with_style(FontStyle::Bold),
        );
    }
    let l = prompt_label(app, fid, msg, x, 16);
    {
        let lb = app.get_mut::<Label>(l).unwrap();
        lb.set_word_wrap(true);
        lb.ctl.set_auto_size(false);
        lb.ctl.set_bounds(x, 16, text_w, text_h);
    }
    let default = default.or_else(|| buttons.first().map(|b| b.1));
    let mut bx = w - 16 - buttons.len() as i32 * bw + 6;
    for (cap, result) in buttons {
        let name: String = cap.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let b = app.create_named::<Button>(Some(fid), &name);
        app.set_parent(b.id(), Some(fid));
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.set_caption(cap.as_str());
        btn.modal_result = *result;
        btn.default = Some(*result) == default;
        btn.cancel = *result == ModalResult::Cancel || (buttons.len() == 1);
        btn.ctl.set_bounds(bx, by, 76, 25);
        bx += bw;
        if Some(*result) == default {
            app.get_mut::<Form>(Handle::<Form>::from_id(fid))
                .unwrap()
                .form_mut()
                .active_control = Some(b.id());
        }
    }
    fid
}

/// `QuestionDlg`: a message with buttons of your own captions; the result
/// of the button pressed (`Cancel` when closed).
pub fn question_dlg(
    app: &mut App,
    caption: &str,
    msg: &str,
    dlg_type: MsgDlgType,
    buttons: &[(ModalResult, &str)],
    default: Option<ModalResult>,
) -> ModalResult {
    let list: Vec<(String, ModalResult)> =
        buttons.iter().map(|(r, c)| (c.to_string(), *r)).collect();
    let f = create_message_dialog(app, caption, msg, dlg_type, &list, default);
    let r = app.show_modal(f);
    app.destroy(f);
    r
}

/// `MessageDlg` with a default button (`DefaultButton`): the native message
/// box where the widgetset has one.
pub fn message_dlg_def(
    app: &mut App,
    caption: &str,
    msg: &str,
    dlg_type: MsgDlgType,
    buttons: MsgDlgButtons,
    default: MsgDlgBtn,
) -> ModalResult {
    prompt(app, caption, msg, dlg_type, buttons, Some(default))
}

/// The message box of `message_dlg`/`message_dlg_def`: the widgetset's
/// native one, or CCL's own dialog when the native one cannot show exactly
/// these buttons.
pub(crate) fn prompt(
    app: &mut App,
    caption: &str,
    msg: &str,
    dlg_type: MsgDlgType,
    buttons: MsgDlgButtons,
    default: Option<MsgDlgBtn>,
) -> ModalResult {
    if !app.with_ws(|_, ws| ws.can_prompt_natively(buttons)) {
        let list: Vec<(String, ModalResult)> = buttons
            .iter()
            .map(|b| (button_caption(b).to_string(), b.modal_result()))
            .collect();
        let f = create_message_dialog(
            app,
            caption,
            msg,
            dlg_type,
            &list,
            default.map(|b| b.modal_result()),
        );
        let r = app.show_modal(f);
        app.destroy(f);
        return r;
    }
    app.with_ws(|app, ws| ws.prompt_user_for(app, caption, msg, dlg_type, buttons, default))
}

/// `MessageDlgPos`: the message at `pos` (screen coordinates), built from
/// controls; `default` is the button Enter presses.
pub fn message_dlg_pos(
    app: &mut App,
    msg: &str,
    dlg_type: MsgDlgType,
    buttons: MsgDlgButtons,
    pos: Point,
    default: Option<MsgDlgBtn>,
) -> ModalResult {
    let list: Vec<(String, ModalResult)> = buttons
        .iter()
        .map(|b| (button_caption(b).to_string(), b.modal_result()))
        .collect();
    let f = create_message_dialog(
        app,
        "",
        msg,
        dlg_type,
        &list,
        default.map(|b| b.modal_result()),
    );
    if let Some(fm) = app.form_mut(f) {
        fm.form_mut().set_position(Position::Designed);
        fm.ctl_mut().set_position(pos.x, pos.y);
    }
    let r = app.show_modal(f);
    app.destroy(f);
    r
}

/// `ShowMessagePos`.
pub fn show_message_pos(app: &mut App, msg: &str, pos: Point) {
    message_dlg_pos(
        app,
        msg,
        MsgDlgType::Custom,
        MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
        pos,
        None,
    );
}

/// `SelectDirectory(Caption, Root, Directory)`: `true` and the folder in
/// `dir` when one was chosen.
pub fn select_directory(app: &mut App, caption: &str, root: &str, dir: &mut String) -> bool {
    let start = if dir.is_empty() {
        root.to_string()
    } else {
        dir.clone()
    };
    let params = crate::folder_picker::FolderDialogParams::new(caption, &start);
    match crate::folder_picker::run(app, &params).and_then(|d| d.into_iter().next()) {
        Some(d) => {
            *dir = d;
            true
        }
        None => false,
    }
}

/// `PromptForFileName`: an open (or, with `save`, save) dialog; `true` and
/// the file in `file_name` when one was chosen.
pub fn prompt_for_file_name(
    app: &mut App,
    file_name: &mut String,
    filter: &str,
    default_ext: &str,
    title: &str,
    initial_dir: &str,
    save: bool,
) -> bool {
    let mut d = FileDialogBase {
        title: title.to_string(),
        filter: filter.to_string(),
        default_ext: default_ext.to_string(),
        initial_dir: initial_dir.to_string(),
        file_name: file_name.clone(),
        ..Default::default()
    };
    if save {
        d.options.include(OpenOption::OverwritePrompt);
    } else {
        d.options.include(OpenOption::FileMustExist);
    }
    if d.execute(app, save) {
        *file_name = d.file_name;
        true
    } else {
        false
    }
}
