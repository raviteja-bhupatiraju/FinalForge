//! The `.ccls` readers: a small TOML subset (tables, `key = value` with
//! strings, numbers and booleans, comments) and JSON (nested objects of
//! strings, numbers and booleans), both flattened to `(table, key, value)`
//! entries.  Hand-written: CCL has no TOML or JSON dependency.

type Entry = (String, String, String);

/// How deep JSON objects may nest (a style needs three levels).
const MAX_DEPTH: usize = 16;

/// The entries of `text` (JSON when it starts with `{`).
pub(super) fn entries(text: &str) -> Result<Vec<Entry>, String> {
    let t = text.trim_start_matches('\u{feff}').trim_start();
    if t.starts_with('{') { json(t) } else { toml(t) }
}

fn toml(text: &str) -> Result<Vec<Entry>, String> {
    let mut out = Vec::new();
    let mut section = String::new();
    for (n, raw) in text.lines().enumerate() {
        let err = |m: &str| format!("line {}: {m}", n + 1);
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            let end = rest.rfind(']').ok_or_else(|| err("']' expected"))?;
            if !strip_comment(&rest[end + 1..]).trim().is_empty() {
                return Err(err("text after the table name"));
            }
            section = rest[..end]
                .split('.')
                .map(|p| unquote_key(p.trim()))
                .collect::<Vec<_>>()
                .join(".");
            continue;
        }
        let (key, value) = split_key(line).ok_or_else(|| err("'key = value' expected"))?;
        let value =
            toml_value(value.trim()).ok_or_else(|| err("a string, number or boolean expected"))?;
        out.push((section.clone(), key, value));
    }
    Ok(out)
}

/// `key = value` with a bare or quoted key.
fn split_key(line: &str) -> Option<(String, &str)> {
    if let Some(q) = line.strip_prefix('"') {
        let end = q.find('"')?;
        let rest = q[end + 1..].trim_start().strip_prefix('=')?;
        return Some((q[..end].to_string(), rest));
    }
    let (k, v) = line.split_once('=')?;
    let k = k.trim();
    (!k.is_empty()).then(|| (k.to_string(), v))
}

fn unquote_key(k: &str) -> String {
    k.strip_prefix('"')
        .and_then(|k| k.strip_suffix('"'))
        .unwrap_or(k)
        .to_string()
}

/// The part before a `#` comment (outside strings).
fn strip_comment(s: &str) -> &str {
    let mut in_str = None;
    let mut prev = '\0';
    for (i, ch) in s.char_indices() {
        match in_str {
            Some(q) if ch == q && !(q == '"' && prev == '\\') => in_str = None,
            Some(_) => {}
            None if ch == '"' || ch == '\'' => in_str = Some(ch),
            None if ch == '#' => return &s[..i],
            None => {}
        }
        prev = ch;
    }
    s
}

fn toml_value(v: &str) -> Option<String> {
    if let Some(body) = v.strip_prefix('"') {
        let (s, rest) = unescape(body)?;
        return strip_comment(rest).trim().is_empty().then_some(s);
    }
    if let Some(body) = v.strip_prefix('\'') {
        let end = body.find('\'')?;
        return strip_comment(&body[end + 1..])
            .trim()
            .is_empty()
            .then(|| body[..end].to_string());
    }
    let v = strip_comment(v).trim();
    let ok = v == "true" || v == "false" || v.parse::<f64>().is_ok();
    ok.then(|| v.to_string())
}

/// A double-quoted string body up to its closing quote: the text and what
/// follows the quote.
fn unescape(body: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut it = body.char_indices();
    while let Some((i, ch)) = it.next() {
        match ch {
            '"' => return Some((out, &body[i + 1..])),
            '\\' => match it.next()?.1 {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'u' => {
                    let hex: String = (0..4).filter_map(|_| it.next().map(|(_, c)| c)).collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
                c => out.push(c),
            },
            c => out.push(c),
        }
    }
    None
}

fn json(text: &str) -> Result<Vec<Entry>, String> {
    let mut p = Json {
        s: text,
        pos: 0,
        out: Vec::new(),
    };
    p.object(&mut Vec::new())?;
    p.ws();
    if p.pos != p.s.len() {
        return Err(format!("JSON: text after the object at {}", p.pos));
    }
    Ok(p.out)
}

struct Json<'a> {
    s: &'a str,
    pos: usize,
    out: Vec<Entry>,
}

impl Json<'_> {
    fn ws(&mut self) {
        while let Some(c) = self.s[self.pos..]
            .chars()
            .next()
            .filter(|c| c.is_whitespace())
        {
            self.pos += c.len_utf8();
        }
    }
    fn eat(&mut self, c: char) -> bool {
        self.ws();
        if self.s[self.pos..].starts_with(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn err(&self, m: &str) -> String {
        format!("JSON at {}: {m}", self.pos)
    }
    fn string(&mut self) -> Result<String, String> {
        if !self.eat('"') {
            return Err(self.err("string expected"));
        }
        let (s, rest) =
            unescape(&self.s[self.pos..]).ok_or_else(|| self.err("unterminated string"))?;
        self.pos = self.s.len() - rest.len();
        Ok(s)
    }
    fn object(&mut self, path: &mut Vec<String>) -> Result<(), String> {
        if !self.eat('{') {
            return Err(self.err("'{' expected"));
        }
        if self.eat('}') {
            return Ok(());
        }
        loop {
            let key = self.string()?;
            if !self.eat(':') {
                return Err(self.err("':' expected"));
            }
            self.ws();
            if self.s[self.pos..].starts_with('{') {
                if path.len() >= MAX_DEPTH {
                    return Err(self.err(&format!("objects nested deeper than {MAX_DEPTH} levels")));
                }
                path.push(key);
                self.object(path)?;
                path.pop();
            } else {
                let v = if self.s[self.pos..].starts_with('"') {
                    self.string()?
                } else {
                    let rest = &self.s[self.pos..];
                    let end = rest
                        .find(|c: char| c == ',' || c == '}' || c.is_whitespace())
                        .unwrap_or(rest.len());
                    let v = &rest[..end];
                    if !(v == "true" || v == "false" || v.parse::<f64>().is_ok()) {
                        return Err(self.err("a string, number or boolean expected"));
                    }
                    self.pos += end;
                    v.to_string()
                };
                self.out.push((path.join("."), key, v));
            }
            if self.eat(',') {
                continue;
            }
            if self.eat('}') {
                return Ok(());
            }
            return Err(self.err("',' or '}' expected"));
        }
    }
}
