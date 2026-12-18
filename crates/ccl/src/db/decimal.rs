//! Exact decimals (feature `db-decimal`): FireDAC's `ftBCD`, `ftFMTBcd`
//! and `ftCurrency`.  A value is an integer mantissa and a scale
//! (`mantissa / 10^scale`), up to 38 digits, so `0.1 + 0.2` is `0.3` and a
//! `NUMERIC(38, 10)` column keeps every digit.  Small and dependency free:
//! the arithmetic a dataset needs (sums for aggregates, comparing for sorts
//! and filters, binding parameters, rounding), not a numerics library.

use std::cmp::Ordering;
use std::fmt;

/// Most digits a decimal holds (`i128` holds 38 nines).
pub const MAX_DIGITS: u32 = 38;
/// Most decimals.
pub const MAX_SCALE: u8 = 38;
/// A `Currency` keeps this many decimals.
pub const CURRENCY_SCALE: u8 = 4;

/// An exact decimal number.
#[derive(Clone, Copy, Debug)]
pub struct Decimal {
    mantissa: i128,
    scale: u8,
}

fn pow10(n: u32) -> Option<i128> {
    (n <= MAX_DIGITS).then(|| 10i128.pow(n))
}

/// `n / d` rounded half away from zero (`d` positive).
fn div_round(n: i128, d: i128) -> i128 {
    let (q, r) = (n / d, n % d);
    if r.unsigned_abs().saturating_mul(2) >= d.unsigned_abs() {
        q + n.signum()
    } else {
        q
    }
}

impl Decimal {
    pub const ZERO: Decimal = Decimal {
        mantissa: 0,
        scale: 0,
    };

    /// `mantissa / 10^scale`; `None` beyond 38 digits.
    pub fn from_parts(mantissa: i128, scale: u8) -> Option<Decimal> {
        (scale <= MAX_SCALE && mantissa.unsigned_abs() < 10u128.pow(MAX_DIGITS))
            .then_some(Decimal { mantissa, scale })
    }
    pub fn from_i64(v: i64) -> Decimal {
        Decimal {
            mantissa: v.into(),
            scale: 0,
        }
    }
    /// A whole number; `None` beyond 38 digits.
    pub fn from_i128(v: i128) -> Option<Decimal> {
        Decimal::from_parts(v, 0)
    }
    /// A float by its shortest text (`0.1f64` is `0.1`, not its binary
    /// expansion); `None` for NaN, infinity or more than 38 digits.
    pub fn from_f64(f: f64) -> Option<Decimal> {
        if !f.is_finite() {
            return None;
        }
        Decimal::parse(&format!("{f}")).ok()
    }

