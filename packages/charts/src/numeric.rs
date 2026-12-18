//! The numeric helpers of the series: decimation for drawing (min/max per
//! pixel column, largest-triangle-three-buckets), splines (monotone cubic,
//! Catmull-Rom), histogram binning, and a least-squares line.

// ---------------------------------------------------------------------------
// Decimation
// ---------------------------------------------------------------------------

/// A polyline in device space.
pub type Run = Vec<(f64, f64)>;

/// Reduces `x[range]`, `y[range]` (x sorted) to what shows at `cols`
/// pixel columns: per column the first, minimum, maximum and last point in
/// x order, so spikes survive.  `px` maps a data x to a pixel x; a NaN y
/// ends a run.  The device points come back as `(px, y)` pairs with y
/// untouched: the caller maps y.
pub fn minmax_decimate(x: &[f64], y: &[f64], px: &dyn Fn(f64) -> f64) -> Vec<Vec<(f64, f64)>> {
    let mut runs: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut cur: Vec<(f64, f64)> = Vec::new();
    // The open column: its index, first, min, max, last.
    let mut col = i64::MIN;
    let mut first = (0.0, 0.0);
    let mut mn = (0.0, f64::INFINITY);
    let mut mx = (0.0, f64::NEG_INFINITY);
    let mut last = (0.0, 0.0);
    let mut open = false;
    let flush = |cur: &mut Vec<(f64, f64)>,
                 first: (f64, f64),
                 mn: (f64, f64),
                 mx: (f64, f64),
                 last: (f64, f64)| {
        // In x order: first, the two extremes ordered by x, last.
        let (a, b) = if mn.0 <= mx.0 { (mn, mx) } else { (mx, mn) };
        cur.push(first);
        if a != first && a != last {
            cur.push(a);
        }
        if b != a && b != first && b != last {
            cur.push(b);
        }
        if last != first {
            cur.push(last);
        }
    };
    for (&a, &b) in x.iter().zip(y) {
        if b.is_nan() || a.is_nan() {
            if open {
                flush(&mut cur, first, mn, mx, last);
                open = false;
            }
            if !cur.is_empty() {
                runs.push(std::mem::take(&mut cur));
            }
            col = i64::MIN;
            continue;
        }
        let p = px(a);
        let c = p.floor() as i64;
        if open && c == col {
            if b < mn.1 {
                mn = (p, b);
            }
            if b > mx.1 {
                mx = (p, b);
            }
            last = (p, b);
        } else {
            if open {
                flush(&mut cur, first, mn, mx, last);
            }
            col = c;
            first = (p, b);
            mn = (p, b);
            mx = (p, b);
            last = (p, b);
            open = true;
        }
    }
    if open {
        flush(&mut cur, first, mn, mx, last);
    }
    if !cur.is_empty() {
        runs.push(cur);
    }
    runs
}

/// Largest-triangle-three-buckets: `threshold` points of `x`, `y` that
/// keep the shape (Steinarsson 2013).  The first and last always stay.
pub fn lttb(x: &[f64], y: &[f64], threshold: usize) -> Vec<usize> {
    let n = x.len().min(y.len());
    if threshold >= n || threshold < 3 {
        return (0..n).collect();
    }
    let mut out = Vec::with_capacity(threshold);
    out.push(0);
    let every = (n - 2) as f64 / (threshold - 2) as f64;
    let mut a = 0usize;
    for i in 0..threshold - 2 {
        let start = ((i + 1) as f64 * every) as usize + 1;
        let end = (((i + 2) as f64 * every) as usize + 1).min(n);
        // The average of the next bucket.
        let (mut ax, mut ay) = (0.0, 0.0);
        let cnt = (end - start).max(1) as f64;
        for j in start..end.max(start) {
            ax += x[j];
            ay += y[j];
        }
        ax /= cnt;
        ay /= cnt;
        let rs = (i as f64 * every) as usize + 1;
        let re = start;
        let (px, py) = (x[a], y[a]);
        let mut best = (-1.0f64, rs);
        for j in rs..re.max(rs + 1).min(n - 1) {
            let area = ((px - ax) * (y[j] - py) - (px - x[j]) * (ay - py)).abs();
            if area > best.0 {
                best = (area, j);
            }
        }
        out.push(best.1);
        a = best.1;
    }
    out.push(n - 1);
    out
}

