use super::pure::*;
use crate::nav::SymbolNode;
use ccl::extra::{TextPos, TextRange};
use std::path::{Path, PathBuf};

fn p(line: usize, col: usize) -> TextPos {
    TextPos::new(line, col)
}

fn sym(kind: &str, at: TextPos, children: Vec<SymbolNode>) -> SymbolNode {
    SymbolNode {
        name: "n".into(),
        kind: kind.into(),
        at,
        start: at,
        end: at,
        children,
        ..Default::default()
    }
}

#[test]
fn members_are_every_symbol_but_lets_in_order() {
    let tree = vec![
        sym("struct", p(10, 4), vec![sym("field", p(11, 4), vec![])]),
        sym("fn", p(2, 3), vec![sym("let", p(3, 8), vec![])]),
    ];
    assert_eq!(member_starts(&tree), vec![p(2, 3), p(10, 4), p(11, 4)]);
}

#[test]
fn stepping_stops_at_the_ends_unless_it_wraps() {
    let at = [p(1, 0), p(5, 2), p(9, 0)];
    assert_eq!(step(&at, p(5, 2), true, false), Some(p(9, 0)));
    assert_eq!(step(&at, p(5, 2), false, false), Some(p(1, 0)));
    assert_eq!(step(&at, p(9, 0), true, false), None);
    assert_eq!(step(&at, p(1, 0), false, false), None);
    assert_eq!(step(&at, p(9, 0), true, true), Some(p(1, 0)));
    assert_eq!(step(&at, p(1, 0), false, true), Some(p(9, 0)));
    // Between two members, and the only one the caret is on.
    assert_eq!(step(&at, p(6, 0), true, false), Some(p(9, 0)));
    assert_eq!(step(&at, p(6, 0), false, false), Some(p(5, 2)));
    assert_eq!(step(&[p(1, 0)], p(1, 0), true, true), None);
}

#[test]
fn usage_starts_sort_and_dedup() {
    let r = |l, c| TextRange::new(p(l, c), p(l, c + 2));
    assert_eq!(
        range_starts([r(4, 1), r(1, 1), r(4, 1)]),
        vec![p(1, 1), p(4, 1)]
    );
}

#[test]
fn recent_files_lead_with_the_latest_and_skip_the_current_and_missing() {
    let mut recent = RecentFiles::default();
    for f in ["a.rs", "b.rs", "c.rs", "a.rs"] {
        recent.touch(Path::new(f));
    }
    let open = [PathBuf::from("d.rs"), PathBuf::from("b.rs")];
    let list = recent.list(Some(Path::new("a.rs")), &open, |p| p != Path::new("c.rs"));
    assert_eq!(list, vec![PathBuf::from("b.rs"), PathBuf::from("d.rs")]);
    recent.clear();
    assert!(recent.list(None, &[], |_| true).is_empty());
}

#[test]
fn recent_files_keep_at_most_fifty() {
    let mut recent = RecentFiles::default();
    for i in 0..80 {
        recent.touch(Path::new(&format!("f{i}.rs")));
    }
    let list = recent.list(None, &[], |_| true);
    assert_eq!(list.len(), 50);
    assert_eq!(list[0], PathBuf::from("f79.rs"));
}

#[test]
#[allow(deprecated)]
fn hierarchy_rows_name_the_relation_and_detail() {
    let item = |detail: Option<&str>| lsp_types::TypeHierarchyItem {
        name: "Shape".into(),
        kind: lsp_types::SymbolKind::INTERFACE,
        tags: None,
        detail: detail.map(String::from),
        uri: "file:///x.rs".parse().unwrap(),
        range: Default::default(),
        selection_range: Default::default(),
        data: None,
    };
    assert_eq!(
        hierarchy_label("Supertype", &item(Some("trait"))),
        "Supertype  Shape  (trait)"
    );
    assert_eq!(hierarchy_label("Subtype", &item(None)), "Subtype  Shape");
    assert_eq!(
        hierarchy_label("Subtype", &item(Some(""))),
        "Subtype  Shape"
    );
}
