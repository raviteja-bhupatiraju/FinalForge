//! `edit_file`'s replacement, forgiving about what models get wrong: line
//! ends, the line-number prefixes `read_file` shows, trailing spaces and
//! indentation.  An exact match wins; otherwise the lines are compared
//! with their spaces trimmed, and a single match is replaced (its
//! indentation kept when the model's text lost it).  When nothing
//! matches, the error shows the closest lines so the next try can fix it.

/// The outcome of a replacement: the new text, how many places changed,
/// and how the match was found (`None`: exactly).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub text: String,
    pub count: usize,
    pub how: Option<&'static str>,
}

/// Replaces `old` with `new` in `text` (`\n` line ends); `all` replaces
/// every occurrence.  `rel` names the file in errors.
pub fn apply(text: &str, old: &str, new: &str, all: bool, rel: &str) -> Result<Applied, String> {
    let (old, new) = (old.replace("\r\n", "\n"), new.replace("\r\n", "\n"));
    if old.is_empty() {
        return Err(format!(
            "old_text is empty: to add text, give a nearby line of {rel} as old_text and that line plus the addition as new_text (or write_file for a new file)"
        ));
    }
    if let Some(a) = exact(text, &old, &new, all, rel)? {
        return Ok(a);
    }
    // `read_file`'s "   12\t" prefixes copied along.
    if let (Some(o), n) = (
        strip_numbers(&old),
        strip_numbers(&new).unwrap_or_else(|| new.clone()),
    ) && let Some(mut a) = exact(text, &o, &n, all, rel)?
    {
        a.how = Some("without the line numbers read_file shows");
        return Ok(a);
    }
    // The same lines with other spaces or indentation.
    let old_lines: Vec<&str> = old.trim_matches('\n').lines().collect();
    let lines: Vec<&str> = text.lines().collect();
    let key = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let want: Vec<String> = old_lines.iter().map(|l| key(l)).collect();
    if want.iter().all(|w| w.is_empty()) {
        return Err(format!(
            "old_text was not found in {rel} (it holds only blank lines)"
        ));
    }
    let mut hits: Vec<usize> = Vec::new();
    for i in 0..lines.len().saturating_sub(want.len() - 1) {
        // Matches never overlap (`x\nx` in `x\nx\nx` is one), as with an exact match.
        if hits.last().is_some_and(|&h| i < h + want.len()) {
            continue;
        }
        if (0..want.len()).all(|k| key(lines[i + k]) == want[k]) {
            hits.push(i);
        }
    }
    match hits.len() {
        0 => Err(not_found(text, &old_lines, rel)),
        n if n > 1 && !all => Err(format!(
            "old_text occurs {n} times in {rel} (ignoring spaces), at lines {}: add a few lines of context to make it unique, or set replace_all",
            hits.iter()
                .map(|h| (h + 1).to_string())
                .collect::<Vec<_>>()
                .join(", ")
        )),
        n => {
            let mut out: Vec<String> = Vec::new();
            let mut i = 0;
            for &h in &hits {
                out.extend(lines[i..h].iter().map(|s| s.to_string()));
                out.extend(reindent(lines[h], old_lines[0], &new));
                i = h + want.len();
            }
            out.extend(lines[i..].iter().map(|s| s.to_string()));
            // Keep a Windows file's line ends (`lines()` dropped the `\r`s).
            let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
            let mut t = out.join(eol);
            if text.ends_with('\n') {
                t.push_str(eol);
            }
            Ok(Applied {
                text: t,
                count: n,
                how: Some("ignoring differences in spaces and indentation"),
            })
        }
    }
}

fn exact(
    text: &str,
    old: &str,
    new: &str,
    all: bool,
    rel: &str,
) -> Result<Option<Applied>, String> {
    let count = text.matches(old).count();
    match count {
        0 => Ok(None),
        n if n > 1 && !all => {
            let lines: Vec<String> = text
                .match_indices(old)
                .map(|(at, _)| (text[..at].matches('\n').count() + 1).to_string())
                .collect();
            Err(format!(
                "old_text occurs {n} times in {rel}, at lines {}: add a few lines of context to make it unique, or set replace_all",
                lines.join(", ")
            ))
        }
        n => Ok(Some(Applied {
            text: if all {
                text.replace(old, new)
            } else {
                text.replacen(old, new, 1)
            },
            count: if all { n } else { 1 },
            how: None,
        })),
    }
}

/// `s` without `read_file`'s `   12\t` at the start of every line (`None`
/// when not every non-empty line has one).
fn strip_numbers(s: &str) -> Option<String> {
    let mut out = Vec::new();
    for l in s.split('\n') {
        if l.is_empty() {
            out.push(String::new());
            continue;
        }
        let (num, rest) = l.split_once('\t')?;
        if num.trim().is_empty() || !num.trim().chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        out.push(rest.to_string());
    }
    Some(out.join("\n"))
}

/// `new`'s lines for a match found ignoring spaces: when the model's first
/// line lost the file's indentation, every line gets it back.
fn reindent(file_first: &str, old_first: &str, new: &str) -> Vec<String> {
    let indent = |s: &str| s.len() - s.trim_start().len();
    let have = &file_first[..indent(file_first)];
    let gave = indent(old_first);
    let new = new.trim_matches('\n');
    if new.is_empty() {
        return Vec::new();
    }
    if gave == 0 && !have.is_empty() {
        new.lines()
            .map(|l| {
                if l.trim().is_empty() {
                    String::new()
                } else {
                    format!("{have}{l}")
                }
            })
            .collect()
    } else {
        new.lines().map(str::to_string).collect()
    }
}

