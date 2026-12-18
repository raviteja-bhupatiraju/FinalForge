//! Token usage as the APIs report it, and what it costs for the models
//! whose prices are known.

use serde_json::Value;

/// Tokens of one answer (or a chat's sum).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Usage {
    /// Input tokens billed at the full rate (cache reads and writes not
    /// included).
    pub input: u64,
    pub output: u64,
    /// Input read from the prompt cache.
    pub cache_read: u64,
    /// Input written to the prompt cache.
    pub cache_write: u64,
}

impl Usage {
    pub fn is_empty(&self) -> bool {
        *self == Usage::default()
    }

    pub fn add(&mut self, o: Usage) {
        // Saturating: the counts come from servers and saved chats.
        self.input = self.input.saturating_add(o.input);
        self.output = self.output.saturating_add(o.output);
        self.cache_read = self.cache_read.saturating_add(o.cache_read);
        self.cache_write = self.cache_write.saturating_add(o.cache_write);
    }

    /// From an OpenAI-style `usage` object (`prompt_tokens` include the
    /// cached ones) or an Anthropic one (`input_tokens` exclude them).
    pub fn from_json(v: &Value) -> Usage {
        let n = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0);
        if v.get("prompt_tokens").is_some() || v.get("completion_tokens").is_some() {
            let cached = v
                .pointer("/prompt_tokens_details/cached_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            return Usage {
                input: n("prompt_tokens").saturating_sub(cached),
                output: n("completion_tokens"),
                cache_read: cached,
                cache_write: 0,
            };
        }
        Usage {
            input: n("input_tokens"),
            output: n("output_tokens"),
            cache_read: n("cache_read_input_tokens"),
            cache_write: n("cache_creation_input_tokens"),
        }
    }

    /// Merges a later report of the same answer: the larger value of
    /// each count wins (streams repeat or grow them).
    pub fn merge_max(&mut self, o: Usage) {
        self.input = self.input.max(o.input);
        self.output = self.output.max(o.output);
        self.cache_read = self.cache_read.max(o.cache_read);
        self.cache_write = self.cache_write.max(o.cache_write);
    }

    /// The cost in US dollars, when the model's prices are known.
    pub fn cost(&self, model: &str) -> Option<f64> {
        let p = price(model)?;
        let m = 1_000_000.0;
        Some(
            self.input as f64 * p.input / m
                + self.output as f64 * p.output / m
                + self.cache_read as f64 * p.cache_read / m
                + self.cache_write as f64 * p.input * 1.25 / m,
        )
    }

    /// `12.3k in · 1.2k out · 8k cached · $0.0123` for the chat's head.
    pub fn describe(&self, model: &str) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut s = format!(
            "{} in · {} out",
            short(self.input.saturating_add(self.cache_write)),
            short(self.output)
        );
        if self.cache_read > 0 {
            s.push_str(&format!(" · {} cached", short(self.cache_read)));
        }
        if let Some(c) = self.cost(model) {
            s.push_str(&format!(" · ${c:.4}"));
        }
        s
    }
}

fn short(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1e6)
    } else if n >= 10_000 {
        format!("{}k", n / 1000)
    } else if n >= 1000 {
        format!("{:.1}k", n as f64 / 1000.0)
    } else {
        n.to_string()
    }
}

/// Prices in US dollars per million tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
}

/// The prices of the models Final Forge knows (Anthropic's first-party
/// API rates); other models show tokens only.
pub fn price(model: &str) -> Option<Price> {
    let m = model.trim().trim_start_matches("anthropic/");
    let p = |input, output, cache_read| {
        Some(Price {
            input,
            output,
            cache_read,
        })
    };
    match m {
        "claude-fable-5-2" => p(8.0, 40.0, 0.20),
        "claude-fable-5-1" | "claude-fable-5" => p(10.0, 50.0, 0.25),
        "claude-opus-5-5" => p(4.0, 20.0, 0.20),
        "claude-opus-5" | "claude-opus-4-8" | "claude-opus-4-7" | "claude-opus-4-6" => {
            p(5.0, 25.0, 0.50)
        }
        "claude-sonnet-5-5" | "claude-sonnet-5" => p(2.0, 10.0, 0.20),
        "claude-sonnet-4-6" => p(3.0, 15.0, 0.30),
        "claude-haiku-5-5" => p(0.10, 0.50, 0.01),
        "claude-haiku-4-5" => p(1.0, 5.0, 0.10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn usage_reads_both_formats_and_costs_known_models() {
        let o = Usage::from_json(
            &json!({"prompt_tokens": 1000, "completion_tokens": 50, "prompt_tokens_details": {"cached_tokens": 400}}),
        );
        assert_eq!(
            o,
            Usage {
                input: 600,
                output: 50,
                cache_read: 400,
                cache_write: 0
            }
        );
        let a = Usage::from_json(
            &json!({"input_tokens": 10, "output_tokens": 5, "cache_read_input_tokens": 2000, "cache_creation_input_tokens": 100}),
        );
        assert_eq!(
            a,
            Usage {
                input: 10,
                output: 5,
                cache_read: 2000,
                cache_write: 100
            }
        );
        let c = Usage {
            input: 1_000_000,
            output: 1_000_000,
            ..Default::default()
        }
        .cost("claude-sonnet-5-5")
        .unwrap();
        assert!((c - 12.0).abs() < 1e-9);
        assert_eq!(Usage::default().cost("gemini-flash-latest"), None);
        assert!(a.describe("claude-opus-5-5").contains('$'));
        assert_eq!(
            Usage {
                input: 12_345,
                output: 1200,
                ..Default::default()
            }
            .describe("x"),
            "12k in · 1.2k out"
        );
    }
}
