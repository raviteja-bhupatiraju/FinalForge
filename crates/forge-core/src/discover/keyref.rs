//! The keyboard reference (Help > Keyboard Shortcuts): a page made from
//! the live key mappings, searchable and printable.

/// One command and its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyRow {
    /// `File`, `Debug`, `Git` (the menu, or a palette name's first part).
    pub category: String,
    /// `Save As`.
    pub command: String,
    /// `Shift+Ctrl+S` (empty: none).
    pub key: String,
}

/// A command palette name (`File: Save As`, `View: Tool Windows:
/// Outline`) as `(category, command)`.
pub fn split_name(name: &str) -> (String, String) {
    match name.split_once(": ") {
        Some((c, rest)) => (c.trim().to_string(), rest.trim().to_string()),
        None => ("General".to_string(), name.trim().to_string()),
    }
}

/// The rows grouped by category (in first-seen order), keyed rows first
/// within a category when `keyed_first`.
pub fn group(rows: &[KeyRow], keyed_first: bool) -> Vec<(String, Vec<&KeyRow>)> {
    let mut out: Vec<(String, Vec<&KeyRow>)> = Vec::new();
    for r in rows {
        match out.iter_mut().find(|(c, _)| *c == r.category) {
            Some((_, v)) => v.push(r),
            None => out.push((r.category.clone(), vec![r])),
        }
    }
    if keyed_first {
        for (_, v) in &mut out {
            v.sort_by_key(|r| r.key.is_empty());
        }
    }
    out
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The page: a filter box, one table per category, keys as `<kbd>`.
/// Light and dark, and prints without the filter.
pub fn html(title: &str, rows: &[KeyRow], note: &str) -> String {
    html_with(title, rows, note, false)
}

/// [`html`], and with `print` the browser's print dialog opens as the
/// page loads (Help > Print Keyboard Shortcuts).  The page always has a
/// Print button; printing leaves out the filter and the buttons and
/// puts the categories in two columns on paper.
pub fn html_with(title: &str, rows: &[KeyRow], note: &str, print: bool) -> String {
    let mut body = String::new();
    for (cat, rs) in group(rows, true) {
        body.push_str(&format!("<section><h2>{}</h2><table>\n", esc(&cat)));
        for r in rs {
            let key = if r.key.is_empty() {
                "<span class=\"none\">no key</span>".to_string()
            } else {
                // A chord's strokes are separated by a blank: `Ctrl+K Ctrl+C`.
                r.key
                    .split(' ')
                    .map(|stroke| {
                        stroke
                            .split('+')
                            .map(|k| format!("<kbd>{}</kbd>", esc(k)))
                            .collect::<Vec<_>>()
                            .join("+")
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            body.push_str(&format!(
                "<tr><td>{}</td><td class=\"k\">{key}</td></tr>\n",
                esc(&r.command)
            ));
        }
        body.push_str("</table></section>\n");
    }
    format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>{t}</title>
<style>
:root {{ --bg:#ffffff; --fg:#1f2328; --dim:#656d76; --line:#d0d7de; --kbd:#f6f8fa; --accent:#b7410e; }}
@media (prefers-color-scheme: dark) {{ :root {{ --bg:#0d1117; --fg:#e6edf3; --dim:#8d96a0; --line:#30363d; --kbd:#161b22; --accent:#f0883e; }} }}
body {{ background:var(--bg); color:var(--fg); font:15px/1.5 system-ui, "Segoe UI", sans-serif; margin:0 auto; max-width:980px; padding:16px; }}
h1 {{ font-size:1.6em; margin:.2em 0; }} h1 span {{ color:var(--accent); }}
p.note {{ color:var(--dim); margin-top:0; }}
#q {{ width:100%; box-sizing:border-box; font-size:1em; padding:8px 10px; border:1px solid var(--line); border-radius:6px; background:var(--bg); color:var(--fg); margin:8px 0 12px; }}
.cols {{ columns: 2 420px; column-gap: 28px; }}
section {{ break-inside: avoid; margin-bottom: 14px; }}
h2 {{ font-size:1.05em; border-bottom:1px solid var(--line); margin:.4em 0 .2em; padding-bottom:2px; }}
table {{ width:100%; border-collapse:collapse; }}
td {{ padding:2px 0; vertical-align:top; }} td.k {{ text-align:right; white-space:nowrap; padding-left:12px; }}
kbd {{ background:var(--kbd); border:1px solid var(--line); border-bottom-width:2px; border-radius:4px; padding:0 5px; font:12px ui-monospace, Consolas, monospace; }}
.none {{ color:var(--dim); font-size:.85em; }}
#print {{ float:right; font:inherit; padding:4px 12px; border:1px solid var(--line); border-radius:6px; background:var(--kbd); color:var(--fg); cursor:pointer; }}
@media print {{ #q, p.note, #print {{ display:none; }} body {{ max-width:none; font-size:11px; padding:0; }} h1 {{ font-size:1.3em; }} kbd {{ border-bottom-width:1px; }} @page {{ margin:12mm; }} }}
</style></head>
<body>
<button id="print" onclick="window.print()" title="Print this page or save it as a PDF">Print</button>
<h1><span>Final Forge</span> {t}</h1>
<p class="note">{n}</p>
<input id="q" placeholder="Filter: a command or a key (ctrl+s, debug, F5)" autofocus>
<div class="cols">
{body}</div>
<script>
const q = document.getElementById('q');
q.addEventListener('input', () => {{
  const words = q.value.toLowerCase().split(/\s+/).filter(w => w);
  for (const s of document.querySelectorAll('section')) {{
    let any = false;
    const cat = s.querySelector('h2').textContent.toLowerCase();
    for (const tr of s.querySelectorAll('tr')) {{
      const t = (cat + ' ' + tr.textContent).toLowerCase().replace(/\s*\+\s*/g, '+');
      const ok = words.every(w => t.includes(w));
      tr.style.display = ok ? '' : 'none';
      any = any || ok;
    }}
    s.style.display = any ? '' : 'none';
  }}
}});
{autoprint}</script>
</body></html>
"#,
        t = esc(title),
        n = esc(note),
        autoprint = if print {
            "window.addEventListener('load', () => setTimeout(() => window.print(), 300));\n"
        } else {
            ""
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_group_by_category_and_the_page_shows_keys() {
        assert_eq!(
            split_name("File: Save As"),
            ("File".into(), "Save As".into())
        );
        assert_eq!(
            split_name("View: Tool Windows: Outline"),
            ("View".into(), "Tool Windows: Outline".into())
        );
        assert_eq!(split_name("Peek"), ("General".into(), "Peek".into()));
        let rows = vec![
            KeyRow {
                category: "File".into(),
                command: "Close All".into(),
                key: String::new(),
            },
            KeyRow {
                category: "File".into(),
                command: "Save".into(),
                key: "Ctrl+S".into(),
            },
            KeyRow {
                category: "Run".into(),
                command: "Run <it>".into(),
                key: "F9".into(),
            },
            KeyRow {
                category: "Edit".into(),
                command: "Format".into(),
                key: "Ctrl+K Ctrl+D".into(),
            },
        ];
        let g = group(&rows, true);
        assert_eq!(g.len(), 3);
        assert_eq!(g[0].1[0].command, "Save", "keyed rows first");
        let page = html("Keyboard Shortcuts", &rows, "From your key mappings.");
        assert!(page.contains("<kbd>Ctrl</kbd>+<kbd>S</kbd>"));
        assert!(page.contains("Run &lt;it&gt;"));
        assert!(page.contains("<h2>Run</h2>"));
        assert!(
            page.contains("<kbd>Ctrl</kbd>+<kbd>K</kbd> <kbd>Ctrl</kbd>+<kbd>D</kbd>"),
            "a chord"
        );
        assert!(
            page.contains("window.print()") && !page.contains("setTimeout"),
            "a Print button, no automatic print"
        );
        assert!(
            html_with("Keys", &rows, "", true).contains("setTimeout(() => window.print()"),
            "the print dialog opens when asked"
        );
    }
}
