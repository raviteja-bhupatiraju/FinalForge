//! Streamed answers: Server-Sent Events, and the two wire formats put
//! back together into one reply as the deltas arrive (text token by
//! token, tool calls with their JSON arguments in pieces, usage).
//!
//! The reply's `message` is always an OpenAI-style assistant message
//! (the chat's history format); an Anthropic answer also keeps its
//! content blocks under `_anthropic` so they go back to that API
//! unchanged (thinking blocks included).

use serde_json::{Value, json};

use super::usage::Usage;

/// One event of an SSE stream.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SseEvent {
    /// `event:` (empty: none given).
    pub event: String,
    pub data: String,
}

/// Splits an SSE stream (fed line by line) into events.
#[derive(Default)]
pub struct SseParser {
    event: String,
    data: Vec<String>,
}

impl SseParser {
    /// One line (without its line end); an event when a blank line ends
    /// one.
    pub fn line(&mut self, line: &str) -> Option<SseEvent> {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() {
            return self.flush();
        }
        if line.starts_with(':') {
            return None;
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };
        match field {
            "event" => self.event = value.to_string(),
            "data" => self.data.push(value.to_string()),
            _ => {}
        }
        None
    }

    /// The event still open at the end of the stream.
    pub fn flush(&mut self) -> Option<SseEvent> {
        if self.data.is_empty() {
            self.event.clear();
            return None;
        }
        let e = SseEvent {
            event: std::mem::take(&mut self.event),
            data: self.data.join("\n"),
        };
        self.data.clear();
        Some(e)
    }
}

/// What the UI hears while an answer streams.
#[derive(Clone, Debug, PartialEq)]
pub enum Delta {
    Text(String),
    /// A tool call began (its name).
    ToolCall(String),
    Usage(Usage),
    /// The request failed and is tried again after a pause: what came of
    /// it so far is dropped.
    Retry {
        attempt: u32,
        of: u32,
        wait_secs: u64,
        reason: String,
    },
}

/// A tool call the model asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// The model's answer: text, tool calls, or both.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Reply {
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
    /// The assistant message for the history (OpenAI style).
    pub message: Value,
    pub usage: Usage,
    /// `stop`, `end_turn`, `tool_use`, `max_tokens`, `refusal`...
    pub stop_reason: String,
}

/// The wire format of a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    OpenAi,
    Anthropic,
}

/// Puts a streamed answer together.
pub struct Assembler {
    wire: Wire,
    text: String,
    /// OpenAI: tool calls by index (the raw call objects, arguments as a
    /// growing string).  Anthropic: the content blocks.
    calls: Vec<Value>,
    blocks: Vec<Value>,
    /// Anthropic: the partial JSON of each tool_use block.
    partial: Vec<String>,
    usage: Usage,
    stop: String,
    error: Option<String>,
    done: bool,
    /// Lines that were not SSE (an error body).
    pub other: String,
    events: usize,
    /// OpenAI: where each stream index's call is now (a server that sends
    /// parallel calls under one index, each with its own id, gets one call
    /// per id).
    remap: std::collections::HashMap<usize, usize>,
}

impl Assembler {
    pub fn new(wire: Wire) -> Self {
        Assembler {
            wire,
            text: String::new(),
            calls: Vec::new(),
            blocks: Vec::new(),
            partial: Vec::new(),
            usage: Usage::default(),
            stop: String::new(),
            error: None,
            done: false,
            other: String::new(),
            events: 0,
            remap: Default::default(),
        }
    }

    /// Whether the stream said it is complete.
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Handles one SSE event; the deltas for the UI.
    pub fn event(&mut self, e: &SseEvent) -> Vec<Delta> {
        self.events += 1;
        if e.data.trim() == "[DONE]" {
            self.done = true;
            return Vec::new();
        }
        let Ok(v) = serde_json::from_str::<Value>(&e.data) else {
            return Vec::new();
        };
        if let Some(err) = v.get("error") {
            self.error = Some(error_text(err));
            return Vec::new();
        }
        match self.wire {
            Wire::OpenAi => self.openai(&v),
            Wire::Anthropic => self.anthropic(&v),
        }
    }

