//! `MarkdownView` (feature `code-editor-core`): a read-only, custom-drawn
//! view of markdown: headings, paragraphs, emphasis, inline and fenced
//! code (highlighted in the code editor's languages) with Copy / Insert /
//! Apply buttons, lists with task boxes, quotes and GitHub alerts, tables
//! with sideways scroll, links, rules.  It is made for streamed chat
//! replies: a reply is parsed again from its last block only, finished
//! blocks keep their layout, and only the blocks in view are laid out.
//! Mouse and keyboard selection across blocks copies plain text, or the
//! markdown source with Ctrl+Shift+C.  Custom drawing only: it looks and
//! behaves the same on every widgetset.
//!
//! Hosts own the documents ([`MdDoc`], one per message; [`MdDoc::row`]
//! for lines of their own such as headers and cards) and hand the list to
//! [`MarkdownView::set_items`].

mod control;
mod layout;
mod link;
mod model;
mod paint;
mod view;
mod widget;

#[cfg(test)]
mod tests;

pub use control::register_classes;
pub use layout::{Action, CODE_CAP, Face, Laid, Role, Semantic, TABLE_CAP};
pub use link::{LinkKind, classify_link};
pub use model::{Alert, Align, Block, Item, MdDoc, RowGlyph, RowSpec, Span, parse};
pub use paint::Pal;
pub use view::{ButtonArgs, HitInfo, HoverArgs, LinkArgs, MarkdownView, Pos, RowArgs, char_slice};
