//! What a diagram draws: boxes (types, modules, functions) with their
//! compartments of rows, and the edges between them, built from the code
//! model and the diagram file, sized with real text metrics and placed by
//! the user or by [`super::layout`].  The view paints a scene; the SVG and
//! PNG exports draw the same one.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ccl::graphics::TextMetrics;
use ccl::types::{Font, FontStyle, Point, Rect, Size};

use super::diagram::{DiagramDoc, DiagramKind};
use super::layout::{self, LEdge, LNode};
use crate::model::{MemberKind, Model, Pos, RelKind, TypeKind};

/// What a box stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Type(TypeKind),
    Module,
    /// A crate's root module.
    Crate,
    Function,
    /// A dataset or a data source (rows: its fields).
    Data,
    /// A binding source (rows: its items' properties).
    Source,
    /// A component of a form (rows: its bindable properties).
    Component,
    /// A database table's dataset (rows: its columns; the Data Diagram).
    Table,
    /// A database view's dataset.
    View,
    /// A query (rows: its result columns).
    Query,
}

/// One end of a link (diagram coordinates), and whether it leaves the box on the right.
pub type LinkEnd = (f64, f64, bool);

/// A code element a row or box leads to.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeRef {
    pub file: PathBuf,
    pub pos: Pos,
}

/// A member a row shows.
#[derive(Clone, Debug, PartialEq)]
pub struct MemberRef {
    pub kind: MemberKind,
    pub name: String,
    pub at: CodeRef,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub text: String,
    /// The UML visibility mark (`+`, `~`, `-`).
    pub mark: Option<char>,
    pub member: Option<MemberRef>,
    /// Abstract (a trait's required method).
    pub italic: bool,
    /// Static (no `self`).
    pub underline: bool,
    pub dim: bool,
    /// What a line can start or end at (a field, a property); rows with a
    /// port take part in [`Edge::from_row`] and the view's row dragging.
    pub port: Option<String>,
    /// A note drawn at the right, dimmed (a column's type).
    pub detail: Option<String>,
    /// A database column's keys and state (the Data Diagram's rows).
    pub column: Option<ColumnMarks>,
}

/// What a row of the Data Diagram says about its column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColumnMarks {
    /// Part of the primary key.
    pub pk: bool,
    /// Part of a foreign key.
    pub fk: bool,
    pub nullable: bool,
    /// The dataset has it but the database (as last read) does not.
    pub missing: bool,
}

