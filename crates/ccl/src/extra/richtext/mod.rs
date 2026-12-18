//! `RichView` (feature `richtext`): a read-only, custom-drawn view of a
//! rich-text document, with the RTF reader and writer behind it.
//!
//! * [`rtf_read::parse`]: RTF 1.x (WordPad, Word, converters) into an
//!   [`RtfDoc`]: fonts, colors, character and paragraph formats, bullets
//!   and numbers, tables, hyperlink fields, pictures, Unicode.
//! * [`rtf_write::write`]: the document as RTF again (reading it back gives
//!   the same document).
//! * [`RichView`]: word wrap, links (`OnLinkClick`), selection and copy
//!   (plain text and RTF), scrolling, dark and light themes; it looks the
//!   same on every widgetset.
//!
//! The editable `RichEdit` is in the library always (`ccl::richedit`); with
//! this feature on its `load_rtf` reads with the reader here as well.
//!
//! A program that does not enable `richtext` has none of this in it.

pub mod layout;
pub mod model;
pub mod rtf_read;
pub mod rtf_write;
mod view;
mod widget;

#[cfg(test)]
mod tests;

pub use model::*;
pub use view::{RichLinkArgs, RichView};
pub use widget::register_classes;
