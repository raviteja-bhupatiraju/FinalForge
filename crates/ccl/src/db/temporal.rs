//! Typed dates, times and GUIDs (feature `db-datetime`): FireDAC's
//! `ftDate`, `ftTime`, `ftDateTime`, `ftTimeStampOffset` and `ftGuid`.
//! Values are plain integers (days, microseconds), so they compare, sort
//! and bind exactly; the calendar is [`crate::datetime`]'s (proleptic
//! Gregorian).  Text forms are ISO 8601 (`2026-10-23`, `13:45:30.25`,
//! `2026-10-23 13:45:30.25+02:00`) and parse leniently (`T` or a blank,
//! `Z`, `+02`, `+0200`, `+02:00`).

use std::fmt;

use crate::datetime as cal;

const MICROS: i64 = 1_000_000;
const DAY_MICROS: i64 = 86_400 * MICROS;

/// A calendar date: days since 1970-01-01.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date(pub i32);

/// A time of day (or, as MySQL's `TIME`, a span of up to ±838 hours):
/// microseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time(pub i64);

/// A date and time with no zone: microseconds since 1970-01-01 00:00:00.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DateTime(pub i64);

/// A moment in time with the zone it is shown in (`timestamp with time
/// zone`, `TimeStampOffset`): microseconds since 1970-01-01 UTC, and the
/// offset east of UTC in minutes.  Two timestamps at the same instant are
/// equal whatever their offsets.
#[derive(Clone, Copy, Debug)]
pub struct Timestamp {
    pub micros: i64,
    pub offset: i16,
}

/// A GUID / UUID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Guid(pub [u8; 16]);

// ---- digits -------------------------------------------------------------

/// A run of ASCII digits at the start of `s`: the number and the rest.
fn digits(s: &str, min: usize, max: usize) -> Option<(i64, &str)> {
    let n = s.bytes().take(max).take_while(u8::is_ascii_digit).count();
    (n >= min && n > 0).then(|| (s[..n].parse().unwrap_or(0), &s[n..]))
}

fn bad(text: &str, what: &str) -> String {
    format!("'{text}' is not a {what}")
}

// ---- Date ---------------------------------------------------------------

impl Date {
    /// The date `year-month-day`; `None` when there is no such day.
    pub fn from_ymd(year: i32, month: u32, day: u32) -> Option<Date> {
        let days = cal::Date::new(year, month, day)?.days();
        i32::try_from(days).ok().map(Date)
    }
    pub fn ymd(self) -> (i32, u32, u32) {
        let d = cal::Date::from_days(i64::from(self.0));
        (d.year, d.month, d.day)
    }
    /// 0 = Sunday .. 6 = Saturday.
    pub fn weekday(self) -> u32 {
        (i64::from(self.0) + 4).rem_euclid(7) as u32
    }
    pub fn add_days(self, n: i32) -> Option<Date> {
        self.0.checked_add(n).map(Date)
    }
    /// `IncMonth`: the same day `n` months on (the month's last day when it
    /// is shorter).
    pub fn add_months(self, n: i32) -> Date {
        Date(cal::Date::from_days(i64::from(self.0)).add_months(n).days() as i32)
    }
    pub fn to_ccl(self) -> cal::Date {
        cal::Date::from_days(i64::from(self.0))
    }
    pub fn from_ccl(d: cal::Date) -> Date {
        Date(d.days() as i32)
    }
    /// The midnight that starts it.
    pub fn midnight(self) -> DateTime {
        DateTime(i64::from(self.0) * DAY_MICROS)
    }
    /// `2026-10-23`, `ISO 8601` (a date and time: its date).
    pub fn parse(text: &str) -> Result<Date, String> {
        let t = text.trim();
        let err = || bad(text, "date (year-month-day)");
        let (neg, t) = match t.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, t),
        };
        let (y, rest) = digits(t, 1, 9).ok_or_else(err)?;
        let rest = rest.strip_prefix(['-', '/', '.']).ok_or_else(err)?;
        let (m, rest) = digits(rest, 1, 2).ok_or_else(err)?;
        let rest = rest.strip_prefix(['-', '/', '.']).ok_or_else(err)?;
        let (d, rest) = digits(rest, 1, 2).ok_or_else(err)?;
        if !(rest.is_empty() || rest.starts_with([' ', 'T', 't'])) {
            return Err(err());
        }
        Date::from_ymd(if neg { -(y as i32) } else { y as i32 }, m as u32, d as u32).ok_or_else(err)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (y, m, d) = self.ymd();
        if y < 0 {
            write!(f, "-{:04}-{m:02}-{d:02}", -y)
        } else {
            write!(f, "{y:04}-{m:02}-{d:02}")
        }
    }
}

