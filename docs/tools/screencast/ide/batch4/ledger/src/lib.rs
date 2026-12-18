//! Totals and checks for a list of expenses.

pub struct Expense {
    pub label: String,
    pub cents: i64,
}

pub fn total(items: &[Expense]) -> i64 {
    let mut sum = 0;
    for item in items {
        sum += item.cents;
    }
    sum
}

pub fn average(items: &[Expense]) -> i64 {
    if items.is_empty() {
        return 0;
    }
    total(items) / items.len() as i64
}

pub fn largest(items: &[Expense]) -> Option<&Expense> {
    items.iter().max_by_key(|item| item.cents)
}

pub fn format_cents(cents: i64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

pub fn parse_line(line: &str) -> Result<Expense, String> {
    let (label, amount) = line.split_once(':').ok_or("missing colon")?;
    let cents = amount.trim().parse::<i64>().map_err(|e| e.to_string())?;
    Ok(Expense { label: label.trim().to_string(), cents })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Expense> {
        vec![
            Expense { label: "rent".into(), cents: 90000 },
            Expense { label: "food".into(), cents: 24050 },
        ]
    }

    #[test]
    fn total_adds_every_item() {
        assert_eq!(total(&sample()), 114050);
    }

    #[test]
    fn average_of_nothing_is_zero() {
        assert_eq!(average(&[]), 0);
    }

    #[test]
    fn average_divides_the_total() {
        assert_eq!(average(&sample()), 57025);
    }

    #[test]
    fn format_pads_the_cents() {
        assert_eq!(format_cents(1205), "12.05");
    }

    #[test]
    fn format_negative_amounts() {
        assert_eq!(format_cents(-5), "-0.05");
    }

    #[test]
    #[ignore]
    fn slow_import_check() {
        assert!(parse_line("rent: 900").is_ok());
    }
}
