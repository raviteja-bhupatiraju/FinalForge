# Packages: Search, Add and Update

One set of tools for the package managers of the languages Final Forge
has a real registry and a real manifest for. They work inside the
manifest you already edit, so comments and layout stay as they are, and
every change is one undo step.

| Language | Manifest | Registry | Search |
| --- | --- | --- | --- |
| Rust | `Cargo.toml` | crates.io | full text |
| Craw | `craw.toml` (Cargo syntax) | crates.io | full text |
| JavaScript / TypeScript | `package.json` | npm | full text |
| Python | `pyproject.toml`, `pixi.toml`, `requirements.txt` | PyPI | names (see below) |
| Go | `go.mod` | the Go module proxy | exact module path only |
| C / C++ | `vcpkg.json` | vcpkg ports | names |
| C / C++ | `conanfile.txt` | Conan Center | by name prefix |

## Add Package

**Project > Add Package...** opens a dialog for the language of the
active file (a **Language** box appears when the project has manifests
for several). Type in **Search**; the list shows the name, newest
version, downloads, license and any yanked or deprecated flag. Pick a
package, then a **Version** (the newest, or any of the last sixty, with
yanked and pre-release ones marked) and edit the **Requirement** if you
want a range in the manifest's own syntax. Each language shows only the
options it has: Cargo's dependency kind and features, npm's
`dependencies` / `devDependencies` / `peerDependencies`, Python's
extras and dependency groups, vcpkg's features. Go takes the version
only.

The box under the list shows the change to the manifest as a diff before
anything is written. **Add** applies it in the editor (unsaved, undoable).
Tick **Run cargo add / npm install / uv add / go get** to let the tool
make the change instead. In that mode a package name that starts with `-` is refused
(the tool would read it as an option), and the status bar says the name is
not valid.

The existing **Manage Dependencies...** page (Shift+Alt+D) stays the
place for Rust, Nim and Zig projects to remove, re-version and browse
Nimble packages and Zig URLs.

## Completion in manifests

Names complete as you type them (`Ctrl+Space` for one letter), and
inside a version the registry's versions are offered, newest first, with
the date, `latest`, `yanked`, `deprecated` and `pre-release` notes. npm
also offers `^` and `~` forms of the newest. Cargo features are listed
by the Add Package dialog.

## Checking Cargo.toml and craw.toml

A `Cargo.toml` or `craw.toml` is checked as you type, a moment after you
stop, and when it opens or saves. Findings are underlined in the editor
and listed in the Problems pane with the source `Cargo.toml` or
`craw.toml` and a stable code (`manifest-edition`). Syntax errors, wrong
values (an unknown `edition`, a version or requirement that is not
SemVer, a bad `crate-type`, `opt-level`, `lto`, `panic` or `resolver`),
wrong value types, and a `[package]` without a `name` are errors.
Unknown tables and keys, a `[package]` without a `version`, a dependency
with both `path` and `git`, and (in `craw.toml`) an `entry` file that
does not exist are warnings. An unknown name comes with *did you mean
`edition`?*: press <kbd>Ctrl</kbd>+<kbd>.</kbd> on the line, or use
Quick Fix in Problems, to replace it. Crate names under `[dependencies]`
are never reported as unknown.

When rust-analyzer cannot load the project because of a manifest error
that names a file and a line, the error is underlined on that line
instead of opening a message at the bottom right; the full text stays in
the Output pane. Errors without a position still notify.

## Newer-version hints

At the end of a dependency line whose requirement does not allow the
newest release, a dimmed note says so: `→ 1.9.0 available`. Green is a
step that is compatible by the ecosystem's convention, amber a breaking
one (a new major, or a new minor of 0.x), red a yanked or vulnerable
version. A requirement that already allows the newest version (`^1.2`
with 1.9 out) gets no hint; in `Cargo.toml` a lock file behind the
requirement is noted quietly (`lock 1.0.200, 1.0.228 allowed`).