// ---- Time ---------------------------------------------------------------

impl Time {
    pub fn from_hms_micro(hour: u32, minute: u32, second: u32, micro: u32) -> Option<Time> {
        (minute < 60 && second < 60 && micro < 1_000_000).then(|| {
            Time(
                (i64::from(hour) * 3600 + i64::from(minute) * 60 + i64::from(second)) * MICROS
                    + i64::from(micro),
            )
        })
    }
    /// Hours (beyond 23 for a span), minutes, seconds, microseconds of the
    /// absolute value.
    pub fn hms_micro(self) -> (u64, u32, u32, u32) {
        let t = self.0.unsigned_abs();
        let secs = t / MICROS as u64;
        (
            secs / 3600,
            (secs / 60 % 60) as u32,
            (secs % 60) as u32,
            (t % MICROS as u64) as u32,
        )
    }
    pub fn micros(self) -> i64 {
        self.0
    }
    /// `13:45:30`, `13:45:30.25` (a fraction only when there is one).
    pub fn parse(text: &str) -> Result<Time, String> {
        let t = text.trim();
        let err = || bad(text, "time (hour:minute:second)");
        let (neg, t) = match t.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, t),
        };
        let (h, rest) = digits(t, 1, 4).ok_or_else(err)?;
        let rest = rest.strip_prefix(':').ok_or_else(err)?;
        let (m, rest) = digits(rest, 1, 2).ok_or_else(err)?;
        let (s, micro, rest) = match rest.strip_prefix(':') {
            Some(r) => {
                let (s, r) = digits(r, 1, 2).ok_or_else(err)?;
                let (micro, r) = fraction(r);
                (s, micro, r)
            }
            None => (0, 0, rest),
        };
        if !rest.trim().is_empty() {
            return Err(err());
        }
        let v = Time::from_hms_micro(h as u32, m as u32, s as u32, micro).ok_or_else(err)?;
        Ok(if neg { Time(-v.0) } else { v })
    }
}

/// `.25` as microseconds (more digits are cut), and the rest.
fn fraction(s: &str) -> (u32, &str) {
    let Some(r) = s.strip_prefix(['.', ',']) else {
        return (0, s);
    };
    let n = r.bytes().take_while(u8::is_ascii_digit).count();
    if n == 0 {
        return (0, s);
    }
    let mut v: u32 = 0;
    for i in 0..6 {
        v = v * 10
            + r.as_bytes()
                .get(i)
                .filter(|_| i < n)
                .map_or(0, |b| u32::from(b - b'0'));
    }
    (v, &r[n..])
}

fn clock(h: u64, m: u32, s: u32, micro: u32) -> String {
    if micro == 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!(
            "{h:02}:{m:02}:{s:02}.{}",
            format!("{micro:06}").trim_end_matches('0')
        )
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (h, m, s, us) = self.hms_micro();
        write!(
            f,
            "{}{}",
            if self.0 < 0 { "-" } else { "" },
            clock(h, m, s, us)
        )
    }
}

// ---- DateTime -----------------------------------------------------------

