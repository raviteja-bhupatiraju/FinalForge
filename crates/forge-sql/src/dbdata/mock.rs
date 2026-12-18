//! Mock data: rows for a table made from its definition.  Each column gets a generator
//! (guessed from its name and type, changeable), the numbers come from a seeded generator so
//! that the same seed gives the same rows, a column that must be unique is unique, a foreign
//! key column picks values of the parent table.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::import::{Mode, insert_sql};
use super::{CANCELLED, Db, Progress, Report, kind_of_decl, quote_name};
use crate::sqlrun::result::{Cell, ColKind};
use crate::sqltools::ddl::{ColumnDef, TableDef};
use crate::sqltools::dialect::Dialect;

/// A small, fast, seeded generator (xorshift64*): the same seed, the same numbers.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        // A zero state would stay zero.
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03 | 1)
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number in `lo..=hi`.
    pub fn range(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        let span = (hi as i128 - lo as i128 + 1) as u128;
        (lo as i128 + (self.next_u64() as u128 % span) as i128) as i64
    }

    /// A number in `0..1`.
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.range(0, items.len() as i64 - 1) as usize]
    }
}

/// How numbers spread over their range.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dist {
    /// Every value as likely as any other.
    #[default]
    Uniform,
    /// A bell around the middle (ages, heights).
    Normal,
    /// Many small values and a few big ones (prices, quantities, parents with many children).
    Skewed,
    /// Falling away fast from the low end (waiting times).
    Exponential,
}

impl Dist {
    pub const ALL: [Dist; 4] = [Dist::Uniform, Dist::Normal, Dist::Skewed, Dist::Exponential];

    pub fn caption(self) -> &'static str {
        match self {
            Dist::Uniform => "uniform",
            Dist::Normal => "normal",
            Dist::Skewed => "skewed",
            Dist::Exponential => "exponential",
        }
    }
}

impl Rng {
    /// A number in `lo..=hi` spread as `dist` says.
    pub fn draw(&mut self, lo: f64, hi: f64, dist: Dist) -> f64 {
        if hi <= lo {
            return lo;
        }
        let u = match dist {
            Dist::Uniform => self.unit(),
            Dist::Normal => {
                // Box-Muller; six standard deviations across the range.
                let (a, b) = (self.unit().max(1e-12), self.unit());
                let z = (-2.0 * a.ln()).sqrt() * (2.0 * std::f64::consts::PI * b).cos();
                (0.5 + z / 6.0).clamp(0.0, 1.0)
            }
            Dist::Skewed => self.unit().powi(3),
            Dist::Exponential => (-(1.0 - self.unit()).max(1e-12).ln() / 5.0).min(1.0),
        };
        lo + u * (hi - lo)
    }

    /// An index below `len` spread as `dist` says (`Skewed`: the first ones are the popular ones).
    pub fn index(&mut self, len: usize, dist: Dist) -> usize {
        if len <= 1 {
            return 0;
        }
        ((self.draw(0.0, len as f64, dist)) as usize).min(len - 1)
    }
}

const FIRST: [&str; 32] = [
    "Ada",
    "Alan",
    "Grace",
    "Linus",
    "Margaret",
    "Dennis",
    "Barbara",
    "Ken",
    "Radia",
    "Edsger",
    "Frances",
    "Donald",
    "Hedy",
    "Tim",
    "Katherine",
    "Guido",
    "Sophie",
    "Brian",
    "Anita",
    "Niklaus",
    "Shafi",
    "Leslie",
    "Joan",
    "Vint",
    "Mary",
    "Bjarne",
    "Lynn",
    "Rob",
    "Carol",
    "Larry",
    "Maria",
    "Ivan",
];
const LAST: [&str; 32] = [
    "Lovelace",
    "Turing",
    "Hopper",
    "Torvalds",
    "Hamilton",
    "Ritchie",
    "Liskov",
    "Thompson",
    "Perlman",
    "Dijkstra",
    "Allen",
    "Knuth",
    "Lamarr",
    "Berners-Lee",
    "Johnson",
    "van Rossum",
    "Wilson",
    "Kernighan",
    "Borg",
    "Wirth",
    "Goldwasser",
    "Lamport",
    "Clarke",
    "Cerf",
    "Kenneth",
    "Stroustrup",
    "Conway",
    "Pike",
    "Shaw",
    "Wall",
    "Gonzalez",
    "Sutherland",
];
const CITIES: [&str; 20] = [
    "Lafayette",
    "Austin",
    "Berlin",
    "Oslo",
    "Kyoto",
    "Lima",
    "Cairo",
    "Dublin",
    "Lyon",
    "Porto",
    "Quebec",
    "Perth",
    "Turin",
    "Hanoi",
    "Malmo",
    "Seville",
    "Tallinn",
    "Bergen",
    "Graz",
    "Split",
];
const COUNTRIES: [&str; 16] = [
    "USA",
    "Germany",
    "Norway",
    "Japan",
    "Peru",
    "Egypt",
    "Ireland",
    "France",
    "Portugal",
    "Canada",
    "Australia",
    "Italy",
    "Vietnam",
    "Sweden",
    "Spain",
    "Estonia",
];
const COMPANY_A: [&str; 12] = [
    "Acme", "Globex", "Initech", "Umbra", "Vertex", "Nimbus", "Orbit", "Lumen", "Quanta", "Helix",
    "Pioneer", "Summit",
];
const COMPANY_B: [&str; 8] = [
    "Corp",
    "Labs",
    "Systems",
    "Industries",
    "Works",
    "Group",
    "Partners",
    "Software",
];
const STREETS: [&str; 10] = [
    "Main", "Oak", "Maple", "Cedar", "Elm", "Pine", "River", "Hill", "Lake", "Park",
];
const TAGS: [&str; 12] = [
    "new", "sale", "popular", "eco", "limited", "gift", "premium", "basic", "pro", "beta",
    "legacy", "featured",
];
const TLDS: [&str; 5] = ["com", "org", "net", "io", "dev"];
const WORDS: [&str; 40] = [
    "lorem",
    "ipsum",
    "dolor",
    "sit",
    "amet",
    "consectetur",
    "adipiscing",
    "elit",
    "sed",
    "do",
    "eiusmod",
    "tempor",
    "incididunt",
    "ut",
    "labore",
    "et",
    "dolore",
    "magna",
    "aliqua",
    "enim",
    "ad",
    "minim",
    "veniam",
    "quis",
    "nostrud",
    "exercitation",
    "ullamco",
    "laboris",
    "nisi",
    "aliquip",
    "ex",
    "ea",
    "commodo",
    "consequat",
    "duis",
    "aute",
    "irure",
    "in",
    "voluptate",
    "velit",
];

/// How the values of a column are made.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Gen {
    /// The column is left out (the database fills it: identity, default).
    Skip,
    Sequence {
        start: i64,
        step: i64,
    },
    Int {
        min: i64,
        max: i64,
    },
    Decimal {
        min: f64,
        max: f64,
        scale: u32,
    },
    Bool,
    Choice(Vec<String>),
    /// `#` a digit, `?` a lower case letter, `A` an upper case letter, `*` a letter or digit.
    Pattern(String),
    FirstName,
    LastName,
    FullName,
    Email,
    Phone,
    City,
    Country,
    Company,
    Street,
    Sentence {
        words: usize,
    },
    /// Days since 1970-01-01.
    Date {
        from: i64,
        to: i64,
    },
    DateTime {
        from: i64,
        to: i64,
    },
    Uuid,
    Constant(String),
    /// A value of the parent table's key (the values listed; used by the single-table dialog).
    #[serde(skip)]
    Foreign(Vec<Cell>),
    Null,
    /// Whole numbers spread as `dist` says.
    IntDist {
        min: i64,
        max: i64,
        dist: Dist,
    },
    DecimalDist {
        min: f64,
        max: f64,
        scale: u32,
        dist: Dist,
    },
    /// One of a list, the entries as often as their weights say.
    Weighted(Vec<(String, u32)>),
    /// Latin-looking text of `min_words` to `max_words` words, in sentences.
    Lorem {
        min_words: usize,
        max_words: usize,
    },
    /// A small JSON document.
    Json,
    Username,
    Url,
    Ipv4,
    /// Part of the foreign key number `fk` of the table (the parent's row is picked for the whole key).
    Parent {
        fk: usize,
    },
}

