use std::hint::black_box;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

// BEGIN CASE 0
fn arithmetic(work: i64) -> i64 {
    let mut total = 0;
    let mut i = 0;
    while i < work {
        total += i * 3 + 7;
        i += 1;
    }
    total
}
// END CASE 0

// BEGIN CASE 1
fn affine(value: i64) -> i64 {
    value * 3 + 7
}

fn function_calls(work: i64) -> i64 {
    let mut total = 0;
    let mut i = 0;
    while i < work {
        total += affine(i);
        i += 1;
    }
    total
}
// END CASE 1

// BEGIN CASE 2
fn list_traversal(work: i64) -> i64 {
    let mut values = Vec::new();
    let mut i = 0;
    while i < work {
        values.push(i * 2 + 1);
        i += 1;
    }
    let mut total = 0;
    for value in values {
        total += value;
    }
    total
}
// END CASE 2

// BEGIN CASE 3
fn ascii_strings(work: i64) -> i64 {
    let mut total = 0;
    let mut i = 0;
    while i < work {
        let text = ("craw".to_owned() + &(i % 10).to_string())
            .to_uppercase()
            .replace("CRAW", "RUST!");
        total += i64::try_from(text.len()).unwrap_or(i64::MAX);
        if text == "RUST!7" {
            total += 1;
        }
        i += 1;
    }
    total
}
// END CASE 3

// BEGIN CASE 4
struct Pair {
    x: i64,
    y: i64,
}

fn fields(work: i64) -> i64 {
    let mut pair = Pair { x: 0, y: 0 };
    let mut total = 0;
    let mut i = 0;
    while i < work {
        pair.x = i;
        pair.y = i * 2 + 1;
        total += pair.x + pair.y;
        i += 1;
    }
    total
}
// END CASE 4

// BEGIN CASE 5
// Rust's lazy iterator is the counterpart of Craw's resumable generator.
fn odds(work: i64) -> impl Iterator<Item = i64> {
    (0..work).map(|i| i * 2 + 1)
}

fn generators(work: i64) -> i64 {
    let mut total = 0;
    for value in odds(work) {
        total += value;
    }
    total
}
// END CASE 5

/// Whole-call timing includes dispatch and the Craw/Rust conversion boundary.
pub fn rust_case(case_id: i64, work: i64) -> i64 {
    let work = black_box(work);
    if !(50..=5000).contains(&work) {
        return -1;
    }
    black_box(match black_box(case_id) {
        0 => arithmetic(work),
        1 => function_calls(work),
        2 => list_traversal(work),
        3 => ascii_strings(work),
        4 => fields(work),
        5 => generators(work),
        _ => -1,
    })
}

/// Closed-form oracles independent of the timed loops; bounded work fits i64.
pub fn expected(case_id: i64, work: i64) -> i64 {
    if !(50..=5000).contains(&work) {
        return -1;
    }
    match case_id {
        0 | 1 => work * (3 * work + 11) / 2,
        2 | 5 => work * work,
        3 => 6 * work + (work + 2) / 10,
        4 => work * (3 * work - 1) / 2,
        _ => -1,
    }
}

/// Nanoseconds since this process first called this monotonic clock.
pub fn now_ns() -> i64 {
    static START: OnceLock<Instant> = OnceLock::new();
    i64::try_from(START.get_or_init(Instant::now).elapsed().as_nanos()).unwrap_or(i64::MAX)
}

fn duration_text(ns: f64) -> String {
    if ns < 1_000.0 {
        format!("{ns:.1} ns")
    } else if ns < 1_000_000.0 {
        format!("{:.2} us", ns / 1_000.0)
    } else if ns < 1_000_000_000.0 {
        format!("{:.2} ms", ns / 1_000_000.0)
    } else {
        format!("{:.3} s", ns / 1_000_000_000.0)
    }
}

/// p95 uses nearest rank; sd is population standard deviation, in duration units.
pub fn summarize(samples: Vec<i64>) -> String {
    if samples.is_empty() {
        return "No measured samples".to_owned();
    }
    let mut values = Vec::with_capacity(samples.len());
    for sample in samples {
        let Ok(ns) = u64::try_from(sample) else {
            return "Invalid negative duration".to_owned();
        };
        values.push(Duration::from_nanos(ns).as_secs_f64() * 1_000_000_000.0);
    }
    values.sort_by(f64::total_cmp);
    let count = values.len();
    let Ok(count_u32) = u32::try_from(count) else {
        return "Too many samples".to_owned();
    };
    let mean = values.iter().sum::<f64>() / f64::from(count_u32);
    let median = if count % 2 == 0 {
        (values[count / 2 - 1] + values[count / 2]) / 2.0
    } else {
        values[count / 2]
    };
    let variance = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>()
        / f64::from(count_u32);
    format!(
        "n={count} | min {} | median {} | p95 {} | mean {} | sd {} (population)",
        duration_text(values[0]), duration_text(median),
        duration_text(values[count - count / 20 - 1]),
        duration_text(mean), duration_text(variance.sqrt())
    )
}

