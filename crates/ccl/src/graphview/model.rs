//! The graph's data: nodes (boxes with a title and rows), edges (lines with
//! heads and labels) and the enumerations they are drawn by.  Plain data,
//! streamed as the `Nodes` and `Edges` collections of a `GraphView`.

use crate::collection::CollectionItem;
use crate::types::*;

crate::ccl_enum! {
    /// `GraphArrow`: the head at one end of an edge.
    #[derive(Default)]
    pub enum GraphArrow {
        /// What the edge's kind says.
        #[default]
        Default => "gaDefault",
        None => "gaNone",
        /// An open V (a dependency, a call).
        Arrow => "gaArrow",
        /// A filled triangle (data flows to it).
        Filled => "gaFilled",
        /// A hollow triangle (inheritance, realization).
        Triangle => "gaTriangle",
        /// A hollow diamond (aggregation).
        Diamond => "gaDiamond",
        /// A filled diamond (composition).
        DiamondFilled => "gaDiamondFilled",
        /// Three prongs: the many side of a relation.
        Crow => "gaCrow",
        /// A bar across the line: exactly one.
        Bar => "gaBar",
    }
}

crate::ccl_enum! {
    /// `GraphEdgeKind`: how an edge looks until its own heads say more.
    #[derive(Default)]
    pub enum GraphEdgeKind {
        /// A line with no heads.
        Plain => "gkPlain",
        /// A line with an open arrow at the target.
        #[default]
        Association => "gkAssociation",
        /// Dashed, open arrow.
        Dependency => "gkDependency",
        /// Solid, hollow triangle at the target (a subtype to its base).
        Inheritance => "gkInheritance",
        /// Dashed, hollow triangle.
        Realization => "gkRealization",
        /// Hollow diamond at the source.
        Aggregation => "gkAggregation",
        /// Filled diamond at the source.
        Composition => "gkComposition",
        /// A filled arrow at the target (data or control flow).
        Flow => "gkFlow",
        /// Crow's foot at the source, a bar at the target.
        ForeignKey => "gkForeignKey",
    }
}

impl GraphEdgeKind {
    /// The heads at the source and the target.
    pub fn arrows(self) -> (GraphArrow, GraphArrow) {
        use GraphArrow as A;
        match self {
            GraphEdgeKind::Plain => (A::None, A::None),
            GraphEdgeKind::Association => (A::None, A::Arrow),
            GraphEdgeKind::Dependency => (A::None, A::Arrow),
            GraphEdgeKind::Inheritance | GraphEdgeKind::Realization => (A::None, A::Triangle),
            GraphEdgeKind::Aggregation => (A::Diamond, A::None),
            GraphEdgeKind::Composition => (A::DiamondFilled, A::None),
            GraphEdgeKind::Flow => (A::None, A::Filled),
            GraphEdgeKind::ForeignKey => (A::Crow, A::Bar),
        }
    }
    /// Whether the line is dashed.
    pub fn dashed(self) -> bool {
        matches!(self, GraphEdgeKind::Dependency | GraphEdgeKind::Realization)
    }
}

crate::ccl_enum! {
    /// `GraphRouting`: how edges find their way between the boxes.
    #[derive(Default)]
    pub enum GraphRouting {
        /// Horizontal and vertical segments around the boxes.
        #[default]
        Orthogonal => "grOrthogonal",
        /// A line between the boxes.
        Straight => "grStraight",
        /// A smooth curve leaving and entering at right angles.
        Curved => "grCurved",
    }
}

/// One line of a node: a field, a method, a column.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphRow {
    pub text: String,
    /// Shown right-aligned and dimmed (a type, a value).
    pub detail: String,
    /// What edges attach to (`FromPort`, `ToPort`); empty: the node.
    pub port: String,
    pub bold: bool,
    pub italic: bool,
    pub dim: bool,
    /// A rule across the node instead of text.
    pub separator: bool,
}