impl Gen {
    pub fn caption(&self) -> &'static str {
        match self {
            Gen::Skip => "(left to the database)",
            Gen::Sequence { .. } => "sequence",
            Gen::Int { .. } => "whole number",
            Gen::Decimal { .. } => "decimal number",
            Gen::Bool => "yes / no",
            Gen::Choice(_) => "one of a list",
            Gen::Pattern(_) => "pattern",
            Gen::FirstName => "first name",
            Gen::LastName => "last name",
            Gen::FullName => "full name",
            Gen::Email => "e-mail address",
            Gen::Phone => "phone number",
            Gen::City => "city",
            Gen::Country => "country",
            Gen::Company => "company",
            Gen::Street => "street address",
            Gen::Sentence { .. } => "text",
            Gen::Date { .. } => "date",
            Gen::DateTime { .. } => "date and time",
            Gen::Uuid => "UUID",
            Gen::Constant(_) => "constant",
            Gen::Foreign(_) => "value of the parent table",
            Gen::Null => "NULL",
            Gen::IntDist { .. } => "whole number (distribution)",
            Gen::DecimalDist { .. } => "decimal number (distribution)",
            Gen::Weighted(_) => "one of a list (weighted)",
            Gen::Lorem { .. } => "paragraph of text",
            Gen::Json => "JSON document",
            Gen::Username => "user name",
            Gen::Url => "web address",
            Gen::Ipv4 => "IP address",
            Gen::Parent { .. } => "row of the parent table",
        }
    }
}

/// How one column is filled.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColumnPlan {
    pub name: String,
    pub how: Gen,
    /// The share of rows that get `NULL` (0 to 1).
    pub null_rate: f64,
    /// No value twice.
    pub unique: bool,
    /// The longest text the column holds.
    pub max_len: Option<usize>,
}

/// Days since 1970-01-01 of a calendar date.
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The calendar date `YYYY-MM-DD` of a day number.
pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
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

/// The values of `enum('a','b')`.
pub fn enum_values(decl: &str) -> Vec<String> {
    let Some(open) = decl.find('(') else {
        return Vec::new();
    };
    let close = decl.rfind(')').filter(|c| *c > open).unwrap_or(decl.len());
    let inner = &decl[open + 1..close];
    inner
        .split(',')
        .map(|v| v.trim().trim_matches('\'').to_string())
        .filter(|v| !v.is_empty())
        .collect()
}

fn length_of(decl: &str) -> Option<usize> {
    let open = decl.find('(')?;
    let close = open + decl[open..].find(')')?;
    decl[open + 1..close].split(',').next()?.trim().parse().ok()
}

fn is_int_type(decl: &str) -> bool {
    let d = decl.to_ascii_lowercase();
    d.contains("int") && !d.contains("point") || d.contains("serial")
}

/// The plan for every column of `def`: guessed from the names and types.  `parents` gives the
/// values of the parent table for a column that is a foreign key (by column name).
pub fn infer_plans(def: &TableDef, parents: &[(String, Vec<Cell>)]) -> Vec<ColumnPlan> {
    infer_plans_with(def, parents, false)
}

/// [`infer_plans`], and with `rich` the guesses that make test data read like real data:
/// distributions for numbers, weighted statuses, paragraphs for notes, JSON for JSON columns,
/// usernames, addresses, ranges that suit birth dates and ratings, and a few NULLs in optional
/// columns.
pub fn infer_plans_with(
    def: &TableDef,
    parents: &[(String, Vec<Cell>)],
    rich: bool,
) -> Vec<ColumnPlan> {
    let unique_cols: Vec<&str> = def
        .indexes
        .iter()
        .filter(|i| i.unique && i.columns.len() == 1)
        .map(|i| i.columns[0].as_str())
        .collect();
    def.columns
        .iter()
        .map(|c| {
            let in_pk = def
                .primary_key
                .iter()
                .any(|k| k.eq_ignore_ascii_case(&c.name));
            let single_pk = in_pk && def.primary_key.len() == 1;
            let unique = single_pk || unique_cols.iter().any(|u| u.eq_ignore_ascii_case(&c.name));
            let fk = parents
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(&c.name));
            let how = if let Some((_, values)) = fk.filter(|(_, v)| !v.is_empty()) {
                Gen::Foreign(values.clone())
            } else if c.auto_increment {
                Gen::Skip
            } else if rich {
                guess_rich(c, single_pk).unwrap_or_else(|| guess_gen(c, single_pk))
            } else {
                guess_gen(c, single_pk)
            };
            // Nulls are the user's choice: none by default, so that the rows repeat and read well.
            let foreign = gen_kind_foreign(&c.name, parents);
            let null_rate =
                if rich && c.nullable && !in_pk && !unique && !foreign && !matches!(how, Gen::Skip)
                {
                    suggest_null_rate(&c.name)
                } else {
                    0.0
                };
            ColumnPlan {
                name: c.name.clone(),
                how,
                null_rate,
                unique: unique && !foreign,
                max_len: length_of(&c.data_type),
            }
        })
        .collect()
}

/// How often an optional column is left empty in real data, by what it holds.
pub fn suggest_null_rate(name: &str) -> f64 {
    let n = name.to_ascii_lowercase();
    let has = |w: &str| n.contains(w);
    if has("middle")
        || has("fax")
        || has("note")
        || has("comment")
        || has("remark")
        || has("deleted")
        || has("closed")
        || has("cancel")
        || has("fax")
        || has("suffix")
        || has("address2")
        || has("line2")
    {
        0.3
    } else if has("phone")
        || has("mobile")
        || has("website")
        || has("url")
        || has("description")
        || has("bio")
        || has("birth")
        || has("end_")
        || has("_end")
        || has("expire")
    {
        0.15
    } else {
        0.05
    }
}

