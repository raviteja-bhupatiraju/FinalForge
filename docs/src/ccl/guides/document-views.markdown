# Document views: Markdown and RTF

Three components show formatted text, on the **Common Controls** page of the
Tool Palette:

| Component | Shows | Editable |
|---|---|---|
| `MarkdownView` | Markdown as formatted text: headings, lists and task items, tables, quotes and notes, code blocks, links | no |
| `RichView` | an RTF document: word wrap, lists, tables with borders, hyperlinks, pictures | no |
| `RichEdit` | formatted text with fonts, colors and paragraphs; loads and saves RTF | yes |

Use a view when the program only shows a document (a help page, release notes,
a chat transcript, a report) and `RichEdit` when the user types in it. Views
follow the program's style, light or dark.

## MarkdownView

Drop a `MarkdownView` and put the text in `Lines` (the Object Inspector opens
the string list editor) or in `Markdown` (one string), or load a file with
`LoadFromFile` at run time. A document starts at its top; a chat transcript
that you append to follows its end.

**Properties**

| Property | What it does |
|---|---|
| `Lines`, `Markdown` | the document, as a string list or as one string |
| `BasePath` | the folder that relative links and image paths resolve against |
| `WrapCode` | wrap long lines of code blocks instead of scrolling them sideways |
| `Gutter` | the left margin of the text |

**Events**

- `OnLinkClick` fires when a link is clicked. Its arguments are `Url`, `Kind`
  (`web`, `file`, `anchor` or `blocked`), and for a file link `FilePath` and `Line`. The handler
  decides what to do with it, for example open files in your own editor and web
  links in the browser. Anchor links within the document are
  followed with `ScrollToAnchor`.
- `OnHoverLink` fires when the pointer moves onto or off a link, so you can show
  the address in a status bar.
- `OnSelectionChange` fires when the selection changes.

**Methods** include `SetMarkdown`, `AppendMarkdown`, `LoadFromFile`,
`SaveToFile`, `PlainText`, `SelectedText`, `CopyToClipboard`, `ScrollToAnchor`
and `ResolvePath` (a link's path made absolute against `BasePath`). The
reference page of `MarkdownView` lists all of them. The class needs the
`code-editor-core` feature of CCL, which the Final Forge runtime includes.

## RichView

`RichView` is the read-only RTF counterpart. Its properties are `Rtf` (the
document as RTF text), `Text` (plain text), `Zoom` and `WordWrap`; its event is
`OnLinkClick` (the link's `Url`). Methods: `LoadRtf`, `LoadFromFile`,
`SaveToFile`, `LinkCount`, `LinkText` and `LinkUrl` (walk the links), `Find`,
selection methods (select all, clear, `SelectedText`, copy) and scrolling
(`ScrollTo`, `ScrollBy`, the content height). The user can select with the
mouse, copy as plain text and as RTF, and scroll with the wheel and the keyboard.

`RichView` is part of CCL's `richtext` feature (in `ext-all`, not in the
default set), so a program that uses it builds with that feature; Final Forge
adds it when a form has the component.

## RichEdit reads more RTF

When the `richtext` feature is on, `RichEdit` loads RTF with the same fuller
reader: lists as Word writes them, tables (as tab-separated rows), hyperlinks,
special characters and the UTF-8, 1251 (Cyrillic) and 1252 code pages. Saving
writes RTF with the writer of the same module.

## An example

`examples/rich_views.rs` in the Final Forge sources shows a `RichView` beside a
`MarkdownView`, loaded from `rich_views.rtf` and `rich_views.md`, each with a
link handler that puts the clicked address in the form's caption:

```text
cargo run --example rich_views --features richtext,code-editor-core -- [light|dark] [rtf FILE] [md FILE]
```

## What is not done

- RTF style sheets, list tables beyond the fallback text, nested tables, headers
  and footers, right-to-left text, code pages other than 1252, 1251 and UTF-8, and
  metafile pictures (a placeholder is drawn instead).
- Copying puts `text/rtf` beside the text; Word on Windows does not read that
  clipboard format yet.
- `RichView` has no formatting commands: it is read-only. Use `RichEdit` to edit.