    /// Digits, with an optional sign, one point and an exponent
    /// (`-12.50`, `.5`, `1.5e3`); surrounding blanks are ignored.
    pub fn parse(text: &str) -> Result<Decimal, String> {
        let t = text.trim();
        let bad = || format!("'{text}' is not a number");
        let (neg, body) = match t.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, t.strip_prefix('+').unwrap_or(t)),
        };
        let (num, exp) = match body.find(['e', 'E']) {
            Some(i) => (&body[..i], body[i + 1..].parse::<i32>().map_err(|_| bad())?),
            None => (body, 0),
        };
        let (int, frac) = num.split_once('.').unwrap_or((num, ""));
        if (int.is_empty() && frac.is_empty())
            || !int.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit())
        {
            return Err(bad());
        }
        let digits: String = format!("{int}{frac}");
        let digits = digits.trim_start_matches('0');
        if digits.len() as u32 > MAX_DIGITS {
            return Err(format!("'{text}' has more than {MAX_DIGITS} digits"));
        }
        let mut mantissa: i128 = if digits.is_empty() {
            0
        } else {
            digits.parse().map_err(|_| bad())?
        };
        let mut scale = frac.len() as i64 - i64::from(exp);
        if scale < 0 {
            // An exponent beyond the point: zeros on the end.
            let p = pow10(u32::try_from(-scale).map_err(|_| bad())?)
                .ok_or_else(|| format!("'{text}' has more than {MAX_DIGITS} digits"))?;
            mantissa = mantissa
                .checked_mul(p)
                .filter(|m| m.unsigned_abs() < 10u128.pow(MAX_DIGITS))
                .ok_or_else(|| format!("'{text}' has more than {MAX_DIGITS} digits"))?;
            scale = 0;
        }
        if scale > i64::from(MAX_SCALE) {
            return Err(format!("'{text}' has more than {MAX_SCALE} decimals"));
        }
        Ok(Decimal {
            mantissa: if neg { -mantissa } else { mantissa },
            scale: scale as u8,
        })
    }

    pub fn mantissa(self) -> i128 {
        self.mantissa
    }
    /// Decimals.
    pub fn scale(self) -> u8 {
        self.scale
    }
    /// Digits of the value (at least `scale`, zero has one).
    pub fn precision(self) -> u32 {
        let d = self.mantissa.unsigned_abs().to_string().len() as u32;
        d.max(u32::from(self.scale)).max(1)
    }
    pub fn is_zero(self) -> bool {
        self.mantissa == 0
    }
    pub fn is_negative(self) -> bool {
        self.mantissa < 0
    }
    pub fn signum(self) -> i32 {
        self.mantissa.signum() as i32
    }
    pub fn abs(self) -> Decimal {
        Decimal {
            mantissa: self.mantissa.abs(),
            scale: self.scale,
        }
    }
    /// The nearest float.
    pub fn to_f64(self) -> f64 {
        self.to_string().parse().unwrap_or(f64::NAN)
    }
    /// The whole part rounded half away from zero; `None` when it does not
    /// fit.
    pub fn to_i64(self) -> Option<i64> {
        let whole = if self.scale == 0 {
            self.mantissa
        } else {
            div_round(self.mantissa, 10i128.pow(u32::from(self.scale)))
        };
        i64::try_from(whole).ok()
    }

    /// The same value with `scale` decimals: zeros added, or the extra
    /// digits rounded half away from zero (`None` when it no longer fits).
    pub fn rescale(self, scale: u8) -> Option<Decimal> {
        match scale.cmp(&self.scale) {
            Ordering::Equal => Some(self),
            Ordering::Greater => Decimal::from_parts(
                self.mantissa
                    .checked_mul(pow10(u32::from(scale - self.scale))?)?,
                scale,
            ),
            Ordering::Less => Some(Decimal {
                mantissa: div_round(self.mantissa, pow10(u32::from(self.scale - scale))?),
                scale,
            }),
        }
    }
    /// Rounded to `scale` decimals; fewer decimals than that stay.
    pub fn round(self, scale: u8) -> Decimal {
        if self.scale <= scale {
            self
        } else {
            self.rescale(scale).unwrap_or(self)
        }
    }
    /// The value as a `Currency` keeps it: rounded to four decimals, shown
    /// with two at least and no more than it needs after the second
    /// (`3.1` is `3.10`, `12.5000` is `12.50`, `12.3456` stays).
    pub fn to_currency(self) -> Decimal {
        let mut d = self.round(CURRENCY_SCALE);
        while d.scale > 2 && d.mantissa % 10 == 0 {
            d = Decimal {
                mantissa: d.mantissa / 10,
                scale: d.scale - 1,
            };
        }
        if d.scale < 2 {
            d = d.rescale(2).unwrap_or(d);
        }
        d
    }
    /// Trailing zeros of the fraction dropped (`1.500` is `1.5`, `100` stays).
    pub fn normalize(self) -> Decimal {
        let mut d = self;
        while d.scale > 0 && d.mantissa % 10 == 0 {
            d = Decimal {
                mantissa: d.mantissa / 10,
                scale: d.scale - 1,
            };
        }
        d
    }

    /// Trailing zeros of the fraction dropped, down to `min_scale` decimals
    /// (`4.250000` is `4.25` for 2, `2.000000` is `2.00`).
    pub fn trim_to(self, min_scale: u8) -> Decimal {
        let mut d = self;
        while d.scale > min_scale && d.mantissa % 10 == 0 {
            d = Decimal {
                mantissa: d.mantissa / 10,
                scale: d.scale - 1,
            };
        }
        d
    }

    pub fn checked_add(self, rhs: Decimal) -> Option<Decimal> {
        let s = self.scale.max(rhs.scale);
        let (a, b) = (self.rescale(s)?, rhs.rescale(s)?);
        Decimal::from_parts(a.mantissa.checked_add(b.mantissa)?, s)
    }
    pub fn checked_sub(self, rhs: Decimal) -> Option<Decimal> {
        self.checked_add(-rhs)
    }
    /// The product, with the decimals of both (rounded to 38 when more).
    pub fn checked_mul(self, rhs: Decimal) -> Option<Decimal> {
        let m = self.mantissa.checked_mul(rhs.mantissa)?;
        let s = u32::from(self.scale) + u32::from(rhs.scale);
        if s <= u32::from(MAX_SCALE) {
            Decimal::from_parts(m, s as u8)
        } else {
            Decimal::from_parts(div_round(m, pow10(s - u32::from(MAX_SCALE))?), MAX_SCALE)
        }
    }
    /// The quotient rounded to `scale` decimals; `None` for a zero divisor
    /// or an overflow.
    pub fn checked_div(self, rhs: Decimal, scale: u8) -> Option<Decimal> {
        if rhs.mantissa == 0 {
            return None;
        }
        // (a / 10^sa) / (b / 10^sb) at scale `scale`:
        // a * 10^(scale + sb) / (b * 10^sa).
        let up = u32::from(scale) + u32::from(rhs.scale);
        let (num, den) = if up >= u32::from(self.scale) {
            (
                self.mantissa
                    .checked_mul(pow10(up - u32::from(self.scale))?)?,
                rhs.mantissa,
            )
        } else {
            (
                self.mantissa,
                rhs.mantissa
                    .checked_mul(pow10(u32::from(self.scale) - up)?)?,
            )
        };
        let (num, den) = if den < 0 { (-num, -den) } else { (num, den) };
        Decimal::from_parts(div_round(num, den), scale)
    }
    /// The sum of `values`; `None` on an overflow.
    pub fn sum<I: IntoIterator<Item = Decimal>>(values: I) -> Option<Decimal> {
        values
            .into_iter()
            .try_fold(Decimal::ZERO, Decimal::checked_add)
    }

    /// `FormatFloat`-style: `0.00`, `#,##0.00`, `$#,##0.0#`, `0.###`
    /// (digits after the point, optional digits, a thousands separator,
    /// leading and trailing text), exactly, in the locale's `.` and `,`.
    pub fn format(self, pattern: &str) -> String {
        // Sections: `positive;negative` (the negative one formats the
        // absolute value and shows its own sign: `0.00;(0.00)`).
        if let Some((positive, rest)) = pattern.split_once(';') {
            let negative = rest.split(';').next().unwrap_or("");
            // A value that rounds to zero is not negative.
            let places = positive.split_once('.').map_or(0, |(_, f)| {
                f.chars().filter(|c| matches!(c, '0' | '#')).count()
            });
            return if self.is_negative()
                && !negative.is_empty()
                && !self.round(places as u8).is_zero()
            {
                self.abs().format(negative)
            } else {
                self.format(positive)
            };
        }
        let pat = pattern;
        let is_digit = |c: char| matches!(c, '0' | '#' | '.' | ',');
        let start = pat.find(is_digit).unwrap_or(0);
        let end = pat.rfind(is_digit).map_or(0, |i| i + 1);
        let (prefix, core, suffix) = (&pat[..start], &pat[start..end], &pat[end..]);
        let (int_pat, frac_pat) = core.split_once('.').unwrap_or((core, ""));
        let min_int = int_pat.chars().filter(|c| *c == '0').count();
        let grouped = int_pat.contains(',');
        let (min_frac, max_frac) = (
            frac_pat.chars().filter(|c| *c == '0').count(),
            frac_pat.chars().filter(|c| matches!(c, '0' | '#')).count(),
        );
        let percent = suffix.contains('%');
        let mut d = self;
        if percent {
            d = d.checked_mul(Decimal::from_i64(100)).unwrap_or(d);
        }
        let d = d.round(max_frac as u8);
        let text = d.abs().to_string();
        let (int, frac) = text.split_once('.').unwrap_or((&text, ""));
        let mut frac = frac.trim_end_matches('0').to_string();
        while frac.len() < min_frac {
            frac.push('0');
        }
        let mut int = int.trim_start_matches('0').to_string();
        while int.len() < min_int {
            int.insert(0, '0');
        }
        if grouped {
            let mut out = String::new();
            for (i, c) in int.chars().enumerate() {
                if i > 0 && (int.len() - i) % 3 == 0 {
                    out.push(',');
                }
                out.push(c);
            }
            int = out;
        }
        let mut s = int;
        if int_pat.is_empty() && s.is_empty() && frac.is_empty() {
            s.push('0');
        }
        if !frac.is_empty() {
            s.push('.');
            s.push_str(&frac);
        }
        let neg = d.is_negative() && !(s.chars().all(|c| matches!(c, '0' | '.' | ',')));
        format!("{}{prefix}{s}{suffix}", if neg { "-" } else { "" })
    }
}

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digits = self.mantissa.unsigned_abs().to_string();
        let sign = if self.mantissa < 0 { "-" } else { "" };
        let scale = usize::from(self.scale);
        if scale == 0 {
            return write!(f, "{sign}{digits}");
        }
        if digits.len() <= scale {
            write!(f, "{sign}0.{}{digits}", "0".repeat(scale - digits.len()))
        } else {
            let at = digits.len() - scale;
            write!(f, "{sign}{}.{}", &digits[..at], &digits[at..])
        }
    }
}

