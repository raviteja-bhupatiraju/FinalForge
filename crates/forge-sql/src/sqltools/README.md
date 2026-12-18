# sqltools: the SQL engine room of the IDE

IDE-only, no dependencies beyond `ccl::db::schema`.  Owner of `dialect, lexer, ast, parser, resolve, complete, inspect, format, usages, highlight`
(lane `sqlcore`); `ddl`, `schemadiff`, `schemadoc` (lane `dbdesign`), `qbe_model` (lane `qbe`) are theirs.

Everything works on **byte offsets** into the text (`Span { start, end }`).  Nothing fails: incomplete text (the state while
typing) gives a tree with `ParseError`s and empty nodes.

## Entry points

```rust
use crate::sqltools::{dialect::Dialect, parser, resolve::{Catalog, analyze_statement}, complete, inspect, format};
use ccl::db::schema::Schema;

let dialect = Dialect::from_engine("SQLiteConnection");   // Generic | Sqlite | Postgres | MySql | DuckDb
let script  = parser::parse_script(text, dialect);        // -> ast::Script { statements: Vec<ParsedStatement> }
let catalog = Catalog::new(&schema, dialect);             // schema + name index; build once per connection
```

| Function | Returns |
|---|---|
| `parser::parse_script(text, dialect)` | `Script`: every statement with `span`, `terminator` (the `;`), `errors`, and the `Statement` tree |
| `parser::parse_statement(text, dialect)` | the first statement only |
| `parser::statement_bounds(text, dialect)` | the byte range of each statement, without parsing them (big scripts) |
| `Script::statement_at(offset)` | the statement holding the caret (or the one before it) |
| `resolve::analyze_script(&catalog, &script)` | one `Analysis` per statement, each knowing the tables the statements before it `CREATE`/`DROP` |
| `resolve::analyze_statement(&catalog, &script, index)` | the `Analysis` of one statement |
| `complete::complete(text, offset, &catalog)` | `Completion { replace: Span, context, items: Vec<CompletionItem> }` |
| `inspect::inspect(text, &catalog)` | `Vec<Diagnostic>` with `span`, `severity`, `code`, `message`, quick `fixes` (text edits) |
| `inspect::expand_wildcard(text, offset, &catalog)` | the quick fix writing a `*` out as its columns (a lightbulb for plain selects) |
| `inspect::apply_edits(text, &edits)` | the text with non-overlapping `TextEdit`s applied |
| `format::format(text, dialect, &FormatOptions)` | the reformatted script (comments kept, idempotent, tolerant of broken statements) |
| `usages::find_usages(text, &catalog, offset)` | `Usages { symbol, name, definition, occurrences }`: tables and columns script-wide, aliases and CTEs in their statement |
| `usages::prepare_rename`, `usages::rename(text, &catalog, offset, new)` | the word to replace; the `TextEdit`s (an `Err` names a clash) |
| `highlight::lexical(text, dialect)` / `highlight::semantic(text, &catalog)` | `(Span, HighlightKind)` per token; `semantic` also tells tables, columns, aliases, CTEs and unresolved names apart |

## The syntax tree (`ast.rs`)

`Statement`: `Query`, `Insert`, `Update`, `Delete`, `CreateTable`, `CreateIndex`, `CreateView`, `Explain`, `Other { keyword, target }`, `Empty`.
`Query { with, body: SetExpr, order_by, limit, offset }`; `SetExpr`: `Select`, `SetOp`, `Nested`, `Values`.
`Select { items, from: Vec<TableRef>, where_, group_by, having, qualify, select_kw, from_kw, items_end }`.
`TableRef`: `Table { name, alias }`, `Subquery`, `Function`, `Join { left, kind, right, constraint }`, `Nested`, `Missing`.
`Expr`: `Column(ObjectName)`, `Literal`, `Param`, `Binary`, `Unary`, `Function { name, args, over, extra, .. }`, `Cast`, `Case`, `Subquery`,
`Exists`, `InList`, `InSubquery`, `Between`, `IsNull`, `Nested`, `Tuple`, `Star`, `Raw`, `Error`.
`ObjectName { parts, dangling, span }`: `dangling` is the cue of `orders.|` (a dot with no name after it).
Every node carries its `Span`.

## Dialects (`dialect.rs`)

`Dialect::{Generic, Sqlite, Postgres, MySql, DuckDb}`; `from_engine(name)` takes an engine name or a component class name
(`"postgres"`, `"MySQLConnection"`, `"odbc"` -> `Generic`).  `quote_ident(name, always)`, `functions()`, `keywords()`, `type_names()`.
Lexing differs per dialect: `` `x` `` and `[x]` quotes, `#` comments (MySQL), nested `/* */` and `$$ $$` strings (PostgreSQL, DuckDB),
backslash escapes (MySQL), `?` `?1` `:name` `@name` `$1` parameters.

## Analysis (`resolve.rs`)

`Analysis.scopes[i]`: one per SELECT / DML statement / VALUES, with `span`, `parent`, `sources` (alias, name, columns with declared types),
`outputs` (the select list's names), `joins`.  `tables: Vec<TableUse>` and `columns: Vec<ColumnUse>` list every name with its resolution
(`TableRes::{Table, Cte, Unknown}`, `ColumnRes::{Source, Alias, Ambiguous, Opaque, Wildcard, Unknown, UnknownQualifier}`).
`Opaque` means the source's columns are not known (a table function, a table the catalog lacks): never report an error for it.
`Analysis::scope_at(offset)` finds the scope of a caret; `table(&catalog, key)` reads a `TableKey` (catalog table or one the script created).

## Completion

`complete::complete(text, offset, &catalog) -> Completion`: `replace` is the span of the partial word the caret is in, `context` says
what the caret is in (`TableName`, `Expression`, `JoinCondition`, `Qualified`...), `items` carry
`label`, `kind`, `detail` (the column's type, a table's kind, a function's signature), `insert_text`, `caret` (an offset inside
`insert_text` to put the caret at), `sort_key`.  Filtering by the typed prefix is done (prefix, then word-start/subsequence matches);
sort by `sort_key`.

## Notes for the lanes using it

* `sqlui`: call `complete`/`inspect` on the document text on a debounce; they take microseconds-milliseconds even for 10k-line scripts.
  Pass the connection's `Schema` (the explorer already loads it) in a `Catalog`; rebuild the `Catalog` only when the schema changes.
* `qbe`: generate SQL with `Dialect::quote_ident`; parse an editor's SQL back with `parser::parse_statement` and walk `Query`/`Select`/`TableRef`.
* `dbdesign`: `Statement::CreateTable/CreateIndex/CreateView` give the DDL a script declares.

## Performance

Parsing 10,000 statements takes tens of milliseconds in a release build; `complete` on a script over 100 KB looks only at the statement
around the caret.  `inspect` and `format` are linear in the text.  A `Catalog` for 2,000 tables is built in well under a millisecond.

## Tests

`cargo test -p final-forge --lib sqltools`.  `robust.rs` runs every prefix of a corpus (multi-byte text, every dialect) through every tool, and
scrambled token soup through the parser, inspections, completion and formatter, to make sure nothing panics.