fn guess_rich(c: &ColumnDef, single_pk: bool) -> Option<Gen> {
    let n = c.name.to_ascii_lowercase();
    let ty = c.data_type.to_ascii_lowercase();
    let kind = kind_of_decl(&c.data_type);
    let has = |w: &str| n.contains(w);
    let len = length_of(&ty);
    let (day0, day1) = (days_from_civil(2015, 1, 1), days_from_civil(2025, 12, 31));
    if single_pk && (ty.contains("uuid") || kind == ColKind::Text || is_int_type(&ty)) {
        return None;
    }
    if ty.contains("json") {
        return Some(Gen::Json);
    }
    if kind == ColKind::Bool || ty.contains("bool") {
        return None;
    }
    if ty.contains("timestamp")
        || ty.contains("datetime")
        || ty == "date"
        || ty.starts_with("date ")
    {
        let (lo, hi) = if has("birth") || has("dob") {
            (days_from_civil(1950, 1, 1), days_from_civil(2005, 12, 31))
        } else if has("expire") || has("expiry") || has("due") || has("valid_to") || has("until") {
            (days_from_civil(2026, 1, 1), days_from_civil(2030, 12, 31))
        } else {
            (day0, day1)
        };
        let date_only = ty == "date" || ty.starts_with("date ");
        return Some(if date_only {
            Gen::Date { from: lo, to: hi }
        } else {
            Gen::DateTime { from: lo, to: hi }
        });
    }
    if kind == ColKind::Text || ty.contains("char") || ty.contains("text") || ty.contains("clob") {
        let short = len.is_some_and(|l| l < 30);
        return if has("username")
            || has("user_name")
            || has("login")
            || has("handle")
            || has("nickname")
        {
            Some(Gen::Username)
        } else if has("ip_addr") || n == "ip" || has("ipv4") {
            Some(Gen::Ipv4)
        } else if has("url") || has("website") || has("homepage") || has("link") {
            Some(Gen::Url)
        } else if has("gender") || n == "sex" {
            Some(Gen::Choice(vec![
                "female".into(),
                "male".into(),
                "non-binary".into(),
            ]))
        } else if has("currency") {
            Some(Gen::Weighted(vec![
                ("USD".into(), 60),
                ("EUR".into(), 25),
                ("GBP".into(), 10),
                ("JPY".into(), 5),
            ]))
        } else if has("lang") {
            Some(Gen::Weighted(vec![
                ("en".into(), 60),
                ("de".into(), 15),
                ("fr".into(), 10),
                ("es".into(), 10),
                ("ja".into(), 5),
            ]))
        } else if has("colour") || has("color") {
            Some(Gen::Choice(
                ["red", "green", "blue", "black", "white", "yellow", "orange"]
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
            ))
        } else if has("priority") {
            Some(Gen::Weighted(vec![
                ("low".into(), 30),
                ("medium".into(), 50),
                ("high".into(), 15),
                ("urgent".into(), 5),
            ]))
        } else if has("role") {
            Some(Gen::Weighted(vec![
                ("user".into(), 80),
                ("editor".into(), 12),
                ("admin".into(), 8),
            ]))
        } else if has("status") || (has("state") && !has("estate")) {
            Some(Gen::Weighted(vec![
                ("active".into(), 70),
                ("new".into(), 15),
                ("suspended".into(), 5),
                ("closed".into(), 10),
            ]))
        } else if has("category") || has("kind") || n == "type" || n.ends_with("_type") {
            Some(Gen::Choice(vec![
                "standard".into(),
                "premium".into(),
                "basic".into(),
                "custom".into(),
            ]))
        } else if has("tag") {
            Some(Gen::Choice(TAGS.iter().map(|s| s.to_string()).collect()))
        } else if has("sku")
            || n == "code"
            || n.ends_with("_code")
            || has("reference")
            || n == "ref"
        {
            Some(Gen::Pattern("AAA-####".into()))
        } else if has("token") || has("hash") || has("password") || has("secret") {
            Some(Gen::Pattern("********************************".into()))
        } else if has("slug") {
            Some(Gen::Pattern("????-????-###".into()))
        } else if !short
            && (has("description")
                || has("notes")
                || n == "note"
                || has("comment")
                || has("bio")
                || has("body")
                || has("content")
                || has("summary")
                || has("message")
                || has("remark")
                || n == "text"
                || n == "details")
            && len.is_none_or(|l| l >= 60)
        {
            Some(Gen::Lorem {
                min_words: 8,
                max_words: 40,
            })
        } else {
            None
        };
    }
    if is_int_type(&ty) {
        return if n == "age" || has("_age") {
            Some(Gen::IntDist {
                min: 18,
                max: 90,
                dist: Dist::Normal,
            })
        } else if has("qty") || has("quantity") || has("count") || has("units") {
            Some(Gen::IntDist {
                min: 1,
                max: 100,
                dist: Dist::Skewed,
            })
        } else if has("rating") || has("score") || has("stars") {
            Some(Gen::IntDist {
                min: 1,
                max: 5,
                dist: Dist::Normal,
            })
        } else if has("percent") || has("pct") {
            Some(Gen::IntDist {
                min: 0,
                max: 100,
                dist: Dist::Normal,
            })
        } else if has("year") {
            Some(Gen::IntDist {
                min: 1990,
                max: 2025,
                dist: Dist::Normal,
            })
        } else if has("duration")
            || has("seconds")
            || has("minutes")
            || has("views")
            || has("visits")
        {
            Some(Gen::IntDist {
                min: 0,
                max: 10_000,
                dist: Dist::Exponential,
            })
        } else {
            None
        };
    }
    if kind == ColKind::Number
        || ty.contains("numeric")
        || ty.contains("decimal")
        || ty.contains("double")
        || ty.contains("float")
        || ty.contains("real")
    {
        let scale: u32 = ty
            .split(',')
            .nth(1)
            .and_then(|s| s.trim().trim_end_matches(')').parse().ok())
            .unwrap_or(2);
        return if has("lat") && !has("plat") && !has("late") {
            Some(Gen::DecimalDist {
                min: -90.0,
                max: 90.0,
                scale: scale.max(4),
                dist: Dist::Uniform,
            })
        } else if has("lon") || has("lng") {
            Some(Gen::DecimalDist {
                min: -180.0,
                max: 180.0,
                scale: scale.max(4),
                dist: Dist::Uniform,
            })
        } else if has("salary") || has("income") {
            Some(Gen::DecimalDist {
                min: 30_000.0,
                max: 160_000.0,
                scale,
                dist: Dist::Normal,
            })
        } else if has("price")
            || has("amount")
            || has("total")
            || has("cost")
            || has("balance")
            || has("revenue")
            || has("fee")
        {
            Some(Gen::DecimalDist {
                min: 1.0,
                max: 1000.0,
                scale,
                dist: Dist::Skewed,
            })
        } else if has("rate") || has("percent") || has("pct") || has("discount") {
            Some(Gen::DecimalDist {
                min: 0.0,
                max: 100.0,
                scale,
                dist: Dist::Normal,
            })
        } else {
            None
        };
    }
    None
}

fn gen_kind_foreign(name: &str, parents: &[(String, Vec<Cell>)]) -> bool {
    parents
        .iter()
        .any(|(n, v)| n.eq_ignore_ascii_case(name) && !v.is_empty())
}

fn guess_gen(c: &ColumnDef, single_pk: bool) -> Gen {
    let n = c.name.to_ascii_lowercase();
    let ty = c.data_type.to_ascii_lowercase();
    // MySQL's ENUM('a','b') and SET.
    if (ty.starts_with("enum(") || ty.starts_with("set(")) && !c.data_type.contains("''''") {
        let values = enum_values(&c.data_type);
        if !values.is_empty() {
            return Gen::Choice(values);
        }
    }
    let kind = kind_of_decl(&c.data_type);
    let has = |w: &str| n.contains(w);
    if ty.contains("uuid")
        || (single_pk && kind == ColKind::Text && length_of(&ty).is_none_or(|l| l >= 36))
    {
        return Gen::Uuid;
    }
    if single_pk && is_int_type(&ty) {
        return Gen::Sequence { start: 1, step: 1 };
    }
    if kind == ColKind::Bool || ty.contains("bool") {
        return Gen::Bool;
    }
    if ty.contains("timestamp") || ty.contains("datetime") {
        return Gen::DateTime {
            from: days_from_civil(2015, 1, 1),
            to: days_from_civil(2025, 12, 31),
        };
    }
    if ty == "date" || ty.starts_with("date ") {
        return Gen::Date {
            from: days_from_civil(2015, 1, 1),
            to: days_from_civil(2025, 12, 31),
        };
    }
    if kind == ColKind::Text || ty.contains("char") || ty.contains("text") || ty.contains("clob") {
        return if has("email") || has("e_mail") {
            Gen::Email
        } else if has("first") && has("name") || n == "firstname" || n == "given_name" {
            Gen::FirstName
        } else if has("last") && has("name")
            || has("surname")
            || n == "lastname"
            || n == "family_name"
        {
            Gen::LastName
        } else if has("phone") || has("mobile") || n == "tel" || has("fax") {
            Gen::Phone
        } else if has("city") || has("town") {
            Gen::City
        } else if has("country") {
            Gen::Country
        } else if has("company")
            || has("employer")
            || has("organi")
            || has("supplier")
            || has("vendor")
        {
            Gen::Company
        } else if has("street") || has("address") {
            Gen::Street
        } else if has("zip") || has("postal") {
            Gen::Pattern("#####".into())
        } else if has("status") || has("state") && !has("estate") {
            Gen::Choice(vec![
                "new".into(),
                "active".into(),
                "suspended".into(),
                "closed".into(),
            ])
        } else if has("url") || has("website") || has("link") {
            Gen::Pattern("https://example.com/????????".into())
        } else if has("name") || has("title") && length_of(&ty).is_some_and(|l| l <= 40) {
            Gen::FullName
        } else {
            Gen::Sentence {
                words: if length_of(&ty).is_some_and(|l| l < 30) {
                    1
                } else {
                    4
                },
            }
        };
    }
    if is_int_type(&ty) {
        return if has("qty") || has("quantity") || has("count") || has("units") {
            Gen::Int { min: 1, max: 100 }
        } else if n == "age" || has("_age") {
            Gen::Int { min: 18, max: 90 }
        } else if has("year") {
            Gen::Int {
                min: 1990,
                max: 2025,
            }
        } else {
            Gen::Int {
                min: 0,
                max: 10_000,
            }
        };
    }
    if kind == ColKind::Number
        || ty.contains("numeric")
        || ty.contains("decimal")
        || ty.contains("double")
        || ty.contains("float")
        || ty.contains("real")
    {
        let (lo, hi) =
            if has("price") || has("amount") || has("total") || has("cost") || has("salary") {
                (1.0, 1000.0)
            } else {
                (0.0, 100.0)
            };
        let scale = ty
            .split(',')
            .nth(1)
            .and_then(|s| s.trim().trim_end_matches(')').parse().ok())
            .unwrap_or(2);
        return Gen::Decimal {
            min: lo,
            max: hi,
            scale,
        };
    }
    Gen::Sentence { words: 3 }
}