    fn openai(&mut self, v: &Value) -> Vec<Delta> {
        let mut out = Vec::new();
        if let Some(u) = v.get("usage").filter(|u| u.is_object()) {
            self.usage.merge_max(Usage::from_json(u));
            out.push(Delta::Usage(self.usage));
        }
        let Some(choice) = v.pointer("/choices/0") else {
            return out;
        };
        if let Some(r) = choice.get("finish_reason").and_then(Value::as_str) {
            self.stop = r.to_string();
        }
        let Some(delta) = choice.get("delta").or_else(|| choice.get("message")) else {
            return out;
        };
        if let Some(t) = delta
            .get("content")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
        {
            self.text.push_str(t);
            out.push(Delta::Text(t.to_string()));
        }
        for (k, c) in delta
            .get("tool_calls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            let raw = c
                .get("index")
                .and_then(Value::as_u64)
                .map_or(k, |i| i as usize);
            if raw >= MAX_PARTS {
                continue;
            }
            let mut index = self.remap.get(&raw).copied().unwrap_or(raw);
            while self.calls.len() <= index {
                self.calls.push(json!({"id": "", "type": "function", "function": {"name": "", "arguments": ""}}));
            }
            // A new id under an index already used: another call.
            let new_id = c
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let cur_id = self.calls[index]["id"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if let Some(id) = new_id
                && !cur_id.is_empty()
                && cur_id != id
                && self.calls.len() < MAX_PARTS
            {
                self.calls.push(json!({"id": "", "type": "function", "function": {"name": "", "arguments": ""}}));
                index = self.calls.len() - 1;
                self.remap.insert(raw, index);
            }
            let call = &mut self.calls[index];
            let started = call["function"]["name"].as_str().is_some_and(str::is_empty);
            if let Some(id) = c
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                call["id"] = json!(id);
            }
            if let Some(f) = c.get("function") {
                if let Some(n) = f
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    // Some servers send the whole name each time.
                    let cur = call["function"]["name"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                    call["function"]["name"] = json!(if cur == n || cur.is_empty() {
                        n.to_string()
                    } else {
                        format!("{cur}{n}")
                    });
                    if started {
                        out.push(Delta::ToolCall(n.to_string()));
                    }
                }
                match f.get("arguments") {
                    Some(Value::String(a)) => append(&mut call["function"], "arguments", a),
                    Some(a @ Value::Object(_)) => {
                        call["function"]["arguments"] = json!(a.to_string())
                    }
                    _ => {}
                }
            }
            // Anything else a server adds (Gemini's thought signatures)
            // goes back with the call.
            if let Some(o) = c.as_object() {
                for (k, val) in o {
                    if !matches!(k.as_str(), "index" | "id" | "type" | "function") {
                        call[k.as_str()] = val.clone();
                    }
                }
            }
        }
        out
    }

    fn anthropic(&mut self, v: &Value) -> Vec<Delta> {
        let mut out = Vec::new();
        match v.get("type").and_then(Value::as_str).unwrap_or_default() {
            "message_start" => {
                if let Some(u) = v.pointer("/message/usage") {
                    self.usage.merge_max(Usage::from_json(u));
                    out.push(Delta::Usage(self.usage));
                }
            }
            "content_block_start" => {
                let index = v
                    .get("index")
                    .and_then(Value::as_u64)
                    .unwrap_or(self.blocks.len() as u64) as usize;
                if index >= MAX_PARTS {
                    return out;
                }
                let block = v
                    .get("content_block")
                    .filter(|b| b.is_object())
                    .cloned()
                    .unwrap_or(json!({}));
                while self.blocks.len() <= index {
                    self.blocks.push(Value::Null);
                    self.partial.push(String::new());
                }
                if block.get("type").and_then(Value::as_str) == Some("tool_use") {
                    out.push(Delta::ToolCall(
                        block
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    ));
                }
                if let Some(t) = block
                    .get("text")
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty())
                {
                    self.text.push_str(t);
                    out.push(Delta::Text(t.to_string()));
                }
                self.blocks[index] = block;
            }
            "content_block_delta" => {
                let index = v.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let Some(d) = v.get("delta") else { return out };
                let Some(block) = self.blocks.get_mut(index) else {
                    return out;
                };
                match d.get("type").and_then(Value::as_str).unwrap_or_default() {
                    "text_delta" => {
                        let t = d.get("text").and_then(Value::as_str).unwrap_or_default();
                        append(block, "text", t);
                        if !t.is_empty() {
                            self.text.push_str(t);
                            out.push(Delta::Text(t.to_string()));
                        }
                    }
                    "input_json_delta" => {
                        if let Some(p) = self.partial.get_mut(index) {
                            p.push_str(
                                d.get("partial_json")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default(),
                            );
                        }
                    }
                    "thinking_delta" => {
                        append(
                            block,
                            "thinking",
                            d.get("thinking")
                                .and_then(Value::as_str)
                                .unwrap_or_default(),
                        );
                    }
                    "signature_delta" => {
                        append(
                            block,
                            "signature",
                            d.get("signature")
                                .and_then(Value::as_str)
                                .unwrap_or_default(),
                        );
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                let index = v.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                if let (Some(block), Some(p)) =
                    (self.blocks.get_mut(index), self.partial.get(index))
                    && block.get("type").and_then(Value::as_str) == Some("tool_use")
                {
                    let input = if p.trim().is_empty() {
                        block.get("input").cloned().unwrap_or(json!({}))
                    } else {
                        serde_json::from_str(p).unwrap_or_else(|_| json!({"_invalid_json": p}))
                    };
                    block["input"] = input;
                }
            }
            "message_delta" => {
                if let Some(r) = v.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    self.stop = r.to_string();
                }
                if let Some(u) = v.get("usage") {
                    self.usage.merge_max(Usage::from_json(u));
                    out.push(Delta::Usage(self.usage));
                }
            }
            "message_stop" => self.done = true,
            _ => {}
        }
        out
    }

