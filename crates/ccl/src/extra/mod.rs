//! Extra components: a code editor, application storage (memory, INI, XML,
//! JSON), form placement, validators, an error indicator, a thread
//! component, and services (progress, "don't show again", login and
//! dual-list dialogs, recent files, single instance, idle timer, string
//! holders, file search, processes, folder watching).

pub mod appstorage;

/// What the frame of a view takes on a grid of character cells: a cell on each side and `pad` more columns of margin
/// inside it (a row above and below too).  Nothing on pixels, on the headless metrics of tests, or when the view is too
/// small for a frame.
#[allow(dead_code)]
pub(crate) fn cell_frame(
    m: &dyn crate::graphics::TextMetrics,
    w: i32,
    h: i32,
    pad: i32,
) -> (i32, i32) {
    match m.character_cell() {
        Some(c) if m.whole_cells() && w >= c.cx * (8 + 2 * pad) && h >= c.cy * 3 => {
            (c.cx * (1 + pad), c.cy)
        }
        _ => (0, 0),
    }
}
#[cfg(feature = "fswatch")]
pub mod changenotify;
#[cfg(feature = "code-editor-core")]
pub mod codeedit;
#[cfg(feature = "ext-dialogs")]
pub mod dsadialog;
#[cfg(feature = "ext-dialogs")]
pub mod duallist;
pub mod errorindicator;
pub mod formplacement;
#[cfg(feature = "app-services")]
pub mod idletimer;
#[cfg(feature = "app-services")]
pub mod instances;
#[cfg(feature = "file-storage")]
pub mod jsonstorage;
#[cfg(feature = "ext-dialogs")]
pub mod logindialog;
#[cfg(feature = "code-editor-core")]
pub mod markdownview;
#[cfg(feature = "app-services")]
pub mod mru;
#[cfg(feature = "process")]
pub mod process;
#[cfg(feature = "ext-dialogs")]
pub mod progressdlg;
#[cfg(feature = "richtext")]
pub mod richtext;
#[cfg(feature = "app-services")]
pub mod searchfiles;
#[cfg(feature = "app-services")]
pub mod strholder;
#[cfg(feature = "terminal")]
pub mod terminal;
pub mod thread;
pub mod validators;
#[cfg(feature = "file-storage")]
pub mod xmlstorage;

#[cfg(feature = "file-storage")]
pub use appstorage::IniFileStorage;
pub use appstorage::{
    AppStorage, IniFile, IniStorage, MemoryStorage, StorageBackend, app_storage, app_storage_mut,
};
#[cfg(feature = "fswatch")]
pub use changenotify::{ChangeAction, ChangeNotify, ChangeNotifyArgs};
#[cfg(feature = "code-editor-core")]
pub use codeedit::macros as code_macros;
#[cfg(feature = "code-editor-core")]
pub use codeedit::{
    CharTypedArgs, CodeDoc, CodeEdit, CodeLanguage, CompletionEntry, CompletionEntryKind,
    CompletionRequestArgs, CursorMove, DiagnosticSeverity, EditorAction, EditorDiagnostic,
    EditorKeyMap, EditorTheme, FoldRange, HighlightKind, Highlighter, InlayHint, KeyCommandArgs,
    MdLine, MdRun, MdStyle, PENDING_TINT_DELAY, PendingTint, RelatedInfo, RfmHighlighter,
    SearchOptions, SearchQuery, Selection, SemanticSpan, SharedDoc, SignatureRequestArgs, Snippet,
    TextPos, TextRange, Token, TokenKind, TokenStyle, layout_markdown, parse_snippet,
    semantic_is_mutable, token_kind_for_semantic,
};
#[cfg(feature = "ext-dialogs")]
pub use dsadialog::{DSADialog, dsa_message_dlg};
#[cfg(feature = "ext-dialogs")]
pub use duallist::DualListDialog;
pub use errorindicator::{ErrorIndicator, ErrorMark};
pub use formplacement::{
    FormStorage, PlacementOption, PlacementOptions, StoredValue, fit_to_work_areas,
};
#[cfg(feature = "app-services")]
pub use idletimer::IdleTimer;
#[cfg(feature = "app-services")]
pub use instances::{AppInstances, CmdLineArgs};
#[cfg(feature = "file-storage")]
pub use jsonstorage::JsonStorage;
#[cfg(feature = "ext-dialogs")]
pub use logindialog::{LoginCheckArgs, LoginDialog};
#[cfg(feature = "code-editor-core")]
pub use markdownview::{
    ButtonArgs, HitInfo, LinkArgs, LinkKind, MarkdownView, MdDoc, RowArgs, RowGlyph, RowSpec,
};
#[cfg(feature = "app-services")]
pub use mru::{MRUManager, RecentFileArgs};
#[cfg(feature = "process")]
pub use process::{Process, ProcessDataArgs, ProcessOption, ProcessOptions};
#[cfg(feature = "ext-dialogs")]
pub use progressdlg::{ProgressArgs, ProgressContext, ProgressDialog};
#[cfg(feature = "richtext")]
pub use richtext::{RichLinkArgs, RichView, RtfDoc};
#[cfg(feature = "app-services")]
pub use searchfiles::{FoundArgs, SearchFiles};
#[cfg(feature = "app-services")]
pub use strholder::{MultiStringHolder, StrHolder};
#[cfg(feature = "terminal")]
pub use terminal::{PtyCommand, Terminal, TerminalLinkArgs, TerminalTheme};
pub use thread::ThreadComponent;
pub use validators::*;
#[cfg(feature = "file-storage")]
pub use xmlstorage::XmlStorage;

