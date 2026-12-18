//! Column statistics (profiling).

use crate::support_ff_ide_a_d_dbdata::{big, dir, open};
use final_forge::dbdata::Db;
use final_forge::dbdata::profile::profile_column;
use final_forge::sqlrun::result::ColKind;

// ---- statistics ---------------------------------------------------------------------------------

#[test]
fn a_column_is_profiled() {
    final_forge::register_languages();
    let d = dir("profile");
    let mut db = open(&d.join("a.db"));
    big(&mut db);
    db.exec("UPDATE big SET v = NULL WHERE id <= 100").unwrap();
    let s = profile_column(&mut db, "big", "v", ColKind::Number, None).unwrap();
    assert_eq!((s.rows, s.nulls, s.distinct), (10_000, 100, 9_900));
    assert_eq!(s.min.as_deref(), Some("202"));
    assert_eq!(s.max.as_deref(), Some("20000"));
    assert!(
        (s.mean.unwrap() - (202..=20_000).step_by(2).sum::<i64>() as f64 / 9_900.0).abs() < 1e-6
    );
    assert_eq!(s.histogram.len(), 10);
    assert_eq!(
        s.histogram.iter().map(|h| h.1).sum::<u64>(),
        9_900,
        "every value is in a range"
    );
    assert!(!s.is_unique(), "NULLs and all");
    assert_eq!(s.top.len(), 10);
    let id = profile_column(&mut db, "big", "id", ColKind::Number, None).unwrap();
    assert!(id.is_unique());
    let g = profile_column(&mut db, "big", "grp", ColKind::Text, None).unwrap();
    assert_eq!(g.distinct, 7);
    assert_eq!((g.min_len, g.max_len), (Some(2), Some(2)));
    assert_eq!(
        g.top[0].1, 1429,
        "the most frequent group: the residues 1 to 4 have 1429 rows"
    );
    assert!(g.histogram.is_empty());
    let sampled = profile_column(&mut db, "big", "id", ColKind::Number, Some(500)).unwrap();
    assert!(sampled.sampled && sampled.rows == 500 && sampled.max.as_deref() == Some("500"));
    assert!(g.text().contains("most frequent"));
    let _ = std::fs::remove_dir_all(d);
}
