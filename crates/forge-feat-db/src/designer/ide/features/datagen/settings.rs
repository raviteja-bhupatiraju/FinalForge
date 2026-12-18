//! A generator's settings as one line of text, and back: `1..100 skewed` for numbers,
//! `new, active, closed` for a list, `a:70, b:30` for weights, `2015-01-01..2025-12-31` for dates.
//! The dialog shows [`describe`] in a cell and applies what the user typed with [`apply`].

use crate::dbdata::mock::{Dist, Gen, civil_from_days, days_from_civil};

pub fn describe(g: &Gen) -> String {
    let dist = |d: Dist| {
        if d == Dist::Uniform {
            String::new()
        } else {
            format!(" {}", d.caption())
        }
    };
    match g {
        Gen::Sequence { start, step } => format!("{start}, step {step}"),
        Gen::Int { min, max } => format!("{min}..{max}"),
        Gen::IntDist { min, max, dist: d } => format!("{min}..{max}{}", dist(*d)),
        Gen::Decimal { min, max, scale } => format!("{min}..{max}, {scale} decimals"),
        Gen::DecimalDist {
            min,
            max,
            scale,
            dist: d,
        } => format!("{min}..{max}, {scale} decimals{}", dist(*d)),
        Gen::Choice(v) => v.join(", "),
        Gen::Weighted(v) => v
            .iter()
            .map(|(a, w)| format!("{a}:{w}"))
            .collect::<Vec<_>>()
            .join(", "),
        Gen::Pattern(p) => p.clone(),
        Gen::Constant(c) => c.clone(),
        Gen::Sentence { words } => format!("{words} words"),
        Gen::Lorem {
            min_words,
            max_words,
        } => format!("{min_words}..{max_words} words"),
        Gen::Date { from, to } | Gen::DateTime { from, to } => {
            format!("{}..{}", day(*from), day(*to))
        }
        _ => String::new(),
    }
}

fn day(d: i64) -> String {
    let (y, m, dd) = civil_from_days(d);
    format!("{y:04}-{m:02}-{dd:02}")
}

fn parse_day(s: &str) -> Option<i64> {
    let mut p = s.trim().split('-');
    let (y, m, d) = (
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
        p.next()?.trim().get(..2).unwrap_or("").parse().ok()?,
    );
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| days_from_civil(y, m, d))
}

/// `lo..hi` at the start of `s`, and the rest of the text.
fn range(s: &str) -> Option<(f64, f64, &str)> {
    let (lo, rest) = s.split_once("..")?;
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+' || c == 'e'))
        .unwrap_or(rest.len());
    // `1..100.5`: the second dot belongs to the number; `..` never does.
    let hi = rest[..end].trim_end_matches('.');
    Some((lo.trim().parse().ok()?, hi.parse().ok()?, &rest[hi.len()..]))
}

fn dist_of(rest: &str) -> Option<Dist> {
    let w = rest.to_ascii_lowercase();
    Dist::ALL.iter().copied().find(|d| w.contains(d.caption()))
}

fn decimals(rest: &str) -> Option<u32> {
    let pos = rest.to_ascii_lowercase().find("decimal")?;
    rest[..pos]
        .rsplit(|c: char| !c.is_ascii_digit())
        .find(|t| !t.is_empty())?
        .parse()
        .ok()
}

