use serde_json::{Value, json};

pub(super) fn evaluate(expression: &str) -> Option<Value> {
    let (reference, name, named, indexed) = match expression {
        "large" => (200, "LargeCollection", 2, 10_000),
        "records" => (201, "Records", 0, 2),
        "pixels" => (202, "GrayPixels16x16", 0, 256),
        _ => return None,
    };
    Some(
        json!({ "result": name, "type": name, "variablesReference": reference,
        "namedVariables": named, "indexedVariables": indexed, "evaluateName": expression }),
    )
}

pub(super) fn variables(args: &Value) -> Option<Result<Value, &'static str>> {
    let reference = args["variablesReference"].as_i64()?;
    let total = match reference {
        200 => 10_000,
        201 => 2,
        202 => 256,
        300 | 301 => 2,
        _ => return None,
    };
    let Some(count) = args["count"].as_u64().filter(|n| *n > 0 && *n <= 1000) else {
        return Some(Err("Fixture requires a bounded variable request (1..1000)"));
    };
    let start = args["start"].as_u64().unwrap_or(0);
    let filter = args["filter"].as_str();
    let mixed = reference == 200 && filter.is_none();
    let named = filter == Some("named") || reference >= 300;
    let total = if reference >= 300 && filter == Some("indexed") {
        0
    } else if mixed {
        total + 2
    } else if named && reference < 300 {
        if reference == 200 { 2 } else { 0 }
    } else {
        total
    };
    let vars: Vec<Value> = (start..start.saturating_add(count).min(total)).map(|i| {
        if named || (mixed && i < 2) {
            let (name, value, ty) = if reference == 200 {
                if i == 0 { ("length", "10000".to_string(), "usize") } else { ("kind", "sample".to_string(), "str") }
            } else if i == 0 {
                ("name", format!("record-{}", reference - 300), "str")
            } else {
                ("score", (reference - 290).to_string(), "i32")
            };
            json!({ "name": name, "value": value, "type": ty, "variablesReference": 0 })
        } else if reference == 201 {
            json!({ "name": format!("[{i}]"), "value": "Record", "type": "Record", "variablesReference": 300+i, "namedVariables": 2, "indexedVariables": 0 })
        } else {
            let i = if mixed { i - 2 } else { i };
            json!({ "name": format!("[{i}]"), "value": i.to_string(), "type": if reference == 202 { "u8" } else { "i32" }, "variablesReference": 0 })
        }
    }).collect();
    Some(Ok(json!({ "variables": vars })))
}
