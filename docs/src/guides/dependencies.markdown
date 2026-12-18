# Dependencies

For adding packages in every language, completion in manifests and
"newer version" hints, see [Packages](packages.markdown).

**Project > Manage Dependencies...** (<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>D</kbd>)
lists the libraries your project uses and adds, removes and updates
them, the way Visual Studio's package manager does. Each change is
written to the project's manifest at once (`Cargo.toml`, the `.nimble`
file or `build.zig.zon`), keeping its comments and layout; the language
server reloads the project when it changes.

## Installed

Every dependency with its version requirement, its kind (`dev`, `build`,
a `cfg(...)` target), where it comes from (crates.io, a path, git, the
workspace) and its features. A newer version shows as
`⬆ 1.2.0` (marked *breaking* when the requirement must change).

- **Remove** takes it out of the manifest.
- **Change Version...** lists the crate's versions from crates.io (newest
  first, yanked ones left out) and writes the one you pick.
- **Features...** lists the crate's features with check boxes, and
  **Default features**.
- **Open Documentation** opens the crate on docs.rs (Nim: the Nimble
  directory).
- **Update Lock (cargo update)** updates `Cargo.lock` to the newest
  versions the requirements allow, in the Messages pane. For Nim it runs
  `nimble install --depsOnly`, for Zig `zig build --fetch`.

## Browse crates.io

Type a name or keywords and press <kbd>Enter</kbd>: the best matches
come with their newest version, download count and description. Pick
one (its repository shows below) and **Add** it (or double-click it) as
a dependency, dev-dependency or build-dependency, at its newest version.

## Nim: Browse Nimble Packages

For a Nim project the page searches Nimble's package list (the copy
`nimble refresh` keeps in `~/.nimble/packages_official.json`, else the
list from github.com/nim-lang/packages, downloaded once a day): type a
name, a tag or words and press <kbd>Enter</kbd>. Picking a package shows
its description, license and home page; **Add** writes `requires "name"`
to the `.nimble` file (typed text with a version, `jester >= 0.6`, is
added as it is). **Installed > Install** runs `nimble install --depsOnly`.

Nimble has no version index: **Change Version (git tags)...** lists the
version tags of the package's git repository (`git ls-remote --tags`)
and writes `>= <tag>` (keeping an `^=`, `~=` or `==` operator).

## Zig: Add by URL

Zig has no package registry. Paste the URL of a git repository
(`git+https://github.com/owner/repo#v1.2.0`, a commit after `#` pins it)
or of an archive (`https://github.com/owner/repo/archive/refs/tags/v1.2.0.tar.gz`)
and press **Add by URL**: `zig fetch --save` runs in Messages when the
dialog closes and pins the package's hash in `build.zig.zon`. Installed
shows each dependency's pinned tag or commit and its **hash**; **Change
Version (git tags)...** lists the repository's version tags and runs
`zig fetch --save=<name> <url at that tag>`.

## Updates

The dependencies with newer versions on crates.io:

- **compatible**: the requirement allows it; `cargo update` takes it
  (shown when `Cargo.lock` has an older one);
- **breaking**: a new major version (or a new minor one before 1.0); the
  requirement must change.

**Update Selected** and **Update All** rewrite the requirements (keeping
their precision: `1` becomes `2`, `0.4` becomes `0.5`); build to fetch
them. **Check Now** asks crates.io again.

Nim and Zig dependencies are compared with the newest version tag of
their git repository (`git ls-remote --tags`, so git must be installed):

- **Nim**: a `>= 0.6` requirement that a newer tag satisfies is
  *compatible* (`nimble install` takes it); `== 1.0` is *breaking*.
  Update rewrites the requirement to the new tag.
- **Zig**: a dependency pinned to a tag (or to the commit of a tag) with
  a newer tag in its repository; Update runs `zig fetch --save=<name>`
  with the URL moved to the new tag, which writes the new hash. A
  dependency pinned to a branch or an untagged commit is not compared
  (Change Version lists its tags).

Final Forge checks for updates in the background when a project opens
and when its manifest (`Cargo.toml`, the `.nimble` file,
`build.zig.zon`) is saved; the status bar shows `⬆ 3 crate updates`
(`package updates` for Nim and Zig) when there are some. **Project > Check for Dependency
Updates** checks now. Offline, nothing is shown and nothing breaks.

**Project > Update Dependencies (cargo update)** updates the lock file
without opening the dialog.

## Completion in Cargo.toml

While you type in `Cargo.toml`, crate names (from the crates.io search)
and versions (inside the quotes) are offered as completions, too.

See also [Run configurations, tasks and Clippy](run-configurations.markdown).
