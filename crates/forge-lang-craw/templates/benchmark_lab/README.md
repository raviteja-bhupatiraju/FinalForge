# Craw Benchmark Lab

Created from Final Forge's **Craw: Benchmark Lab (sample)** template. Open
`main.crawform` in the designer and run `main.craw` to open the benchmark window.
Use updated Craw tools with interpreter Rust interop support, Rust/Cargo, and the
Craw UI library. The normal Craw and Rust language servers serve these files.

## In the window

- Select one of six cases: arithmetic, function calls, lists, ASCII strings,
  mutable records, or generators. Switch the source selector between Craw and
  Rust. The snippets are embedded from the actual kernel files at compilation;
  they are not separately maintained examples.
- Choose work per call (100, 500, 2000, or 5000), measured trials (5, 7, 15, or 31),
  and discarded warmups (1, 2, or 5) per implementation.
- Run the selected case or the suite. Craw and Rust order alternates between
  paired rounds. Each result is checked against an independent formula before
  its duration is recorded. A failed checksum or runtime error stops the run.
- Results show minimum, median, nearest-rank p95, mean and population standard
  deviation, with duration units, checked checksum, and the Craw/Rust median ratio.
- Switch Results to Raw samples to see every recorded duration, pair order and
  checksum inside the window.
- Cancel between samples. Failed/canceled sessions retain explicitly partial
  results. Export CSV saves every measured sample with configuration, order,
  execution-mode label, expected/actual checksums and session outcome. Starting
  another run replaces the current session; export first to retain comparisons.

One whole sample runs synchronously on the UI thread. The next sample is
scheduled through `ui.after`; progress and cancellation work between samples.
An individual sample cannot be interrupted. The smaller work settings are useful
for the interpreter's threaded generator implementation.

## What the numbers mean

This is a current-implementation comparison, not a prediction of a redesigned
Craw language. `kernels.craw` uses explicit Int annotations where supported;
the compiled backend can specialize eligible functions, while the interpreter
still interprets them. Run the same project in interpreted and compiled modes,
and export each session to compare them. The mode label identifies the normal
interpreter executable names; other names are inferred to be compiled and could
be renamed interpreters. Rust debug-assertion state is shown, but optimization
flags are deliberately reported as unknown rather than guessed.

Times are monotonic **whole-call** durations. They include clock-call overhead,
dispatch, argument conversion and the Rust interop boundary when present. UI
rendering, statistical formatting, checksum checks, warmups, compilation and
startup happen outside recorded samples. No overhead subtraction is applied.
Small workloads may primarily measure boundary/clock overhead.

Rust inputs and outputs pass through `black_box`; this prevents constant-input
elimination but does not disable legitimate loop simplification, inlining or
allocation elimination. Both implementations may inline the function-call case.
The Rust generator reference is a lazy iterator, not a thread/channel generator.
Its representation is intentionally different; the checksum and yielded values
match. These comparisons demonstrate whole-program implementation choices,
not identical machine instructions or isolated primitive-operation costs.

The p95 of five or seven samples is the maximum sample and is a coarse estimate,
not a stable latency distribution. OS scheduling, power management, background
work, debug instrumentation and optimization settings affect results. Avoid
debugger stepping and use larger sample counts for comparisons. No timings are
pre-populated or claimed by the template author.

## Files

- `main.craw`: UI handlers, scheduling, measurement, validation and CSV rows.
- `main.crawform`: resizable native form with source and results panes.
- `kernels.craw`: the actual Craw workloads.
- `rust/helpers.rs`: equivalent Rust workloads, independent checksums, monotonic
  clock, statistics, source extraction, mode information and file export.

Edit the actual kernels to experiment. Keep workloads and checksum formulas
consistent; an incorrect result is a failed benchmark, not a faster result.
