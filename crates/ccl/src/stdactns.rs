//! Standard actions (`StdActns`): `EditCopy`, `FileOpen`, `WindowCascade`,
//! ... each a [`StandardAction`] class whose actions find their target by
//! themselves (the focused control, its parents, the active form, the
//! main form: [`App::action_target`]).
//!
//! | Category | Classes | Target |
//! |---|---|---|
//! | Edit | `EditCut`, `EditCopy`, `EditPaste`, `EditSelectAll`, `EditUndo`, `EditRedo`, `EditDelete` | a control with [`Control::handles_edit_commands`](crate::controls::Control::handles_edit_commands) |
//! | File | `FileOpen`, `FileSaveAs` (`Dialog.*`, `OnAccept`, `OnCancel`, `BeforeExecute`), `FileExit` | any |
//! | Search | `SearchFind`, `SearchFindNext`, `SearchReplace` (`FindText`, `ReplaceText`, `OnAccept`) | an edit control |
//! | Window | `WindowClose`, `WindowCascade`, `WindowTileHorizontal`, `WindowTileVertical`, `WindowArrange`, `WindowMinimizeAll` | an MDI form |
//! | Dialog | `ColorSelect` (`Color`, `OnAccept`) | any |
//! | Internet | `BrowseURL` (`URL`) | any |
//! | List | `ListControlCopySelection`, `ListControlDeleteSelection`, `ListControlSelectAll` (`ListControl`) | the `ListControl`, else a focused list |
//! | Tab | `PreviousTab`, `NextTab` (`TabControl`) | the `TabControl`, else a focused page control |
//!
//! A program that loads forms with standard actions into an
//! [`App::lean`](crate::app::App::lean) registers them with
//! [`register_classes`] (Final Forge adds the call).  Feature
//! `std-actions`.

use crate::actnlist::{Action, StandardAction, register_standard_action};
use crate::app::App;
use crate::component::{ClassRegistry, ComponentId};
use crate::controls::EditCommand;
use crate::event::Event;
use crate::types::*;

/// Fires an event of an action's standard-class properties, with the
/// action as the sender.
fn fire_ext<X: 'static>(app: &mut App, action: &mut Action, ev: fn(&mut X) -> &mut Event<()>) {
    let Some(x) = action.ext_mut::<X>() else {
        return;
    };
    let taken = std::mem::take(ev(x));
    if taken.is_assigned() {
        taken.fire(app, action, &mut ());
    }
    if let Some(x) = action.ext_mut::<X>() {
        ev(x).restore(taken);
    }
}

// ---------------------------------------------------------------------------
// Edit
// ---------------------------------------------------------------------------

/// `TEditCut` & co.: an [`EditCommand`] on the focused edit control.
pub struct EditAction {
    pub class: &'static str,
    pub command: EditCommand,
    pub caption: &'static str,
    pub shortcut: &'static str,
    pub hint: &'static str,
}

impl StandardAction for EditAction {
    fn class_name(&self) -> &'static str {
        self.class
    }
    fn category(&self) -> &'static str {
        "Edit"
    }
    fn init(&self, action: &mut Action) {
        action.set_caption(crate::bstr!(self.caption));
        action.set_category("Edit");
        action.set_hint(self.hint);
        if let Some(s) = ShortCut::parse(self.shortcut) {
            action.set_shortcut(s);
        }
    }
    fn handles_target(&self, app: &App, target: ComponentId) -> bool {
        app.control(target)
            .is_some_and(|c| c.handles_edit_commands())
    }
    fn update_target(&self, app: &mut App, action: &mut Action, target: ComponentId) {
        action.set_enabled(app.edit_command_enabled(target, self.command));
    }
    fn execute_target(&self, app: &mut App, _action: &mut Action, target: ComponentId) {
        app.edit_command(target, self.command);
    }
}

