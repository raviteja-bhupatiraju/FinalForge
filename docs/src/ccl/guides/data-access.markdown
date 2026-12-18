# Data access

Final Forge's data components show and edit records from local data
(SQLite databases, CSV and Parquet files, a dataset kept in
memory) and from database servers (PostgreSQL, MySQL and MariaDB, and
anything with an ODBC driver). The pattern is Delphi's: a **dataset** holds the records, a
**DataSource** connects it to **data-aware controls**, and the controls
show and edit the current record.

```text
SQLiteTable1  <--  DataSource1  <--  DBGrid1, DBNavigator1, Edit1 (DataField = name)
```

## The components

On the **Data Access** page:

| Component | Data | Changes |
|---|---|---|
| [MemDataSet](../components/MemDataSet.html) | records in memory | in memory |
| [CSVDataSet](../components/CSVDataSet.html) | a CSV file (`Separator`: comma, tab, semicolon or pipe) | rewrites the file |
| [ParquetDataSet](../components/ParquetDataSet.html) | a Parquet file | rewrites the file |
| [SQLiteConnection](../components/SQLiteConnection.html) + [SQLiteTable](../components/SQLiteTable.html) / [SQLiteQuery](../components/SQLiteQuery.html) | a table / a `SELECT` | by `rowid` / read-only |
| [PostgreSQLConnection](../components/PostgreSQLConnection.html) + [PostgreSQLTable](../components/PostgreSQLTable.html) / [PostgreSQLQuery](../components/PostgreSQLQuery.html) | a PostgreSQL server's table / query | by primary key / read-only |
| [MySQLConnection](../components/MySQLConnection.html) + [MySQLTable](../components/MySQLTable.html) / [MySQLQuery](../components/MySQLQuery.html) | a MySQL or MariaDB server's table / query | by primary key / read-only |
| [ODBCConnection](../components/ODBCConnection.html) + [ODBCTable](../components/ODBCTable.html) / [ODBCQuery](../components/ODBCQuery.html) | any database with an ODBC driver | by primary key / read-only |
| [SQLTransaction](../components/SQLTransaction.html), [SQLScript](../components/SQLScript.html), [DataSetExporter](../components/DataSetExporter.html) | transactions, scripts of statements, export to files | |
| [DataSource](../components/DataSource.html) | connects a dataset to controls | |

On the **Data Controls** page: [DBGrid](../components/DBGrid.html),
[DBNavigator](../components/DBNavigator.html),
[DBLookupComboBox](../components/DBLookupComboBox.html),
[DBLookupListBox](../components/DBLookupListBox.html) and
[DBRadioGroup](../components/DBRadioGroup.html).

Ordinary controls are data-aware too: **Edit, Memo, Label, StaticText,
CheckBox, ComboBox, ListBox, SpinEdit** and **FloatSpinEdit** have
`DataSource` and `DataField` properties.

> **The data package.** The storage engines (SQLite, Parquet,
> CSV, PostgreSQL, MySQL; ODBC on Windows) are a separate library, the data package (`packages/data`), which
> Final Forge loads at start-up: the Messages pane says "Loaded the data
> package". The Data Access and Data Controls pages show once it is
> loaded. The first time, Final Forge may build it in the background
> (compiling SQLite takes a minute or so and needs a C
> compiler). **Component > Uninstall Package...** removes it; **Component
> > Install Package...** with `packages/data/data.rpk` brings it back.

## A grid over a SQLite table, step by step

1. Drop a **SQLiteConnection**. Set `DatabaseName` to your `.db` file
   (**...** opens a file dialog; the path is kept relative to the
   project). Double-click it for the **Connection Editor** (database
   file, parameters, **Test Connection**).
2. Drop a **SQLiteTable**; set its `Connection` to the connection and
   `TableName` to a table.
3. Drop a **DataSource** and set its `DataSet` to the table.
4. Drop a **DBGrid** and a **DBNavigator**, and set both `DataSource`
   properties to the data source. Give the grid `Align = alClient`.
5. Set the table's `Active` to **True**. The grid fills with the data
   **in the designer**, while you design.

Press **F9**: the program opens the table when the form loads (because
`Active` is True), and the grid and navigator work at once. Click a row
to move there, edit a cell to edit the field, <kbd>Insert</kbd> adds a
record, <kbd>Escape</kbd> cancels; moving to another record saves
(posts) the change. The navigator's buttons (First, Prior, Next, Last,
Insert, Delete, Edit, Post, Cancel, Refresh) are enabled only when they
can act.

To edit a single field in an ordinary control, set its `DataSource`,
then pick the field in `DataField`: the drop-down lists the dataset's
fields.

## Live data in the designer

A dataset whose `Active` is **True** opens in the designer, as in
Delphi, and everything that shows its data shows it while you design:
the DBGrid's rows, the current record in data-aware edits, labels and
check boxes, bindings (`Binding`, including templates such as
`{name} <{email}>`) and list bindings (a ListBox or ComboBox filled with
a column).

