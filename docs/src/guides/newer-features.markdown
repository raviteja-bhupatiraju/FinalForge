# Newer features

Features that are still being finished get a section here. Each section says
what is true today and has a *Notes* part to extend as the feature grows.

## The terminal IDE

The IDE also runs in a terminal (see [The terminal IDE](terminal-ide.markdown)), with the
same icons, marks and commands as the graphical one, drawn as one-cell symbols. The tool
bar can be hidden with **View > Toolbar**, in both (see
[Icons](ide-tour.markdown#icons)).

*Notes: Windows Terminal is the terminal to use on Windows; the designer works in whole cells, not pixels.*

## Remote and container development

A project can build, run, test and be debugged in a WSL distribution from a
Windows host: a run configuration names the place (`host = "wsl:Arch"` in
`.rust-studio/run.toml`), and everything that starts a program for that
configuration goes through the target and maps the paths. See
[Building in WSL](wsl.markdown) and [Run configurations](run-configurations.markdown).
Docker and ssh are checked by *Help > Check Environment* (both optional).

*Notes: SSH remotes and dev containers, as they land.*

## Database modeling and data generation

The table designer, schema compare, diagrams and the Query Editor
are described in [Databases in the IDE](sql-database.markdown) and
[Data access](data-access.markdown).

*Notes: model, execution plan and test-data tools, as they land.*

## Refactoring

The **Refactor** menu lists what the active language's server offers, in
groups. A refactoring that changes several files is shown first as a tree
of files and changes, each of which can be accepted or rejected, and is
applied as one step that can be undone as one step; if applying fails, the
files are left as they were. Where a language's server has no such
refactoring, only safe text-based fallbacks are offered, and the IDE says
what is not available. See [The code editor](code-editor.markdown).

*Notes: the individual refactorings per language, as they land.*

## Accessibility and localization

See [Accessibility](accessibility.markdown) and
[Localization](localization.markdown).

*Notes: IDE-level accessibility and translations, as they land.*

## Performance

Performance tools are off until asked for. Setting `FINAL_FORGE_PERF=1`
records timing spans that **Tools > Performance Report** lists.
`FINAL_FORGE_STALL_MS=100` (or the feature setting `perf.stall_ms`) starts a
watchdog that writes to standard error whenever the window does not return
to its idle loop within that many milliseconds, with the label of what it
was busy with. For profiling your own programs see [Profiling](profiling.markdown).

*Notes: benchmarks and tuning advice, as they land.*
