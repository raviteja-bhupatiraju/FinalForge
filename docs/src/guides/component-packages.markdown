# Component packages

A **package** adds components to the Tool Palette, like a Delphi `.dpk`.
It is an ordinary Rust crate of components with a `register_classes`
function, and a package file, `name.rpk`, beside its `Cargo.toml`:

```toml
# gauges.rpk
description = "A gauge and a counter."
palette = "Gauges"            # the palette page
```

```rust
pub fn register_classes(classes: &mut ccl::component::ClassRegistry) {
    classes.register::<Gauge>();
    classes.register::<Counter>();
}
```

`packages/gauges` in the Final Forge sources is a complete example.

## Making one

**File > New Items... > Applications > Dynamic Package** creates a
package crate with its `.rpk` and a sample component (`Badge`), and
offers to install it.

## Installing and removing

- **Component > Install Package...** picks a package's `.rpk` (or its
  `Cargo.toml`). Final Forge is not rebuilt: it builds a small
  design-time library around the package, loads it, and the package's
  classes join the palette on their page.
- Installed packages load again at every start; **Component > Rebuild
  Packages** rebuilds them.
- **Component > Uninstall Package...** removes one; **Component > Reset
  Packages to Defaults...** goes back to the packages Final Forge ships
  with (the data engines and Python4Rust).

A program whose form uses a package's classes gets the package as a
dependency, and links only the classes it uses.

## Writing a component

A component is a struct with a base, a `published!` block listing its
properties and events, and an entry in `register_classes`:

```rust
#[derive(Debug)]
pub struct Gauge { ctl: ControlBase, value: i32, max: i32, pub on_full: Event<()> }

impl_component!(Gauge, class = "Gauge", control = ctl);
impl Component for Gauge {}
impl Control for Gauge {
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) { /* draw it */ }
}
impl Gauge {
    ccl::property! {
        /// `Max`: the value at which the gauge is full.
        max, set_max: i32 => Dirty::PAINT;
    }
}
published! {
    impl Gauge {
        @base ctl;                       // Left, Top, Anchors, Font, OnClick...
        Max: Int (max, set_max);
        OnFull: Event (on_full);
    }
}
```

Everything a control does (alignment, anchors, fonts, hints, focus,
mouse and keyboard, actions, popup menus) comes from `ControlBase`, and
the designer can place and edit the new control at once. The doc comment
`` /// `Max`: ... `` is what this help's component reference shows as the
property's description.

**Limits.** A package's events get handler stubs taking `()` (custom
argument types are written by hand), and collection properties of package
classes are not edited in the designer.
