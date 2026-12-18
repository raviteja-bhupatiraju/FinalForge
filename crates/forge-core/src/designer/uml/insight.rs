//! What helps a first-time reader of a diagram: the scope line ("what am I
//! looking at, and why might a type be missing"), the legend's entries,
//! the words of a relation's tooltip, the filter box's matching, focus on a
//! selection and keyboard navigation between boxes.  All of it is pure
//! (no drawing), so it is tested here; [`super::view`] paints it.

use ccl::types::Point;

use super::diagram::{DiagramDoc, DiagramKind};
use super::scene::{EdgeKind, Scene};
use crate::model::Model;

impl EdgeKind {
    /// One line saying what the relation means (the legend and the tooltip).
    pub fn meaning(self) -> &'static str {
        match self {
            EdgeKind::Composition => "owns: the other is part of it and lives and dies with it",
            EdgeKind::Aggregation => "holds a shared reference to or a collection of",
            EdgeKind::Association => "refers to (a field of that type)",
            EdgeKind::Realization => "implements the interface or trait",
            EdgeKind::Generalization => "inherits from (base class, supertrait, embedded type)",
            EdgeKind::Dependency => "uses it in a method signature",
            EdgeKind::Uses => "imports (uses) the module",
            EdgeKind::Calls => "calls the function",
            EdgeKind::OneWay => "data flows one way",
            EdgeKind::TwoWay => "data flows both ways",
            EdgeKind::ToSource => "writes back to the source only",
            EdgeKind::ListLink => "fills a list",
            EdgeKind::TemplateLink => "puts several values together",
            EdgeKind::ForeignKey => "foreign key",
            EdgeKind::Reads => "reads the table",
        }
    }
}

/// The relations a class diagram draws, for the legend, in reading order.
pub const LEGEND_RELATIONS: &[EdgeKind] = &[
    EdgeKind::Generalization,
    EdgeKind::Realization,
    EdgeKind::Composition,
    EdgeKind::Aggregation,
    EdgeKind::Association,
    EdgeKind::Dependency,
];

/// What a module diagram's legend explains, besides the arrow.
pub const LEGEND_MODULE_NOTES: &[(&str, &str)] = &[
    (
        "uses",
        "the module imports (uses) the other; the arrow points at the one used",
    ),
    (
        "red",
        "mutual dependency: the two modules import each other, directly or in a short ring (normal for modules that work together)",
    ),
    (
        "folder",
        "a box that stands for the modules below it; its line says how many",
    ),
];

/// Marks before a member, and their meaning.
pub const LEGEND_MARKS: &[(&str, &str)] = &[
    ("+", "public"),
    ("~", "crate or package"),
    ("#", "protected (subclasses)"),
    ("-", "private"),
];

/// Text styles of members.
pub const LEGEND_STYLES: &[(&str, &str)] = &[
    ("italic", "abstract (a trait's or class's required member)"),
    ("underline", "static (no instance needed)"),
];

/// Stereotypes written in guillemets above a name.
pub const LEGEND_STEREOTYPES: &str = "\u{ab}struct\u{bb} \u{ab}enum\u{bb} \u{ab}trait\u{bb} \u{ab}interface\u{bb} \u{ab}class\u{bb}: what kind of type it is";

/// The words of a diagram's scope line.
#[derive(Clone, Debug, PartialEq)]
pub struct ScopeText {
    /// What is drawn: `Class diagram of module a::b: 12 types, 9 relations`.
    pub line: String,
    /// Why something may be missing (empty when nothing is).
    pub notes: Vec<String>,
}