impl DateTime {
    pub fn from_parts(date: Date, time: Time) -> Option<DateTime> {
        i64::from(date.0)
            .checked_mul(DAY_MICROS)?
            .checked_add(time.0)
            .map(DateTime)
    }
    pub fn date(self) -> Date {
        Date(self.0.div_euclid(DAY_MICROS) as i32)
    }
    pub fn time(self) -> Time {
        Time(self.0.rem_euclid(DAY_MICROS))
    }
    pub fn micros(self) -> i64 {
        self.0
    }
    pub fn add_micros(self, n: i64) -> Option<DateTime> {
        self.0.checked_add(n).map(DateTime)
    }
    pub fn add_seconds(self, n: i64) -> Option<DateTime> {
        self.0.checked_add(n.checked_mul(MICROS)?).map(DateTime)
    }
    pub fn add_days(self, n: i64) -> Option<DateTime> {
        self.0.checked_add(n.checked_mul(DAY_MICROS)?).map(DateTime)
    }
    /// `IncMonth`, keeping the time.
    pub fn add_months(self, n: i32) -> DateTime {
        DateTime::from_parts(self.date().add_months(n), self.time()).unwrap_or(self)
    }
    /// The CCL's `TDateTime`-style value (milliseconds).
    pub fn to_ccl(self) -> cal::DateTime {
        let (h, m, s, us) = self.time().hms_micro();
        cal::DateTime::new(
            self.date().to_ccl(),
            cal::Time {
                hour: h as u32,
                minute: m,
                second: s,
                millisecond: us / 1000,
            },
        )
    }
    pub fn from_ccl(d: cal::DateTime) -> DateTime {
        let t = (i64::from(d.time.hour) * 3600
            + i64::from(d.time.minute) * 60
            + i64::from(d.time.second))
            * MICROS
            + i64::from(d.time.millisecond) * 1000;
        DateTime::from_parts(Date::from_ccl(d.date), Time(t)).unwrap_or(DateTime(0))
    }
    /// `2026-10-23 13:45:30.25`, with a `T`, or a date alone (midnight); a
    /// zone on the text is dropped (the wall clock is kept).
    pub fn parse(text: &str) -> Result<DateTime, String> {
        let (wall, _) = split_zone(text.trim());
        let err = || bad(text, "date and time");
        let (date_part, time_part) = match wall.find([' ', 'T', 't']) {
            Some(i) => (&wall[..i], wall[i + 1..].trim()),
            None => (wall, ""),
        };
        let date = Date::parse(date_part).map_err(|_| err())?;
        let time = if time_part.is_empty() {
            Time(0)
        } else {
            Time::parse(time_part).map_err(|_| err())?
        };
        DateTime::from_parts(date, time).ok_or_else(err)
    }
}

impl fmt::Display for DateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.date(), self.time())
    }
}

// ---- Timestamp ----------------------------------------------------------

/// `2026-10-23 13:45+02:00` as the text before the zone and the offset in
/// minutes (`None`: the text has no zone).
fn split_zone(t: &str) -> (&str, Option<i16>) {
    let t = t.trim_end();
    if let Some(r) = t.strip_suffix(['Z', 'z']) {
        return (r.trim_end(), Some(0));
    }
    if let Some(r) = t.strip_suffix("UTC").or_else(|| t.strip_suffix("GMT")) {
        return (r.trim_end(), Some(0));
    }
    // The zone is a `+`/`-` after the time (a `-` in the date is not one,
    // and a date alone has no zone).
    let Some(time_at) = t.find([' ', 'T', 't']).map(|i| i + 1) else {
        return (t, None);
    };
    if let Some(i) = t[time_at..].rfind(['+', '-']).map(|i| i + time_at) {
        let z = &t[i + 1..];
        let sign: i32 = if t.as_bytes()[i] == b'-' { -1 } else { 1 };
        let parsed = digits(z, 1, 2).and_then(|(h, r)| {
            let r = r.strip_prefix(':').unwrap_or(r);
            if r.is_empty() {
                Some((h, 0))
            } else {
                digits(r, 2, 2)
                    .filter(|(_, rest)| rest.is_empty())
                    .map(|(m, _)| (h, m))
            }
        });
        if let Some((h, m)) = parsed.filter(|(h, m)| *h <= 15 && *m < 60) {
            return (t[..i].trim_end(), Some((sign * (h * 60 + m) as i32) as i16));
        }
    }
    (t, None)
}

