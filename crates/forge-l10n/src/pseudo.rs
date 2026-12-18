//! The pseudo-locale: English made visibly foreign and longer, so that
//! clipping, hard-coded strings and encoding problems show without a
//! translator.
//!
//! `Save All` becomes `[Šàṽé Åļļ ··]`: accented look-alikes (every glyph
//! still readable), about a third longer (German and Finnish run 30% longer;
//! a clipped `]` shows where a control is too small), mnemonics (`&S`),
//! `{placeholders}`, `%d`/`%s`, and the `\t` shortcut suffix of menu items
//! untouched.  A string that was not routed through the translation shows
//! plain English in a pseudo-localized IDE: that is how the leaks are found.

fn accent(c: char) -> char {
    match c {
        'a' => 'à',
        'b' => 'ƀ',
        'c' => 'ç',
        'd' => 'ď',
        'e' => 'é',
        'f' => 'ƒ',
        'g' => 'ĝ',
        'h' => 'ĥ',
        'i' => 'ï',
        'j' => 'ĵ',
        'k' => 'ķ',
        'l' => 'ļ',
        'm' => 'ḿ',
        'n' => 'ñ',
        'o' => 'ö',
        'p' => 'þ',
        'q' => 'ǫ',
        'r' => 'ŕ',
        's' => 'š',
        't' => 'ţ',
        'u' => 'ü',
        'v' => 'ṽ',
        'w' => 'ŵ',
        'x' => 'ẋ',
        'y' => 'ý',
        'z' => 'ž',
        'A' => 'Å',
        'B' => 'Ɓ',
        'C' => 'Ç',
        'D' => 'Ď',
        'E' => 'É',
        'F' => 'Ƒ',
        'G' => 'Ĝ',
        'H' => 'Ĥ',
        'I' => 'Ï',
        'J' => 'Ĵ',
        'K' => 'Ķ',
        'L' => 'Ļ',
        'M' => 'Ḿ',
        'N' => 'Ñ',
        'O' => 'Ö',
        'P' => 'Þ',
        'Q' => 'Ǫ',
        'R' => 'Ŕ',
        'S' => 'Š',
        'T' => 'Ţ',
        'U' => 'Ü',
        'V' => 'Ṽ',
        'W' => 'Ŵ',
        'X' => 'Ẋ',
        'Y' => 'Ý',
        'Z' => 'Ž',
        c => c,
    }
}

/// Whether `s` is already pseudo-localized.
pub fn is_pseudo(s: &str) -> bool {
    let body = s.split('\t').next().unwrap_or(s);
    body.starts_with('[') && body.ends_with(']') && body.contains('·')
}

/// `english` as pseudo-localized text (see the module documentation).
pub fn pseudo(english: &str) -> String {
    if !english.chars().any(char::is_alphabetic) || english == "-" || is_pseudo(english) {
        return english.to_string();
    }
    // The shortcut after a tab stays as it is.
    let (body, tail) = match english.split_once('\t') {
        Some((b, t)) => (b, Some(t)),
        None => (english, None),
    };
    let mut out = String::from("[");
    let mut letters = 0usize;
    let chars: Vec<char> = body.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            // A mnemonic keeps its letter (Alt+S must still be S); `&&` is an ampersand.
            '&' if i + 1 < chars.len() => {
                out.push('&');
                out.push(chars[i + 1]);
                letters += 1;
                i += 2;
                continue;
            }
            // {name} and {0} placeholders.
            '{' => {
                while i < chars.len() {
                    out.push(chars[i]);
                    let end = chars[i] == '}';
                    i += 1;
                    if end {
                        break;
                    }
                }
                continue;
            }
            // %d, %s, %1.
            '%' if i + 1 < chars.len()
                && (chars[i + 1].is_ascii_alphanumeric() || chars[i + 1] == '%') =>
            {
                out.push('%');
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            c if c.is_alphabetic() => {
                letters += 1;
                out.push(accent(c));
            }
            c => out.push(c),
        }
        i += 1;
    }
    let pad = (letters / 3).max(2);
    out.push(' ');
    out.extend(std::iter::repeat_n('·', pad));
    out.push(']');
    if let Some(t) = tail {
        out.push('\t');
        out.push_str(t);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_expands_and_brackets() {
        let p = pseudo("Save All");
        assert!(p.starts_with("[Šàṽé Åļļ ") && p.ends_with("]"), "{p}");
        assert!(p.chars().count() >= "Save All".chars().count() * 13 / 10);
    }

    #[test]
    fn keeps_mnemonics_placeholders_and_shortcuts() {
        assert!(pseudo("&File").starts_with("[&Fïļé"), "{}", pseudo("&File"));
        assert!(pseudo("Open {name} (%d)").contains("{name}"));
        assert!(pseudo("Open {name} (%d)").contains("%d"));
        assert!(pseudo("&Save\tCtrl+S").ends_with("\tCtrl+S"));
        assert_eq!(pseudo("-"), "-");
        assert_eq!(pseudo("123"), "123");
        // Idempotent.
        assert_eq!(pseudo(&pseudo("Run")), pseudo("Run"));
    }
}
