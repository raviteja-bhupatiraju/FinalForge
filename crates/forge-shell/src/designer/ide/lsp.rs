//! The IDE's language-server sessions: document sync, diagnostics in the
//! editors and the Problems pane, and the editor's completion, hover,
//! signature help, go to definition, references, rename, formatting, code
//! actions, symbols, semantic coloring, inlay hints and folding.
//!
//! What VS Code's language extensions do beside their servers is done
//! here too: the HTML server's `html/autoInsert` (closing tags and
//! attribute quotes as `>`, `</` and `=` are typed), linked editing (an
//! element's tag names renamed together), document links (Ctrl+Click on
//! `href`), color swatches, range formatting, expand selection, and a
//! second, companion server whose completions join the main server's
//! (Emmet beside the HTML and CSS servers, `crate::lang::web::companion`).
//!
//! There is one session per language of the project: the project
//! language's (rust-analyzer for a Cargo project) is [`Ide::lsp`]; another
//! language's (Python's, ...) is parked in [`Ide::lsp_parked`] and swapped
//! in as `lsp` while one of its files is handled ([`Ide::with_session`]).
//! Each language's [`crate::lang::LanguageServer`] says how its server is
//! found, checked, started and configured; a language without one (or
//! with none installed) gets syntax highlighting only, and the status bar
//! says so.
//!
//! [`crate::lsp::LspClient`] talks to the server on threads of its own;
//! when it has news it queues a poll onto the UI thread, which lands here.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long a project must stay open before rust-analyzer starts by itself.
const ANALYZER_DELAY: Duration = Duration::from_secs(4);

use lsp_types as lt;
use lt::request as req;

use super::*;
use crate::designer::workspace::{self, SearchHit};
use crate::lang::{self as langs, Language};
use crate::lsp::{CONTENT_MODIFIED, CharPos, CharRange, LspClient, LspEvent, RequestId};
use ccl::extra::codeedit::{Decorations, GhostText};
use ccl::extra::{
    CharTypedArgs, CodeEdit, CompletionEntry, CompletionEntryKind, DiagnosticSeverity,
    EditorDiagnostic, HighlightKind, InlayHint, SemanticSpan, TextPos, TextRange,
};

/// How long the text must rest before colors, hints and highlights are
/// asked for again.
const REFRESH_DELAY: Duration = Duration::from_millis(350);

/// The longest an edit waits before the server is told of it (the text is sent in one go).
const SYNC_DELAY: Duration = Duration::from_millis(120);

/// The error code the client answers requests with before the server is ready.
const NOT_READY: i32 = -32002;

/// JSON-RPC's `MethodNotFound`.
const METHOD_NOT_FOUND: i32 = -32601;

/// The characters that ask zls for completions as they are typed.
const ZIG_TRIGGERS: [char; 3] = ['.', '@', '"'];

/// The characters that ask for completions in Nim files: `.` members and, on an import line, the `/` of `std/`.
const NIM_TRIGGERS: [char; 2] = ['.', '/'];

/// The tags of a companion server's completion entries start here (the
/// main server's index its items).
const COMPANION_TAG: usize = 1 << 24;

/// The decorations layer of the color swatches.
const COLORS_LAYER: &str = "lsp-colors";

mod completion;
mod decorations;
mod handlers;
mod helpers;
mod navigation;
mod origin;
mod popup_response;
pub use origin::RequestOrigin;
#[cfg(test)]
mod popup_tests;
mod problems;
mod requests;
#[cfg(test)]
mod server_sync_tests;
mod session_startup;
mod sessions;
mod state;
mod sync;
mod workspace_buffers;
pub use workspace_buffers::IdeBuffers;
#[cfg(test)]
mod tests;

// The children's items, seen from here and (where they were `pub(super)`) from the IDE's modules.
pub use completion::*;
#[allow(unused_imports)]
// the helpers are `pub(in ..)`: the lint only counts fully public re-exports
pub use helpers::*;
pub use state::*;
