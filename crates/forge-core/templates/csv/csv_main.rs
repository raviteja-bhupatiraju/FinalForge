//! $NAME: reads sales from a CSV file, totals them by region and product,
//! and writes the totals as CSV.  serde maps the columns to struct
//! fields by the header's names.

use std::collections::BTreeMap;
use std::error::Error;
use std::io::{Read, Write};

use serde::{Deserialize, Serialize};

/// A row of the input.
#[derive(Debug, Deserialize)]
struct Sale {
    date: String,
    region: String,
    product: String,
    units: u32,
    unit_price: f64,
}

/// A row of the summary.
#[derive(Debug, PartialEq, Serialize)]
struct Total {
    region: String,
    product: String,
    units: u32,
    revenue: f64,
}

fn read_sales(input: impl Read) -> Result<Vec<Sale>, csv::Error> {
    csv::Reader::from_reader(input).deserialize().collect()
}

/// The totals by region, then product (sorted).
fn summarize(sales: &[Sale]) -> Vec<Total> {
    let mut totals: BTreeMap<(&str, &str), (u32, f64)> = BTreeMap::new();
    for s in sales {
        let t = totals.entry((s.region.as_str(), s.product.as_str())).or_default();
        t.0 += s.units;
        t.1 += s.units as f64 * s.unit_price;
    }
    totals
        .into_iter()
        .map(|((region, product), (units, revenue))| Total { region: region.into(), product: product.into(), units, revenue: (revenue * 100.0).round() / 100.0 })
        .collect()
}

fn write_totals(out: impl Write, totals: &[Total]) -> Result<(), csv::Error> {
    let mut writer = csv::Writer::from_writer(out);
    for t in totals {
        writer.serialize(t)?;
    }
    writer.flush()?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let input = args.next().unwrap_or_else(|| "data/sales.csv".into());
    let output = args.next().unwrap_or_else(|| "summary.csv".into());
    let file = std::fs::File::open(&input).map_err(|e| format!("{input}: {e}"))?;
    let sales = read_sales(file).map_err(|e| format!("{input}: {e}"))?;
    let totals = summarize(&sales);

    println!("{:<8} {:<10} {:>6} {:>10}", "Region", "Product", "Units", "Revenue");
    for t in &totals {
        println!("{:<8} {:<10} {:>6} {:>10.2}", t.region, t.product, t.units, t.revenue);
    }
    let revenue: f64 = totals.iter().map(|t| t.revenue).sum();
    let first = sales.iter().map(|s| s.date.as_str()).min().unwrap_or("-");
    let last = sales.iter().map(|s| s.date.as_str()).max().unwrap_or("-");
    println!("{} sales from {first} to {last}, revenue {revenue:.2}", sales.len());

    write_totals(std::fs::File::create(&output)?, &totals)?;
    println!("Wrote {output}.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "date,region,product,units,unit_price\n\
        2026-01-02,North,Widget,2,1.50\n\
        2026-01-03,South,Gadget,1,10\n\
        2026-01-04,North,Widget,3,1.50\n";

    #[test]
    fn totals_by_region_and_product() {
        let totals = summarize(&read_sales(SAMPLE.as_bytes()).unwrap());
        assert_eq!(totals, vec![
            Total { region: "North".into(), product: "Widget".into(), units: 5, revenue: 7.5 },
            Total { region: "South".into(), product: "Gadget".into(), units: 1, revenue: 10.0 },
        ]);
    }

    #[test]
    fn writes_a_header_and_rows() {
        let mut out = Vec::new();
        write_totals(&mut out, &summarize(&read_sales(SAMPLE.as_bytes()).unwrap())).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "region,product,units,revenue\nNorth,Widget,5,7.5\nSouth,Gadget,1,10.0\n");
    }

    #[test]
    fn a_bad_number_is_an_error() {
        let bad = "date,region,product,units,unit_price\n2026-01-02,North,Widget,two,1.5\n";
        assert!(read_sales(bad.as_bytes()).is_err());
    }
}