impl Row {
    pub fn plain(text: impl Into<String>) -> Self {
        Row {
            text: text.into(),
            mark: None,
            member: None,
            italic: false,
            underline: false,
            dim: false,
            port: None,
            detail: None,
            column: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// The element's id (type id, module path, function key).
    pub key: String,
    pub kind: NodeKind,
    pub title: String,
    pub stereotype: Option<String>,
    /// Generic parameters, in the corner box.
    pub template: Option<String>,
    /// A line under the title (derives, implemented std traits, a path).
    pub tags: Option<String>,
    pub compartments: Vec<Vec<Row>>,
    pub group: String,
    pub at: Option<CodeRef>,
    /// Top-left corner and size, at zoom 1.
    pub pos: Point,
    pub size: Size,
    /// Part of a dependency cycle (module diagrams).
    pub alert: bool,
    pub header_h: i32,
    pub row_h: i32,
    /// The diagram's starting point (a call hierarchy's function).
    pub focus: bool,
}

impl Node {
    pub fn rect(&self) -> Rect {
        Rect::new(
            self.pos.x,
            self.pos.y,
            self.pos.x + self.size.cx,
            self.pos.y + self.size.cy,
        )
    }

    /// The middle of row `ri` of compartment `ci`, in diagram coordinates.
    pub fn row_y(&self, ci: usize, ri: usize) -> i32 {
        let top = self
            .compartment_boxes()
            .get(ci)
            .map_or(self.header_h, |b| b.0);
        self.pos.y + top + CPAD + ri as i32 * self.row_h + self.row_h / 2
    }

    /// The row whose port is `port` (compared ignoring case).
    pub fn port_row(&self, port: &str) -> Option<(usize, usize)> {
        self.compartments.iter().enumerate().find_map(|(ci, c)| {
            c.iter()
                .position(|r| {
                    r.port
                        .as_deref()
                        .is_some_and(|p| p.eq_ignore_ascii_case(port))
                })
                .map(|ri| (ci, ri))
        })
    }

    /// Each compartment's top (relative to the box) and height.
    pub fn compartment_boxes(&self) -> Vec<(i32, i32)> {
        let mut y = self.header_h;
        self.compartments
            .iter()
            .map(|c| {
                let h = if c.is_empty() {
                    EMPTY_H
                } else {
                    CPAD * 2 + c.len() as i32 * self.row_h
                };
                let r = (y, h);
                y += h;
                r
            })
            .collect()
    }

    /// The row at `p` (diagram coordinates): compartment and row.
    pub fn row_at(&self, p: Point) -> Option<(usize, usize)> {
        let ly = p.y - self.pos.y;
        for (ci, (top, h)) in self.compartment_boxes().into_iter().enumerate() {
            if ly >= top + CPAD && ly < top + h - CPAD {
                let r = ((ly - top - CPAD) / self.row_h.max(1)) as usize;
                if r < self.compartments[ci].len() {
                    return Some((ci, r));
                }
            }
        }
        None
    }
}

/// How an edge is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EdgeKind {
    Composition,
    Aggregation,
    Association,
    Realization,
    Generalization,
    Dependency,
    /// A module uses another.
    Uses,
    /// A function calls another.
    Calls,
    /// Data flows from one row to the other (a one-way binding).
    OneWay,
    /// Both ways (a two-way binding).
    TwoWay,
    /// From the far end back (a binding that writes its source only).
    ToSource,
    /// A list filled from a source (a list binding).
    ListLink,
    /// Several values put together (a template).
    TemplateLink,
    /// A foreign key: from the referencing (many) side's columns to the
    /// referenced (one) side's key (the Data Diagram).
    ForeignKey,
    /// A query reads a table (the Data Diagram).
    Reads,
}

impl EdgeKind {
    pub fn dashed(self) -> bool {
        matches!(
            self,
            EdgeKind::Realization | EdgeKind::Dependency | EdgeKind::Reads
        )
    }
    pub fn name(self) -> &'static str {
        match self {
            EdgeKind::Composition => "composition",
            EdgeKind::Aggregation => "aggregation",
            EdgeKind::Association => "association",
            EdgeKind::Realization => "realization",
            EdgeKind::Generalization => "generalization",
            EdgeKind::Dependency => "dependency",
            EdgeKind::Uses => "uses",
            EdgeKind::Calls => "calls",
            EdgeKind::OneWay => "one-way",
            EdgeKind::TwoWay => "two-way",
            EdgeKind::ToSource => "to-source",
            EdgeKind::ListLink => "list",
            EdgeKind::TemplateLink => "template",
            EdgeKind::ForeignKey => "foreign key",
            EdgeKind::Reads => "reads",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub kind: EdgeKind,
    /// The role (field name) at the far end.
    pub label: Option<String>,
    pub multiplicity: Option<String>,
    /// On a dependency cycle (or a binding that does not work).
    pub alert: bool,
    /// What the edge stands for (a binding's name), for the view's events.
    pub key: Option<String>,
    /// The rows (compartment, row) the ends are anchored at; `None`: the
    /// box itself.
    pub from_row: Option<(usize, usize)>,
    pub to_row: Option<(usize, usize)>,
    /// Every row an end spans (a composite key's columns), lit with the
    /// line; the line itself is anchored at `from_row` / `to_row`.
    pub from_rows: Vec<(usize, usize)>,
    pub to_rows: Vec<(usize, usize)>,
    /// Names of the pins the line ends at (`orders.customer_id`), shown on hover and at readable zoom.
    pub from_pin: Option<String>,
    pub to_pin: Option<String>,
    /// When several relations between the same two boxes are drawn as one
    /// line: the role and multiplicity of each, for the tooltip (and for
    /// tests); empty for a line of one relation.
    pub parts: Vec<(Option<String>, Option<String>)>,
    /// How many imports a module line stands for.
    pub weight: usize,
}

impl Edge {
    pub fn new(from: usize, to: usize, kind: EdgeKind) -> Self {
        Edge {
            from,
            to,
            kind,
            label: None,
            multiplicity: None,
            alert: false,
            key: None,
            from_row: None,
            to_row: None,
            from_rows: Vec::new(),
            to_rows: Vec::new(),
            from_pin: None,
            to_pin: None,
            parts: Vec::new(),
            weight: 1,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub kind: DiagramKind,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// Module (or crate) frames: their titles and members.
    pub groups: Vec<(String, Vec<usize>)>,
    /// The automatic layout was wrapped to the window's shape.
    pub compact: bool,
    /// The routes of the geometry last asked for (EXT-02).
    pub routes_cache: RouteCache,
}

/// The routes of a scene for one geometry: paint and hover share them
/// until a box moves or an edge changes.  Not part of what a scene is: it
/// compares equal and clones empty.
#[derive(Default)]
pub struct RouteCache(std::cell::RefCell<Option<RouteEntry>>);

/// The key and the routes of one cached layout.
type RouteEntry = (u64, std::rc::Rc<Vec<Vec<Point>>>);

impl Clone for RouteCache {
    fn clone(&self) -> Self {
        RouteCache::default()
    }
}

impl PartialEq for RouteCache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for RouteCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RouteCache")
    }
}

/// The base font size of diagram text (points, at zoom 1).
pub const FONT_SIZE: i32 = 9;
pub const PAD: i32 = 8;
pub const CPAD: i32 = 4;
pub const EMPTY_H: i32 = 8;
/// The height of a package's tab.
pub const PACKAGE_TAB: i32 = 10;
pub const MARK_W: i32 = 14;
pub const MIN_W: i32 = 120;
pub const MAX_W: i32 = 440;
/// Rows shown per compartment before "N more".
pub const MAX_ROWS: usize = 16;

pub fn font(size: i32) -> Font {
    Font {
        name: "default".into(),
        size,
        ..Font::default()
    }
}

pub fn bold(size: i32) -> Font {
    font(size).with_style(FontStyle::Bold)
}

pub fn small(size: i32) -> Font {
    font((size - 1).max(5))
}

/// The std derives and traits the "hide noise" filter leaves out.
pub const NOISE: &[&str] = &[
    "Debug",
    "Clone",
    "Copy",
    "PartialEq",
    "Eq",
    "PartialOrd",
    "Ord",
    "Hash",
    "Default",
    "Display",
    "From",
    "Into",
    "TryFrom",
    "TryInto",
    "Drop",
    "Deref",
    "DerefMut",
    "AsRef",
    "AsMut",
    "Borrow",
    "Iterator",
    "IntoIterator",
    "FromStr",
    "Send",
    "Sync",
    "Error",
    "Add",
    "Sub",
    "Mul",
    "Div",
    "Neg",
    "Not",
    "Index",
    "IndexMut",
    "AddAssign",
    "SubAssign",
    "Serialize",
    "Deserialize",
    "FromIterator",
    "Extend",
    "Unpin",
    "Sized",
    "Any",
    "ToString",
    "Write",
    "Read",
];

/// Whether the trait, base class or derive `ty` is noise in `lang`.
fn noisy(lang: &str, ty: &str) -> bool {
    if super::notation::noise_names(lang).is_some() {
        super::notation::is_noise(lang, ty, NOISE)
    } else {
        is_noise(ty)
    }
}

fn is_noise(trait_ty: &str) -> bool {
    let base = crate::model::typeref::base_path(trait_ty);
    let last = base.rsplit("::").next().unwrap_or(&base);
    base.starts_with("std::")
        || base.starts_with("core::")
        || base.starts_with("alloc::")
        || NOISE.contains(&last)
}

/// Sizes a node from its text.
pub fn measure(n: &mut Node, m: &dyn TextMetrics) {
    let f = font(FONT_SIZE);
    let fb = bold(FONT_SIZE);
    let fs = small(FONT_SIZE);
    let lh = m.text_height(&f) + 3;
    let sh = m.text_height(&fs) + 2;
    let mut header = CPAD + 2;
    let mut w = m.text_width(&n.title, &fb) + 2 * PAD;
    if let Some(s) = &n.stereotype {
        header += sh;
        w = w.max(m.text_width(&format!("\u{00AB}{s}\u{00BB}"), &fs) + 2 * PAD);
    }
    header += m.text_height(&fb) + 2;
    if let Some(t) = &n.tags {
        header += sh;
        w = w.max(m.text_width(t, &fs) + 2 * PAD);
    }
    header += CPAD + 2;
    if matches!(n.kind, NodeKind::Module | NodeKind::Crate) {
        // A package's tab sits above its body.
        header += PACKAGE_TAB;
    }
    if let Some(t) = &n.template {
        // The corner box takes room at the right of the title.
        w = w.max(m.text_width(&n.title, &fb) + 2 * PAD + m.text_width(t, &fs) + 16);
    }
    for c in &n.compartments {
        for r in c {
            w = w.max(
                m.text_width(&r.text, &f) + 2 * PAD + if r.mark.is_some() { MARK_W } else { 0 },
            );
        }
    }
    n.header_h = header;
    n.row_h = lh;
    let body: i32 = n
        .compartments
        .iter()
        .map(|c| {
            if c.is_empty() {
                EMPTY_H
            } else {
                CPAD * 2 + c.len() as i32 * lh
            }
        })
        .sum();
    n.size = Size::new(w.clamp(MIN_W, MAX_W), header + body);
}

/// A compartment's rows, with "N more" past the limit.
fn limited(mut rows: Vec<Row>) -> Vec<Row> {
    if rows.len() > MAX_ROWS {
        let more = rows.len() - (MAX_ROWS - 1);
        rows.truncate(MAX_ROWS - 1);
        let mut r = Row::plain(format!("\u{2026} {more} more"));
        r.dim = true;
        rows.push(r);
    }
    rows
}

fn short_ty(t: &str) -> String {
    // Paths shortened to their last segments: `std::rc::Rc<crate::a::B>`
    // reads `Rc<B>`.
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        out.push_str(word.rsplit("::").next().unwrap_or(word));
        word.clear();
    };
    for c in t.chars() {
        if c.is_alphanumeric() || c == '_' || c == ':' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// The class diagram of `doc` over `model`.
pub fn class_scene(model: &Model, doc: &DiagramDoc, m: &dyn TextMetrics) -> Scene {
    let o = &doc.options;
    let lang = doc.lang.as_str();
    let mut nodes: Vec<Node> = Vec::new();
    for id in &doc.elements {
        let Some(t) = model.get(id) else { continue };
        let d = &t.decl;
        let kind = d.kind();
        let mut tags: Vec<String> = Vec::new();
        let derives: Vec<&String> = d
            .derives
            .iter()
            .filter(|x| !o.hide_noise || !noisy(lang, x))
            .collect();
        if !derives.is_empty() {
            tags.push(format!(
                "derive {}",
                derives
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let ext: Vec<String> = t
            .impls
            .iter()
            .filter(|i| i.trait_id.is_none() && (!o.hide_noise || !noisy(lang, &i.trait_ty)))
            .map(|i| short_ty(&i.trait_ty))
            .collect();
        if !ext.is_empty() {
            tags.push(format!("impl {}", ext.join(", ")));
        }
        // Bases outside the project (a framework's, a std typeclass's) are
        // written, not drawn: of classes and of traits, interfaces and
        // typeclasses alike.
        let outside: Vec<String> = d
            .supertraits
            .iter()
            .filter(|s| {
                !s.is_empty()
                    && (s.starts_with("std::")
                        || model
                            .find_by_name(&crate::model::symbols::simple_name(s))
                            .is_empty())
                    && !(o.hide_noise && noisy(lang, s))
            })
            .map(|s| short_ty(s))
            .collect();
        if !outside.is_empty() {
            tags.push(format!("extends {}", outside.join(", ")));
        }
        let at = |pos: Pos, file: &PathBuf| CodeRef {
            file: file.clone(),
            pos,
        };
        let mut compartments: Vec<Vec<Row>> = Vec::new();
        if !doc.collapsed.contains(id) {
            match kind {
                TypeKind::Struct | TypeKind::Union => {
                    if o.show_fields {
                        let rows = d
                            .fields
                            .iter()
                            .filter(|f| !o.public_only || f.vis.is_public())
                            .map(|f| Row {
                                text: typed(lang, &f.name, &f.ty),
                                mark: Some(f.vis.mark()),
                                member: Some(MemberRef {
                                    kind: MemberKind::Field,
                                    name: f.name.clone(),
                                    at: at(f.span.start, &t.file),
                                }),
                                italic: false,
                                underline: false,
                                dim: false,
                                port: None,
                                detail: None,
                                column: None,
                            })
                            .collect();
                        compartments.push(limited(rows));
                    }
                }
                TypeKind::Enum => {
                    let rows = d
                        .variants
                        .iter()
                        .map(|v| {
                            let text = if v.fields.is_empty() {
                                v.name.clone()
                            } else if v.tuple {
                                format!(
                                    "{}({})",
                                    v.name,
                                    v.fields
                                        .iter()
                                        .map(|f| show_ty(lang, &f.ty))
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                )
                            } else {
                                format!(
                                    "{} {{ {} }}",
                                    v.name,
                                    v.fields
                                        .iter()
                                        .map(|f| typed(lang, &f.name, &f.ty))
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                )
                            };
                            Row {
                                text,
                                mark: None,
                                member: Some(MemberRef {
                                    kind: MemberKind::Variant,
                                    name: v.name.clone(),
                                    at: at(v.span.start, &t.file),
                                }),
                                italic: false,
                                underline: false,
                                dim: false,
                                port: None,
                                detail: None,
                                column: None,
                            }
                        })
                        .collect();
                    if o.show_fields {
                        compartments.push(limited(rows));
                    }
                }
                TypeKind::Trait => {
                    if o.show_fields && !d.fields.is_empty() {
                        let rows = d
                            .fields
                            .iter()
                            .filter(|f| !o.public_only || f.vis.is_public())
                            .map(|f| Row {
                                text: typed(lang, &f.name, &f.ty),
                                mark: Some(f.vis.mark()),
                                member: Some(MemberRef {
                                    kind: MemberKind::Field,
                                    name: f.name.clone(),
                                    at: at(f.span.start, &t.file),
                                }),
                                italic: false,
                                underline: false,
                                dim: false,
                                port: None,
                                detail: None,
                                column: None,
                            })
                            .collect();
                        compartments.push(limited(rows));
                    }
                    if o.show_fields && !d.assoc_types.is_empty() {
                        compartments.push(limited(
                            d.assoc_types
                                .iter()
                                .map(|a| Row::plain(format!("type {a}")))
                                .collect(),
                        ));
                    }
                }
                TypeKind::Alias => {}
            }
            if o.show_methods && kind != TypeKind::Alias {
                let mut rows: Vec<Row> = Vec::new();
                for meth in &d.methods {
                    rows.push(Row {
                        text: method_text(lang, meth),
                        mark: None,
                        member: Some(MemberRef {
                            kind: MemberKind::Method,
                            name: meth.name.clone(),
                            at: at(meth.name_span.start, &t.file),
                        }),
                        italic: !meth.has_body || meth.is_abstract,
                        underline: meth.is_static(),
                        dim: false,
                        port: None,
                        detail: None,
                        column: None,
                    });
                }
                for (meth, file) in &t.methods {
                    if o.public_only && !meth.vis.is_public() {
                        continue;
                    }
                    rows.push(Row {
                        text: method_text(lang, meth),
                        mark: Some(meth.vis.mark()),
                        member: Some(MemberRef {
                            kind: MemberKind::Method,
                            name: meth.name.clone(),
                            at: at(meth.name_span.start, file),
                        }),
                        italic: meth.is_abstract,
                        underline: meth.is_static(),
                        dim: false,
                        port: None,
                        detail: None,
                        column: None,
                    });
                }
                compartments.push(limited(rows));
            }
        }
        let title = match (&d.alias_of, kind) {
            (Some(a), TypeKind::Alias) => format!("{} = {}", d.name, show_ty(lang, a)),
            _ => d.name.clone(),
        };
        let mut n = Node {
            key: id.clone(),
            kind: NodeKind::Type(kind),
            title,
            stereotype: Some(d.stereotype().to_string()),
            template: (!d.generics.is_empty()).then(|| {
                d.generics
                    .iter()
                    .map(|g| short_ty(g))
                    .collect::<Vec<_>>()
                    .join(", ")
            }),
            tags: (!tags.is_empty()).then(|| tags.join("  \u{00B7}  ")),
            compartments,
            group: d.module.clone(),
            at: Some(CodeRef {
                file: t.file.clone(),
                pos: d.name_span.start,
            }),
            pos: Point::new(0, 0),
            size: Size::new(0, 0),
            alert: false,
            header_h: 0,
            row_h: 0,
            focus: false,
        };
        measure(&mut n, m);
        nodes.push(n);
    }
    let index: BTreeMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.key.as_str(), i))
        .collect();
    let mut edges = Vec::new();
    for r in &model.relations {
        let (Some(&a), Some(&b)) = (index.get(r.from.as_str()), index.get(r.to.as_str())) else {
            continue;
        };
        let kind = match r.kind {
            RelKind::Composition => EdgeKind::Composition,
            RelKind::Aggregation => EdgeKind::Aggregation,
            RelKind::Association => EdgeKind::Association,
            RelKind::Realization => EdgeKind::Realization,
            RelKind::Generalization => EdgeKind::Generalization,
            RelKind::Dependency if o.show_dependencies => EdgeKind::Dependency,
            RelKind::Dependency => continue,
        };
        edges.push(Edge {
            label: r.role.clone(),
            multiplicity: r.multiplicity.clone(),
            ..Edge::new(a, b, kind)
        });
    }
    let mut s = Scene {
        kind: DiagramKind::Class,
        nodes,
        edges: merge_parallel(edges),
        ..Default::default()
    };
    place(&mut s, doc);
    s
}

/// The role and multiplicity of one relation, for a merged line.
fn part_of(e: &Edge) -> (Option<String>, Option<String>) {
    (
        e.label.clone().filter(|l| !l.is_empty()),
        e.multiplicity.clone().filter(|m| !m.is_empty()),
    )
}

/// Several relations of one kind between the same two boxes (a type with
/// five fields of the same other type) are one line: its label names them
/// when they are few, else counts them, and its tooltip lists each.
fn merge_parallel(edges: Vec<Edge>) -> Vec<Edge> {
    let mut out: Vec<Edge> = Vec::new();
    let mut at: BTreeMap<(usize, usize, EdgeKind), usize> = BTreeMap::new();
    let mut roles: Vec<Vec<String>> = Vec::new();
    for e in edges {
        let key = (e.from, e.to, e.kind);
        match at.get(&key) {
            None => {
                at.insert(key, out.len());
                let part = part_of(&e);
                roles.push(e.label.iter().cloned().collect());
                let mut e = e;
                e.parts = if part.0.is_some() {
                    vec![part]
                } else {
                    Vec::new()
                };
                out.push(e);
            }
            Some(&k) => {
                let part = part_of(&e);
                if part.0.is_some() && !out[k].parts.contains(&part) {
                    out[k].parts.push(part);
                    if let Some(l) = &e.label {
                        roles[k].push(l.clone());
                    }
                }
            }
        }
    }
    for (e, r) in out.iter_mut().zip(roles) {
        if e.parts.len() < 2 {
            e.parts.clear();
            continue;
        }
        let joined = r.join(", ");
        e.label = Some(
            if r.len() == e.parts.len() && joined.chars().count() <= 22 {
                joined
            } else {
                format!("{} relations", e.parts.len())
            },
        );
        e.multiplicity = None;
    }
    out
}

/// A type as the reader of `lang` writes it, paths shortened.
fn show_ty(lang: &str, ty: &str) -> String {
    super::notation::render_type(lang, &short_ty(ty))
}

/// `name: Type`, or just `name` when no type is written (Craw, untyped
/// Python): no dangling colon.
fn typed(lang: &str, name: &str, ty: &str) -> String {
    let t = show_ty(lang, ty);
    if t.trim().is_empty() {
        name.to_string()
    } else {
        format!("{name}: {t}")
    }
}

fn method_text(lang: &str, m: &crate::model::Method) -> String {
    let params: Vec<String> = m
        .params
        .iter()
        .map(|p| typed(lang, &p.name, &p.ty))
        .collect();
    match &m.ret {
        Some(r) => format!("{}({}): {}", m.name, params.join(", "), show_ty(lang, r)),
        None => format!("{}({})", m.name, params.join(", ")),
    }
}

/// A group of mutually dependent modules this small is marked whole.
const SMALL_RING: usize = 6;

/// The module diagram: the chosen modules (or all) and what each uses.
/// A module not drawn counts as its nearest drawn ancestor (a folder box
/// stands for everything below it); modules that import each other, as
/// far as the diagram shows them, are marked red when the option is on.
pub fn module_scene(model: &Model, doc: &DiagramDoc, m: &dyn TextMetrics) -> Scene {
    let lang = doc.lang.as_str();
    let wanted: BTreeSet<&str> = doc.elements.iter().map(String::as_str).collect();
    // The boxes: modules of the model, and folders (a wanted path that is
    // no module but has some below it).
    let mut entries: Vec<(String, Option<&crate::model::ModuleInfo>)> = model
        .modules
        .iter()
        .filter(|mi| wanted.is_empty() || wanted.contains(mi.path.as_str()))
        .map(|mi| (mi.path.clone(), Some(mi)))
        .collect();
    for w in &wanted {
        let prefix = format!("{w}::");
        if model.module(w).is_none() && model.modules.iter().any(|mi| mi.path.starts_with(&prefix))
        {
            entries.push((w.to_string(), None));
        }
    }
    let shown: BTreeSet<&str> = entries.iter().map(|e| e.0.as_str()).collect();
    // The box a module is drawn in: itself, or the nearest drawn ancestor.
    let owner_of = |path: &str| -> Option<&str> {
        let mut p = path;
        loop {
            if let Some(s) = shown.get(p) {
                return Some(*s);
            }
            p = p.rsplit_once("::")?.0;
        }
    };
    let mut members: BTreeMap<&str, Vec<&crate::model::ModuleInfo>> = BTreeMap::new();
    for mi in &model.modules {
        if let Some(o) = owner_of(&mi.path) {
            members.entry(o).or_default().push(mi);
        }
    }
    let paths: Vec<&str> = entries.iter().map(|e| e.0.as_str()).collect();
    let names = super::notation::display_modules(lang, &paths);
    let budget = if entries.len() <= 12 {
        6
    } else if entries.len() <= 24 {
        3
    } else {
        0
    };
    let mut nodes = Vec::new();
    for ((path, info), shown_name) in entries.iter().zip(&names) {
        let is_root = !path.contains("::");
        let own: Vec<&crate::model::ModuleInfo> =
            members.get(path.as_str()).cloned().unwrap_or_default();
        // What the box stands for: its own types and functions, and those
        // of the modules below it that have no box of their own.
        let mut kinds: BTreeMap<(u8, String), usize> = BTreeMap::new();
        let mut names_in: Vec<String> = Vec::new();
        let mut functions = 0;
        for mi in &own {
            functions += mi.functions;
            for t in model.types_in_module(&mi.path) {
                let (rank, word) = match (t.kind(), t.decl.label.is_empty()) {
                    (TypeKind::Alias, true) => (4, "alias".to_string()),
                    (k, true) => (
                        match k {
                            TypeKind::Struct => 0,
                            TypeKind::Enum => 1,
                            TypeKind::Trait => 2,
                            TypeKind::Union => 3,
                            TypeKind::Alias => 4,
                        },
                        k.stereotype().to_string(),
                    ),
                    (k, false) => (
                        match k {
                            TypeKind::Struct => 0,
                            TypeKind::Enum => 1,
                            TypeKind::Trait => 2,
                            TypeKind::Union => 3,
                            TypeKind::Alias => 4,
                        },
                        t.decl.label.clone(),
                    ),
                };
                *kinds.entry((rank, word)).or_default() += 1;
                names_in.push(t.decl.name.clone());
            }
        }
        let mut summary: Vec<String> = kinds
            .iter()
            .map(|((_, word), c)| format!("{c} {}", super::notation::plural_word(word, *c)))
            .collect();
        if functions > 0 {
            summary.push(format!(
                "{functions} fn{}",
                if functions == 1 { "" } else { "s" }
            ));
        }
        let below = own.iter().filter(|mi| mi.path != *path).count();
        if below > 0 {
            summary.push(if info.is_some() {
                format!("+{below} submodule{}", if below == 1 { "" } else { "s" })
            } else {
                format!("{below} module{}", if below == 1 { "" } else { "s" })
            });
        }
        let mut rows = vec![Row::plain(if summary.is_empty() {
            "(no items)".to_string()
        } else {
            summary.join(", ")
        })];
        rows[0].dim = true;
        let mut compartments = vec![rows];
        if budget > 0 && !names_in.is_empty() {
            names_in.sort();
            let more = names_in.len().saturating_sub(budget);
            let mut list: Vec<Row> = names_in
                .iter()
                .take(budget)
                .map(|n| Row::plain(n.clone()))
                .collect();
            if more > 0 {
                let mut r = Row::plain(format!("\u{2026} {more} more"));
                r.dim = true;
                list.push(r);
            }
            compartments.push(list);
        }
        // Title and the path above it, as the language writes them.
        let sep = if lang.is_empty() || lang == "rust" || lang == "craw" {
            "::"
        } else if matches!(lang, "python" | "haskell" | "ocaml") {
            "."
        } else {
            "/"
        };
        let (parent, mut last) = match shown_name.rsplit_once(sep) {
            Some((p, l)) => (Some(p.to_string()), l.to_string()),
            None => (None, shown_name.clone()),
        };
        // Two boxes with one last segment (`a/util`, `b/util`) get the
        // parent segment in the title, or they read alike.
        if let Some(p) = &parent {
            let same = names
                .iter()
                .filter(|o| o.rsplit(sep).next().unwrap_or(o) == last)
                .count();
            if same > 1 {
                last = format!("{}{sep}{last}", p.rsplit(sep).next().unwrap_or(p));
            }
        }
        let crate_name = info
            .map(|mi| mi.crate_name.clone())
            .unwrap_or_else(|| path.split("::").next().unwrap_or_default().to_string());
        let mut n = Node {
            key: path.clone(),
            kind: if is_root {
                NodeKind::Crate
            } else {
                NodeKind::Module
            },
            title: last,
            stereotype: Some(if is_root {
                "crate".into()
            } else if info.is_none() {
                "folder".into()
            } else {
                "module".into()
            }),
            template: None,
            tags: if lang.is_empty() || lang == "rust" || lang == "craw" {
                path.rsplit_once("::").map(|(p, _)| p.to_string())
            } else {
                parent
            },
            compartments,
            group: crate_name,
            at: info.map(|mi| CodeRef {
                file: mi.file.clone(),
                pos: mi.span.map(|s| s.start).unwrap_or_default(),
            }),
            pos: Point::new(0, 0),
            size: Size::new(0, 0),
            alert: false,
            header_h: 0,
            row_h: 0,
            focus: false,
        };
        measure(&mut n, m);
        nodes.push(n);
    }
    let index: BTreeMap<String, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.key.clone(), i))
        .collect();
    let mut pairs: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for d in &model.module_deps {
        let (Some(a), Some(b)) = (
            owner_of(&d.from).and_then(|o| index.get(o)),
            owner_of(&d.to).and_then(|o| index.get(o)),
        ) else {
            continue;
        };
        if a != b {
            *pairs.entry((*a, *b)).or_default() += d.count;
        }
    }
    let keyed: Vec<(&str, &str)> = pairs
        .keys()
        .map(|&(a, b)| (nodes[a].key.as_str(), nodes[b].key.as_str()))
        .collect();
    let mut cyclic = crate::model::cycle_edges(&keyed);
    // A group of modules that all depend on each other, through a long
    // chain, is a tangle, and red everywhere says nothing: of a group
    // bigger than SMALL_RING only the pairs that import each other
    // directly are marked.
    {
        let ends: Vec<(usize, usize)> = pairs.keys().copied().collect();
        let mut parent: Vec<usize> = (0..nodes.len()).collect();
        fn find(p: &mut [usize], x: usize) -> usize {
            let mut r = x;
            while p[r] != r {
                r = p[r];
            }
            let mut c = x;
            while p[c] != r {
                let n = p[c];
                p[c] = r;
                c = n;
            }
            r
        }
        for (&(a, b), &cyc) in ends.iter().zip(&cyclic) {
            if cyc {
                let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                parent[ra] = rb;
            }
        }
        let mut size: BTreeMap<usize, usize> = BTreeMap::new();
        for (&(a, _), &cyc) in ends.iter().zip(&cyclic) {
            if cyc {
                let r = find(&mut parent, a);
                size.entry(r).or_default();
            }
        }
        for v in 0..nodes.len() {
            let r = find(&mut parent, v);
            if let Some(n) = size.get_mut(&r) {
                *n += 1;
            }
        }
        let direct: BTreeSet<(usize, usize)> = ends
            .iter()
            .filter(|(a, b)| pairs.contains_key(&(*b, *a)))
            .copied()
            .collect();
        for (&(a, b), c) in ends.iter().zip(cyclic.iter_mut()) {
            if *c && size[&find(&mut parent, a)] > SMALL_RING && !direct.contains(&(a, b)) {
                *c = false;
            }
        }
    }
    let mark = doc.options.mark_cycles;
    let mut edges = Vec::new();
    for (((a, b), count), cyc) in pairs.into_iter().zip(cyclic) {
        let alert = cyc && mark;
        if alert {
            nodes[a].alert = true;
            nodes[b].alert = true;
        }
        let mut e = Edge::new(a, b, EdgeKind::Uses);
        e.alert = alert;
        e.weight = count;
        edges.push(e);
    }
    let mut s = Scene {
        kind: DiagramKind::Modules,
        nodes,
        edges,
        ..Default::default()
    };
    place(&mut s, doc);
    s
}

/// A function in a call hierarchy.
#[derive(Clone, Debug, PartialEq)]
pub struct CallNode {
    pub key: String,
    pub name: String,
    pub detail: String,
    pub at: CodeRef,
    pub method: bool,
}

/// A call hierarchy: its functions, `(caller, callee)` pairs, and the one
/// it started from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CallGraph {
    pub root: String,
    pub nodes: Vec<CallNode>,
    pub calls: Vec<(String, String)>,
}

impl CallGraph {
    pub fn add_node(&mut self, n: CallNode) {
        if !self.nodes.iter().any(|x| x.key == n.key) {
            self.nodes.push(n);
        }
    }
    pub fn add_call(&mut self, caller: &str, callee: &str) {
        let c = (caller.to_string(), callee.to_string());
        if !self.calls.contains(&c) {
            self.calls.push(c);
        }
    }
}

/// A call hierarchy: callers above, callees below.
pub fn call_scene(g: &CallGraph, doc: &DiagramDoc, m: &dyn TextMetrics) -> Scene {
    let mut nodes = Vec::new();
    for c in &g.nodes {
        let mut n = Node {
            key: c.key.clone(),
            kind: NodeKind::Function,
            title: format!("{}()", c.name),
            stereotype: Some(if c.method {
                "method".into()
            } else {
                "fn".into()
            }),
            template: None,
            tags: (!c.detail.is_empty()).then(|| c.detail.clone()),
            compartments: Vec::new(),
            group: String::new(),
            at: Some(c.at.clone()),
            pos: Point::new(0, 0),
            size: Size::new(0, 0),
            alert: false,
            header_h: 0,
            row_h: 0,
            focus: c.key == g.root,
        };
        measure(&mut n, m);
        nodes.push(n);
    }
    let index: BTreeMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.key.as_str(), i))
        .collect();
    let edges = g
        .calls
        .iter()
        .filter_map(|(a, b)| {
            Some(Edge::new(
                *index.get(a.as_str())?,
                *index.get(b.as_str())?,
                EdgeKind::Calls,
            ))
        })
        .collect();
    let mut s = Scene {
        kind: DiagramKind::Calls,
        nodes,
        edges,
        ..Default::default()
    };
    place(&mut s, doc);
    s
}

