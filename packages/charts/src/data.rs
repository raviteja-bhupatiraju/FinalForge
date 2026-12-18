//! Series data in columnar storage: `f64` vectors for x and y and the
//! optional columns (labels, own colors, a second y, errors, sizes,
//! color values), appended to cheaply, optionally a ring buffer of a
//! fixed size, with the bounds cached.

use std::cell::Cell;
use std::cmp::Ordering;
use std::ops::Range;

use ccl::types::Color;

/// The columns of one series.  All columns that are in use have the length
/// of `x`; the first `start` rows are dead (a ring buffer's dropped head,
/// compacted now and then).
#[derive(Clone, Debug, Default)]
pub struct SeriesData {
    x: Vec<f64>,
    y: Vec<f64>,
    labels: Vec<String>,
    colors: Vec<Option<Color>>,
    y2: Vec<f64>,
    xerr: Vec<(f64, f64)>,
    yerr: Vec<(f64, f64)>,
    sizes: Vec<f64>,
    cvals: Vec<f64>,
    start: usize,
    /// `0`: unbounded; else the most rows kept (the oldest drop).
    capacity: usize,
    sorted: bool,
    /// Bumped by every change: caches key on it.
    revision: u64,
    bounds: Cell<Option<Bounds>>,
}

/// The extent of the finite values of a series.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub x: (f64, f64),
    pub y: (f64, f64),
}

impl PartialEq for SeriesData {
    fn eq(&self, o: &Self) -> bool {
        self.x() == o.x()
            && self.y() == o.y()
            && self.labels() == o.labels()
            && self.colors() == o.colors()
            && self.y2() == o.y2()
            && self.xerr() == o.xerr()
            && self.yerr() == o.yerr()
            && self.sizes() == o.sizes()
            && self.cvals() == o.cvals()
    }
}

macro_rules! column {
    ($name:ident, $field:ident, $t:ty) => {
        pub fn $name(&self) -> &[$t] {
            let s = &self.$field;
            if s.is_empty() {
                s
            } else {
                &s[self.start.min(s.len())..]
            }
        }
    };
}