pub static EDIT_CUT: EditAction = EditAction {
    class: "EditCut",
    command: EditCommand::Cut,
    caption: "Cu&t",
    shortcut: "Ctrl+X",
    hint: "Cut|Cuts the selection and puts it on the Clipboard",
};
pub static EDIT_COPY: EditAction = EditAction {
    class: "EditCopy",
    command: EditCommand::Copy,
    caption: "&Copy",
    shortcut: "Ctrl+C",
    hint: "Copy|Copies the selection and puts it on the Clipboard",
};
pub static EDIT_PASTE: EditAction = EditAction {
    class: "EditPaste",
    command: EditCommand::Paste,
    caption: "&Paste",
    shortcut: "Ctrl+V",
    hint: "Paste|Inserts Clipboard contents",
};
pub static EDIT_SELECT_ALL: EditAction = EditAction {
    class: "EditSelectAll",
    command: EditCommand::SelectAll,
    caption: "Select &All",
    shortcut: "Ctrl+A",
    hint: "Select All|Selects the entire document",
};
pub static EDIT_UNDO: EditAction = EditAction {
    class: "EditUndo",
    command: EditCommand::Undo,
    caption: "&Undo",
    shortcut: "Ctrl+Z",
    hint: "Undo|Reverts the last action",
};
pub static EDIT_REDO: EditAction = EditAction {
    class: "EditRedo",
    command: EditCommand::Redo,
    caption: "&Redo",
    shortcut: "Ctrl+Y",
    hint: "Redo|Does the undone action again",
};
pub static EDIT_DELETE: EditAction = EditAction {
    class: "EditDelete",
    command: EditCommand::Delete,
    caption: "&Delete",
    shortcut: "Del",
    hint: "Delete|Erases the selection",
};

// ---------------------------------------------------------------------------
// File
// ---------------------------------------------------------------------------

/// `Dialog` of `FileOpen` / `FileSaveAs`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActionFileDialog {
    pub title: String,
    pub filter: String,
    pub filter_index: i32,
    pub initial_dir: String,
    pub file_name: String,
    pub default_ext: String,
}

crate::published! {
    impl ActionFileDialog {
        Title: Str (title);
        Filter: Str (filter);
        FilterIndex: Int (filter_index);
        #[meta(editor = "folder")] InitialDir: Str (initial_dir);
        #[meta(editor = "file")] FileName: Str (file_name);
        DefaultExt: Str (default_ext);
    }
}

/// The properties of `FileOpen` / `FileSaveAs`.
#[derive(Debug, Default)]
pub struct FileDialogExt {
    pub dialog: ActionFileDialog,
    /// `OnAccept`: a file was chosen (`Dialog.FileName`).
    pub on_accept: Event<()>,
    pub on_cancel: Event<()>,
    pub before_execute: Event<()>,
}

crate::published! {
    impl FileDialogExt {
        Dialog: Object (dialog);
        BeforeExecute: Event (before_execute);
        OnAccept: Event (on_accept);
        OnCancel: Event (on_cancel);
    }
}

/// `TFileOpen` / `TFileSaveAs`.
pub struct FileDialogAction {
    pub class: &'static str,
    pub save: bool,
    pub caption: &'static str,
    pub shortcut: &'static str,
    pub hint: &'static str,
}

impl StandardAction for FileDialogAction {
    fn class_name(&self) -> &'static str {
        self.class
    }
    fn category(&self) -> &'static str {
        "File"
    }
    fn init(&self, action: &mut Action) {
        action.set_caption(crate::bstr!(self.caption));
        action.set_category("File");
        action.set_hint(self.hint);
        if let Some(s) = ShortCut::parse(self.shortcut) {
            action.set_shortcut(s);
        }
    }
    fn extension(&self) -> Option<Box<dyn crate::actnlist::ActionExt>> {
        Some(Box::new(FileDialogExt::default()))
    }
    fn handles_target(&self, _app: &App, _target: ComponentId) -> bool {
        true
    }
    fn execute_target(&self, app: &mut App, action: &mut Action, _target: ComponentId) {
        fire_ext::<FileDialogExt>(app, action, |x| &mut x.before_execute);
        let Some(d) = action.ext::<FileDialogExt>().map(|x| x.dialog.clone()) else {
            return;
        };
        let params = crate::widgetset::FileDialogParams {
            title: d.title,
            filter: d.filter,
            filter_index: d.filter_index,
            initial_dir: d.initial_dir,
            file_name: d.file_name,
            default_ext: d.default_ext,
            multi_select: false,
            must_exist: !self.save,
            overwrite_prompt: self.save,
            save: self.save,
        };
        let chosen = app
            .with_ws(|app, ws| ws.file_dialog(app, &params))
            .and_then(|f| f.into_iter().next());
        match chosen {
            Some(f) => {
                if let Some(x) = action.ext_mut::<FileDialogExt>() {
                    x.dialog.file_name = f;
                }
                fire_ext::<FileDialogExt>(app, action, |x| &mut x.on_accept);
            }
            None => fire_ext::<FileDialogExt>(app, action, |x| &mut x.on_cancel),
        }
    }
}