/// The error for text that is not there: the closest lines of the file.
fn not_found(text: &str, old_lines: &[&str], rel: &str) -> String {
    let first = old_lines
        .iter()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    // The line most like old_text's first one.
    let score = |l: &str| -> usize {
        let a: Vec<&str> = first
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|w| !w.is_empty())
            .collect();
        a.iter().filter(|w| l.contains(*w)).map(|w| w.len()).sum()
    };
    let best = lines
        .iter()
        .enumerate()
        .map(|(i, l)| (score(l), i))
        .filter(|(s, _)| *s > 0)
        .max_by_key(|(s, i)| (*s, usize::MAX - i));
    let mut e = format!(
        "old_text was not found in {rel} (it must match the file's current text exactly, apart from spaces)."
    );
    if let Some((_, at)) = best {
        let from = at.saturating_sub(2);
        let to = (at + old_lines.len() + 2).min(lines.len());
        e.push_str(&format!(" The closest lines, {}-{}:\n", from + 1, to));
        for (k, l) in lines[from..to].iter().enumerate() {
            e.push_str(&format!("{:>5}\t{l}\n", from + k + 1));
        }
        e.push_str(
            "Copy old_text from these lines (without the numbers), or read_file the file again.",
        );
    } else {
        e.push_str(" read_file shows its current text.");
    }
    e
}

/// What the designer changed in the form text it was given (`sent`) when
/// it holds it as `kept`: the lines it added and dropped (an event it
/// names, a size it recomputes), so the caller need not fetch the form to
/// find out.  Empty when nothing differs.
pub fn normalization_note(sent: &str, kept: &str) -> String {
    let lines = |t: &str| -> Vec<String> {
        t.lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect()
    };
    let (a, b) = (lines(sent), lines(kept));
    let added: Vec<&String> = b.iter().filter(|l| !a.contains(l)).collect();
    let dropped: Vec<&String> = a.iter().filter(|l| !b.contains(l)).collect();
    if added.is_empty() && dropped.is_empty() {
        return String::new();
    }
    let show = |v: &[&String]| {
        let mut t = v
            .iter()
            .take(8)
            .map(|l| l.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        if v.len() > 8 {
            t.push_str(&format!(" (+{} more)", v.len() - 8));
        }
        if t.is_empty() { "none".to_string() } else { t }
    };
    format!(
        "\nThe designer changed it: added [{}]; dropped [{}]. get_form shows the whole form.",
        show(&added),
        show(&dropped)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "fn main() {\n    let a = 1;\n    let b = 2;\n}\n";

    #[test]
    fn a_fuzzy_edit_keeps_windows_line_ends() {
        let crlf = "fn main() {\r\n    let a = 1;\r\n}\r\n";
        let a = apply(crlf, "let  a = 1;", "let a = 2;", false, "f.rs").unwrap();
        assert_eq!(a.text, "fn main() {\r\n    let a = 2;\r\n}\r\n");
    }

    #[test]
    fn exact_and_forgiving_matches() {
        assert_eq!(
            apply(T, "let a = 1;", "let a = 10;", false, "m.rs").unwrap(),
            Applied {
                text: T.replace("1;", "10;"),
                count: 1,
                how: None
            }
        );
        // Line numbers copied from read_file.
        let a = apply(
            T,
            "    2\t    let a = 1;\n    3\t    let b = 2;",
            "    let a = 1;\n    let b = 3;",
            false,
            "m.rs",
        )
        .unwrap();
        assert!(a.text.contains("let b = 3;") && a.how.is_some(), "{a:?}");
        // Lost indentation and trailing spaces.
        let a = apply(
            T,
            "let a = 1;  \nlet b = 2;",
            "let a = 5;\nlet b = 6;",
            false,
            "m.rs",
        )
        .unwrap();
        assert_eq!(a.text, "fn main() {\n    let a = 5;\n    let b = 6;\n}\n");
        // CRLF from the model.
        assert!(apply(T, "let a = 1;\r\n    let b = 2;", "x", false, "m.rs").is_ok());
    }

    #[test]
    fn errors_help_the_next_try() {
        let e = apply(T, "let c = 3;", "x", false, "m.rs").unwrap_err();
        assert!(
            e.contains("not found in m.rs") && e.contains("\tfn main() {") || e.contains("let a"),
            "{e}"
        );
        let twice = "x();\nx();\n";
        let e = apply(twice, "x();", "y();", false, "t.rs").unwrap_err();
        assert!(e.contains("2 times") && e.contains("lines 1, 2"), "{e}");
        assert_eq!(
            apply(twice, "x();", "y();", true, "t.rs").unwrap().text,
            "y();\ny();\n"
        );
        assert!(
            apply(T, "", "x", false, "m.rs")
                .unwrap_err()
                .contains("empty")
        );
    }

    #[test]
    fn overlapping_forgiving_matches_do_not_panic() {
        // Three equal lines hold the two-line old_text at 0 and 1: only the first counts.
        let a = apply("  x\n  x\n  x\n", "x\nx", "y", true, "t.rs").unwrap();
        assert_eq!((a.text.as_str(), a.count), ("  y\n  x\n", 1));
    }

    #[test]
    fn the_designer_changes_are_listed() {
        assert_eq!(normalization_note("a\n  b\n", "a\nb\n"), "");
        let n = normalization_note(
            "object F: Form\n  Width = 440\nend",
            "object F: Form\n  Width = 720\n  OnCreate = F_create\nend",
        );
        assert!(
            n.contains("added [Width = 720; OnCreate = F_create]")
                && n.contains("dropped [Width = 440]"),
            "{n}"
        );
    }
}
