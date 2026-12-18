use ledger::{average, format_cents, parse_line, total, Expense};

fn build_list() -> Vec<Expense> {
    let lines = ["rent: 90000", "food: 24050", "bus: 3600", "books: 7500"];
    let mut items = Vec::new();
    for line in lines {
        items.push(parse_line(line).expect("valid line"));
    }
    items
}

fn main() {
    let items = build_list();
    let sum = total(&items);
    let mean = average(&items);
    println!("total {}", format_cents(sum));
    println!("average {}", format_cents(mean));
    std::thread::sleep(std::time::Duration::from_secs(30));
    let extra = parse_line("gift 2000").expect("valid line");
    println!("extra {}", format_cents(extra.cents));
}
