# Final Forge help

Two help sets from one build: the **Final Forge help** (the IDE: designing forms,
writing and running code) and the **CCL documentation** (CCL as a library: guides
for styles, DPI, data access, binding, charts, platforms, and the component
reference generated from CCL itself). Each is a complete site with its own
contents, search index and CHM project; they link to each other.

```text
powershell -ExecutionPolicy Bypass -File scripts\build-docs.ps1 -Test -Open
```

builds `docs/out/html/` (open `index.html`; the CCL documentation is
`docs/out/html/ccl/index.html`), writes the CHM projects to
`docs/out/chm/FinalForge` and `docs/out/chm/CCL`, and compiles
`docs/out/FinalForge.chm` and `docs/out/CCL.chm` when HTML Help Workshop
(or `chmcmd`) is installed. Links from one CHM to the other are `ms-its:` links,
which work when both files are installed side by side.

## Format: offline HTML first, CHM as well

**The help is a static HTML site** generated from Markdown, the format
most current tools use (Rust's own books, VS Code, the Delphi docwiki are
HTML), because it:

- opens from disk with no server (`file://`), in any browser, on Windows
  and Linux, so the IDE can ship it and open a page for F1;
- has a contents sidebar, full-text search (a client-side index, built at
  generation time, no server), light and dark themes, and pages that work
  on a phone;
- has **stable URLs** per topic, so context help is a URL
  (`components/Button.html#Caption`);
- diffs well: the sources are Markdown and the generated pages are not
  checked in.

**CHM** (Microsoft Compiled HTML Help) is still what many Windows
developers expect from F1, so the generator also writes the HTML Help
Workshop projects (`FinalForge.hhp`/`.hhc`/`.hhk` and `CCL.hhp`/`.hhc`/`.hhk`)
with the same pages (scripts removed). If `hhc.exe` is found
(`C:\Program Files (x86)\HTML Help Workshop\hhc.exe`, or `HHC` set to its
path) the CHMs are compiled too; otherwise compile them later with
`hhc.exe FinalForge.hhp` / `hhc.exe CCL.hhp` in `docs/out/chm/<name>`. CHM is
Windows-only and Microsoft no longer develops it, which is why HTML is the
primary format.