impl GraphRow {
    pub fn new(text: impl Into<String>) -> Self {
        GraphRow {
            text: text.into(),
            ..Default::default()
        }
    }
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }
    pub fn with_port(mut self, port: impl Into<String>) -> Self {
        self.port = port.into();
        self
    }
    pub fn rule() -> Self {
        GraphRow {
            separator: true,
            ..Default::default()
        }
    }

    /// The streamed form of a row: `text|detail|port|flags` with the flags
    /// among `b` (bold), `i` (italic), `d` (dim); trailing empty parts are
    /// left out, and `---` alone is a rule.
    pub fn to_line(&self) -> String {
        if self.separator {
            return "---".into();
        }
        let flags: String = [(self.bold, 'b'), (self.italic, 'i'), (self.dim, 'd')]
            .iter()
            .filter(|f| f.0)
            .map(|f| f.1)
            .collect();
        let parts = [
            self.text.as_str(),
            self.detail.as_str(),
            self.port.as_str(),
            flags.as_str(),
        ]
        .map(|p| p.replace('|', "/"));
        let mut n = parts.len();
        while n > 1 && parts[n - 1].is_empty() {
            n -= 1;
        }
        parts[..n].join("|")
    }
    /// Reads [`GraphRow::to_line`].
    pub fn from_line(line: &str) -> GraphRow {
        if line.trim() == "---" {
            return GraphRow::rule();
        }
        let mut it = line.split('|');
        let mut r = GraphRow::new(it.next().unwrap_or(""));
        r.detail = it.next().unwrap_or("").to_string();
        r.port = it.next().unwrap_or("").to_string();
        let flags = it.next().unwrap_or("");
        r.bold = flags.contains('b');
        r.italic = flags.contains('i');
        r.dim = flags.contains('d');
        r
    }
}

/// A box of a graph.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphNode {
    /// What edges name it by; unique in the graph.
    pub id: String,
    pub title: String,
    /// A line above the title in the header (a stereotype, a kind).
    pub subtitle: String,
    pub rows: Vec<GraphRow>,
    /// The top-left corner in graph coordinates.
    pub x: i32,
    pub y: i32,
    /// 0: as wide as the text needs.
    pub width: i32,
    /// 0: as high as the rows need.
    pub height: i32,
    /// `clDefault`: the style's card color.
    pub fill: Color,
    /// `clDefault`: the style's outline.
    pub border: Color,
    /// `clDefault`: no header band; the title is the first line of the body.
    pub header_color: Color,
    /// `clDefault`: the style's text color.
    pub text_color: Color,
    /// A short mark in the top-right corner (`!`, a count).
    pub badge: String,
    pub badge_color: Color,
    /// Shown beside the pointer while it is over the node.
    pub hint: String,
    /// Hidden nodes are not drawn, laid out or hit (a collapsed subtree).
    pub visible: bool,
    /// Whether the user can drag it.
    pub movable: bool,
    /// Nodes of a group are laid out near each other and framed together.
    pub group: String,
    /// For the program's own use; not streamed.
    pub data: u64,
}

impl Default for GraphNode {
    fn default() -> Self {
        GraphNode {
            id: String::new(),
            title: String::new(),
            subtitle: String::new(),
            rows: Vec::new(),
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            fill: Color::DEFAULT,
            border: Color::DEFAULT,
            header_color: Color::DEFAULT,
            text_color: Color::DEFAULT,
            badge: String::new(),
            badge_color: Color::DEFAULT,
            hint: String::new(),
            visible: true,
            movable: true,
            group: String::new(),
            data: 0,
        }
    }
}

impl GraphNode {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        GraphNode {
            id: id.into(),
            title: title.into(),
            ..Default::default()
        }
    }
    pub fn at(mut self, x: i32, y: i32) -> Self {
        self.x = x;
        self.y = y;
        self
    }
    pub fn sized(mut self, width: i32, height: i32) -> Self {
        self.width = width;
        self.height = height;
        self
    }
    pub fn with_row(mut self, row: GraphRow) -> Self {
        self.rows.push(row);
        self
    }
    /// The title, else the id.
    pub fn label(&self) -> &str {
        if self.title.is_empty() {
            &self.id
        } else {
            &self.title
        }
    }
    /// Whether both size parts are fixed.
    pub fn fixed_size(&self) -> bool {
        self.width > 0 && self.height > 0
    }
    /// The row an edge's port names.
    pub fn port_row(&self, port: &str) -> Option<usize> {
        if port.is_empty() {
            return None;
        }
        self.rows.iter().position(|r| r.port == port)
    }
}

impl CollectionItem for GraphNode {
    fn display_name(&self) -> String {
        if self.id.is_empty() && self.title.is_empty() {
            "Node".into()
        } else {
            self.label().to_string()
        }
    }
}