impl Timestamp {
    pub fn new(micros: i64, offset: i16) -> Timestamp {
        Timestamp { micros, offset }
    }
    /// The same instant, shown in UTC.
    pub fn to_utc(self) -> Timestamp {
        Timestamp {
            micros: self.micros,
            offset: 0,
        }
    }
    /// The same instant, shown `minutes` east of UTC.
    pub fn to_offset(self, minutes: i16) -> Timestamp {
        Timestamp {
            micros: self.micros,
            offset: minutes,
        }
    }
    /// The same instant, shown by this computer's clock.
    pub fn to_local(self) -> Timestamp {
        let secs = self.micros.div_euclid(MICROS);
        Timestamp {
            micros: self.micros,
            offset: cal::local_offset_minutes(secs) as i16,
        }
    }
    /// The date and time as the clock of its offset shows them.
    pub fn wall(self) -> DateTime {
        DateTime(self.micros + i64::from(self.offset) * 60 * MICROS)
    }
    /// The date and time in UTC.
    pub fn utc(self) -> DateTime {
        DateTime(self.micros)
    }
    /// The moment `wall` is by the clock `offset` minutes east of UTC.
    pub fn from_wall(wall: DateTime, offset: i16) -> Timestamp {
        Timestamp {
            micros: wall.0 - i64::from(offset) * 60 * MICROS,
            offset,
        }
    }
    /// The moment `wall` is by this computer's clock.
    pub fn from_local(wall: DateTime) -> Timestamp {
        // The offset at that wall time (guessed from the instant it would
        // be in UTC, then corrected once for a change of rule).
        let guess = cal::local_offset_minutes(wall.0.div_euclid(MICROS)) as i16;
        let again =
            cal::local_offset_minutes((wall.0 - i64::from(guess) * 60 * MICROS).div_euclid(MICROS))
                as i16;
        Timestamp::from_wall(wall, again)
    }
    /// `2026-10-23 13:45:30+02:00`; no zone on the text means UTC.
    pub fn parse(text: &str) -> Result<Timestamp, String> {
        let t = text.trim();
        let (wall, zone) = split_zone(t);
        let dt = DateTime::parse(wall).map_err(|_| bad(text, "date, time and zone"))?;
        Ok(Timestamp::from_wall(dt, zone.unwrap_or(0)))
    }
    fn offset_text(self) -> String {
        let (sign, o) = if self.offset < 0 {
            ('-', -i32::from(self.offset))
        } else {
            ('+', i32::from(self.offset))
        };
        format!("{sign}{:02}:{:02}", o / 60, o % 60)
    }
}

impl PartialEq for Timestamp {
    fn eq(&self, other: &Timestamp) -> bool {
        self.micros == other.micros
    }
}
impl Eq for Timestamp {}
impl PartialOrd for Timestamp {
    fn partial_cmp(&self, other: &Timestamp) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Timestamp {
    fn cmp(&self, other: &Timestamp) -> std::cmp::Ordering {
        self.micros.cmp(&other.micros)
    }
}
impl std::hash::Hash for Timestamp {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.micros.hash(state);
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.wall(), self.offset_text())
    }
}

// ---- Guid ---------------------------------------------------------------

impl Guid {
    /// `a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11`, with or without hyphens or
    /// braces, in either case.
    pub fn parse(text: &str) -> Result<Guid, String> {
        let t = text.trim().trim_start_matches('{').trim_end_matches('}');
        let hex: String = t.chars().filter(|c| *c != '-').collect();
        let err = || bad(text, "GUID (32 hexadecimal digits)");
        if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(err());
        }
        // Hyphens, when there are any, are in their places.
        if t.contains('-')
            && !(t.len() == 36 && [8, 13, 18, 23].iter().all(|i| t.as_bytes()[*i] == b'-'))
        {
            return Err(err());
        }
        let mut b = [0u8; 16];
        for (i, byte) in b.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|_| err())?;
        }
        Ok(Guid(b))
    }
    pub fn from_bytes(b: &[u8]) -> Option<Guid> {
        <[u8; 16]>::try_from(b).ok().map(Guid)
    }
    /// `{A0EEBC99-9C0B-4EF8-BB6D-6BB9BD380A11}`, as Delphi writes it.
    pub fn to_delphi_string(self) -> String {
        format!("{{{}}}", self.to_string().to_ascii_uppercase())
    }
}

impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let h: String = self.0.iter().map(|b| format!("{b:02x}")).collect();
        write!(
            f,
            "{}-{}-{}-{}-{}",
            &h[0..8],
            &h[8..12],
            &h[12..16],
            &h[16..20],
            &h[20..32]
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip_and_do_calendar_arithmetic() {
        let d = Date::parse("2024-02-29").unwrap();
        assert_eq!(d.to_string(), "2024-02-29");
        assert_eq!(d.0, 19782);
        assert_eq!(d.weekday(), 4, "a Thursday");
        assert_eq!(Date::parse("1970-01-01").unwrap().0, 0);
        assert_eq!(Date::parse("1969-12-31").unwrap().0, -1);
        assert_eq!(Date::parse("0001-01-01").unwrap().to_string(), "0001-01-01");
        assert_eq!(
            Date::parse("2024-02-29 13:45:30").unwrap(),
            d,
            "a date and time: its date"
        );
        assert_eq!(Date::parse("2024/3/1").unwrap().to_string(), "2024-03-01");
        for bad in [
            "2023-02-29",
            "2024-13-01",
            "2024-00-10",
            "2024-1",
            "x",
            "",
            "2024-02-30",
        ] {
            assert!(Date::parse(bad).is_err(), "{bad}");
        }
        // Leap years and month ends.
        assert!(Date::parse("1900-02-29").is_err() && Date::parse("2000-02-29").is_ok());
        assert_eq!(
            Date::parse("2024-01-31").unwrap().add_months(1).to_string(),
            "2024-02-29"
        );
        assert_eq!(
            Date::parse("2023-01-31").unwrap().add_months(1).to_string(),
            "2023-02-28"
        );
        assert_eq!(
            Date::parse("2024-03-31")
                .unwrap()
                .add_months(-1)
                .to_string(),
            "2024-02-29"
        );
        assert_eq!(d.add_days(1).unwrap().to_string(), "2024-03-01");
        assert_eq!(Date::from_ccl(d.to_ccl()), d);
    }

    #[test]
    fn times_keep_microseconds_and_spans() {
        assert_eq!(Time::parse("13:45:30").unwrap().to_string(), "13:45:30");
        assert_eq!(Time::parse("13:45:30.5").unwrap().to_string(), "13:45:30.5");
        assert_eq!(
            Time::parse("13:45:30.123456789").unwrap().to_string(),
            "13:45:30.123456"
        );
        assert_eq!(Time::parse("00:00:00.000001").unwrap().0, 1);
        assert_eq!(Time::parse("13:45").unwrap().to_string(), "13:45:00");
        assert_eq!(
            Time::parse("838:59:59").unwrap().to_string(),
            "838:59:59",
            "MySQL's longest TIME"
        );
        assert_eq!(Time::parse("-12:30:00").unwrap().to_string(), "-12:30:00");
        assert!(
            Time::parse("12:60:00").is_err()
                && Time::parse("12:00:61").is_err()
                && Time::parse("abc").is_err()
                && Time::parse("12:00:00x").is_err()
        );
    }

    #[test]
    fn datetimes_split_and_add() {
        let t = DateTime::parse("2024-02-29 23:59:59.999999").unwrap();
        assert_eq!(t.to_string(), "2024-02-29 23:59:59.999999");
        assert_eq!(t.date().to_string(), "2024-02-29");
        assert_eq!(t.add_micros(1).unwrap().to_string(), "2024-03-01 00:00:00");
        assert_eq!(
            DateTime::parse("2024-02-29T08:00").unwrap().to_string(),
            "2024-02-29 08:00:00"
        );
        assert_eq!(
            DateTime::parse("2024-02-29").unwrap().to_string(),
            "2024-02-29 00:00:00"
        );
        // Before 1970 splits correctly (floor, not truncation).
        let before = DateTime::parse("1969-12-31 23:59:59").unwrap();
        assert_eq!(
            (before.date().to_string(), before.time().to_string()),
            ("1969-12-31".into(), "23:59:59".into())
        );
        assert_eq!(before.add_seconds(1).unwrap().0, 0);
        assert_eq!(
            DateTime::parse("2024-01-31 10:00")
                .unwrap()
                .add_months(1)
                .to_string(),
            "2024-02-29 10:00:00"
        );
        // A zone on the text is dropped: the wall clock stays.
        assert_eq!(
            DateTime::parse("2024-02-29 13:45:30+02:00")
                .unwrap()
                .to_string(),
            "2024-02-29 13:45:30"
        );
        let ccl = DateTime::parse("2024-02-29 13:45:30.256789")
            .unwrap()
            .to_ccl();
        assert_eq!(
            (ccl.time.hour, ccl.time.second, ccl.time.millisecond),
            (13, 30, 256)
        );
        assert_eq!(
            DateTime::from_ccl(ccl).to_string(),
            "2024-02-29 13:45:30.256"
        );
    }

    #[test]
    fn timestamps_keep_their_zone_and_convert() {
        let t = Timestamp::parse("2024-02-29 13:45:30.5+02:00").unwrap();
        assert_eq!(t.to_string(), "2024-02-29 13:45:30.5+02:00");
        assert_eq!(t.utc().to_string(), "2024-02-29 11:45:30.5");
        assert_eq!(t.to_utc().to_string(), "2024-02-29 11:45:30.5+00:00");
        assert_eq!(t.to_offset(-330).to_string(), "2024-02-29 06:15:30.5-05:30");
        // The same instant is equal whatever the zone.
        assert_eq!(t, t.to_utc());
        assert_eq!(t, Timestamp::parse("2024-02-29T11:45:30.5Z").unwrap());
        assert_eq!(t, Timestamp::parse("2024-02-29 13:45:30.5 +0200").unwrap());
        assert_eq!(t, Timestamp::parse("2024-02-29 13:45:30.5+02").unwrap());
        assert!(Timestamp::parse("2024-02-29 13:45:30.5-03:00").unwrap() > t);
        // No zone: UTC.
        assert_eq!(Timestamp::parse("2024-02-29 13:45:30").unwrap().offset, 0);
        // A zone's minus is not the date's.
        assert_eq!(
            Timestamp::parse("2024-02-29 00:30:00-01:30")
                .unwrap()
                .utc()
                .to_string(),
            "2024-02-29 02:00:00"
        );
        // Across midnight and a leap day.
        assert_eq!(
            Timestamp::parse("2024-02-28 23:30:00-01:00")
                .unwrap()
                .utc()
                .to_string(),
            "2024-02-29 00:30:00"
        );
        let local = Timestamp::from_wall(DateTime::parse("2024-03-01 00:30:00").unwrap(), 120);
        assert_eq!(local.utc().to_string(), "2024-02-29 22:30:00");
        assert_eq!(local.wall().to_string(), "2024-03-01 00:30:00");
        // This computer's clock: converting and back is the same instant.
        let l = t.to_local();
        assert_eq!(l, t);
        assert_eq!(Timestamp::from_wall(l.wall(), l.offset), t);
        assert!(
            Timestamp::parse("2024-02-29 13:45:30+25:00").is_err(),
            "no such zone"
        );
        // A date alone, whatever its day: no zone in it.
        assert_eq!(
            Timestamp::parse("2024-02-05").unwrap().to_string(),
            "2024-02-05 00:00:00+00:00"
        );
        assert_eq!(
            DateTime::parse("2024-02-05").unwrap().to_string(),
            "2024-02-05 00:00:00"
        );
    }

    #[test]
    fn guids_parse_in_every_spelling() {
        let g = Guid::parse("A0EEBC99-9C0B-4EF8-BB6D-6BB9BD380A11").unwrap();
        assert_eq!(g.to_string(), "a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11");
        assert_eq!(
            g.to_delphi_string(),
            "{A0EEBC99-9C0B-4EF8-BB6D-6BB9BD380A11}"
        );
        assert_eq!(
            Guid::parse("{a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11}").unwrap(),
            g
        );
        assert_eq!(Guid::parse("a0eebc999c0b4ef8bb6d6bb9bd380a11").unwrap(), g);
        assert_eq!(g.0[0], 0xa0);
        assert_eq!(Guid::from_bytes(&g.0), Some(g));
        assert!(Guid::from_bytes(&g.0[..15]).is_none());
        for bad in [
            "",
            "a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a1",
            "a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a1g",
            "a0eebc999c0b-4ef8-bb6d-6bb9bd380a11x",
            "a0ee-bc999c0b4ef8bb6d6bb9bd380a11",
        ] {
            assert!(Guid::parse(bad).is_err(), "{bad}");
        }
    }
}
