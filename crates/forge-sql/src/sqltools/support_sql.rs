//! Shared helper of the "a big script is handled fast" tests (parser, inspect, format, complete).

use std::time::Duration;

/// SQL-40: the time for 4N statements stays near 4x the time for N (no machine speed). The bound
/// is 8x plus 50 ms; the best of up to three attempts counts, so one load spike does not fail it.
pub(crate) fn assert_scales_linearly(run: impl Fn(usize) -> Duration) {
    let mut last = (Duration::ZERO, Duration::ZERO);
    for _ in 0..3 {
        let (small, big) = (run(2_500), run(10_000));
        if big < small * 8 + Duration::from_millis(50) {
            return;
        }
        last = (small, big);
    }
    panic!("not linear: {:?} -> {:?}", last.0, last.1);
}