pub static FILE_OPEN: FileDialogAction = FileDialogAction {
    class: "FileOpen",
    save: false,
    caption: "&Open...",
    shortcut: "Ctrl+O",
    hint: "Open|Opens an existing file",
};
pub static FILE_SAVE_AS: FileDialogAction = FileDialogAction {
    class: "FileSaveAs",
    save: true,
    caption: "Save &As...",
    shortcut: "",
    hint: "Save As|Saves the active file with a new name",
};

/// `TFileExit`: closes the main form (ending the program).
pub struct FileExit;

impl StandardAction for FileExit {
    fn class_name(&self) -> &'static str {
        "FileExit"
    }
    fn category(&self) -> &'static str {
        "File"
    }
    fn init(&self, action: &mut Action) {
        action.set_caption(crate::bstr!("E&xit"));
        action.set_category("File");
        action.set_hint("Exit|Quits the application");
    }
    fn handles_target(&self, _app: &App, _target: ComponentId) -> bool {
        true
    }
    fn execute_target(&self, app: &mut App, _action: &mut Action, _target: ComponentId) {
        match app.main_form() {
            Some(m) => {
                app.close_form(m);
            }
            None => app.terminate(),
        }
    }
}

pub static FILE_EXIT: FileExit = FileExit;

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

/// The properties of the search actions.
#[derive(Debug, Default)]
pub struct SearchExt {
    /// `Dialog.FindText`: what to look for.
    pub find_text: String,
    /// `Dialog.ReplaceText` (`SearchReplace`).
    pub replace_text: String,
    /// `OnAccept`: the user asked to find (or replace); the handler
    /// searches the target.
    pub on_accept: Event<()>,
    pub on_cancel: Event<()>,
}

crate::published! {
    impl SearchExt {
        FindText: Str (find_text);
        ReplaceText: Str (replace_text);
        OnAccept: Event (on_accept);
        OnCancel: Event (on_cancel);
    }
}

crate::ccl_enum! {
    /// Which search action.
    pub enum SearchKind {
        Find => "skFind",
        FindNext => "skFindNext",
        Replace => "skReplace",
    }
}

/// `TSearchFind`, `TSearchFindNext`, `TSearchReplace`: ask for the text
/// (`FindNext` reuses it) and fire `OnAccept`, which searches the target.
pub struct SearchAction {
    pub class: &'static str,
    pub kind: SearchKind,
    pub caption: &'static str,
    pub shortcut: &'static str,
    pub hint: &'static str,
}