pub fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<AppStorage>();
    #[cfg(feature = "code-editor-core")]
    classes.register::<CodeEdit>();
    #[cfg(feature = "code-editor-core")]
    markdownview::register_classes(classes);
    #[cfg(feature = "richtext")]
    richtext::register_classes(classes);
    classes.register::<FormStorage>();
    classes.register::<ThreadComponent>();
    classes.register::<Validators>();
    classes.register::<RequiredFieldValidator>();
    classes.register::<RangeValidator>();
    classes.register::<CompareValidator>();
    classes.register::<ControlsCompareValidator>();
    classes.register::<CustomValidator>();
    classes.register::<RegularExpressionValidator>();
    classes.register::<ValidationSummary>();
    classes.register::<ErrorIndicator>();
    classes.register::<ErrorMark>();
    // Package H: services and dialogs.
    #[cfg(feature = "file-storage")]
    classes.register::<IniFileStorage>();
    #[cfg(feature = "file-storage")]
    classes.register::<XmlStorage>();
    #[cfg(feature = "file-storage")]
    classes.register::<JsonStorage>();
    #[cfg(feature = "ext-dialogs")]
    classes.register::<ProgressDialog>();
    #[cfg(feature = "ext-dialogs")]
    classes.register::<DSADialog>();
    #[cfg(feature = "ext-dialogs")]
    classes.register::<LoginDialog>();
    #[cfg(feature = "ext-dialogs")]
    classes.register::<DualListDialog>();
    #[cfg(feature = "app-services")]
    classes.register::<MRUManager>();
    #[cfg(feature = "app-services")]
    classes.register::<AppInstances>();
    #[cfg(feature = "app-services")]
    classes.register::<IdleTimer>();
    #[cfg(feature = "app-services")]
    classes.register::<StrHolder>();
    #[cfg(feature = "app-services")]
    classes.register::<MultiStringHolder>();
    #[cfg(feature = "app-services")]
    classes.register::<SearchFiles>();
    #[cfg(feature = "process")]
    classes.register::<process::Process>();
    #[cfg(feature = "fswatch")]
    classes.register::<ChangeNotify>();
    crate::webview::register_args(classes);
    #[allow(unused_imports)]
    use crate::event::register_args_type as args;
    #[cfg(feature = "ext-dialogs")]
    args::<progressdlg::ProgressArgs>("ccl::extra::progressdlg::ProgressArgs");
    #[cfg(feature = "ext-dialogs")]
    args::<logindialog::LoginCheckArgs>("ccl::extra::logindialog::LoginCheckArgs");
    #[cfg(feature = "app-services")]
    args::<mru::RecentFileArgs>("ccl::extra::mru::RecentFileArgs");
    #[cfg(feature = "app-services")]
    args::<instances::CmdLineArgs>("ccl::extra::instances::CmdLineArgs");
    #[cfg(feature = "app-services")]
    args::<searchfiles::FoundArgs>("ccl::extra::searchfiles::FoundArgs");
    #[cfg(feature = "process")]
    args::<process::ProcessDataArgs>("ccl::extra::process::ProcessDataArgs");
    #[cfg(feature = "fswatch")]
    args::<changenotify::ChangeNotifyArgs>("ccl::extra::changenotify::ChangeNotifyArgs");
}
