//! Links between the two help sets.
//!
//! The pages name each other as if they were one folder (`data-access.markdown` from a
//! guide, `../components/Button.html` from a class page).  The sets are separate sites, so
//! after a page is rendered every relative `href` is resolved; one that names a page of the
//! other set is rewritten to reach it (`ccl/...` from the Final Forge help, `../...` from
//! the CCL documentation).

use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Set {
    Ide,
    Ccl,
}

fn resolve(page_rel: &str, link: &str) -> String {
    let mut segs: Vec<&str> = page_rel.split('/').collect();
    segs.pop();
    for part in link.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                segs.pop();
            }
            s => segs.push(s),
        }
    }
    segs.join("/")
}

pub fn fix(
    html: &str,
    page_rel: &str,
    here: Set,
    ide: &HashSet<String>,
    ccl: &HashSet<String>,
) -> String {
    let root = "../".repeat(page_rel.matches('/').count());
    let pat = " href=\"";
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(i) = rest.find(pat) {
        out.push_str(&rest[..i + pat.len()]);
        let after = &rest[i + pat.len()..];
        let Some(end) = after.find('"') else {
            rest = after;
            break;
        };
        let link = &after[..end];
        out.push_str(&fixed(link, page_rel, &root, here, ide, ccl));
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

fn fixed(
    link: &str,
    page_rel: &str,
    root: &str,
    here: Set,
    ide: &HashSet<String>,
    ccl: &HashSet<String>,
) -> String {
    if link.is_empty() || link.starts_with('#') || link.contains(':') {
        return link.to_string();
    }
    let (path, frag) = match link.split_once('#') {
        Some((p, f)) => (p, format!("#{f}")),
        None => (link, String::new()),
    };
    let n = resolve(page_rel, path);
    match here {
        Set::Ide => {
            if ide.contains(&n) || !(ccl.contains(&n) || n.starts_with("components/")) {
                link.to_string()
            } else {
                format!("{root}ccl/{n}{frag}")
            }
        }
        Set::Ccl => {
            if ccl.contains(&n) || !ide.contains(&n) {
                link.to_string()
            } else {
                format!("{root}../{n}{frag}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_links_to_the_other_set() {
        let ide: HashSet<String> = [
            "guides/first-run.html".to_string(),
            "index.html".to_string(),
        ]
        .into();
        let ccl: HashSet<String> = [
            "guides/charts.html".to_string(),
            "components/Button.html".to_string(),
        ]
        .into();
        let h = "<a href=\"charts.html#x\">c</a> <a href=\"first-run.html\">f</a> <a href=\"../components/Button.html#Caption\">b</a> <a href=\"https://x.org\">w</a>";
        assert_eq!(
            fix(h, "guides/a.html", Set::Ide, &ide, &ccl),
            "<a href=\"../ccl/guides/charts.html#x\">c</a> <a href=\"first-run.html\">f</a> <a href=\"../ccl/components/Button.html#Caption\">b</a> <a href=\"https://x.org\">w</a>"
        );
        assert_eq!(
            fix(h, "guides/b.html", Set::Ccl, &ide, &ccl),
            "<a href=\"charts.html#x\">c</a> <a href=\"../../guides/first-run.html\">f</a> <a href=\"../components/Button.html#Caption\">b</a> <a href=\"https://x.org\">w</a>"
        );
    }
}