impl StandardAction for SearchAction {
    fn class_name(&self) -> &'static str {
        self.class
    }
    fn category(&self) -> &'static str {
        "Search"
    }
    fn init(&self, action: &mut Action) {
        action.set_caption(crate::bstr!(self.caption));
        action.set_category("Search");
        action.set_hint(self.hint);
        if let Some(s) = ShortCut::parse(self.shortcut) {
            action.set_shortcut(s);
        }
    }
    fn extension(&self) -> Option<Box<dyn crate::actnlist::ActionExt>> {
        Some(Box::new(SearchExt::default()))
    }
    fn handles_target(&self, app: &App, target: ComponentId) -> bool {
        app.control(target)
            .is_some_and(|c| c.handles_edit_commands())
    }
    fn update_target(&self, _app: &mut App, action: &mut Action, _target: ComponentId) {
        let ok = self.kind != SearchKind::FindNext
            || action
                .ext::<SearchExt>()
                .is_some_and(|x| !x.find_text.is_empty());
        action.set_enabled(ok);
    }
    fn execute_target(&self, app: &mut App, action: &mut Action, _target: ComponentId) {
        let Some((mut find, mut replace)) = action
            .ext::<SearchExt>()
            .map(|x| (x.find_text.clone(), x.replace_text.clone()))
        else {
            return;
        };
        let ok = match self.kind {
            SearchKind::FindNext if !find.is_empty() => true,
            SearchKind::Find | SearchKind::FindNext => {
                crate::dialogs::input_query(app, "Find", "Text to find:", &mut find)
            }
            SearchKind::Replace => {
                let mut v = [find.clone(), replace.clone()];
                let r = crate::dialogs::input_query_multi(
                    app,
                    "Replace",
                    &["Text to find:", "Replace with:"],
                    &mut v,
                );
                [find, replace] = v;
                r
            }
        };
        if let Some(x) = action.ext_mut::<SearchExt>() {
            x.find_text = find;
            x.replace_text = replace;
        }
        if ok {
            fire_ext::<SearchExt>(app, action, |x| &mut x.on_accept);
        } else {
            fire_ext::<SearchExt>(app, action, |x| &mut x.on_cancel);
        }
    }
}

pub static SEARCH_FIND: SearchAction = SearchAction {
    class: "SearchFind",
    kind: SearchKind::Find,
    caption: "&Find...",
    shortcut: "Ctrl+F",
    hint: "Find|Finds the specified text",
};
pub static SEARCH_FIND_NEXT: SearchAction = SearchAction {
    class: "SearchFindNext",
    kind: SearchKind::FindNext,
    caption: "Find &Next",
    shortcut: "F3",
    hint: "Find Next|Repeats the last find",
};
pub static SEARCH_REPLACE: SearchAction = SearchAction {
    class: "SearchReplace",
    kind: SearchKind::Replace,
    caption: "&Replace...",
    shortcut: "Ctrl+H",
    hint: "Replace|Replaces specific text with different text",
};

// ---------------------------------------------------------------------------
// Window (MDI)
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// What a window action does.
    pub enum WindowCommand {
        Close => "wcClose",
        Cascade => "wcCascade",
        TileHorizontal => "wcTileHorizontal",
        TileVertical => "wcTileVertical",
        Arrange => "wcArrange",
        MinimizeAll => "wcMinimizeAll",
    }
}

/// `TWindowClose`, `TWindowCascade`, ...: the MDI form's children.
pub struct WindowAction {
    pub class: &'static str,
    pub command: WindowCommand,
    pub caption: &'static str,
    pub shortcut: &'static str,
    pub hint: &'static str,
}

fn is_mdi_form(app: &App, id: ComponentId) -> bool {
    app.form(id)
        .is_some_and(|f| f.form().form_style() == FormStyle::MDIForm)
}

impl StandardAction for WindowAction {
    fn class_name(&self) -> &'static str {
        self.class
    }
    fn category(&self) -> &'static str {
        "Window"
    }
    fn init(&self, action: &mut Action) {
        action.set_caption(crate::bstr!(self.caption));
        action.set_category("Window");
        action.set_hint(self.hint);
        if let Some(s) = ShortCut::parse(self.shortcut) {
            action.set_shortcut(s);
        }
    }
    fn handles_target(&self, app: &App, target: ComponentId) -> bool {
        is_mdi_form(app, target)
    }
    fn update_target(&self, app: &mut App, action: &mut Action, target: ComponentId) {
        action.set_enabled(!app.mdi_children(target).is_empty());
    }
    fn execute_target(&self, app: &mut App, _action: &mut Action, target: ComponentId) {
        match self.command {
            WindowCommand::Close => {
                if let Some(c) = app.active_mdi_child(target) {
                    app.close_form(c);
                }
            }
            WindowCommand::Cascade => app.cascade(target),
            WindowCommand::TileHorizontal => app.tile(target, crate::mdi::TileMode::Horizontal),
            WindowCommand::TileVertical => app.tile(target, crate::mdi::TileMode::Vertical),
            WindowCommand::Arrange => app.arrange_icons(target),
            WindowCommand::MinimizeAll => {
                for c in app.mdi_children(target) {
                    app.set_mdi_child_state(c, WindowState::Minimized);
                }
            }
        }
    }
}