/// The zoom at which a placement fits a window of `view` pixels.
fn fit_zoom(p: &layout::Placement, lnodes: &[LNode], view: (i32, i32)) -> f64 {
    let r = p
        .pos
        .iter()
        .zip(lnodes)
        .map(|(q, n)| Rect::new(q.x, q.y, q.x + n.size.cx, q.y + n.size.cy))
        .reduce(|a, b| a.union(&b))
        .unwrap_or_default();
    let (w, h) = (r.width().max(1) as f64, r.height().max(1) as f64);
    (((view.0 - 32).max(50)) as f64 / w).min(((view.1 - 32).max(50)) as f64 / h)
}

/// The automatic layout, and whether it was wrapped to the window's shape:
/// always in compact mode, and in auto mode when the layered drawing is a
/// strip more than three times as long as it is wide (or high), or would
/// have to be shown at less than 70 % while wrapping gives a clearly
/// larger one.
fn auto_layout(
    lnodes: &[LNode],
    ledges: &[LEdge],
    framed: bool,
    doc: &DiagramDoc,
) -> (layout::Placement, bool) {
    use super::diagram::LayoutMode;
    let base = layout::layout(lnodes, ledges, framed);
    // A call hierarchy keeps callers above callees.
    if !matches!(doc.kind, DiagramKind::Class | DiagramKind::Modules) {
        return (base, false);
    }
    let view = if doc.view_size.0 > 100 && doc.view_size.1 > 100 {
        doc.view_size
    } else {
        (900, 600)
    };
    let aspect = if doc.aspect > 0.2 {
        doc.aspect
    } else {
        view.0 as f64 / view.1 as f64
    };
    let wrapped = |lnodes: &[LNode]| {
        layout::layout_with(
            lnodes,
            ledges,
            framed,
            &layout::LayoutOptions {
                aspect: Some(aspect),
                ..Default::default()
            },
        )
    };
    match doc.options.layout {
        LayoutMode::Layered => (base, false),
        LayoutMode::Compact => (wrapped(lnodes), true),
        // Small diagrams fit as they are.
        LayoutMode::Auto if lnodes.len() < 5 => (base, false),
        LayoutMode::Auto => {
            let r = base
                .pos
                .iter()
                .zip(lnodes)
                .map(|(p, n)| Rect::new(p.x, p.y, p.x + n.size.cx, p.y + n.size.cy))
                .reduce(|a, b| a.union(&b))
                .unwrap_or_default();
            let (w, h) = (r.width().max(1) as f64, r.height().max(1) as f64);
            let strip = h > 3.0 * w || w > 3.0 * h;
            let zoom = fit_zoom(&base, lnodes, view);
            if !strip && zoom >= 0.7 {
                return (base, false);
            }
            let w2 = wrapped(lnodes);
            if strip || fit_zoom(&w2, lnodes, view) > zoom * 1.25 {
                (w2, true)
            } else {
                (base, false)
            }
        }
    }
}

