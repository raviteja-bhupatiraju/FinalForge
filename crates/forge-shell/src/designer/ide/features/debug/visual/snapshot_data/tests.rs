use super::*;

fn context() -> Context {
    Context {
        source: "records".into(),
        expression: true,
        start: 0,
        count: PAGE_SIZE,
        thread: Some(1),
        frame: "main".into(),
        path: "main.rs".into(),
        depth: 0,
        line: 1,
        epoch: 1,
    }
}

fn var(name: &str, value: &str) -> Variable {
    Variable {
        name: name.into(),
        value: value.into(),
        reference: 99,
        type_name: None,
        evaluate_name: None,
        memory_reference: None,
        named_variables: None,
        indexed_variables: None,
    }
}

fn capture(
    context: Context,
    vars: &[Variable],
    fields: &HashMap<usize, Vec<Variable>>,
) -> Result<Snapshot, String> {
    let table = super::super::data::table(vars, fields);
    Snapshot::capture(context, vars, fields, &table.columns)
}

#[test]
fn snapshot_compares_exact_strings_presence_and_row_identity() {
    let before = capture(
        context(),
        &[var("same", "9007199254740992"), var("removed", "old")],
        &HashMap::from([(0, vec![var("gone", ""), var("text", "a,\"b\"\nnext")])]),
    )
    .unwrap();
    let mut after_context = context();
    after_context.epoch = 2;
    after_context.line = 5;
    let after = capture(
        after_context,
        &[var("added", "new"), var("same", "9007199254740993")],
        &HashMap::from([(1, vec![var("new", ""), var("text", "a,\"b\"\nnext")])]),
    )
    .unwrap();
    let result = before.compare(&after).unwrap();
    let cells: Vec<_> = result
        .rows
        .iter()
        .map(|r| {
            (
                r[0].as_str(),
                r[1].as_str(),
                r[2].as_str(),
                r[3].as_str(),
                r[4].as_str(),
            )
        })
        .collect();
    assert_eq!(
        cells,
        [
            ("added", "Value", "added", "", "new"),
            ("removed", "Value", "removed", "old", ""),
            (
                "same",
                "Value",
                "changed",
                "9007199254740992",
                "9007199254740993"
            ),
            ("same", "Field: gone", "removed", "", ""),
            ("same", "Field: new", "added", "", ""),
            (
                "same",
                "Field: text",
                "unchanged",
                "a,\"b\"\nnext",
                "a,\"b\"\nnext"
            ),
        ]
    );
    assert!(super::super::data::csv(&result).contains("\"a,\"\"b\"\"\nnext\""));
}

#[test]
fn snapshot_rejects_ambiguous_keys_and_oversized_strings_without_truncation() {
    assert!(
        capture(
            context(),
            &[var("same", "a"), var("same", "b")],
            &HashMap::new()
        )
        .is_err()
    );
    assert!(
        capture(
            context(),
            &[var("row", "a")],
            &HashMap::from([(0, vec![var("same", "a"), var("same", "b")])])
        )
        .is_err()
    );
    assert!(
        capture(
            context(),
            &[var("row", &"x".repeat(MAX_BYTES))],
            &HashMap::new()
        )
        .is_err()
    );
    assert!(
        capture(
            context(),
            &(0..129)
                .map(|i| var(&i.to_string(), "a"))
                .collect::<Vec<_>>(),
            &HashMap::new()
        )
        .is_err()
    );
    assert!(
        capture(
            context(),
            &[var("row", "a")],
            &HashMap::from([(0, (0..33).map(|i| var(&i.to_string(), "v")).collect())])
        )
        .is_err()
    );
    let accepted = "x".repeat(MAX_BYTES - 100);
    let snapshot = capture(context(), &[var("row", &accepted)], &HashMap::new()).unwrap();
    assert_eq!(snapshot.rows["row"][&None], accepted);
}

#[test]
fn snapshot_refuses_different_source_range_and_stop_context() {
    let old = capture(context(), &[var("row", "a")], &HashMap::new()).unwrap();
    let mut cases = Vec::new();
    let mut c = context();
    c.source = "other".into();
    cases.push(c);
    let mut c = context();
    c.start = 128;
    cases.push(c);
    let mut c = context();
    c.count = 64;
    cases.push(c);
    let mut c = context();
    c.thread = Some(2);
    cases.push(c);
    let mut c = context();
    c.frame = "callee".into();
    cases.push(c);
    let mut c = context();
    c.path = "other.rs".into();
    cases.push(c);
    let mut c = context();
    c.depth = 1;
    cases.push(c);
    for c in cases {
        assert!(
            old.compare(&capture(c, &[var("row", "a")], &HashMap::new()).unwrap())
                .is_err()
        );
    }
    let mut c = context();
    c.expression = false;
    let old = capture(c.clone(), &[var("row", "a")], &HashMap::new()).unwrap();
    c.epoch = 2;
    assert!(
        old.compare(&capture(c, &[var("row", "a")], &HashMap::new()).unwrap())
            .is_err()
    );
}

#[test]
fn snapshot_refuses_row_with_more_than_max_fields() {
    let vars = [var("a", "v")];
    let fields = HashMap::from([(
        0,
        (0..=MAX_FIELDS)
            .map(|i| var(&format!("f{i}"), "v"))
            .collect::<Vec<_>>(),
    )]);
    let error = capture(context(), &vars, &fields).err().unwrap();
    assert!(error.contains("more than 32 fields"), "{error}");
}

#[test]
fn snapshot_refuses_hidden_columns_and_comparison_expansion_over_byte_limit() {
    let vars = [var("a", "v"), var("b", "v")];
    let fields = HashMap::from([
        (0, (0..17).map(|i| var(&format!("field{i}"), "v")).collect()),
        (
            1,
            (17..34).map(|i| var(&format!("field{i}"), "v")).collect(),
        ),
    ]);
    assert!(capture(context(), &vars, &fields).is_err());
    let vars = [var(&"n".repeat(200_000), "v")];
    let fields = HashMap::from([(0, (0..32).map(|i| var(&i.to_string(), "v")).collect())]);
    let old = capture(context(), &vars, &fields).unwrap();
    let current = capture(context(), &vars, &fields).unwrap();
    assert!(old.compare(&current).is_err());
}
