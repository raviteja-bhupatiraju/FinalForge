# Diagrams: GraphView

`GraphView` draws node and edge diagrams: class and module diagrams,
data models, query plans, flow charts, dependency graphs. A node is a
box with a title and rows; an edge is a line between two nodes (or two
rows of them) with heads and labels. The user pans, zooms, selects and
drags; the program lays the boxes out and listens to events. It is a
Cargo feature of its own, `graph-view`.

## Nodes and edges

Nodes and edges are the `Nodes` and `Edges` collections. A node is named
by its `Id`; an edge names its ends by `From` and `To`.

| Node property | What it does |
|---|---|
| `Id`, `Title`, `Subtitle` | The name edges use, the caption, and a line above it (a stereotype). |
| `Rows` | The lines of the box: `text\|detail\|port\|flags`. The detail is right-aligned and dim, the port is what edges attach to, the flags are `b` (bold), `i` (italic), `d` (dim). A row of `---` is a rule. |
| `X`, `Y`, `Width`, `Height` | The place in graph units; a size of 0 is as large as the text needs. |
| `Fill`, `Border`, `HeaderColor`, `TextColor` | Colors; `clDefault` is the style's. A `HeaderColor` (or a `Subtitle`) gives the title a band. |
| `Badge`, `BadgeColor` | A short mark in the corner (`!`, a count). |
| `Hint` | Floats beside the pointer. |
| `Visible` | A hidden node is not drawn, laid out or hit, and its edges go with it. |
| `Movable`, `Group` | Whether it can be dragged; nodes of one group are kept together in a frame. |

| Edge property | What it does |
|---|---|
| `From`, `To`, `FromPort`, `ToPort` | The ends; with a port the edge leaves at that row. |
| `Kind` | `gkAssociation`, `gkDependency`, `gkInheritance`, `gkRealization`, `gkAggregation`, `gkComposition`, `gkFlow`, `gkForeignKey`, `gkPlain`: they pick the heads and whether it is dashed. |
| `SourceArrow`, `TargetArrow` | Override a head: `gaArrow`, `gaFilled`, `gaTriangle`, `gaDiamond`, `gaDiamondFilled`, `gaCrow`, `gaBar`, `gaNone`. |
| `Label`, `SourceLabel`, `TargetLabel` | Text at the middle and near either end (a multiplicity). |
| `Color`, `Dashed`, `Hint` | |

## The view

* **Pan**: drag empty space, drag with the middle button anywhere, or use
  the arrow keys when nothing is selected.
* **Zoom**: the wheel round the pointer (`WheelAction = gwScroll` makes the
  wheel scroll and Ctrl+wheel zoom), `+` and `-`. `MinZoom` and `MaxZoom`
  limit it. Below about 5 points the text is left out.
* **Fit**: `Home`, or `fit` in code, shows the whole graph.
* `ShowMinimap` adds an overview in the corner; click or drag in it to move.
* `ShowGrid` draws dots every `SnapToGrid` units (16 without a snap).

## Selection and dragging

A click selects a node (or an edge); Ctrl or Shift click toggles; Shift +
dragging empty space is a rubber band; Ctrl+A selects all; the arrow keys
move to the nearest box in that direction and Ctrl + arrow moves the
selection by a grid step. Dragging a selected node moves all selected ones;
`SnapToGrid` snaps them. `ReadOnly` turns dragging off.

| Event | When |
|---|---|
| `OnSelect` | The selection changed (`index` is the first node, `edge`, `count`). |
| `OnNodeMove` | A drag or a key is about to move a node; change `x`, `y` or clear `allow`. |
| `OnNodeClick`, `OnNodeDblClick` | A click or double click (or Enter) on a node, with the row. |
| `OnEdgeClick` | An edge was clicked. |
| `OnViewChange` | The user panned or zoomed. |

## Layout and routing

`auto_layout` places the visible nodes by `LayoutKind`:

* `glLayered`: edges run one way (`LayoutDirection`: `gdTopDown`,
  `gdLeftRight`, `gdBottomUp`, `gdRightLeft`); cycles are broken, long edges
  get virtual nodes, crossings are reduced and boxes are pulled towards their
  neighbors.
* `glTree`: a forest with parents centered over their children.
* `glForce`: springs and repulsion.
* `glGrid`: rows in index order.

`NodeGap` and `LayerGap` set the spacing. The same graph always gives the
same drawing. The functions are in `ccl::graphview::layout` for use without
the control.

`Routing` is `grOrthogonal` (horizontal and vertical runs around the other
boxes, leaving at the middle of a side or at a row's port), `grStraight` or
`grCurved`.

## Files

`to_svg` and `to_png` (or `save_to_file`, by extension) write the graph as
the control draws it, on a white page, without the selection.

```rust
use ccl::graphview::*;

let g = app.create_control::<GraphView>(Some(form.id()), form.id());
app[g].add_node(GraphNode::new("order", "Order").with_row(GraphRow::new("id").with_detail("int").with_port("id")));
app[g].add_node(GraphNode::new("customer", "Customer"));
app[g].add_edge(GraphEdge::new("order", "customer", GraphEdgeKind::ForeignKey).with_label("customer_id"));
app.with_taken_as::<GraphView, _>(g, |app, v| v.auto_layout(app, true));
```
