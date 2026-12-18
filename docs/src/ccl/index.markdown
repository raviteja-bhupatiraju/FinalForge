# CCL Documentation

**CCL**, the Common Component Library, is the component library behind Final
Forge's forms. It is written in Rust and used from every language Final Forge
supports: Rust programs use the crate, and C, C++, Python, Go, Nim, Zig, OCaml,
Haskell and Craw programs use its C library. It holds
visual and non-visual components (buttons, grids, data sets, charts, dialogs...)
with published properties and events, a form file format (`.rfm`), and
widgetsets that put the same program on Win32, GTK, Qt or a text terminal. Your
programs link it statically. This is its reference and its guides, separate from
the help of the IDE ([Final Forge help](../index.html)), which covers designing
forms, writing code and running it.

## Start here

- **Which component do I use?** The [component reference](components/index.html)
  has <!-- gen:class-count --> classes in <!-- gen:palette-count --> groups. Each page starts with when to use the
  component, what not to use it for, and the members to set first.
- **Where is `Left`, `Font` or `OnClick` described?** Once, on the base class
  that introduces it: [Control](components/Control.html) for every visual control,
  [Component](components/Component.html) for everything. See the
  [object model](components/object-model.html).
- **Guides** for the areas that cut across components are in the contents on the
  left: styles and DPI, accessibility, localization, printing, data access and
  binding, the modern controls, charts and dashboards, and
  [the platforms CCL runs on](guides/platforms.html).

## How the component pages are organized

1. When to use the component, and when not to (with the alternative).
2. **Key members** and **events that matter**: the few to learn first.
3. The members the class itself introduces, with types, defaults and descriptions.
4. An index of inherited members, by name, each linking to its description.
5. An example: the `.rfm` and the Rust handler the designer writes.

The pages are generated from CCL itself (each class is constructed and its published
properties and events are read), so they match the Object Inspector. The key members
and the "when to use" text are written by hand in `docs/src/component-guides`.

## Contents

The guides are listed in the sidebar. The component reference, by palette page:

<!-- gen:palette -->
