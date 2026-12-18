use super::*;

#[test]
pub fn lines_map_across_a_diff() {
    // old: a b c d; new: a X Y c d (b became X Y).
    let h = diff::diff_texts("a\nb\nc\nd\n", "a\nX\nY\nc\nd\n");
    assert_eq!(map_line(&h, 0, true), 0);
    assert_eq!(map_line(&h, 1, true), 1);
    assert_eq!(map_line(&h, 2, true), 3);
    assert_eq!(map_line(&h, 3, false), 2);
    assert_eq!(map_line(&h, 4, false), 3);
    let b = bars(&[(1, ChangeKind::Modified), (3, ChangeKind::Deleted)]);
    assert_eq!(b.gutter[0].glyph, GutterGlyph::Bar);
    assert_eq!(b.gutter[1].glyph, GutterGlyph::Wedge);
    assert_eq!(truncate("Ada Lovelace-Byron", 8), "Ada Lov\u{2026}");
}

// Ticket id of the original fix: feat a18
#[test]
fn a_discard_of_untracked_files_keeps_the_deleted_count_message() {
    assert_eq!(
        summarize("restore", "Deleted 2 untracked file(s)."),
        "Deleted 2 untracked file(s)."
    );
}
