//! The calculator: a tokenizer, then a recursive-descent parser that
//! works the value out as it parses.  The grammar, loosest first:
//!
//! ```text
//! line       = [name "="] expression
//! expression = term {("+" | "-") term}
//! term       = unary {("*" | "/" | "%") unary}
//! unary      = ("-" | "+") unary | power
//! power      = primary ["^" unary]            (so 2^3^2 is 2^9)
//! primary    = number | name | name "(" expression {"," expression} ")"
//!            | "(" expression ")"
//! ```
//!
//! Each rule is a method of `Parser`.

use std::collections::HashMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Name(String),
    Op(char),
}

impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Token::Number(n) => write!(f, "{n}"),
            Token::Name(n) => write!(f, "{n}"),
            Token::Op(c) => write!(f, "'{c}'"),
        }
    }
}

/// What went wrong, and where (a byte offset in the line).
#[derive(Debug, Clone, PartialEq)]
pub struct Error {
    pub at: usize,
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "at {}: {}", self.at + 1, self.message)
    }
}

impl std::error::Error for Error {}

fn error<T>(at: usize, message: impl Into<String>) -> Result<T, Error> {
    Err(Error { at, message: message.into() })
}

/// The tokens of `text`, each with its offset.
fn tokenize(text: &str) -> Result<Vec<(usize, Token)>, Error> {
    let mut tokens = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some(&(start, c)) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c.is_ascii_digit() || c == '.' {
            let mut end = start;
            while let Some(&(i, d)) = chars.peek().filter(|(_, d)| d.is_ascii_digit() || *d == '.' || *d == '_') {
                end = i + d.len_utf8();
                chars.next();
            }
            let digits: String = text[start..end].chars().filter(|&c| c != '_').collect();
            match digits.parse() {
                Ok(n) => tokens.push((start, Token::Number(n))),
                Err(_) => return error(start, format!("{} is not a number", &text[start..end])),
            }
        } else if c.is_alphabetic() || c == '_' {
            let mut end = start;
            while let Some(&(i, d)) = chars.peek().filter(|(_, d)| d.is_alphanumeric() || *d == '_') {
                end = i + d.len_utf8();
                chars.next();
            }
            tokens.push((start, Token::Name(text[start..end].to_string())));
        } else if "+-*/%^(),=".contains(c) {
            tokens.push((start, Token::Op(c)));
            chars.next();
        } else {
            return error(start, format!("unexpected '{c}'"));
        }
    }
    Ok(tokens)
}

/// A calculator: it keeps the variables between lines.
pub struct Calculator {
    vars: HashMap<String, f64>,
}

impl Calculator {
    pub fn new() -> Calculator {
        let vars = [("pi", std::f64::consts::PI), ("e", std::f64::consts::E), ("ans", 0.0)];
        Calculator { vars: vars.into_iter().map(|(k, v)| (k.to_string(), v)).collect() }
    }

    /// Works out a line: an expression, or `name = expression`, which
    /// also sets the variable.  `ans` becomes the answer.
    pub fn eval(&mut self, line: &str) -> Result<f64, Error> {
        let tokens = tokenize(line)?;
        let (target, start) = match tokens.as_slice() {
            [(_, Token::Name(name)), (_, Token::Op('=')), ..] => (Some(name.clone()), 2),
            _ => (None, 0),
        };
        let mut parser = Parser { tokens: &tokens[start..], pos: 0, end: line.len(), vars: &self.vars };
        let value = parser.expression()?;
        if let Some((at, token)) = parser.tokens.get(parser.pos) {
            return error(*at, format!("unexpected {token}"));
        }
        if let Some(name) = target {
            self.vars.insert(name, value);
        }
        self.vars.insert("ans".into(), value);
        Ok(value)
    }
}

