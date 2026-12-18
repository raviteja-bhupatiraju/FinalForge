//! Data statistics: for a column the count, the NULLs, the distinct values, the smallest and
//! largest, the mean and the lengths, the most frequent values and, for numbers, a histogram.
//! A big table is profiled on a sample (its first rows).

use super::{CANCELLED, Db, Progress, Report, quote_name};
use crate::sqlrun::result::ColKind;
use crate::sqltools::dialect::Dialect;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColumnStats {
    pub name: String,
    pub rows: u64,
    pub nulls: u64,
    pub distinct: u64,
    pub min: Option<String>,
    pub max: Option<String>,
    pub mean: Option<f64>,
    pub min_len: Option<u64>,
    pub max_len: Option<u64>,
    /// The most frequent values and how often (`NULL` is shown as `(NULL)`).
    pub top: Vec<(String, u64)>,
    /// Numbers only: ten ranges and how many values fall in each.
    pub histogram: Vec<(String, u64)>,
    /// The statistics are of the first rows only.
    pub sampled: bool,
}

impl ColumnStats {
    pub fn null_percent(&self) -> f64 {
        if self.rows == 0 {
            0.0
        } else {
            self.nulls as f64 * 100.0 / self.rows as f64
        }
    }

    /// Every value is different (a candidate key).
    pub fn is_unique(&self) -> bool {
        self.rows > 0 && self.nulls == 0 && self.distinct == self.rows
    }

    /// A text summary, one line a figure.
    pub fn text(&self) -> String {
        let mut s = format!(
            "Column {}{}\n  rows {}, NULL {} ({:.1}%), distinct {}{}\n",
            self.name,
            if self.sampled {
                " (first rows only)"
            } else {
                ""
            },
            self.rows,
            self.nulls,
            self.null_percent(),
            self.distinct,
            if self.is_unique() {
                " (all different)"
            } else {
                ""
            }
        );
        if let (Some(a), Some(b)) = (&self.min, &self.max) {
            s.push_str(&format!("  smallest {a}, largest {b}\n"));
        }
        if let Some(m) = self.mean {
            s.push_str(&format!("  mean {}\n", trim_float(m)));
        }
        if let (Some(a), Some(b)) = (self.min_len, self.max_len) {
            s.push_str(&format!("  length {a} to {b}\n"));
        }
        if !self.top.is_empty() {
            s.push_str("  most frequent:\n");
            let max = self.top.iter().map(|t| t.1).max().unwrap_or(1);
            for (v, n) in &self.top {
                s.push_str(&format!(
                    "    {:<24} {:>8}  {}\n",
                    clip(v, 24),
                    n,
                    bar(*n, max, 24)
                ));
            }
        }
        if !self.histogram.is_empty() {
            s.push_str("  histogram:\n");
            let max = self.histogram.iter().map(|t| t.1).max().unwrap_or(1);
            for (v, n) in &self.histogram {
                s.push_str(&format!("    {:<24} {:>8}  {}\n", v, n, bar(*n, max, 24)));
            }
        }
        s
    }
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.replace('\n', " ")
    } else {
        format!(
            "{}\u{2026}",
            s.chars().take(n - 1).collect::<String>().replace('\n', " ")
        )
    }
}