/// Positions: the user's where the file has them, the automatic layout's
/// for the rest (below the user's when there are some).
fn place(s: &mut Scene, doc: &DiagramDoc) {
    let lnodes: Vec<LNode> = s
        .nodes
        .iter()
        .map(|n| LNode {
            key: n.key.clone(),
            size: n.size,
            group: n.group.clone(),
        })
        .collect();
    let ledges: Vec<LEdge> = s
        .edges
        .iter()
        .filter(|e| e.kind != EdgeKind::Dependency)
        .map(|e| match e.kind {
            EdgeKind::Realization | EdgeKind::Generalization => LEdge {
                upper: e.to,
                lower: e.from,
            },
            _ => LEdge {
                upper: e.from,
                lower: e.to,
            },
        })
        .collect();
    let groups: BTreeSet<String> = s.nodes.iter().map(|n| n.group.clone()).collect();
    let framed = groups.len() > 1;
    let (auto, compact) = auto_layout(&lnodes, &ledges, framed, doc);
    s.compact = compact;
    let stored: Vec<Option<(i32, i32)>> = s
        .nodes
        .iter()
        .map(|n| doc.positions.get(&n.key).copied())
        .collect();
    if stored.iter().all(Option::is_none) {
        for (n, p) in s.nodes.iter_mut().zip(&auto.pos) {
            n.pos = *p;
        }
    } else {
        let bottom = s
            .nodes
            .iter()
            .zip(&stored)
            .filter_map(|(n, p)| p.map(|(_, y)| y + n.size.cy))
            .max()
            .unwrap_or(0);
        let left = stored.iter().flatten().map(|p| p.0).min().unwrap_or(0);
        let mut x = left;
        for (i, n) in s.nodes.iter_mut().enumerate() {
            match stored[i] {
                Some((px, py)) => n.pos = Point::new(px, py),
                None => {
                    n.pos = Point::new(x, bottom + layout::V_GAP);
                    x += n.size.cx + layout::H_GAP;
                }
            }
        }
    }
    let titles: Vec<String> = if s.kind == DiagramKind::Class {
        let all: Vec<&str> = groups.iter().map(String::as_str).collect();
        super::notation::display_modules(&doc.lang, &all)
    } else {
        groups.iter().cloned().collect()
    };
    s.groups = if framed {
        groups
            .iter()
            .zip(titles)
            .map(|(g, title)| {
                (
                    title,
                    s.nodes
                        .iter()
                        .enumerate()
                        .filter(|(_, n)| n.group == *g)
                        .map(|(i, _)| i)
                        .collect(),
                )
            })
            .collect()
    } else {
        Vec::new()
    };
}