pub static WINDOW_CLOSE: WindowAction = WindowAction {
    class: "WindowClose",
    command: WindowCommand::Close,
    caption: "C&lose",
    shortcut: "Ctrl+F4",
    hint: "Close|Closes the active window",
};
pub static WINDOW_CASCADE: WindowAction = WindowAction {
    class: "WindowCascade",
    command: WindowCommand::Cascade,
    caption: "&Cascade",
    shortcut: "",
    hint: "Cascade|Arranges the windows so they overlap",
};
pub static WINDOW_TILE_HORIZONTAL: WindowAction = WindowAction {
    class: "WindowTileHorizontal",
    command: WindowCommand::TileHorizontal,
    caption: "Tile &Horizontally",
    shortcut: "",
    hint: "Tile Horizontally|Arranges the windows side by side",
};
pub static WINDOW_TILE_VERTICAL: WindowAction = WindowAction {
    class: "WindowTileVertical",
    command: WindowCommand::TileVertical,
    caption: "&Tile Vertically",
    shortcut: "",
    hint: "Tile Vertically|Arranges the windows one above the other",
};
pub static WINDOW_ARRANGE: WindowAction = WindowAction {
    class: "WindowArrange",
    command: WindowCommand::Arrange,
    caption: "&Arrange",
    shortcut: "",
    hint: "Arrange|Arranges the minimized windows",
};
pub static WINDOW_MINIMIZE_ALL: WindowAction = WindowAction {
    class: "WindowMinimizeAll",
    command: WindowCommand::MinimizeAll,
    caption: "&Minimize All",
    shortcut: "",
    hint: "Minimize All|Minimizes all windows",
};

// ---------------------------------------------------------------------------
// Dialog, Internet
// ---------------------------------------------------------------------------

/// The properties of `ColorSelect`.
#[derive(Debug, Default)]
pub struct ColorSelectExt {
    /// The color chosen (`Dialog.Color`).
    pub color: Color,
    pub on_accept: Event<()>,
    pub on_cancel: Event<()>,
}

crate::published! {
    impl ColorSelectExt {
        Color: Color (color);
        OnAccept: Event (on_accept);
        OnCancel: Event (on_cancel);
    }
}

/// `TColorSelect`: the color dialog, then `OnAccept` with `Color`.
pub struct ColorSelect;

impl StandardAction for ColorSelect {
    fn class_name(&self) -> &'static str {
        "ColorSelect"
    }
    fn category(&self) -> &'static str {
        "Dialog"
    }
    fn init(&self, action: &mut Action) {
        action.set_caption(crate::bstr!("Select &Color..."));
        action.set_category("Dialog");
        action.set_hint("Color Select");
    }
    fn extension(&self) -> Option<Box<dyn crate::actnlist::ActionExt>> {
        Some(Box::new(ColorSelectExt::default()))
    }
    fn handles_target(&self, _app: &App, _target: ComponentId) -> bool {
        true
    }
    fn execute_target(&self, app: &mut App, action: &mut Action, _target: ComponentId) {
        let initial = action
            .ext::<ColorSelectExt>()
            .map_or(Color::DEFAULT, |x| x.color);
        match app.with_ws(|app, ws| ws.color_dialog(app, initial)) {
            Some(c) => {
                if let Some(x) = action.ext_mut::<ColorSelectExt>() {
                    x.color = c;
                }
                fire_ext::<ColorSelectExt>(app, action, |x| &mut x.on_accept);
            }
            None => fire_ext::<ColorSelectExt>(app, action, |x| &mut x.on_cancel),
        }
    }
}

pub static COLOR_SELECT: ColorSelect = ColorSelect;