impl std::str::FromStr for Decimal {
    type Err = String;
    fn from_str(s: &str) -> Result<Decimal, String> {
        Decimal::parse(s)
    }
}

impl Ord for Decimal {
    fn cmp(&self, other: &Decimal) -> Ordering {
        // Align to the larger scale; a product beyond i128 is larger than
        // any mantissa at that scale.
        let (a, b, flip) = if self.scale >= other.scale {
            (self, other, false)
        } else {
            (other, self, true)
        };
        let ord = match pow10(u32::from(a.scale - b.scale)).and_then(|p| b.mantissa.checked_mul(p))
        {
            Some(bm) => a.mantissa.cmp(&bm),
            None if b.mantissa > 0 => Ordering::Less,
            None => Ordering::Greater,
        };
        if flip { ord.reverse() } else { ord }
    }
}
impl PartialOrd for Decimal {
    fn partial_cmp(&self, other: &Decimal) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
/// Numeric equality: `1.0` and `1.00` are the same value.
impl PartialEq for Decimal {
    fn eq(&self, other: &Decimal) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Decimal {}
impl std::hash::Hash for Decimal {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        let n = self.normalize();
        n.mantissa.hash(state);
        n.scale.hash(state);
    }
}

impl std::ops::Neg for Decimal {
    type Output = Decimal;
    fn neg(self) -> Decimal {
        Decimal {
            mantissa: -self.mantissa,
            scale: self.scale,
        }
    }
}

impl From<i64> for Decimal {
    fn from(v: i64) -> Decimal {
        Decimal::from_i64(v)
    }
}
impl From<i32> for Decimal {
    fn from(v: i32) -> Decimal {
        Decimal::from_i64(v.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    #[test]
    fn parsing_and_printing_are_exact() {
        for s in [
            "0",
            "-0.5",
            "12.50",
            "0.0001",
            "123456789012345678901234567890123456.78",
            "-99999999999999999999999999999999999999",
        ] {
            let v = d(s);
            let back = v.to_string();
            // `-0.5` prints as it was written; `-0` loses its sign.
            assert_eq!(back, s, "{s}");
        }
        assert_eq!(d(".5").to_string(), "0.5");
        assert_eq!(d("+7").to_string(), "7");
        assert_eq!(d(" 1.50 ").to_string(), "1.50");
        assert_eq!(d("1.5e3").to_string(), "1500");
        assert_eq!(d("15e-3").to_string(), "0.015");
        assert_eq!(d("-0.000").to_string(), "0.000");
        assert!(
            "".parse::<Decimal>().is_err()
                && "1.2.3".parse::<Decimal>().is_err()
                && "abc".parse::<Decimal>().is_err()
                && "1e".parse::<Decimal>().is_err()
        );
        assert!(
            "1234567890123456789012345678901234567890"
                .parse::<Decimal>()
                .is_err(),
            "40 digits"
        );
        assert!(
            format!("0.{}1", "0".repeat(38)).parse::<Decimal>().is_err(),
            "39 decimals"
        );
        assert_eq!(
            format!("0.{}1", "0".repeat(37))
                .parse::<Decimal>()
                .unwrap()
                .scale(),
            38,
            "38 decimals"
        );
    }

    #[test]
    fn arithmetic_is_exact() {
        // What f64 gets wrong.
        assert_eq!(d("0.1").checked_add(d("0.2")).unwrap().to_string(), "0.3");
        assert_ne!(0.1f64 + 0.2f64, 0.3f64);
        assert_eq!(d("1.10").checked_sub(d("0.1")).unwrap().to_string(), "1.00");
        assert_eq!(
            d("1.5").checked_mul(d("2.25")).unwrap().to_string(),
            "3.375"
        );
        assert_eq!(
            d("10").checked_div(d("3"), 4).unwrap().to_string(),
            "3.3333"
        );
        assert_eq!(d("2").checked_div(d("3"), 2).unwrap().to_string(), "0.67");
        assert_eq!(d("-2").checked_div(d("3"), 2).unwrap().to_string(), "-0.67");
        assert_eq!(d("1").checked_div(d("-4"), 2).unwrap().to_string(), "-0.25");
        assert!(d("1").checked_div(d("0"), 2).is_none());
        // 38 digits add without loss; one more overflows.
        let big = d("99999999999999999999999999999999999999");
        assert_eq!(
            big.checked_sub(d("1")).unwrap().to_string(),
            "99999999999999999999999999999999999998"
        );
        assert!(big.checked_add(d("1")).is_none());
        assert_eq!(
            Decimal::sum([d("0.1"), d("0.2"), d("0.3")])
                .unwrap()
                .to_string(),
            "0.6"
        );
    }

    #[test]
    fn comparing_ignores_the_scale() {
        assert_eq!(d("1.0"), d("1.00"));
        assert!(d("1.05") > d("1.0"));
        assert!(d("-1.05") < d("-1.0"));
        assert!(d("0.3") == d("0.1").checked_add(d("0.2")).unwrap());
        let tiny = format!("0.{}1", "0".repeat(37));
        assert!(d("99999999999999999999999999999999999999") > d(&tiny));
        assert!(d("-99999999999999999999999999999999999999") < d(&tiny));
        let mut v = [d("2.5"), d("-1"), d("10"), d("2.50"), d("0")];
        v.sort();
        assert_eq!(
            v.iter().map(|x| x.to_string()).collect::<Vec<_>>(),
            ["-1", "0", "2.5", "2.50", "10"]
        );
        use std::hash::{Hash, Hasher};
        let h = |x: Decimal| {
            let mut s = std::collections::hash_map::DefaultHasher::new();
            x.hash(&mut s);
            s.finish()
        };
        assert_eq!(h(d("1.0")), h(d("1.000")));
    }

    #[test]
    fn rounding_and_conversions() {
        assert_eq!(d("2.345").rescale(2).unwrap().to_string(), "2.35");
        assert_eq!(d("-2.345").rescale(2).unwrap().to_string(), "-2.35");
        assert_eq!(d("2.344").rescale(2).unwrap().to_string(), "2.34");
        assert_eq!(d("2.5").rescale(3).unwrap().to_string(), "2.500");
        assert_eq!(d("2.5").round(1).to_string(), "2.5");
        assert_eq!(d("12.3456").to_currency().to_string(), "12.3456");
        assert_eq!(d("12.34567").to_currency().to_string(), "12.3457");
        assert_eq!(d("12.5000").to_currency().to_string(), "12.50");
        assert_eq!(d("12").to_currency().to_string(), "12.00");
        assert_eq!(d("3.1").to_currency().to_string(), "3.10");
        assert_eq!(d("1.500").normalize().to_string(), "1.5");
        assert_eq!(d("4.250000").trim_to(2).to_string(), "4.25");
        assert_eq!(d("2.000000").trim_to(2).to_string(), "2.00");
        assert_eq!(d("2.000000").trim_to(0).to_string(), "2");
        assert_eq!(d("100").normalize().to_string(), "100");
        assert_eq!(d("2.5").to_i64(), Some(3));
        assert_eq!(d("-2.5").to_i64(), Some(-3));
        assert_eq!(d("99999999999999999999").to_i64(), None);
        assert_eq!(Decimal::from_f64(0.1).unwrap().to_string(), "0.1");
        assert_eq!(
            Decimal::from_f64(1234.5678).unwrap().to_string(),
            "1234.5678"
        );
        assert_eq!(
            Decimal::from_f64(1e21).unwrap().to_string(),
            "1000000000000000000000"
        );
        assert!(Decimal::from_f64(f64::NAN).is_none() && Decimal::from_f64(1e40).is_none());
        assert_eq!(d("0.1").to_f64(), 0.1);
        assert_eq!(d("3.14159").precision(), 6);
        assert_eq!(d("0.001").precision(), 3);
    }

    #[test]
    fn formatting_with_patterns() {
        assert_eq!(d("1234567.891").format("#,##0.00"), "1,234,567.89");
        assert_eq!(d("0.5").format("0.00"), "0.50");
        assert_eq!(d("0.5").format("#.##"), ".5");
        assert_eq!(d("-1234.5").format("#,##0.0"), "-1,234.5");
        assert_eq!(d("12.3").format("$#,##0.00"), "$12.30");
        assert_eq!(d("0.256").format("0.0%"), "25.6%");
        assert_eq!(d("7").format("000"), "007");
        assert_eq!(d("-0.001").format("0.00"), "0.00");
        assert_eq!(d("-1.5").format("0.00;(0.00)"), "(1.50)");
        assert_eq!(d("1.5").format("0.00;(0.00)"), "1.50");
        assert_eq!(d("-0.001").format("0.00;(0.00)"), "0.00");
        assert_eq!(d("2.5").format("0.###"), "2.5");
        // Exact where a float is not: 38 digits.
        assert_eq!(
            d("12345678901234567890.123456789").format("0.000000000"),
            "12345678901234567890.123456789"
        );
    }
}
