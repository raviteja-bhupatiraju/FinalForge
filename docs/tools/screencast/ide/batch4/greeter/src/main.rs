use std::io::{self, BufRead, Write};

fn greeting(name: &str) -> String {
    format!("Hello, {}!", name.trim())
}

fn main() {
    print!("Your name: ");
    io::stdout().flush().unwrap();
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line).unwrap();
    println!("{}", greeting(&line));
}