/// One foreign key as the generator uses it: which plans it fills and the parent rows to pick from.
#[derive(Clone, Debug, Default)]
pub struct FkRuntime {
    /// Indexes into the plans of the columns the key is made of, in key order.
    pub columns: Vec<usize>,
    /// The parent's key tuples (one cell per column).
    pub pool: Vec<Vec<Cell>>,
    pub dist: Dist,
    /// Share of rows whose whole key is `NULL`.
    pub null_rate: f64,
    /// The table references itself: the key of every new row joins the pool, and `own_key`
    /// are the plan indexes whose cells make that key.
    pub own_key: Option<Vec<usize>>,
}

/// A rule between two columns of a row (`start_date <= end_date`): `low` must not be above `high`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowRule {
    pub low: usize,
    pub high: usize,
    /// They may not be equal either.
    pub strict: bool,
}

/// What the generator knows beyond the single columns.
#[derive(Clone, Debug, Default)]
pub struct Extras {
    pub fks: Vec<FkRuntime>,
    /// Sets of plan indexes whose values together are unique (composite keys and unique indexes).
    pub unique_groups: Vec<Vec<usize>>,
    pub rules: Vec<RowRule>,
}

/// Makes the rows, a few at a time.
pub struct Generator {
    plans: Vec<ColumnPlan>,
    rng: Rng,
    row: i64,
    seen: Vec<HashSet<String>>,
    extras: Extras,
    group_seen: Vec<HashSet<String>>,
    picks: Vec<Option<usize>>,
    /// Rows that could not be made (a unique key ran out of values).
    pub failed: usize,
}

impl Generator {
    pub fn new(plans: Vec<ColumnPlan>, seed: u64) -> Generator {
        Generator::with_extras(plans, seed, Extras::default())
    }

    pub fn with_extras(plans: Vec<ColumnPlan>, seed: u64, extras: Extras) -> Generator {
        let seen = plans.iter().map(|_| HashSet::new()).collect();
        let group_seen = extras
            .unique_groups
            .iter()
            .map(|_| HashSet::new())
            .collect();
        let picks = vec![None; extras.fks.len()];
        Generator {
            plans,
            rng: Rng::new(seed),
            row: 0,
            seen,
            extras,
            group_seen,
            picks,
            failed: 0,
        }
    }

    /// The columns that are filled (the others are left to the database).
    pub fn columns(&self) -> Vec<&ColumnPlan> {
        self.plans
            .iter()
            .filter(|p| !matches!(p.how, Gen::Skip))
            .collect()
    }

    /// The pools of the foreign keys (to read what the generator picks from).
    pub fn extras(&self) -> &Extras {
        &self.extras
    }

    /// Values the column already holds in the database: the generator will not make them again.
    pub fn reserve(&mut self, col: usize, values: impl IntoIterator<Item = String>) {
        if let Some(s) = self.seen.get_mut(col) {
            s.extend(values);
        }
    }

    /// Value sets (see [`group_key`]) that unique group `group` already holds in the database.
    pub fn reserve_group(&mut self, group: usize, keys: impl IntoIterator<Item = String>) {
        if let Some(s) = self.group_seen.get_mut(group) {
            s.extend(keys);
        }
    }

    fn one(&mut self, n: usize) -> Cell {
        let Generator {
            plans,
            rng: r,
            seen,
            row,
            extras,
            picks,
            ..
        } = self;
        let plan = &plans[n];
        if let Gen::Parent { fk } = &plan.how {
            // The whole key is NULL or taken from the picked parent row.
            return match (extras.fks.get(*fk), picks.get(*fk).copied().flatten()) {
                (Some(f), Some(pick)) => match f.columns.iter().position(|c| *c == n) {
                    Some(k) => f.pool[pick].get(k).cloned().unwrap_or_else(Cell::null),
                    None => Cell::null(),
                },
                _ => Cell::null(),
            };
        }
        if plan.null_rate > 0.0 && r.unit() < plan.null_rate {
            return Cell::null();
        }
        let row = *row;
        let mut text = match &plan.how {
            Gen::Skip | Gen::Null | Gen::Parent { .. } => return Cell::null(),
            Gen::Sequence { start, step } => (start + row * step).to_string(),
            Gen::Int { min, max } => r.range(*min, *max).to_string(),
            Gen::IntDist { min, max, dist } => {
                (r.draw(*min as f64, *max as f64 + 1.0, *dist).floor() as i64)
                    .clamp(*min, *max)
                    .to_string()
            }
            Gen::Decimal { min, max, scale } => {
                format!("{:.*}", *scale as usize, min + r.unit() * (max - min))
            }
            Gen::DecimalDist {
                min,
                max,
                scale,
                dist,
            } => format!("{:.*}", *scale as usize, r.draw(*min, *max, *dist)),
            Gen::Bool => (if r.unit() < 0.5 { "true" } else { "false" }).to_string(),
            Gen::Choice(items) => {
                if items.is_empty() {
                    String::new()
                } else {
                    r.pick(items).clone()
                }
            }
            Gen::Weighted(items) => {
                let total: u64 = items.iter().map(|(_, w)| *w as u64).sum();
                if items.is_empty() || total == 0 {
                    String::new()
                } else {
                    let mut at = r.range(0, total as i64 - 1) as u64;
                    let mut out = &items[0].0;
                    for (v, w) in items {
                        if at < *w as u64 {
                            out = v;
                            break;
                        }
                        at -= *w as u64;
                    }
                    out.clone()
                }
            }
            Gen::Pattern(p) => p
                .chars()
                .map(|c| match c {
                    '#' => (b'0' + r.range(0, 9) as u8) as char,
                    '?' => (b'a' + r.range(0, 25) as u8) as char,
                    'A' => (b'A' + r.range(0, 25) as u8) as char,
                    '*' => {
                        let k = r.range(0, 35) as u8;
                        if k < 26 {
                            (b'a' + k) as char
                        } else {
                            (b'0' + k - 26) as char
                        }
                    }
                    c => c,
                })
                .collect(),
            Gen::FirstName => r.pick(&FIRST).to_string(),
            Gen::LastName => r.pick(&LAST).to_string(),
            Gen::FullName => format!("{} {}", r.pick(&FIRST), r.pick(&LAST)),
            Gen::Email => format!(
                "{}.{}{}@example.com",
                r.pick(&FIRST).to_lowercase(),
                r.pick(&LAST).to_lowercase().replace([' ', '-'], ""),
                r.range(1, 99)
            ),
            Gen::Username => format!(
                "{}{}{}",
                r.pick(&FIRST).to_lowercase(),
                r.pick(&LAST)
                    .to_lowercase()
                    .replace([' ', '-'], "")
                    .chars()
                    .take(3)
                    .collect::<String>(),
                r.range(1, 999)
            ),
            Gen::Phone => format!(
                "+1-{}-{}-{:04}",
                r.range(200, 989),
                r.range(200, 989),
                r.range(0, 9999)
            ),
            Gen::City => r.pick(&CITIES).to_string(),
            Gen::Country => r.pick(&COUNTRIES).to_string(),
            Gen::Company => format!("{} {}", r.pick(&COMPANY_A), r.pick(&COMPANY_B)),
            Gen::Street => format!("{} {} Street", r.range(1, 9999), r.pick(&STREETS)),
            Gen::Url => format!(
                "https://www.{}-{}.{}/{}",
                r.pick(&COMPANY_A).to_lowercase(),
                r.pick(&COMPANY_B).to_lowercase(),
                r.pick(&TLDS),
                r.pick(&WORDS)
            ),
            Gen::Ipv4 => format!(
                "{}.{}.{}.{}",
                r.range(1, 223),
                r.range(0, 255),
                r.range(0, 255),
                r.range(1, 254)
            ),
            Gen::Sentence { words } => {
                let w: Vec<&str> = (0..(*words).max(1)).map(|_| *r.pick(&WORDS)).collect();
                capitalize(&w.join(" "))
            }
            Gen::Lorem {
                min_words,
                max_words,
            } => {
                let total = r
                    .range(*min_words as i64, (*max_words).max(*min_words) as i64)
                    .max(1) as usize;
                let mut out = String::new();
                let mut left = total;
                while left > 0 {
                    let n = (r.range(4, 12) as usize).min(left);
                    let w: Vec<&str> = (0..n).map(|_| *r.pick(&WORDS)).collect();
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(&capitalize(&w.join(" ")));
                    out.push('.');
                    left -= n;
                }
                out
            }
            Gen::Json => {
                let tags: Vec<String> = (0..r.range(0, 3))
                    .map(|_| format!("\"{}\"", r.pick(&TAGS)))
                    .collect();
                format!(
                    "{{\"id\": {}, \"name\": \"{} {}\", \"active\": {}, \"score\": {:.2}, \"tags\": [{}]}}",
                    r.range(1, 99_999),
                    r.pick(&FIRST),
                    r.pick(&LAST),
                    r.unit() < 0.5,
                    r.unit() * 100.0,
                    tags.join(", ")
                )
            }
            Gen::Date { from, to } => {
                let (y, m, d) = civil_from_days(r.range(*from, *to));
                format!("{y:04}-{m:02}-{d:02}")
            }
            Gen::DateTime { from, to } => {
                let (y, m, d) = civil_from_days(r.range(*from, *to));
                format!(
                    "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
                    r.range(0, 23),
                    r.range(0, 59),
                    r.range(0, 59)
                )
            }
            Gen::Uuid => {
                let mut b = [0u8; 16];
                for chunk in b.chunks_mut(8) {
                    chunk.copy_from_slice(&r.next_u64().to_le_bytes());
                }
                super::util::uuid_from(b)
            }
            Gen::Constant(c) => c.clone(),
            Gen::Foreign(values) => {
                return if values.is_empty() {
                    Cell::null()
                } else {
                    r.pick(values).clone()
                };
            }
        };
        if let Some(max) = plan.max_len
            && text.chars().count() > max
        {
            text = text.chars().take(max).collect();
        }
        if plan.unique {
            let base = text.clone();
            let mut k = 1usize;
            while !seen[n].insert(text.clone()) {
                // A number runs out of room; a text gets a counter.
                text = match &plan.how {
                    // wrapping_add: a saturated i64 base must not overflow.
                    Gen::Int { .. }
                    | Gen::IntDist { .. }
                    | Gen::Decimal { .. }
                    | Gen::DecimalDist { .. } => (base.parse::<f64>().unwrap_or(0.0) as i64)
                        .wrapping_add(k as i64)
                        .to_string(),
                    _ => {
                        let suffix = k.to_string();
                        let keep = plan.max_len.map_or(base.chars().count(), |m| {
                            m.saturating_sub(suffix.chars().count())
                        });
                        format!("{}{suffix}", base.chars().take(keep).collect::<String>())
                    }
                };
                k += 1;
                if k > 1_000_000 {
                    break;
                }
            }
        }
        Cell::text(text)
    }