/// The properties of `BrowseURL`.
#[derive(Debug, Default)]
pub struct BrowseUrlExt {
    pub url: String,
}

crate::published! {
    impl BrowseUrlExt {
        URL: Str (url);
    }
}

/// `TBrowseURL`: opens `URL` in the system's browser.
pub struct BrowseUrl;

impl StandardAction for BrowseUrl {
    fn class_name(&self) -> &'static str {
        "BrowseURL"
    }
    fn category(&self) -> &'static str {
        "Internet"
    }
    fn init(&self, action: &mut Action) {
        action.set_caption(crate::bstr!("&Browse URL"));
        action.set_category("Internet");
        action.set_hint("Browse|Opens the URL in the browser");
    }
    fn extension(&self) -> Option<Box<dyn crate::actnlist::ActionExt>> {
        Some(Box::new(BrowseUrlExt::default()))
    }
    fn handles_target(&self, _app: &App, _target: ComponentId) -> bool {
        true
    }
    fn update_target(&self, _app: &mut App, action: &mut Action, _target: ComponentId) {
        let ok = action
            .ext::<BrowseUrlExt>()
            .is_some_and(|x| !x.url.is_empty());
        action.set_enabled(ok);
    }
    fn execute_target(&self, _app: &mut App, action: &mut Action, _target: ComponentId) {
        if let Some(x) = action.ext::<BrowseUrlExt>() {
            crate::utils::open_url(&x.url);
        }
    }
}

pub static BROWSE_URL: BrowseUrl = BrowseUrl;

// ---------------------------------------------------------------------------
// List controls, tabs
// ---------------------------------------------------------------------------

/// The property of the list actions.
#[derive(Debug, Default)]
pub struct ListControlExt {
    /// `ListControl`: the list acted on (`None`: the focused one).
    pub list_control: Option<ComponentId>,
}

crate::published! {
    impl ListControlExt {
        ListControl: Ref (list_control);
    }
}

/// `TListControlCopySelection` & co.: an [`EditCommand`] on a list.
pub struct ListAction {
    pub class: &'static str,
    pub command: EditCommand,
    pub caption: &'static str,
    pub hint: &'static str,
}

impl ListAction {
    fn list(action: &Action, target: ComponentId) -> ComponentId {
        action
            .ext::<ListControlExt>()
            .and_then(|x| x.list_control)
            .unwrap_or(target)
    }
}

impl StandardAction for ListAction {
    fn class_name(&self) -> &'static str {
        self.class
    }
    fn category(&self) -> &'static str {
        "List"
    }
    fn init(&self, action: &mut Action) {
        action.set_caption(crate::bstr!(self.caption));
        action.set_category("List");
        action.set_hint(self.hint);
    }
    fn extension(&self) -> Option<Box<dyn crate::actnlist::ActionExt>> {
        Some(Box::new(ListControlExt::default()))
    }
    fn handles_target(&self, app: &App, target: ComponentId) -> bool {
        app.control(target)
            .is_some_and(|c| c.handles_edit_commands())
    }
    fn update_target(&self, app: &mut App, action: &mut Action, target: ComponentId) {
        let list = Self::list(action, target);
        action.set_enabled(app.edit_command_enabled(list, self.command));
    }
    fn execute_target(&self, app: &mut App, action: &mut Action, target: ComponentId) {
        let list = Self::list(action, target);
        app.edit_command(list, self.command);
    }
}

pub static LIST_COPY_SELECTION: ListAction = ListAction {
    class: "ListControlCopySelection",
    command: EditCommand::Copy,
    caption: "&Copy Selection",
    hint: "Copy Selection",
};
pub static LIST_DELETE_SELECTION: ListAction = ListAction {
    class: "ListControlDeleteSelection",
    command: EditCommand::Delete,
    caption: "&Delete Selection",
    hint: "Delete Selection",
};
pub static LIST_SELECT_ALL: ListAction = ListAction {
    class: "ListControlSelectAll",
    command: EditCommand::SelectAll,
    caption: "Select &All",
    hint: "Select All",
};

