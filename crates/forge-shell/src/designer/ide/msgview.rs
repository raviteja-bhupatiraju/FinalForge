//! The Messages and Output panes' look: each line gets a severity (error, warning, info, success) from what
//! the IDE already knows (the compiler message's level, `error:` / `[Package Error]` prefixes), shown as a
//! token-colored icon and a left bar, with long lines wrapped under a hanging indent.  Presentation only: the
//! list's items stay the plain text lines, so copying, `get_output` and the tests see exactly what they did.

use super::*;
use ccl::graphics::Canvas;
use ccl::stdctrls::ListBoxStyle;
use std::sync::atomic::{AtomicBool, Ordering};

static WRAP: AtomicBool = AtomicBool::new(true);

static SHOW_ERRORS: AtomicBool = AtomicBool::new(true);
static SHOW_WARNINGS: AtomicBool = AtomicBool::new(true);
static SHOW_INFO: AtomicBool = AtomicBool::new(true);
static COLLAPSE: AtomicBool = AtomicBool::new(true);

/// Which severities the pane shows (errors, warnings, everything else): hidden lines stay in the list (so
/// copying, `get_output` and the line numbers do not change) and are drawn with no height.
pub fn shows(s: Sev) -> bool {
    match s {
        Sev::Error => SHOW_ERRORS.load(Ordering::Relaxed),
        Sev::Warning => SHOW_WARNINGS.load(Ordering::Relaxed),
        _ => SHOW_INFO.load(Ordering::Relaxed),
    }
}

/// 0 errors, 1 warnings, 2 info (info, success and plain lines).
pub fn set_shows(kind: usize, on: bool) {
    let a = match kind {
        0 => &SHOW_ERRORS,
        1 => &SHOW_WARNINGS,
        _ => &SHOW_INFO,
    };
    a.store(on, Ordering::Relaxed);
}

/// Whether identical consecutive lines fold into the first with a count (default on).
pub fn collapse_enabled() -> bool {
    COLLAPSE.load(Ordering::Relaxed)
}

pub fn set_collapse(on: bool) {
    COLLAPSE.store(on, Ordering::Relaxed);
}

/// How many identical lines run from `i` (1 when the next line differs), capped.
pub fn run_length(items: &[String], i: usize) -> usize {
    let Some(first) = items.get(i) else { return 0 };
    items[i..]
        .iter()
        .take(2000)
        .take_while(|t| *t == first)
        .count()
}

pub fn is_repeat(items: &[String], i: usize) -> bool {
    collapse_enabled() && i > 0 && i < items.len() && items[i - 1] == items[i]
}

/// A `file:line[:col]` (or MSVC `file(line,col)`) reference inside a line: (path, line, column; 0 when absent).
/// Reads `src/main.rs:12:5`, `C:\x\y.rs:3`, `./main.go:7:2` and `hello.nim(7, 3)`.
pub fn find_ref(text: &str) -> Option<(String, usize, usize)> {
    // The build-message parsers of lang/diagnostics read gcc/zig/go/MSVC/Nim lines exactly.
    if let Some(m) = crate::lang::diagnostics::parse_build_line(std::path::Path::new(""), text)
        && let Some(f) = m.file
        && m.line > 0
    {
        return Some((f.to_string_lossy().into_owned(), m.line, m.column));
    }
    for raw in
        text.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '<' | '>' | ','))
    {
        let tok = raw.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | ':' | ';'));
        // path(12) / path(12,5): the split on ',' above leaves `path(12` and `5)`; handle the common no-space form first.
        if let Some(open) = tok.find('(') {
            let (path, rest) = tok.split_at(open);
            let nums: Vec<usize> = rest
                .trim_matches(|c| c == '(' || c == ')')
                .split(',')
                .filter_map(|n| n.trim().parse().ok())
                .collect();
            if !path.is_empty() && looks_like_path(path) && !nums.is_empty() {
                return Some((path.to_string(), nums[0], nums.get(1).copied().unwrap_or(0)));
            }
            continue;
        }
        // Trailing `:line` or `:line:col`; whatever precedes is the path (a drive letter's colon stays in it).
        let mut rest = tok;
        let mut nums: Vec<usize> = Vec::new();
        while nums.len() < 2 {
            match rest.rsplit_once(':') {
                Some((head, n)) if n.parse::<usize>().is_ok() && !head.is_empty() => {
                    nums.push(n.parse().unwrap());
                    rest = head;
                }
                _ => break,
            }
        }
        nums.reverse();
        let (path, line, col) = match nums.as_slice() {
            [l, c] => (rest.to_string(), *l, *c),
            [l] => (rest.to_string(), *l, 0),
            _ => continue,
        };
        if line > 0 && looks_like_path(&path) {
            return Some((path, line, col));
        }
    }
    None
}