impl Scene {
    /// A group's frame now (it follows its members).
    pub fn group_rect(&self, members: &[usize]) -> Rect {
        let mut r: Option<Rect> = None;
        for &i in members {
            let b = self.nodes[i].rect();
            r = Some(r.map_or(b, |r| r.union(&b)));
        }
        let r = r.unwrap_or_default();
        Rect::new(
            r.left - layout::GROUP_PAD,
            r.top - layout::GROUP_PAD - layout::GROUP_TITLE,
            r.right + layout::GROUP_PAD,
            r.bottom + layout::GROUP_PAD,
        )
    }

    /// Everything drawn.
    pub fn bounds(&self) -> Rect {
        let mut r: Option<Rect> = None;
        for n in &self.nodes {
            let b = n.rect().inflate(4, 4);
            r = Some(r.map_or(b, |r| r.union(&b)));
        }
        for (_, m) in &self.groups {
            let b = self.group_rect(m);
            r = Some(r.map_or(b, |r| r.union(&b)));
        }
        // The Data Diagram's self-references loop out at a box's left.
        for e in self
            .edges
            .iter()
            .filter(|e| e.from == e.to && self.kind == DiagramKind::Erd)
        {
            let n = self.nodes[e.from].rect();
            let b = Rect::new(n.left - 64, n.top, n.left, n.bottom);
            r = Some(r.map_or(b, |r| r.union(&b)));
        }
        // Other self-loops go out at the right, their label beyond.
        for e in self.edges.iter().filter(|e| {
            e.from == e.to && self.kind != DiagramKind::Erd && self.kind != DiagramKind::Bindings
        }) {
            let n = self.nodes[e.from].rect();
            let room = if e.label.is_some() { 120 } else { 40 };
            let b = Rect::new(n.right, n.top, n.right + room, n.bottom);
            r = Some(r.map_or(b, |r| r.union(&b)));
        }
        r.unwrap_or_default()
    }

