//! The Data Diagram's model: a data module's tables as an entity
//! relationship diagram, built on the UML diagrams' scene, layout, view
//! and export ([`super::uml`]) and drawn by [`super::uml::erd_paint`].
//!
//! * Boxes: the module's table datasets (the table's name, the dataset's
//!   name smaller, its palette glyph; a view's header in its own color)
//!   and its queries.  Rows: the columns in the database's order, each
//!   with its keys, its type and whether it may be null, anchored by name
//!   (a row's port is its column).  The columns come from what the
//!   database looked like when it was last read ([`ErdFile::schema`]),
//!   else from the dataset's persistent fields (the primary key from
//!   `pfInKey`).  What the dataset has but the database no longer has is
//!   drawn in red, a table gone from it too; lookup and calculated fields
//!   are dimmed italics.  A query's rows are its fields (typed from the
//!   tables it reads).
//! * Lines: the foreign keys between tables that both have a box, from
//!   the referencing column (the many side) to the referenced one (the
//!   one side), a composite key's other columns lit with it; a table
//!   referring to itself loops at its side.  Without a snapshot the
//!   master-detail links and lookup fields stand in.  A query's dashed
//!   lines go to the tables its SQL reads.  A line's key names the
//!   relationship: `OrderItemsTable.order_id->OrdersTable`.
//! * Layout: the layered layout on its side (masters left, details
//!   right); boxes the user moved keep their place ([`ErdFile::positions`]).
//!
//! Design-time only; nothing here connects to the database.

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::db::schema::{self, Schema, TableInfo, TableKind};
use ccl::graphics::TextMetrics;
use ccl::reflect::Value;
use ccl::types::{Point, Size};

use super::DesignSurface;
use super::dbmodule::{self as dm, ErdFile};
use super::fields_editor::{self as fe, Kind};
use super::uml::diagram::DiagramKind;
use super::uml::erd_paint;
use super::uml::layout::{self, LEdge, LNode, LayoutOptions};
use super::uml::scene::{ColumnMarks, Edge, EdgeKind, Node, NodeKind, Row, Scene};

/// The gaps of the diagram's layout.
pub const LAYER_GAP: i32 = 120;
pub const NODE_GAP: i32 = 36;

fn name_of(app: &App, id: ComponentId) -> String {
    app.get_dyn(id)
        .map(|c| c.name().to_string())
        .unwrap_or_default()
}

fn ref_prop(app: &App, id: ComponentId, p: &str) -> Option<ComponentId> {
    app.get_dyn(id)?.get_prop(p)?.as_ref().flatten()
}

/// A column's declared type as the diagram shows it: lower case, the
/// long SQL spellings shortened (`CHARACTER VARYING(60)` reads
/// `varchar(60)`, `timestamp without time zone` `timestamp`).
pub fn short_type(decl: &str) -> String {
    let mut t = decl
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    for (long, short) in [
        ("character varying", "varchar"),
        ("timestamp without time zone", "timestamp"),
        ("timestamp with time zone", "timestamptz"),
        ("time without time zone", "time"),
        ("double precision", "double"),
        ("unsigned big int", "bigint"),
    ] {
        if let Some(rest) = t.strip_prefix(long) {
            t = format!("{short}{rest}");
        }
    }
    t.replace(", ", ",")
}

/// A persistent field as the diagram needs it.
struct FieldInfo {
    name: String,
    /// `fkData`, `fkLookup`, `fkCalculated`.
    origin: String,
    in_key: bool,
    data_type: String,
    lookup_data_set: String,
    key_fields: String,
    lookup_key_fields: String,
}

fn fields_of(app: &App, ds: ComponentId) -> Vec<FieldInfo> {
    fe::items(app, ds, Kind::Fields)
        .iter()
        .map(|i| FieldInfo {
            name: fe::text(i, "FieldName"),
            origin: fe::origin(i),
            in_key: fe::text(i, "ProviderFlags").contains("pfInKey"),
            data_type: fe::text(i, "DataType"),
            lookup_data_set: fe::text(i, "LookupDataSet"),
            key_fields: fe::text(i, "KeyFields"),
            lookup_key_fields: fe::text(i, "LookupKeyFields"),
        })
        .filter(|f| !f.name.is_empty())
        .collect()
}