// ---------------------------------------------------------------------------
// Splines
// ---------------------------------------------------------------------------

/// Tangents of a monotone cubic Hermite interpolant (Fritsch-Carlson):
/// the curve never overshoots between points.  `x` strictly increasing.
pub fn monotone_tangents(x: &[f64], y: &[f64]) -> Vec<f64> {
    let n = x.len();
    if n < 2 {
        return vec![0.0; n];
    }
    let d: Vec<f64> = (0..n - 1)
        .map(|i| (y[i + 1] - y[i]) / (x[i + 1] - x[i]).max(1e-300))
        .collect();
    let mut m = vec![0.0; n];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for i in 1..n - 1 {
        m[i] = if d[i - 1] * d[i] <= 0.0 {
            0.0
        } else {
            (d[i - 1] + d[i]) / 2.0
        };
    }
    for i in 0..n - 1 {
        if d[i] == 0.0 {
            m[i] = 0.0;
            m[i + 1] = 0.0;
        } else {
            let (a, b) = (m[i] / d[i], m[i + 1] / d[i]);
            let s = a * a + b * b;
            if s > 9.0 {
                let t = 3.0 / s.sqrt();
                m[i] = t * a * d[i];
                m[i + 1] = t * b * d[i];
            }
        }
    }
    m
}

/// Catmull-Rom (uniform in x spacing: tangents from the neighbors).
pub fn catmull_tangents(x: &[f64], y: &[f64]) -> Vec<f64> {
    let n = x.len();
    let mut m = vec![0.0; n];
    for (i, mi) in m.iter_mut().enumerate() {
        let (a, b) = (i.saturating_sub(1), (i + 1).min(n - 1));
        let dx = x[b] - x[a];
        *mi = if dx.abs() < 1e-300 {
            0.0
        } else {
            (y[b] - y[a]) / dx
        };
    }
    m
}

/// The curve through `x`, `y` with `tangents`, `per_seg` points per
/// segment (the knots included).
pub fn hermite_points(x: &[f64], y: &[f64], tangents: &[f64], per_seg: usize) -> Vec<(f64, f64)> {
    let n = x.len();
    let mut out = Vec::with_capacity(n * per_seg.max(1));
    for i in 0..n.saturating_sub(1) {
        let h = x[i + 1] - x[i];
        for k in 0..per_seg.max(1) {
            let t = k as f64 / per_seg.max(1) as f64;
            let (t2, t3) = (t * t, t * t * t);
            let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
            let h10 = t3 - 2.0 * t2 + t;
            let h01 = -2.0 * t3 + 3.0 * t2;
            let h11 = t3 - t2;
            out.push((
                x[i] + t * h,
                h00 * y[i] + h10 * h * tangents[i] + h01 * y[i + 1] + h11 * h * tangents[i + 1],
            ));
        }
    }
    if n > 0 {
        out.push((x[n - 1], y[n - 1]));
    }
    out
}

// ---------------------------------------------------------------------------
// Histograms
// ---------------------------------------------------------------------------

ccl::ccl_enum! {
    /// How the number of histogram bins is chosen.
    #[derive(Default)]
    pub enum BinRule {
        /// `Bins` bins (10 when `Bins` is 0).
        #[default]
        Fixed => "brFixed",
        /// `ceil(log2 n) + 1`.
        Sturges => "brSturges",
        /// Width `3.49 s / n^(1/3)`.
        Scott => "brScott",
        /// Width `2 IQR / n^(1/3)`.
        FreedmanDiaconis => "brFreedmanDiaconis",
        /// Bins of `BinWidth`.
        FixedWidth => "brFixedWidth",
    }
}

