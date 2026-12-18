# Model views (UML)

The **Model** menu draws your code as UML diagrams: class diagrams of a
module's types or of the whole project, the dependencies between modules,
the implementations of a trait, and call hierarchies. The diagrams are
read from the code and stay in step with it. For Rust you can also change
the code from a diagram; the other languages' diagrams are read-only (edit
the code and the diagram follows; the right-click menu says so in a grayed
line instead of offering edits).

![A class diagram: structs with their fields, composition between them](../images/class-diagram.png)

## The diagrams

| Model menu | Shows |
|---|---|
| **Class Diagram** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>D</kbd>) | the types declared in the active file's module (not its submodules), or, when the file declares none or no file is open, in a module you pick (crate-qualified, with the number of types; the active file's crate first, type to filter) |
| **Project Class Diagram** | the types of every module of the project, grouped by module. A project of more than 150 types asks first which crate or module to draw (typing filters the list; the first line draws everything anyway) |
| **Show in Class Diagram** | selects the type at the caret in its module's diagram |
| **Module Dependencies** | the project's modules and their imports (`use` in Rust, `import` and the like elsewhere): the modules that hold something or take part in an import, at the depth where there are at most 60 (see [Module Dependencies](#module-dependencies)) |
| **Trait Implementations** | the trait at the caret (or one you pick), its supertraits and every type implementing it |
| **Call Hierarchy** (see the keys below) | the callers and callees of the function at the caret (uses the language server) |
| **Open Diagram...**, **Export Diagram...**, **Refresh Code Model** | saved diagrams, SVG/PNG export, re-reading the code |

The code editor's right-click menu has Show in Class Diagram, Call
Hierarchy and Trait Implementations too.

The key of **Call Hierarchy** depends on the key profile (Tools > Options >
Keyboard, see [Keyboard shortcuts](keyboard-shortcuts.markdown)):

