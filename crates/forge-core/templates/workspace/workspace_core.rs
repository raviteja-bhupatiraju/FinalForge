//! Statistics of a list of numbers: the library of the workspace (the
//! program in ../../src/main.rs uses it).

use std::fmt;

/// A summary of some numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub count: usize,
    pub mean: f64,
    pub median: f64,
    pub min: f64,
    pub max: f64,
    pub std_dev: f64,
}

/// The summary of `values`; None when there are none.
///
/// ```
/// let s = $ID_core::summarize(&[1.0, 2.0, 3.0, 4.0]).unwrap();
/// assert_eq!(s.median, 2.5);
/// ```
pub fn summarize(values: &[f64]) -> Option<Summary> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    let mean = sorted.iter().sum::<f64>() / n as f64;
    let median = if n % 2 == 1 { sorted[n / 2] } else { (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0 };
    let variance = sorted.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n as f64;
    Some(Summary { count: n, mean, median, min: sorted[0], max: sorted[n - 1], std_dev: variance.sqrt() })
}

/// The numbers in `text`, separated by spaces, commas or new lines.
pub fn parse_numbers(text: &str) -> Result<Vec<f64>, String> {
    text.split(|c: char| c.is_whitespace() || c == ',').filter(|s| !s.is_empty()).map(|s| s.parse().map_err(|_| format!("not a number: {s}"))).collect()
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        writeln!(f, "count   {}", self.count)?;
        writeln!(f, "mean    {:.3}", self.mean)?;
        writeln!(f, "median  {:.3}", self.median)?;
        writeln!(f, "min     {}", self.min)?;
        writeln!(f, "max     {}", self.max)?;
        writeln!(f, "std dev {:.3}", self.std_dev)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_of_an_odd_count() {
        let s = summarize(&[5.0, 1.0, 3.0]).unwrap();
        assert_eq!((s.count, s.median, s.min, s.max, s.mean), (3, 3.0, 1.0, 5.0, 3.0));
    }

    #[test]
    fn nothing_has_no_summary() {
        assert_eq!(summarize(&[]), None);
    }

    #[test]
    fn parses_numbers() {
        assert_eq!(parse_numbers("1, 2.5\n-3").unwrap(), vec![1.0, 2.5, -3.0]);
        assert_eq!(parse_numbers("1 x").unwrap_err(), "not a number: x");
    }
}