![The designer showing live data from the Harbor Foods demo database: the Contact and Company edits (DataSource/DataField) with the first customer, a ListBox filled by a ListBinding with the contact names, and a DBGrid with the customers' id, company, contact and city; the connection, table and data source boxes below](../images/live-data-light.png)

![The same form in the dark style](../images/live-data-dark.png)

What you see is only shown, never kept:

- **Nothing is written back.** Bindings and data-aware controls run one
  way only while you design; changing a control's `Text` in the Object
  Inspector changes the design, not the record or the database.
- **The form is not modified** by showing data, and its `.rfm` never
  contains the values shown: only `Active = True`. A property you set by
  hand on a control that shows data is saved as you set it.
- **Errors do not interrupt you.** When a dataset cannot open (a missing
  table, a wrong file, a server that is down), the reason appears on the
  status bar and in Messages (`[live data] Could not open ...`), and the
  dataset is left closed with `Active` back to False. No dialog opens,
  also for forms that are opened with a dataset that no longer opens.
- **No password prompts.** Server connections use `Password` or, better,
  `PasswordEnv` (the name of an environment variable); SQLite,
  CSV and Parquet need none. **Test Connection** in the Connection
  Editor and the database wizard is where you check a connection.
- **Data modules too.** A form that uses a data module (File > Use Data
  Module; see *Sharing data between forms*) and refers to its data source
  (`DataSource = DataModule1.CustomersSource`) shows its data: the IDE
  loads the project's `DataModule1` module beside the form, with the
  datasets it opens.

**File > Database > Live Data in the Designer** (and its tool bar button, a database with a green
arrow) switches it off for every form: the datasets close, still with
`Active = True` for the program, and the controls show their designed
values again. The choice is remembered.

`Active = True` means the same in the program: the dataset opens when
the form (or data module) loads, before the user can act. Set it to
False and call `app.open_data_set(...)` in `OnCreate` (or later) when a
program should decide itself when to connect, for example after asking
for a password.

## A sample database to try it on

Nothing to connect to yet? **Database: Add Sample Database (Harbor Foods)...** (the command palette, or right-click in the Database Explorer) makes a small food wholesaler in your data folder and adds a connection called **Harbor Foods** to the explorer:

- 13 tables: customers, orders and their lines, products, categories, suppliers, shippers, employees (who report to each other), regions and territories, a customer-segment list and a price log.
- Foreign keys (one table points at itself), composite keys (an order's lines, an employee's territories), `CHECK` constraints, nine indexes, three views (`order_totals`, `sales_by_category`, `employee_sales`) and four triggers: an order's total follows its lines, and a change of a product's price is logged.
- 250 orders over two years and about 600 lines, made the same way every time.

Harbor Foods is a fictional sample database written for Final Forge; all names and data are invented.

The file is `$(AppData)/Final Forge/Samples/harborfoods.db`. The connection holds that *rule*, not a path of this computer, like any file connection made by the explorer. **Database: Reset Sample Database** makes it again after asking (changes you made are lost). **Database: Sample Database Tour** opens a short list of things to try: the explorer, the data diagram, a data module made by drag and drop, queries, and the triggers.

For a server, **Database: Show Sample Database Script...** writes the same database as a script for PostgreSQL 12 or newer, MySQL 8 or newer, or SQLite and opens it. Run it in an empty database with `psql` or the `mysql` client (the MySQL script uses `DELIMITER`). Final Forge never runs it for you, and these two scripts have not been run against a real server yet: tell us what you find.

## Database apps in minutes

Final Forge can build the whole data side of an application from an
existing database: a data module with the connection, one dataset and
data source per table, persistent fields, lookups and master-detail
links, and a diagram of how the tables relate.

### The Connect to Database wizard

Choose **File > New Database Data Module...** (outside a project it
makes an unsaved data module), or right-click an open data module and
choose **Connect to Database...** (also under **File > Database**). The
wizard has three steps:

1. **Database**: a SQLite file, a PostgreSQL server, a
   MySQL / MariaDB server, or an ODBC data source or connection string.
2. **Connection**: the file (Browse...), or host, port, database
   (**List** shows the server's databases), user, and the password or
   the environment variable holding it (prefer the variable: a password
   in a form file is a password in your source tree). **Test
   Connection** tries it; **Next** reads the tables.
3. **Tables**: every table and view, all ticked. Type in **Filter** to
   find some; **All** and **None** act on the rows shown; **Select
   Related** ticks the tables the ticked ones refer to and those that
   refer to them.

![The Connect to Database wizard's Tables step: the Harbor Foods tables and views (16 of 16 selected) with check boxes, a filter, All, None and Select Related, and the options for fields, lookups and master-detail links](../images/database-wizard.png)

**Create** makes, in one undo step:

- the connection, named after the database (`ShopConnection` for
  `shop.db`, `CclTestConnection` for database `ccl_test`);
- for each table a dataset and a data source: `order_items` becomes
  `OrderItemsTable` and `OrderItemsSource`; a view becomes a read-only
  `...View`;
- persistent fields from the columns: display labels (`customer_id`
  reads "Customer ID"), display widths from `varchar(n)`, number formats
  (`#,##0.00` for `numeric(10,2)` and money), primary key columns marked
  `pfInKey` in `ProviderFlags`, `Required` for `NOT NULL` columns
  without a default, auto-increment columns read-only;
- lookup fields for foreign keys whose table has an obvious display
  column (`name`, `title`, `description`, ...): `orders.customer_id`
  gets `customer_name`, shown as "Customer";
- master-detail links for the foreign keys that own their rows (part of
  the detail's primary key, or `ON DELETE CASCADE`): `OrdersTable`
  follows `CustomersSource` (`MasterFields = 'customer_id=id'`) and
  `OrderItemsTable` follows `OrdersSource`, sorted by
  `IndexFieldNames = 'order_id;line_no'`. Other foreign keys stay
  lookups, so lookup tables (products, categories) are not filtered.

Drop a `DBGrid` per data source on a form, and the customers, their
orders and each order's lines browse together with no code.

**Refresh from Database** (the data module's context menu, or **File >
Database**) reads the database again and only adds: new tables (not the
ones you left unticked) and new columns. Columns and tables the database
no longer has are listed and kept, drawn in red in the Data Diagram;
your labels, formats and deleted lookups are left as you made them.

### The Data Diagram

**View > Form Designer > Data Diagram** (Shift+Alt+E; it also opens after the wizard)
shows the data module as an entity-relationship diagram: a box per
dataset with the table's name and the component's, a row per column
with a key icon for the primary key, a link icon for foreign keys, its
type and a `?` for nullable columns. Lines run from each foreign key row
to the key it refers to, with a crow's foot at the many end and a bar
at the one end; a table that refers to itself gets a loop. The layout
places masters left of their details; boxes you move stay where you put
them (remembered in `.forge/erd/<module>.json`, beside the project's
other diagrams, together with the database as last read).

![The Data Diagram of the Harbor Foods demo database at 75 % zoom, cut off at the edges: boxes for customer_segments, customers, categories, suppliers, products, product_price_history, orders, shippers and employees with their columns, key and link icons, lookup fields in italics, and crow's-foot lines between the key rows](../images/data-diagram.png)

Hover a line to light it and its columns; click a box to select its
dataset in the Object Inspector; double-click it for the Fields Editor.
**Fit** (Home), Ctrl+wheel zoom and **Export...** (SVG or PNG) are on the
tool bar. Zoomed far out (below 30 %) the boxes keep only their name, and
below 50 % the box under the pointer is named in a tooltip.

### Specializing with queries

Right-click a box and choose **New Query from Table**, or a line and
**New Query from Relationship**: a query on the module's connection
with a data source of its own, its SQL written for you: every column of
the table, or the `JOIN` across the foreign key with the master's
columns (renamed where a name repeats). A detail table's master link
becomes a parameter filled from the master's data source
(`WHERE oi.order_id = :id`, `DataSource = OrdersSource`).

A query dropped from the palette onto a data module is put on its
connection with a data source, its SQL started from the table dataset
you picked last. Double-click a query for the SQL editor: highlighted
SQL, **Start from** a table, **Run** (F9) shows the first 100 rows and
lists the columns, and OK can make the result columns the query's
persistent fields, so the Data Diagram shows them and draws dashed lines
to the tables the query reads.

## Database servers: PostgreSQL, MySQL, ODBC

A server connection reaches its database over the network:

| Property | PostgreSQLConnection, MySQLConnection | ODBCConnection |
|---|---|---|
| where | `HostName` (empty: localhost), `Port` (0: 5432 / 3306), `DatabaseName` | `DataSourceName` (a DSN) or `ConnectionString` (`Driver={PostgreSQL Unicode};Server=...;Database=...`) |
| who | `UserName`, `Password` or `PasswordEnv` | `UserName`, `Password` or `PasswordEnv` (added as `UID`/`PWD` unless the string has them) |
| more | `SslMode` (`smDisable`, `smPrefer`, `smRequire`), `ConnectTimeout`, `Params` lines (PostgreSQL: libpq keywords such as `application_name=...`, `schema=sales` for the schema metadata; MySQL: `init=SET ...`) | `Params` lines are added to the connection string |

**Passwords.** `PasswordEnv` names an environment variable holding the
password (`PasswordEnv = 'SHOP_DB_PASSWORD'`); it is used whenever it is
set, so the password stays out of the form file and the source tree. A
`Password` typed in the Object Inspector is not shown there (`********`),
nor printed in messages or `Debug` output, but it is saved in the form
file like any property.

Double-click a server connection for its **Connection Editor**: host,
port, database (**List** asks the server for its databases), user,
password, TLS, or for ODBC the data source (the drop-down lists the DSNs
set up) and connection string; **Test Connection** tries them. In the
Object Inspector, **...** of `DatabaseName` lists the server's databases,
`DataSourceName` drops down the DSNs, and a table's `TableName` drops down
the connection's tables (on SQLite too).

**Tables** are written back by primary key: `UPDATE ... SET` the changed
columns `WHERE` the key's old values, `INSERT` of the columns given (the
server fills in the others: serial and identity keys, `AUTO_INCREMENT`,
defaults, which the dataset reads back), `DELETE ... WHERE` the key. A
table without a primary key (or a view) is read-only. If another user
changed or deleted the record meanwhile, the post fails with "the record
to update was not found".

**Queries** take `:name` parameters (`Params`, `ParamByName`), sent as
values, never spliced into the SQL; `ExecSQL` runs statements.
**Transactions**: `SQLTransaction` (or `StartTransaction`/`Commit`/
`Rollback` on the connection) works on all three (ODBC switches the
connection's auto-commit). **Errors** from the server come back as the
dataset's or call's error message with the server's code, for example
`ERROR: duplicate key value violates unique constraint "orders_pkey"
(Key (id)=(1) already exists.) [SQLSTATE 23505]`.

**Types.** Integers are Integer fields, `real`/`double`/`numeric`/
`decimal`/`money` Float (a `numeric` beyond 15 significant digits loses
digits), booleans (PostgreSQL `boolean`, MySQL `tinyint(1)` and `bit(1)`)
Boolean, `bytea`/blobs/binary strings Blob; the rest is text, as CCL keeps
all dates: `date` `2024-02-29`, `time` `13:45:30`, `timestamp`
`2024-02-29 13:45:30.5`, `timestamptz` in UTC `2024-02-29 13:45:30+00`,
`interval` `1 day 02:00:00`, `uuid`, `json`/`jsonb`, enums, PostgreSQL
arrays `{1,2,3}`, MySQL `set` `a,c`. Values written back go as text the
server converts, so a text field can set a `date`, `uuid` or enum column.
`NULL` is an empty field (`FieldValue::Null` in code). Through ODBC the
types follow the driver's SQL types, dates and times as the driver
writes them.

**ODBC drivers.** Windows has a driver manager built in; install the
database's ODBC driver (psqlODBC, MariaDB Connector/ODBC, SQL Server's)
and set up a DSN in *ODBC Data Sources (64-bit)*, or name the driver in
`ConnectionString`. On Linux install unixODBC and the driver
(`/etc/odbcinst.ini`, DSNs in `/etc/odbc.ini` or `~/.odbc.ini`).

### Schema metadata

Every connection reads its database's catalog:
`ccl::db::schema::of_connection(app, connection)` returns a `Schema`
with each table and view (`schema`, `name`, `kind`), its columns
(`data_type` as declared, the field `kind`, `nullable`, `default`,
`auto_increment`), `primary_key`, `foreign_keys` (columns, the referenced
table and columns, `on_update`/`on_delete`) and `indexes` (columns,
`unique`, `primary`); `Schema::relationships()` lists every foreign key as
a detail-to-master link (what an ER diagram draws). It works for SQLite,
PostgreSQL (the user's schemas; a `schema=name` line in `Params`
limits it to one), MySQL (the connection's database) and ODBC (what the
driver's catalog functions report). `ccl::db::schema::list(app,
connection, "databases")` lists the server's databases (ODBC: `"dsns"`,
`"drivers"`).

```rust
let schema = ccl::db::schema::of_connection(app, app.Db().id())?;
for r in schema.relationships() {
    println!("{} ({}) -> {} ({})", r.from_table, r.from_columns.join(", "), r.to_table, r.to_columns.join(", "));
}
```

## Moving data: BatchMove

`BatchMove` (FireDAC's `TFDBatchMove`) copies records in one call, from a
**reader** to a **writer**:

| `Reader` | reads | `Writer` | writes |
|---|---|---|---|
| `bmrDataSet` | `SourceDataSet`: the records it shows (all of a closed one) | `bmwDataSet` | `DestDataSet` (opened if closed) |
| `bmrText` | `SourceFileName`: delimited text, types inferred | `bmwText` | `DestFileName` |
| `bmrJSON` | `SourceFileName`: an array of objects, or a MemDataSet file | `bmwJSON` | `DestFileName`: an array of objects |
| `bmrSQL` | `SourceConnection` and `SourceSQL` | `bmwSQL` | `DestConnection` and `DestTableName` |

- `TextDelimiter` (`,`, `;`, `\t`) and `TextHeader` for text.
- `Mode`:
  - `bmAppend` adds every record;
  - `bmUpdate` changes the records whose `KeyFields` match;
  - `bmAppendUpdate` changes those and adds the rest;
  - `bmDelete` removes the matching ones;
  - `bmEmptyAppend` empties the destination first.

  Text and JSON writers write their file whole.
- `Mappings`: `dest=source` lines. Without them, fields are matched by
  name (ignoring case). Values are converted to the destination field's
  type where they can be (`"42"` to a number).
- `CommitCount`:
  - a table writer runs in a transaction and commits every this many
    records (0: once, at the end), and a failure rolls back what was not
    committed;
  - a dataset with `CachedUpdates` applies its updates as often.
- `MaxErrors`: how many records may fail (0, the default: the first
  failure stops the move; -1: no limit).
  - `OnError` sees each failure and can stop the move.
  - `Errors` lists the failed records after the move.
- `OnProgress` fires every `ProgressEvery` records and at the end, with
  the counts; setting `Abort` stops the move.

```rust
let counts = ccl::db::batchmove::execute(app, self.Move())?;
println!("{} added, {} changed", counts.inserted, counts.updated);
```

A table writer uses statement parameters, so values are never pasted
into the SQL (ODBC, which has no parameters here, gets quoted literals).
The component is the `db-batchmove` feature's: a program without a
`BatchMove` doesn't compile any of it, and Final Forge turns the feature
on for a project whose forms use one.

## SQL over your datasets: LocalSQL

`LocalSQL` (FireDAC's `TFDLocalSQL`) runs SQL over the program's own
datasets: a `MemDataSet`, an `ObjectDataSet`, a CSV file, a server table.
- `DataSets` names them, one a line (`Customers`, or `o=Orders` for an
  alias).
- A **`LocalSQLQuery`** (`LocalSQL`, `SQL`) is the result, as a dataset
  you bind to a grid:

```
select c.name, sum(o.total) as total
from o join Customers c on c.id = o.customer
group by c.name
```

Each time the query opens, the records each dataset shows are copied into
an in-memory SQLite database, and the SQL runs there. Edits to the result
stay in it. In code:
- `ccl::db::localsql::query(app, local, sql)` gives the fields and rows;
- `query_into(app, local, sql, mem_data_set)` fills a `MemDataSet`.

It runs on the `sqlite` engine: the `db-localsql` feature adds it
(`db-sqlite`) to your program, and Final Forge turns it on for a project
that uses `LocalSQL`.

## SQL macros and escape sequences

A query's `SQL` can hold FireDAC's **macros** and **escape sequences**,
turned into the connection's own SQL just before the statement runs (the
`db-macros` feature):

- `&name` is a macro with a type, `!name` one put in as written. Each
  query has them in `Macros` (`MacroCheck`, on by default, makes them from
  the SQL, as `ParamCheck` does for `:name` parameters). A macro's
  `DataType` says how its `Value` goes in:
  - `mdRaw` as written;
  - `mdString` as a quoted string;
  - `mdIdentifier` as a quoted name (`"orders"`, MySQL's `` `orders` ``;
    `sales.orders` quotes each part);
  - `mdInteger`, `mdFloat`, `mdBoolean` checked, then written;
  - `mdDate`, `mdTime`, `mdDateTime` as the engine's literals.

  A macro without a value leaves the SQL as written.
- `{fn NAME(args)}` is a function under the engine's own name:
  `CONCAT` (SQLite's `||`), `UCASE`, `LCASE`, `LENGTH`, `SUBSTRING`,
  `LEFT`, `RIGHT`, `IFNULL` (`COALESCE` where that is the name), `MOD`,
  `NOW`, `CURDATE`, `CURTIME`, `YEAR`, `MONTH`, `DAYOFMONTH`; other names
  stay as written.
- `{d '2024-02-29'}`, `{t '13:45:00'}` and `{ts '2024-02-29 13:45:00'}`
  are date and time literals; `{id order items}` a quoted name;
  `{oj ...}` an outer join; `{escape '!'}` a `LIKE` escape.
- `{IF sqlite, postgres} ... {FI}` keeps SQL for those engines only (`!mysql`
  for all but one); they nest.

ODBC drivers translate the standard escapes themselves, so they reach the
driver unchanged.

```rust
// `orders` is an SQLiteQuery's handle.
let q = &mut app[orders];
q.set_sql(vec!["select {fn UCASE(name)} from &tab where !cond".into()]);
q.macro_by_name("tab").set_identifier("orders");
q.macro_by_name("cond").set_raw("total > 100");
println!("{}", q.expanded_sql()?);   // select UPPER(name) from "orders" where total > 100
```

Without the feature, a macro with a value is an error, so it is never
silently ignored. Final Forge turns the feature on for a project whose
queries have macros or escape sequences.

## A page of rows: RecsMax and RecsSkip

A query's `RecsMax` (at most this many rows; 0: all) and `RecsSkip` (the
rows skipped first) fetch one page of a large result: FireDAC's
`FetchOptions.RecsMax` and `RecsSkip`. SQLite, PostgreSQL and
MySQL get `LIMIT` and `OFFSET` around the query, so only the page leaves
the server. ODBC drivers each have their own syntax, so there the rows are
cut after they are read. In code, `set_page(max, skip)` sets both. They
are part of the core `db` feature.

## Many rows in one call: ExecuteArray

`ExecuteArray` (FireDAC's array DML, `Execute(ATimes)`) runs a query's
statement once per row of values, the statement prepared once (the
`db-array-dml` feature):

```rust
let rows: Vec<Vec<FieldValue>> = items.iter().map(|i| vec![i.id.into(), i.name.clone().into()]).collect();
// SQL: insert into items (id, name) values (:id, :name)
let n = app.with_taken_as::<SQLiteQuery, _>(items.id(), |app, q| q.execute_array(app, &rows)).unwrap()?;
```

Each row has a value for each parameter, in `Params` order.
- **SQLite:** the rows go in all or none (a savepoint).
- **PostgreSQL and MySQL:** the prepared statement runs for each
  row.
- **ODBC:** the statement runs row by row.

Inside the IDE (live data) it runs row by row through the data package.

## Stored procedures: StoredProc

`StoredProc` (FireDAC's `TFDStoredProc`) calls a server's stored procedure
or function, on any connection (the `db-storedproc` feature):
- `StoredProcName` (`schema.name` or `name`), `ProcKind` (`pkAuto`: the
  catalog says; `pkProcedure`, `pkFunction`) and `Params`.
- `Prepare` reads the parameters from the catalog, with their direction
  (`ptInput`, `ptOutput`, `ptInputOutput`, `ptResult`) and type.
- `ExecProc` runs it. The output, input/output and result parameters get
  the values it returned.
- `Active := True` (or Open) gives the rows it returns: a set-returning
  function, a procedure's result set.

Per engine:
- **PostgreSQL:** a procedure runs as `CALL name(...)`, with its `OUT` and
  `INOUT` values coming back as a row. A function runs as
  `SELECT * FROM name(...)`.
- **MySQL:** `CALL name(..., @out)`, then the session variables are read.
  A function runs as `SELECT name(...)`.
- **ODBC:** `{CALL name(...)}` with input parameters.
- **SQLite:** it has none, and says so.

```rust
// `recalc` is a StoredProc's handle.
app.with_taken_as::<StoredProc, _>(recalc.id(), |app, p| -> Result<(), String> {
    p.prepare(app)?;
    p.param_by_name("total").set_value(9i64);
    p.exec_proc(app)?;
    println!("half = {}", p.find_param("half").unwrap().value.display());
    Ok(())
});
```

## Metadata as a dataset: MetaInfoQuery

`MetaInfoQuery` (FireDAC's `TFDMetaInfoQuery`) shows the database's
metadata as rows you can bind to a grid, on any connection (the
`db-metainfo` feature).
- `MetaInfoKind` picks what it lists: `mkTables`, `mkTableFields`,
  `mkPrimaryKey`, `mkIndexes`, `mkIndexFields`, `mkForeignKeys`,
  `mkForeignKeyFields`, `mkProcs`, `mkProcArgs`, `mkGenerators`
  (sequences), `mkSchemas` or `mkCatalogs`.
- `ObjectName` names the table (or procedure) for the field, key, index
  and argument kinds.
- `SchemaName` and `Wildcard` (`ord%`) narrow it.
- The columns have FireDAC's names: `TABLE_NAME`, `COLUMN_NAME`,
  `COLUMN_TYPENAME`, `IS_NULLABLE`, `FKEY_NAME`, `PKEY_TABLE_NAME`,
  `PROC_NAME`, `GENERATOR_NAME`, and so on.
- **Tables:** come from the same catalog reading as [Schema
  metadata](#schema-metadata), for every engine.
- **Procedures and sequences:**
  - PostgreSQL and MySQL: their `information_schema`;
  - SQLite: `sqlite_sequence`, its AUTOINCREMENT counters.

## Server events: EventAlerter

`EventAlerter` (FireDAC's `TFDEventAlerter`) turns PostgreSQL's
`LISTEN`/`NOTIFY` into an `OnAlert` event of your program (the
`db-events` feature).
- Set `Connection` and `Names` (the channels), then `Active := True`.
- It listens on a connection of its own and asks the server every
  `Interval` milliseconds (250 by default).
- `OnAlert` gets each event's `name` and `payload`.
- `Signal(app, name, payload)` sends one.
- It doesn't listen while the form is being designed.
- Other engines have no such events, and say so.

A typical `OnAlert` handler reopens the query whose rows the event
changed, so every client shows another's edits as they happen.

## Transactions: nesting, isolation, AutoCommit

Every connection has FireDAC's transaction options:
- **`NestedTransactions`** (on by default): `StartTransaction` while a
  transaction is active sets a savepoint. The matching `Commit` releases
  it; `Rollback` undoes only what came after it. `InTransaction` stays
  true until the outermost one ends.
- **`TxIsolation`**: the isolation level a transaction starts with:
  `xiUnspecified` (the server's), `xiDirtyRead`, `xiReadCommitted`,
  `xiRepeatableRead`, `xiSnapshot`, `xiSerializable`. PostgreSQL and
  MySQL get the standard `ISOLATION LEVEL`; ODBC gets
  `SET TRANSACTION ISOLATION LEVEL` (for SQL Server, `SNAPSHOT` too);
  SQLite is always serializable (`xiDirtyRead` turns on
  `read_uncommitted`).
- **`AutoCommit`** (on by default): off, the connection is always in a
  transaction. One starts when it connects and again after each
  `Commit` or `Rollback`, as in FireDAC.
- **`UpdateTransaction`** on a table: an `SQLTransaction` its posts and
  deletes go in. When it isn't active, each write starts it and
  commits it (or rolls it back when the write fails); when your code
  started it, writes go inside it and your code ends it.
- **`CmdExecTimeout`**: the longest a statement may run, in
  milliseconds. PostgreSQL's `statement_timeout`, MySQL's
  `max_execution_time` (`SELECT`s only), ODBC's query timeout. On SQLite
  it is how long a statement waits for a locked database.

On SQLite, a connection's `Params` lines are PRAGMAs run when the
database opens: `journal_mode=WAL`, `foreign_keys=ON`,
`busy_timeout=5000`, `cache_size=-8000`. A line that isn't a name and a
plain value is an error.

## Typed errors

Every database reports errors as text; CCL reads what kind each one is,
as FireDAC's `Kind`, from the SQLSTATE, the engine's code or its words:
`ekUKViolated` (the key exists), `ekFKViolated`,
`ekConstraintViolated` (`NOT NULL`, `CHECK`), `ekRecordLocked`,
`ekDeadlock`, `ekObjNotExists`, `ekUserPwdInvalid`, `ekServerGone`,
`ekCmdTimeout`, `ekCmdAborted`, `ekSyntax`, `ekInvalidParams`,
`ekOther`.
- `OnPostError`, `OnDeleteError` and `OnEditError` get it as `kind`, so
  a handler can tell "that name is taken" from "the server is gone".
- A connection keeps its `last_error` (and `last_error_kind()`).
- `ccl::db::last_error_kind()` is the last one on the thread.

## Tracing: TraceFile and trace hooks

With the `db-trace` feature (FireDAC's monitor), every open, statement,
schema read and record written is traced: its SQL, parameters
(passwords left out), how long it took, the rows, and the error.
- A `TraceFile` component writes each one as a line of `FileName` while
  `Active` (`Append` keeps what the file had), with the time. It doesn't
  trace while the form is being designed.
- In code, `ccl::db::trace::add_trace_hook(|e| ...)` gets each
  `TraceEvent`; `remove_trace_hook` stops it. `e.line()` is the line a
  `TraceFile` writes.
- Without the feature, nothing is measured and no code is added.

## Lost connections: AutoReconnect

With the `db-reconnect` feature, a server connection's `AutoReconnect`
(FireDAC's `ResourceOptions.AutoReconnect`) opens a lost connection
again:
- Before each statement and transaction, the server is asked whether
  it is still there: MySQL's ping, PostgreSQL's `is_valid`, ODBC's
  dead-connection attribute. A lost one is opened again, and its
  datasets reopen it the same way on their next read or write.
- A statement that fails because the server went away asks `OnRecover`
  what to do (`Action`: `raRetry`, the default; `raFail`; `raAbort`),
  up to three times, then runs again.
- `OnLost` and `OnRestored` tell the program.
- The transaction state stays honest: a lost connection's transaction
  is gone on the server, so `InTransaction` becomes false, and the
  statement that would have run inside it fails ("the connection to the
  server was lost and opened again") instead of running outside it.

## The login prompt: LoginPrompt and OnLogin

With the `db-login` feature, a server connection with `LoginPrompt`
asks for the user name and password when it connects at run time, never
while the form is being designed.
- `OnLogin` comes first: fill `user_name` and `password` and set
  `handled` to answer from a settings store, a keyring or single
  sign-on instead of the prompt.
- Canceling the prompt cancels the connect.
- File databases (SQLite) ask for nothing.
- `ccl::db::login::set_login_answer` answers in code (tests, scripted
  runs).

Final Forge adds the features a form needs when it builds: `db-trace`
for a `TraceFile`; `db-reconnect` for a connection with `AutoReconnect`
or its events; `db-login` for `LoginPrompt = True` or `OnLogin`.

## Cached updates: ApplyUpdates, MaxErrors, UndoLastChange

With `CachedUpdates = True` a dataset keeps its changes until
`ApplyUpdates`, as FireDAC does:
- `ApplyUpdates` writes them in one unit of work of the database: a
  savepoint (SQLite; PostgreSQL and MySQL inside your transaction) or a
  transaction of its own. Deleted records go first, then changed ones,
  then new ones.
- With `ApplyUpdates` (or `apply_updates_max(app, ds, 0)`), the first
  record that fails rolls everything back: nothing is written, every
  change stays pending.
- `apply_updates_max(app, ds, n)` lets up to `n` records fail (`-1`: any
  number). What was written is no longer pending; the failed records stay
  pending with their error (`RowError`), and a later `ApplyUpdates`
  writes only those.
- New records get their key and the database's defaults back.
- `OnUpdateRecord` fires for each record: write it yourself and set
  `uaApplied`, or `uaSkip` to leave it pending. `OnUpdateError` fires when
  one fails: `uaRetry` after correcting it, `uaSkip`, `uaApplied`,
  `uaAbort` (roll everything back), or `uaFail` (count it).
- `reconcile(app, ds)` asks `OnReconcileError` about each failed record:
  `raCorrect` applies it again now, `raCancel` puts it back as it was,
  `raMerge` forgets the error, `raSkip` keeps it.
- `UpdateStatus` says what happened to the current record (`usModified`,
  `usInserted`, `usUnmodified`); `ChangeCount` counts the pending
  changes; `deleted_records()` lists the deleted ones.
- `FilterChanges` shows only some kinds of record
  (`[rtModified, rtInserted]`: what you changed).
- `UndoLastChange` undoes the last change, `RevertRecord` puts the current
  record back as it was, `CancelUpdates` drops every change and
  `CommitUpdates` keeps the records as they are without writing them.

`SchemaAdapter` applies the changes of several datasets together, in an
order the foreign keys accept: deleted records detail first, changed and
new ones master first, all in one transaction when they share a
connection. `DataSets` names them master first (`Orders;Lines`).

## Writing records back: UpdateOptions and UpdateSQL

Every dataset has FireDAC's update options:
- `UpdateMode`: `upWhereKeyOnly` finds a record by its key;
  `upWhereChanged` also checks the old values of the fields you changed,
  and `upWhereAll` of every field. If someone else changed the record
  meanwhile, the update matches nothing, and `CountUpdatedRecords` (on by
  default) makes that an error: optimistic locking.
- `KeyFields` (`id` or `id;line`) say what identifies a record. Without
  them: the persistent fields with `pfInKey`, else the table's primary
  key, else SQLite's `rowid`.
- Only fields with `pfInUpdate` are written, and only those with
  `pfInWhere` are checked.
- `RefreshMode`: `rmOnDemand` (the default) reads back what the database
  fills in on insert; `rmAll` reads the whole record again after every
  insert and update (triggers, computed columns); `rmManual` never.
- `UpdateTableName` makes a query writable: its records go to that table
  (with `KeyFields`).
- `CheckReadOnly` (on by default) refuses to set a read-only field.

With the `db-updatesql` feature, an `UpdateSQL` gives a dataset its own
statements instead (`DataSet` names the dataset): `InsertSQL`,
`ModifySQL`, `DeleteSQL` and `FetchRowSQL`. Their parameters are
`:NEW_name` (the new value), `:OLD_name` (the value before the change) and
`:name`. Use it for a query over a join or a view, a soft delete, or a
stored procedure that does the writing:

```
object Writer: UpdateSQL
  DataSet = Orders
  ModifySQL.Strings = ('update orders set state = :NEW_state where id = :OLD_id')
  DeleteSQL.Strings = ('update orders set deleted = 1 where id = :OLD_id')
end
```

## Saving changes for later: deltas

With the `db-delta` feature, a dataset's records are saved with their
cached changes (FireDAC's briefcase model):
`ccl::db::delta::save_delta_to_file(&app, ds, "orders.json")` writes
JSON, XML (`.xml`) or CCL's binary form (any other extension);
`save_delta_to_stream` writes to any `Write`. Later, with the dataset
open on its database again, `load_delta_from_file` (or `_stream`) puts
the records and their changes back, `CachedUpdates` on, and
`ApplyUpdates` writes them: work done offline goes in once the database
is there.

## Reading records as they are needed: FetchOptions

A dataset reads every record when it opens, which suits a few thousand
rows and not a few million. With the `db-fetch` feature (a program that
does not enable it carries none of this code) each dataset has FireDAC's
`FetchOptions`:

| Property | Meaning |
|---|---|
| `Mode` | `fmAll` (the default): every record on open. `fmOnDemand`: a rowset at a time, when the cursor reaches the end of those read. `fmManual`: the first rowset on open, the rest when the program asks. |
| `RowsetSize` | The records one fetch reads (50). |
| `Unidirectional` | A forward-only cursor: like `fmOnDemand`, but the records it has passed are dropped (the memory stays one rowset), it cannot go back, and it is read-only. |
| `Items` | `fiBlobs`: BLOB columns come with the records (without it they read as `NULL` until you fetch one). `fiDetails`: a detail dataset reads everything to follow its master. `fiMeta`: kept for FireDAC's sake; the fields are always read. |

In the form file they are `FetchOptions.Mode = fmOnDemand` and
`FetchOptions.RowsetSize = 200`; the Object Inspector shows them under
`FetchOptions`. A project that sets one gets `db-fetch` turned on in its
`Cargo.toml` by itself.

`RecordCount` counts the records read so far. Moving to or past the end
of those read (`Next`, `MoveTo`, `MoveBy`, `Last`) reads more, and `Eof`
stays false while more may follow, so the usual `while !eof` loop visits
every record. Some things need all of them and read the rest first:
`IndexFieldNames` (a sort), a master's details (with `fiDetails`), cached
updates, inserting and deleting. `Locate` reads rowset after rowset
until a record matches. A filter reads until a record passes.

In code (`ccl::db`):

- `core.fetch()` reads one more rowset and says how many records came
  (0: there are no more); `core.fetch_all()` reads the rest;
  `core.more_to_fetch()` says whether anything is left.
- `core.fetch_blob("pic")` reads one BLOB of the current record when
  `Items` has no `fiBlobs`, and keeps it in the record.
- `core.set_on_fetch_progress(Some(Box::new(|read, all| ...)))` is told
  after each fetch how many records are read and whether that was all.

How each storage reads:

- **SQLite tables** go by `rowid`, each window after the last
  record of the one before, so a fetch costs the same however deep in the
  table it is. SQLite tables leave BLOB columns out (`NULL`) without
  `fiBlobs`. A SQLite `WITHOUT ROWID`
  table reads everything.
- **PostgreSQL and MySQL tables** read `LIMIT`/`OFFSET` windows in primary
  key order (a table without a key in the order the server gives).
- **Queries** read `LIMIT`/`OFFSET` windows of their SQL. Give the query
  an `ORDER BY` so the windows follow one another; the column types are
  those of the first window.
- **ODBC, files (CSV, Parquet) and memory datasets** have no cursor: they
  read everything on open, whatever the mode.
- The IDE's live data in the designer always reads everything.

`DataSetExporter` and `LocalSQL` work on the records read so far: call
`fetch_all` first when they should see everything. `BatchMove` reading
from a dataset reads the rest itself.

## Commands that do not freeze the window: CmdExecMode

A query that takes seconds freezes a window that waits for it. With the
`db-async` feature (a program that does not enable it carries none of
this code) a connection can run its commands on a worker thread, as
FireDAC's `ResourceOptions.CmdExecMode` does. It is a property of the
connection, and the datasets and queries that use it follow:

| `CmdExecMode` | What a call does |
|---|---|
| `amBlocking` (the default) | Runs on the UI thread and returns with the result, as without the feature. |
| `amAsync` | Starts the command and returns at once. The result arrives on the UI thread as an event. |
| `amNonBlocking` | Waits for the result, but the program's messages are processed meanwhile: the window stays alive, and a button can stop the command. |
| `amCancelDialog` | As `amNonBlocking`, with a small window that has a Cancel button. |

It applies to:

- **Opening a dataset** (`Active := True`, `App::open_data_set`):
  its records are read on the worker. In `amAsync` the dataset opens
  when they arrive, and its `AfterOpen` fires then; until then it is
  closed, and a failed read leaves it closed with its `last_error`.
- **A query's `ExecSQL`**: call `exec_sql_async` (the blocking `exec_sql`
  stays as it was). In `amAsync` it returns `Ok` when the statement has
  started; `RowsAffected` is set when it ends.
- **`Connected := True`**: the connection opens on the worker and is
  taken over by the UI thread, so a slow server does not hold the window.
  `ccl::db::async_exec::exec_sql(app, connection, sql)` runs a statement
  of the connection itself.

The connection reports through two events, on the UI thread:

- `AfterExecute` (`kind`: `open`, `execute` or `connect`; `data_set`,
  `sql`, `rows`: the records read or the rows changed; `elapsed_ms`).
- `OnExecuteError` (`kind`, `message`, `error_kind`: the typed error;
  set `handled` to take it). Unhandled, the error is the call's, as a
  blocking one is: `exec_sql_async` returns it, a dataset stays closed.

`AbortJob` is `ccl::db::async_exec::abort_job(app, component)` (and
`query.abort_job(app)`): it stops the command that a dataset, a query or
(a connection) every command of the connection has running, and the
error is `ekCmdAborted` ("the command was canceled"). The engines are
told as they can:

| Engine | How it stops the command |
|---|---|
| PostgreSQL | A cancel request on a connection of its own. |
| MySQL | `KILL QUERY` from a connection of its own. |
| SQLite | The engine's interrupt. |
| ODBC | It cannot: the command runs on, its result is dropped. |

`CmdExecTimeout` (milliseconds) also limits a command of the worker: one
that runs longer is stopped the same way, with the error kind
`ekCmdTimeout`. A cancel that comes before the statement has started is
sent again until the command ends, so a stop is not lost.

What runs where:

- A worker has a connection of its own to the database (one thread per
  connection component, kept while the component lives; a connection
  runs one command at a time, the next waits). So an asynchronous command
  is not part of the program's open transaction and does not see its
  uncommitted changes; a SQLite file the UI thread holds a write lock on
  makes it wait (`CmdExecTimeout` bounds that wait).
- A dataset opened asynchronously reads on the worker; the UI thread then
  makes its storage as always (it opens the connection if it is not open:
  set `Connected := True` first and it already is) and puts the records
  in. Refresh, writes and the other operations run on the UI thread.
- What cannot run on a worker blocks, and says why
  (`ccl::db::async_exec::fallback_reason(connection)`): an in-memory
  SQLite database (it lives in one connection), a dataset without a
  connection component, the engines of the data package (Final Forge's
  designer, which always blocks), and datasets that read a rowset at a
  time (`FetchOptions`, which open quickly anyway).

In `amNonBlocking` and `amCancelDialog` the dataset or query being
opened cannot be used by the handlers that run meanwhile (it is busy);
in `amAsync` a second `exec_sql_async` on a query that has one running
returns an error. Final Forge turns `db-async` on in a project whose
connection sets `CmdExecMode`, `AfterExecute` or `OnExecuteError`.

## Connection pools: Pooled

Opening a server connection takes a network round trip, a login and
often a TLS handshake. A program that connects and disconnects often (a
service answering requests, a window that connects when it opens) can
share a **pool** of connections instead, as FireDAC's `Pooled` does. With
the `db-pool` feature (a program that does not enable it carries none of
this code) set `Pooled = True` on the connection:

- Every connection component that reaches the same database shares one
  pool. "The same database" is the engine plus the host, port, database,
  user, password, SSL mode, connection string and `Params` lines: it does
  not matter whether the components name the same connection definition
  or set the same properties.
- `Connected := True` takes a free connection from the pool (one that
  still answers; a dead one is closed and a new one opened), or opens one
  while the pool holds fewer than `PoolMaximumItems`.
- `Connected := False` (or destroying the component) gives the
  connection back. An open transaction is rolled back and the session is
  cleared where the server allows it (PostgreSQL `DISCARD ALL`, MySQL
  `COM_RESET_CONNECTION`); a connection that cannot be reset is closed.
  Datasets that still use the connection keep it; it goes back when the
  last of them closes.
- A connection idle for longer than `PoolExpireTimeout` is closed. A
  background thread looks every `PoolCleanupTimeout`;
  `ccl::db::pool::cleanup()` looks at once and `ccl::db::pool::close_idle()`
  closes every idle connection (a program ending, a server restarting).

| Property | Default | |
|---|---|---|
| `Pooled` | `False` | Take the connection from the pool of its database. |
| `PoolMaximumItems` | 50 | Connections a pool holds, in use and idle. |
| `PoolCleanupTimeout` | 30000 | Milliseconds between the looks for expired connections. |
| `PoolExpireTimeout` | 60000 | Milliseconds a connection may stay idle. |
| `PoolWaitTimeout` | 30000 | Milliseconds a connect waits when the pool is full. |

When the pool is full and no connection comes back in time, the connect
fails with an error that says so and names the properties to change
(`connection pool full: all 50 connections of this postgres database are
in use ...`). Set `PoolWaitTimeout = 0` to fail at once.

A **connection definition** (the connection's `ConnectionDefName`; a
`connections.toml` beside the program or in the user's config folder) can
say the same, and every connection that names it is pooled alike:

```toml
[Orders]
engine = "postgres"
HostName = "$(Env:ORDERS_HOST)"
DatabaseName = "orders"
Pooled = true
PoolMaximumItems = 10
PoolExpireTimeout = 20000
```

A limit set on the component wins over the definition's, which wins over
the default. `Pooled = true` in a definition file is not in the form, so
Final Forge cannot see it: add `db-pool` to the project's `ccl` features
yourself in that case. (A form that sets `Pooled` or a `Pool...`
property on the connection itself gets the feature turned on for it.)

How it works with the other features:

- **`db-reconnect`:** a connection the server closed meanwhile is found
  dead when it is taken from the pool and replaced, and a lost one that
  `AutoReconnect` opens again counts as the same place in the pool.
- **`db-async`:** a worker thread that runs a connection's commands takes
  its connection from the same pool. The worker's connection is closed,
  not given back, when its thread ends; the pool counts the place free
  again.
- **`ccl::db::pool::stats(engine, params)`** says what a pool holds now:
  `idle`, `in_use`, and how many connections it `opened`, `reused` and
  `discarded`.

Things that do not pool, because they are the database itself or cannot
be shared: an **in-memory** SQLite database, and a connection
that has no key (a one-off read of the schema). SQLite files pool,
although opening one is cheap.

## Exact decimals and typed dates: db-decimal and db-datetime

By default a `NUMERIC` or `DECIMAL` column is read as a float, and a
`DATE`, `TIME`, `TIMESTAMP` or `UUID` as text. A float cannot hold
`0.1 + 0.2` (it makes `0.30000000000000004`) or a 38-digit price, and text
cannot be compared by instant across time zones. Two features of their own
give FireDAC's types; a program that does not turn them on compiles none of
their code and reads exactly as it did.

```toml
ccl = { path = "...", default-features = false, features = ["db-sqlite", "db-decimal", "db-datetime"] }
```

(Final Forge turns them on for a project whose form has a persistent field
of the type `ftBCD`, `ftFMTBcd` (decimals), `ftGuid` or `ftTimeStampOffset`
(dates). `ftDate`, `ftTime`, `ftDateTime` and `ftCurrency` named text and
floats before, so a form that names them keeps that unless you add the
features yourself.)

### Decimals: `db-decimal`

`FieldValue::Decimal` holds up to 38 digits as an integer and a scale, so a
value keeps every digit it was read with: `12.50` stays `12.50`, and a
`NUMERIC(38,10)` column round-trips whole. `FieldKind::Decimal` is the type
of a field read from a `NUMERIC` / `DECIMAL` column, `FieldKind::Currency`
that of `MONEY` (rounded to four decimals, shown with two at least).

```rust
use ccl::db::Decimal;

let price = app.Orders().get("price").as_decimal();          // AsBCD
let total = Decimal::sum(rows.iter().map(|r| r.as_decimal())).unwrap();
let with_tax = price.checked_mul("1.19".parse()?).unwrap().round(2);
println!("{}", with_tax.format("#,##0.00"));                   // exact, no float
```

- **Reading:** `AsBCD` is `value.as_decimal()`, `AsCurrency` is
  `value.as_currency()`, and `as_float()` / `as_integer()` still work.
- **Arithmetic:** `checked_add`, `checked_sub`, `checked_mul`,
  `checked_div(rhs, scale)` (rounded half away from zero), `rescale`,
  `round`, `abs`, `neg`; all of them say `None` on an overflow rather than
  wrap. Comparing is numeric (`1.0` equals `1.00`).
- **Datasets:** sorting (`IndexFieldNames`) and filtering compare decimals
  exactly, also against a number in the filter (`price = 0.1`) or text
  (`big = '1234567890123456789012345.1'`). The column aggregates `Sum` and
  `Avg` add exactly (`Avg` carries up to four more decimals than the most
  precise value); `Min` and `Max` pick the value.
- **Showing:** a persistent field's `DisplayFormat` formats a decimal
  exactly (`#,##0.00` shows `12,345,678,901,234,567,890.13`), a grid
  right-aligns it, and an `Edit` bound to it shows and parses the digits as
  they are.
- **Parameters:** `param.set_value(decimal)` binds the exact digits.

How each engine reads and writes them:

| Engine | Column types | Exact up to |
|---|---|---|
| PostgreSQL | `numeric`, `money` | the digits PostgreSQL sends (`NaN` stays text) |
| MySQL | `decimal` | 38 digits (the text of the value) |
| ODBC | `NUMERIC`, `DECIMAL` | what the driver sends as text |
| SQLite | `DECIMAL`, `NUMERIC`, `MONEY` | 15 digits in a number column; **every digit** when the column is declared with `TEXT` too (`DECIMAL TEXT`) |
| Parquet | `Decimal128`, `Decimal256` | the file's digits; written as `Decimal128(38, scale)` |

SQLite has no decimal storage: a `NUMERIC` column keeps a float, so use a
column declared `DECIMAL TEXT` (text affinity, kind `Decimal`) when the
digits beyond the fifteenth matter. A declared scale (`DECIMAL(10,2)`) is
applied when the value is read, so `12.5` shows as `12.50`. MySQL compares
a decimal column with a text parameter as floating point in a `WHERE`
(inserts and updates convert the digits exactly).

### Dates, times, time zones and GUIDs: `db-datetime`

`FieldValue::Date`, `Time`, `DateTime`, `Timestamp` and `Guid` are plain
integers (days, microseconds) in `ccl::db::temporal`, so they compare, sort
and bind exactly, and the calendar is [`ccl::datetime`]'s (proleptic
Gregorian, leap years right; a time before 1970 splits correctly).

| Kind | Holds | Text form |
|---|---|---|
| `Date` | days since 1970 | `2024-02-29` |
| `Time` | microseconds (MySQL's `TIME` can be ±838 hours) | `13:45:30.5` |
| `DateTime` | microseconds since 1970, no zone | `2024-02-29 23:59:59.999999` |
| `Timestamp` | an instant in UTC and the offset it is shown in | `2024-02-29 13:45:30+02:00` |
| `Guid` | 16 bytes | `a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11` |

```rust
use ccl::db::{Timestamp, temporal::{Date, DateTime}};

let seen = Timestamp::parse("2024-02-29 13:45:30+02:00")?;
seen.utc();                       // 2024-02-29 11:45:30
seen.to_offset(-330);             // the same instant at -05:30
seen.to_local();                  // by this computer's clock
Date::parse("2024-01-31")?.add_months(1);   // 2024-02-29 (IncMonth)
let when = app.Orders().get("shipped").as_date_time();   // the CCL's date and time, for a picker
```

- **A zone is kept** when the engine says it: SQLite and ODBC text with an
  offset, and a `TIMESTAMPTZ` you wrote. PostgreSQL's binary protocol
  sends the instant in UTC, so that reads at `+00:00`; convert with
  `to_offset` / `to_local`. Two timestamps of the same instant are equal
  whatever their offsets, and `ts > '2024-02-29 15:00:00+05:00'` compares
  by instant, not as text.
- **Typed text:** a filter or a `Locate` compares a typed value with text
  that reads as one (`hired >= '2020-01-01'`); `DisplayFormat` takes
  `FormatDateTime` patterns (`dd.mm.yyyy`).
- **Dates as SQLite keeps them:** ISO text, a Unix time (an integer
  number of seconds), or a Julian day (a float) in a `DATE`, `DATETIME` or
  `TIMESTAMPTZ` column; they are written back as ISO text.

| Engine | Typed |
|---|---|
| SQLite | by the declared type: `DATE`, `TIME`, `DATETIME` / `TIMESTAMP`, `TIMESTAMPTZ`, `GUID` / `UUID` |
| PostgreSQL | `date`, `time`, `timestamp`, `timestamptz`, `uuid` (`timetz`, `interval` and the infinities stay text) |
| MySQL | `DATE`, `TIME`, `DATETIME`, `TIMESTAMP` (no zone; `0000-00-00` stays text); no UUID type |
| ODBC | `SQL_TYPE_DATE`, `TIME`, `TIMESTAMP`, `SQL_GUID` |
| Parquet | `Date32`, `Time64`, `Timestamp` (with a zone: the instant), written back as the same types |

### In the designer and the data package

Final Forge itself and its data package are built with both features, so
the designer shows what the program will: exact decimals, typed dates,
GUIDs. A program built without them reads the same table as floats and text
(the data package sends typed values as canonical text, which a build
without the feature reads as text, so mixing the two never loses a
digit). The Fields editor's types include `ftBCD`, `ftFMTBcd`,
`ftTimeStampOffset` and `ftGuid`.

The size check `examples/size-baseline` (`dbtypes`) builds a program with
and without the features; without them the code is the same as before.

## Designing tables and comparing schemas

The Database Explorer reads a database; these tools change one, and they
change it in the open: every change is shown as a script first, and
nothing is run until you choose **Apply**.

Right-click a table or a connection in the Database Explorer:

- **Design Table...** and **New Table...** open the table designer.
- **Compare Schemas...** compares two databases (or a database and a
  saved snapshot).
- **Schema Diagram (Edit)...** is the entity-relationship diagram of the
  whole database, editable.
- **Document the Schema...** writes the schema as Markdown.
- **Create Script of the Database...** writes the whole database as a script for the kind of
  database you choose (see below).
- **Copy Table to Another Connection...** copies a table, with its rows, into another connection.

*Database: New Schema Diagram* (Ctrl+Shift+P, or the command palette)
starts a diagram on an empty page, for a schema you have not built yet.

### The table designer

Tabs for the **Columns** (name, type from the list the database offers,
not null, primary key, auto-increment, default, comment), the
**Indexes** (columns, unique, access method, `INCLUDE` columns, a `WHERE` for a partial index), the
**Foreign Keys** (the referenced table and columns, `ON DELETE` and
`ON UPDATE`) and the **Checks**. The **DDL** tab shows the script of
everything you changed so far, live. A table read from the database
remembers what it was, so renaming a column makes a `RENAME COLUMN`, not
a drop and an add. **Undo** steps back through the edits; **Revert**
goes back to the table as it was.

![The table designer of customers (SQLite on Shop) on the DDL tab: after the column city was renamed to town, the one statement ALTER TABLE customers RENAME COLUMN city TO town and its warning](../images/dbdesigner-table.png)

The type list holds the built-in types of the database and, for PostgreSQL, the **enum
and domain types** the database has. **Move Up** and **Move Down** change the order of the columns:
SQLite rebuilds the table (the rows are copied in the new order), MySQL moves each column
with `MODIFY COLUMN ... AFTER`, and PostgreSQL, which cannot move a column, says so in the script's
warnings and leaves the order alone.

In the **Columns** cell of an index each key can carry its options: `name DESC`, `email COLLATE
nocase`, and an expression such as `lower(name)` is a key too. Indexes that PostgreSQL and SQLite
describe in their catalog (expression indexes, partial ones, `INCLUDE` lists, access methods such
as `gin`) are read from it, so they come back when a rebuild recreates the table. A table that is
renamed and rebuilt in one go (SQLite) is first renamed with `ALTER TABLE ... RENAME TO`, which
updates the foreign keys of other tables that refer to it. A rebuild also writes the table's
triggers again (SQLite drops them with the table) and lets the views that read it stay.

![The Indexes tab of customers: customers_recent on born DESC, city with the partial condition born > 1990, and customers_lower_name on lower(name), with the Unique, Method, Include and Where columns](../images/dbdesigner-index-options.png)

![The DDL tab after a column of customers was moved: the table rebuilt (11 statements), the two indexes written again with their options, and the trigger customers_email_lower](../images/dbdesigner-rebuild-script.png)

What the databases cannot do with `ALTER TABLE` is done the way their own
manuals say. SQLite **rebuilds** the
table: a new one is made, the rows are copied, the old one is dropped and
the new one renamed; the script says so, and the copy keeps the rows. In
PostgreSQL a changed type uses `USING column::type`; MySQL uses `MODIFY
COLUMN`.

### Applying, and what protects you

**Review and Apply...** shows the script and its risks, and runs it only
when you press **Apply**.

- A script that loses data (dropping a table or a column, a type that may
  truncate) says **DANGER** and asks a second time.
- Warnings say what may fail: a new `NOT NULL` column without a default, a
  unique index on repeated values, a foreign key with orphans, a rename
  that breaks queries.
- PostgreSQL and SQLite run the script in **one transaction**: if
  a statement fails, everything the script did is rolled back, and the
  message names the statement. MySQL commits each DDL statement at once;
  the script's warnings say so, and a failed script stops where it
  failed.
- **Copy** and **Save As...** are on the preview, so a script can go to a
  review or a migration folder instead.

![The preview of the column rename script (city to town) with its warning, and the buttons Apply, Copy, Save As and Cancel](../images/dbdesigner-preview.png)

### Compare Schemas

Choose the **target** (the database that would change) and the
**source** (another connection of the Database Explorer, or **a snapshot
file**: *Database: Save a Snapshot* makes one from a connection, and a
data module's diagram file holds one too), then **Compare**. The
differences are a list: `+` added, `-` removed, `~` changed, `!` loses
data. Tick the ones you want; the **migration script** of the ticked ones
and the **reverse script** that takes them back are on the two tabs.
**Apply to Target...** previews and runs the migration; the comparison is
made again afterwards. Types are compared by what they mean, so `INTEGER`
against `integer` (or `timestamp` against SQLite's `DATETIME`) is no
difference. **Views and triggers** are compared by their definitions: a view with a different query
is *changed* (PostgreSQL and MySQL replace it in place with `CREATE OR REPLACE VIEW`; SQLite
drops and creates it), a trigger likewise, and the ones only one side has are added or dropped. The
migration drops the views and triggers that go before it changes the tables, and creates the new
ones after, so they never read a column that is not there. The text of a view or trigger is not
translated between kinds of database: when the two sides differ the script says to read it before
applying. A snapshot file holds the tables only, so a comparison with one leaves the views and
triggers alone.

![Compare Schemas, target Shop and source Shop New: eight differences ticked (indexes, a column, a table, views and triggers), and the migration script, which drops the views and triggers first and creates the new ones last](../images/dbdesigner-views-compare.png)

![Compare Schemas with five of the eight differences ticked and the shorter migration script that follows from them, with its warnings](../images/dbdesigner-compare.png)

### The schema diagram

The diagram of a database, drawn like the Data Diagram, but editable.
Right-click a table to add a column, rename or delete it; right-click a
column to rename it, change its type, toggle its primary key or `NOT
NULL`, or delete it; **drag from one column to another** to make a
foreign key (the screenshot shows the new table `shipments` before that: its `order_id` is not joined yet) (right-click a line for `ON DELETE`). Tables added here are
marked *new*. The status line counts the pending statements, and **Review
and Apply...** is the same preview as above. **Undo** takes the last edit
back.

![The schema diagram of Shop: customers, orders, order_items and the view customer_totals with their lines, and a new table shipments (id and order_id) not yet joined; the status line counts 1 pending statement](../images/dbdesigner-diagram.png)

The diagram is also a way to *design* a schema: **Script...** turns the
whole diagram into a script for a new database of the kind chosen next to
it (PostgreSQL, MySQL, SQLite or standard SQL; column types are
written the way that database writes them). **Image...** exports SVG or
PNG, and **Document...** writes Markdown with a Mermaid `erDiagram`, a
section for each table (columns, keys, indexes, foreign keys) and the
list of views.

> The script of PostgreSQL, MySQL and ODBC is checked as text; this
> release has never run it against a server. SQLite is tested for real.

### Create Script of the Database and Copy Table

**Create Script of the Database...** (right-click a connection, *Utilities*) asks which kind of
database the script is for (SQLite, PostgreSQL, MySQL or standard SQL) and opens it as a
file: the enum and domain types, the tables (the ones other tables refer to first) with their
indexes and comments, then the views (the ones other views read first) and the triggers. Column
types are written the way the chosen database writes them; views and triggers are carried over as
they are, with a warning when the kind of database changes.

![The Shop database (SQLite) written as PostgreSQL: GENERATED ... AS IDENTITY for the keys, the indexes with their options, the view customer_totals and the trigger, and the warning at the top](../images/dbdesigner-create-script.png)

**Copy Table to Another Connection...** (right-click a table) asks for the connection and the new
table's name, creates the table there (columns, primary key and indexes under new names; foreign
keys are not copied, because the tables they refer to are not) and then copies the rows, 500 at a
time, 100 rows to an `INSERT`, in one transaction. A window shows the count and has a **Cancel**
button; a failed or canceled copy rolls the rows back. The values are written as literals of the
target (a `NULL` stays `NULL`, text is quoted, booleans become `TRUE` or `1`).

![The Copy Table dialog: copy customers of Shop to the connection Archive, as the table named customers](../images/dbdesigner-copy-table.png)

## Building queries visually

Not everyone wants to write a `JOIN`. **Tools > Database > Query Editor** (or *New Visual
Query* on a connection in the Database Explorer, *Query This Table Visually* on a table) opens a
query tab beside your code, in the style of Access and Visual Studio's Query Designer:

- **The canvas.** Drag tables and views from the Database Explorer onto it (or press *Add Table*).
  Each is a box of its columns, keys marked. A tick shows a column in the result: click it to show
  or hide the column, or double-click a row. The `*` row shows every column. A table added to the
  canvas is **joined to the others by its foreign keys**; where the database declares none, a column
  named like the other table's key (`customer_id` for `customers.id`) suggests the join, and the
  status bar says so.
- **Joins.** Drag a column onto another to join them. **Double-click a line** (or right-click it) to
  choose *Inner*, *Left*, *Right* or *Full* (the menu says which side keeps all its rows, and
  grays out what your database lacks: MySQL has no `FULL JOIN`), to change the comparison (`=`,
  `<>`, `<`...), to swap the sides or to remove it. Add a table twice for a self-join; the second
  box gets an alias of its own (`employees_2`, or the alias you give it from its menu).
- **The field grid.** One row per field: the column (or any expression: type one in the empty last
  row), its table, an alias, *Show*, *Sort* and the sort *Order*, *Totals* (Count, Count distinct,
  Sum, Average, Min, Max), *Group by* for a column you do not show, then the **Criteria** columns.
  Criteria in one column are `AND`ed, each further column (*Or*) is `OR`ed with the first: `> 100`,
  `LIKE 'A%'`, `Null`, `Not Null`, `BETWEEN 1 AND 5`, a plain value (`London` means `= 'London'`),
  or a parameter, `:minimum`, which *Run* asks for. *Having* is a condition on the total
  (`> 10` makes `HAVING COUNT(...) > 10`). `DISTINCT`, `LIMIT` and `OFFSET` come from the SQL.
- **One editor, three views.** The **View** box in the tab's header (or the palette commands
  *Query Builder: View ...*) chooses *Visual* (canvas and grid), *SQL* (the text alone), or one of the
  two split views: *SQL below* (the default: canvas and grid on top, the SQL under them) or
  *side by side*. The choice is remembered for the next tab and the next session. The **Connection**
  box beside it moves the query to another of the Database Explorer's connections. *Schema
  browser* (the left-panel button) opens a tree of the connection's tables and columns: double-click
  one, or drag it onto the canvas, to add it to the query.
- **Completion everywhere.** The SQL pane completes like the SQL script editor. So do the cells of
  the grid: click a cell, or start typing in it (F2 or Enter edits, Ctrl+Space lists the choices,
  Tab or Enter accepts the highlighted entry, Esc closes the list). *Field* offers the columns of
  the tables of the query, functions and keywords, and any expression you type completes as well.
  *Alias* suggests names (`sum_total`). *Criteria*, *Or* and *Having* offer the comparisons first
  (`=`, `<>`, `LIKE`, `IN (...)`, `BETWEEN`, `IS NULL`...), then, where a value goes: the most
  frequent values of a text, yes/no or enumerated column (read in the background on a connection of
  their own: a row says *loading...*, then they appear, quoted for you), the query's parameters
  (`:name`), columns, functions, and a `(SELECT ...)` snippet. *Totals* lists *Group By*, *Count*,
  *Count distinct*, *Sum*, *Average*, *Min*, *Max*, *Where* (a condition only, not shown) and
  *Expression*. *Order* lists the numbers. To change what a join compares, double-click its line
  and choose *Edit the condition*: the foreign key between the two tables is the first choice,
  then the columns of both.
- **The SQL.** The pane is the query in the dialect of the connection (SQLite,
  PostgreSQL, MySQL, or standard SQL for ODBC), with the names quoted where that dialect
  needs it and `FETCH FIRST` where it has no `LIMIT`. It **is editable**: a moment after you stop
  typing, SQL the designer can draw (tables, joins, a select list, `WHERE` as groups of column
  conditions, `GROUP BY`, `HAVING`, `ORDER BY`, `LIMIT`, `IN`/`EXISTS` subqueries, `WITH`, derived
  tables, `UNION`...) is read back into the canvas and the grid. SQL it cannot draw (a window
  function, a function of a column in a condition) stays as you typed it, runs as typed, and the status line says what was too much.
  The designer does not overwrite it until you change the canvas.
- **Running.** The tool bar is icon buttons; hover one for its name, and the `...` button opens the *More* menu. *Run* (the play button) runs the SQL on a connection of its own and shows the first rows (the *Rows*
  box, 200 to begin with) under the canvas, with the time it took; *Cancel* stops it. *Run
  Selection* runs only the SQL selected in the SQL pane. *Explain* shows the plan the database
  makes (the Query Plan window; a plan with no figures, as in SQLite, gets shares guessed from the
  kinds of operators, full scans weighing most, and a share under 1 % reads `<1%`). *Export* writes the rows as CSV (the palette has JSON). *Open in SQL
  Editor* sends the SQL to a new SQL script on the same connection.
- **Parameters.** A `:name` in the SQL gets a row in the parameters panel at the right of the
  results: choose its type (Text, Integer, Decimal, Date, Boolean, or Auto) and the value *Run* uses;
  a parameter with no value is asked for. The declarations and values are saved with the query.
- **A dataset's query.** Double-click a query in the Data Diagram (or *Edit SQL*, or **...** of
  its `SQL` in the Object Inspector): the same tab opens, linked to the dataset's `SQL`, and both
  follow each other. *Create Fields from Query* (the toolbar, or the dataset's context menu) makes
  the dataset's persistent fields from the query's result columns: new ones get labels, the ones
  there keep what you set, columns that are gone are removed. **...** of an `SQLScript`'s `Script`
  opens the same tab when it holds one statement, and the SQL script editor when it holds
  several (what you type goes back to the `Script`).
- **Undo.** Every change to the canvas, the grid or the SQL is one step of *Undo* and *Redo*.
- **Saving.** *Save* writes a `.qbe` file, TOML that names the connection definition and holds the
  boxes, joins and fields. Like a data module it holds **no machine path and no password**.
  *Database: Open a Saved Visual Query* opens one again.

![The visual query builder on Shop: customers, orders and order_items joined by their foreign keys, the icon tool bar (Add Table, Run and more), the Rows, Connection and View boxes, the field grid and the SQL](../images/query-builder.png)

![The menu of the join line between orders and order_items: inner, left, right and full join, edit the condition, swap the two tables' sides, remove the join](../images/query-builder-join.png)

A query that joins three tables with a total, built without typing SQL:

```sql
SELECT
    customers.name,
    COUNT(orders.id) AS orders,
    SUM(order_items.qty) AS pieces
FROM customers
    INNER JOIN orders ON orders.customer_id = customers.id
    INNER JOIN order_items ON order_items.order_id = orders.id
WHERE customers.city = 'London'
GROUP BY customers.name
ORDER BY pieces DESC
```

### Parts of a query: set operations, `WITH`, derived tables, subqueries

The **More** menu (the `...` button at the right of the tool bar, and the command palette, *Query Builder: ...*) adds the parts that are queries of their own:

- **Set operation** (`UNION`, `UNION ALL`, `INTERSECT`, `EXCEPT`): adds an empty part; the canvas shows
  it, with the way back named in the status line (`Editing Query > UNION 1`). Build it like any query
  (drag tables, check columns), then press **Back**. Its columns must match the main query's.
- **Derived table** (a query as a table): asks for an alias, adds a box that reads it, and opens its
  query. Right-click the box and choose *Edit the Subquery* to open it again.
- **WITH query**: asks for a name and opens the query. the *Add Table* button then lists it with the tables, and a
  box that reads it shows its columns. Recursive queries you type in the SQL pane are read the same way.
- **Subquery condition**: select a row of the field grid, then *Subquery Condition on the Selected
  Field* gives `IN`, `NOT IN`, `=`, `<` and `>` against a subquery, or `EXISTS` / `NOT EXISTS` for the
  whole query. The first criteria cell then reads `IN (subquery)`.
- **Edit or Remove a Part** lists all of these to open or to delete.

Whatever part is open, *Run*, *Save* and *Open in SQL Editor* use the **whole** query.

![The More menu (the ... button): set operation, derived table, WITH query, subquery condition, edit or remove a part, back to the enclosing query, arrange, show only the joined and shown columns, zoom, copy and paste tables, use the selected result cell as a criterion, save the diagram as an image](../images/query-builder-more.png)

### Layout, copying and the result

- **Arrange the Tables Automatically** places the boxes in layers by their joins (the table a key
  points to above the one that holds it; left to right on a wide canvas). *Show Only the Joined and
  Shown Columns* thins the boxes to the diagram of the relationships. **Zoom In/Out/100%**, and *Save
  the Diagram as an Image* (PNG or SVG).
- **Copy the Selected Tables** and **Paste Tables** copy boxes, with their columns, within a query or
  to another query of the same database.
- **Use the Selected Result Cell as a Criterion**: select a cell of the result and the query gets
  `field = value` (or `Null`) as a criterion, in the first free *Or* column.
- **Run** runs on a thread of its own: the window stays alive, **Cancel** stops the query (the status
  line says it was canceled) and the same connection runs the next one. A query with `:name`
  parameters asks for their values and sends them to the database **bound**, apart from the SQL (so a
  value that looks like SQL is only a value); such a run is not cancellable yet.
- **SQL Server through ODBC** gets `SELECT TOP n` and `OFFSET ... FETCH NEXT` (which needs a sort), the
  other ODBC sources the standard `FETCH FIRST`.

![A run: the result grid under the SQL (customers joined with orders and order_items) and the status line, 200 rows in 13 ms](../images/query-builder-run.png)

What it does not do: edit a `UNION`'s `ORDER BY` for the whole set (a sort belongs to the first part),
read `NULLS FIRST`, window functions or table functions into the designer (the SQL pane keeps and runs
them as typed), or sort and filter the result grid in place (*Open in SQL Editor* has those).

## SQL editor

SQL scripts are ordinary editor tabs (`.sql` files) with a tool window of their own, the **SQL** page
of the bottom pane (View > Tool Windows > SQL). **File > New SQL Script** makes a script (kept in
the `sql-scripts` folder beside the IDE's settings, so it is there next time); in the Database
Explorer, right-click a connection and choose **Open SQL Editor**, or a table and choose **SELECT
the First Rows**. Drag a table or columns from the explorer onto the script to insert their names.

![A SQL script with its result below: the SQL page has the connection, the icon buttons for Run, Script, Cancel, Explain, Commit and Rollback, the Auto-commit box, the result tabs (Result 1, Messages, History) and the grid](../images/sql-editor.png)

### Connection, running and transactions

The buttons of the SQL page are icon buttons: Run (a play triangle), Script (a play triangle with lines), Cancel (a square), Explain, Commit (a check mark) and Rollback (a back arrow); hover one for its name and key. The table below names them.

The box at the left of the SQL page chooses the script's connection from the Database Explorer's
definitions; the script remembers it. With no connection chosen the first run asks (or takes the
only definition there is).

| What | Key | |
|---|---|---|
| **Run** | Ctrl+Enter or Ctrl+Alt+Enter (profiles that give Ctrl+Enter to Insert Line keep it for the editor) | The selection, else the statement at the caret |
| **Script** | Shift+Ctrl+Alt+Enter (Alt+X in the Eclipse keymap) | Every statement, one after the other |
| **Cancel** | | Stops the statement that runs (and the script) |
| **Explain** | | The statement's plan, as a tab: `EXPLAIN QUERY PLAN` (SQLite), `EXPLAIN` (PostgreSQL, MySQL). *Explain with Analyze* runs the statement too |

Placeholders (`:name`, `?`, `$1`) are asked for before the statement runs; the answer is a number,
text or `NULL`, and the last answers are offered again. A script that fails stops at the statement
that failed and selects it; the messages say what the engine said.

A statement runs on a thread of its own, on a connection that belongs to the script (its
transaction, if it has one, lives there): the window stays alive while a slow query runs, and the
info line counts the time (`running... 2.8 s (Cancel stops it)`). **Cancel** stops the statement
that is running, and with it the rest of the script: SQLite interrupts it, PostgreSQL
gets a cancel request and MySQL a `KILL QUERY`. A canceled statement is listed in the messages
and in the history as canceled, and the script's transaction is as it was before it. ODBC sources
cannot be told to stop: the statement runs on until it ends, and the rest of the script does not run. Closing the script, or
disconnecting, cancels what runs.

![A recursive query that never ends, running: the info line says running and the time with (Cancel stops it), and the Cancel button is enabled](../images/sql-editor-running.png)

![The same query after Cancel: the Messages tab lists it as CANCELED](../images/sql-editor-canceled.png)

**Auto-commit** (the check box) sends every statement on its own. With it off, the script has a
transaction open: **Commit** and **Rollback** end it (and start the next one), and closing the
script, changing its connection or disconnecting asks what to do with open changes.

### Results

Every statement that returns rows gets a result tab; the **Messages** tab keeps what ran and what
it said; **History** lists every statement run.

- **Pages.** A result shows up to 500 rows (the feature setting `sql.page_size`); **More** fetches
  the next page.
- **Sort and filter.** A click on a column header sorts by it (again: descending, once more: as
  fetched). The filter box keeps the rows that contain the text in any column, or `column:text`
  for one column.
- **Copy and export.** *SQL: Copy the Result As* puts the selected rows on the clipboard as CSV,
  tab separated text, JSON, a Markdown table or `INSERT` statements. **Export** writes the shown
  rows to a file by its extension: `.csv`, `.tsv`, `.json`, `.md`, `.sql`, and `.xlsx`, an Excel
  workbook (one sheet, numbers as numbers; nothing else is needed to write it).
- **Compare.** *Mark the Result for Comparing* remembers a result; show another and choose *Compare
  the Result with the Marked One*: a tab lists the rows only on one side and those that changed
  (matched by the table's key, else row by row).
- **Editing in place.** A result of a plain `SELECT` of one table whose primary key is among the
  columns is editable: type in a cell, *Add a Row* and *Delete the Selected Row* are in
  the grid's context menu. The changes wait in a bar above the grid; **Apply** writes them as `UPDATE`, `INSERT`
  and `DELETE` statements in one transaction (all or none), **Revert** reads the rows again. A join,
  a grouping, a computed column or a table without a key is read-only.

![Completion after `c.` lists all columns (`*`) and the columns of `customers` (born, city, email, id, name) with their types, PK and NOT NULL](../images/sql-editor-completion.png)

### History and snippets

Every run is kept per user (the `sql-history` folder beside the settings; the last 1,000). The
History tab searches it, **Insert** puts an entry into the script, **Run again** runs it,
**Failed only** shows the errors, **Clear** forgets it. *Save the Statement as a Snippet* keeps a
statement under a name; *Insert a Snippet* brings it back.

### Asking the assistant

*SQL: Ask the Assistant about this Statement* sends the statement, the last error and the
database's tables and columns to the assistant pane to explain or improve.

### Completion, inspections and formatting

The SQL text the IDE edits (the SQL editor, a query's SQL, a script) is understood by a tolerant
parser for the SQL of SQLite, PostgreSQL, MySQL and ODBC sources. It reads statements
while you type them, so the help below works on text that is not finished yet.

- **Completion.** After `FROM` and `JOIN` the tables, views and common table expressions; after
  `alias.` the columns of that table, with their types; in a select list, `WHERE`, `ON`, `ORDER BY`
  the columns of the tables of the statement (a column two tables have is inserted as
  `alias.column`), the aliases, the dialect's functions and the keywords that fit. After `JOIN` the
  tables that have a foreign key to or from a table already in the query come first, with the
  `ON` condition written out (`orders o ON o.customer_id = c.id`); after `ON` the condition of the
  foreign key between the tables is offered. `INSERT INTO t (` lists the columns not yet written,
  and the tables a script creates earlier (and the columns an `ALTER TABLE` adds, renames or
  drops) are known to its later statements. Words match by prefix, by the start of a part (`oi`
  finds `order_items`) and by letters in order. Inside `VALUES (...)` the value for the column at
  the caret is suggested by its type: `now()`, `CURRENT_DATE`, `TRUE`, a UUID function, `''` with
  the caret inside the quotes, `NULL` and `DEFAULT`. A few snippets expand at the start of a
  statement (`sel`, `selw`, `selj`, `ins`, `upd`, `del`, `cte`, `crt`), and `JOIN ... ON` after a
  table. **Parameter hints** (`sqltools::complete::signature_help`) name the argument being
  written in a call: `round(x, |digits)`.
  Each row of the list has an icon for its kind (table, view, column, key, link for a foreign
  key, function...) and shows the type and detail in a column of its own; the selected row's pane
  shows the whole text.
- **Inspections.** Syntax errors say what was expected. Unknown tables and columns offer the names
  that are close ("Change to 'customers'"), an ambiguous column offers each alias, a join without
  `ON` offers the condition of the foreign key between the tables, `UPDATE` and `DELETE` without a
  `WHERE` are marked (the fix adds `WHERE id = ?` from the primary key), `= NULL` becomes
  `IS NULL`, a text compared with a number column is a hint, an unused `WITH` entry can be removed,
  and `SELECT *` in a view can be written out as its columns. Also marked: a table listed after a
  comma that no `WHERE` condition connects to the others (a cross product), a column that is
  neither grouped nor inside an aggregate, an aggregate in `WHERE`, a table in the `FROM` no column
  of which is used, a column name used twice in the select list, and comparisons that convert a
  side (a number column against a text column, a date column against a number). Names are not
  checked while the connection has no schema. `ON CONFLICT ... DO UPDATE SET`, `ON DUPLICATE KEY
  UPDATE`, `MERGE`, data-modifying `WITH` entries and `INSERT ... SET` are read, so the names in
  them are checked too (`excluded.name` is a column of the target).
- **Formatting.** Clauses on lines of their own, a select list item per line, joins and conditions
  indented, keywords in upper or lower case, trailing or leading commas, spaces or tabs. Comments
  stay where they were, incomplete statements are formatted too, and formatting the formatted text
  changes nothing.
- **Go to definition, find usages, rename.** For tables, columns, table aliases and `WITH` names.
  An alias or a `WITH` name is renamed in its statement; a table or column is renamed in the whole
  script (the database itself is not changed); renaming a column also renames its definition in a
  `CREATE TABLE` or `ALTER TABLE ... ADD COLUMN` of the script. **Introduce a CTE** (`sqltools::
  refactor::extract_cte`) turns the subquery around the caret into a `WITH` entry and refers to it
  (a subquery that reads columns of the query around it is refused), and **Change keyword case**
  (`refactor::keyword_case_edits`) changes only the case of the keywords, leaving the layout alone.
- **Colors by meaning.** Tables, columns, aliases, `WITH` names and names that do not resolve can
  be colored apart from the plain token colors.

## The Database Explorer as a navigator

The Database Explorer (View > Tool Windows > Database Explorer) lists your connections and what is in their databases, and does what DBeaver's Database Navigator does that a compact tool can: nothing in it needs a JDBC driver.

### Connections

* **Folders.** *Connection Settings...* gives a connection a folder (`Team/Shop`): folders nest in the tree.
* **Types and colors.** A connection can be *Development*, *Test* or *Production*, or have a color of its own (`#RRGGBB`); the tree shows it in that color and, for a type, in brackets. A *Production* connection asks before the SQL editor runs a statement that changes something and starts without auto-commit.
* **Flags.** *Read-only* makes the SQL editor refuse statements that change data or the schema; *Confirm* asks first; *Manual commit* starts the SQL editor without auto-commit. *Init SQL* is run, a statement a line, whenever the SQL editor connects (`SET search_path = shop`, `PRAGMA foreign_keys = ON`).
* **SSH tunnel.** A server database behind a bastion host: give the SSH host (and port, user and key file). The IDE starts the operating system's own `ssh -N -L` the first time the connection is used and ends it with the IDE; the SSH client logs in with the key or the agent (it never asks for a password). Windows 10 and later, Linux and macOS have `ssh`.
* **Duplicate, rename, delete**, and **Import/Export**: *Export Connections...* writes a `connections.toml` (no passwords: a definition names the environment variable that holds one), *Import Connections...* reads one, and *Import from DBeaver...* reads a `data-sources.json` (SQLite, PostgreSQL and MySQL/MariaDB connections with their folders, types and SSH tunnels; others are listed as left out). A name that is taken gets a number.

### The tree

* Under a connection: its **tables and views** (columns with their keys, foreign keys, indexes), then groups of **sequences**, **routines** and **triggers** where the database has them. A database of more than 300 tables fills a table's children when it is opened.
* The **filter box** takes plain text (matches anywhere) or the wildcards `*` and `?` (`cust*`, `*_id`).
* **Favorites** (*Favorite* in the context menu) are listed first; **link with editor** selects the connection of the SQL script in front.
* **F2** renames, **F4** shows the properties, **F5** refreshes (the connection, or all), **Delete** drops the selected table or view (after the preview) or deletes the selected connection.

### Objects

* **Properties** (F4): General (rows, size where the engine says), Columns, Constraints, Indexes, Foreign Keys, *References* (the tables that point at this one), Triggers and the DDL (a view's definition is read from the database).
* **Generate SQL**: SELECT, INSERT, UPDATE, DELETE, an upsert (`ON CONFLICT`, `ON DUPLICATE KEY` or `MERGE` for the dialect), the DDL, DROP and a delete-all-rows statement, opened in a new SQL script on the connection with `:name` placeholders.
* **Copy**: the name, the qualified name or the DDL. **Compare Tables** shows the difference between the DDL of two selected tables.
* **Manage**: *Rename*, *Duplicate Table...* (structure and rows), *Drop...*, *Truncate...*. Every one shows its script first, with its risks, and runs only after *Apply* (a script that loses data asks twice); a read-only connection refuses them.
* **Utilities**: *Find in Database...* (names of tables, columns, indexes, foreign keys, sequences, routines and triggers; start with `type:` to search column types), *Search Data...* (the text columns of every table, with a Cancel button, and a result that opens the matching rows in the SQL editor), *Server Information...* (sessions, locks, variables, status, users and roles for PostgreSQL and MySQL; settings, extensions and the file's status for SQLite) and *Maintenance...* (`VACUUM`, `ANALYZE`, `REINDEX`, `OPTIMIZE`, `CHECK`, as the engine has them).

What is not here: a driver manager and JDBC settings (there is no JDBC), a proxy client, and the OS keyring (passwords come from an environment variable or the login prompt).

## Working with the data: viewer, export, import, transfer, compare

The Database Explorer is also where you work with the rows. Double-click a
table (or right-click it, *Data > View and Edit the Data*) and the data
opens in a tab of its own; the other *Data* commands are wizards that work
on a table or a whole connection. All of it runs on a connection and a thread
of its own, so the window stays alive, and none of it adds anything to a
program that does not use it: it is part of the IDE, not of CCL.

![The data viewer on the customers table of Harbor Foods: the 30 customers in a grid, the tool bar (paging, refresh, add, copy, delete, columns, export, Manual commit), the Filter (WHERE) box and Rows a page](../images/data-viewer.png)

### The data viewer

- **Paging on the server.** A page is 200 rows (the *Rows a page* box); the
  four arrows go first, previous, next and last (*Last* counts the rows).
  Nothing is read but the page, so a table of millions of rows opens at
  once. The status line says which rows are shown, whether the list is
  filtered or sorted, and, for the selected cells, how many there are and
  their sum, mean, smallest and largest.
- **Sort and filter are `ORDER BY` and `WHERE`.** A click on a column header
  sorts ascending, descending, and then not at all. The *Filter* box takes
  any condition on the table's columns (`status = 'open' AND total > 100`);
  a condition the database refuses is not kept. *Filter by This Value* in the
  cell menu builds the condition for you (equal, not equal, contains, starts
  with, greater, less, is NULL, is not NULL; a second one is ANDed), and
  *Distinct...* lists the values of the column to pick one.
- **Columns.** *Columns...* chooses which are fetched (the key is always
  fetched); *Record* shows the selected row as a list; a column that is a
  foreign key shows an arrow in its header.
- **Foreign keys.** *Follow the Foreign Key* opens the referenced row in
  the referenced table; *Show Rows that Reference This Row* opens a child
  table filtered to the row.
- **Values.** *Value Viewer...* opens a cell in a window of its own: JSON
  and XML can be made readable (or compact), hex and text converted either
  way, and a new UUID made; a long text or a JSON value can be edited there.
  `NULL` shows as `[NULL]`, so it differs from an empty text.
- **Editing.** A table with a primary key is edited in the grid: a change
  is only pending until you press *Apply*, which writes every change as one
  unit (all or none), then reads the page again. *Add Row*, *Duplicate*,
  *Delete*, *Set to NULL* and *Paste Rows from the Clipboard* (tab separated)
  are pending changes too, *SQL...* shows the statements, *Revert* drops
  them. A connection marked *read only* opens its tables read only; one
  marked *Production* (or *asks first*) asks before it writes.
- **Manual commit.** Tick *Manual commit* and the writes stay in an open
  transaction until *Commit*; *Rollback* throws them away. The viewer sees
  its own uncommitted rows, other connections do not.
- **Copying.** *Copy with Headers* and *Copy As...* put the selected rows on
  the clipboard as CSV, TSV, JSON, JSON lines, XML, HTML, Markdown or SQL
  `INSERT`s.

### Export

*Export...* (in the viewer, or *Data > Export Data...* for a table) writes the
rows the viewer shows, with its filter and its sort, or a whole table, to a
file or to the clipboard:

| Format | Notes |
|---|---|
| CSV, TSV | delimiter, quote, header line, the text of `NULL`, line ends, encoding (UTF-8, UTF-8 with BOM, UTF-16, Windows-1252) |
| JSON, JSON lines | numbers and booleans stay numbers and booleans, `NULL` is `null` |
| XML, HTML, Markdown | one element, row or line a record |
| SQL `INSERT`s | rows per statement, and the table's `CREATE` in front if you want it, written in the dialect of the connection |
| Excel (`.xlsx`) | up to 1,048,575 rows |

Parquet export is not available in the Database Explorer (it needed DuckDB, which
CCL no longer includes); the ParquetDataSet component is unaffected.

The text formats are written a page at a time, so a table of any size
exports with a progress window and a Cancel button.

![The export wizard for the customers table: Format CSV with delimiter, quote and header options, NULL text, line ends, encoding, rows per page and the file to write](../images/data-export.png)

### Import

*Data > Import Data...* reads CSV, TSV, JSON, JSON lines, Excel (the first
sheet) or a SQL script (Parquet import is no longer available in the
explorer). The file's
encoding and delimiter are found out; a preview shows the first rows, and a
grid maps each column of the file to a column of the table (or names and types
the columns of a **new table**, whose types are guessed from the values:
integers, decimals, booleans, dates, timestamps, UUIDs, text; a code such as
`007` stays text). The *Mode* is one of: insert (a duplicate is an error), insert
and skip rows whose key exists, insert or update by key, update existing rows
only, or empty the table first. *On an error* the import stops and undoes
everything, or skips the row and logs it; *NULL when* names the texts that mean
`NULL` (`NULL`, `\N`...) and *Dates are* reads dates written another way
(`%d/%m/%Y`). It is one transaction unless you untick it, in batches.

![The import wizard reading a CSV file of people into a new table: the options, the column mapping with the types guessed from the values, and a preview of the first rows](../images/data-import.png)

### Transfer between databases

*Data > Transfer Data to Another Connection...* copies tables to another
connection of the explorer, of the same engine or another (SQLite to
PostgreSQL, MySQL to SQLite...). The target tables are made from the
source's definitions with the types written the way the target writes
them, in the order their foreign keys need; indexes and foreign keys come
along if you want them, tables can be renamed or prefixed, *Script...* shows
the `CREATE`s first, and the rows go over page by page, one transaction a
table. Binary columns are copied as `NULL` (their text form cannot be sent
across engines).

![The transfer wizard copying the Harbor Foods tables to the connection Scratch: Create the tables, Indexes and Foreign keys ticked, one row per table with its name in the target](../images/data-transfer.png)

### Compare data and sync it

*Data > Compare Data with Another Table...* matches two tables by their key
(the primary key to begin with), on one connection or on two, and lists the
rows only the left has, only the right has, and the rows that differ with the
columns that do. Numbers compare by value (`1` and `1.0` are the same),
booleans by meaning. The script that makes the right like the left (or the left
like the right) is written below as `INSERT`, `UPDATE` and, if you tick it,
`DELETE` statements; *Apply Script* runs it as one unit after asking, *Copy*
and *Save* keep it. Up to 500,000 rows a side are compared.

![Comparing customers on Harbor Foods with customers on Scratch by customer_id: one row only on each side and two changed, and below it the INSERT and UPDATE statements that make the right like the left](../images/data-compare.png)

### Test data and column statistics

*Data > Generate Test Data...* fills a table with rows: each column gets a
generator guessed from its name and type (first and last names, e-mail
addresses, phone numbers, cities, countries, companies, streets, dates,
amounts, quantities, statuses, UUIDs, patterns such as `???-####`...) that you
can change, with a share of `NULL`s and a *Unique* box. A foreign key column
picks values of its parent table, a unique column is unique, a `varchar(12)`
is not longer than 12. The numbers come from a **seed**, so the same seed gives
the same rows, and the rows go in as one transaction.

*Data > Column Statistics...* (and the cell menu's *Column Statistics...* for
one column) shows, for each column, the rows, the `NULL`s, the distinct
values, the smallest and the largest, the mean, the lengths, the most
frequent values and, for numbers, a histogram of ten ranges. A table of more
than a million rows is read on its first million.

![Generate Test Data for customers: Rows and Seed, and a row per column with the generator guessed from its name, the NULL share and Unique](../images/data-mock.png)

![Column statistics of customers on Harbor Foods: for each column, starting with customer_id, the rows, NULLs, distinct values, smallest and largest, the lengths and the most frequent values with bars](../images/data-stats.png)

## The data editors

Double-click or right-click a data component:

- **Fields Editor...** (datasets): choose which fields the dataset has
  and how they show. **Add Fields...**, **Add All Fields**, **New
  Field...** (a data, *calculated* or *lookup* field), **Remove**,
  **Move Up/Down**; the selected field's `DisplayLabel`, `DisplayWidth`,
  `Visible`, `Alignment`, `ReadOnly` and `DisplayFormat` beside the list,
  with a live preview grid. Double-click a calculated field to write
  `OnCalcFields`.
- **Columns Editor...** (DBGrid): the grid's columns: **Add New**, **Add
  All Fields**, **Delete**, **Move Up/Down**.
- **FieldDefs Editor...** and **Create DataSet** (MemDataSet): define the
  fields, or **Load from File...** (JSON, CSV or another MemDataSet).
- **SQL Editor...** (queries): opens the Query Editor tab (visual builder, SQL pane with
  completion, results, parameters) linked to the statement; **Params
  Editor...** makes a parameter for every `:name` in the SQL; **Create
  Fields from Query** makes the persistent fields from the result columns.
- **Connection Editor...** (connections) and **Script Editor...**
  (SQLScript: the Query Editor tab for one statement, the SQL script editor
  for several; there is no modal SQL dialog).
- `MasterFields` (**...**) opens the **Field Link Designer** for
  master/detail datasets; `KeyField` and `ListField` of the lookup
  controls are picked from `ListSource`'s fields.

The editors work on copies, so the designed dataset keeps its `Active`
setting.

## Trying the server engines

PostgreSQL, MySQL and ODBC are tested against real servers, not only read from their documentation. To run the same tests yourself you need a PostgreSQL and a MySQL (or MariaDB) server you may create databases and tables on, and the connection details in two environment variables:

```
CCL_TEST_PG='host=127.0.0.1 port=5432 dbname=ccl_test user=ccl password=...'
CCL_TEST_MYSQL='host=127.0.0.1 port=3306 dbname=ccl_test user=ccl password=...'
CCL_TEST_ODBC='Driver={PostgreSQL};Server=127.0.0.1;Port=5432;Database=ccl_test;Uid=ccl;Pwd=...'   # several sources: join them with ||
```

With them set, `cargo test -p ccl --features db-servers,db-all --test suite -- db_` runs the data layer against the servers (typed errors from SQLSTATE and MySQL error numbers, lock waits, savepoints and isolation levels, array DML, reading in rowsets, canceling and timing out a running statement, reconnecting after the server killed the session, stored procedures and `LISTEN`/`NOTIFY`, decimals and dates), and `cargo test -p final-forge --test suite -- ide_servers ide_db_module` runs the IDE's tools against them (the schema reader, the table designer's DDL created, altered, reversed and rolled back, schema compare and migration between two databases, `EXPLAIN`, completion and inspections on the real catalog, the Harbor Foods sample scripts). Without the variables each test says "skipped".

`crates/final-forge/tests/fixtures/shop-postgres.sql` and `shop-mysql.sql` are the small shop some of these tests read; load them into the test database first. `crates/final-forge/tests/fixtures/dbservers.sh` starts a PostgreSQL 17 and a MySQL on high local ports from user-space installs (micromamba and conda-forge, no root), loads the fixtures with `dbservers.sh seed`, and prints the variables with `eval "$(dbservers.sh env)"`. A container does the same job: `docker run -e POSTGRES_PASSWORD=... -p 5432:5432 postgres:17` and `docker run -e MYSQL_ROOT_PASSWORD=... -p 3306:3306 mysql:8`, then create the `ccl_test` database and a user.

What these runs found, and fixed: a CHECK violation on MySQL (`Check constraint 'x' is violated`) was classified as "other"; array DML on a server left the rows before a failing row in the table instead of all or none (it is now one transaction, or a savepoint inside the open one); a PostgreSQL connection owned by a worker thread aborted the whole program when the thread ended; and a canceled MySQL `SELECT SLEEP(...)`, which the server answers as a success, was reported as a result instead of as canceled.

## Events

Datasets have the usual Delphi events: `BeforeOpen`/`AfterOpen`,
`AfterScroll` (another record became current), `BeforePost`/`AfterPost`,
`BeforeDelete`/`AfterDelete`, `OnNewRecord` (set defaults),
`OnCalcFields`, `OnFilterRecord` (with `Filtered = True`) and the error
events. See each dataset's page in the component reference.

## In code

```rust
let people = app.controls().People;            // a SQLiteTable
app.open_data_set(people)?;
ccl::db::apply(app, people.id(), DataOp::Next)?;
let name = ccl::db::data_set(app, people.id()).unwrap().field_by_name("name").unwrap().display();
app.Db().execute("create table log (at text, what text)")?;   // a connection's ExecuteDirect
```

(`app` is the application; inside a form's handler, `self` gives the
same calls.)

## Sharing data between forms

Put the connection and datasets on a **data module** (File > New Data
Module, or File > New Database Data Module for one made from a database)
and let the forms **use** it, as Delphi forms use a data module with
File > Use Unit. The module is created once, when the program starts,
before the forms; every form that uses it sees the same connection,
datasets and data sources.

1. Open the form and choose **File > Use Data Module...** (Alt+F11), or
   right-click the form and choose **Use Data Module...**. The dialog lists
   the project's data modules with their datasets and data sources; tick
   the ones this form uses.

   ![The Use Data Module dialog: the project's DataModule1 with a check box, and below it the module's datasets (SQLiteTable and views) and the data sources with the dataset each one reads](../images/use-data-module-dialog.png)

2. Select a data control (a `DBGrid`, `DBNavigator`, a data-aware `Edit`...).
   Its **DataSource** list now offers the form's own data sources and then
   those of the modules it uses, as `DataModule1.CustomersSource`. A module the
   form does not use yet is offered last as **Use DataModule1...**: picking it
   uses the module and sets the property when the module has exactly one
   data source to offer. Typing a qualified name that is not used yet
   (`DataModule1.CustomersSource`) adds the module for you.
3. A data control you drop on a form that uses exactly one data source
   starts bound to it. For other cases, right-click the control and choose
   **Bind to DataModule1.CustomersSource**.

![The designed form after Use Data Module: a DBGrid bound to DataModule1.CustomersSource shows the Harbor Foods customers (the 102 rows read are on the status bar), and the Structure view has a Uses node with DataModule1](../images/use-data-module-form.png)

The form lists its modules in a `Uses` property, so they show in the
Structure view under a **Uses** node, in the Object Inspector (`Uses`) and in
the `.rfm`:

```
object Form1: Form
  Uses.Strings = (
    'DataModule1'
  )
  object Grid: DBGrid
    DataSource = DataModule1.CustomersSource
  end
end
```

A form saved before this (references but no list) gets its list when it
opens, and saving adds any module a reference names, so the list is always
complete. The program ignores `Uses`: the references name the modules, and
the project file creates the data modules before the forms. The program's
`Cargo.toml` gets the database engines of every module in the project
(`db-sqlite`, ...), also when only the module has the connection.

What the IDE keeps in step:

- **Unticking** a module that a control still refers to keeps it and tells
  you which properties (`Grid.DataSource`) to clear first; an unreferenced one
  is removed from `Uses`.
- **Renaming** a data module or one of its components (Object Inspector,
  Structure view, `rename`) is followed in the other forms of the project
  (their `.rfm` references and `Uses` lists) when you save the module.
- **Deleting** a data module (Projects tree, Project > Remove from Project)
  first lists the forms that use it.
- A form whose module is not in the project says so in Messages (`[uses] Form1
  uses the data module DataModule1, which is not in the project...`), shows it in
  the Structure view as `DataModule1 (missing from the project)`, and its data
  source references stay unresolved. Double-click **Uses** in the Structure
  view (or File > Use Data Module...): untick the module to **remove** it, or
  **Locate...** to add its file to the project.

## In your program

Projects get only the engines their forms use: Final Forge turns on the
matching Cargo features (`db-sqlite`, `db-csv`,
`db-parquet`, `db-postgres`, `db-mysql`, `db-odbc`) in the project's
`Cargo.toml`, and the engine is linked into your program (no separate
DLL). SQLite needs a C compiler to build. The server
clients are pure Rust: `db-postgres` (rust-postgres; about 1.3 MB in a
release program) and `db-mysql` (the `mysql` crate; about 2.4 MB);
`db-odbc` (about 0.35 MB) links the system's ODBC driver manager
(odbc32 on Windows, unixODBC's `libodbc` on Linux, which must be
installed to build). `SslMode = smRequire` needs `db-postgres-tls` /
`db-mysql-tls` (the platform's TLS: SChannel on Windows, OpenSSL on
Linux); without them connections are unencrypted, fine on localhost and
trusted networks.

### Only the classes of the engines you use

Each engine's component classes come with the engine's feature: a program
with `db-sqlite` alone carries `SQLiteConnection`, `SQLiteTable` and
`SQLiteQuery`, and none of the PostgreSQL, MySQL, ODBC, CSV or
Parquet classes (their connection, table and query code, and the generated
write-back code for the servers). `db` alone carries the data controls and
`MemDataSet`, with no engine class. Loading an `.rfm` that names a class
whose feature is off does not crash: it fails with the feature to turn on,
for example `class 'PostgreSQLTable' is not registered (it needs the
`db-postgres` feature of ccl: add it to the program's Cargo.toml)`. Final
Forge adds the features a form's classes need, so this only matters when
you edit `Cargo.toml` by hand.

`db-classes` registers every engine's classes whether or not the engines
are built. It is for tools that design programs: Final Forge uses it (its
engines come from the data package), and so does the documentation
generator. A program does not turn it on, because it would carry every
class's code.

`examples/size-baseline` has a `dbclasses` program that checks the classes
against the features and shows the saving by size:
`cargo build --release --bin dbclasses --features db-sqlite`, then with
`db-sqlite,db-postgres`, and so on.
