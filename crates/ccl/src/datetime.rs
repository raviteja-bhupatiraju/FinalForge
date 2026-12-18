//! Dates and times, as Delphi's `TDateTime` works with them (days since
//! 30 December 1899, the time as the fraction of a day): the civil
//! calendar (proleptic Gregorian), the local clock, `FormatDateTime`-style
//! formatting and parsing.  Used by the calendar and date/time pickers.

use std::fmt;

/// A calendar date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub year: i32,
    /// 1..=12.
    pub month: u32,
    /// 1..=31.
    pub day: u32,
}

/// A time of day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time {
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub millisecond: u32,
}

/// A date and a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct DateTime {
    pub date: Date,
    pub time: Time,
}

pub const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
pub const DAY_NAMES: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

pub fn is_leap_year(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(y) => 29,
        _ => 28,
    }
}

/// Days from 1970-01-01 (Howard Hinnant's `days_from_civil`).
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y as i64 - 1 } else { y as i64 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((if m <= 2 { y + 1 } else { y }) as i32, m, d)
}

/// `TDateTime` day 0 (1899-12-30) in days from 1970.
const DELPHI_EPOCH: i64 = -25_569;

impl Date {
    /// The date, `None` when there is no such day.
    pub fn new(year: i32, month: u32, day: u32) -> Option<Date> {
        ((1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month))
            .then_some(Date { year, month, day })
    }
    /// Days since 1970-01-01 (negative before).
    pub fn days(self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }
    pub fn from_days(days: i64) -> Date {
        let (year, month, day) = civil_from_days(days);
        Date { year, month, day }
    }
    /// 0 = Sunday .. 6 = Saturday.
    pub fn weekday(self) -> u32 {
        (self.days() + 4).rem_euclid(7) as u32
    }
    pub fn add_days(self, n: i64) -> Date {
        Date::from_days(self.days() + n)
    }
    /// `IncMonth`: the same day `n` months on (the month's last day when
    /// it is shorter).
    pub fn add_months(self, n: i32) -> Date {
        let total = self.year * 12 + self.month as i32 - 1 + n;
        let (year, month) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
        Date {
            year,
            month,
            day: self.day.min(days_in_month(year, month)),
        }
    }
    /// The day of the year, 1..=366.
    pub fn day_of_year(self) -> u32 {
        (self.days()
            - Date {
                year: self.year,
                month: 1,
                day: 1,
            }
            .days()) as u32
            + 1
    }
    /// The ISO 8601 week number.
    pub fn iso_week(self) -> u32 {
        let wd = (self.weekday() + 6) % 7; // Monday 0
        let thursday = self.add_days(3 - wd as i64);
        (thursday.day_of_year() - 1) / 7 + 1
    }
    /// Today, by the local clock.
    pub fn today() -> Date {
        DateTime::now().date
    }
}

impl Default for Date {
    fn default() -> Self {
        Date {
            year: 2000,
            month: 1,
            day: 1,
        }
    }
}

impl Time {
    pub fn new(hour: u32, minute: u32, second: u32) -> Option<Time> {
        (hour < 24 && minute < 60 && second < 60).then_some(Time {
            hour,
            minute,
            second,
            millisecond: 0,
        })
    }
    /// The fraction of the day.
    pub fn fraction(self) -> f64 {
        (self.hour as f64 * 3_600_000.0
            + self.minute as f64 * 60_000.0
            + self.second as f64 * 1000.0
            + self.millisecond as f64)
            / 86_400_000.0
    }
    pub fn from_fraction(f: f64) -> Time {
        if !f.is_finite() {
            return Time::default();
        }
        // Clamped, not wrapped: 23:59:59.9996 must not become midnight.
        let ms = ((f.rem_euclid(1.0) * 86_400_000.0).round() as u64).min(86_399_999);
        Time {
            hour: (ms / 3_600_000) as u32,
            minute: (ms / 60_000 % 60) as u32,
            second: (ms / 1000 % 60) as u32,
            millisecond: (ms % 1000) as u32,
        }
    }
}