struct Parser<'a> {
    tokens: &'a [(usize, Token)],
    pos: usize,
    /// The offset of the end of the line.
    end: usize,
    vars: &'a HashMap<String, f64>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos).map(|(_, t)| t)
    }

    /// The offset of the next token.
    fn at(&self) -> usize {
        self.tokens.get(self.pos).map_or(self.end, |(at, _)| *at)
    }

    /// Takes the operator `op` if it is next.
    fn eat(&mut self, op: char) -> bool {
        let found = self.peek() == Some(&Token::Op(op));
        if found {
            self.pos += 1;
        }
        found
    }

    fn expect(&mut self, op: char) -> Result<(), Error> {
        if self.eat(op) { Ok(()) } else { error(self.at(), format!("expected '{op}'")) }
    }

    fn expression(&mut self) -> Result<f64, Error> {
        let mut value = self.term()?;
        loop {
            if self.eat('+') {
                value += self.term()?;
            } else if self.eat('-') {
                value -= self.term()?;
            } else {
                return Ok(value);
            }
        }
    }

    fn term(&mut self) -> Result<f64, Error> {
        let mut value = self.unary()?;
        loop {
            let op = match self.peek() {
                Some(Token::Op(c @ ('*' | '/' | '%'))) => *c,
                _ => return Ok(value),
            };
            self.pos += 1;
            let at = self.at();
            let right = self.unary()?;
            if op != '*' && right == 0.0 {
                return error(at, "division by zero");
            }
            match op {
                '*' => value *= right,
                '/' => value /= right,
                _ => value %= right,
            }
        }
    }

    fn unary(&mut self) -> Result<f64, Error> {
        if self.eat('-') {
            Ok(-self.unary()?)
        } else if self.eat('+') {
            self.unary()
        } else {
            self.power()
        }
    }

    fn power(&mut self) -> Result<f64, Error> {
        let base = self.primary()?;
        if self.eat('^') { Ok(base.powf(self.unary()?)) } else { Ok(base) }
    }

    fn primary(&mut self) -> Result<f64, Error> {
        let at = self.at();
        match self.peek().cloned() {
            Some(Token::Number(n)) => {
                self.pos += 1;
                Ok(n)
            }
            Some(Token::Name(name)) => {
                self.pos += 1;
                if self.eat('(') {
                    let mut args = vec![self.expression()?];
                    while self.eat(',') {
                        args.push(self.expression()?);
                    }
                    self.expect(')')?;
                    call(&name, &args).map_err(|message| Error { at, message })
                } else {
                    self.vars.get(&name).copied().ok_or_else(|| Error { at, message: format!("no variable {name}") })
                }
            }
            Some(Token::Op('(')) => {
                self.pos += 1;
                let value = self.expression()?;
                self.expect(')')?;
                Ok(value)
            }
            Some(token) => error(at, format!("unexpected {token}")),
            None => error(at, "the expression ends too soon"),
        }
    }
}

/// Calls the function `name`.
fn call(name: &str, args: &[f64]) -> Result<f64, String> {
    let one = |f: fn(f64) -> f64| match args {
        [x] => Ok(f(*x)),
        _ => Err(format!("{name} takes one argument")),
    };
    match name {
        "sqrt" => one(f64::sqrt),
        "abs" => one(f64::abs),
        "sin" => one(f64::sin),
        "cos" => one(f64::cos),
        "tan" => one(f64::tan),
        "ln" => one(f64::ln),
        "log10" => one(f64::log10),
        "exp" => one(f64::exp),
        "floor" => one(f64::floor),
        "ceil" => one(f64::ceil),
        "round" => one(f64::round),
        "min" => Ok(args.iter().copied().fold(f64::INFINITY, f64::min)),
        "max" => Ok(args.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
        _ => Err(format!("no function {name}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(line: &str) -> f64 {
        Calculator::new().eval(line).unwrap()
    }

    fn fails(line: &str) -> Error {
        Calculator::new().eval(line).unwrap_err()
    }

    #[test]
    fn precedence_and_parentheses() {
        assert_eq!(eval("1 + 2 * 3"), 7.0);
        assert_eq!(eval("(1 + 2) * 3"), 9.0);
        assert_eq!(eval("10 - 4 - 3"), 3.0, "left associative");
        assert_eq!(eval("7 % 4 + 1_000"), 1003.0);
    }

    #[test]
    fn powers_and_signs() {
        assert_eq!(eval("2 ^ 3 ^ 2"), 512.0, "right associative");
        assert_eq!(eval("-2 ^ 2"), -4.0);
        assert_eq!(eval("2 ^ -1"), 0.5);
        assert_eq!(eval("--3"), 3.0);
    }

    #[test]
    fn variables_and_functions() {
        let mut c = Calculator::new();
        assert_eq!(c.eval("x = 2 ^ 10").unwrap(), 1024.0);
        assert_eq!(c.eval("x / 4").unwrap(), 256.0);
        assert_eq!(c.eval("ans + 1").unwrap(), 257.0);
        assert_eq!(c.eval("sqrt(16) + max(1, 5, 3)").unwrap(), 9.0);
        assert!((c.eval("sin(pi / 2)").unwrap() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn errors_say_where() {
        assert_eq!(fails("1 / (2 - 2)"), Error { at: 4, message: "division by zero".into() });
        assert_eq!(fails("2 * y"), Error { at: 4, message: "no variable y".into() });
        assert_eq!(fails("(1 + 2"), Error { at: 6, message: "expected ')'".into() });
        assert_eq!(fails("1 + 2 3"), Error { at: 6, message: "unexpected 3".into() });
        assert_eq!(fails("2 $ 3"), Error { at: 2, message: "unexpected '$'".into() });
        assert_eq!(fails("sqrt(1, 2)").message, "sqrt takes one argument");
        assert_eq!(fails("1 +").message, "the expression ends too soon");
    }
}