/// Changes the settings of `g` as `text` says.
pub fn apply(g: &mut Gen, text: &str) -> Result<(), String> {
    let t = text.trim();
    match g {
        Gen::Sequence { start, step } => {
            let mut nums = t
                .split(|c: char| !(c.is_ascii_digit() || c == '-'))
                .filter(|x| !x.is_empty());
            *start = nums
                .next()
                .ok_or("a start number, such as 1")?
                .parse()
                .map_err(|_| "the start is not a number")?;
            if let Some(s) = nums.next() {
                *step = s.parse().map_err(|_| "the step is not a number")?;
            }
        }
        Gen::Int { .. } | Gen::IntDist { .. } => {
            let (lo, hi, rest) = range(t).ok_or(
                "two whole numbers such as 1..100, then maybe normal, skewed or exponential",
            )?;
            let (lo, hi) = (lo.round() as i64, hi.round() as i64);
            if lo > hi {
                return Err("the first number is above the second".into());
            }
            *g = match dist_of(rest) {
                Some(d) if d != Dist::Uniform => Gen::IntDist {
                    min: lo,
                    max: hi,
                    dist: d,
                },
                _ => Gen::Int { min: lo, max: hi },
            };
        }
        Gen::Decimal { scale, .. } | Gen::DecimalDist { scale, .. } => {
            let (lo, hi, rest) = range(t).ok_or("two numbers such as 1..1000, then maybe 2 decimals and normal, skewed or exponential")?;
            if lo > hi {
                return Err("the first number is above the second".into());
            }
            let scale = decimals(rest).unwrap_or(*scale);
            *g = match dist_of(rest) {
                Some(d) if d != Dist::Uniform => Gen::DecimalDist {
                    min: lo,
                    max: hi,
                    scale,
                    dist: d,
                },
                _ => Gen::Decimal {
                    min: lo,
                    max: hi,
                    scale,
                },
            };
        }
        Gen::Choice(v) => {
            let items: Vec<String> = t
                .split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect();
            if items.is_empty() {
                return Err("at least one value, separated by commas".into());
            }
            *v = items;
        }
        Gen::Weighted(v) => {
            let mut items = Vec::new();
            for part in t.split(',').map(str::trim).filter(|x| !x.is_empty()) {
                match part.rsplit_once(':') {
                    Some((a, w)) => items.push((
                        a.trim().to_string(),
                        w.trim()
                            .parse()
                            .map_err(|_| format!("{part}: the weight is not a whole number"))?,
                    )),
                    None => items.push((part.to_string(), 1)),
                }
            }
            if items.is_empty() {
                return Err("values with weights such as active:70, closed:30".into());
            }
            *v = items;
        }
        Gen::Pattern(p) => *p = t.to_string(),
        Gen::Constant(c) => *c = text.to_string(),
        Gen::Sentence { words } => {
            *words = t
                .split_whitespace()
                .next()
                .and_then(|w| w.parse().ok())
                .ok_or("the number of words")?
        }
        Gen::Lorem {
            min_words,
            max_words,
        } => {
            let (lo, hi, _) = range(t).ok_or("two numbers such as 8..40")?;
            (*min_words, *max_words) = (lo as usize, hi as usize);
        }
        Gen::Date { from, to } | Gen::DateTime { from, to } => {
            let (a, b) = t
                .split_once("..")
                .ok_or("two dates such as 2015-01-01..2025-12-31")?;
            let (a, b) = (
                parse_day(a).ok_or("the first date is not YYYY-MM-DD")?,
                parse_day(b).ok_or("the second date is not YYYY-MM-DD")?,
            );
            if a > b {
                return Err("the first date is after the second".into());
            }
            (*from, *to) = (a, b);
        }
        _ => {
            if !t.is_empty() {
                return Err(format!("\"{}\" has no settings", g.caption()));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generator_settings_text_round_trips_for_each_generator_kind() {
        let mut g = Gen::Int { min: 0, max: 10 };
        apply(&mut g, "5..50 skewed").unwrap();
        assert_eq!(
            g,
            Gen::IntDist {
                min: 5,
                max: 50,
                dist: Dist::Skewed
            }
        );
        assert_eq!(describe(&g), "5..50 skewed");
        apply(&mut g, "1..9").unwrap();
        assert_eq!(g, Gen::Int { min: 1, max: 9 });
        assert!(apply(&mut g, "9..1").is_err() && apply(&mut g, "nine").is_err());
        let mut d = Gen::Decimal {
            min: 0.0,
            max: 1.0,
            scale: 2,
        };
        apply(&mut d, "1.5..99.5, 3 decimals normal").unwrap();
        assert_eq!(
            d,
            Gen::DecimalDist {
                min: 1.5,
                max: 99.5,
                scale: 3,
                dist: Dist::Normal
            }
        );
        let mut w = Gen::Weighted(vec![]);
        apply(&mut w, "a:70, b:30, c").unwrap();
        assert_eq!(
            w,
            Gen::Weighted(vec![("a".into(), 70), ("b".into(), 30), ("c".into(), 1)])
        );
        assert_eq!(describe(&w), "a:70, b:30, c:1");
        let mut c = Gen::Choice(vec![]);
        apply(&mut c, "x, y ,z").unwrap();
        assert_eq!(c, Gen::Choice(vec!["x".into(), "y".into(), "z".into()]));
        let mut s = Gen::Sequence { start: 1, step: 1 };
        apply(&mut s, "100, step 5").unwrap();
        assert_eq!(
            s,
            Gen::Sequence {
                start: 100,
                step: 5
            }
        );
        let mut date = Gen::Date { from: 0, to: 1 };
        apply(&mut date, "2020-01-01..2020-12-31").unwrap();
        assert_eq!(describe(&date), "2020-01-01..2020-12-31");
        assert!(apply(&mut date, "2021-01-01..2020-01-01").is_err());
        let mut e = Gen::Email;
        assert!(apply(&mut e, "").is_ok() && apply(&mut e, "x").is_err());
        let mut l = Gen::Lorem {
            min_words: 1,
            max_words: 2,
        };
        apply(&mut l, "5..9 words").unwrap();
        assert_eq!(
            l,
            Gen::Lorem {
                min_words: 5,
                max_words: 9
            }
        );
    }
}