impl SeriesData {
    pub fn new() -> Self {
        SeriesData {
            sorted: true,
            ..Default::default()
        }
    }
    /// A ring buffer of `capacity` rows.
    pub fn with_capacity(capacity: usize) -> Self {
        SeriesData {
            capacity,
            sorted: true,
            ..Default::default()
        }
    }
    pub fn len(&self) -> usize {
        self.x.len() - self.start
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    column!(x, x, f64);
    column!(y, y, f64);
    column!(labels, labels, String);
    column!(colors, colors, Option<Color>);
    column!(y2, y2, f64);
    column!(xerr, xerr, (f64, f64));
    column!(yerr, yerr, (f64, f64));
    column!(sizes, sizes, f64);
    column!(cvals, cvals, f64);
    pub fn capacity(&self) -> usize {
        self.capacity
    }
    /// Keeps only the newest `capacity` rows from now on (`0`: all).
    pub fn set_capacity(&mut self, capacity: usize) {
        self.capacity = capacity;
        self.enforce_capacity();
        self.touch();
    }
    /// Whether x never decreases (what lets drawing find the visible rows
    /// by bisection and decimate by pixel column).
    pub fn is_sorted(&self) -> bool {
        self.sorted
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    fn touch(&mut self) {
        self.revision += 1;
        self.bounds.set(None);
    }

    pub fn clear(&mut self) {
        *self = SeriesData {
            capacity: self.capacity,
            revision: self.revision + 1,
            sorted: true,
            ..Default::default()
        };
    }

    /// Replaces the data by `x` and `y` (the shorter length counts).
    pub fn set_xy(&mut self, x: &[f64], y: &[f64]) {
        let n = x.len().min(y.len());
        let cap = self.capacity;
        let rev = self.revision;
        *self = SeriesData::default();
        self.capacity = cap;
        self.x = x[..n].to_vec();
        self.y = y[..n].to_vec();
        self.sorted = self
            .x
            .windows(2)
            .all(|w| w[1].partial_cmp(&w[0]) != Some(Ordering::Less));
        self.revision = rev + 1;
        self.enforce_capacity();
    }
    /// Replaces the data by `y` against 0, 1, 2...
    pub fn set_y(&mut self, y: &[f64]) {
        let x: Vec<f64> = (0..y.len()).map(|i| i as f64).collect();
        self.set_xy(&x, y);
    }
    /// Appends a point; with a capacity the oldest drops.
    pub fn push(&mut self, x: f64, y: f64) {
        self.push_uncapped(x, y);
        self.enforce_capacity();
    }
    fn push_uncapped(&mut self, x: f64, y: f64) {
        let n = self.x.len();
        if self.sorted && !self.is_empty() && x < self.x[n - 1] {
            self.sorted = false;
        }
        self.x.push(x);
        self.y.push(y);
        self.pad_columns(n + 1);
        self.revision += 1;
        // A new point only widens valid bounds.
        if let Some(b) = self.bounds.get()
            && x.is_finite()
            && y.is_finite()
        {
            self.bounds.set(Some(Bounds {
                x: (b.x.0.min(x), b.x.1.max(x)),
                y: (b.y.0.min(y), b.y.1.max(y)),
            }));
        }
    }
    /// Appends many points.
    pub fn extend(&mut self, x: &[f64], y: &[f64]) {
        for (a, b) in x.iter().zip(y) {
            self.push(*a, *b);
        }
    }
    /// Appends a labeled point with an own color.
    pub fn push_labeled(&mut self, x: f64, y: f64, label: &str, color: Option<Color>) {
        let n = self.x.len();
        let want_labels = !label.is_empty() || !self.labels.is_empty();
        let want_colors = color.is_some() || !self.colors.is_empty();
        if want_labels && self.labels.len() < n {
            self.labels.resize(n, String::new());
        }
        if want_colors && self.colors.len() < n {
            self.colors.resize(n, None);
        }
        self.push_uncapped(x, y);
        if want_labels {
            self.labels.resize(n + 1, String::new());
            self.labels[n] = label.to_string();
        }
        if want_colors {
            self.colors.resize(n + 1, None);
            self.colors[n] = color;
        }
        self.enforce_capacity();
    }
    /// Sets the label column (`labels` shorter: padded with empty ones).
    pub fn set_labels(&mut self, labels: Vec<String>) {
        self.labels = labels;
        self.labels.resize(self.x.len(), String::new());
        self.start_aligned();
        self.touch();
    }
    pub fn set_colors(&mut self, colors: Vec<Option<Color>>) {
        self.colors = colors;
        self.colors.resize(self.x.len(), None);
        self.start_aligned();
        self.touch();
    }
    pub fn set_y2(&mut self, v: &[f64]) {
        self.y2 = vec![f64::NAN; self.start];
        self.y2.extend_from_slice(&v[..v.len().min(self.len())]);
        self.y2.resize(self.x.len(), f64::NAN);
        self.touch();
    }
    pub fn set_xerr(&mut self, v: &[(f64, f64)]) {
        self.xerr = vec![(0.0, 0.0); self.start];
        self.xerr.extend_from_slice(&v[..v.len().min(self.len())]);
        self.xerr.resize(self.x.len(), (0.0, 0.0));
        self.touch();
    }
    pub fn set_yerr(&mut self, v: &[(f64, f64)]) {
        self.yerr = vec![(0.0, 0.0); self.start];
        self.yerr.extend_from_slice(&v[..v.len().min(self.len())]);
        self.yerr.resize(self.x.len(), (0.0, 0.0));
        self.touch();
    }
    pub fn set_sizes(&mut self, v: &[f64]) {
        self.sizes = vec![f64::NAN; self.start];
        self.sizes.extend_from_slice(&v[..v.len().min(self.len())]);
        self.sizes.resize(self.x.len(), f64::NAN);
        self.touch();
    }
    pub fn set_cvals(&mut self, v: &[f64]) {
        self.cvals = vec![f64::NAN; self.start];
        self.cvals.extend_from_slice(&v[..v.len().min(self.len())]);
        self.cvals.resize(self.x.len(), f64::NAN);
        self.touch();
    }
    fn start_aligned(&mut self) {
        // Setting a column of full length keeps the dead head aligned.
    }

    fn pad_columns(&mut self, n: usize) {
        if !self.labels.is_empty() {
            self.labels.resize(n, String::new());
        }
        if !self.colors.is_empty() {
            self.colors.resize(n, None);
        }
        if !self.y2.is_empty() {
            self.y2.resize(n, f64::NAN);
        }
        if !self.xerr.is_empty() {
            self.xerr.resize(n, (0.0, 0.0));
        }
        if !self.yerr.is_empty() {
            self.yerr.resize(n, (0.0, 0.0));
        }
        if !self.sizes.is_empty() {
            self.sizes.resize(n, f64::NAN);
        }
        if !self.cvals.is_empty() {
            self.cvals.resize(n, f64::NAN);
        }
    }

    fn enforce_capacity(&mut self) {
        if self.capacity > 0 && self.len() > self.capacity {
            self.start = self.x.len() - self.capacity;
            // The oldest rows may have held the extremes.
            self.bounds.set(None);
            // Compact when the dead head is as long as the live rows.
            if self.start >= self.capacity.max(256) {
                let s = self.start;
                self.x.drain(..s);
                self.y.drain(..s);
                for c in [&mut self.y2, &mut self.sizes, &mut self.cvals] {
                    if !c.is_empty() {
                        c.drain(..s);
                    }
                }
                if !self.labels.is_empty() {
                    self.labels.drain(..s);
                }
                if !self.colors.is_empty() {
                    self.colors.drain(..s);
                }
                if !self.xerr.is_empty() {
                    self.xerr.drain(..s);
                }
                if !self.yerr.is_empty() {
                    self.yerr.drain(..s);
                }
                self.start = 0;
            }
            if !self.sorted {
                self.sorted = self
                    .x()
                    .windows(2)
                    .all(|w| w[1].partial_cmp(&w[0]) != Some(Ordering::Less));
            }
        }
    }

    /// The finite extent (error bars and `y2` included); `None` when empty.
    pub fn bounds(&self) -> Option<Bounds> {
        if let Some(b) = self.bounds.get() {
            return Some(b);
        }
        let (x, y) = (self.x(), self.y());
        if x.is_empty() {
            return None;
        }
        let mut b = Bounds {
            x: (f64::INFINITY, f64::NEG_INFINITY),
            y: (f64::INFINITY, f64::NEG_INFINITY),
        };
        for (i, (&a, &c)) in x.iter().zip(y).enumerate() {
            if !a.is_finite() {
                continue;
            }
            b.x = (b.x.0.min(a), b.x.1.max(a));
            if c.is_finite() {
                b.y = (b.y.0.min(c), b.y.1.max(c));
            }
            let _ = i;
        }
        for &v in self.y2() {
            if v.is_finite() {
                b.y = (b.y.0.min(v), b.y.1.max(v));
            }
        }
        for (i, &(lo, hi)) in self.yerr().iter().enumerate() {
            let c = y[i];
            if c.is_finite() {
                b.y = (b.y.0.min(c - lo.abs()), b.y.1.max(c + hi.abs()));
            }
        }
        for (i, &(lo, hi)) in self.xerr().iter().enumerate() {
            let a = x[i];
            if a.is_finite() {
                b.x = (b.x.0.min(a - lo.abs()), b.x.1.max(a + hi.abs()));
            }
        }
        if b.x.0 > b.x.1 {
            return None;
        }
        if b.y.0 > b.y.1 {
            b.y = (0.0, 1.0);
        }
        self.bounds.set(Some(b));
        Some(b)
    }

    /// The rows whose x lies in `lo..=hi`, plus one on each side (so a
    /// line enters and leaves the view); all rows when x is not sorted.
    pub fn visible(&self, lo: f64, hi: f64) -> Range<usize> {
        let x = self.x();
        if !self.sorted || x.is_empty() {
            return 0..x.len();
        }
        let a = x.partition_point(|v| *v < lo).saturating_sub(1);
        let b = (x.partition_point(|v| *v <= hi) + 1).min(x.len());
        a..b.max(a)
    }

    /// The row whose x is nearest to `v` (bisection when sorted).
    pub fn nearest_x(&self, v: f64) -> Option<usize> {
        let x = self.x();
        if x.is_empty() {
            return None;
        }
        if self.sorted {
            let i = x.partition_point(|a| *a < v);
            let cand = [i.checked_sub(1), (i < x.len()).then_some(i)];
            return cand
                .into_iter()
                .flatten()
                .min_by(|a, b| (x[*a] - v).abs().total_cmp(&(x[*b] - v).abs()));
        }
        (0..x.len())
            .filter(|i| x[*i].is_finite())
            .min_by(|a, b| (x[*a] - v).abs().total_cmp(&(x[*b] - v).abs()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_track_sortedness_and_bounds() {
        let mut d = SeriesData::new();
        for i in 0..10 {
            d.push(i as f64, (i * i) as f64);
        }
        assert!(d.is_sorted());
        assert_eq!(
            d.bounds().unwrap(),
            Bounds {
                x: (0.0, 9.0),
                y: (0.0, 81.0)
            }
        );
        d.push(3.0, -5.0);
        assert!(!d.is_sorted());
        assert_eq!(d.bounds().unwrap().y.0, -5.0);
        assert_eq!(d.len(), 11);
    }

    #[test]
    fn a_ring_buffer_keeps_the_newest_rows() {
        let mut d = SeriesData::with_capacity(100);
        d.set_y2(&[]);
        for i in 0..10_000 {
            d.push(i as f64, (i % 7) as f64);
        }
        assert_eq!(d.len(), 100);
        assert_eq!(d.x()[0], 9900.0);
        assert_eq!(*d.x().last().unwrap(), 9999.0);
        assert_eq!(d.bounds().unwrap().x, (9900.0, 9999.0));
        assert!(d.is_sorted());
        // The columns stay parallel through compaction.
        let mut e = SeriesData::with_capacity(10);
        e.push_labeled(0.0, 0.0, "a", None);
        for i in 1..5000 {
            e.push_labeled(i as f64, 0.0, &i.to_string(), None);
        }
        assert_eq!(e.labels().len(), e.len());
        assert_eq!(e.labels()[0], "4990");
    }

    #[test]
    fn visible_rows_are_found_by_bisection() {
        let mut d = SeriesData::new();
        d.set_xy(
            &(0..1000).map(|i| i as f64).collect::<Vec<_>>(),
            &vec![0.0; 1000],
        );
        assert_eq!(d.visible(100.0, 200.0), 99..202);
        assert_eq!(d.visible(-50.0, -10.0), 0..1);
        assert_eq!(d.nearest_x(10.4), Some(10));
        assert_eq!(d.nearest_x(1e9), Some(999));
    }

    #[test]
    fn error_columns_widen_the_bounds() {
        let mut d = SeriesData::new();
        d.set_xy(&[1.0, 2.0], &[10.0, 20.0]);
        d.set_yerr(&[(1.0, 2.0), (3.0, 4.0)]);
        assert_eq!(d.bounds().unwrap().y, (9.0, 24.0));
    }
}