**The generator is a small Rust program** (`docs/gen`, its own Cargo
workspace like `examples/size-baseline`), not mdBook: it reuses
pulldown-cmark (already in the workspace's lock), links CCL to read the
component reference from CCL's reflection, needs nothing installed, and
builds the whole help in seconds, so the IDE can build or ship it
offline.

## Writing style: US English

All user-visible text is US English: captions, hints, messages, dialogs, the
guides here, README files, doc comments (they become help text), samples and
templates. Write color, behavior, center, gray, canceled, license (noun),
catalog, favorite, neighbor, organize, initialize, analyze, and so on, never
the British forms. Exceptions are an en-GB (or other British English) locale
resource, other products' names and quotations, and the stable names of
streamed or published API (properties, classes and keys keep the spelling
they already ship with). The test `us_spelling` (`tests/suite/us_spelling.rs`)
scans the sources and fails with a list when a British spelling appears;
legitimate exceptions go in `tests/data/us_spelling_allow.txt` with a reason.

## Layout

| Path | What |
|---|---|
| `src/SUMMARY.markdown` | the table of contents of the Final Forge help (groups and pages, in order) |
| `src/index.markdown`, `src/guides/*.markdown` | the Final Forge help pages (Markdown; links between pages name the `.markdown` files) |
| `src/ccl/SUMMARY.markdown` | the table of contents of the CCL documentation; its **Platforms** group is where the widgetset guides go (`platforms.markdown`, and the Skia and Android pages) |
| `src/ccl/index.markdown`, `src/ccl/guides/*.markdown` | the CCL documentation pages (`../widgetset-porting.md` is included as a guide) |
| `src/component-guides/*.toml` | hand-written guidance per component: when to use it, when not, key members, events that matter, typical use (see its README.txt) |
| `src/components.toml` | one line per component: what it is for (the reference page's first sentence) |
| `src/properties.toml` | descriptions of shared properties and events (`Caption`, `Anchors`, `Font.Style`, `OnClick`...) |
| `src/images/` | screenshots (made by `tools/capture-screenshots.ps1`) |
| `gen/` | the generator (`cargo run --manifest-path docs/gen/Cargo.toml -- build`) |
| `tools/capture-screenshots.ps1` | re-takes the screenshots |
| `tools/check-search.js` | runs queries through each set's own search script |
| `../scripts/build-docs.ps1` | all of it (Windows) |
| `../scripts/build-docs.sh` | all of it (Linux, the build server) |
| `tools/optimize-png.sh` | shrinks a screenshot (width limit, 128 colors, no metadata) before it goes into `src/images/` |
| `out/` | generated (not sources): `html/` (and `html/ccl/`), `chm/`, `coverage.txt`, `members.txt` |

A link in one set to a page of the other is written as if they were one folder
(`data-access.markdown`, `../components/Button.html`); the generator rewrites it
(`ccl/guides/data-access.html` from the Final Forge help, `../../guides/...` back).

Markers in a page are replaced when it is built:
`<!-- gen:shortcuts -->` (the menus' keys), `<!-- gen:menus -->` (every
menu command), `<!-- gen:palette -->` (the palette pages),
`<!-- gen:class-count -->`, `<!-- gen:palette-count -->`.

## The component reference (CCL documentation)

`gen` constructs every class CCL registers (`register_standard_classes`
with the `ext-all`, `code-editor` and `db` features) and reads, from the
fresh instance:

- the published properties (`prop_list`), their kinds, enumeration and
  set values (`enum_values`) and defaults (`get_prop`), nested objects
  (`Font.Style`) one level down;
- the events and their handler argument types (a trial handler of each
  known argument type is bound, as the `.rfm` loader checks);
- the class's icon (`ccl::glyphs::class_glyph`).

**Each member is described once.** CCL's reflection does not say which class
declares a member, so `gen/src/inherit.rs` works it out: members nearly every
class has are `Component`'s (`Name`, `Tag`), members most controls have are
`Control`'s (`Left`, `Anchors`, `Font`, `OnClick`...), and a class whose members
are all also members of another (`SQLiteQuery` of `SQLiteTable`, a standard
action of `Action`) has that class as its family parent. A member is described
in full on the class that introduces it (the base pages `components/Control.html`
and `components/Component.html` for the shared ones); every other page lists it by
name under *Inherited members*, linked to the description. A class that
describes a shared member differently keeps its own description.

A class page reads: what it is for and when to use it, what not to use it for
(the alternative), key members and the events that matter (from
`src/component-guides`; each name is checked against the class's members and the
one-line description is taken from the member itself), the members it introduces
(full table), the inherited index, and the example. `out/members.txt` lists every
class's own and inherited member names (for writing guidance).

Pages are grouped by the Tool Palette's pages, read from
`crates/forge-core/src/designer/palette.rs` (`standard_categories`, and
`default_event` for the examples); classes not on the palette are under
"Other Classes". Descriptions come from, in order: CCL's own doc comments
(`` /// `Caption`: the text ... `` beside an accessor or field, filed under
its type), `src/properties.toml`, the base types' doc comments, and the
Object Inspector's per-kind text. `out/coverage.txt` lists what is still
described by kind only, classes without a purpose line, and the classes
without curated guidance (they keep their one-line purpose).

The keyboard shortcut and menu pages are read from the IDE's menu table
(`crates/forge-shell/src/designer/ide.rs`) and the features' commands
(`crates/forge-shell/src/designer/ide/features/*.rs`).

## Checks

- `cargo test --manifest-path docs/gen/Cargo.toml`: the indexer (tokens,
  ranking, prefix matches), Markdown links and heading ids, the source
  doc reader, the palette and menu readers, the link checker.
- Every build checks every `href` and `src` in `out/html` and `out/chm`
  (files and `#fragments`) and the contents' links; a broken link or a
  missing page fails the build (exit code 1).
- `node docs/tools/check-search.js` loads the built index into the page's
  own `app.js` and checks the best results of a set of queries.

## Context help (F1) from the IDE

Topic URLs are stable, relative to `docs/out/html/` (`help-topics.json`
there lists them). The component reference is part of the CCL documentation, so
its URLs start with `ccl/`:

| Context | URL |
|---|---|
| a component class | `ccl/components/<Class>.html` (`ccl/components/Button.html`) |
| a property | `ccl/components/<Class>.html#<Property>` (`#Caption`; nested: `#Font.Style`, `#BorderSpacing.Left`, `#AnchorSideLeft.Control`) |
| an event | `ccl/components/<Class>.html#<Event>` (`#OnClick`) |
| a palette page | `ccl/components/<page-slug>.html` (`ccl/components/data-access.html`) |
| the reference | `ccl/components/index.html` (`help-topics.json` page `components`) |
| the CCL documentation | `ccl/index.html` |
| an IDE guide | `guides/<name>.html` (`guides/form-designer.html`...) |
| a CCL guide | `ccl/guides/<name>.html` (`ccl/guides/data-access.html`, `ccl/guides/charts.html`...) |
| search | `search.html?q=<words>` (the IDE help), `ccl/search.html?q=<words>` (CCL) |

`help-topics.json` maps every class (and `Component`, `Control`) to its page and every guide
name (of both sets) to its page, so the IDE appends `#<Member>` to the class's page as before.
A member the class only inherits (`Button.html#Left`) has a stub anchor on the class page
that the page script follows to the introducing class (`Control.html#Left`); without
scripts (CHM) the stub is a link. The `inherited` key lists the member names of each base.

The same pages (by the same relative paths) are in the CHMs, for
`hh.exe FinalForge.chm::/guides/form-designer.html` and
`hh.exe CCL.chm::/components/Button.html`.

## Screenshots

`tools/capture-screenshots.ps1` starts the release IDE
(`target\release\final-forge.exe`) with `APPDATA` pointed at a scratch
folder (`docs/out/shot-work`) and copies of the samples, drives it through
its `--stdin-commands` mode (`select AddButton`, `events`, `exec Class
Diagram`...: the real mouse and keyboard are never used), and captures its
windows with `PrintWindow` flag 0 (the window paints itself, so no other
window can show up in a shot). It also runs the To Do sample program.
Run it again when the UI changes, look at the PNGs, then rebuild.