crate::published! {
    impl GraphNode {
        Id: Str (id);
        Title: Str (title);
        Subtitle: Str (subtitle);
        Rows: Strings { get(s) s.rows.iter().map(|r| r.to_line()).collect::<Vec<String>>(); set(s, v) { s.rows = v.iter().map(|l| GraphRow::from_line(l)).collect(); }; }
        X: Int { get(s) s.x as i64; set(s, v) { let v: i64 = v; s.x = v as i32; }; }
        Y: Int { get(s) s.y as i64; set(s, v) { let v: i64 = v; s.y = v as i32; }; }
        Width: Int { get(s) s.width as i64; set(s, v) { let v: i64 = v; s.width = v.max(0) as i32; }; }
        Height: Int { get(s) s.height as i64; set(s, v) { let v: i64 = v; s.height = v.max(0) as i32; }; }
        Fill: Color (fill);
        Border: Color (border);
        HeaderColor: Color (header_color);
        TextColor: Color (text_color);
        Badge: Str (badge);
        BadgeColor: Color (badge_color);
        Hint: Str (hint);
        Visible: Bool (visible);
        Movable: Bool (movable);
        Group: Str (group);
    }
}

/// A line between two nodes.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphEdge {
    /// The `Id` of the node it leaves.
    pub from: String,
    /// The `Id` of the node it enters.
    pub to: String,
    /// A row's port of the source (the edge leaves at that row).
    pub from_port: String,
    pub to_port: String,
    pub kind: GraphEdgeKind,
    pub source_arrow: GraphArrow,
    pub target_arrow: GraphArrow,
    /// Beside the middle of the line.
    pub label: String,
    /// Near the source end (a multiplicity, a role).
    pub source_label: String,
    pub target_label: String,
    /// `clDefault`: the style's line color.
    pub color: Color,
    pub dashed: bool,
    pub hint: String,
    /// For the program's own use; not streamed.
    pub data: u64,
}

impl Default for GraphEdge {
    fn default() -> Self {
        GraphEdge {
            from: String::new(),
            to: String::new(),
            from_port: String::new(),
            to_port: String::new(),
            kind: GraphEdgeKind::Association,
            source_arrow: GraphArrow::Default,
            target_arrow: GraphArrow::Default,
            label: String::new(),
            source_label: String::new(),
            target_label: String::new(),
            color: Color::DEFAULT,
            dashed: false,
            hint: String::new(),
            data: 0,
        }
    }
}

impl GraphEdge {
    pub fn new(from: impl Into<String>, to: impl Into<String>, kind: GraphEdgeKind) -> Self {
        GraphEdge {
            from: from.into(),
            to: to.into(),
            kind,
            ..Default::default()
        }
    }
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    /// The head at the source, the kind's unless set.
    pub fn source_head(&self) -> GraphArrow {
        if self.source_arrow == GraphArrow::Default {
            self.kind.arrows().0
        } else {
            self.source_arrow
        }
    }
    pub fn target_head(&self) -> GraphArrow {
        if self.target_arrow == GraphArrow::Default {
            self.kind.arrows().1
        } else {
            self.target_arrow
        }
    }
    pub fn is_dashed(&self) -> bool {
        self.dashed || self.kind.dashed()
    }
}

impl CollectionItem for GraphEdge {
    fn display_name(&self) -> String {
        if self.from.is_empty() && self.to.is_empty() {
            "Edge".into()
        } else {
            format!("{} -> {}", self.from, self.to)
        }
    }
}

crate::published! {
    impl GraphEdge {
        From: Str (from);
        To: Str (to);
        FromPort: Str (from_port);
        ToPort: Str (to_port);
        Kind: Ident (kind);
        SourceArrow: Ident (source_arrow);
        TargetArrow: Ident (target_arrow);
        Label: Str (label);
        SourceLabel: Str (source_label);
        TargetLabel: Str (target_label);
        Color: Color (color);
        Dashed: Bool (dashed);
        Hint: Str (hint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_stream_as_lines() {
        let mut r = GraphRow::new("id").with_detail("INTEGER").with_port("id");
        r.bold = true;
        assert_eq!(r.to_line(), "id|INTEGER|id|b");
        assert_eq!(GraphRow::from_line(&r.to_line()), r);
        assert_eq!(GraphRow::new("plain").to_line(), "plain");
        assert_eq!(GraphRow::rule().to_line(), "---");
        assert!(GraphRow::from_line("---").separator);
        let mut d = GraphRow::new("x");
        d.dim = true;
        d.italic = true;
        assert_eq!(GraphRow::from_line(&d.to_line()), d);
    }

    #[test]
    fn kinds_pick_the_heads() {
        let e = GraphEdge::new("a", "b", GraphEdgeKind::Composition);
        assert_eq!(e.source_head(), GraphArrow::DiamondFilled);
        assert_eq!(e.target_head(), GraphArrow::None);
        let mut e = GraphEdge::new("a", "b", GraphEdgeKind::Realization);
        assert!(e.is_dashed());
        e.target_arrow = GraphArrow::Crow;
        assert_eq!(e.target_head(), GraphArrow::Crow);
    }
}
