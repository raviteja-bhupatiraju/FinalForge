//! Anthropic's Messages API: the chat's history (OpenAI style) and tools
//! as a `POST /v1/messages` body with streaming, tool use and prompt
//! caching (`cache_control` on the tools and the system prompt, and on the
//! newest message so the conversation so far is cached too).

use serde_json::{Value, json};

/// The API version header value.
pub const VERSION: &str = "2023-06-01";

/// The models Options offers for Anthropic (most capable first).
pub const MODELS: &[&str] = &[
    "claude-opus-5-5",
    "claude-sonnet-5-5",
    "claude-haiku-5-5",
    "claude-fable-5-2",
    "claude-fable-5-1",
];

/// Models that take the server-side refusal fallback (`fallbacks:
/// "default"`, beta `server-side-fallback-2026-07-01`).
pub fn takes_fallbacks(model: &str) -> bool {
    matches!(
        model,
        "claude-fable-5-2"
            | "claude-fable-5-1"
            | "claude-opus-5-5"
            | "claude-opus-5"
            | "claude-sonnet-5-5"
    )
}

/// Models whose thinking blocks are bound to the conversation prefix: they take the
/// binding controls (`thinking.block_binding`).
pub fn takes_binding_controls(model: &str) -> bool {
    takes_fallbacks(model) || matches!(model, "claude-haiku-5-5" | "claude-fable-5-2")
}

/// The beta header the body needs (`None`: none): the values the model takes, joined by commas.
pub fn beta_header(model: &str) -> Option<String> {
    let mut betas = Vec::new();
    if takes_fallbacks(model) {
        betas.push("server-side-fallback-2026-07-01");
    }
    if takes_binding_controls(model) {
        betas.push("thinking-binding-controls-2026-08-01");
    }
    (!betas.is_empty()).then(|| betas.join(","))
}

/// The request body.  `messages` are OpenAI-style (`system`, `user`,
/// `assistant` with `tool_calls`, `tool`); `tools` OpenAI function
/// definitions.
pub fn request_body(
    model: &str,
    max_tokens: u32,
    messages: &[Value],
    tools: &[Value],
    stream: bool,
) -> Value {
    let mut system = Vec::new();
    let mut out: Vec<Value> = Vec::new();
    for m in messages {
        let role = m.get("role").and_then(Value::as_str).unwrap_or_default();
        let text = m.get("content").and_then(Value::as_str).unwrap_or_default();
        match role {
            "system" => system.push(text.to_string()),
            "user" => push(
                &mut out,
                "user",
                vec![json!({"type": "text", "text": text})],
            ),
            "assistant" => {
                let blocks = match m.get("_anthropic").and_then(Value::as_array) {
                    // Its own blocks, unchanged (thinking blocks included).
                    Some(b) if !b.is_empty() => b.clone(),
                    _ => {
                        let mut b = Vec::new();
                        if !text.is_empty() {
                            b.push(json!({"type": "text", "text": text}));
                        }
                        for c in m
                            .get("tool_calls")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                        {
                            let args = c.pointer("/function/arguments").map_or(json!({}), |a| {
                                match a.as_str() {
                                    Some(s) => serde_json::from_str(s).unwrap_or(json!({})),
                                    None => a.clone(),
                                }
                            });
                            b.push(json!({"type": "tool_use", "id": c.get("id").and_then(Value::as_str).unwrap_or_default(), "name": c.pointer("/function/name").and_then(Value::as_str).unwrap_or_default(), "input": args}));
                        }
                        b
                    }
                };
                if !blocks.is_empty() {
                    push(&mut out, "assistant", blocks);
                }
            }
            "tool" => {
                let mut r = json!({"type": "tool_result", "tool_use_id": m.get("tool_call_id").and_then(Value::as_str).unwrap_or_default(), "content": text});
                if text.starts_with("Error: ") {
                    r["is_error"] = json!(true);
                }
                // All results of one turn go in one user message.
                push(&mut out, "user", vec![r]);
            }
            _ => {}
        }
    }
    // The newest message is a cache breakpoint: the next round reads the
    // conversation so far from the cache.
    if let Some(last) = out
        .last_mut()
        .and_then(|m| m.get_mut("content"))
        .and_then(Value::as_array_mut)
        .and_then(|c| c.last_mut())
        && last.is_object()
        && last.get("type").and_then(Value::as_str) != Some("thinking")
    {
        last["cache_control"] = json!({"type": "ephemeral"});
    }
    let mut body = json!({"model": model, "max_tokens": max_tokens, "messages": out});
    if stream {
        body["stream"] = json!(true);
    }
    if !system.is_empty() {
        body["system"] = json!([{"type": "text", "text": system.join("\n\n"), "cache_control": {"type": "ephemeral"}}]);
    }
    if !tools.is_empty() {
        let mut ts: Vec<Value> = tools
            .iter()
            .filter_map(|t| {
                let f = t.get("function").unwrap_or(t);
                Some(json!({"name": f.get("name")?.as_str()?, "description": f.get("description").and_then(Value::as_str).unwrap_or_default(), "input_schema": f.get("parameters").or_else(|| f.get("inputSchema")).cloned().unwrap_or(json!({"type": "object"}))}))
            })
            .collect();
        if let Some(l) = ts.last_mut() {
            l["cache_control"] = json!({"type": "ephemeral"});
        }
        body["tools"] = Value::Array(ts);
    }
    if takes_fallbacks(model) {
        body["fallbacks"] = json!("default");
    }
    // The history is shortened between rounds (older tool answers are cut), so the prefix a
    // thinking block was bound to is gone: the API drops such a block instead of failing the
    // request with HTTP 400 (MCP-10).
    if takes_binding_controls(model) {
        body["thinking"] = json!({"type": "adaptive", "block_binding": {"prefix_mismatch_behavior": "drop_block"}});
    }
    body
}