    /// One row (the filled columns), or `None` when no row that keeps the unique sets and the
    /// rules between columns could be found.
    fn make_row(&mut self, filled: &[usize]) -> Option<Vec<Cell>> {
        let attempts = if self.extras.unique_groups.is_empty() && self.extras.rules.is_empty() {
            1
        } else {
            60
        };
        for _ in 0..attempts {
            for k in 0..self.extras.fks.len() {
                let (len, dist, null_rate) = {
                    let f = &self.extras.fks[k];
                    (f.pool.len(), f.dist, f.null_rate)
                };
                self.picks[k] = if len == 0 || (null_rate > 0.0 && self.rng.unit() < null_rate) {
                    None
                } else {
                    Some(self.rng.index(len, dist))
                };
            }
            let mut cells: Vec<Cell> = Vec::with_capacity(self.plans.len());
            // Cells by plan index (the unfilled ones are NULL placeholders), for the rules and sets.
            let mut by_plan: Vec<Cell> = vec![Cell::null(); self.plans.len()];
            for &i in filled {
                let c = self.one(i);
                by_plan[i] = c.clone();
                cells.push(c);
            }
            let mut ok = true;
            for rule in &self.extras.rules {
                let (a, b) = (&by_plan[rule.low], &by_plan[rule.high]);
                if a.null || b.null {
                    continue;
                }
                let ord = compare_cells(a, b);
                if ord == std::cmp::Ordering::Greater {
                    // Swap them: both come from the same kind of range.
                    let pos = |idx: usize| filled.iter().position(|f| *f == idx);
                    if let (Some(p), Some(q)) = (pos(rule.low), pos(rule.high)) {
                        cells.swap(p, q);
                        by_plan.swap(rule.low, rule.high);
                    } else {
                        ok = false;
                    }
                } else if ord == std::cmp::Ordering::Equal && rule.strict {
                    ok = false;
                }
            }
            if !ok {
                continue;
            }
            let keys: Vec<Option<String>> = self
                .extras
                .unique_groups
                .iter()
                .map(|g| {
                    if g.iter().any(|i| by_plan[*i].null) {
                        None
                    } else {
                        Some(group_key(g.iter().map(|i| by_plan[*i].text.as_str())))
                    }
                })
                .collect();
            if keys.iter().enumerate().any(|(k, key)| {
                key.as_ref()
                    .is_some_and(|key| self.group_seen[k].contains(key))
            }) {
                continue;
            }
            for (k, key) in keys.into_iter().enumerate() {
                if let Some(key) = key {
                    self.group_seen[k].insert(key);
                }
            }
            // A table that references itself offers this row to the rows after it.
            for f in &mut self.extras.fks {
                if let Some(own) = &f.own_key {
                    f.pool
                        .push(own.iter().map(|i| by_plan[*i].clone()).collect());
                }
            }
            return Some(cells);
        }
        None
    }

    /// The next `n` rows: the filled columns only, in the plans' order.  A row that cannot be made
    /// (the unique values ran out) is left out and counted in [`Generator::failed`].
    pub fn next_rows(&mut self, n: usize) -> Vec<Vec<Cell>> {
        let filled: Vec<usize> = (0..self.plans.len())
            .filter(|&i| !matches!(self.plans[i].how, Gen::Skip))
            .collect();
        let mut rows = Vec::with_capacity(n);
        for _ in 0..n {
            match self.make_row(&filled) {
                Some(r) => rows.push(r),
                None => self.failed += 1,
            }
            self.row += 1;
        }
        rows
    }
}