pub fn comparison(craw: Vec<i64>, rust: Vec<i64>) -> String {
    let mut medians = Vec::new();
    for samples in [craw, rust] {
        if samples.is_empty() {
            return "Ratio pending both measured samples".to_owned();
        }
        let mut values = Vec::with_capacity(samples.len());
        for sample in samples {
            let Ok(ns) = u64::try_from(sample) else {
                return "Ratio unavailable: negative duration".to_owned();
            };
            values.push(Duration::from_nanos(ns).as_secs_f64());
        }
        values.sort_by(f64::total_cmp);
        let mid = values.len() / 2;
        medians.push(if values.len() % 2 == 0 {
            (values[mid - 1] + values[mid]) / 2.0
        } else {
            values[mid]
        });
    }
    if medians[0] <= 0.0 || medians[1] <= 0.0 {
        return "Ratio unavailable: median below clock resolution".to_owned();
    }
    format!("Craw / Rust median total-call ratio: {:.3}x", medians[0] / medians[1])
}

/// These strings are embedded from the same files compiled into the application.
pub fn snippet(case_id: i64, rust: bool) -> String {
    let (source, prefix) = if rust {
        (include_str!("helpers.rs"), "//")
    } else {
        (include_str!("../kernels.craw"), "#")
    };
    let start = format!("{prefix} BEGIN CASE {case_id}");
    let end = format!("{prefix} END CASE {case_id}");
    match source.split_once(&start).and_then(|(_, body)| body.split_once(&end)) {
        Some((body, _)) => body.trim().to_owned(),
        None => "Select a benchmark case".to_owned(),
    }
}

pub fn save_csv(path: &str, content: &str) -> String {
    match std::fs::write(path, content) {
        Ok(()) => String::new(),
        Err(error) => format!("Could not save {path}: {error}"),
    }
}

pub fn execution_mode() -> String {
    let executable = match std::env::current_exe() {
        Ok(path) => path,
        Err(error) => return format!("Execution mode unknown: {error}"),
    };
    let name = executable.file_stem().and_then(|name| name.to_str()).unwrap_or("");
    // `craw repl` and `craw dap` are modes of `craw`; an older Craw has `crawler` and `craw-dap`.
    let word = std::env::args().nth(1).unwrap_or_default();
    let mode = match (name, word.as_str()) {
        ("crawler", _) | ("craw", "repl") => "Craw interpreter (craw repl)",
        ("craw-dap", _) | ("craw", "dap") => "Craw debugger/interpreter (craw dap)",
        _ => "Compiled Craw process (inferred from executable name)",
    };
    let profile = if cfg!(debug_assertions) {
        "Rust helper: debug assertions on (debug-like)"
    } else {
        "Rust helper: debug assertions off (release-like)"
    };
    format!("{mode}; {profile}; optimization flags unknown")
}

#[cfg(test)]
mod tests {
    use super::{comparison, expected, rust_case, summarize};

    #[test]
    fn rust_workloads_match_closed_form_checksums() {
        for work in [50, 51, 100, 101, 5000] {
            for case in 0..6 {
                assert_eq!(rust_case(case, work), expected(case, work), "case {case}, work {work}");
            }
        }
        assert_eq!(rust_case(0, 49), -1);
        assert_eq!(rust_case(6, 100), -1);
    }

    #[test]
    fn statistics_report_even_median_nearest_rank_and_population_deviation() {
        assert_eq!(
            summarize(vec![40, 10, 30, 20]),
            "n=4 | min 10.0 ns | median 25.0 ns | p95 40.0 ns | mean 25.0 ns | sd 11.2 ns (population)"
        );
        assert_eq!(comparison(vec![10, 30], vec![5, 15]), "Craw / Rust median total-call ratio: 2.000x");
        assert_eq!(summarize(Vec::new()), "No measured samples");
    }
}