fn trim_float(v: f64) -> String {
    let t = format!("{v:.4}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A bar of `#` as long as `n` is to `max`, at most `width`.
pub fn bar(n: u64, max: u64, width: usize) -> String {
    if max == 0 {
        return String::new();
    }
    let len = ((n as f64 / max as f64) * width as f64).round() as usize;
    "#".repeat(if n > 0 { len.max(1) } else { 0 })
}

fn first_number(rs: &crate::sqlrun::result::ResultSet, col: usize) -> Option<String> {
    rs.rows
        .first()
        .and_then(|r| r.get(col))
        .filter(|c| !c.null)
        .map(|c| c.text.clone())
}

fn count_of(rs: &crate::sqlrun::result::ResultSet, col: usize) -> u64 {
    first_number(rs, col)
        .and_then(|t| t.trim().parse::<f64>().ok())
        .map_or(0, |v| v as u64)
}

/// The statistics of one column of `table`.  `sample`: only its first rows.
pub fn profile_column(
    db: &mut dyn Db,
    table: &str,
    column: &str,
    kind: ColKind,
    sample: Option<u64>,
) -> Result<ColumnStats, String> {
    let d = db.dialect();
    let q = d.quote_ident(column, false);
    let t = quote_name(d, table);
    let source = match sample {
        Some(n) => format!("(SELECT {q} FROM {t} {}) AS s", limit_clause(d, n)),
        None => t.clone(),
    };
    let mut st = ColumnStats {
        name: column.to_string(),
        sampled: sample.is_some(),
        ..Default::default()
    };
    let text_len = matches!(kind, ColKind::Text | ColKind::Other);
    let numeric = kind == ColKind::Number;
    let mut select =
        format!("SELECT count(*), count({q}), count(DISTINCT {q}), min({q}), max({q})");
    if numeric {
        select.push_str(&format!(", avg({q})"));
    } else {
        select.push_str(", NULL");
    }
    if text_len {
        select.push_str(&format!(", min(length({q})), max(length({q}))"));
    }
    let rs = db.query(&format!("{select} FROM {source}"))?;
    let total = count_of(&rs, 0);
    let present = count_of(&rs, 1);
    st.rows = total;
    st.nulls = total.saturating_sub(present);
    st.distinct = count_of(&rs, 2);
    st.min = first_number(&rs, 3);
    st.max = first_number(&rs, 4);
    st.mean = first_number(&rs, 5).and_then(|t| t.trim().parse::<f64>().ok());
    if text_len {
        st.min_len = first_number(&rs, 6)
            .and_then(|t| t.trim().parse::<f64>().ok())
            .map(|v| v as u64);
        st.max_len = first_number(&rs, 7)
            .and_then(|t| t.trim().parse::<f64>().ok())
            .map(|v| v as u64);
    }
    // Blobs and long texts are not worth grouping.
    if kind != ColKind::Blob {
        let top = db.query(&format!(
            "SELECT {q}, count(*) AS n FROM {source} GROUP BY {q} ORDER BY n DESC, {q} {}",
            limit_clause(d, 10)
        ))?;
        st.top = top
            .rows
            .iter()
            .map(|r| {
                (
                    if r[0].null {
                        "(NULL)".to_string()
                    } else {
                        r[0].text.clone()
                    },
                    r.get(1)
                        .and_then(|c| c.text.trim().parse::<f64>().ok())
                        .map_or(0, |v| v as u64),
                )
            })
            .collect();
    }
    if numeric
        && let (Some(lo), Some(hi)) = (
            st.min.as_deref().and_then(|v| v.trim().parse::<f64>().ok()),
            st.max.as_deref().and_then(|v| v.trim().parse::<f64>().ok()),
        )
    {
        if hi > lo {
            let width = (hi - lo) / 10.0;
            let int = if d == Dialect::MySql {
                "SIGNED"
            } else {
                "INTEGER"
            };
            let sql = format!(
                "SELECT CAST(({q} - {lo}) / {width} AS {int}) AS b, count(*) FROM {source} WHERE {q} IS NOT NULL GROUP BY b ORDER BY b"
            );
            let rs = db.query(&sql)?;
            let mut buckets = [0u64; 10];
            for r in &rs.rows {
                let b = r[0]
                    .text
                    .trim()
                    .parse::<f64>()
                    .unwrap_or(0.0)
                    .clamp(0.0, 9.0) as usize;
                buckets[b] += r
                    .get(1)
                    .and_then(|c| c.text.trim().parse::<f64>().ok())
                    .map_or(0, |v| v as u64);
            }
            st.histogram = buckets
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    (
                        format!(
                            "{} .. {}",
                            trim_float(lo + width * i as f64),
                            trim_float(lo + width * (i + 1) as f64)
                        ),
                        *n,
                    )
                })
                .collect();
        } else {
            st.histogram = vec![(trim_float(lo), present)];
        }
    }
    Ok(st)
}

fn limit_clause(d: Dialect, n: u64) -> String {
    match d {
        Dialect::Generic => format!("OFFSET 0 ROWS FETCH NEXT {n} ROWS ONLY"),
        _ => format!("LIMIT {n}"),
    }
}

/// The statistics of each of `columns` (`name`, kind).
pub fn profile_table(
    db: &mut dyn Db,
    table: &str,
    columns: &[(String, ColKind)],
    sample: Option<u64>,
    report: Report,
) -> Result<Vec<ColumnStats>, String> {
    let mut out = Vec::new();
    for (i, (name, kind)) in columns.iter().enumerate() {
        out.push(profile_column(db, table, name, *kind, sample)?);
        if !report(&Progress {
            done: i as u64 + 1,
            total: Some(columns.len() as u64),
            note: format!("column {name}"),
        }) {
            return Err(CANCELLED.into());
        }
    }
    Ok(out)
}