/// `ftInteger` -> `integer` (a calculated or lookup field's type).
fn field_type_text(ft: &str) -> String {
    match ft.strip_prefix("ft").unwrap_or(ft) {
        "" | "Unknown" => String::new(),
        "String" | "WideString" => "text".into(),
        "Largeint" => "bigint".into(),
        "AutoInc" => "integer".into(),
        t => t.to_ascii_lowercase(),
    }
}

fn split_names(s: &str) -> Vec<String> {
    s.split(';')
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

/// What a box stands for.
struct BoxOf {
    id: ComponentId,
    /// The table name the dataset reads (empty for a query).
    table_name: String,
    /// The table as the snapshot has it.
    table: Option<TableInfo>,
}

fn column_row(name: &str, detail: Option<String>, marks: ColumnMarks) -> Row {
    let mut r = Row::plain(name);
    r.port = Some(name.to_string());
    r.detail = detail.filter(|d| !d.is_empty());
    r.column = Some(marks);
    r
}

fn note_row(text: &str) -> Row {
    let mut r = Row::plain(text);
    r.dim = true;
    r.italic = true;
    r
}

/// A lookup or calculated field's row: dimmed italics.
fn virtual_row(f: &FieldInfo) -> Row {
    let what = if f.origin == "fkLookup" {
        "lookup"
    } else {
        "calculated"
    };
    let ty = field_type_text(&f.data_type);
    let mut r = column_row(
        &f.name,
        Some(if ty.is_empty() {
            what.to_string()
        } else {
            format!("{what} {ty}")
        }),
        ColumnMarks::default(),
    );
    r.dim = true;
    r.italic = true;
    r
}

/// The columns a table dataset's derived links use on its side (master
/// fields of its master link, key fields of its lookups): its foreign key
/// columns when nothing better is known.
fn derived_fk_columns(app: &App, ds: ComponentId, fields: &[FieldInfo]) -> Vec<String> {
    let mut out: Vec<String> = dm::master_filter(app, ds)
        .0
        .into_iter()
        .map(|(d, _)| d)
        .collect();
    for f in fields.iter().filter(|f| f.origin == "fkLookup") {
        out.extend(split_names(&f.key_fields));
    }
    out
}

/// The rows of a table dataset's box.
fn table_rows(app: &App, b: &BoxOf, fields: &[FieldInfo], snapshot: bool) -> Vec<Row> {
    let mut rows = Vec::new();
    let data: Vec<&FieldInfo> = fields.iter().filter(|f| f.origin == "fkData").collect();
    let has = |name: &str| data.iter().any(|f| f.name.eq_ignore_ascii_case(name));
    match &b.table {
        Some(t) => {
            for c in &t.columns {
                let pk = t
                    .primary_key
                    .iter()
                    .any(|k| k.eq_ignore_ascii_case(&c.name));
                let fk = t
                    .foreign_keys
                    .iter()
                    .any(|f| f.columns.iter().any(|k| k.eq_ignore_ascii_case(&c.name)));
                let mut r = column_row(
                    &c.name,
                    Some(short_type(&c.data_type)),
                    ColumnMarks {
                        pk,
                        fk,
                        nullable: c.nullable && !pk,
                        missing: false,
                    },
                );
                // A column the dataset's persistent fields leave out.
                r.dim = !data.is_empty() && !has(&c.name);
                rows.push(r);
            }
            for f in &data {
                if t.column(&f.name).is_none() {
                    rows.push(column_row(
                        &f.name,
                        Some("not in database".into()),
                        ColumnMarks {
                            pk: f.in_key,
                            missing: true,
                            ..Default::default()
                        },
                    ));
                }
            }
        }
        None => {
            let fks = derived_fk_columns(app, b.id, fields);
            for f in &data {
                let fk = fks.iter().any(|k| k.eq_ignore_ascii_case(&f.name));
                rows.push(column_row(
                    &f.name,
                    Some(field_type_text(&f.data_type)),
                    ColumnMarks {
                        pk: f.in_key,
                        fk,
                        nullable: false,
                        missing: false,
                    },
                ));
            }
            if data.is_empty() {
                rows.push(note_row(if snapshot {
                    "(the table is not in the database)"
                } else {
                    "(no fields: Fields Editor to add them)"
                }));
            }
        }
    }
    for f in fields.iter().filter(|f| f.origin != "fkData") {
        rows.push(virtual_row(f));
    }
    rows
}

/// The rows of a query's box: its fields, typed from the tables it reads.
fn query_rows(fields: &[FieldInfo], read: &[&TableInfo]) -> Vec<Row> {
    let mut rows = Vec::new();
    for f in fields {
        if f.origin != "fkData" {
            rows.push(virtual_row(f));
            continue;
        }
        let col = read.iter().find_map(|t| t.column(&f.name));
        rows.push(column_row(
            &f.name,
            col.map(|c| short_type(&c.data_type))
                .or_else(|| Some(field_type_text(&f.data_type))),
            ColumnMarks {
                nullable: col.is_some_and(|c| c.nullable),
                ..Default::default()
            },
        ));
    }
    if rows.is_empty() {
        rows.push(note_row("(fields not described yet)"));
    }
    rows
}

#[allow(clippy::too_many_arguments)]
fn node(
    key: String,
    kind: NodeKind,
    title: String,
    sub: Option<String>,
    class: String,
    rows: Vec<Row>,
    alert: bool,
    m: &dyn TextMetrics,
) -> Node {
    let mut n = Node {
        key,
        kind,
        title,
        stereotype: Some(class),
        template: None,
        tags: sub,
        compartments: vec![rows],
        group: String::new(),
        at: None,
        pos: Point::new(0, 0),
        size: Size::new(0, 0),
        alert,
        header_h: 0,
        row_h: 0,
        focus: false,
    };
    erd_paint::measure(&mut n, m);
    n
}

/// The key of a relationship's line: `Detail.col1,col2->Master`.
pub fn relationship_key(detail: &str, columns: &[String], master: &str) -> String {
    format!("{detail}.{}->{master}", columns.join(","))
}

/// [`relationship_key`] read back: the detail's box, its columns, the
/// master's box (`None`: not a relationship's key, e.g. a query's line).
pub fn parse_relationship_key(key: &str) -> Option<(String, Vec<String>, String)> {
    let (left, master) = key.split_once("->")?;
    let (detail, cols) = left.split_once('.')?;
    let cols: Vec<String> = cols
        .split(',')
        .map(str::to_string)
        .filter(|c| !c.is_empty())
        .collect();
    (!cols.is_empty()).then(|| (detail.to_string(), cols, master.to_string()))
}

/// The scene of data module `root`'s tables, views and queries, laid out
/// (and placed where `file` remembers).
pub fn erd_scene(app: &App, root: ComponentId, file: &ErdFile, m: &dyn TextMetrics) -> Scene {
    let schema: Option<Schema> = file.schema.as_ref().map(|s| s.schema());
    let snapshot = schema.is_some();
    let mut boxes: Vec<BoxOf> = Vec::new();
    let mut nodes: Vec<Node> = Vec::new();
    let mut fields: Vec<Vec<FieldInfo>> = Vec::new();
    for (id, table_name) in dm::table_data_sets(app, root) {
        let table = schema
            .as_ref()
            .and_then(|s| dm::table_of(s, &table_name))
            .cloned();
        let b = BoxOf {
            id,
            table_name,
            table,
        };
        let fs = fields_of(app, id);
        let rows = table_rows(app, &b, &fs, snapshot);
        let name = name_of(app, id);
        let view = b
            .table
            .as_ref()
            .map_or(name.ends_with("View"), |t| t.kind == TableKind::View);
        let (_, bare) = schema::split_table_name(&b.table_name);
        let class = app
            .get_dyn(id)
            .map(|c| c.class_name().to_string())
            .unwrap_or_default();
        let gone = snapshot && b.table.is_none();
        nodes.push(node(
            name.clone(),
            if view {
                NodeKind::View
            } else {
                NodeKind::Table
            },
            bare,
            Some(name),
            class,
            rows,
            gone,
            m,
        ));
        boxes.push(b);
        fields.push(fs);
    }
    let tables = boxes.len();
    // The box of a table (by the snapshot's table, or by name).
    let box_of_table = |t: &TableInfo| boxes.iter().position(|b| dm::same_table(&b.table_name, t));
    let box_of_name = |name: &str| {
        let (_, bare) = schema::split_table_name(name);
        boxes[..tables].iter().position(|b| {
            let (_, n) = schema::split_table_name(&b.table_name);
            n.eq_ignore_ascii_case(&bare)
        })
    };
    let mut query_reads: Vec<(usize, Vec<usize>)> = Vec::new();
    for q in dm::query_data_sets(app, root) {
        let name = name_of(app, q);
        let sql = app
            .get_dyn(q)
            .and_then(|c| c.get_prop("SQL"))
            .map(|v| match v {
                Value::List(l) => l.join("\n"),
                v => v.to_text(),
            });
        let read: Vec<usize> = dm::referenced_tables(&sql.unwrap_or_default())
            .iter()
            .filter_map(|t| box_of_name(t))
            .collect();
        let read_tables: Vec<&TableInfo> = read
            .iter()
            .filter_map(|&i| boxes[i].table.as_ref())
            .collect();
        let fs = fields_of(app, q);
        let rows = query_rows(&fs, &read_tables);
        let class = app
            .get_dyn(q)
            .map(|c| c.class_name().to_string())
            .unwrap_or_default();
        query_reads.push((nodes.len(), read));
        nodes.push(node(
            name,
            NodeKind::Query,
            name_of(app, q),
            None,
            class,
            rows,
            false,
            m,
        ));
        fields.push(fs);
    }
    let mut edges: Vec<Edge> = Vec::new();
    let rows_of = |n: &Node, cols: &[String]| -> Vec<(usize, usize)> {
        cols.iter().filter_map(|c| n.port_row(c)).collect()
    };
    let add = |edges: &mut Vec<Edge>,
               nodes: &[Node],
               from: usize,
               cols: &[String],
               to: usize,
               ref_cols: &[String],
               optional: bool| {
        let key = relationship_key(&nodes[from].key, cols, &nodes[to].key);
        if edges.iter().any(|e| e.key.as_deref() == Some(key.as_str())) {
            return;
        }
        let mut e = Edge::new(from, to, EdgeKind::ForeignKey);
        e.from_rows = rows_of(&nodes[from], cols);
        e.to_rows = rows_of(&nodes[to], ref_cols);
        e.from_row = e.from_rows.first().copied();
        e.to_row = e.to_rows.first().copied();
        e.multiplicity = Some(if optional { "0..1" } else { "1" }.into());
        e.key = Some(key);
        edges.push(e);
    };
    // Foreign keys of the snapshot.
    if let Some(s) = &schema {
        for (i, b) in boxes.iter().enumerate() {
            let Some(t) = &b.table else { continue };
            for fk in &t.foreign_keys {
                let Some(mt) = dm::referenced(s, fk) else {
                    continue;
                };
                let Some(j) = box_of_table(mt) else { continue };
                let ref_cols = if fk.ref_columns.is_empty() {
                    mt.primary_key.clone()
                } else {
                    fk.ref_columns.clone()
                };
                let optional = fk
                    .columns
                    .iter()
                    .any(|c| t.column(c).is_some_and(|c| c.nullable));
                add(&mut edges, &nodes, i, &fk.columns, j, &ref_cols, optional);
            }
        }
    }
    // Master-detail links and lookup fields, for what the snapshot does not
    // relate.
    let index_of_ds = |id: ComponentId| boxes.iter().position(|b| b.id == id);
    for (i, b) in boxes.iter().enumerate() {
        let mut links: Vec<(usize, Vec<String>, Vec<String>)> = Vec::new();
        let (pairs, src) = dm::master_filter(app, b.id);
        if let Some(j) = src
            .and_then(|s| ref_prop(app, s, "DataSet"))
            .and_then(index_of_ds)
        {
            links.push((
                j,
                pairs.iter().map(|p| p.0.clone()).collect(),
                pairs.iter().map(|p| p.1.clone()).collect(),
            ));
        }
        for f in fields[i].iter().filter(|f| f.origin == "fkLookup") {
            let target = app
                .find_component(root, &f.lookup_data_set)
                .and_then(index_of_ds);
            if let Some(j) = target {
                links.push((
                    j,
                    split_names(&f.key_fields),
                    split_names(&f.lookup_key_fields),
                ));
            }
        }
        for (j, cols, ref_cols) in links {
            if cols.is_empty()
                || edges
                    .iter()
                    .any(|e| e.kind == EdgeKind::ForeignKey && e.from == i && e.to == j)
            {
                continue;
            }
            add(&mut edges, &nodes, i, &cols, j, &ref_cols, false);
        }
    }
    // A query's lines to the tables it reads.
    for (q, read) in &query_reads {
        for &t in read {
            let mut e = Edge::new(*q, t, EdgeKind::Reads);
            e.key = Some(format!("{}->{}", nodes[*q].key, nodes[t].key));
            if !edges.iter().any(|x| x.key == e.key) {
                edges.push(e);
            }
        }
    }
    let mut s = Scene {
        kind: DiagramKind::Erd,
        nodes,
        edges,
        groups: Vec::new(),
        compact: false,
        ..Default::default()
    };
    place(&mut s, file);
    s
}

/// The box (`upper`: left) a line's layout edge puts first: the master of
/// a foreign key, the table a query reads.
fn layout_edges(s: &Scene) -> Vec<LEdge> {
    s.edges
        .iter()
        .filter(|e| e.from != e.to)
        .map(|e| LEdge {
            upper: e.to,
            lower: e.from,
        })
        .collect()
}

/// Positions: the user's where remembered, the layered layout's (on its
/// side: masters left, details and queries right) for the rest, below
/// the ones placed by hand.
fn place(s: &mut Scene, file: &ErdFile) {
    let lnodes: Vec<LNode> = s
        .nodes
        .iter()
        .map(|n| LNode {
            key: n.key.clone(),
            size: n.size,
            group: String::new(),
        })
        .collect();
    let ledges = layout_edges(s);
    let linked: Vec<bool> = (0..s.nodes.len())
        .map(|i| {
            s.edges
                .iter()
                .any(|e| e.from != e.to && (e.from == i || e.to == i))
        })
        .collect();
    let mut auto = layout::layout_with(
        &lnodes,
        &ledges,
        false,
        &LayoutOptions {
            horizontal: true,
            node_gap: NODE_GAP,
            layer_gap: LAYER_GAP,
            aspect: None,
        },
    )
    .pos;
    order_by_rows(s, &mut auto, &linked);
    // Boxes without lines: a row under the rest.
    let bottom = (0..s.nodes.len())
        .filter(|&i| linked[i])
        .map(|i| auto[i].y + s.nodes[i].size.cy)
        .max()
        .map_or(0, |b| b + NODE_GAP * 2);
    let left = (0..s.nodes.len())
        .filter(|&i| linked[i])
        .map(|i| auto[i].x)
        .min()
        .unwrap_or(0);
    let mut x = left;
    for i in 0..s.nodes.len() {
        if !linked[i] {
            auto[i] = Point::new(x, bottom);
            x += s.nodes[i].size.cx + NODE_GAP;
        }
    }
    let stored: Vec<Option<(i32, i32)>> = s
        .nodes
        .iter()
        .map(|n| file.positions.get(&n.key).copied())
        .collect();
    if stored.iter().all(Option::is_none) {
        for (n, p) in s.nodes.iter_mut().zip(&auto) {
            n.pos = *p;
        }
        return;
    }
    // New boxes go below the ones placed by hand, where the layout put
    // them across.
    let bottom = s
        .nodes
        .iter()
        .zip(&stored)
        .filter_map(|(n, p)| p.map(|(_, y)| y + n.size.cy))
        .max()
        .unwrap_or(0)
        + NODE_GAP * 2;
    let top_new = s
        .nodes
        .iter()
        .enumerate()
        .filter(|(i, _)| stored[*i].is_none())
        .map(|(i, _)| auto[i].y)
        .min()
        .unwrap_or(0);
    for (i, n) in s.nodes.iter_mut().enumerate() {
        n.pos = match stored[i] {
            Some((x, y)) => Point::new(x, y),
            None => Point::new(auto[i].x, bottom + auto[i].y - top_new),
        };
    }
}

/// The layout orders boxes by box; lines end at rows.  Column by column
/// (left to right), the boxes are put in the order of the rows their
/// lines reach in the columns before, so the lines fan out without
/// crossing, each box as near as it can be to level with its master's
/// row.
fn order_by_rows(s: &Scene, auto: &mut [Point], linked: &[bool]) {
    let mut xs: Vec<i32> = (0..s.nodes.len())
        .filter(|&i| linked[i])
        .map(|i| auto[i].x)
        .collect();
    xs.sort();
    xs.dedup();
    let row_off = |n: usize, r: Option<(usize, usize)>| {
        r.map_or(s.nodes[n].header_h / 2, |(c, k)| {
            s.nodes[n].row_y(c, k) - s.nodes[n].pos.y
        })
    };
    // Each line as (box here, its row; box at the left, its row).
    let ends = |e: &Edge| {
        [
            (e.from, e.from_row, e.to, e.to_row),
            (e.to, e.to_row, e.from, e.from_row),
        ]
    };
    for x in xs {
        let col: Vec<usize> = (0..s.nodes.len())
            .filter(|&i| linked[i] && auto[i].x == x)
            .collect();
        let wants = |i: usize, auto: &[Point]| -> Vec<f64> {
            s.edges
                .iter()
                .filter(|e| e.from != e.to)
                .flat_map(ends)
                .filter(|(a, _, b, _)| *a == i && auto[*b].x < x)
                .map(|(a, ar, b, br)| (auto[b].y + row_off(b, br)) as f64 - row_off(a, ar) as f64)
                .collect()
        };
        if !col.iter().any(|&i| !wants(i, auto).is_empty()) {
            continue;
        }
        let mut keyed: Vec<(f64, usize)> = col
            .iter()
            .map(|&i| {
                let w = wants(i, auto);
                (
                    if w.is_empty() {
                        auto[i].y as f64
                    } else {
                        w.iter().sum::<f64>() / w.len() as f64
                    },
                    i,
                )
            })
            .collect();
        keyed.sort_by(|a, b| {
            a.0.partial_cmp(&b.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.1.cmp(&b.1))
        });
        let mut y = col
            .iter()
            .map(|&i| auto[i].y)
            .min()
            .unwrap_or(0)
            .min(keyed.first().map_or(0, |k| k.0 as i32));
        for (want, i) in keyed {
            let top = y.max(want.round() as i32);
            auto[i].y = top;
            y = top + s.nodes[i].size.cy + NODE_GAP;
        }
    }
    // Back to the top: the diagram starts at 0.
    let top = (0..s.nodes.len())
        .filter(|&i| linked[i])
        .map(|i| auto[i].y)
        .min()
        .unwrap_or(0);
    for (i, p) in auto.iter_mut().enumerate() {
        if linked[i] {
            p.y -= top;
        }
    }
}

/// The dataset (or query) a box stands for.
pub fn data_set(app: &App, root: ComponentId, key: &str) -> Option<ComponentId> {
    app.find_component(root, key)
        .filter(|id| app.get_dyn(*id).is_some_and(|c| c.as_data_set().is_some()))
}

/// "New Query from Table" on box `key` as one undo step of surface `s`:
/// the query of every column of its table; the new query.
pub fn new_query_from_table(
    app: &mut App,
    s: &mut DesignSurface,
    file: &ErdFile,
    key: &str,
) -> Result<ComponentId, String> {
    let root = s.root();
    let schema = file
        .schema
        .as_ref()
        .map(|x| x.schema())
        .ok_or("The database has not been read yet: Refresh from Database first.")?;
    let ds = data_set(app, root, key).ok_or_else(|| format!("{key} is not a dataset"))?;
    one_step(app, s, |app| dm::query_from_table(app, root, &schema, ds))
}

/// "New Query from Relationship" on line `key` (a relationship's, see
/// [`relationship_key`]) as one undo step of surface `s`: the `JOIN` of
/// the detail's table with the master's; the new query.
pub fn new_query_from_relationship(
    app: &mut App,
    s: &mut DesignSurface,
    file: &ErdFile,
    key: &str,
) -> Result<ComponentId, String> {
    let root = s.root();
    let (detail, cols, _) = parse_relationship_key(key).ok_or("not a relationship")?;
    let schema = file
        .schema
        .as_ref()
        .map(|x| x.schema())
        .ok_or("The database has not been read yet: Refresh from Database first.")?;
    let ds = data_set(app, root, &detail).ok_or_else(|| format!("{detail} is not a dataset"))?;
    one_step(app, s, |app| {
        dm::query_from_relationship(app, root, &schema, ds, &cols)
    })
}

/// The script that drops the foreign key a relationship line stands for (`key`), for review:
/// `(connection definition name, script text)`.  Nothing is run.
pub fn drop_foreign_key_script(
    app: &App,
    root: ComponentId,
    file: &ErdFile,
    key: &str,
) -> Result<(String, String), String> {
    use crate::sqltools::{ddl, dialect::Dialect};
    let (detail, cols, master) = parse_relationship_key(key).ok_or("not a relationship")?;
    let schema = file
        .schema
        .as_ref()
        .map(|x| x.schema())
        .ok_or("The database has not been read yet: Refresh from Database first.")?;
    let sets = dm::table_data_sets(app, root);
    let table_of = |ds: &str| {
        sets.iter()
            .find(|(id, _)| name_of(app, *id).eq_ignore_ascii_case(ds))
            .and_then(|(_, t)| dm::table_of(&schema, t))
    };
    let table = table_of(&detail)
        .ok_or_else(|| format!("{detail} is not a table of the database snapshot"))?;
    let master_table = table_of(&master);
    let lower = |v: &[String]| v.iter().map(|c| c.to_lowercase()).collect::<Vec<_>>();
    let fk = table
        .foreign_keys
        .iter()
        .find(|f| {
            lower(&f.columns) == lower(&cols)
                && master_table.is_none_or(|m| m.name.eq_ignore_ascii_case(&f.ref_table))
        })
        .ok_or(
            "That foreign key is no longer in the database snapshot: Refresh from Database first.",
        )?;
    let conn = dm::connections(app, root).into_iter().find_map(|c| {
        let def = app
            .get_dyn(c)?
            .get_prop("ConnectionDefName")
            .map(|v| v.to_text())
            .filter(|n| !n.trim().is_empty())?;
        let engine = dm::ConnectionSpec::of_component(app, c)?.engine;
        Some((def, engine))
    });
    let (def, engine) = conn.ok_or("The module's connection has no name in the Database Explorer, so the script cannot be opened on it.")?;
    let dialect = Dialect::from_engine(engine.engine());
    let change = ddl::Change::DropForeignKey {
        table: table.qualified_name(),
        fk: ddl::ForeignKeyDef {
            name: fk.name.clone(),
            columns: fk.columns.clone(),
            ref_schema: fk.ref_schema.clone(),
            ref_table: fk.ref_table.clone(),
            ref_columns: fk.ref_columns.clone(),
            on_update: fk.on_update.clone(),
            on_delete: fk.on_delete.clone(),
        },
    };
    let script = ddl::script(dialect, &ddl::defs_of(&schema), &[change]);
    let mut text = format!(
        "-- Drop the foreign key {} ({} refers to {}).\n-- Review the script, then run it (Ctrl+Alt+Enter runs one statement, Shift+Ctrl+Alt+Enter the script).\n",
        if fk.name.is_empty() {
            "(unnamed)"
        } else {
            &fk.name
        },
        table.qualified_name(),
        fk.ref_table
    );
    for r in &script.risks {
        text.push_str(&format!("-- {}\n", r.text.replace('\n', " ")));
    }
    text.push_str(&script.text());
    text.push('\n');
    Ok((def, text))
}

/// Deletes datasets `ids` of the module (with the data sources that stand
/// on them) as one undo step of `s`; everything deleted.  An inherited
/// form's components stay (the error says so).
pub fn delete_data_sets(
    app: &mut App,
    s: &mut DesignSurface,
    ids: &[ComponentId],
) -> Result<Vec<ComponentId>, String> {
    let root = s.root();
    let mut all: Vec<ComponentId> = ids.to_vec();
    for c in app.registry.owned_by(root) {
        let on_deleted = app.get_dyn(c).is_some_and(|x| {
            x.class_name() == "DataSource"
                && matches!(x.get_prop("DataSet"), Some(Value::Ref(Some(d))) if ids.contains(&d))
        });
        if on_deleted && !all.contains(&c) {
            all.push(c);
        }
    }
    s.select(app, all.clone());
    s.delete_selection(app);
    match s.designer.last_error.clone() {
        Some(e) => Err(e),
        None => Ok(all),
    }
}

/// Duplicates datasets `ids` (with their data sources) as one undo step of
/// `s`; the new ones.
pub fn duplicate_data_sets(
    app: &mut App,
    s: &mut DesignSurface,
    ids: &[ComponentId],
) -> Result<Vec<ComponentId>, String> {
    let root = s.root();
    let mut all: Vec<ComponentId> = ids.to_vec();
    for c in app.registry.owned_by(root) {
        let on_chosen = app.get_dyn(c).is_some_and(|x| {
            x.class_name() == "DataSource"
                && matches!(x.get_prop("DataSet"), Some(Value::Ref(Some(d))) if ids.contains(&d))
        });
        if on_chosen && !all.contains(&c) {
            all.push(c);
        }
    }
    s.select(app, all);
    let text = s.copy_selection(app).ok_or("nothing to duplicate")?;
    s.paste(app, &text)
}

/// `make` as one undo step of `s` (nothing changes when it fails).
fn one_step(
    app: &mut App,
    s: &mut DesignSurface,
    make: impl FnOnce(&mut App) -> Result<(ComponentId, ComponentId), String>,
) -> Result<ComponentId, String> {
    s.checkpoint(app);
    match make(app) {
        Ok((q, _src)) => {
            s.after_change(app);
            Ok(q)
        }
        Err(e) => {
            if let Some(before) = s.drop_checkpoint() {
                let _ = s.restore(app, &before);
            }
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_read_short_and_keys_round_trip() {
        assert_eq!(short_type("CHARACTER VARYING(60)"), "varchar(60)");
        assert_eq!(short_type("timestamp without time zone"), "timestamp");
        assert_eq!(short_type("NUMERIC(10, 2)"), "numeric(10,2)");
        assert_eq!(short_type("INTEGER"), "integer");
        let k = relationship_key("OrderItemsTable", &["order_id".into()], "OrdersTable");
        assert_eq!(k, "OrderItemsTable.order_id->OrdersTable");
        assert_eq!(
            parse_relationship_key(&k),
            Some((
                "OrderItemsTable".into(),
                vec!["order_id".into()],
                "OrdersTable".into()
            ))
        );
        assert_eq!(parse_relationship_key("A.x,y->B").unwrap().1, ["x", "y"]);
        assert_eq!(
            parse_relationship_key("OrderTotalsQuery->OrdersTable"),
            None
        );
    }
}
