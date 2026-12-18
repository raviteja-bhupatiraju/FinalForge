//! Edits with a button (Lazarus `editbtn.pas`): `EditButton`,
//! `FileNameEdit` and `DirectoryEdit`.
//!
//! Each is a small container that owns an edit and a "..." button (neither
//! is streamed); the text lives in the control and is shown in the edit.
//! The button (`ButtonCaption`, `ButtonHint`, `Flat`, `Images`/
//! `ImageIndex`, `ButtonOnlyWhenFocused`) and the edit (`TextHint`,
//! `MaxLength`, `CharCase`, `NumbersOnly`, `Alignment`) are set through the
//! control.

use crate::app::App;
use crate::buttons::SpeedButton;
use crate::component::{Component, ComponentId};
use crate::controls::*;
use crate::dialogs::{OpenOption, OpenOptions};
use crate::event::Event;
use crate::lineedit::EditCharCase;
use crate::stdctrls::Edit;
use crate::types::*;

/// The button's and the edit's settings, shared by the three classes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ButtonSettings {
    pub(crate) button_width: i32,
    pub(crate) direct_input: bool,
    pub(crate) button_caption: String,
    pub(crate) button_hint: String,
    pub(crate) only_when_focused: bool,
    pub(crate) flat: bool,
    pub(crate) images: Option<ComponentId>,
    pub(crate) image_index: i32,
    pub(crate) text_hint: String,
    pub(crate) max_length: i32,
    pub(crate) char_case: EditCharCase,
    pub(crate) numbers_only: bool,
    pub(crate) alignment: Alignment,
}

impl Default for ButtonSettings {
    fn default() -> Self {
        ButtonSettings {
            button_width: 23,
            direct_input: true,
            button_caption: "...".into(),
            button_hint: String::new(),
            only_when_focused: false,
            flat: false,
            images: None,
            image_index: -1,
            text_hint: String::new(),
            max_length: 0,
            char_case: EditCharCase::Normal,
            numbers_only: false,
            alignment: Alignment::LeftJustify,
        }
    }
}

/// The edit and the button, and keeping them laid out.
#[derive(Debug, Default)]
struct EditParts {
    edit: Option<ComponentId>,
    button: Option<ComponentId>,
}