- **Click** the hint, or press <kbd>Ctrl</kbd>+<kbd>1</kbd> (Quick Fix) on its
  line: *Update to ... (compatible)*, *Update to ... (major)*, *Update
  all*, *Update all to the latest compatible*. One undoable edit; the
  operator and the number of parts of the requirement are kept
  (`^1.2` becomes `^1.9`).
- **Hover** the line for the reason and, for a major step, a note that
  it is breaking.
- The status bar says `N package updates available — click to update
  all`. **Packages: Hide Update Notice** hides it for the file.
- **Project > Upgrade All Dependencies in This File** (also in the command
  palette) updates every crate of the manifest to the latest, one undo step.
  The command palette also has **Packages: Check for Updates Now**,
  **Packages: Update Dependency at Caret** (the preferred update of the
  caret's line) and **Packages: Add Missing Crate to Manifest**.
- `craw.toml` is hinted, completed and updated like `Cargo.toml`.

Hints are computed on a worker thread; typing and opening files never
wait for them.

### Settings (Tools > Options > Packages)

- **Show newer-version hints**: off removes them at once and stops every
  check.
- **Include pre-releases** (off).
- **Check again after (hours)**: the cache time, 6 by default.
- **Check for known vulnerabilities** (off): asks OSV.dev for the
  versions in the file (names and versions are sent).
- **Offline**: nothing is fetched; cached answers are used.

Answers are cached on disk with `ETag` revalidation, retried with
backoff, and a registry that answers *429* is left alone for a while.
Requests go through Final Forge's own HTTP client, which reads `HTTPS_PROXY` and `NO_PROXY`.

## A crate the project does not list

When code uses a crate that is not under `[dependencies]`, the editor
marks it: Craw says "`reqwest` is not a dependency: add it under
[dependencies] in craw.toml", rust-analyzer says "unresolved import".
Press <kbd>Ctrl</kbd>+<kbd>1</kbd> (Quick Fix; <kbd>Ctrl</kbd>+<kbd>.</kbd> in the other
key profiles) on that line, or in the Problems pane, or run **Packages:
Add Missing Crate to Manifest**: the latest release is looked up on
crates.io and `reqwest = "0.12.9"` is added under `[dependencies]` of the
project's `craw.toml` (the nearest `Cargo.toml` for a Rust file). A project
without a `craw.toml`, a scratch project included, gets one. An open
manifest is edited in its tab (one undo step) and saved. When crates.io
does not answer (offline, no such crate) nothing is changed and the
status bar says so.

## What each registry can and cannot do

- **PyPI** has no search service (the warehouse's search page is HTML
  behind a bot check). Search ranks a cached list of the most downloaded
  projects (hugovk's *top-pypi-packages*, refreshed daily) and also looks
  up what you typed as an exact name, so any project is found by its
  name, but not by keywords.
- **Go** has no search API either: type the full module path. Versions
  and hints come from the module proxy. Only `go.mod` requirements of
  the main module are hinted (not `// indirect` ones), and a new major
  version (`/v2`) is a different module that is not looked for.
- **vcpkg** versions come from the `versions/` database of the vcpkg
  repository; `version>=` entries and `overrides` are hinted, a bare
  name is not. **Conan** versions come from Conan Center; a
  `conanfile.py` is read for hints, but adding to it is left to you.
- Vulnerability checks cover crates.io, npm, PyPI and Go (OSV.dev has no
  vcpkg or Conan data).

## Left out on purpose

- **Nim** and **Zig**: Manage Dependencies already browses Nimble's list
  and adds Zig packages by URL; neither has a version index to hint from.
- **Craw**: libraries are source files and git repositories; there is no
  registry to ask.
- **CMake** `find_package` / `FetchContent`: too free-form to edit or
  hint reliably; use `vcpkg.json` or a Conan file.
- PHP, Dart, C#, Maven and others: no language of the IDE uses them.
