//! The task and its pieces, and the little date helpers (no date crate needed).

use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    #[default]
    Open,
    Done,
}

/// One file of a task's context.  `path` is relative to the project root with forward slashes
/// (a file outside the root keeps its absolute path); `line` and `col` are 0-based.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextEntry {
    pub path: String,
    pub line: usize,
    pub col: usize,
    /// The tab that was in front.
    pub front: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: u64,
    pub title: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub status: Status,
    /// `YYYY-MM-DD`.
    #[serde(default)]
    pub due: Option<String>,
    /// Seconds since the epoch.
    #[serde(default)]
    pub created: u64,
    #[serde(default)]
    pub completed: Option<u64>,
    #[serde(default)]
    pub time_spent_secs: u64,
    #[serde(default)]
    pub context: Vec<ContextEntry>,
}

/// Seconds since the epoch.
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The calendar date of a day number (days since 1970-01-01).
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Today (UTC) as `YYYY-MM-DD`.
pub fn today() -> String {
    let (y, m, d) = civil_from_days((now_secs() / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The date `days` days from today (UTC) as `YYYY-MM-DD`.
pub fn today_plus(days: i64) -> String {
    let (y, m, d) = civil_from_days((now_secs() / 86_400) as i64 + days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Whether `s` is a real calendar date `YYYY-MM-DD`.
pub fn valid_date(s: &str) -> bool {
    let p: Vec<&str> = s.split('-').collect();
    if p.len() != 3
        || p[0].len() != 4
        || p[1].len() != 2
        || p[2].len() != 2
        || !s.chars().all(|c| c.is_ascii_digit() || c == '-')
    {
        return false;
    }
    let (y, m, d): (i64, i64, i64) = (
        p[0].parse().unwrap_or(0),
        p[1].parse().unwrap_or(0),
        p[2].parse().unwrap_or(0),
    );
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let dim = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    y > 0 && (1..=dim).contains(&d)
}

/// `1h 05m`, `12m`; empty under a minute (the status bar changes only at a minute boundary, so the
/// first minute shows no time whether or not anything else refreshed it).
pub fn format_duration(secs: u64) -> String {
    if secs < 60 {
        return String::new();
    }
    let (h, m) = (secs / 3600, secs % 3600 / 60);
    if h > 0 {
        format!("{h}h {m:02}m")
    } else {
        format!("{m}m")
    }
}
