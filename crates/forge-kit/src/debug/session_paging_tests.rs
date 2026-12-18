use super::*;
use std::io::BufReader;

#[test]
fn paging_requests_preserve_filter_offsets_and_nonzero_bounds_on_the_wire() {
    let (requests, writer) = std::io::pipe().unwrap();
    let (reader, _responses) = std::io::pipe().unwrap();
    let client = super::super::dap::DapClient::connect(reader, writer, Box::new(|| {}));
    let config = crate::debug::tests::config(std::path::Path::new("/p/main.rs"));
    let mut session = DebugSession::with_client(client, config, Vec::new());
    let mut requests = BufReader::new(requests);
    let initialize = super::super::dap::read_message(&mut requests)
        .unwrap()
        .unwrap();
    assert_eq!(initialize["arguments"]["supportsVariablePaging"], true);
    for (filter, start, count) in [
        (Some("indexed"), 900, 100),
        (Some("named"), 2, 7),
        (None, 0, 0),
    ] {
        session.variables_page(200, filter, start, count, 42);
        let request = super::super::dap::read_message(&mut requests)
            .unwrap()
            .unwrap();
        assert_eq!(request["command"], "variables");
        assert_eq!(request["arguments"]["variablesReference"], 200);
        assert_eq!(request["arguments"]["filter"], json!(filter));
        assert_eq!(request["arguments"]["start"], start);
        assert_eq!(request["arguments"]["count"], count.max(1));
        let mut events = Vec::new();
        session.handle(
            DapMessage::Response {
                request_seq: request["seq"].as_i64().unwrap(),
                command: "variables".into(),
                success: false,
                message: Some("retry later".into()),
                body: Value::Null,
            },
            &mut events,
        );
        assert_eq!(
            events,
            vec![SessionEvent::VariablesFailed {
                tag: 42,
                message: "retry later".into()
            }]
        );
    }
}

#[test]
fn variable_counts_preserve_zero_unknown_and_large_counts() {
    for (named, indexed) in [(None, None), (Some(0), Some(10_000)), (Some(2), Some(0))] {
        let value = Variable::from_json(
            &json!({ "name": "items", "value": "collection", "variablesReference": 200,
            "namedVariables": named, "indexedVariables": indexed }),
            "value",
        );
        assert_eq!(
            (value.named_variables, value.indexed_variables),
            (named, indexed)
        );
    }
}
