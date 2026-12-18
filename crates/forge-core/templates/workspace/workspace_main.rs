//! $NAME: prints statistics of numbers, with the library of this
//! workspace ($NAME-core, in crates/core).

use std::io::Read;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = match args.as_slice() {
        [] => {
            println!("(No numbers given, so a sample: `$NAME 3 1 4`, or `$NAME -` to read them.)");
            "3 1 4 1 5 9 2 6 5 3 5".to_string()
        }
        [dash] if dash == "-" => {
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text).expect("reading the standard input");
            text
        }
        _ => args.join(" "),
    };
    match $ID_core::parse_numbers(&text) {
        Ok(values) => match $ID_core::summarize(&values) {
            Some(summary) => print!("{summary}"),
            None => println!("No numbers."),
        },
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