/// Appends content blocks as a `role` message (merged into the last one
/// when it has the same role: the API wants turns to alternate).
fn push(out: &mut Vec<Value>, role: &str, blocks: Vec<Value>) {
    if let Some(last) = out.last_mut()
        && last["role"] == role
        && let Some(c) = last.get_mut("content").and_then(Value::as_array_mut)
    {
        c.extend(blocks);
        return;
    }
    out.push(json!({"role": role, "content": blocks}));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_becomes_the_messages_wire_format_with_cache_breakpoints() {
        let messages = vec![
            json!({"role": "system", "content": "be brief"}),
            json!({"role": "user", "content": "read a.rs"}),
            json!({"role": "assistant", "content": "", "tool_calls": [{"id": "t1", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"a.rs\"}"}}, {"id": "t2", "type": "function", "function": {"name": "list_files", "arguments": "{}"}}]}),
            json!({"role": "tool", "tool_call_id": "t1", "name": "read_file", "content": "fn a() {}"}),
            json!({"role": "tool", "tool_call_id": "t2", "name": "list_files", "content": "Error: no project"}),
        ];
        let tools = vec![
            json!({"type": "function", "function": {"name": "read_file", "description": "Reads", "parameters": {"type": "object", "properties": {"path": {"type": "string"}}}}}),
        ];
        let b = request_body("claude-sonnet-5-5", 8000, &messages, &tools, true);
        assert_eq!(b["system"][0]["text"], "be brief");
        assert_eq!(b["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(
            b["tools"][0]["input_schema"]["properties"]["path"]["type"],
            "string"
        );
        assert_eq!(b["tools"][0]["cache_control"]["type"], "ephemeral");
        let m = b["messages"].as_array().unwrap();
        assert_eq!(m.len(), 3);
        assert_eq!(m[1]["content"][0]["type"], "tool_use");
        assert_eq!(m[1]["content"][0]["input"]["path"], "a.rs");
        // Both results in one user message, the failure marked.
        assert_eq!(m[2]["content"].as_array().unwrap().len(), 2);
        assert_eq!(m[2]["content"][1]["is_error"], true);
        assert_eq!(m[2]["content"][1]["cache_control"]["type"], "ephemeral");
        assert_eq!(b["stream"], true);
        assert_eq!(b["fallbacks"], "default");
        assert!(
            request_body("claude-haiku-5-5", 10, &messages, &[], false)
                .get("fallbacks")
                .is_none()
        );
    }

    #[test]
    fn the_binding_controls_go_with_thinking_models() {
        // MCP-10: stale thinking blocks are dropped, not an error.
        let m = vec![json!({"role": "user", "content": "x"})];
        let b = request_body("claude-opus-5-5", 100, &m, &[], true);
        assert_eq!(
            b["thinking"]["block_binding"]["prefix_mismatch_behavior"],
            "drop_block"
        );
        let h = beta_header("claude-opus-5-5").unwrap();
        assert!(
            h.contains("server-side-fallback-2026-07-01")
                && h.contains("thinking-binding-controls-2026-08-01"),
            "{h}"
        );
        let b = request_body("my-own-model", 100, &m, &[], true);
        assert!(b.get("thinking").is_none());
        assert!(beta_header("my-own-model").is_none());
        assert!(
            request_body("claude-fable-5-2", 100, &m, &[], true)
                .get("thinking")
                .is_some()
        );
    }

    #[test]
    fn own_blocks_go_back_unchanged() {
        let blocks = json!([{"type": "thinking", "thinking": "", "signature": "S"}, {"type": "text", "text": "hi"}]);
        let messages = vec![
            json!({"role": "user", "content": "x"}),
            json!({"role": "assistant", "content": "hi", "_anthropic": blocks}),
            json!({"role": "user", "content": "y"}),
        ];
        let b = request_body("claude-opus-5-5", 100, &messages, &[], true);
        assert_eq!(b["messages"][1]["content"][0]["signature"], "S");
    }
}
