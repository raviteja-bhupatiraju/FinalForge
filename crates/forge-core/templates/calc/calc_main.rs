//! $NAME: a calculator.  An expression on the command line is worked out
//! (`$NAME "2 * (3 + 4)"`); without one, a read-eval-print loop
//! (`x = 2^10`, then `x / 4`).  src/calc.rs is the parser.

mod calc;

use std::io::Write;

fn main() {
    let mut calculator = calc::Calculator::new();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        match calculator.eval(&args.join(" ")) {
            Ok(v) => println!("{v}"),
            Err(e) => {
                eprintln!("error {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    println!("+ - * / % ^ and ( ), variables (x = 3; ans is the last answer), functions (sqrt, sin, min, ...).");
    println!("An empty line or the end of input (Ctrl+Z on Windows, Ctrl+D elsewhere) quits.");
    loop {
        print!("> ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
            break;
        }
        match calculator.eval(line.trim_end()) {
            Ok(v) => println!("{v}"),
            // A caret under the place, after the "> " prompt.
            Err(e) => println!("{}^ {}", " ".repeat(e.at + 2), e.message),
        }
    }
}
