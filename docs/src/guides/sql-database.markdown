# Databases in the IDE

Final Forge has a set of database tools of its own, none of which needs a
JDBC driver and none of which becomes part of a program you build: the
**Database Explorer**, the **SQL editor**, the **Query Editor**, the
**table designer** and **schema compare**, the **data viewer** and the
**diagrams**. They work on SQLite, PostgreSQL, MySQL/MariaDB and
(through ODBC) other databases. This chapter is the map; the details of each
tool are in [Data access](data-access.markdown), at the sections named below.

Press <kbd>F1</kbd> in the Database Explorer or the SQL page to open this
chapter.

## Try it on Harbor Foods

Nothing to connect to? Use the sample database, a small food wholesaler,
and play the **Help > Sample Database Walkthrough** tour (see
[Your first run](first-run.markdown)):

1. **Add it.** *Database: Add Sample Database (Harbor Foods)...* (command
   palette) makes `harborfoods.db` in your data folder (13 tables, foreign
   keys, composite keys, check constraints, indexes, three views, four
   triggers, 250 orders) and adds a connection called **Harbor Foods** to the
   Database Explorer. The connection stores a *rule* for the file
   (`$(AppData)/Final Forge/Samples/harborfoods.db`), not a path of this
   computer. *Database: Reset Sample Database* makes it again.
2. **Browse it.** Open the **Database Explorer** (*View > Tool Windows*).
   Expand Harbor Foods: tables list their columns with keys marked, views are
   with them. The filter box takes text or the wildcards `*` and `?`.
   <kbd>F4</kbd> shows a table's properties (columns, constraints,
   indexes, foreign keys, the tables that *reference* it, triggers, DDL).
3. **Draw it.** Right-click Harbor Foods and choose *Show Data Diagram*: every
   table and the foreign keys between them. `order_details` has a
   two-column key and `employees` points at itself (`reports_to`).
4. **Ask it in SQL.** *File > New SQL Script*, choose the connection in the
   SQL page, type
   `SELECT country, COUNT(*) FROM customers GROUP BY country;` and press
   *Run* (<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Enter</kbd> runs the
   statement at the caret). Each result set gets a tab.
5. **Ask it by drawing.** *Tools > Database > Query Editor*: drop
   `orders` and `customers` on the canvas (the join is drawn from the
   foreign key), tick the columns, choose *Group By* and *Sum*. The SQL is
   shown next to it, editable.
6. **Bind it to a form.** Right-click Harbor Foods and choose *Create Data
   Module*: a connection, a table and a data source for every table, with
   lookups for the foreign keys and master-detail links between orders and
   their lines. In a new application, drag the `customers` table onto the
   form: a grid bound to it. Drag single columns for labeled bound
   controls.
7. **Watch the triggers.**
   `UPDATE products SET unit_price = unit_price + 1 WHERE product_id = 1;`
   writes a row to `product_price_history`; changing a line of
   `order_details` keeps `orders.order_total` right.

*Database: Show Sample Database Script...* writes the same database for
PostgreSQL or MySQL; Final Forge never runs it for you.

## The Database Explorer

Connections and what is in their databases. A connection can be in a
folder, be *Development*, *Test* or *Production* (the tree shows the type
and a color), be *read-only*, ask for confirmation, start with manual
commit, run *init SQL* when the SQL editor connects, and go through an **SSH
tunnel** (the IDE starts the operating system's own `ssh -N -L`, ending it
with the IDE; the key or the agent logs in, it never asks for a password).
Definitions can be duplicated, exported to a `connections.toml` (no
passwords: a definition names the environment variable that holds one),
imported, and imported from DBeaver's `data-sources.json`.

Every node has an icon for its kind (connection, tables, views, indexes,
routines...), and a column shows a glyph for its data type and a mark for its
role (primary key, foreign key, unique, indexed, not null); see
[Icons](ide-tour.markdown#icons).

Right-click an object for *Generate SQL* (SELECT, INSERT, UPDATE, DELETE,
upsert, DDL, DROP), *Copy*, *Compare Tables*, *Rename*, *Duplicate*, *Drop*,
*Truncate* (each shows its script and its risks first and runs only after
*Apply*), *Find in Database*, *Search Data*, *Server Information* and
*Maintenance*. See *The Database Explorer as a navigator* in
[Data access](data-access.markdown).

## The data viewer

Double-click a table: its rows open in a tab, 200 to a page, with sorting
and filtering done by the database (`ORDER BY`, `WHERE`), following foreign
keys, a value viewer, editing in the grid with pending changes that
*Apply* writes as one unit, manual commit, and copying as CSV, TSV, JSON,
XML, HTML, Markdown or `INSERT`s. Export, import and transfer wizards are
on the same menu. See *Working with the data* in
[Data access](data-access.markdown).

## The SQL editor

`.sql` scripts are editor tabs with a **SQL** page in the bottom pane: the
connection, *Run* (statement or selection), *Run Script* with *Cancel*
between statements, *Commit* and *Rollback* in manual mode, *Explain*,
placeholders asked for, one result tab per result set with pages, sort and
filter in the grid, export to CSV, JSON, Markdown, SQL and Excel
(`.xlsx`), a query history and named snippets. Statements run on a thread of
their own, so a slow query does not freeze the window, and *Cancel* stops
it (SQLite, PostgreSQL, MySQL; not ODBC).

The editor understands SQL: completion of tables, columns by alias, join
conditions from foreign keys and dialect functions; inspections with quick
fixes (unknown or ambiguous names, a join without `ON`, `UPDATE` or
`DELETE` without `WHERE`, `= NULL`, a cross product, an unused CTE);
rename, find usages and go to definition for tables, columns, aliases and
CTEs; and a formatter that keeps comments. See *SQL editor* in
[Data access](data-access.markdown).

## The Query Editor

Tables on a canvas joined by their foreign keys, a grid for fields, sort,
totals, `Group by` and criteria rows (`AND` within a column, `OR` between
columns), `HAVING`, and the SQL in the connection's dialect, which you can
edit and which is read back into the canvas when the designer can draw it
(`WITH`, derived tables, `EXISTS`, `UNION`...). Run it (on its own thread,
with *Cancel*), open it in the SQL editor, or save it as a `.qbe` file
(the connection's name and no path, no password). See *Building queries
visually* in [Data access](data-access.markdown).

## Designing tables, comparing schemas, diagrams

The **table designer** edits columns, keys, indexes, foreign keys, checks and
triggers and shows the DDL; *Apply* shows the migration script and what
protects you. **Compare Schemas** produces the script that turns one
database into another. The **schema diagram** and the form designer's
**Data Diagram** draw the entities and relationships (export as SVG or PNG).
*Create Script of the Database* and *Copy Table to Another Connection*
move structure and rows. See *Designing tables and comparing schemas* in
[Data access](data-access.markdown).

## Bindings

Data components on a form are bound to datasets through a data module; the
binding designer and the binding manager wire controls to fields,
validations and commands without code. See [Data binding, validation and
commands](binding-validation-commands.markdown) and
[Data access](data-access.markdown).

## Newer database features

> Placeholder for the newer database features (modeling, plans, test data
> generation): they are documented here as they are finished. Until then
> look for their commands in the command palette (Search Everywhere, <kbd>Ctrl</kbd>+<kbd>Q</kbd>) by typing
> *Database*.