/// The property of the tab actions.
#[derive(Debug, Default)]
pub struct TabExt {
    /// `TabControl`: the page control acted on (`None`: the focused one,
    /// or the one around the focused control).
    pub tab_control: Option<ComponentId>,
}

crate::published! {
    impl TabExt {
        TabControl: Ref (tab_control);
    }
}

/// `TPreviousTab` / `TNextTab`: the previous or next page of a page
/// control.
pub struct TabAction {
    pub class: &'static str,
    pub forward: bool,
    pub caption: &'static str,
    pub shortcut: &'static str,
}

impl TabAction {
    fn pages(app: &App, action: &Action, target: ComponentId) -> Option<ComponentId> {
        if let Some(t) = action.ext::<TabExt>().and_then(|x| x.tab_control) {
            return Some(t);
        }
        let mut cur = Some(target);
        while let Some(c) = cur {
            if app.get::<crate::comctrls::PageControl>(c).is_some() {
                return Some(c);
            }
            cur = app.control(c)?.ctl().parent();
        }
        None
    }
}

impl StandardAction for TabAction {
    fn class_name(&self) -> &'static str {
        self.class
    }
    fn category(&self) -> &'static str {
        "Tab"
    }
    fn init(&self, action: &mut Action) {
        action.set_caption(crate::bstr!(self.caption));
        action.set_category("Tab");
        if let Some(s) = ShortCut::parse(self.shortcut) {
            action.set_shortcut(s);
        }
    }
    fn extension(&self) -> Option<Box<dyn crate::actnlist::ActionExt>> {
        Some(Box::new(TabExt::default()))
    }
    fn handles_target(&self, app: &App, target: ComponentId) -> bool {
        let mut cur = Some(target);
        while let Some(c) = cur {
            if app.get::<crate::comctrls::PageControl>(c).is_some() {
                return true;
            }
            cur = app.control(c).and_then(|x| x.ctl().parent());
        }
        false
    }
    fn execute_target(&self, app: &mut App, action: &mut Action, target: ComponentId) {
        let Some(pc) = Self::pages(app, action, target) else {
            return;
        };
        let forward = self.forward;
        app.with_taken_as::<crate::comctrls::PageControl, _>(pc, |app, p| {
            p.select_next_page(app, forward)
        });
        app.sync();
    }
}

pub static PREVIOUS_TAB: TabAction = TabAction {
    class: "PreviousTab",
    forward: false,
    caption: "&Previous",
    shortcut: "Ctrl+Shift+Tab",
};
pub static NEXT_TAB: TabAction = TabAction {
    class: "NextTab",
    forward: true,
    caption: "&Next",
    shortcut: "Ctrl+Tab",
};

/// Every standard action class, in the order the IDE lists them.
pub fn classes() -> [&'static dyn StandardAction; 26] {
    [
        &EDIT_CUT,
        &EDIT_COPY,
        &EDIT_PASTE,
        &EDIT_SELECT_ALL,
        &EDIT_UNDO,
        &EDIT_REDO,
        &EDIT_DELETE,
        &FILE_OPEN,
        &FILE_SAVE_AS,
        &FILE_EXIT,
        &SEARCH_FIND,
        &SEARCH_FIND_NEXT,
        &SEARCH_REPLACE,
        &WINDOW_CLOSE,
        &WINDOW_CASCADE,
        &WINDOW_TILE_HORIZONTAL,
        &WINDOW_TILE_VERTICAL,
        &WINDOW_ARRANGE,
        &WINDOW_MINIMIZE_ALL,
        &COLOR_SELECT,
        &BROWSE_URL,
        &LIST_COPY_SELECTION,
        &LIST_DELETE_SELECTION,
        &LIST_SELECT_ALL,
        &PREVIOUS_TAB,
        &NEXT_TAB,
    ]
}

/// Registers every standard action class (`object EditCopy1: EditCopy`
/// loads).  `App::new` does (with the feature); an `App::lean` program whose forms use
/// standard actions calls it.
pub fn register_classes(classes: &mut ClassRegistry) {
    for c in self::classes() {
        register_standard_action(classes, c);
    }
}