impl DateTime {
    pub fn new(date: Date, time: Time) -> DateTime {
        DateTime { date, time }
    }
    /// As a Delphi `TDateTime` (days since 1899-12-30).  Before that day
    /// the time counts away from zero, as `ComposeDateTime` does it:
    /// 1899-12-29 06:00 is -1.25.
    pub fn to_delphi(self) -> f64 {
        let days = self.date.days() - DELPHI_EPOCH;
        let f = self.time.fraction();
        if days < 0 {
            days as f64 - f
        } else {
            days as f64 + f
        }
    }
    /// From a Delphi `TDateTime`: the whole part is the day and the
    /// fraction's size the time, also for negative values (`DecodeDate`
    /// truncates, `DecodeTime` takes `Abs(Frac)`).
    pub fn from_delphi(v: f64) -> DateTime {
        if !v.is_finite() {
            return DateTime::default();
        }
        let days = v.trunc();
        DateTime {
            date: Date::from_days(days as i64 + DELPHI_EPOCH),
            time: Time::from_fraction((v - days).abs()),
        }
    }
    /// From seconds since 1970 (UTC) and an offset in minutes.
    fn from_unix(secs: i64, millis: u32, offset_minutes: i64) -> DateTime {
        let s = secs + offset_minutes * 60;
        let days = s.div_euclid(86_400);
        let rem = s.rem_euclid(86_400);
        DateTime {
            date: Date::from_days(days),
            time: Time {
                hour: (rem / 3600) as u32,
                minute: (rem / 60 % 60) as u32,
                second: (rem % 60) as u32,
                millisecond: millis,
            },
        }
    }
    /// Now, by the local clock.
    pub fn now() -> DateTime {
        let since = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        DateTime::from_unix(
            since.as_secs() as i64,
            since.subsec_millis(),
            local_offset_minutes(since.as_secs() as i64),
        )
    }
}

/// The local time zone's offset from UTC at `unix_secs`, in minutes.
#[cfg(windows)]
pub(crate) fn local_offset_minutes(unix_secs: i64) -> i64 {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        ms: u16,
    }
    unsafe extern "system" {
        fn GetLocalTime(t: *mut SystemTime);
        fn GetSystemTime(t: *mut SystemTime);
        fn SystemTimeToTzSpecificLocalTime(
            tz: *const std::ffi::c_void,
            utc: *const SystemTime,
            local: *mut SystemTime,
        ) -> i32;
    }
    let mins = |t: &SystemTime| {
        days_from_civil(t.year as i32, t.month as u32, t.day as u32) * 1440
            + t.hour as i64 * 60
            + t.minute as i64
    };
    // The offset at that instant (with that year's daylight rule).
    let days = unix_secs.div_euclid(86_400);
    let (y, mo, d) = civil_from_days(days);
    if (1601..=30827).contains(&y) {
        let rem = unix_secs.rem_euclid(86_400);
        let u = SystemTime {
            year: y as u16,
            month: mo as u16,
            day_of_week: 0,
            day: d as u16,
            hour: (rem / 3600) as u16,
            minute: (rem / 60 % 60) as u16,
            second: (rem % 60) as u16,
            ms: 0,
        };
        let mut l = SystemTime::default();
        // SAFETY: both pointers are to live structs of the Win32 layout.
        if unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &u, &mut l) } != 0 {
            return mins(&l) - mins(&u);
        }
    }
    let (mut l, mut u) = (SystemTime::default(), SystemTime::default());
    unsafe {
        GetSystemTime(&mut u);
        GetLocalTime(&mut l);
    }
    mins(&l) - mins(&u)
}

#[cfg(unix)]
pub(crate) fn local_offset_minutes(unix_secs: i64) -> i64 {
    // `struct tm` up to `tm_gmtoff`, as glibc, musl and the BSDs lay it out.
    #[repr(C)]
    struct Tm {
        sec: i32,
        min: i32,
        hour: i32,
        mday: i32,
        mon: i32,
        year: i32,
        wday: i32,
        yday: i32,
        isdst: i32,
        gmtoff: std::ffi::c_long,
        zone: *const std::ffi::c_char,
    }
    unsafe extern "C" {
        fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
    }
    let mut tm: Tm = unsafe { std::mem::zeroed() };
    if unsafe { localtime_r(&unix_secs, &mut tm) }.is_null() {
        return 0;
    }
    tm.gmtoff as i64 / 60
}

#[cfg(not(any(windows, unix)))]
pub(crate) fn local_offset_minutes(unix_secs: i64) -> i64 {
    0
}