    /// The whole answer (an error when the API sent one, or nothing came).
    pub fn finish(mut self) -> Result<Reply, String> {
        if let Some(e) = self.error.take() {
            return Err(e);
        }
        if self.events == 0 {
            // Not a stream: an error body, or a plain JSON answer.
            let body = self.other.trim().to_string();
            let v: Value = serde_json::from_str(&body).map_err(|_| {
                if body.is_empty() {
                    "the server sent nothing".to_string()
                } else {
                    body.chars().take(400).collect()
                }
            })?;
            let err = v.get("error").or_else(|| {
                v.as_array()
                    .and_then(|a| a.first())
                    .and_then(|e| e.get("error"))
            });
            if let Some(e) = err {
                return Err(error_text(e));
            }
            // A server that ignored `stream`.
            let mut a = Assembler::new(self.wire);
            match self.wire {
                Wire::OpenAi => {
                    a.openai(&v);
                }
                Wire::Anthropic => {
                    a.anthropic(&json!({"type": "message_start", "message": v.clone()}));
                    for (i, b) in v
                        .get("content")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .enumerate()
                    {
                        a.anthropic(
                            &json!({"type": "content_block_start", "index": i, "content_block": b}),
                        );
                    }
                    a.stop = v
                        .get("stop_reason")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                }
            }
            a.events = 1;
            return a.finish();
        }
        Ok(match self.wire {
            Wire::OpenAi => {
                // The calls with a name; arguments that are several JSON
                // objects in a row (parallel calls run together by the
                // server) become one call each.
                let mut calls: Vec<Value> = Vec::new();
                for c in self.calls.iter().filter(|c| {
                    c["function"]["name"]
                        .as_str()
                        .is_some_and(|n| !n.is_empty())
                }) {
                    let a = c["function"]["arguments"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                    let parts: Vec<Value> = serde_json::Deserializer::from_str(&a)
                        .into_iter::<Value>()
                        .map_while(Result::ok)
                        .collect();
                    let whole: usize = if parts.len() > 1 {
                        parts.iter().map(|p| p.to_string().len()).sum()
                    } else {
                        0
                    };
                    if parts.len() > 1 && parts.iter().all(Value::is_object) && whole <= a.len() {
                        for (k, p) in parts.into_iter().enumerate() {
                            let mut one = c.clone();
                            one["function"]["arguments"] = json!(p.to_string());
                            if k > 0 {
                                one["id"] =
                                    json!(format!("{}_{k}", c["id"].as_str().unwrap_or("call")));
                            }
                            calls.push(one);
                        }
                    } else {
                        calls.push(c.clone());
                    }
                }
                for (i, c) in calls.iter_mut().enumerate() {
                    if c["id"].as_str().is_none_or(str::is_empty) {
                        c["id"] = json!(format!("call_{i}"));
                    }
                }
                let tool_calls: Vec<ToolCall> = calls
                    .iter()
                    .map(|c| {
                        let a = c["function"]["arguments"].as_str().unwrap_or_default();
                        let arguments = if a.trim().is_empty() {
                            json!({})
                        } else {
                            serde_json::from_str(a).unwrap_or(Value::String(a.to_string()))
                        };
                        ToolCall {
                            id: c["id"].as_str().unwrap_or_default().to_string(),
                            name: c["function"]["name"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                            arguments,
                        }
                    })
                    .collect();
                let mut message = json!({"role": "assistant", "content": self.text});
                if !calls.is_empty() {
                    message["tool_calls"] = Value::Array(calls);
                }
                Reply {
                    text: self.text,
                    tool_calls,
                    message,
                    usage: self.usage,
                    stop_reason: self.stop,
                }
            }
            Wire::Anthropic => {
                let blocks: Vec<Value> = self.blocks.into_iter().filter(|b| !b.is_null()).collect();
                let tool_calls: Vec<ToolCall> = blocks
                    .iter()
                    .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
                    .map(|b| ToolCall {
                        id: b["id"].as_str().unwrap_or_default().to_string(),
                        name: b["name"].as_str().unwrap_or_default().to_string(),
                        arguments: b.get("input").cloned().unwrap_or(json!({})),
                    })
                    .collect();
                let mut message =
                    json!({"role": "assistant", "content": self.text, "_anthropic": blocks});
                if !tool_calls.is_empty() {
                    message["tool_calls"] = Value::Array(tool_calls.iter().map(|t| json!({"id": t.id, "type": "function", "function": {"name": t.name, "arguments": t.arguments.to_string()}})).collect());
                }
                Reply {
                    text: self.text,
                    tool_calls,
                    message,
                    usage: self.usage,
                    stop_reason: self.stop,
                }
            }
        })
    }
}

/// The most tool calls or content blocks one answer may have (an index
/// beyond it is the server's mistake, not a reason to allocate).
const MAX_PARTS: usize = 1024;

/// Appends `piece` to the string `obj[key]` in place (a long answer comes
/// in thousands of pieces: no copy of what came before for each).
fn append(obj: &mut Value, key: &str, piece: &str) {
    if !obj.is_object() {
        *obj = json!({});
    }
    match obj.get_mut(key) {
        Some(Value::String(s)) => s.push_str(piece),
        _ => obj[key] = Value::String(piece.to_string()),
    }
}

fn error_text(e: &Value) -> String {
    e.get("message")
        .and_then(Value::as_str)
        .map_or_else(|| e.to_string(), str::to_string)
}

/// Assembles a whole stream given as text (tests, and servers that send
/// it at once).
pub fn assemble(wire: Wire, body: &str) -> (Result<Reply, String>, Vec<Delta>) {
    let mut p = SseParser::default();
    let mut a = Assembler::new(wire);
    let mut deltas = Vec::new();
    let mut sse = false;
    for line in body.split('\n') {
        let l = line.trim_end_matches('\r');
        if l.starts_with("data:") || l.starts_with("event:") || l.starts_with(':') {
            sse = true;
        } else if !sse && !l.is_empty() {
            a.other.push_str(l);
            a.other.push('\n');
            continue;
        }
        if let Some(e) = p.line(l) {
            deltas.extend(a.event(&e));
        }
    }
    if let Some(e) = p.flush() {
        deltas.extend(a.event(&e));
    }
    (a.finish(), deltas)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse_events_split_on_blank_lines_and_join_data_lines() {
        let mut p = SseParser::default();
        assert_eq!(p.line(": keep-alive"), None);
        assert_eq!(p.line("event: ping"), None);
        assert_eq!(p.line("data: a"), None);
        assert_eq!(p.line("data:b"), None);
        assert_eq!(
            p.line(""),
            Some(SseEvent {
                event: "ping".into(),
                data: "a\nb".into()
            })
        );
        assert_eq!(p.line(""), None);
    }

    #[test]
    fn an_openai_stream_assembles_text_tool_calls_and_usage() {
        let body = concat!(
            "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"Hel\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"type\":\"function\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"pa\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"th\\\":\\\"a.rs\\\"}\"},\"extra_content\":{\"google\":{\"thought_signature\":\"sig\"}}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":20,\"completion_tokens\":7}}\n\n",
            "data: [DONE]\n\n"
        );
        let (r, deltas) = assemble(Wire::OpenAi, body);
        let r = r.unwrap();
        assert_eq!(r.text, "Hello");
        assert_eq!(
            r.tool_calls,
            vec![ToolCall {
                id: "c1".into(),
                name: "read_file".into(),
                arguments: json!({"path": "a.rs"})
            }]
        );
        assert_eq!(
            r.message["tool_calls"][0]["extra_content"]["google"]["thought_signature"],
            "sig"
        );
        assert_eq!(r.usage.output, 7);
        assert_eq!(r.stop_reason, "tool_calls");
        assert_eq!(
            deltas
                .iter()
                .filter(|d| matches!(d, Delta::Text(_)))
                .count(),
            2
        );
        assert!(deltas.contains(&Delta::ToolCall("read_file".into())));
    }

    #[test]
    fn an_anthropic_stream_assembles_blocks() {
        let body = concat!(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":12,\"cache_read_input_tokens\":3000,\"output_tokens\":1}}}\n\n",
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"SIG\"}}\n\n",
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"Let me look.\"}}\n\n",
            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"tu1\",\"name\":\"read_file\",\"input\":{}}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"src/main.rs\\\"}\"}}\n\n",
            "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":2}\n\n",
            "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":40}}\n\n",
            "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
        );
        let (r, _) = assemble(Wire::Anthropic, body);
        let r = r.unwrap();
        assert_eq!(r.text, "Let me look.");
        assert_eq!(r.tool_calls[0].arguments, json!({"path": "src/main.rs"}));
        assert_eq!(r.stop_reason, "tool_use");
        assert_eq!(
            r.usage,
            Usage {
                input: 12,
                output: 40,
                cache_read: 3000,
                cache_write: 0
            }
        );
        let blocks = r.message["_anthropic"].as_array().unwrap();
        assert_eq!(blocks[0]["signature"], "SIG");
        assert_eq!(blocks[2]["input"]["path"], "src/main.rs");
    }

    #[test]
    fn errors_come_back_as_errors() {
        assert_eq!(
            assemble(Wire::OpenAi, "{\"error\":{\"message\":\"bad key\"}}")
                .0
                .unwrap_err(),
            "bad key"
        );
        assert_eq!(
            assemble(
                Wire::OpenAi,
                "[{\"error\":{\"message\":\"gemini says no\"}}]"
            )
            .0
            .unwrap_err(),
            "gemini says no"
        );
        assert_eq!(assemble(Wire::Anthropic, "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n").0.unwrap_err(), "Overloaded");
        // A server that answered without streaming.
        let r = assemble(
            Wire::OpenAi,
            "{\"choices\":[{\"message\":{\"content\":\"hi\"},\"finish_reason\":\"stop\"}]}",
        )
        .0
        .unwrap();
        assert_eq!(r.text, "hi");
    }

    #[test]
    fn parallel_calls_under_one_index_come_apart() {
        // Gemini: four calls with their own ids under index 0.
        let mut body = String::new();
        for (id, t) in [("a", "guide"), ("b", "StringGrid"), ("c", "ComboBox")] {
            body += &format!("data: {{\"choices\":[{{\"delta\":{{\"tool_calls\":[{{\"index\":0,\"id\":\"{id}\",\"type\":\"function\",\"function\":{{\"name\":\"ccl_reference\",\"arguments\":\"{{\\\"topic\\\":\\\"{t}\\\"}}\"}}}}]}}}}]}}

");
        }
        body += "data: [DONE]

";
        let r = assemble(Wire::OpenAi, &body).0.unwrap();
        assert_eq!(
            r.tool_calls
                .iter()
                .map(|t| t.arguments["topic"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["guide", "StringGrid", "ComboBox"]
        );
        assert_eq!(r.message["tool_calls"].as_array().unwrap().len(), 3);
        // Arguments already run together (no ids to tell them apart).
        let body = "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"x\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"a\\\"}{\\\"path\\\":\\\"b\\\"}\"}}]}}]}

data: [DONE]

";
        let r = assemble(Wire::OpenAi, body).0.unwrap();
        assert_eq!(r.tool_calls.len(), 2, "{r:?}");
        assert_eq!(r.tool_calls[1].arguments["path"], "b");
        assert_ne!(r.tool_calls[0].id, r.tool_calls[1].id);
    }

    #[test]
    fn odd_indexes_and_blocks_are_ignored_not_trusted() {
        let body = "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":4000000000,\"function\":{\"name\":\"x\"}}]}}]}\n\n";
        let r = assemble(Wire::OpenAi, body).0.unwrap();
        assert!(r.tool_calls.is_empty());
        let body = "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":\"oops\"}\n\n\
                    event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"a\"}}\n\n\
                    event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"b\"}}\n\n\
                    event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
        assert_eq!(assemble(Wire::Anthropic, body).0.unwrap().text, "ab");
    }
}