| Delphi | Eclipse | IntelliJ IDEA | VS Code | Visual Studio |
|---|---|---|---|---|
| <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>H</kbd> (the menu's own key) | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>H</kbd> | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>H</kbd> | <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>H</kbd> | <kbd>Ctrl</kbd>+<kbd>K</kbd> <kbd>Ctrl</kbd>+<kbd>T</kbd> |

Relations are drawn in UML notation: composition and aggregation
(diamonds) from a field's type, association, realization (implemented
traits and interfaces), generalization (base classes, supertraits,
embedded Go types), dependency, with roles and multiplicities; types are
grouped by module, with visibility marks and stereotypes (`class`,
`interface`, `protocol`, `typeclass`, `record`, `module`, `struct`...),
abstract members in italics and static ones underlined. A base class from
outside the project (a framework's, or a typeclass's, trait's or
interface's supertypes) is written in the box (`extends X`), never drawn
as a box of its own.

**Notation.** Types are written the way the project's language writes
them, not in Rust's words: `[Circle]`, `Maybe Style`, `Circle -> IO ()` in
Haskell, `Circle list` in OCaml, `list[Item]`, `Customer | None` in
Python, `[]*Node`, `map[string]Node` in Go, `?*Node`, `[]u8` in Zig,
`seq[Node]`, `ref Node` in Nim, `Point[]`, `Map<K, V>` in TypeScript,
`std::vector<Widget>` in C++. The model keeps one normalized form for all
languages, so some distinctions are lost on the way back (a Haskell `Set`
and `Vector` both read as lists, `IntMap` as a map); the type's own name
is always what the source says. Modules read the way the language names
them, without the project's name: `shop.models` for the file
`shop/models/models.py` (a file named like its folder is not repeated), `store`
for a Go package. Their full path is still what identifies a module.

**Several relations between two boxes** are one line: its label names the
fields when there are few (`origin, points`) and counts them otherwise
(`4 relations`); hover for the list with each field's multiplicity.
A type that refers to itself has a loop at its right side, with the
field names beside it.

## Reading a diagram

**The scope line.** Under the tool bar one line says what the diagram
shows: `Class diagram of module a::b: 12 types, 9 relations`, or `Class
diagram of the whole project: 140 types, ...`. After it come the reasons
something may be missing, for example *3 types are hidden* (Del hid them;
**Add Type...** brings them back), *types of 2 submodules below it are not
included* (a module's diagram holds the types declared directly in it; the
submodules are separate entries in the module list, and **Project Class
Diagram** draws them all), *4 relations lead to types not shown* (right-click
a box, **Add Related Types**), and the options that thin the drawing (public
members only, fields or methods hidden, method dependencies off). Hover the
line for the same text as a tooltip.

**The legend.** The **?** button on the tool bar (or **Show Legend** in the
right-click menu of empty space) draws a legend over the diagram: every
relation with a small drawing of its line, the visibility marks (`+` public,
`~` crate or package, `-` private), italic for abstract and underline for
static members, and the stereotypes in guillemets. <kbd>L</kbd> in the diagram shows or hides it too; <kbd>Esc</kbd> closes it.

| Drawing | Relation | Meaning |
|---|---|---|
| hollow triangle, solid line | generalization | inherits from (base class, supertrait, embedded type) |
| hollow triangle, dashed line | realization | implements the interface or trait |
| filled diamond | composition | owns: the other is part of it |
| hollow diamond | aggregation | holds a shared reference or a collection |
| open arrow | association | refers to it (a field of that type); the field's name and a multiplicity (`*`, `0..1`) sit at the far end |
| open arrow, dashed | dependency | uses it in a method signature (**Method dependencies**) |

**Hover** a line for a tooltip such as `Order -> Customer: association (field
customer, multiplicity 1)` with a sentence on what the kind means.

**Selecting a box** washes out every box that is more than one relation away
and its lines, so the box's neighbors stand out and its lines turn blue.
<kbd>Esc</kbd> clears the selection.

**Mutual dependencies** are marked in the module diagram: red lines and a red
border on modules that import each other, directly or in a short ring of
at most six modules. In a larger tangle only the pairs that import each other
directly are red, so that the mark keeps saying something. It is not an
error; modules of one crate use each other all the time. **Mark mutual
dependencies** in the option row turns the marking off, the legend and the
tooltip of a red line say what it means.

**The filter box** on the tool bar washes out the boxes whose name and member
rows do not contain the text and counts the matches in the scope line;
<kbd>Enter</kbd> selects the first match and scrolls to it.

## Module Dependencies

The diagram shows the modules that hold types or functions or take part in
an import, as boxes with a summary of what they hold (`3 structs, 2 unions,
1 alias, 7 fns`: unions, aliases, error sets, classes, interfaces and the
language's other kinds are counted under their own names) and, for up to six
modules at a time, the names of their types. A crate's root module is a box
of its own. It works the same for a Rust crate and for a project whose
files sit in `src/`, `lib/` or `app/` (Python, Haskell, OCaml, Zig, Nim,
TypeScript, Go and C++ projects): the folders every module shares are not
drawn.

With more than 60 modules the diagram shows the deepest level that has at
most 60 boxes; a **folder** box stands for the modules below it (its line
says how many: `12 modules`), and the scope line says how many modules were
grouped. An imported module that is not drawn counts as the box that stands
for it, so no import is lost. The check box **Compact layout** and the
**Layout** button work as in class diagrams. A diagram made by an earlier
version that came out empty picks the modules again by itself.

## Big diagrams

- **Layout.** The boxes are laid out in layers (a trait above its
  implementations, a whole above its parts). A drawing that would be a long
  thin strip, or that would have to be shown at less than half size while a
  wrapped drawing shows much larger, is **compacted**: the layers are cut
  into columns (or long layers into several rows) so that the drawing has
  the shape of the window; a ring of twelve classes that was one column
  3500 pixels high becomes four columns of three. The check box **Compact
  layout** shows when it was used; checking or clearing it lays the diagram
  out again and decides for good (Layout lays out again by the same
  choice).
- **The layout is remembered.** The automatic layout is saved in the
  diagram's file with the positions you set, so refreshing after a code edit
  never moves a box; a type that is new gets a place below the others. When
  most of the drawn types have no saved place (a diagram of a different
  set of types) the layout is made again. Diagrams of more than 400 boxes
  are laid out afresh each time instead of being saved.
- **A hint and an overview.** When the window shows only part of the diagram,
  a yellow hint at the bottom says *Showing part of the diagram: press F to
  fit it all, or click the overview*, and a small overview of the whole
  diagram appears at the bottom right, with a frame for what the window
  shows; a click in it scrolls there. <kbd>F</kbd> and <kbd>Home</kbd> fit
  the whole diagram.

## What is scanned

The model holds the project's own code and nothing else, so nothing
outside it is ever drawn or offered by **Add Type...**: no std, no
dependencies, no primitives. Left out are the folders of build output and
other people's code: `target`, `node_modules`, `vendor`, `third_party`,
`dist`, `build` (for languages that put output there), `__pycache__`,
virtual environments and `site-packages`, `.git`, `zig-cache`,
`nimcache`, `dist-newstyle`, `_build` and the like, plus anything the
project's `.gitignore` ignores.

For Rust that is every crate of the project (all workspace members and
path dependencies below the project folder): modules are followed from
`lib.rs`, `main.rs`, `src/bin/*`, `[lib]`/`[[bin]]` paths and `examples/*`
through their `mod` declarations, including `#[path = "..."]` files (also
outside the crate's `src`), `mod.rs` and `name.rs` layouts and modules
nested in inline `mod { }`; a file in `src` that no declaration reaches is
still read by its place in the folder. `#[cfg(test)]` modules, `tests/`
and `benches/` are not drawn. Structs (also tuple and unit structs),
enums with data, unions, traits, type aliases and generics, `pub(crate)`
and other visibilities, and `impl` blocks (inherent and trait: the
relations) are read. Not seen: `include!`d files and types declared inside
function bodies.

**Types declared by macros** are read in two cases, and drawn like any other
type (a click on its box goes to the macro invocation):

- a macro the project defines with `macro_rules!` (in the same file, later in
  it, or in another file of the crate) is expanded where it is invoked, and
  the structs, enums, traits and `impl` blocks it produces are modeled. The
  expander is a bounded approximation for the model, not the compiler's: it
  follows at most 8 levels of macros calling macros, 400 expansions per
  file and a limit on the size of one expansion, ignores hygiene, and gives
  up quietly on a macro it does not understand;
- the items inside the wrapper macros `bitflags!` and `cfg_if!` (every
  branch of a `cfg_if!`) are read as if they were written outside it.

Not modeled: procedural macros, the output of `#[derive]` and other
attributes, and macros of dependencies, apart from those two wrappers. Their
types, and the `impl` blocks they write, are missing from the diagram.
The **Outline** lists the structs, enums and traits that macros declare too,
with the note "declared by a macro".

A file with syntax errors still gives the types the parser recovered; the
status bar says how many files had errors ("N files could not be parsed
cleanly").

## Languages

| Language | Read with | Types drawn | Members and relations |
|---|---|---|---|
| Rust | tree-sitter (full) | struct, enum, union, trait, alias | fields, variants, methods, trait impls, supertraits, composition/aggregation/association from field types; diagram edits write code |
| Craw | line scanner | `class`, `component`, `data`, `struct`, `trait` | constructor arguments, fields (`name = v`, `self.name = v`), `property` / `published property`, `event`, methods (`self` or static), `_x` private, `extends`, `with` traits, `impl Trait for T`, imports. `.crawform` forms are not drawn |
| Python | tree-sitter | classes, dataclasses, `Enum`, `Protocol` (interface), `ABC` (abstract), nested classes | class and `self.x` fields with annotations (`Optional[X]` and `None` unions, `list[X]`, `ClassVar[X]`), `@property`, `@staticmethod`/`@classmethod`/`@abstractmethod`, `@overload` (one method), `_x` protected / `__x` private, base classes (a `Protocol` or interface base is a realization; a class with a protocol's methods realizes it without naming it), PEP 695 generics and `type` aliases, same-named nested classes (`Outer.Meta`), `from x import y` (relative imports too; a standard-library name such as `io` is the project's only when the project has that module at its top, never a same-named package nested below). Only what a class builds (`Engine()`, `field(default_factory=...)`) or holds in a container is composition; a plain annotated or passed-in reference is an association |
| JavaScript / TypeScript | tree-sitter | classes (abstract), interfaces, enums (with values), `type` aliases (object types as structs), namespaces | fields (also `this.x = ...` in a constructor, initializers give the type), parameter properties, getters, methods (overloads as one row) with `public`/`private`/`protected`/`#x`, `static`, `abstract`, `extends`, `implements`, interface `extends`, relative imports. ES5 constructor functions with `prototype` methods are not seen |
| Go | tree-sitter | struct, interface, other named types | fields (arrays, channels, maps, pointers), embedded types (generalization; an embedded interface is a realization), methods by receiver (also from other files of the package), exported/unexported, interface embedding, `iota` constants as an enumeration, generics, `type R map[string]Shape` (and slice, array, pointer and channel types) depending on `Shape`; packages are the modules (`internal` included, `vendor` and `_test.go` not). A type that has an interface's methods (embedded ones too) realizes it without saying so, compared by name and parameter count; types of the standard library (`io.Closer`) are never taken for the project's own. Build tags are not evaluated (the types of `_windows` and `_linux` files both show: the host is not the target) |
| C / C++ | tree-sitter (C++ grammar for headers) | class, struct, union, enum, enum class; pure-virtual-only classes as interfaces | fields and methods with `public`/`protected`/`private`, `static`, `virtual`/pure virtual, bases, templates, out-of-class `A::f` definitions, `#include "..."` (found along the include paths: the file's folder, the project's top and `include` folders), function-pointer members as fields, `typedef`/`using` aliases, `std::` smart pointers and containers for composition, aggregation and association. Export and Qt macros in front of a class name, `Q_OBJECT`, `signals:` and `slots:` are read through; a source file and the header of its name are one module; the types of a `namespace` are titled `ns::Name` (modules stay files, so same-named types of two namespaces are kept apart and a name written inside its namespace finds its own first); a base given as `Base<Derived>` (CRTP) is the template `Base`, never the derived type; the declaration of a method in a header and its definition in a source are one method. Types made by other macros are not seen |
| Zig | tree-sitter | struct, enum (with values, `enum(u8)`), union (`union(enum)`), `error{...}` sets, `opaque`, `packed`/`extern` structs, generic types (`fn List(comptime T: type) type`, drawn as `List<T>`), instantiations (`const IntList = List(i32)`), nested types | fields (`E!T`, `?*T`, `[]T`, `[N]T`, `std.ArrayList(T)` and the other std containers give the relations), `pub` / private methods, instance vs static by the first parameter (`self: *Self`, `*const Self`), `@import("x.zig")` as module dependency |
| Nim | tree-sitter | `object`, `ref object`, `ptr object`, `tuple`, `enum` (with values), `concept` (interface), aliases (`distinct`, `seq[T]`, `proc(...)`), generics | fields with `*` export marks (also those of variant `case` objects), `of` inheritance, procs/methods/funcs/iterators/converters whose first parameter is the type (`var T`, `ref T`, `typedesc[T]` too, from any module), `import` (also `std/[...]` lists and `./relative` paths) as module dependency. Concepts a type satisfies and types made by templates or macros are not seen |
| Haskell | tree-sitter | `data` (record or constructors as variants, GADT syntax too), `newtype`, `class` (typeclass, with superclasses, default methods), type synonyms, `type family` / `data family` | record fields, constructor fields, class method signatures (defaults not italic), `instance` (realization; also `deriving instance`), `Maybe`/lists/maps as multiplicities, the module's export list as visibility (a type exported without its constructors keeps its fields private), the module name from its `module` header (the cabal source folders are not part of it), `import` as module dependency |
| OCaml | token scanner (the IDE has no OCaml grammar built in) | `type` (record, variant incl. GADT and inline records, polymorphic variant, alias), `module` / `module type` (signatures as module types with their abstract types), functors (`Make<O : ORDERED>`), `class` / `class type` | record fields, variant constructors, `let` / `val` of modules and signatures (functions as methods, other values as fields), class `val`/`method`/`inherit`, a module's `: S` (realization), `include S` and `module M = F(X)` (association), `open`, types of nested modules named by their module path (`Heap.t`), `.mli` and `.ml` merged |

How well: Rust is complete for what its syntax says. The other
languages show every class-like declaration with its fields and methods
and its inheritance; where a field's type is written (annotations,
declarations) it gives the relations, where it is not (Python without
annotations, Craw's `name = 0`) only a constructed type (`x = Engine()`)
does. Relations name types by their simple name: two project types with one
name in different modules resolve to the nearest. Dynamic features
(metaclasses, monkey patching, macros, generated code) are not seen.
The scan runs on the language of the project (the one the project folder
is, see Tools > Options > Languages); a mixed-language repository shows
its main language.

## Working with a diagram

The class diagram's tool bar: **Add Type...**, **Layout** (lays out again,
forgetting moved boxes), **Fit**, **Legend**, **Export...** and the filter
box; below it the check boxes **Fields** and **Methods** (what each box
lists), **Public only** (the visibility filter), the noise filter (below),
**Method dependencies** (dashed lines for types used in method signatures)
and **Compact layout**. The module diagram's row has **Mark mutual
dependencies** and **Compact layout**.

The noise filter is the language's own: **Hide std traits** in Rust (derives
and impls of Debug, Clone, Display and the like), **Hide deriving noise** in
Haskell (Show, Eq, Ord, Read, Enum, Bounded, Functor, Foldable, Traversable...),
**Hide object and ABC bases** in Python (object, ABC, Generic, Protocol,
NamedTuple...), **Hide error and Stringer** in Go, **Hide std:: bases** in
C++, **Hide RootObj** in Nim and **Hide built-in bases** in JavaScript and
TypeScript. Zig and OCaml have nothing of the kind: the box is disabled and
its hint says so.

When a diagram draws no relation because **Method dependencies** is off but
the code has some between the drawn types, the scope line says so and a button
under it, **Draw the N method dependencies**, turns them on. New diagrams of
Zig, Nim and C projects start with method dependencies on, because those
languages have no inheritance and few typed fields.

- Drag boxes to arrange them; the positions are remembered and a refresh
  after a code edit keeps them. <kbd>Ctrl</kbd>+wheel zooms, the wheel
  scrolls (<kbd>Shift</kbd> sideways), <kbd>+</kbd>/<kbd>-</kbd> zoom,
  <kbd>Home</kbd> or <kbd>F</kbd> fits. A new diagram opens fitted, but never
  smaller than 70 %, so the text stays readable; a larger diagram opens at its
  top, and says so (see Big diagrams).
- The arrow keys walk from box to box (with nothing selected, to the
  top-left one); <kbd>Alt</kbd>+arrow moves the selected box
  (<kbd>Ctrl</kbd>+<kbd>Alt</kbd>: by one pixel). <kbd>Esc</kbd> deselects.
- **Double-click** or <kbd>Enter</kbd> goes to the code.
- <kbd>Del</kbd> hides an element from the diagram (the code stays).

## Changing code from the diagram

Rust projects only: in the other languages the diagram is read-only, the
right-click menu shows a grayed line saying so, and <kbd>Ins</kbd> and
<kbd>F2</kbd> on a type say it in the status bar (**Add Type**, **Hide**,
**Layout** and **Export** still work, since they change only the diagram).

Right-click a type for **Add Field...** / **Add Variant...**
(<kbd>Ins</kbd>), **Add Method...**, **Implement Trait...** (the
project's traits and Display, Debug, Default, Clone, PartialEq, Drop,
Iterator, FromStr), **Rename...** (<kbd>F2</kbd>, through rust-analyzer),
**Delete Field/Method/Variant...**, **Add Related Types**, **Hide/Show
Members**. Right-click empty space for **New Struct...**, **New
Enum...**, **New Trait...**.

Every change is an edit of the source made through the editor, so it is
one undo step (Edit > Undo in the diagram tab undoes the code change).

## Where diagrams live

A diagram file stores only which elements are shown and where (plus
options and zoom), never the model: `.forge/diagrams/<name>.json` in the
project. The files are small and meant to be committed with the code.

The code model is read with the editor grammars (tree-sitter) on a background thread, so class
and module diagrams work even without a language server. Export as **SVG**
works everywhere; **PNG** export is Windows only.