/// `FormatDateTime`: `yyyy` `yy` `mmmm` `mmm` `mm` `m` `dddd` `ddd` `dd`
/// `d` `hh` `h` `nn` `n` `ss` `s` `zzz` `am/pm` `ampm`; text in `'...'` or
/// `"..."` as it is.  (As in Delphi, `m`/`mm` right after `h`/`hh` is
/// minutes: any letter token in between makes it the month again, while
/// separators and quoted text do not.)
pub fn format(fmt: &str, dt: DateTime) -> String {
    let chars: Vec<char> = fmt.chars().collect();
    let lower_fmt = fmt.to_ascii_lowercase();
    let has_ampm = lower_fmt.contains("am/pm") || lower_fmt.contains("ampm");
    let mut out = String::new();
    let mut i = 0;
    let mut after_hour = false;
    let run = |i: usize, c: char| {
        chars[i..]
            .iter()
            .take_while(|x| x.eq_ignore_ascii_case(&c))
            .count()
    };
    let (d, t) = (dt.date, dt.time);
    let hour = if has_ampm {
        (t.hour + 11) % 12 + 1
    } else {
        t.hour
    };
    while i < chars.len() {
        let c = chars[i];
        let lower = c.to_ascii_lowercase();
        if c == '\'' || c == '"' {
            let end = chars[i + 1..]
                .iter()
                .position(|x| *x == c)
                .map_or(chars.len(), |p| i + 1 + p);
            out.extend(&chars[i + 1..end]);
            i = end + 1;
            continue;
        }
        let at = |w: &str| {
            chars[i..]
                .iter()
                .zip(w.chars())
                .filter(|(a, b)| a.eq_ignore_ascii_case(b))
                .count()
                == w.len()
        };
        if at("am/pm") {
            out.push_str(if t.hour < 12 { "am" } else { "pm" });
            after_hour = false;
            i += 5;
            continue;
        }
        if at("ampm") {
            out.push_str(if t.hour < 12 { "AM" } else { "PM" });
            after_hour = false;
            i += 4;
            continue;
        }
        match lower {
            'y' => {
                let n = run(i, 'y');
                out.push_str(&if n <= 2 {
                    format!("{:02}", d.year.rem_euclid(100))
                } else {
                    format!("{:04}", d.year)
                });
                after_hour = false;
                i += n;
            }
            'm' => {
                let n = run(i, 'm');
                if after_hour && n <= 2 {
                    out.push_str(&if n == 2 {
                        format!("{:02}", t.minute)
                    } else {
                        t.minute.to_string()
                    });
                } else {
                    out.push_str(&match n {
                        1 => d.month.to_string(),
                        2 => format!("{:02}", d.month),
                        3 => month_name(d.month, true),
                        _ => month_name(d.month, false),
                    });
                }
                after_hour = false;
                i += n;
            }
            'd' => {
                let n = run(i, 'd');
                out.push_str(&match n {
                    1 => d.day.to_string(),
                    2 => format!("{:02}", d.day),
                    3 => day_name(d.weekday(), true),
                    _ => day_name(d.weekday(), false),
                });
                after_hour = false;
                i += n;
            }
            'h' => {
                let n = run(i, 'h');
                out.push_str(&if n >= 2 {
                    format!("{hour:02}")
                } else {
                    hour.to_string()
                });
                after_hour = true;
                i += n;
            }
            'n' => {
                let n = run(i, 'n');
                out.push_str(&if n >= 2 {
                    format!("{:02}", t.minute)
                } else {
                    t.minute.to_string()
                });
                after_hour = false;
                i += n;
            }
            's' => {
                let n = run(i, 's');
                out.push_str(&if n >= 2 {
                    format!("{:02}", t.second)
                } else {
                    t.second.to_string()
                });
                after_hour = false;
                i += n;
            }
            'z' => {
                let n = run(i, 'z');
                out.push_str(&if n >= 3 {
                    format!("{:03}", t.millisecond)
                } else {
                    t.millisecond.to_string()
                });
                after_hour = false;
                i += n;
            }
            _ => {
                // Another letter is a token of its own (Delphi's `LastToken`).
                if c.is_ascii_alphabetic() {
                    after_hour = false;
                }
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// A month's name (1-based) for `mmm`/`mmmm`: English, or with feature
/// `i18n` the current `FormatSettings`'.
#[inline]
fn month_name(month: u32, short: bool) -> String {
    #[cfg(feature = "i18n")]
    {
        crate::i18n::format_settings()
            .month_name(month, short)
            .to_string()
    }
    #[cfg(not(feature = "i18n"))]
    {
        let n = MONTH_NAMES
            .get((month as usize).wrapping_sub(1))
            .copied()
            .unwrap_or("???");
        if short {
            n[..3].to_string()
        } else {
            n.to_string()
        }
    }
}

/// A weekday's name (0 Sunday) for `ddd`/`dddd`, like [`month_name`].
#[inline]
fn day_name(weekday: u32, short: bool) -> String {
    #[cfg(feature = "i18n")]
    {
        crate::i18n::format_settings()
            .day_name(weekday, short)
            .to_string()
    }
    #[cfg(not(feature = "i18n"))]
    {
        let n = DAY_NAMES.get(weekday as usize).copied().unwrap_or("???");
        if short {
            n[..3].to_string()
        } else {
            n.to_string()
        }
    }
}

/// A two-digit year in the 100 years that end 50 years after `today_year`
/// (the sliding window of Delphi's `TwoDigitYearCenturyWindow`): in 2026,
/// 76..99 are 1976-1999 and 00..75 are 2000-2075.
pub(crate) fn expand_two_digit_year(y: i64, today_year: i64) -> i64 {
    let pivot = today_year - 50;
    let mut full = pivot - pivot.rem_euclid(100) + y;
    if full < pivot {
        full += 100;
    }
    full
}

/// Parses `text` as `format` (a [`format`] pattern: `yy-mm-dd`,
/// `d mmmm yyyy`, `hh:nn ampm`...): numbers go to the fields in the
/// pattern's order, month names (full or short) are read for `mmm`/`mmmm`,
/// weekday names are ignored.  `None` when the text does not fit or is not
/// a day.  A missing time is midnight.
pub fn parse_with_format(text: &str, format: &str) -> Option<DateTime> {
    #[derive(PartialEq, Clone, Copy)]
    enum F {
        Year(usize),
        Month,
        MonthName,
        Day,
        Hour,
        Minute,
        Second,
        Millis,
    }
    let chars: Vec<char> = format.chars().collect();
    let lower = format.to_ascii_lowercase();
    let has_ampm = lower.contains("am/pm") || lower.contains("ampm");
    let mut fields = Vec::new();
    let mut i = 0;
    let mut after_hour = false;
    while i < chars.len() {
        let c = chars[i];
        let l = c.to_ascii_lowercase();
        if c == '\'' || c == '"' {
            i = chars[i + 1..]
                .iter()
                .position(|x| *x == c)
                .map_or(chars.len(), |p| i + 1 + p)
                + 1;
            continue;
        }
        let rest: String = chars[i..]
            .iter()
            .take(5)
            .collect::<String>()
            .to_ascii_lowercase();
        if rest.starts_with("am/pm") {
            i += 5;
            after_hour = false;
            continue;
        }
        if rest.starts_with("ampm") {
            i += 4;
            after_hour = false;
            continue;
        }
        let n = chars[i..]
            .iter()
            .take_while(|x| x.eq_ignore_ascii_case(&c))
            .count();
        match l {
            'y' => fields.push(F::Year(n)),
            'm' if after_hour && n <= 2 => fields.push(F::Minute),
            'm' if n >= 3 => fields.push(F::MonthName),
            'm' => fields.push(F::Month),
            'd' if n <= 2 => fields.push(F::Day),
            'h' => fields.push(F::Hour),
            'n' => fields.push(F::Minute),
            's' => fields.push(F::Second),
            'z' => fields.push(F::Millis),
            _ => {}
        }
        if l.is_ascii_alphabetic() {
            after_hour = l == 'h';
            i += n;
        } else {
            i += 1;
        }
    }
    // The text in runs of digits and of letters.
    let (mut nums, mut words) = (Vec::<i64>::new(), Vec::<String>::new());
    let mut cur = String::new();
    let mut digits = false;
    let text = text.trim();
    for ch in text.chars().chain(std::iter::once('\0')) {
        let (is_d, is_a) = (ch.is_ascii_digit(), ch.is_alphabetic());
        if !cur.is_empty() && !((digits && is_d) || (!digits && is_a)) {
            if digits {
                nums.push(cur.parse().ok()?);
            } else {
                words.push(std::mem::take(&mut cur));
            }
            cur.clear();
        }
        if is_d || is_a {
            if cur.is_empty() {
                digits = is_d;
            }
            cur.push(ch);
        }
    }
    let mut nums = nums.into_iter();
    let (mut y, mut m, mut d) = (None, None, None);
    let (mut h, mut mi, mut s, mut ms) = (0i64, 0i64, 0i64, 0i64);
    for f in &fields {
        match f {
            F::Year(n) => {
                let v = nums.next()?;
                y = Some(if *n <= 2 || v < 100 {
                    expand_two_digit_year(v, i64::from(Date::today().year))
                } else {
                    v
                });
            }
            F::Month => m = Some(nums.next()?),
            F::Day => d = Some(nums.next()?),
            F::Hour => h = nums.next()?,
            F::Minute => mi = nums.next()?,
            F::Second => s = nums.next()?,
            F::Millis => ms = nums.next()?,
            F::MonthName => {
                m = Some((1..=12).find(|&k| {
                    words.iter().any(|w| {
                        w.eq_ignore_ascii_case(&month_name(k, true))
                            || w.eq_ignore_ascii_case(&month_name(k, false))
                    })
                })? as i64);
            }
        }
    }
    if nums.next().is_some() {
        return None;
    }
    if has_ampm {
        let pm = words.iter().any(|w| w.eq_ignore_ascii_case("pm"));
        if (1..=12).contains(&h) {
            h = h % 12 + if pm { 12 } else { 0 };
        }
    }
    let date = Date::new(
        i32::try_from(y?).ok()?,
        u32::try_from(m?).ok()?,
        u32::try_from(d?).ok()?,
    )?;
    let mut time = Time::new(
        u32::try_from(h).ok()?,
        u32::try_from(mi).ok()?,
        u32::try_from(s).ok()?,
    )?;
    time.millisecond = u32::try_from(ms).ok()?.min(999);
    Some(DateTime { date, time })
}

/// Parses `yyyy-mm-dd`, `dd/mm/yyyy` or `mm/dd/yyyy` (by `day_first`),
/// with an optional ` hh:nn[:ss]`.
pub fn parse(text: &str, day_first: bool) -> Option<DateTime> {
    let text = text.trim();
    let (dpart, tpart) = match text.split_once([' ', 'T']) {
        Some((a, b)) => (a, Some(b.trim())),
        None if text.contains(':') => ("", Some(text)),
        None => (text, None),
    };
    let date = if dpart.is_empty() {
        Date::default()
    } else {
        let nums: Vec<i64> = dpart
            .split(['-', '/', '.'])
            .map(|p| p.trim().parse().ok())
            .collect::<Option<_>>()?;
        if nums.len() != 3 {
            return None;
        }
        let (y, m, d) = if nums[0] > 31 {
            (nums[0], nums[1], nums[2])
        } else if day_first {
            (nums[2], nums[1], nums[0])
        } else {
            (nums[2], nums[0], nums[1])
        };
        let y = if (0..100).contains(&y) {
            expand_two_digit_year(y, i64::from(Date::today().year))
        } else {
            y
        };
        Date::new(
            i32::try_from(y).ok()?,
            u32::try_from(m).ok()?,
            u32::try_from(d).ok()?,
        )?
    };
    let time = match tpart {
        Some(t) => {
            let lower = t.to_ascii_lowercase();
            let (pm, am) = (lower.ends_with("pm"), lower.ends_with("am"));
            let t = t.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == ' ');
            let n: Vec<u32> = t
                .split(':')
                .map(|p| p.trim().parse().ok())
                .collect::<Option<_>>()?;
            let h = match n.first().copied()? {
                12 if am => 0,
                h if pm && h < 12 => h + 12,
                h => h,
            };
            Time::new(
                h,
                n.get(1).copied().unwrap_or(0),
                n.get(2).copied().unwrap_or(0),
            )?
        }
        None => Time::default(),
    };
    Some(DateTime { date, time })
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl fmt::Display for DateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {:02}:{:02}:{:02}",
            self.date, self.time.hour, self.time.minute, self.time.second
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_digit_years_use_a_sliding_window() {
        // CTRLS-10
        assert_eq!(expand_two_digit_year(85, 2026), 1985);
        assert_eq!(expand_two_digit_year(26, 2026), 2026);
        assert_eq!(expand_two_digit_year(75, 2026), 2075);
        assert_eq!(expand_two_digit_year(76, 2026), 1976);
    }

    #[test]
    fn parse_with_format_round_trips() {
        // CTRLS-09
        let d = DateTime::new(Date::new(2026, 3, 7).unwrap(), Time::default());
        for f in [
            "yyyy-mm-dd",
            "dd.mm.yyyy",
            "mm/dd/yy",
            "yy-mm-dd",
            "d mmm yyyy",
            "d mmmm yyyy",
            "dddd, d mmmm yyyy",
        ] {
            assert_eq!(parse_with_format(&format(f, d), f), Some(d), "{f}");
        }
        assert_eq!(parse_with_format("nonsense", "yyyy-mm-dd"), None);
    }

    #[test]
    fn from_fraction_does_not_wrap() {
        // CTRLS-12
        assert_eq!(Time::from_fraction(0.999_999_999_99).hour, 23);
        assert_eq!(Time::from_fraction(f64::NAN), Time::default());
    }

    #[test]
    fn the_calendar_counts_right() {
        let d = Date::new(2026, 10, 21).unwrap();
        assert_eq!(d.weekday(), 3, "a Wednesday");
        assert_eq!(Date::from_days(d.days()), d);
        assert_eq!(
            Date::new(2024, 1, 31).unwrap().add_months(1),
            Date::new(2024, 2, 29).unwrap()
        );
        assert_eq!(Date::new(2021, 1, 3).unwrap().iso_week(), 53);
        assert!(Date::new(2023, 2, 29).is_none());
        // TDateTime: 2.5 is 1900-01-01 12:00.
        let dt = DateTime::from_delphi(2.5);
        assert_eq!(
            dt,
            DateTime::new(Date::new(1900, 1, 1).unwrap(), Time::new(12, 0, 0).unwrap())
        );
        assert_eq!(dt.to_delphi(), 2.5);
        // Before day 0 the fraction is still the time of day.
        let early = DateTime::new(
            Date::new(1899, 12, 29).unwrap(),
            Time::new(6, 0, 0).unwrap(),
        );
        assert_eq!(DateTime::from_delphi(-1.25), early);
        assert_eq!(early.to_delphi(), -1.25);
        assert_eq!(
            DateTime::from_delphi(-0.5).date,
            Date::new(1899, 12, 30).unwrap()
        );
        // A month that does not fit is no month, not a wrapped one.
        assert_eq!(parse("1/4294967297/2026", true), None);
    }

    #[test]
    fn formatting_follows_format_date_time() {
        let dt = DateTime::new(Date::new(2026, 3, 7).unwrap(), Time::new(14, 5, 9).unwrap());
        assert_eq!(format("yyyy-mm-dd hh:nn:ss", dt), "2026-03-07 14:05:09");
        assert_eq!(format("dddd, d mmmm yyyy", dt), "Saturday, 7 March 2026");
        assert_eq!(format("h:mm ampm", dt), "2:05 PM");
        assert_eq!(format("'Week' dd/mm", dt), "Week 07/03");
        assert_eq!(
            parse("07/03/2026 2:05 pm", true),
            Some(DateTime::new(dt.date, Time::new(14, 5, 0).unwrap()))
        );
        assert_eq!(parse("2026-03-07", false).map(|d| d.date), Some(dt.date));
    }

    #[test]
    fn m_after_an_hour_is_minutes_until_another_letter() {
        let dt = DateTime::new(Date::new(2026, 3, 7).unwrap(), Time::new(14, 5, 9).unwrap());
        assert_eq!(format("hh:nn d/m/yyyy", dt), "14:05 7/3/2026");
        assert_eq!(format("h d m", dt), "14 7 3");
        assert_eq!(format("h yy m", dt), "14 26 3");
        assert_eq!(format("h:m", dt), "14:5");
        assert_eq!(
            format("hh 'at' mm", dt),
            "14 at 05",
            "quoted text is no token"
        );
    }
}