ccl::ccl_enum! {
    /// What a histogram's bars show.
    #[derive(Default)]
    pub enum HistMode {
        /// The count per bin.
        #[default]
        Count => "hmCount",
        /// Counts / (n * width): the area is 1.
        Density => "hmDensity",
        /// Running counts.
        Cumulative => "hmCumulative",
        /// Running density (ends at 1).
        CumulativeDensity => "hmCumulativeDensity",
    }
}

/// The bin edges for `values` (finite ones) by `rule`.
pub fn bin_edges(values: &[f64], rule: BinRule, bins: usize, width: f64) -> Vec<f64> {
    let mut v: Vec<f64> = values.iter().copied().filter(|a| a.is_finite()).collect();
    if v.is_empty() {
        return vec![0.0, 1.0];
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let (lo, hi) = (v[0], v[v.len() - 1]);
    let n = v.len() as f64;
    let span = hi - lo;
    if span <= 0.0 {
        return vec![lo - 0.5, lo + 0.5];
    }
    let quantile = |q: f64| {
        let p = q * (v.len() - 1) as f64;
        let (i, f) = (p.floor() as usize, p.fract());
        if i + 1 < v.len() {
            v[i] * (1.0 - f) + v[i + 1] * f
        } else {
            v[i]
        }
    };
    let by_width = |w: f64| (((span / w).ceil() as usize).clamp(1, 100_000), w);
    let (count, w) = match rule {
        BinRule::Fixed => {
            let c = if bins == 0 { 10 } else { bins.min(100_000) };
            (c, span / c as f64)
        }
        BinRule::Sturges => {
            let c = (n.log2().ceil() as usize + 1).max(1);
            (c, span / c as f64)
        }
        BinRule::Scott => {
            let mean = v.iter().sum::<f64>() / n;
            let sd = (v.iter().map(|a| (a - mean).powi(2)).sum::<f64>() / n).sqrt();
            by_width((3.49 * sd / n.cbrt()).max(span / 100_000.0))
        }
        BinRule::FreedmanDiaconis => {
            let iqr = quantile(0.75) - quantile(0.25);
            let w = if iqr > 0.0 {
                2.0 * iqr / n.cbrt()
            } else {
                span / (n.log2().ceil() + 1.0)
            };
            by_width(w.max(span / 100_000.0))
        }
        BinRule::FixedWidth => by_width(if width > 0.0 {
            width.max(span / 100_000.0)
        } else {
            span / 10.0
        }),
    };
    // Bin edges on whole multiples of the width when the width is given.
    let start = if rule == BinRule::FixedWidth && width > 0.0 {
        (lo / w).floor() * w
    } else {
        lo
    };
    let count = if rule == BinRule::FixedWidth && width > 0.0 {
        (((hi - start) / w).floor() as usize + 1).clamp(1, 100_000)
    } else {
        count
    };
    (0..=count).map(|i| start + w * i as f64).collect()
}

/// The height of every bin of `edges` for `values` in `mode`.
pub fn histogram(values: &[f64], edges: &[f64], mode: HistMode) -> Vec<f64> {
    let bins = edges.len().saturating_sub(1);
    let mut counts = vec![0.0f64; bins];
    let mut total = 0.0;
    for &a in values.iter().filter(|a| a.is_finite()) {
        if bins == 0 || a < edges[0] || a > edges[bins] {
            continue;
        }
        // The last bin includes its right edge.
        let i = edges
            .partition_point(|e| *e <= a)
            .saturating_sub(1)
            .min(bins - 1);
        counts[i] += 1.0;
        total += 1.0;
    }
    let density = matches!(mode, HistMode::Density | HistMode::CumulativeDensity);
    if density && total > 0.0 {
        for (i, c) in counts.iter_mut().enumerate() {
            *c /= total * (edges[i + 1] - edges[i]);
        }
    }
    if matches!(mode, HistMode::Cumulative | HistMode::CumulativeDensity) {
        let mut run = 0.0;
        for (i, c) in counts.iter_mut().enumerate() {
            run += if matches!(mode, HistMode::CumulativeDensity) {
                *c * (edges[i + 1] - edges[i])
            } else {
                *c
            };
            *c = run;
        }
    }
    counts
}

// ---------------------------------------------------------------------------
// Fit
// ---------------------------------------------------------------------------

/// The least-squares line `y = a + b x` and its R^2 (`None`: under two
/// distinct x).
pub fn linear_fit(x: &[f64], y: &[f64]) -> Option<(f64, f64, f64)> {
    let pts: Vec<(f64, f64)> = x
        .iter()
        .zip(y)
        .filter(|(a, b)| a.is_finite() && b.is_finite())
        .map(|(a, b)| (*a, *b))
        .collect();
    let n = pts.len() as f64;
    if pts.len() < 2 {
        return None;
    }
    let (mx, my) = (
        pts.iter().map(|p| p.0).sum::<f64>() / n,
        pts.iter().map(|p| p.1).sum::<f64>() / n,
    );
    let sxx: f64 = pts.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let sxy: f64 = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let syy: f64 = pts.iter().map(|p| (p.1 - my).powi(2)).sum();
    if sxx <= 0.0 {
        return None;
    }
    let b = sxy / sxx;
    let r2 = if syy > 0.0 {
        sxy * sxy / (sxx * syy)
    } else {
        1.0
    };
    Some((my - b * mx, b, r2))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(v: f64) -> f64 {
        v
    }

    #[test]
    fn minmax_keeps_spikes() {
        let n = 100_000;
        let x: Vec<f64> = (0..n).map(|i| i as f64 / 100.0).collect();
        let mut y: Vec<f64> = x.iter().map(|v| (v / 50.0).sin()).collect();
        y[54_321] = 42.0;
        y[77_777] = -42.0;
        let runs = minmax_decimate(&x, &y, &px);
        assert_eq!(runs.len(), 1);
        let pts = &runs[0];
        assert!(pts.len() <= 4 * 1000 + 4, "{} points", pts.len());
        assert!(
            pts.iter().any(|p| p.1 == 42.0) && pts.iter().any(|p| p.1 == -42.0),
            "the extremes survive"
        );
        assert!(pts.windows(2).all(|w| w[0].0 <= w[1].0), "in x order");
        // The global min and max of every column are present.
        let (mn, mx) = (
            y.iter().cloned().fold(f64::MAX, f64::min),
            y.iter().cloned().fold(f64::MIN, f64::max),
        );
        assert!(pts.iter().any(|p| p.1 == mn) && pts.iter().any(|p| p.1 == mx));
    }

    #[test]
    fn nan_splits_runs() {
        let x = [0.0, 1.0, 2.0, 3.0, 4.0];
        let y = [1.0, 2.0, f64::NAN, 4.0, 5.0];
        let runs = minmax_decimate(&x, &y, &px);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].len(), 2);
        assert_eq!(runs[1].len(), 2);
    }

    #[test]
    fn lttb_keeps_ends_and_peaks() {
        let n = 10_000;
        let x: Vec<f64> = (0..n).map(|i| i as f64).collect();
        let mut y: Vec<f64> = x.iter().map(|v| (v / 300.0).sin()).collect();
        y[5000] = 10.0;
        let idx = lttb(&x, &y, 200);
        assert_eq!(idx.len(), 200);
        assert_eq!((idx[0], idx[199]), (0, n - 1));
        assert!(idx.contains(&5000), "the peak is the largest triangle");
        assert!(idx.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(lttb(&x[..50], &y[..50], 200).len(), 50);
    }

    #[test]
    fn monotone_spline_does_not_overshoot() {
        // A step-like data set: a natural cubic would ring.
        let x = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0];
        let y = [0.0, 0.0, 0.0, 10.0, 10.0, 10.0];
        let m = monotone_tangents(&x, &y);
        let pts = hermite_points(&x, &y, &m, 20);
        assert!(
            pts.iter().all(|p| p.1 >= -1e-12 && p.1 <= 10.0 + 1e-12),
            "within the data's range"
        );
        assert!(
            pts.windows(2).all(|w| w[1].1 >= w[0].1 - 1e-12),
            "non-decreasing"
        );
        assert_eq!(pts.first().unwrap(), &(0.0, 0.0));
        assert_eq!(pts.last().unwrap(), &(5.0, 10.0));
        // It passes through the knots.
        assert!(
            pts.iter()
                .any(|p| (p.0 - 3.0).abs() < 1e-12 && (p.1 - 10.0).abs() < 1e-12)
        );
        let c = catmull_tangents(&x, &y);
        let cp = hermite_points(&x, &y, &c, 20);
        assert!(
            cp.iter().any(|p| p.1 < -1e-3 || p.1 > 10.0 + 1e-3),
            "Catmull-Rom does overshoot here"
        );
    }

    #[test]
    fn histogram_bins_by_the_rules() {
        let v: Vec<f64> = (0..1000).map(|i| i as f64 / 10.0).collect();
        let e = bin_edges(&v, BinRule::Sturges, 0, 0.0);
        assert_eq!(e.len() - 1, 11, "log2(1000) rounds up to 10, plus one");
        let e = bin_edges(&v, BinRule::Fixed, 5, 0.0);
        assert_eq!(e.len() - 1, 5);
        assert!((e[5] - 99.9).abs() < 1e-9);
        let e = bin_edges(&v, BinRule::FixedWidth, 0, 10.0);
        assert_eq!(e[0], 0.0);
        assert_eq!(e[1], 10.0);
        let e = bin_edges(&v, BinRule::FreedmanDiaconis, 0, 0.0);
        let iqr = 49.95;
        let w = 2.0 * iqr / 1000f64.cbrt();
        assert!((e[1] - e[0] - w).abs() < 0.2, "{} vs {w}", e[1] - e[0]);
        let e = bin_edges(&v, BinRule::Scott, 0, 0.0);
        assert!(e.len() > 5);
        // Counts add up, the last bin takes the right edge.
        let e = vec![0.0, 25.0, 50.0, 75.0, 99.9];
        let c = histogram(&v, &e, HistMode::Count);
        assert_eq!(c.iter().sum::<f64>(), 1000.0);
        assert_eq!(c, vec![250.0, 250.0, 250.0, 250.0]);
        let d = histogram(&v, &e, HistMode::Density);
        assert!(
            (d.iter()
                .zip(e.windows(2))
                .map(|(h, w)| h * (w[1] - w[0]))
                .sum::<f64>()
                - 1.0)
                .abs()
                < 1e-9,
            "area one"
        );
        let cum = histogram(&v, &e, HistMode::Cumulative);
        assert_eq!(cum, vec![250.0, 500.0, 750.0, 1000.0]);
        let cd = histogram(&v, &e, HistMode::CumulativeDensity);
        assert!((cd[3] - 1.0).abs() < 1e-9);
        // A constant sample still makes a bin.
        assert_eq!(
            bin_edges(&[3.0, 3.0], BinRule::Sturges, 0, 0.0),
            vec![2.5, 3.5]
        );
    }

    #[test]
    fn the_fit_finds_the_line() {
        let x: Vec<f64> = (0..20).map(|i| i as f64).collect();
        let y: Vec<f64> = x.iter().map(|v| 3.0 + 2.0 * v).collect();
        let (a, b, r2) = linear_fit(&x, &y).unwrap();
        assert!((a - 3.0).abs() < 1e-9 && (b - 2.0).abs() < 1e-9 && (r2 - 1.0).abs() < 1e-9);
        assert!(linear_fit(&[1.0], &[1.0]).is_none());
    }
}