    /// The topmost box at `p` (diagram coordinates).
    pub fn node_at(&self, p: Point) -> Option<usize> {
        (0..self.nodes.len())
            .rev()
            .find(|&i| self.nodes[i].rect().contains(p))
    }

    pub fn index_of(&self, key: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.key == key)
    }

    /// The edges' routes: orthogonal polylines from box to box, around the
    /// other boxes where a way around is short enough, edges between the
    /// same two boxes side by side, and the ends that meet on one side of
    /// a box spread along it (realizations and generalizations share one
    /// arrowhead, as UML trees do).
    pub fn routes(&self) -> std::rc::Rc<Vec<Vec<Point>>> {
        let key = self.geometry_key();
        if let Some((k, r)) = self.routes_cache.0.borrow().as_ref()
            && *k == key
        {
            return r.clone();
        }
        let r = std::rc::Rc::new(self.compute_routes());
        *self.routes_cache.0.borrow_mut() = Some((key, r.clone()));
        r
    }

    /// What the routes depend on, hashed: boxes' places and sizes, rows,
    /// and the edges (EXT-02).  Cheap next to routing.
    fn geometry_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.kind as u8, self.nodes.len(), self.edges.len()).hash(&mut h);
        for n in &self.nodes {
            (n.pos.x, n.pos.y, n.size.cx, n.size.cy, n.header_h, n.row_h).hash(&mut h);
            for c in &n.compartments {
                c.len().hash(&mut h);
            }
        }
        for e in &self.edges {
            (e.from, e.to, e.kind, e.from_row, e.to_row).hash(&mut h);
        }
        h.finish()
    }

    fn compute_routes(&self) -> Vec<Vec<Point>> {
        let mut out = self.box_routes();
        // Edges anchored at rows: their curves, flattened.
        for (k, e) in self.edges.iter().enumerate() {
            if let Some(c) = self.link_curve(e) {
                out[k] = ccl::graphics::bezier_points(c[0], c[1], c[2], c[3])
                    .into_iter()
                    .map(|(x, y)| Point::new(x.round() as i32, y.round() as i32))
                    .collect();
            }
        }
        out
    }

    /// Where an edge anchored at rows starts and ends (diagram
    /// coordinates), and on which side of each box: `true` the right.
    pub fn link_ends(&self, e: &Edge) -> Option<(LinkEnd, LinkEnd)> {
        // The Data Diagram's box-to-box lines (a query to a table) curve
        // too, from header to header.
        if e.from_row.is_none()
            && e.to_row.is_none()
            && self.kind != DiagramKind::Erd
            && self.kind != DiagramKind::Bindings
        {
            return None;
        }
        let (a, b) = (self.nodes.get(e.from)?, self.nodes.get(e.to)?);
        let ya = e
            .from_row
            .map_or((a.pos.y + a.header_h / 2) as f64, |(c, r)| {
                a.row_y(c, r) as f64
            });
        let yb = e
            .to_row
            .map_or((b.pos.y + b.header_h / 2) as f64, |(c, r)| {
                b.row_y(c, r) as f64
            });
        let (ra, rb) = (a.rect(), b.rect());
        let (sa, sb) = if rb.left >= ra.right + 16 {
            (true, false)
        } else if rb.right + 16 <= ra.left {
            (false, true)
        } else if e.from == e.to && self.kind == DiagramKind::Erd {
            // A table referring to itself: a loop at its left, clear of the
            // lines its details bring in at the right.
            (false, false)
        } else {
            // One over the other (or the same box): both ends at the right.
            (true, true)
        };
        let x = |r: Rect, right: bool| if right { r.right as f64 } else { r.left as f64 };
        Some(((x(ra, sa), ya, sa), (x(rb, sb), yb, sb)))
    }

    /// The cubic Bezier of an edge anchored at rows: it leaves and reaches
    /// the boxes level, out of the side that faces the other end.
    pub fn link_curve(&self, e: &Edge) -> Option<[(f64, f64); 4]> {
        let ((x0, y0, r0), (x1, y1, r1)) = self.link_ends(e)?;
        let reach = ((x1 - x0).abs() / 2.0).max(36.0) + if r0 == r1 { 24.0 } else { 0.0 };
        let out = |x: f64, right: bool| if right { x + reach } else { x - reach };
        Some([(x0, y0), (out(x0, r0), y0), (out(x1, r1), y1), (x1, y1)])
    }

    /// The edge whose line passes within `tolerance` of `p` (diagram
    /// coordinates), the nearest; only edges anchored at rows.
    pub fn link_at(&self, p: Point, tolerance: f64) -> Option<usize> {
        let (px, py) = (p.x as f64, p.y as f64);
        let mut best: Option<(f64, usize)> = None;
        for (k, e) in self.edges.iter().enumerate() {
            let Some(c) = self.link_curve(e) else {
                continue;
            };
            // A Bezier stays inside its control points' box: most lines are
            // rejected without being flattened.
            let (lx, hx) = (
                c.iter().map(|q| q.0).fold(f64::MAX, f64::min),
                c.iter().map(|q| q.0).fold(f64::MIN, f64::max),
            );
            let (ly, hy) = (
                c.iter().map(|q| q.1).fold(f64::MAX, f64::min),
                c.iter().map(|q| q.1).fold(f64::MIN, f64::max),
            );
            if px < lx - tolerance
                || px > hx + tolerance
                || py < ly - tolerance
                || py > hy + tolerance
            {
                continue;
            }
            let pts = ccl::graphics::bezier_points(c[0], c[1], c[2], c[3]);
            for w in pts.windows(2) {
                let d = seg_dist((px, py), w[0], w[1]);
                if d <= tolerance && best.is_none_or(|b| d < b.0) {
                    best = Some((d, k));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// The boxes' routes of [`routes`](Self::routes), before anchored
    /// edges get their curves.
    fn box_routes(&self) -> Vec<Vec<Point>> {
        let rects: Vec<Rect> = self.nodes.iter().map(|n| n.rect()).collect();
        let mut seen: BTreeMap<(usize, usize), i32> = BTreeMap::new();
        let mut out: Vec<Vec<Point>> = self
            .edges
            .iter()
            .map(|e| {
                let key = (e.from.min(e.to), e.from.max(e.to));
                let k = seen.entry(key).or_insert(0);
                let nth = *k;
                *k += 1;
                let off = if nth == 0 {
                    0
                } else if nth % 2 == 1 {
                    (nth + 1) / 2 * 10
                } else {
                    -(nth / 2) * 10
                };
                if e.from == e.to {
                    self_loop(rects[e.from], nth)
                } else {
                    best_route(&rects, e.from, e.to, off)
                }
            })
            .collect();
        spread_ports(&mut out, &self.edges, &rects);
        out
    }
}

/// The distance from `p` to the segment `a`-`b`.
pub fn seg_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    let (qx, qy) = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - qx).powi(2) + (p.1 - qy).powi(2)).sqrt()
}

/// How many of `rects` (but `a` and `b`) the polyline runs through.
fn crossings(pts: &[Point], rects: &[Rect], a: usize, b: usize) -> usize {
    let mut n = 0;
    for (i, r) in rects.iter().enumerate() {
        if i == a || i == b {
            continue;
        }
        let r = r.inflate(6, 6);
        if pts.windows(2).any(|w| {
            let (x0, x1) = (w[0].x.min(w[1].x), w[0].x.max(w[1].x));
            let (y0, y1) = (w[0].y.min(w[1].y), w[0].y.max(w[1].y));
            x1 >= r.left && x0 <= r.right && y1 >= r.top && y0 <= r.bottom
        }) {
            n += 1;
        }
    }
    n
}

fn route_cost(pts: &[Point], rects: &[Rect], a: usize, b: usize) -> i64 {
    let len: i64 = pts
        .windows(2)
        .map(|w| ((w[0].x - w[1].x).abs() + (w[0].y - w[1].y).abs()) as i64)
        .sum();
    // A box crossed is worse than a short detour, but a line round the whole
    // drawing is worse than a crossing.
    crossings(pts, rects, a, b) as i64 * 900 + len + pts.len() as i64 * 40
}

