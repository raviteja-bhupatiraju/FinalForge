# Layout and sizing

Every visual control inherits the same layout members from [Control](../components/Control.html),
so a form lays out the same way whatever the controls are. Sizes and positions are in
logical pixels (96 DPI); see [High DPI and scaling](dpi.markdown) for how they scale.

## Placing a control

- **Left, Top, Width, Height** place it by hand inside its parent.
- **Align** docks it to a side of its parent (`alTop`, `alBottom`, `alLeft`, `alRight`) or
  fills what is left (`alClient`). Docked controls are laid out in order, so put the
  toolbar and status bar first and the `alClient` control last.
- **Anchors** keep a distance to the parent's sides when it resizes. `[akLeft, akTop]` is the default;
  add `akRight` and `akBottom` to stretch with the parent.
- **AnchorSideLeft, AnchorSideTop, AnchorSideRight, AnchorSideBottom** glue a side to a sibling
  instead of the parent, which is how you keep a label beside its edit.

## Space and size limits

- **BorderSpacing** keeps space around a control (`Left`, `Top`, `Right`, `Bottom`, `Around`).
- **Constraints** set the smallest and largest size the control can be given.
- **AutoSize** lets the control size itself to its content.

## Letting a container arrange its children

**ChildSizing** arranges the children automatically: its `Layout` is `cclNone` (the
children stay where they are) or a grid filled row by row or column by column, with
`ControlsPerLine`, the spacings, and how the children `Enlarge` or `Shrink` with the parent.
For the common cases a container does it for you: [StackPanel](../components/StackPanel.html)
for a row or column of controls, [SplitView](../components/SplitView.html) and
[PairSplitter](../components/PairSplitter.html) for resizable areas,
[DockHost](../components/DockHost.html) for panes the user docks, splits and rearranges,
[CardPanel](../components/CardPanel.html) and [Notebook](../components/Notebook.html) for
pages, [CaptionPanel](../components/CaptionPanel.html) for a captioned group. The
[Layout page of the reference](../components/layout.html) lists them with advice on when to
use each.

## Where to look

The members above are described, with their types and defaults, on
[Control](../components/Control.html). In the designer, drag the anchor pins on the selected
control; see the Final Forge help on the form designer for the visual workflow.