impl EditParts {
    /// Creates the parts on first use; `on_text` gets the edited text and
    /// `on_button` the button clicks, both with the owner taken out.
    fn ensure<T: Component>(
        &mut self,
        app: &mut App,
        me: ComponentId,
        on_text: fn(&mut T, &mut App, String),
        on_button: fn(&mut T, &mut App),
        on_focus: fn(&mut T, &mut App),
    ) {
        if self.edit.is_none_or(|e| !app.exists(e)) {
            let e = app.create_control::<Edit>(Some(me), me).id();
            if let Some(ed) = app.get_mut::<Edit>(e) {
                ed.on_change.set(move |app, sender, _| {
                    let text = sender
                        .downcast_ref::<Edit>()
                        .map(|e| e.text().to_string())
                        .unwrap_or_default();
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<T, _>(me, |app, s| on_text(s, app, text));
                    });
                });
                // `ButtonOnlyWhenFocused`: the button follows the focus.
                let focus = move |app: &mut App, sender: &mut dyn Component, _: &mut ()| {
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<T, _>(me, |app, s| on_focus(s, app));
                    });
                };
                ed.ctl.on_enter.set(focus);
                ed.ctl.on_exit.set(focus);
            }
            self.edit = Some(e);
        }
        if self.button.is_none_or(|b| !app.exists(b)) {
            let b = app.create_control::<SpeedButton>(Some(me), me).id();
            if let Some(sb) = app.get_mut::<SpeedButton>(b) {
                sb.ctl.set_caption("...");
                sb.ctl.on_click.set(move |app, sender, _| {
                    let sid = sender.base().id();
                    app.defer_until_back(sid, move |app| {
                        app.with_taken_as::<T, _>(me, |app, s| on_button(s, app));
                    });
                });
            }
            self.button = Some(b);
        }
    }
    fn layout(&self, app: &mut App, size: Size, text: &str, s: &ButtonSettings) {
        let focused = self.edit.is_some_and(|e| app.focused() == Some(e));
        let show = !s.only_when_focused || focused;
        let bw = if show { s.button_width.min(size.cx) } else { 0 };
        if let Some(ed) = self.edit.and_then(|e| app.get_mut::<Edit>(e)) {
            let r = Rect::bounds(0, 0, (size.cx - bw).max(0), size.cy);
            if ed.ctl.bounds() != r {
                ed.ctl.set_bounds_rect(r);
            }
            if ed.text() != text {
                ed.set_text(text);
            }
            ed.set_read_only(!s.direct_input);
            ed.set_text_hint(s.text_hint.clone());
            ed.set_max_length(s.max_length);
            ed.set_char_case(s.char_case);
            ed.set_numbers_only(s.numbers_only);
            ed.set_alignment(s.alignment);
        }
        if let Some(sb) = self.button.and_then(|b| app.get_mut::<SpeedButton>(b)) {
            let r = Rect::bounds((size.cx - bw).max(0), 0, bw, size.cy);
            if sb.ctl.bounds() != r {
                sb.ctl.set_bounds_rect(r);
            }
            if sb.ctl.visible() != show {
                sb.ctl.set_visible(show);
            }
            if sb.caption() != s.button_caption {
                sb.set_caption(s.button_caption.clone());
            }
            if sb.ctl.hint() != s.button_hint {
                sb.ctl.set_hint(s.button_hint.clone());
            }
            if sb.flat != s.flat || sb.images != s.images || sb.image_index != s.image_index {
                sb.flat = s.flat;
                sb.images = s.images;
                sb.image_index = s.image_index;
                sb.ctl.invalidate();
            }
        }
    }
}

