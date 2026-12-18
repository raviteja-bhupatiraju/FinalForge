# Visual form inheritance

Several windows often share a layout: a dialog with a header and OK /
Cancel buttons, a data-entry form with a navigator. With **visual form
inheritance** you design the common part once, as an *ancestor* form, and
make *descendant* forms that start from it and add or change things. A
later change to the ancestor shows up in every descendant.

## Making an inherited form

1. Open a project that has the ancestor form.
2. **File > New Items...** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>N</kbd>),
   page **Files**, item **Inherited Form**.
3. In **Inherit From**, pick the ancestor (the project's forms are listed,
   inherited ones included).

Final Forge adds a new unit (for example `unit2.rfm` and `unit2.rs`) and
creates the form at start-up in `main.rs`. The designer shows the whole
form: the ancestor's components and yours.

## Working in the descendant

- Inherited components are marked **[inherited]** in the Structure tree.
- **Move, resize and change** inherited components as usual. Changed
  properties show in **bold** in the Object Inspector.
- **Add** new components anywhere, including inside inherited containers.
- **Revert to Inherited** (right-click a property or event in the
  inspector, or a component in the designer) goes back to the ancestor's
  value.
- Inherited components cannot be **deleted** or **renamed**: they belong
  to the ancestor ("Cannot delete X: it was introduced in the ancestor
  form Form1"). Hide one with `Visible = False` instead.

## Events

Inherited components keep the ancestor's handlers, which the ancestor's
unit registers. Give an inherited event a new handler in the descendant
to override it. The descendant's own handlers are prefixed with its name
(`form2_button2_click`), so they never clash with the ancestor's.

## What is saved

The descendant's `.rfm` holds only the differences:

```pascal
inherited Form2: Form1
  Caption = 'Customer'
  inherited OKButton: Button
    Caption = 'Save'
  end
  object NotesMemo: Memo
    Left = 16
    Top = 120
  end
end
```

- `inherited Form2: Form1` names the ancestor form.
- `inherited X: Class ... end` blocks change an ancestor component (under
  another parent, they move it there).
- `object` blocks are components the descendant adds.
- A value reset to empty is written out (`Caption = ''`, `OnClick = nil`).

The unit says which form it inherits from:

```rust
ccl::form! {
    pub Form2 in "unit2.rfm" inherits crate::unit1::Form1 {
        // every component, the inherited ones included
    }
}
```

At run time CCL loads the ancestor's form and then the descendant's
differences. Chains of several levels work; a form cannot inherit from
itself. The ancestor's `.rfm` must be in the same folder.

## In Nim and Zig projects

Inherited forms work the same way in Nim and Zig projects. The
descendant's unit builds on its ancestor's:

- **Nim:** the form's type is `object of Form1` (its form module imports
  the ancestor's unit), so the ancestor's components (`self.Button1`) and
  handlers apply to it; a proc of the same name in the descendant's unit
  overrides an inherited handler.
- **Zig:** the form's `Handlers` holds the ancestor's in its `ancestor`
  field; they run unless the descendant has a function of the same name.

The program loads the ancestor's `.rfm` and then the descendant's
(`ccl_load_form_chain` in CCL's C ABI). See [Nim and Zig](nim-zig.markdown).
