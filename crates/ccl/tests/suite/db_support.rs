//! Helpers shared by the `db_*` dataset tests.
#![cfg(feature = "db")]

use ccl::db;
use ccl::prelude::*;

pub(crate) fn temp(name: &str, text: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ccl_db1_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p
}

/// A form loaded from `rfm`, shown and idled.
pub(crate) fn form(app: &mut App, rfm: &str) -> ComponentId {
    let f = app.create_form::<Form>();
    let r = ccl::rfm::load_into(app, f, rfm).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    app.show_form(f);
    app.idle();
    app.idle();
    f.id()
}

pub(crate) fn texts(app: &App, ds: ComponentId, field: &str) -> Vec<String> {
    let core = db::data_set(app, ds).unwrap();
    let i = core.field_index(field).unwrap();
    core.records().map(|r| r.values[i].display()).collect()
}

pub(crate) const PEOPLE: &str = "object Form1: Form
  object People: MemDataSet
    FieldDefs = <
      item
        Name = 'id'
        DataType = ftInteger
      end
      item
        Name = 'name'
        Required = True
      end
      item
        Name = 'age'
        DataType = ftInteger
      end>
    Active = True
  end
  object S: DataSource
    DataSet = People
  end
  object NameEdit: Edit
    DataSource = S
    DataField = 'name'
  end
end
";

pub(crate) fn add_people(app: &mut App, ds: ComponentId) {
    for (id, name, age) in [
        (1, "Ada", 36),
        (2, "Grace", 85),
        (3, "Linus", 21),
        (4, "Alan", 41),
    ] {
        db::append_record(
            app,
            ds,
            &[Some(id.into()), Some(name.into()), Some(age.into())],
        )
        .unwrap();
    }
}
