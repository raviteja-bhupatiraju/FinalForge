use regex::Regex;

fn main() {
    let word = Regex::new("[a-z]+").unwrap();
    println!("{}", word.is_match("tally"));
}