impl ScopeText {
    /// The line and the notes as one sentence-style text.
    pub fn one_line(&self) -> String {
        if self.notes.is_empty() {
            self.line.clone()
        } else {
            format!(
                "{}  \u{00b7}  {}",
                self.line,
                self.notes.join("  \u{00b7}  ")
            )
        }
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The scope line of a class diagram: `unit` is the language's word for a
/// module ("module", "package"...).  Notes say what is left out and how to
/// get it.
pub fn class_scope(model: &Model, doc: &DiagramDoc, scene: &Scene, unit: &str) -> ScopeText {
    let types = scene.nodes.len();
    let relations = scene.edges.len();
    let counts = format!(
        "{}, {}",
        plural(types, "type", "types"),
        plural(relations, "relation", "relations")
    );
    let project = doc.title == "Project" || doc.title.starts_with("Project ");
    let (line, own, below) = if project {
        let scope = doc.title.strip_prefix("Project ").map(str::to_string);
        let shown_for = match &scope {
            Some(s) => format!("project part {s}"),
            None => "the whole project".to_string(),
        };
        let all = model.types_under(scope.as_deref()).len();
        (
            format!("Class diagram of {shown_for}: {counts}"),
            all,
            0usize,
        )
    } else {
        let own = model.types_in_module(&doc.title).len();
        let prefix = format!("{}::", doc.title);
        let below = model
            .modules
            .iter()
            .filter(|m| m.path.starts_with(&prefix) && m.types > 0)
            .count();
        (
            format!("Class diagram of {unit} {}: {counts}", doc.title),
            own,
            below,
        )
    };
    let mut notes = Vec::new();
    if types < own {
        notes.push(format!(
            "{} of this {} hidden (Add Type... brings them back)",
            plural(own - types, "type is", "types are"),
            if project { "scope" } else { unit },
        ));
    }
    if below > 0 {
        notes.push(format!(
            "types of {} below it are not included (see Project Class Diagram)",
            plural(below, &format!("sub{unit}"), &format!("sub{unit}s"))
        ));
    }
    // Relations that lead to a type that is not drawn.
    let shown: std::collections::HashSet<&str> = doc.elements.iter().map(String::as_str).collect();
    let outgoing = model
        .relations
        .iter()
        .filter(|r| shown.contains(r.from.as_str()) != shown.contains(r.to.as_str()))
        .filter(|r| shown.contains(r.from.as_str()) || shown.contains(r.to.as_str()))
        .count();
    if outgoing > 0 {
        notes.push(format!(
            "{} to types not shown (right-click a box: Add Related Types)",
            plural(outgoing, "relation leads", "relations lead")
        ));
    }
    let o = &doc.options;
    if o.public_only {
        notes.push("public members only".into());
    }
    if !o.show_fields {
        notes.push("fields hidden".into());
    }
    if !o.show_methods {
        notes.push("methods hidden".into());
    }
    if !o.show_dependencies {
        let hidden = hidden_dependencies(model, doc);
        notes.push(if hidden > 0 && relations == 0 {
            format!(
                "no relations are drawn, but {} method dependencies exist (turn on Method dependencies to draw them)",
                hidden
            )
        } else if hidden > 0 {
            format!("method dependencies off ({hidden} not drawn)")
        } else {
            "method dependencies off".into()
        });
    }
    ScopeText { line, notes }
}

/// The method dependencies (dashed lines) that are not drawn because the
/// option is off: how many there are between the drawn types.
pub fn hidden_dependencies(model: &Model, doc: &DiagramDoc) -> usize {
    if doc.options.show_dependencies {
        return 0;
    }
    let shown: std::collections::HashSet<&str> = doc.elements.iter().map(String::as_str).collect();
    model
        .relations
        .iter()
        .filter(|r| r.kind == crate::model::RelKind::Dependency)
        .filter(|r| {
            r.from != r.to && shown.contains(r.from.as_str()) && shown.contains(r.to.as_str())
        })
        .count()
}

/// The scope line of a module or call diagram.
pub fn other_scope(model: &Model, doc: &DiagramDoc, scene: &Scene) -> ScopeText {
    let n = scene.nodes.len();
    let mut notes = Vec::new();
    if doc.kind == DiagramKind::Modules {
        let keys: std::collections::HashSet<&str> =
            scene.nodes.iter().map(|n| n.key.as_str()).collect();
        let krate = doc.title.as_str();
        let hidden = model
            .modules
            .iter()
            .filter(|m| {
                (m.types > 0 || m.functions > 0)
                    && !keys.contains(m.path.as_str())
                    && (krate == "all"
                        || m.path == krate
                        || m.path.starts_with(&format!("{krate}::")))
            })
            .count();
        let folders = scene
            .nodes
            .iter()
            .filter(|n| n.stereotype.as_deref() == Some("folder"))
            .count();
        if hidden > 0 {
            notes.push(format!(
                "{} grouped into the {} shown (a box says how many it holds)",
                plural(hidden, "module is", "modules are"),
                if folders > 0 {
                    "folders and modules"
                } else {
                    "modules"
                }
            ));
        }
        let red = scene.edges.iter().filter(|e| e.alert).count();
        if doc.options.mark_cycles {
            if red > 0 {
                notes.push(format!(
                    "{} in red: between modules that import each other (mutual dependency, normal for modules that work together; see Legend)",
                    plural(red, "import", "imports"),
                ));
            }
        } else {
            notes.push("mutual dependencies are not marked".into());
        }
    }
    let line = match doc.kind {
        DiagramKind::Modules => format!(
            "Module dependencies of {}: {}, {}",
            doc.title,
            plural(n, "module", "modules"),
            plural(scene.edges.len(), "import", "imports")
        ),
        DiagramKind::Calls => format!(
            "Call hierarchy of {}: {}, {}",
            doc.title,
            plural(n, "function", "functions"),
            plural(scene.edges.len(), "call", "calls")
        ),
        _ => doc.title.clone(),
    };
    ScopeText { line, notes }
}

impl Scene {
    /// The tooltip of edge `i`: who relates to whom, how, and through which
    /// field.
    pub fn edge_tip(&self, i: usize) -> String {
        let Some(e) = self.edges.get(i) else {
            return String::new();
        };
        let name = |k: usize| self.nodes.get(k).map(|n| n.title.as_str()).unwrap_or("?");
        if e.parts.len() >= 2 {
            let mut s = format!(
                "{} \u{2192} {}: {} {}s",
                name(e.from),
                name(e.to),
                e.parts.len(),
                e.kind.name()
            );
            for (role, mult) in &e.parts {
                let role = role.as_deref().unwrap_or("");
                match mult.as_deref().filter(|m| *m != "1") {
                    Some(m) => s.push_str(&format!("\n  \u{b7} {role} ({m})")),
                    None => s.push_str(&format!("\n  \u{b7} {role}")),
                }
            }
            s.push_str(&format!("\n{} {}", name(e.from), e.kind.meaning()));
            return s;
        }
        let mut s = format!(
            "{} \u{2192} {}: {}",
            name(e.from),
            name(e.to),
            e.kind.name()
        );
        if e.kind == EdgeKind::Uses && e.weight > 0 {
            s.push_str(&format!(" ({})", plural(e.weight, "import", "imports")));
        }
        let mut via = Vec::new();
        if let Some(l) = e.label.as_ref().filter(|l| !l.is_empty()) {
            via.push(format!("field {l}"));
        }
        if let Some(m) = e.multiplicity.as_ref().filter(|m| !m.is_empty()) {
            via.push(format!("multiplicity {m}"));
        }
        if !via.is_empty() {
            s.push_str(&format!(" ({})", via.join(", ")));
        }
        s.push_str(&format!("\n{} {}", name(e.from), e.kind.meaning()));
        if e.alert {
            s.push_str(&format!(
                "\nMutual dependency: {} depends on {}, directly or through other modules, and the other way round. That is normal for modules that work together; the Mark mutual dependencies option hides this.",
                name(e.to),
                name(e.from)
            ));
        }
        s
    }

    /// The edge whose route passes within `tol` of diagram point `p`.
    pub fn edge_near(&self, p: Point, tol: f64) -> Option<usize> {
        let routes = self.routes();
        let pt = (p.x as f64, p.y as f64);
        let mut best: Option<(usize, f64)> = None;
        for (k, route) in routes.iter().enumerate() {
            for w in route.windows(2) {
                let d = super::scene::seg_dist(
                    pt,
                    (w[0].x as f64, w[0].y as f64),
                    (w[1].x as f64, w[1].y as f64),
                );
                if d <= tol && best.is_none_or(|(_, b)| d < b) {
                    best = Some((k, d));
                }
            }
        }
        best.map(|(k, _)| k)
    }

    /// `set` and the boxes next to it (one relation away), as flags by box.
    pub fn neighborhood(&self, set: &[usize]) -> Vec<bool> {
        let mut near = vec![false; self.nodes.len()];
        for &i in set {
            if let Some(x) = near.get_mut(i) {
                *x = true;
            }
        }
        for e in &self.edges {
            if set.contains(&e.from) && e.to < near.len() {
                near[e.to] = true;
            }
            if set.contains(&e.to) && e.from < near.len() {
                near[e.from] = true;
            }
        }
        near
    }

    /// The boxes whose title, stereotype or member rows contain `query`
    /// (ignoring case); none for an empty query.
    pub fn matching(&self, query: &str) -> Vec<usize> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        (0..self.nodes.len())
            .filter(|&i| {
                let n = &self.nodes[i];
                n.title.to_lowercase().contains(&q)
                    || n.compartments
                        .iter()
                        .flatten()
                        .any(|r| r.text.to_lowercase().contains(&q))
            })
            .collect()
    }

    /// The box to select when an arrow key is pressed with `from` selected:
    /// the nearest one in direction `(dx, dy)` (a unit step), preferring
    /// the ones straight ahead.
    pub fn neighbor_in_direction(&self, from: usize, dx: i32, dy: i32) -> Option<usize> {
        let c = |i: usize| {
            let r = self.nodes[i].rect();
            (
                (r.left + r.right) as f64 / 2.0,
                (r.top + r.bottom) as f64 / 2.0,
            )
        };
        let (fx, fy) = c(from);
        let mut best: Option<(usize, f64)> = None;
        for i in 0..self.nodes.len() {
            if i == from {
                continue;
            }
            let (x, y) = c(i);
            let (along, across) = if dx != 0 {
                ((x - fx) * dx as f64, (y - fy).abs())
            } else {
                ((y - fy) * dy as f64, (x - fx).abs())
            };
            if along <= 1.0 {
                continue;
            }
            let score = along + 2.0 * across;
            if best.is_none_or(|(_, b)| score < b) {
                best = Some((i, score));
            }
        }
        best.map(|(i, _)| i)
    }

    /// The box to select first when nothing is: the top-left one.
    pub fn first_box(&self) -> Option<usize> {
        (0..self.nodes.len()).min_by_key(|&i| {
            let r = self.nodes[i].rect();
            (r.top / 40, r.left)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::designer::uml::scene::{Edge, Node, NodeKind};
    use ccl::types::Size;

    fn node(key: &str, x: i32, y: i32) -> Node {
        Node {
            key: key.into(),
            kind: NodeKind::Type(crate::model::TypeKind::Struct),
            title: key.into(),
            stereotype: None,
            template: None,
            tags: None,
            compartments: Vec::new(),
            group: String::new(),
            at: None,
            pos: Point::new(x, y),
            size: Size::new(100, 50),
            alert: false,
            header_h: 20,
            row_h: 14,
            focus: false,
        }
    }

    fn scene() -> Scene {
        let mut e = Edge::new(0, 1, EdgeKind::Association);
        e.label = Some("customer".into());
        e.multiplicity = Some("*".into());
        Scene {
            nodes: vec![
                node("Order", 0, 0),
                node("Customer", 200, 0),
                node("Item", 0, 200),
            ],
            edges: vec![e],
            ..Default::default()
        }
    }

    #[test]
    fn an_edge_tip_names_both_ends_the_kind_and_the_field() {
        let tip = scene().edge_tip(0);
        assert!(
            tip.starts_with(
                "Order \u{2192} Customer: association (field customer, multiplicity *)"
            ),
            "{tip}"
        );
        assert!(tip.contains("refers to"), "{tip}");
    }

    #[test]
    fn the_neighborhood_is_the_set_and_what_is_one_relation_away() {
        let s = scene();
        assert_eq!(s.neighborhood(&[0]), vec![true, true, false]);
        assert_eq!(s.neighborhood(&[2]), vec![false, false, true]);
    }

    #[test]
    fn matching_ignores_case_and_empty_matches_nothing() {
        let s = scene();
        assert_eq!(s.matching("CUST"), vec![1]);
        assert!(s.matching("  ").is_empty());
    }

    #[test]
    fn arrows_go_to_the_nearest_box_in_that_direction() {
        let s = scene();
        assert_eq!(s.neighbor_in_direction(0, 1, 0), Some(1));
        assert_eq!(s.neighbor_in_direction(0, 0, 1), Some(2));
        assert_eq!(s.neighbor_in_direction(0, -1, 0), None);
        assert_eq!(s.first_box(), Some(0));
    }

    #[test]
    fn an_edge_is_found_near_its_route() {
        let s = scene();
        let routes = s.routes();
        let mid = routes[0][routes[0].len() / 2];
        assert_eq!(s.edge_near(mid, 4.0), Some(0));
        assert_eq!(s.edge_near(Point::new(1000, 1000), 4.0), None);
    }
}
