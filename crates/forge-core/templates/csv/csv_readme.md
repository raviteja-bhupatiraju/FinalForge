# $NAME

Reads `data/sales.csv`, totals the sales by region and product, prints
them and writes `summary.csv` (csv + serde).

    cargo run
    cargo run -- other.csv totals.csv
    cargo test

The columns map to the fields of `Sale` by the header's names; add a
column to the file and a field to the struct to use it.