macro_rules! edit_button_control {
    ($ty:ident, $cls:literal) => {
        crate::impl_component!($ty, class = $cls, control = ctl);
        impl Component for $ty {
            fn after_construction(&mut self, app: &mut App) {
                self.relayout(app);
            }
            fn loaded(&mut self, app: &mut App) {
                self.relayout(app);
            }
            fn wants_idle(&self) -> bool {
                self.pending
            }
            fn idle(&mut self, app: &mut App) {
                if self.pending {
                    self.relayout(app);
                }
            }
        }
        impl Control for $ty {
            fn accepts_children(&self) -> bool {
                false
            }
            fn can_focus(&self) -> bool {
                false
            }
            fn resize(&mut self, app: &mut App) {
                self.relayout(app);
                if !self.ctl.base.is_loading() {
                    crate::fire!(self.ctl.on_resize, app, self, &mut ());
                }
            }
            fn paint(&self, c: &mut dyn crate::graphics::Canvas, info: &PaintInfo) {
                c.fill_rect(
                    Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()),
                    info.color,
                );
            }
        }
        impl $ty {
            fn focus_moved(&mut self, app: &mut App) {
                if self.bs.only_when_focused {
                    self.relayout(app);
                }
            }
            /// The inner edit.
            pub fn edit(&self) -> Option<ComponentId> {
                self.parts.edit
            }
            /// `ButtonWidth`: the width of the button at the right.
            pub fn button_width(&self) -> i32 {
                self.bs.button_width
            }
            /// `ButtonWidth := w`; the parts are laid out again when idle.
            pub fn set_button_width(&mut self, w: i32) {
                self.set_bs(|s| s.button_width = w);
            }
            /// `DirectInput`: the text can be typed, not only picked.
            pub fn direct_input(&self) -> bool {
                self.bs.direct_input
            }
            /// `DirectInput := v`; the edit follows when idle.
            pub fn set_direct_input(&mut self, v: bool) {
                self.set_bs(|s| s.direct_input = v);
            }
            /// `ButtonCaption`.
            pub fn button_caption(&self) -> &str {
                &self.bs.button_caption
            }
            pub fn set_button_caption(&mut self, v: impl Into<String>) {
                let v = v.into();
                self.set_bs(|s| s.button_caption = v);
            }
            /// `ButtonHint`.
            pub fn button_hint(&self) -> &str {
                &self.bs.button_hint
            }
            pub fn set_button_hint(&mut self, v: impl Into<String>) {
                let v = v.into();
                self.set_bs(|s| s.button_hint = v);
            }
            /// `ButtonOnlyWhenFocused`.
            pub fn button_only_when_focused(&self) -> bool {
                self.bs.only_when_focused
            }
            pub fn set_button_only_when_focused(&mut self, v: bool) {
                self.set_bs(|s| s.only_when_focused = v);
            }
            /// `Flat`: the button is drawn flat.
            pub fn flat(&self) -> bool {
                self.bs.flat
            }
            pub fn set_flat(&mut self, v: bool) {
                self.set_bs(|s| s.flat = v);
            }
            /// `Images` / `ImageIndex`: the button's picture.
            pub fn images(&self) -> Option<ComponentId> {
                self.bs.images
            }
            pub fn set_images(&mut self, v: Option<ComponentId>) {
                self.set_bs(|s| s.images = v);
            }
            pub fn image_index(&self) -> i32 {
                self.bs.image_index
            }
            pub fn set_image_index(&mut self, v: i32) {
                self.set_bs(|s| s.image_index = v);
            }
            /// `TextHint`.
            pub fn text_hint(&self) -> &str {
                &self.bs.text_hint
            }
            pub fn set_text_hint(&mut self, v: impl Into<String>) {
                let v = v.into();
                self.set_bs(|s| s.text_hint = v);
            }
            /// `MaxLength`.
            pub fn max_length(&self) -> i32 {
                self.bs.max_length
            }
            pub fn set_max_length(&mut self, v: i32) {
                self.set_bs(|s| s.max_length = v);
            }
            /// `CharCase`.
            pub fn char_case(&self) -> EditCharCase {
                self.bs.char_case
            }
            pub fn set_char_case(&mut self, v: EditCharCase) {
                self.set_bs(|s| s.char_case = v);
            }
            /// `NumbersOnly`.
            pub fn numbers_only(&self) -> bool {
                self.bs.numbers_only
            }
            pub fn set_numbers_only(&mut self, v: bool) {
                self.set_bs(|s| s.numbers_only = v);
            }
            /// `Alignment`.
            pub fn alignment(&self) -> Alignment {
                self.bs.alignment
            }
            pub fn set_alignment(&mut self, v: Alignment) {
                self.set_bs(|s| s.alignment = v);
            }
            fn set_bs(&mut self, f: impl FnOnce(&mut ButtonSettings)) {
                let old = self.bs.clone();
                f(&mut self.bs);
                if self.bs != old {
                    self.pending = true;
                }
            }
        }
    };
}

