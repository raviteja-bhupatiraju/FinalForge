# Craw diagnostic codes

`craw lsp` gives every diagnostic a code; editors that support it link the code to this page.

| Code | Severity | Meaning |
|---|---|---|
| E0001 | error | Syntax error |
| E0100 | warning | `cannot find name`: the name is not defined, imported or built in. Quick fixes: import it from a project module, create the function, did-you-mean |
| E0101 | warning | Name defined more than once in a scope (related information points at the first definition) |
| E0102 | error | Call with the wrong number of arguments (related information points at the definition) |
| E0103-E0105 | error | `return` / `break` / `continue` / `nonlocal` in the wrong place |
| E0106-E0110 | error | Import problems: module or name not found, import cycles, submodule not imported |
| E0111 | error | Unknown member: `value.name` on a value whose class is known and has no such member. Quick fix: the closest real members |
| W0200 | warning (unnecessary) | Local never used. Quick fix: prefix with `_` |
| W0201 | warning | Native Rust import written with Craw syntax |
| W0202 | hint (unnecessary) | Imported name nothing in the file uses. Quick fix: remove unused imports |
| W0300 | hint (unnecessary) | Unreachable code after `return` / `break` / `continue` |
| W0301 | hint (deprecated) | Use of a symbol whose doc comment says `@deprecated` |
| ~~I0300~~ | | Retired: inline Rust is analyzed by rust-analyzer (README section 9), not flagged |

Errors that `rustc` reports inside inline Rust (see [Rust interop](craw-language.markdown#9-rust-interop))
keep rustc's own codes, such as `E0308` (mismatched types).

## Related pages

- [Command line](craw-cli.markdown)
- [Grammar](craw-grammar.markdown)
