# Markdown view

A **MarkdownView** shows *formatted* text, with `inline code`, [links](https://www.rust-lang.org) and ~~strikethrough~~.

## Lists

- bullets
- [x] task items
  1. nested
  2. numbers

> [!NOTE]
> Quotes and alerts are drawn too.

## Code and tables

```rust
fn main() {
    println!("Hello, {}!", "world");
}
```

| Widget | Reads | Editable |
|--------|-------|----------|
| RichView | RTF | no |
| RichEdit | RTF | yes |
| MarkdownView | Markdown | no |

---

See [the guide](docs/guide.md#install) for more.