/// The published properties the three classes share, after their own.
macro_rules! edit_button_published {
    ($ty:ident { $($own:tt)* }) => {
        crate::published! {
            impl $ty {
                @base ctl;
                $($own)*
                ButtonWidth: Int { get(s) s.bs.button_width; set(s, v) s.set_button_width(v); }
                DirectInput: Bool { get(s) s.bs.direct_input; set(s, v) s.set_direct_input(v); }
                ButtonCaption: Str { get(s) s.bs.button_caption.clone(); set(s, v) s.set_button_caption(v); }
                ButtonHint: Str { get(s) s.bs.button_hint.clone(); set(s, v) s.set_button_hint(v); }
                ButtonOnlyWhenFocused: Bool { get(s) s.bs.only_when_focused; set(s, v) s.set_button_only_when_focused(v); }
                Flat: Bool { get(s) s.bs.flat; set(s, v) s.set_flat(v); }
                Images: Ref { get(s) s.bs.images; set(s, v) s.set_images(v); }
                ImageIndex: Int { get(s) s.bs.image_index; set(s, v) s.set_image_index(v); }
                TextHint: Str { get(s) s.bs.text_hint.clone(); set(s, v) s.set_text_hint(v); }
                MaxLength: Int { get(s) s.bs.max_length; set(s, v) s.set_max_length(v); }
                CharCase: Ident { get(s) s.bs.char_case; set(s, v) s.set_char_case(v); }
                NumbersOnly: Bool { get(s) s.bs.numbers_only; set(s, v) s.set_numbers_only(v); }
                Alignment: Ident { get(s) s.bs.alignment; set(s, v) s.set_alignment(v); }
            }
        }
    };
}

/// `EditButton`: an edit with a button that fires `OnButtonClick`.
#[derive(Debug)]
pub struct EditButton {
    pub(crate) ctl: ControlBase,
    text: String,
    pub(crate) bs: ButtonSettings,
    parts: EditParts,
    pending: bool,
    pub on_change: Event<()>,
    pub on_button_click: Event<()>,
}

impl Default for EditButton {
    fn default() -> Self {
        EditButton {
            ctl: ControlBase::with_size(120, 23),
            text: String::new(),
            bs: ButtonSettings::default(),
            parts: EditParts::default(),
            pending: true,
            on_change: Event::new(),
            on_button_click: Event::new(),
        }
    }
}