pub fn looks_like_path(p: &str) -> bool {
    let name = p.rsplit(['/', '\\']).next().unwrap_or(p);
    name.contains('.') && !name.starts_with('.') || p.contains('/') || p.contains('\\')
}

/// Whether long lines wrap (default on).
pub fn wrap_enabled() -> bool {
    WRAP.load(Ordering::Relaxed)
}

pub fn set_wrap(on: bool) {
    WRAP.store(on, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sev {
    Error,
    Warning,
    Info,
    Success,
    Plain,
}

/// The severity of a line: the compiler message's level when there is one, else what the text says.
pub fn classify(text: &str, level: Option<&str>) -> Sev {
    if let Some(l) = level {
        let l = l.to_ascii_lowercase();
        if l.starts_with("error") || l.contains("fatal") {
            return Sev::Error;
        }
        if l.starts_with("warn") {
            return Sev::Warning;
        }
        if l.starts_with("note") || l.starts_with("help") || l.starts_with("info") {
            return Sev::Info;
        }
    }
    let t = text.trim_start();
    let low = t.to_ascii_lowercase();
    if low.starts_with("error")
        || low.contains("[package error]")
        || low.starts_with("fatal")
        || low.contains("build failed")
    {
        Sev::Error
    } else if low.starts_with("warning") || low.contains("[package warning]") {
        Sev::Warning
    } else if low.starts_with("note") || low.starts_with("help") || low.starts_with("info") {
        Sev::Info
    } else if low.starts_with("build succeeded")
        || low.starts_with("finished")
        || low.starts_with("done")
        || low.contains("build ok")
    {
        Sev::Success
    } else {
        Sev::Plain
    }
}

pub fn tone(s: Sev) -> Option<(ccl::styles::tokens::Tone, &'static str)> {
    let sev = ccl::styles::tokens::current().severity;
    match s {
        Sev::Error => Some((sev.error, "circle-x")),
        Sev::Warning => Some((sev.warning, "triangle-alert")),
        Sev::Info => Some((sev.info, "info")),
        Sev::Success => Some((sev.success, "circle-check")),
        Sev::Plain => None,
    }
}

const TEXT_X: i32 = 28;

pub fn lines_of(c: &dyn Canvas, text: &str, font: &Font, width: i32) -> Vec<String> {
    if wrap_enabled() {
        ccl::stdctrls::wrap_text(text, (width - TEXT_X - 6).max(40), c, font)
    } else {
        vec![text.to_string()]
    }
}

/// Makes `lb` draw its lines with severity; `levels` gives a line's compiler level, if it has one.
pub fn install(
    app: &mut App,
    lb: Handle<ListBox>,
    levels: impl Fn(&App, usize) -> Option<String> + 'static,
    ide: ComponentId,
) {
    let _ = ide;
    app[lb].set_style(ListBoxStyle::OwnerDrawVariable);
    let levels = std::rc::Rc::new(levels);
    let measure_levels = levels.clone();
    app[lb].on_measure_item.set(move |_app, sender, c, a| {
        let Some(l) = sender.downcast_ref::<ListBox>() else {
            return;
        };
        let font = l.ctl.font.clone();
        let text = l.items().get(a.index as usize).unwrap_or("").to_string();
        let sev = classify(&text, measure_levels(_app, a.index as usize).as_deref());
        if !shows(sev) || is_repeat(l.items().as_slice(), a.index as usize) {
            a.height = 0;
            return;
        }
        let n = lines_of(c, &text, &font, a.width).len().max(1) as i32;
        let line_h = c.text_height(&font);
        let row = ccl::styles::tokens::current().metrics.row_height;
        a.height = (n * line_h + 2).max(row.min(line_h + 2));
    });
    app[lb].on_draw_item.set(move |app, sender, c, a| {
        let Some(l) = sender.downcast_ref::<ListBox>() else {
            return;
        };
        let font = l.ctl.font.clone();
        let text = l.items().get(a.index as usize).unwrap_or("").to_string();
        let r = a.rect;
        let sev = classify(&text, levels(app, a.index as usize).as_deref());
        let selected = a.state.selected;
        let t = tone(sev);
        if selected {
            c.fill_rect(r, Color::HIGHLIGHT);
        } else if let Some((tn, _)) = t.filter(|_| matches!(sev, Sev::Error | Sev::Warning)) {
            c.fill_rect(r, tn.background);
        }
        let fg = if selected {
            Color::HIGHLIGHT_TEXT
        } else {
            Color::WINDOW_TEXT
        };
        if let Some((tn, icon)) = t {
            if !selected {
                c.fill_rect(Rect::new(r.left, r.top, r.left + 3, r.bottom), tn.icon);
            }
            let col = if selected {
                Color::HIGHLIGHT_TEXT
            } else {
                tn.icon
            };
            if let Some(d) = ccl::icons::find(icon) {
                let img = ccl::icons::render_data(d.data(), 14, col);
                c.draw_image(Point::new(r.left + 8, r.top + 2), &img);
            }
        }
        let line_h = c.text_height(&font);
        for (k, line) in lines_of(c, &text, &font, r.width()).iter().enumerate() {
            let y = r.top + 1 + k as i32 * line_h;
            if y >= r.bottom {
                break;
            }
            c.text_rect(
                Rect::new(r.left + TEXT_X, y, r.right, y + line_h),
                line,
                &font,
                fg,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
        // A folded run of identical lines: the count badge ("x3"), always text.
        let run = if collapse_enabled() {
            run_length(l.items().as_slice(), a.index as usize)
        } else {
            1
        };
        if run > 1 {
            let badge = format!("x{run}");
            let w = c.text_width(&badge, &font) + 10;
            let br = Rect::new(r.right - w - 6, r.top + 2, r.right - 6, r.top + 2 + line_h);
            let tk = ccl::styles::tokens::current();
            c.fill_rect(
                br,
                if selected {
                    Color::HIGHLIGHT_TEXT
                } else {
                    tk.accent
                },
            );
            c.text_rect(
                br,
                &badge,
                &font,
                if selected {
                    Color::HIGHLIGHT
                } else {
                    tk.on_accent
                },
                Alignment::Center,
                TextLayout::Center,
            );
        }
        a.handled = true;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_repeat_is_false_past_the_end() {
        let items = vec!["a".to_string(), "a".to_string()];
        assert!(!is_repeat(&items, 2));
        assert!(!is_repeat(&items, 99));
        assert!(!is_repeat(&[], 0));
    }

    #[test]
    fn run_length_is_zero_past_the_end() {
        let items = vec!["a".to_string()];
        assert_eq!(run_length(&items, 1), 0);
        assert_eq!(run_length(&items, 7), 0);
        assert_eq!(run_length(&items, 0), 1);
    }
    #[test]
    fn severity_comes_from_the_level_then_the_text() {
        assert_eq!(classify("anything", Some("error")), Sev::Error);
        assert_eq!(classify("anything", Some("warning")), Sev::Warning);
        assert_eq!(classify("[Package Error] boom", None), Sev::Error);
        assert_eq!(classify("warning: unused", None), Sev::Warning);
        assert_eq!(classify("Build succeeded", None), Sev::Success);
        assert_eq!(classify("compiling x", None), Sev::Plain);
    }
}

#[cfg(test)]
mod ref_tests {
    use super::*;
    #[test]
    fn file_line_references_are_found_in_every_compiler_shape() {
        assert_eq!(
            find_ref("error[E0425]: oops --> src/main.rs:12:5"),
            Some(("src/main.rs".into(), 12, 5))
        );
        assert_eq!(
            find_ref("at C:\\x\\y.rs:3"),
            Some(("C:\\x\\y.rs".into(), 3, 0))
        );
        assert_eq!(
            find_ref("./main.go:7:2: undefined: x"),
            Some(("./main.go".into(), 7, 2))
        );
        assert_eq!(
            find_ref("src\\hello.nim(7, 3) Error: bad"),
            Some(("src\\hello.nim".into(), 7, 3))
        );
        assert_eq!(
            find_ref("hello.c(12) : error C2065"),
            Some(("hello.c".into(), 12, 0))
        );
        assert_eq!(find_ref("Compiling foo v0.1.0"), None);
        assert_eq!(find_ref("took 12:30"), None);
    }
}
