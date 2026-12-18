use ledger::{largest, parse_line, Expense};

#[test]
fn parse_reads_label_and_amount() {
    let item = parse_line("bus: 3600").unwrap();
    assert_eq!(item.label, "bus");
    assert_eq!(item.cents, 3600);
}

#[test]
fn parse_rejects_a_line_without_colon() {
    assert!(parse_line("bus 3600").is_err());
}

#[test]
fn largest_finds_the_biggest() {
    let items = vec![
        Expense { label: "a".into(), cents: 5 },
        Expense { label: "b".into(), cents: 9 },
    ];
    assert_eq!(largest(&items).unwrap().label, "b");
}

#[test]
fn archive_scan_is_slow() {
    std::thread::sleep(std::time::Duration::from_secs(8));
}