/// The cheapest of a few orthogonal routes from box `a` to box `b`: the
/// direct one, bends at other heights, L shapes and detours round the side.
fn best_route(rects: &[Rect], ai: usize, bi: usize, off: i32) -> Vec<Point> {
    let (a, b) = (rects[ai], rects[bi]);
    let direct = route(a, b, off);
    if crossings(&direct, rects, ai, bi) == 0 {
        return direct;
    }
    let (acx, acy) = ((a.left + a.right) / 2 + off, (a.top + a.bottom) / 2 + off);
    let (bcx, bcy) = ((b.left + b.right) / 2 + off, (b.top + b.bottom) / 2 + off);
    let mut cands: Vec<Vec<Point>> = vec![direct];
    let below = b.top >= a.bottom + 12;
    let above = b.bottom <= a.top - 12;
    if below || above {
        let (sy, ey) = if below {
            (a.bottom, b.top)
        } else {
            (a.top, b.bottom)
        };
        let d = if below { 16 } else { -16 };
        for sx in [acx, a.left + 14, a.right - 14] {
            for my in [sy + d, ey - d, (sy + ey) / 2] {
                cands.push(vec![
                    Point::new(sx, sy),
                    Point::new(sx, my),
                    Point::new(bcx, my),
                    Point::new(bcx, ey),
                ]);
            }
        }
    }
    // L shapes: out of `a`'s side, into `b`'s top (or bottom); and out of
    // `a`'s bottom (or top), into `b`'s side.
    if (below || above) && (bcx < a.left || bcx > a.right) {
        let sx = if bcx > a.right { a.right } else { a.left };
        cands.push(vec![
            Point::new(sx, acy),
            Point::new(bcx, acy),
            Point::new(bcx, if below { b.top } else { b.bottom }),
        ]);
    }
    if (below || above) && (acx < b.left || acx > b.right) {
        let ex = if acx < b.left { b.left } else { b.right };
        cands.push(vec![
            Point::new(acx, if below { a.bottom } else { a.top }),
            Point::new(acx, bcy),
            Point::new(ex, bcy),
        ]);
    }
    // Round the right or the left.
    // Past every box in the way.
    let (y0, y1) = (acy.min(bcy), acy.max(bcy));
    let in_band = || {
        rects
            .iter()
            .filter(|r| r.bottom >= y0 - 6 && r.top <= y1 + 6)
    };
    let xr = in_band()
        .map(|r| r.right)
        .max()
        .unwrap_or(a.right)
        .max(a.right.max(b.right))
        + 24
        + off.abs();
    let xl = in_band()
        .map(|r| r.left)
        .min()
        .unwrap_or(a.left)
        .min(a.left.min(b.left))
        - 24
        - off.abs();
    cands.push(vec![
        Point::new(a.right, acy),
        Point::new(xr, acy),
        Point::new(xr, bcy),
        Point::new(b.right, bcy),
    ]);
    cands.push(vec![
        Point::new(a.left, acy),
        Point::new(xl, acy),
        Point::new(xl, bcy),
        Point::new(b.left, bcy),
    ]);
    cands
        .into_iter()
        .min_by_key(|c| route_cost(c, rects, ai, bi))
        .unwrap()
}

/// Which side of `r` the point `p` (an end of a route) is on: 0 top,
/// 1 bottom, 2 left, 3 right.
fn side_of(r: Rect, p: Point) -> usize {
    let d = [
        (p.y - r.top).abs(),
        (p.y - r.bottom).abs(),
        (p.x - r.left).abs(),
        (p.x - r.right).abs(),
    ];
    (0..4).min_by_key(|&i| d[i]).unwrap()
}

/// Spreads the route ends that meet on one side of a box along that side.
fn spread_ports(routes: &mut [Vec<Point>], edges: &[Edge], rects: &[Rect]) {
    // (node, side) -> (route, its last point?)
    let mut groups: BTreeMap<(usize, usize), Vec<(usize, bool)>> = BTreeMap::new();
    for (k, e) in edges.iter().enumerate() {
        if e.from == e.to || routes[k].len() < 2 {
            continue;
        }
        if !matches!(e.kind, EdgeKind::Realization | EdgeKind::Generalization) {
            let p = *routes[k].last().unwrap();
            groups
                .entry((e.to, side_of(rects[e.to], p)))
                .or_default()
                .push((k, true));
        }
        let p = routes[k][0];
        groups
            .entry((e.from, side_of(rects[e.from], p)))
            .or_default()
            .push((k, false));
    }
    for ((node, side), mut ends) in groups {
        if ends.len() < 2 {
            continue;
        }
        let r = rects[node];
        let across = side < 2;
        // Ordered by where the other end is, so the lines do not cross.
        let far = |routes: &[Vec<Point>], (k, at_end): (usize, bool)| {
            let pts = &routes[k];
            let q = if at_end { pts[0] } else { *pts.last().unwrap() };
            if across { q.x } else { q.y }
        };
        ends.sort_by_key(|&e| (far(routes, e), e.0));
        let n = ends.len() as i32;
        let (lo, len) = if across {
            (r.left, r.width())
        } else {
            (r.top, r.height())
        };
        for (i, &(k, at_end)) in ends.iter().enumerate() {
            let v = lo + len * (i as i32 + 1) / (n + 1);
            let before = routes[k].clone();
            let (ea, eb) = (edges[k].from, edges[k].to);
            let pts = &mut routes[k];
            if !at_end {
                pts.reverse();
            }
            let m = pts.len();
            let (end, prev) = (pts[m - 1], pts[m - 2]);
            let aligned = if across {
                prev.x == end.x
            } else {
                prev.y == end.y
            };
            if m == 2 || !aligned {
                // A straight line gets a bend half-way to move its end.
                let mid = if across {
                    Point::new(prev.x, (prev.y + end.y) / 2)
                } else {
                    Point::new((prev.x + end.x) / 2, prev.y)
                };
                let mid2 = if across {
                    Point::new(v, mid.y)
                } else {
                    Point::new(mid.x, v)
                };
                let new_end = if across {
                    Point::new(v, end.y)
                } else {
                    Point::new(end.x, v)
                };
                pts.truncate(m - 1);
                pts.extend([mid, mid2, new_end]);
            } else if across {
                pts[m - 1].x = v;
                pts[m - 2].x = v;
            } else {
                pts[m - 1].y = v;
                pts[m - 2].y = v;
            }
            if !at_end {
                pts.reverse();
            }
            // Not through another box.
            if crossings(&routes[k], rects, ea, eb) > crossings(&before, rects, ea, eb) {
                routes[k] = before;
            }
        }
    }
}

/// A loop out of a box's right side and back, with cut corners so that it
/// reads as a loop (not as two lines to a box that is not there); further
/// loops of one box go further out.
fn self_loop(r: Rect, nth: i32) -> Vec<Point> {
    let d = 22 + nth * 12;
    let y0 = r.top + r.height() / 3 - nth * 2;
    let y1 = (y0 + 26 + nth * 4).min(r.bottom - 4).max(y0 + 12);
    let c = 7;
    vec![
        Point::new(r.right, y0),
        Point::new(r.right + d - c, y0),
        Point::new(r.right + d, y0 + c),
        Point::new(r.right + d, y1 - c),
        Point::new(r.right + d - c, y1),
        Point::new(r.right, y1),
    ]
}

