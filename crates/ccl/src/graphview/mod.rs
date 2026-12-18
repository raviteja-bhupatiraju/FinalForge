//! `GraphView`: a canvas for node and edge diagrams (class and module
//! diagrams, data models, query plans, flow charts, dependency graphs).
//!
//! * Nodes are boxes with a title, a subtitle, rows (fields, methods,
//!   columns) with a right-aligned detail, colors, a badge and a hint;
//!   edges join two nodes (or two rows of them, by port) with a kind that
//!   picks the heads (inheritance, composition, foreign key, ...), labels at
//!   the middle and at both ends, and a color.
//! * Pan (drag empty space, middle button, arrow keys), zoom (wheel round
//!   the pointer, `+`/`-`), fit to the window (`Home`, [`GraphView::fit`]),
//!   an optional minimap.
//! * Selection (click, Ctrl/Shift click, a rubber band with Shift drag, arrow
//!   keys to the nearest box), dragging boxes with an optional grid snap,
//!   `OnNodeMove` may change or refuse a move.
//! * [`GraphView::auto_layout`]: layered (hierarchical), tree, force-directed
//!   or grid; nodes of a group stay together in a frame.
//! * Edges are routed orthogonally around the boxes (or straight, or as
//!   curves), attached to the row of their port.
//! * Export to SVG and PNG ([`GraphView::to_svg`], [`GraphView::save_to_file`]).
//!
//! ```text
//! object Graph1: GraphView
//!   Routing = grOrthogonal
//!   Nodes = <
//!     item
//!       Id = 'order'
//!       Title = 'Order'
//!       HeaderColor = clBlue
//!       Rows = ('id|int|id|b' 'customer_id|int|cust')
//!       X = 0
//!       Y = 120
//!     end
//!     item
//!       Id = 'customer'
//!       Title = 'Customer'
//!       Rows = ('id|int|id|b' 'name|text')
//!     end>
//!   Edges = <
//!     item
//!       From = 'order'
//!       To = 'customer'
//!       FromPort = 'cust'
//!       ToPort = 'id'
//!       Kind = gkForeignKey
//!     end>
//! end
//! ```
//!
//! A row streams as `text|detail|port|flags` (`b` bold, `i` italic, `d`
//! dim); a row of `---` is a rule.  A node with no `Width` or `Height` is
//! as large as its text needs; without a position it lies at the origin
//! until [`GraphView::auto_layout`] places it.
//!
//! The layout ([`layout`]), the routing ([`route`]) and the drawing
//! ([`scene`]) are plain functions of sizes, rectangles and a canvas, so
//! programs can use them without the control.

pub mod export;
pub mod layout;
pub mod model;
pub mod route;
pub mod scene;
mod view;

pub use layout::{GraphDirection, GraphLayoutKind, LayoutOptions};
pub use model::{GraphArrow, GraphEdge, GraphEdgeKind, GraphNode, GraphRouting, GraphRow};
pub use view::{
    GraphEdgeArgs, GraphHit, GraphNodeArgs, GraphNodeMoveArgs, GraphSelectArgs, GraphView,
    GraphWheel,
};

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    view::register_classes(classes);
}