impl EditButton {
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn set_text(&mut self, s: impl Into<String>) {
        self.text = s.into();
        self.pending = true;
    }
    fn text_edited(&mut self, app: &mut App, text: String) {
        if text != self.text {
            self.text = text;
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    fn button_clicked(&mut self, app: &mut App) {
        crate::fire!(self.on_button_click, app, self, &mut ());
    }
    fn relayout(&mut self, app: &mut App) {
        self.pending = false;
        let me = self.ctl.base.id();
        self.parts.ensure::<EditButton>(
            app,
            me,
            EditButton::text_edited,
            EditButton::button_clicked,
            EditButton::focus_moved,
        );
        self.parts
            .layout(app, self.ctl.size(), &self.text, &self.bs);
    }
}

edit_button_control!(EditButton, "EditButton");

edit_button_published! {
    EditButton {
        Text: Str { get(s) s.text.clone(); set(s, v) s.set_text(v); }
        OnChange: Event (on_change);
        OnButtonClick: Event (on_button_click);
    }
}

crate::ccl_enum! {
    pub enum FileDialogKind {
        Open => "dkOpen",
        Save => "dkSave",
    }
}

/// `FileNameEdit`: an edit whose button opens a file dialog.
#[derive(Debug)]
pub struct FileNameEdit {
    pub(crate) ctl: ControlBase,
    file_name: String,
    pub(crate) filter: String,
    pub(crate) filter_index: i32,
    pub(crate) default_ext: String,
    pub(crate) initial_dir: String,
    pub(crate) dialog_kind: FileDialogKind,
    pub(crate) dialog_title: String,
    pub(crate) dialog_options: OpenOptions,
    pub(crate) bs: ButtonSettings,
    parts: EditParts,
    pending: bool,
    pub on_change: Event<()>,
    pub on_accept_file_name: Event<String>,
    /// `OnButtonClick`: before the dialog shows.
    pub on_button_click: Event<()>,
}

impl Default for FileNameEdit {
    fn default() -> Self {
        FileNameEdit {
            ctl: ControlBase::with_size(160, 23),
            file_name: String::new(),
            filter: String::new(),
            filter_index: 1,
            default_ext: String::new(),
            initial_dir: String::new(),
            dialog_kind: FileDialogKind::Open,
            dialog_title: String::new(),
            dialog_options: OpenOptions::empty(),
            bs: ButtonSettings::default(),
            parts: EditParts::default(),
            pending: true,
            on_change: Event::new(),
            on_accept_file_name: Event::new(),
            on_button_click: Event::new(),
        }
    }
}

impl FileNameEdit {
    crate::property! {
        /// `Filter`: the dialog's file type filter (`Text|*.txt|All|*.*`).
        filter, set_filter: String;
        /// `FilterIndex`: the filter chosen first (from 1).
        filter_index, set_filter_index: i32;
        /// `DefaultExt`: added to a name typed without one.
        default_ext, set_default_ext: String;
        /// `InitialDir`: the folder the dialog starts in.
        initial_dir, set_initial_dir: String;
        /// `DialogKind`: an Open or a Save dialog.
        dialog_kind, set_dialog_kind: FileDialogKind;
        /// `DialogTitle`: the dialog's caption.
        dialog_title, set_dialog_title: String;
        /// `DialogOptions`.
        dialog_options, set_dialog_options: OpenOptions;
    }
    /// `FileName`: the chosen file.
    pub fn file_name(&self) -> &str {
        &self.file_name
    }
    pub fn set_file_name(&mut self, s: impl Into<String>) {
        self.file_name = s.into();
        self.pending = true;
    }
    fn text_edited(&mut self, app: &mut App, text: String) {
        if text != self.file_name {
            self.file_name = text;
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    fn button_clicked(&mut self, app: &mut App) {
        crate::fire!(self.on_button_click, app, self, &mut ());
        self.run_dialog(app);
    }
    /// `RunDialog`: shows the file dialog; the file chosen goes through
    /// `OnAcceptFileName` into `FileName`.
    pub fn run_dialog(&mut self, app: &mut App) -> bool {
        let save = self.dialog_kind == FileDialogKind::Save;
        let o = self.dialog_options;
        let params = crate::widgetset::FileDialogParams {
            title: self.dialog_title.clone(),
            filter: self.filter.clone(),
            filter_index: self.filter_index.max(1),
            initial_dir: self.initial_dir.clone(),
            file_name: self.file_name.clone(),
            default_ext: self.default_ext.clone(),
            multi_select: o.contains(OpenOption::AllowMultiSelect),
            must_exist: !save || o.contains(OpenOption::FileMustExist),
            overwrite_prompt: save || o.contains(OpenOption::OverwritePrompt),
            save,
        };
        let Some(mut chosen) = app
            .with_ws(|app, ws| ws.file_dialog(app, &params))
            .and_then(|f| f.into_iter().next())
        else {
            return false;
        };
        crate::fire!(self.on_accept_file_name, app, self, &mut chosen);
        self.file_name = chosen;
        self.relayout(app);
        crate::fire!(self.on_change, app, self, &mut ());
        true
    }
    fn relayout(&mut self, app: &mut App) {
        self.pending = false;
        let me = self.ctl.base.id();
        self.parts.ensure::<FileNameEdit>(
            app,
            me,
            FileNameEdit::text_edited,
            FileNameEdit::button_clicked,
            FileNameEdit::focus_moved,
        );
        self.parts
            .layout(app, self.ctl.size(), &self.file_name, &self.bs);
    }
}

edit_button_control!(FileNameEdit, "FileNameEdit");

edit_button_published! {
    FileNameEdit {
        #[meta(editor = "file")] FileName: Str { get(s) s.file_name.clone(); set(s, v) s.set_file_name(v); }
        Filter: Str (filter, set_filter);
        FilterIndex: Int (filter_index, set_filter_index);
        DefaultExt: Str (default_ext, set_default_ext);
        #[meta(editor = "folder")] InitialDir: Str (initial_dir, set_initial_dir);
        DialogKind: Ident (dialog_kind, set_dialog_kind);
        DialogTitle: Str (dialog_title, set_dialog_title);
        DialogOptions: Set (dialog_options, set_dialog_options);
        OnChange: Event (on_change);
        OnAcceptFileName: Event (on_accept_file_name);
        OnButtonClick: Event (on_button_click);
    }
}

/// `DirectoryEdit`: an edit whose button opens a folder picker.
#[derive(Debug)]
pub struct DirectoryEdit {
    pub(crate) ctl: ControlBase,
    directory: String,
    pub(crate) root_dir: String,
    pub(crate) dialog_title: String,
    pub(crate) bs: ButtonSettings,
    parts: EditParts,
    pending: bool,
    pub on_change: Event<()>,
    /// `OnAcceptDirectory`: the folder picked (the handler may change it).
    pub on_accept_directory: Event<String>,
    /// `OnButtonClick`: before the picker shows.
    pub on_button_click: Event<()>,
}

impl Default for DirectoryEdit {
    fn default() -> Self {
        DirectoryEdit {
            ctl: ControlBase::with_size(160, 23),
            directory: String::new(),
            root_dir: String::new(),
            dialog_title: String::new(),
            bs: ButtonSettings::default(),
            parts: EditParts::default(),
            pending: true,
            on_change: Event::new(),
            on_accept_directory: Event::new(),
            on_button_click: Event::new(),
        }
    }
}

impl DirectoryEdit {
    crate::property! {
        /// `RootDir`: the folder the picker starts in while empty.
        root_dir, set_root_dir: String;
        /// `DialogTitle`: the picker's caption.
        dialog_title, set_dialog_title: String;
    }
    /// `Directory`: the chosen folder.
    pub fn directory(&self) -> &str {
        &self.directory
    }
    pub fn set_directory(&mut self, s: impl Into<String>) {
        self.directory = s.into();
        self.pending = true;
    }
    fn text_edited(&mut self, app: &mut App, text: String) {
        if text != self.directory {
            self.directory = text;
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    fn button_clicked(&mut self, app: &mut App) {
        crate::fire!(self.on_button_click, app, self, &mut ());
        self.run_dialog(app);
    }
    /// `RunDialog`: shows the folder picker; the folder chosen goes
    /// through `OnAcceptDirectory` into `Directory`.
    pub fn run_dialog(&mut self, app: &mut App) -> bool {
        let title = if self.dialog_title.is_empty() {
            "Select a folder".to_string()
        } else {
            self.dialog_title.clone()
        };
        let start = if self.directory.is_empty() {
            self.root_dir.clone()
        } else {
            self.directory.clone()
        };
        let params = crate::folder_picker::FolderDialogParams::new(&title, &start);
        let Some(mut d) =
            crate::folder_picker::run(app, &params).and_then(|d| d.into_iter().next())
        else {
            return false;
        };
        crate::fire!(self.on_accept_directory, app, self, &mut d);
        self.directory = d;
        self.relayout(app);
        crate::fire!(self.on_change, app, self, &mut ());
        true
    }
    fn relayout(&mut self, app: &mut App) {
        self.pending = false;
        let me = self.ctl.base.id();
        self.parts.ensure::<DirectoryEdit>(
            app,
            me,
            DirectoryEdit::text_edited,
            DirectoryEdit::button_clicked,
            DirectoryEdit::focus_moved,
        );
        self.parts
            .layout(app, self.ctl.size(), &self.directory, &self.bs);
    }
}

edit_button_control!(DirectoryEdit, "DirectoryEdit");

edit_button_published! {
    DirectoryEdit {
        #[meta(editor = "folder")] Directory: Str { get(s) s.directory.clone(); set(s, v) s.set_directory(v); }
        #[meta(editor = "folder")] RootDir: Str (root_dir, set_root_dir);
        DialogTitle: Str (dialog_title, set_dialog_title);
        OnChange: Event (on_change);
        OnAcceptDirectory: Event (on_accept_directory);
        OnButtonClick: Event (on_button_click);
    }
}