/// The text a unique group's values make together.
pub fn group_key<'a>(cells: impl IntoIterator<Item = &'a str>) -> String {
    cells.into_iter().collect::<Vec<_>>().join("\u{1}")
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// Numbers by value, other text as text (ISO dates and times order right as text).
pub fn compare_cells(a: &Cell, b: &Cell) -> std::cmp::Ordering {
    match (a.text.trim().parse::<f64>(), b.text.trim().parse::<f64>()) {
        (Ok(x), Ok(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
        _ => a.text.cmp(&b.text),
    }
}

/// The values a foreign key column may take: the parent's key column(s), up to `limit`.
pub fn parent_values(
    db: &mut dyn Db,
    parent_table: &str,
    parent_column: &str,
    limit: usize,
) -> Result<Vec<Cell>, String> {
    let d = db.dialect();
    let sql = format!(
        "SELECT {} FROM {}",
        d.quote_ident(parent_column, false),
        quote_name(d, parent_table)
    );
    let mut out = Vec::new();
    db.for_each_page(&sql, 2000, &mut |rs| {
        out.extend(
            rs.rows
                .iter()
                .filter_map(|r| r.first().cloned())
                .filter(|c| !c.null),
        );
        out.len() < limit
    })?;
    out.truncate(limit);
    Ok(out)
}

/// The statements that insert `rows` (as [`Generator::next_rows`] gives them) into `table`.
pub fn insert_statements(
    d: Dialect,
    table: &str,
    plans: &[&ColumnPlan],
    defs: &TableDef,
    rows: &[Vec<Cell>],
    batch: usize,
) -> Vec<String> {
    let t = quote_name(d, table);
    let cols: Vec<String> = plans
        .iter()
        .map(|p| d.quote_ident(&p.name, false))
        .collect();
    let kinds: Vec<ColKind> = plans
        .iter()
        .map(|p| {
            defs.column(&p.name)
                .map_or(ColKind::Text, |c| kind_of_decl(&c.data_type))
        })
        .collect();
    rows.chunks(batch.max(1))
        .map(|chunk| insert_sql(d, &t, &cols, &[], chunk, &kinds, Mode::Insert))
        .collect()
}

/// Fills the table with `count` rows made by `plans`, in one transaction.
pub fn fill_table(
    db: &mut dyn Db,
    def: &TableDef,
    plans: Vec<ColumnPlan>,
    count: usize,
    seed: u64,
    report: Report,
) -> Result<usize, String> {
    let d = db.dialect();
    let mut generator = Generator::new(plans, seed);
    let used: Vec<ColumnPlan> = generator.columns().into_iter().cloned().collect();
    if used.is_empty() {
        return Err("no column is filled".into());
    }
    let refs: Vec<&ColumnPlan> = used.iter().collect();
    db.exec(if d == Dialect::MySql {
        "START TRANSACTION"
    } else {
        "BEGIN"
    })?;
    let mut done = 0usize;
    let run = (|| -> Result<(), String> {
        while done < count {
            let n = (count - done).min(1000);
            let rows = generator.next_rows(n);
            for stmt in insert_statements(d, &def.qualified(), &refs, def, &rows, 200) {
                db.exec(&stmt)?;
            }
            done += n;
            if !report(&Progress {
                done: done as u64,
                total: Some(count as u64),
                note: format!("{done} of {count} rows"),
            }) {
                return Err(CANCELLED.into());
            }
        }
        Ok(())
    })();
    match run {
        Ok(()) => {
            super::commit_or_roll_back(db)?;
            Ok(done)
        }
        Err(e) => {
            let _ = db.exec("ROLLBACK");
            Err(e)
        }
    }
}

/// One generator of each kind with its default settings, for a list to pick from (the foreign
/// key's and the constant need their own values and are not in it).
pub fn catalog() -> Vec<Gen> {
    vec![
        Gen::Skip,
        Gen::Sequence { start: 1, step: 1 },
        Gen::Int {
            min: 0,
            max: 10_000,
        },
        Gen::Decimal {
            min: 0.0,
            max: 1000.0,
            scale: 2,
        },
        Gen::Bool,
        Gen::Choice(vec!["new".into(), "active".into(), "closed".into()]),
        Gen::Pattern("???-####".into()),
        Gen::FirstName,
        Gen::LastName,
        Gen::FullName,
        Gen::Email,
        Gen::Phone,
        Gen::City,
        Gen::Country,
        Gen::Company,
        Gen::Street,
        Gen::Sentence { words: 4 },
        Gen::Date {
            from: days_from_civil(2015, 1, 1),
            to: days_from_civil(2025, 12, 31),
        },
        Gen::DateTime {
            from: days_from_civil(2015, 1, 1),
            to: days_from_civil(2025, 12, 31),
        },
        Gen::Uuid,
        Gen::Null,
        Gen::IntDist {
            min: 1,
            max: 100,
            dist: Dist::Skewed,
        },
        Gen::DecimalDist {
            min: 1.0,
            max: 1000.0,
            scale: 2,
            dist: Dist::Skewed,
        },
        Gen::Weighted(vec![
            ("active".into(), 70),
            ("new".into(), 20),
            ("closed".into(), 10),
        ]),
        Gen::Lorem {
            min_words: 8,
            max_words: 40,
        },
        Gen::Json,
        Gen::Username,
        Gen::Url,
        Gen::Ipv4,
    ]
}

/// The generator a list item names; `current` is kept when it already is that kind (with its settings).
pub fn gen_by_caption(caption: &str, current: &Gen) -> Gen {
    if current.caption() == caption {
        return current.clone();
    }
    catalog()
        .into_iter()
        .find(|g| g.caption() == caption)
        .unwrap_or_else(|| current.clone())
}

// ---- check constraints ------------------------------------------------------------------------

/// Takes the simple `CHECK` constraints of the table into the plans so that the rows pass them:
/// `qty > 0`, `price >= 0 AND price <= 9999`, `x BETWEEN 1 AND 5`, `status IN ('a', 'b')`
/// (also PostgreSQL's `= ANY (ARRAY[...])` spelling), `end_date >= start_date`, `x IS NOT NULL`.
/// Constraints it does not understand are left to the database.  The rules between two columns
/// come back as `(low column, high column, strict)`.
pub fn apply_checks(def: &TableDef, plans: &mut [ColumnPlan]) -> Vec<(String, String, bool)> {
    let mut pairs = Vec::new();
    for check in &def.checks {
        // MySQL reports the clause with escaped quotes (_utf8mb4\'new\').
        let mut text = strip_casts(&check.expr)
            .replace("\\'", "'")
            .replace(['"', '`'], "");
        let trimmed = text.trim().to_string();
        if trimmed.len() > 5 && trimmed[..5].eq_ignore_ascii_case("check") {
            text = trimmed[5..].to_string();
        }
        if let Some(i) = text.to_ascii_lowercase().rfind(" not valid") {
            text.truncate(i);
        }
        let e = rewrite_between(&text);
        for atom in conjuncts(&e) {
            apply_atom(def, plans, &atom, &mut pairs);
        }
    }
    pairs
}

/// `(x)::numeric` as `(x)`, `'a'::character varying` as `'a'`, `ARRAY[..]::text[]` as `ARRAY[..]`.
pub fn strip_casts(e: &str) -> String {
    let mut out = String::new();
    let rest: Vec<char> = e.chars().collect();
    let mut i = 0;
    let mut quote = false;
    while i < rest.len() {
        if rest[i] == '\'' {
            quote = !quote;
        }
        if !quote && rest[i] == ':' && rest.get(i + 1) == Some(&':') {
            i += 2;
            while i < rest.len() && (rest[i].is_alphanumeric() || rest[i] == '_') {
                i += 1;
            }
            loop {
                let tail: String = rest[i..]
                    .iter()
                    .take(24)
                    .collect::<String>()
                    .to_ascii_lowercase();
                let skip = [
                    "varying",
                    "precision",
                    "without time zone",
                    "with time zone",
                ]
                .iter()
                .find(|w| tail.starts_with(&format!(" {w}")))
                .map(|w| w.len() + 1);
                if let Some(k) = skip {
                    i += k;
                } else if tail.starts_with("[]") {
                    i += 2;
                } else {
                    break;
                }
            }
            // `varchar(20)` after the cast.
            if rest.get(i) == Some(&'(')
                && rest[i + 1..]
                    .iter()
                    .take_while(|c| **c != ')')
                    .all(|c| c.is_ascii_digit() || *c == ',')
            {
                while i < rest.len() && rest[i] != ')' {
                    i += 1;
                }
                i += 1;
            }
            continue;
        }
        out.push(rest[i]);
        i += 1;
    }
    out
}

/// `x BETWEEN a AND b` as `x >= a AND x <= b`.
fn rewrite_between(e: &str) -> String {
    let low = e.to_ascii_lowercase();
    let Some(at) = low.find(" between ") else {
        return e.to_string();
    };
    let before = &e[..at];
    let col_start = before.rfind(['(', ' ']).map_or(0, |i| i + 1);
    let col = &before[col_start..];
    let after = &e[at + 9..];
    let Some(and) = after.to_ascii_lowercase().find(" and ") else {
        return e.to_string();
    };
    let lo = after[..and].trim();
    let rest = &after[and + 5..];
    let end = rest.find(')').unwrap_or(rest.len());
    let hi_end = rest
        .to_ascii_lowercase()
        .find(" and ")
        .map_or(end, |a| a.min(end));
    let hi = rest[..hi_end].trim();
    let tail = &rest[hi_end..];
    rewrite_between(&format!(
        "{}{col} >= {lo} AND {col} <= {hi}{tail}",
        &e[..col_start]
    ))
}

fn unwrap_parens(e: &str) -> &str {
    let mut e = e.trim();
    loop {
        if !(e.starts_with('(') && e.ends_with(')')) {
            return e;
        }
        let mut depth = 0i32;
        let mut quote = false;
        let mut closes_early = false;
        for (i, c) in e.char_indices() {
            match c {
                '\'' => quote = !quote,
                '(' if !quote => depth += 1,
                ')' if !quote => {
                    depth -= 1;
                    if depth == 0 && i + 1 < e.len() {
                        closes_early = true;
                        break;
                    }
                }
                _ => {}
            }
        }
        if closes_early {
            return e;
        }
        e = e[1..e.len() - 1].trim();
    }
}

/// The parts of an expression joined by `AND` at its top level.
fn conjuncts(e: &str) -> Vec<String> {
    let e = unwrap_parens(e);
    let mut parts = Vec::new();
    let (mut depth, mut quote, mut start) = (0i32, false, 0usize);
    let low = e.to_ascii_lowercase();
    let b = low.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\'' => quote = !quote,
            b'(' if !quote => depth += 1,
            b')' if !quote => depth -= 1,
            b' ' if !quote && depth == 0 && low[i..].starts_with(" and ") => {
                parts.push(e[start..i].to_string());
                start = i + 5;
                i += 4;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(e[start..].to_string());
    if parts.len() == 1 {
        return parts;
    }
    parts.iter().flat_map(|p| conjuncts(p)).collect()
}

/// The column an expression names (`t.col`, `(col)`), if it is one of the table's.
fn column_of<'a>(def: &'a TableDef, e: &str) -> Option<&'a str> {
    let e = unwrap_parens(e).trim();
    let name = e.rsplit('.').next().unwrap_or(e).trim();
    def.columns
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case(name))
        .map(|c| c.name.as_str())
}

fn literal_number(e: &str) -> Option<f64> {
    unwrap_parens(e).trim().trim_matches('\'').parse().ok()
}

fn literal_day(e: &str) -> Option<i64> {
    let t = unwrap_parens(e).trim().trim_matches('\'');
    let d = t.get(..10)?;
    let mut p = d.split('-');
    let (y, m, dd) = (
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
    );
    ((1..=12).contains(&m) && (1..=31).contains(&dd)).then(|| days_from_civil(y, m, dd))
}

fn quoted_values(e: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote = false;
    for c in e.chars() {
        if c == '\'' {
            if quote {
                out.push(std::mem::take(&mut cur));
            }
            quote = !quote;
        } else if quote {
            cur.push(c);
        }
    }
    if out.is_empty() {
        // Numbers: the comma-separated words inside the brackets.
        let inner = e
            .trim()
            .trim_start_matches(['(', '['])
            .trim_end_matches([')', ']']);
        out = inner
            .split(',')
            .map(|v| v.trim().to_string())
            .filter(|v| v.parse::<f64>().is_ok())
            .collect();
    }
    out
}

fn apply_atom(
    def: &TableDef,
    plans: &mut [ColumnPlan],
    atom: &str,
    pairs: &mut Vec<(String, String, bool)>,
) {
    let a = unwrap_parens(atom).trim().to_string();
    let low = a.to_ascii_lowercase();
    let plan_of = |plans: &mut [ColumnPlan], col: &str| {
        plans.iter().position(|p| p.name.eq_ignore_ascii_case(col))
    };
    if let Some(i) = low.find(" is not null") {
        if let Some(col) = column_of(def, &a[..i])
            && let Some(k) = plan_of(plans, col)
        {
            plans[k].null_rate = 0.0;
        }
        return;
    }
    // A list of values.
    let list_at = low
        .find(" in ")
        .map(|i| (i, i + 4))
        .or_else(|| low.find("= any").map(|i| (i, i + 5)));
    if let Some((i, j)) = list_at {
        if let Some(col) = column_of(def, &a[..i]) {
            let values = quoted_values(&a[j..]);
            if let (false, Some(k)) = (values.is_empty(), plan_of(plans, col))
                && !matches!(
                    plans[k].how,
                    Gen::Skip | Gen::Sequence { .. } | Gen::Parent { .. }
                )
            {
                plans[k].how = Gen::Choice(values);
            }
        }
        return;
    }
    // A comparison.
    let mut found = None;
    let mut quote = false;
    let mut depth = 0i32;
    let chars: Vec<(usize, char)> = a.char_indices().collect();
    for (n, (i, c)) in chars.iter().enumerate() {
        match c {
            '\'' => quote = !quote,
            '(' if !quote => depth += 1,
            ')' if !quote => depth -= 1,
            '<' | '>' | '=' | '!' if !quote && depth <= 1 => {
                let two = chars.get(n + 1).map(|(_, d)| format!("{c}{d}"));
                let op = match two.as_deref() {
                    Some(">=") | Some("<=") | Some("<>") | Some("!=") => (&a[*i..*i + 2], 2),
                    _ => (&a[*i..*i + 1], 1),
                };
                found = Some((*i, op.0.to_string(), op.1));
                break;
            }
            _ => {}
        }
    }
    let Some((i, op, w)) = found else { return };
    let (lhs, rhs) = (a[..i].trim(), a[i + w..].trim());
    let (lcol, rcol) = (column_of(def, lhs), column_of(def, rhs));
    match (lcol, rcol) {
        (Some(l), Some(r)) if l != r => match op.as_str() {
            "<" => pairs.push((l.to_string(), r.to_string(), true)),
            "<=" => pairs.push((l.to_string(), r.to_string(), false)),
            ">" => pairs.push((r.to_string(), l.to_string(), true)),
            ">=" => pairs.push((r.to_string(), l.to_string(), false)),
            _ => {}
        },
        (Some(col), None) => bound_column(plans, col, &op, rhs),
        (None, Some(col)) => {
            let flipped = match op.as_str() {
                "<" => ">",
                "<=" => ">=",
                ">" => "<",
                ">=" => "<=",
                o => o,
            };
            bound_column(plans, col, flipped, lhs);
        }
        _ => {}
    }
}

/// `col op value`: narrows the range of the column's generator.
fn bound_column(plans: &mut [ColumnPlan], col: &str, op: &str, value: &str) {
    let Some(plan) = plans.iter_mut().find(|p| p.name.eq_ignore_ascii_case(col)) else {
        return;
    };
    let (mut lo, mut hi, mut strict_lo, mut strict_hi) = (None::<f64>, None::<f64>, false, false);
    let date =
        literal_day(value).filter(|_| matches!(plan.how, Gen::Date { .. } | Gen::DateTime { .. }));
    let v = match date {
        Some(d) => d as f64,
        None => match literal_number(value) {
            Some(v) => v,
            None => return,
        },
    };
    match op {
        ">" => (lo, strict_lo) = (Some(v), true),
        ">=" => lo = Some(v),
        "<" => (hi, strict_hi) = (Some(v), true),
        "<=" => hi = Some(v),
        "=" => (lo, hi) = (Some(v), Some(v)),
        _ => return,
    }
    fn fix_int(min: &mut i64, max: &mut i64, lo: Option<f64>, hi: Option<f64>, sl: bool, sh: bool) {
        let span = (*max - *min).max(100);
        if let Some(l) = lo {
            let l = if sl && l.fract() == 0.0 {
                l as i64 + 1
            } else {
                l.ceil() as i64
            };
            *min = (*min).max(l);
        }
        if let Some(h) = hi {
            let h = if sh && h.fract() == 0.0 {
                h as i64 - 1
            } else {
                h.floor() as i64
            };
            *max = (*max).min(h);
        }
        if *min > *max {
            match (lo, hi) {
                (Some(_), None) => *max = *min + span,
                (None, Some(_)) => *min = *max - span,
                _ => *max = *min,
            }
        }
    }
    fn fix_dec(
        min: &mut f64,
        max: &mut f64,
        scale: u32,
        lo: Option<f64>,
        hi: Option<f64>,
        sl: bool,
        sh: bool,
    ) {
        let step = 10f64.powi(-(scale as i32));
        let span = (*max - *min).max(100.0);
        if let Some(l) = lo {
            *min = min.max(if sl { l + step } else { l });
        }
        if let Some(h) = hi {
            *max = max.min(if sh { h - step } else { h });
        }
        if *min > *max {
            match (lo, hi) {
                (Some(_), None) => *max = *min + span,
                (None, Some(_)) => *min = *max - span,
                _ => *max = *min,
            }
        }
    }
    match &mut plan.how {
        Gen::Int { min, max } | Gen::IntDist { min, max, .. } => {
            fix_int(min, max, lo, hi, strict_lo, strict_hi)
        }
        Gen::Decimal { min, max, scale }
        | Gen::DecimalDist {
            min, max, scale, ..
        } => fix_dec(min, max, *scale, lo, hi, strict_lo, strict_hi),
        Gen::Date { from, to } | Gen::DateTime { from, to } if date.is_some() => {
            fix_int(from, to, lo, hi, strict_lo, strict_hi)
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def() -> TableDef {
        let mut t = TableDef::new("t");
        t.columns = vec![
            ColumnDef::new("qty", "integer"),
            ColumnDef::new("price", "numeric(10,2)"),
            ColumnDef::new("status", "varchar(10)"),
            ColumnDef::new("rating", "integer"),
            ColumnDef::new("start_date", "date"),
            ColumnDef::new("end_date", "date"),
            ColumnDef::new("born", "date"),
        ];
        t
    }

    #[test]
    fn checks_narrow_the_generators() {
        let mut d = def();
        d.checks = vec![
            ddl_check("((qty > 0) AND (qty <= 5))"),
            ddl_check("(price >= (1000)::numeric)"),
            ddl_check(
                "((status)::text = ANY ((ARRAY['new'::character varying, 'old'::character varying])::text[]))",
            ),
            ddl_check("(rating BETWEEN 1 AND 5)"),
            ddl_check("(end_date >= start_date)"),
            ddl_check("(born > '1990-01-01')"),
        ];
        let mut plans = infer_plans_with(&d, &[], true);
        let pairs = apply_checks(&d, &mut plans);
        let how = |n: &str| plans.iter().find(|p| p.name == n).unwrap().how.clone();
        assert!(
            matches!(
                how("qty"),
                Gen::IntDist { min: 1, max: 5, .. } | Gen::Int { min: 1, max: 5 }
            ),
            "{:?}",
            how("qty")
        );
        assert!(
            matches!(how("price"), Gen::DecimalDist { min, .. } | Gen::Decimal { min, .. } if min >= 1000.0),
            "{:?}",
            how("price")
        );
        assert_eq!(how("status"), Gen::Choice(vec!["new".into(), "old".into()]));
        assert!(
            matches!(
                how("rating"),
                Gen::IntDist { min: 1, max: 5, .. } | Gen::Int { min: 1, max: 5 }
            ),
            "{:?}",
            how("rating")
        );
        assert_eq!(
            pairs,
            vec![("start_date".to_string(), "end_date".to_string(), false)]
        );
        assert!(
            matches!(how("born"), Gen::Date { from, .. } if from > days_from_civil(1990, 1, 1)),
            "{:?}",
            how("born")
        );
    }

    fn ddl_check(expr: &str) -> crate::sqltools::ddl::CheckDef {
        crate::sqltools::ddl::CheckDef {
            name: String::new(),
            expr: expr.into(),
        }
    }

    #[test]
    fn rows_obey_rules_and_composite_uniqueness() {
        let mut d = def();
        d.checks = vec![ddl_check("(end_date > start_date)")];
        let mut plans = infer_plans_with(&d, &[], true);
        plans.iter_mut().for_each(|p| p.null_rate = 0.0);
        let pairs = apply_checks(&d, &mut plans);
        let idx = |n: &str| plans.iter().position(|p| p.name == n).unwrap();
        let rules = pairs
            .iter()
            .map(|(l, h, s)| RowRule {
                low: idx(l),
                high: idx(h),
                strict: *s,
            })
            .collect();
        let extras = Extras {
            rules,
            unique_groups: vec![vec![idx("qty"), idx("rating")]],
            ..Default::default()
        };
        let mut g = Generator::with_extras(plans.clone(), 7, extras);
        let rows = g.next_rows(40);
        assert_eq!(rows.len(), 40);
        let (s, e) = (idx("start_date"), idx("end_date"));
        for r in &rows {
            assert!(r[s].text < r[e].text, "{} !< {}", r[s].text, r[e].text);
        }
        let pairs: std::collections::HashSet<_> = rows
            .iter()
            .map(|r| (r[idx("qty")].text.clone(), r[idx("rating")].text.clone()))
            .collect();
        assert_eq!(pairs.len(), 40, "the pair (qty, rating) is unique");
    }

    #[test]
    fn composite_uniqueness_runs_out() {
        let mut t = TableDef::new("t");
        t.columns = vec![ColumnDef::new("a", "integer")];
        let plans = vec![ColumnPlan {
            name: "a".into(),
            how: Gen::Int { min: 1, max: 3 },
            null_rate: 0.0,
            unique: false,
            max_len: None,
        }];
        let mut g = Generator::with_extras(
            plans,
            1,
            Extras {
                unique_groups: vec![vec![0]],
                ..Default::default()
            },
        );
        let rows = g.next_rows(10);
        assert_eq!(rows.len(), 3);
        assert_eq!(g.failed, 7);
    }

    #[test]
    fn distributions_differ_and_stay_in_range() {
        let mut r = Rng::new(5);
        let mut mean = |dist| (0..4000).map(|_| r.draw(0.0, 100.0, dist)).sum::<f64>() / 4000.0;
        let (u, n, s, e) = (
            mean(Dist::Uniform),
            mean(Dist::Normal),
            mean(Dist::Skewed),
            mean(Dist::Exponential),
        );
        assert!((u - 50.0).abs() < 5.0 && (n - 50.0).abs() < 5.0, "{u} {n}");
        assert!(s < 35.0 && e < 35.0, "{s} {e}");
        let mut r = Rng::new(1);
        assert!((0..2000).all(|_| (0.0..=100.0).contains(&r.draw(0.0, 100.0, Dist::Normal))));
        assert!((0..500).all(|_| r.index(7, Dist::Skewed) < 7));
    }

    #[test]
    fn rich_guesses_read_like_real_data() {
        let mut t = TableDef::new("t");
        let mut note = ColumnDef::new("notes", "text");
        note.nullable = true;
        let mut settings = ColumnDef::new("settings", "jsonb");
        settings.nullable = false;
        t.columns = vec![
            ColumnDef::new("age", "integer"),
            settings,
            note,
            ColumnDef::new("status", "varchar(20)"),
            ColumnDef::new("birth_date", "date"),
        ];
        let p = infer_plans_with(&t, &[], true);
        assert!(matches!(
            p[0].how,
            Gen::IntDist {
                min: 18,
                max: 90,
                dist: Dist::Normal
            }
        ));
        assert_eq!(p[1].how, Gen::Json);
        assert!(matches!(p[2].how, Gen::Lorem { .. }));
        assert!(p[2].null_rate > 0.0);
        assert!(matches!(p[3].how, Gen::Weighted(_)));
        assert!(
            matches!(p[4].how, Gen::Date { from, to } if to < days_from_civil(2006, 1, 1) && from > days_from_civil(1949, 12, 31))
        );
        let rows = Generator::new(p, 3).next_rows(30);
        assert!(
            rows.iter()
                .all(|r| r[1].text.starts_with('{') && r[1].text.ends_with('}'))
        );
        // The classic guesses are unchanged.
        let c = infer_plans(&t, &[]);
        assert!(matches!(c[0].how, Gen::Int { .. } | Gen::Sentence { .. }));
        assert_eq!(c[2].null_rate, 0.0);
    }
}