/// An orthogonal route from box `a` to box `b`: out of the facing sides,
/// a bend half-way; straight when they face each other.
pub fn route(a: Rect, b: Rect, off: i32) -> Vec<Point> {
    let (acx, acy) = ((a.left + a.right) / 2, (a.top + a.bottom) / 2);
    let (bcx, bcy) = ((b.left + b.right) / 2, (b.top + b.bottom) / 2);
    let gap_v = if b.bottom <= a.top {
        a.top - b.bottom
    } else if b.top >= a.bottom {
        b.top - a.bottom
    } else {
        -1
    };
    let gap_h = if b.right <= a.left {
        a.left - b.right
    } else if b.left >= a.right {
        b.left - a.right
    } else {
        -1
    };
    let vertical = gap_v >= 12 && (gap_h < 0 || gap_v * 2 >= gap_h);
    if vertical {
        let above = b.bottom <= a.top;
        let (sy, ey) = if above {
            (a.top, b.bottom)
        } else {
            (a.bottom, b.top)
        };
        // Facing each other: one straight line in the overlap.
        let (lo, hi) = (a.left.max(b.left) + 10, a.right.min(b.right) - 10);
        if lo <= hi {
            let x = ((acx.clamp(lo, hi) + bcx.clamp(lo, hi)) / 2 + off).clamp(lo, hi);
            return vec![Point::new(x, sy), Point::new(x, ey)];
        }
        let my = (sy + ey) / 2 + off / 2;
        let (sx, ex) = (acx + off, bcx + off);
        return vec![
            Point::new(sx, sy),
            Point::new(sx, my),
            Point::new(ex, my),
            Point::new(ex, ey),
        ];
    }
    if gap_h >= 12 {
        let left = b.right <= a.left;
        let (sx, ex) = if left {
            (a.left, b.right)
        } else {
            (a.right, b.left)
        };
        let (lo, hi) = (a.top.max(b.top) + 8, a.bottom.min(b.bottom) - 8);
        if lo <= hi {
            let y = ((acy.clamp(lo, hi) + bcy.clamp(lo, hi)) / 2 + off).clamp(lo, hi);
            return vec![Point::new(sx, y), Point::new(ex, y)];
        }
        let mx = (sx + ex) / 2 + off / 2;
        let (sy, ey) = (acy + off, bcy + off);
        return vec![
            Point::new(sx, sy),
            Point::new(mx, sy),
            Point::new(mx, ey),
            Point::new(ex, ey),
        ];
    }
    // Overlapping boxes: center to center, clipped.
    let clip = |r: Rect, from: Point, to: Point| -> Point {
        let (dx, dy) = ((to.x - from.x) as f64, (to.y - from.y) as f64);
        if dx == 0.0 && dy == 0.0 {
            return from;
        }
        let tx = if dx != 0.0 {
            (r.width() as f64 / 2.0) / dx.abs()
        } else {
            f64::MAX
        };
        let ty = if dy != 0.0 {
            (r.height() as f64 / 2.0) / dy.abs()
        } else {
            f64::MAX
        };
        let t = tx.min(ty);
        Point::new(from.x + (dx * t) as i32, from.y + (dy * t) as i32)
    };
    let (ca, cb) = (Point::new(acx, acy), Point::new(bcx, bcy));
    vec![clip(a, ca, cb), clip(b, cb, ca)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::rust::parse_text;
    use ccl::graphics::MonospaceMetrics;

    const SRC: &str = "pub trait Shape { fn area(&self) -> f64; fn unit() -> Self; }\n#[derive(Debug, Clone, serde::Serialize)]\npub struct Circle<T> { pub r: f64, style: Option<std::rc::Rc<Style>>, t: T }\nimpl<T> Circle<T> { pub fn new() -> Self { todo!() } fn hidden(&self) {} }\nimpl<T> Shape for Circle<T> { fn area(&self) -> f64 { 0.0 } fn unit() -> Self { todo!() } }\nimpl<T> std::fmt::Display for Circle<T> { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { Ok(()) } }\npub struct Style;\npub enum E { A, B(u8), C { x: f64 } }\n";

    fn model() -> Model {
        let f = parse_text("app", SRC);
        Model::resolve(&[&f])
    }

    fn metrics() -> MonospaceMetrics {
        MonospaceMetrics {
            cell: Size::new(7, 15),
        }
    }

    #[test]
    fn class_scene_shows_uml_boxes_and_relations() {
        let m = model();
        let mut doc = DiagramDoc::new(DiagramKind::Class, "app");
        for id in [
            "app::Shape",
            "app::Circle",
            "app::Style",
            "app::E",
            "app::Gone",
        ] {
            doc.add(id);
        }
        let s = class_scene(&m, &doc, &metrics());
        assert_eq!(
            s.nodes.iter().map(|n| n.key.as_str()).collect::<Vec<_>>(),
            ["app::Shape", "app::Circle", "app::Style", "app::E"],
            "a type no longer in the code is not drawn"
        );
        let c = &s.nodes[1];
        assert_eq!(c.stereotype.as_deref(), Some("struct"));
        assert_eq!(c.template.as_deref(), Some("T"));
        // Noise hidden: Debug and Clone go, Serialize too, and Display.
        assert_eq!(c.tags, None);
        let rows: Vec<(Option<char>, &str)> = c.compartments[0]
            .iter()
            .map(|r| (r.mark, r.text.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                (Some('+'), "r: f64"),
                (Some('-'), "style: Option<Rc<Style>>"),
                (Some('-'), "t: T")
            ]
        );
        let ms: Vec<(&str, bool)> = c.compartments[1]
            .iter()
            .map(|r| (r.text.as_str(), r.underline))
            .collect();
        assert_eq!(ms, [("new(): Self", true), ("hidden()", false)]);
        let sh = &s.nodes[0];
        assert!(
            sh.compartments[0].iter().all(|r| r.italic),
            "required trait methods are abstract"
        );
        let e = &s.nodes[3];
        assert_eq!(
            e.compartments[0]
                .iter()
                .map(|r| r.text.as_str())
                .collect::<Vec<_>>(),
            ["A", "B(u8)", "C { x: f64 }"]
        );
        let edges: Vec<(usize, usize, EdgeKind, Option<&str>)> = s
            .edges
            .iter()
            .map(|e| (e.from, e.to, e.kind, e.multiplicity.as_deref()))
            .collect();
        assert!(
            edges.contains(&(1, 0, EdgeKind::Realization, None)),
            "{edges:?}"
        );
        assert!(
            edges.contains(&(1, 2, EdgeKind::Aggregation, Some("0..1"))),
            "{edges:?}"
        );
        // The trait is laid out above its implementation.
        assert!(s.nodes[0].pos.y + s.nodes[0].size.cy < s.nodes[1].pos.y);
        // Hit testing: a row of Circle's fields.
        let p = Point::new(c.pos.x + 20, c.pos.y + c.header_h + CPAD + c.row_h + 2);
        assert_eq!(s.node_at(p), Some(1));
        assert_eq!(c.row_at(p), Some((0, 1)));
        assert_eq!(
            c.compartments[0][1]
                .member
                .as_ref()
                .map(|m| m.name.as_str()),
            Some("style")
        );
    }

    #[test]
    fn options_and_stored_positions_change_the_scene() {
        let m = model();
        let mut doc = DiagramDoc::new(DiagramKind::Class, "app");
        doc.add("app::Circle");
        doc.add("app::Style");
        doc.options.public_only = true;
        doc.options.hide_noise = false;
        let s = class_scene(&m, &doc, &metrics());
        assert_eq!(
            s.nodes[0].tags.as_deref(),
            Some("derive Debug, Clone, Serialize  \u{00B7}  impl Display")
        );
        assert_eq!(s.nodes[0].compartments[0].len(), 1);
        assert_eq!(s.nodes[0].compartments[1].len(), 1);
        doc.positions.insert("app::Circle".into(), (300, 40));
        let s2 = class_scene(&m, &doc, &metrics());
        assert_eq!(s2.nodes[0].pos, Point::new(300, 40));
        assert!(
            s2.nodes[1].pos.y > 40 + s2.nodes[0].size.cy,
            "a new element goes below the placed ones"
        );
        doc.collapsed.push("app::Circle".into());
        assert!(
            class_scene(&m, &doc, &metrics()).nodes[0]
                .compartments
                .is_empty()
        );
        // Same input, same drawing.
        assert_eq!(
            class_scene(&m, &doc, &metrics()),
            class_scene(&m, &doc, &metrics())
        );
    }

    #[test]
    fn routes_are_orthogonal_between_facing_sides() {
        let a = Rect::new(0, 200, 100, 260);
        let b = Rect::new(300, 0, 400, 80);
        let r = route(a, b, 0);
        assert_eq!(r.first(), Some(&Point::new(50, 200)));
        assert_eq!(r.last(), Some(&Point::new(350, 80)));
        assert!(r.windows(2).all(|w| w[0].x == w[1].x || w[0].y == w[1].y));
        // Above one another: a straight line.
        let r = route(Rect::new(0, 200, 100, 260), Rect::new(20, 0, 140, 80), 0);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].x, r[1].x);
    }

    #[test]
    fn routes_are_cached_until_a_box_moves() {
        // EXT-02
        let node = |key: &str, x: i32, y: i32| Node {
            key: key.into(),
            kind: NodeKind::Type(TypeKind::Struct),
            title: key.into(),
            stereotype: None,
            template: None,
            tags: None,
            compartments: Vec::new(),
            group: String::new(),
            at: None,
            pos: Point::new(x, y),
            size: Size::new(100, 60),
            alert: false,
            header_h: 20,
            row_h: 14,
            focus: false,
        };
        let mut s = Scene {
            nodes: vec![node("a", 0, 200), node("b", 300, 0)],
            edges: vec![Edge::new(0, 1, EdgeKind::Association)],
            ..Default::default()
        };
        let first = s.routes();
        assert!(
            std::rc::Rc::ptr_eq(&first, &s.routes()),
            "the second call shares the first's routes"
        );
        s.nodes[1].pos = Point::new(600, 0);
        let moved = s.routes();
        assert!(!std::rc::Rc::ptr_eq(&first, &moved));
        assert_ne!(first, moved, "the route follows the box");
    }
}
