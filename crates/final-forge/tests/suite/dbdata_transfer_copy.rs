//! Copying a table with its rows to another connection (the designer's copy).

use crate::support_ff_ide_a_d_sqltools::{BASE, app, count, db, target};
use final_forge::designer::ide::features::dbdesigner::copy;

#[test]
fn a_table_is_copied_to_another_connection_with_its_rows() {
    final_forge::register_languages();
    let (a, da) = db("copy_a", BASE);
    let (b, db_) = db("copy_b", "CREATE TABLE other (x integer);");
    let mut app = app();
    let (ta, tb) = (target(&mut app, "A", &a), target(&mut app, "B", &b));
    let n = copy::copy_now(&mut app, &ta, "people", &tb, "people_copy").expect("the copy");
    assert_eq!(n, 3);
    let after = target(&mut app, "B", &b);
    let t = after
        .schema
        .table("people_copy")
        .expect("the table is there");
    assert_eq!(t.columns.len(), 4);
    assert_eq!(t.primary_key, ["id"]);
    assert_eq!(count(&mut app, &b, "UPDATE people_copy SET id = id"), 3);
    assert_eq!(
        count(
            &mut app,
            &b,
            "UPDATE people_copy SET id = id WHERE name = 'Grace' AND email = 'grace@example.com' AND born = 1906"
        ),
        1
    );
    assert_eq!(
        count(
            &mut app,
            &b,
            "UPDATE people_copy SET id = id WHERE email IS NULL"
        ),
        1,
        "a NULL stays NULL"
    );
    // A name taken is refused, and the source is untouched.
    assert!(copy::copy_now(&mut app, &ta, "people", &after, "people_copy").is_err());
    assert_eq!(count(&mut app, &a, "UPDATE people SET id = id"), 3);
    for d in [da, db_] {
        let _ = std::fs::remove_dir_all(d);
    }
}
