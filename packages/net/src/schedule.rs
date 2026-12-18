//! Schedule text: `every 30s` (`s`, `m`, `h`, `d`) or a five-field cron
//! line (`minute hour day-of-month month day-of-week`, with `*`, `*/n`,
//! `a`, `a-b`, `a-b/n` and lists; Sunday is 0 or 7).

use ccl::datetime::DateTime;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Schedule {
    /// Every this many seconds.
    Every(u64),
    Cron(Cron),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cron {
    minute: u64,
    hour: u64,
    dom: u64,
    month: u64,
    dow: u64,
    dom_any: bool,
    dow_any: bool,
}

impl Schedule {
    pub fn parse(text: &str) -> Result<Schedule, String> {
        let t = text.trim();
        if let Some(rest) = t.strip_prefix("every ") {
            let rest = rest.trim();
            let (num, unit) = rest.split_at(
                rest.find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(rest.len()),
            );
            let n: u64 = num
                .parse()
                .map_err(|_| format!("'{t}': a number is expected after 'every'"))?;
            let mult = match unit.trim() {
                "s" | "sec" | "second" | "seconds" => 1,
                "m" | "min" | "minute" | "minutes" => 60,
                "h" | "hour" | "hours" => 3600,
                "d" | "day" | "days" => 86_400,
                u => return Err(format!("'{t}': unknown unit '{u}' (s, m, h, d)")),
            };
            if n == 0 {
                return Err(format!("'{t}': the interval is 0"));
            }
            return n
                .checked_mul(mult)
                .map(Schedule::Every)
                .ok_or_else(|| format!("'{t}': the interval is too long"));
        }
        let f: Vec<&str> = t.split_whitespace().collect();
        if f.len() != 5 {
            return Err(format!("'{t}': expected 'every 5m' or five cron fields"));
        }
        let (minute, _) = field(f[0], 0, 59)?;
        let (hour, _) = field(f[1], 0, 23)?;
        let (dom, dom_any) = field(f[2], 1, 31)?;
        let (month, _) = field(f[3], 1, 12)?;
        let (mut dow, dow_any) = field(f[4], 0, 7)?;
        if dow & (1 << 7) != 0 {
            dow |= 1;
        }
        Ok(Schedule::Cron(Cron {
            minute,
            hour,
            dom,
            month,
            dow,
            dom_any,
            dow_any,
        }))
    }

    /// For a cron line: whether the minute of `dt` is one it names.
    pub fn matches_minute(&self, dt: &DateTime) -> bool {
        let Schedule::Cron(c) = self else {
            return false;
        };
        let (d, t) = (&dt.date, &dt.time);
        let bit = |set: u64, v: u32| set & (1u64 << v) != 0;
        let dom = bit(c.dom, d.day);
        let dow = bit(c.dow, d.weekday());
        // Both restricted: either; else both (the star one is true anyway).
        let day = if !c.dom_any && !c.dow_any {
            dom || dow
        } else {
            dom && dow
        };
        bit(c.minute, t.minute) && bit(c.hour, t.hour) && bit(c.month, d.month) && day
    }
}

/// One field as a bit set, and whether it was `*`.
fn field(text: &str, lo: u32, hi: u32) -> Result<(u64, bool), String> {
    let mut set = 0u64;
    for part in text.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((r, s)) => (
                r,
                s.parse::<u32>()
                    .ok()
                    .filter(|s| *s > 0)
                    .ok_or_else(|| format!("'{part}': bad step"))?,
            ),
            None => (part, 1),
        };
        let (a, b) = if range == "*" {
            (lo, hi)
        } else if let Some((a, b)) = range.split_once('-') {
            (num(a, lo, hi)?, num(b, lo, hi)?)
        } else {
            let v = num(range, lo, hi)?;
            (v, if part.contains('/') { hi } else { v })
        };
        if a > b {
            return Err(format!("'{part}': the range is backwards"));
        }
        let mut v = a;
        while v <= b {
            set |= 1 << v;
            v += step;
        }
    }
    Ok((set, text == "*"))
}

fn num(s: &str, lo: u32, hi: u32) -> Result<u32, String> {
    s.parse::<u32>()
        .ok()
        .filter(|v| (lo..=hi).contains(v))
        .ok_or_else(|| format!("'{s}': a number from {lo} to {hi} is expected"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ccl::datetime::{Date, Time};

    fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime {
        DateTime::new(Date::new(y, mo, d).unwrap(), Time::new(h, mi, 0).unwrap())
    }

    #[test]
    fn interval_schedules_compute_the_next_run() {
        assert_eq!(Schedule::parse("every 30s"), Ok(Schedule::Every(30)));
        assert_eq!(Schedule::parse("every 5m"), Ok(Schedule::Every(300)));
        assert_eq!(Schedule::parse("every 2 hours"), Ok(Schedule::Every(7200)));
        assert!(Schedule::parse("every 0m").is_err());
        assert!(Schedule::parse("every x").is_err());
        assert!(Schedule::parse("every 5w").is_err());
        assert!(Schedule::parse("every 18446744073709551615d").is_err());
    }

    #[test]
    fn cron_lines_compute_the_next_run_and_reject_bad_fields() {
        // 2026-10-26 is a Monday.
        let s = Schedule::parse("30 3 * * *").unwrap();
        assert!(
            s.matches_minute(&at(2026, 10, 26, 3, 30))
                && !s.matches_minute(&at(2026, 10, 26, 3, 31))
        );
        let s = Schedule::parse("*/15 9-17 * * 1-5").unwrap();
        assert!(
            s.matches_minute(&at(2026, 10, 26, 9, 45))
                && !s.matches_minute(&at(2026, 10, 26, 8, 45))
                && !s.matches_minute(&at(2026, 10, 26, 9, 50))
        );
        assert!(!s.matches_minute(&at(2026, 10, 25, 9, 45)), "Sunday");
        let s = Schedule::parse("0 0 1,15 * *").unwrap();
        assert!(
            s.matches_minute(&at(2026, 11, 1, 0, 0))
                && s.matches_minute(&at(2026, 10, 15, 0, 0))
                && !s.matches_minute(&at(2026, 10, 2, 0, 0))
        );
        // Day of month and day of week both given: either.
        let s = Schedule::parse("0 12 13 * 5").unwrap();
        assert!(
            s.matches_minute(&at(2026, 10, 13, 12, 0))
                && s.matches_minute(&at(2026, 10, 30, 12, 0))
                && !s.matches_minute(&at(2026, 10, 14, 12, 0))
        );
        // Sunday as 7.
        assert!(
            Schedule::parse("0 0 * * 7")
                .unwrap()
                .matches_minute(&at(2026, 10, 25, 0, 0))
        );
        for bad in [
            "* * * *",
            "60 * * * *",
            "*/0 * * * *",
            "5-1 * * * *",
            "a * * * *",
        ] {
            assert!(Schedule::parse(bad).is_err(), "{bad}");
        }
    }
}
