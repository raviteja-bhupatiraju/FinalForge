# Accessibility

People who use a screen reader (Narrator, NVDA or JAWS on Windows, Orca on
Linux) or only a keyboard can use the programs you build with Final Forge.
This page shows what CCL does for them and how to check a form.

## What your program gets

When a form sets one of the accessibility properties, Final Forge turns on
CCL's `accessibility` feature for the program. You can also turn it on in
`Cargo.toml` (`ccl = { ..., features = ["accessibility"] }`). Programs
without it are exactly as small as before.

- **Native controls** (buttons, edits, check boxes, list and combo boxes)
  are read by the screen reader as Windows or GTK describe them. CCL adds
  the name from `AccessibleName`, or from the `Label` whose `FocusControl`
  is the control, and the hint as the description.
- **Controls CCL paints** (grids, tree and list views, tab bars, toggle
  switches, track bars, charts, labels, panels, the code editor...) get a
  full description: their role ("table", "tree", "tab"), name, value,
  states (checked, expanded, selected, disabled, read-only) and their
  parts: the tabs of a tab bar, the rows and cells of a grid, the nodes of
  a tree view, the items of a list view. A screen reader can also act on
  them: press, toggle, select a tab or cell, expand or collapse a node, set
  a value or move a slider.
- On Linux (GTK), painted controls get their role, name and description;
  their parts (cells, tabs, nodes) are not described yet.

## The properties

Every control has three properties in the **Accessibility** category of
the Object Inspector:

| Property | What it is for |
|---|---|
| `AccessibleName` | What the control is called ("First name"). Leave it empty when the caption says it, or when a `Label` names the control through its `FocusControl`. |
| `AccessibleDescription` | More about it. Empty: the `Hint`. |
| `AccessibleRole` | What kind of control it is, when the default is wrong (a panel that works as a button: `arPushButton`). |

## Checking a form

**Tools > Check Form Accessibility** (Shift+Ctrl+F11) checks the form open
in the designer and lists in **Messages** what a screen reader or keyboard
user would trip over:

- controls you can tab to that have **no accessible name** (no caption, no
  `AccessibleName`, no label pointing at them);
- text with **low contrast** between `Font.Color` and `Color` (under 4.5:1,
  or 3:1 for large text, as WCAG 2.1 asks);
- a **tab order** that does not follow the reading order (top to bottom,
  left to right): fix it with **Edit > Tab Order**;
- controls that take the focus but are **not tab stops**.

## Testing with a screen reader

- Windows: start Narrator with **Ctrl+Win+Enter**, run your program and
  press **Tab** through the form. Accessibility Insights for Windows shows
  the UI Automation tree.
- Linux: start Orca (**Super+Alt+S** on GNOME); Accerciser shows the
  AT-SPI tree.
