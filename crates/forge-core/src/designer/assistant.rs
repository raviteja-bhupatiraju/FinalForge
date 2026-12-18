//! The AI Assistant's connection: any provider with an OpenAI-compatible
//! Chat Completions API (`POST {base}/chat/completions` with tools, Google
//! Gemini's included), and Anthropic's own Messages API (`POST
//! {base}/messages`, with prompt caching), both streamed.  The settings
//! live in `%APPDATA%\Final Forge\assistant.txt`, outside any project, and
//! the key is best left in an environment variable the settings only name.
//!
//! Requests are made by the IDE's own HTTP client (`httpcompat`), in this
//! process, from a curl configuration: the key is never on a command line
//! and never written to any file: a key typed in Options is kept for the
//! session only (an older settings file's `api_key` line is read, then
//! dropped at the next save).

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

pub use crate::ai::permissions::ApprovalMode;
use crate::ai::stream::{Assembler, SseParser, Wire};
pub use crate::ai::stream::{Delta, Reply, ToolCall};

/// A provider preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    pub base_url: &'static str,
    /// The environment variable that usually holds its key (empty: none
    /// needed, a local server).
    pub key_env: &'static str,
    pub model: &'static str,
    /// The models the Model box offers (Fetch Models lists them all).
    pub models: &'static [&'static str],
    /// `openai` (Chat Completions) or `anthropic` (Messages).
    pub api: &'static str,
}

/// The presets; `custom` is any other OpenAI-compatible server.
pub const PROVIDERS: &[Provider] = &[
    Provider {
        id: "gemini",
        name: "Google Gemini",
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        key_env: "GEMINI_API_KEY",
        model: "gemini-flash-latest",
        models: &[
            "gemini-flash-latest",
            "gemini-pro-latest",
            "gemini-flash-lite-latest",
        ],
        api: "openai",
    },
    Provider {
        id: "openai",
        name: "OpenAI",
        base_url: "https://api.openai.com/v1",
        key_env: "OPENAI_API_KEY",
        model: "gpt-5-mini",
        models: &["gpt-5", "gpt-5-mini", "gpt-5-nano"],
        api: "openai",
    },
    Provider {
        id: "anthropic",
        name: "Anthropic Claude",
        base_url: "https://api.anthropic.com/v1",
        key_env: "ANTHROPIC_API_KEY",
        model: "claude-opus-5-5",
        models: crate::ai::anthropic::MODELS,
        api: "anthropic",
    },
    Provider {
        id: "openrouter",
        name: "OpenRouter",
        base_url: "https://openrouter.ai/api/v1",
        key_env: "OPENROUTER_API_KEY",
        model: "openrouter/auto",
        models: &[
            "openrouter/auto",
            "anthropic/claude-sonnet-5-5",
            "google/gemini-flash-latest",
        ],
        api: "openai",
    },
    Provider {
        id: "groq",
        name: "Groq",
        base_url: "https://api.groq.com/openai/v1",
        key_env: "GROQ_API_KEY",
        model: "llama-3.3-70b-versatile",
        models: &["llama-3.3-70b-versatile", "llama-3.1-8b-instant"],
        api: "openai",
    },
    Provider {
        id: "mistral",
        name: "Mistral",
        base_url: "https://api.mistral.ai/v1",
        key_env: "MISTRAL_API_KEY",
        model: "mistral-large-latest",
        models: &["mistral-large-latest", "codestral-latest"],
        api: "openai",
    },
    Provider {
        id: "deepseek",
        name: "DeepSeek",
        base_url: "https://api.deepseek.com/v1",
        key_env: "DEEPSEEK_API_KEY",
        model: "deepseek-chat",
        models: &["deepseek-chat", "deepseek-reasoner"],
        api: "openai",
    },
    Provider {
        id: "xai",
        name: "xAI Grok",
        base_url: "https://api.x.ai/v1",
        key_env: "XAI_API_KEY",
        model: "grok-4",
        models: &["grok-4"],
        api: "openai",
    },
    Provider {
        id: "ollama",
        name: "Ollama (local)",
        base_url: "http://localhost:11434/v1",
        key_env: "",
        model: "llama3.2",
        models: &["llama3.2", "qwen2.5-coder"],
        api: "openai",
    },
    Provider {
        id: "lmstudio",
        name: "LM Studio (local)",
        base_url: "http://localhost:1234/v1",
        key_env: "",
        model: "local-model",
        models: &[],
        api: "openai",
    },
    Provider {
        id: "custom",
        name: "Custom (OpenAI-compatible)",
        base_url: "",
        key_env: "",
        model: "",
        models: &[],
        api: "openai",
    },
];

pub fn provider(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|p| p.id == id)
}

/// What the user lets agents do over MCP (Tools > Options > AI Assistant >
/// MCP server).
#[derive(Clone, Debug, PartialEq)]
pub struct McpSettings {
    /// Only read-only tools run.
    pub read_only: bool,
    /// Requests need `Authorization: Bearer <token>` (`mcp-token.txt`).
    pub require_token: bool,
    /// The approval mode for agents over MCP (separate from the chat pane's, MCP-08).
    pub mode: ApprovalMode,
    /// Comma-separated tool names: the only ones allowed (empty: all).
    pub allow: String,
    /// Comma-separated tool names that are refused.
    pub deny: String,
    /// Destructive tools (delete, rename, commit, new project) run without asking.
    pub auto_destructive: bool,
    /// External tools (shell commands, installers) run without asking.
    pub auto_external: bool,
    /// UI input and commands (run_command, ui_click...) run without asking.
    pub auto_ui: bool,
    /// Calls per minute (0: unlimited).
    pub per_minute: u32,
    /// Every call is written to `mcp-audit.log` beside the settings.
    pub audit_log: bool,
    /// Comma-separated web origins (`http://localhost:3000`) whose pages may connect (empty:
    /// none).
    pub origins: String,
}

impl Default for McpSettings {
    fn default() -> Self {
        McpSettings {
            read_only: false,
            // MCP-02: the server needs its token unless the user turns that off.
            require_token: true,
            mode: ApprovalMode::Ask,
            allow: String::new(),
            deny: String::new(),
            auto_destructive: false,
            auto_external: false,
            auto_ui: false,
            per_minute: 600,
            audit_log: true,
            origins: String::new(),
        }
    }
}

impl McpSettings {
    /// Reads one `mcp_*` line of the settings file; whether the key was one.
    pub fn set(&mut self, key: &str, v: &str) -> bool {
        let on = v == "true";
        match key {
            "mcp_read_only" => self.read_only = on,
            "mcp_require_token" => self.require_token = on,
            "mcp_mode" => self.mode = ApprovalMode::from_id(v).unwrap_or(ApprovalMode::Ask),
            "mcp_allow" => self.allow = v.to_string(),
            "mcp_deny" => self.deny = v.to_string(),
            "mcp_auto_destructive" => self.auto_destructive = on,
            "mcp_auto_external" => self.auto_external = on,
            "mcp_auto_ui" => self.auto_ui = on,
            "mcp_per_minute" => self.per_minute = v.parse().unwrap_or(600),
            "mcp_audit_log" => self.audit_log = v != "false",
            "mcp_origins" => self.origins = v.to_string(),
            _ => return false,
        }
        true
    }

    /// The settings file's lines.
    pub fn lines(&self) -> String {
        format!(
            "mcp_read_only={}\nmcp_require_token={}\nmcp_mode={}\nmcp_allow={}\nmcp_deny={}\nmcp_auto_destructive={}\nmcp_auto_external={}\nmcp_auto_ui={}\nmcp_per_minute={}\nmcp_audit_log={}\nmcp_origins={}\n",
            self.read_only,
            self.require_token,
            self.mode.id(),
            self.allow,
            self.deny,
            self.auto_destructive,
            self.auto_external,
            self.auto_ui,
            self.per_minute,
            self.audit_log,
            self.origins
        )
    }

    /// Where the token is kept.
    pub fn token_file() -> Option<PathBuf> {
        AssistantConfig::default_file().map(|f| f.with_file_name("mcp-token.txt"))
    }

    /// The bearer token: read from `mcp-token.txt`, made (random) when there is none.
    /// `None` when the file cannot be read or made: the server then refuses everything.
    pub fn token() -> Option<String> {
        let file = Self::token_file()?;
        if let Ok(t) = std::fs::read_to_string(&file)
            && t.trim().len() >= 16
        {
            return Some(t.trim().to_string());
        }
        let t = Self::random_token().ok()?;
        if let Some(d) = file.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        // Only the current user can read it (0600 on Unix; on Windows it lives in the per-user profile folder).
        ccl::fsutil::write_atomic_private(&file, &t).ok()?;
        Some(t)
    }

    /// A new random token (64 hex digits) from the operating system's random source.
    pub fn random_token() -> Result<String, String> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|e| format!("no random numbers: {e}"))?;
        Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }
}

/// The assistant's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct AssistantConfig {
    /// A [`PROVIDERS`] id.
    pub provider: String,
    pub base_url: String,
    pub model: String,
    /// The environment variable holding the key (preferred).
    pub key_env: String,
    /// A key typed in Options (only when no variable is named): kept for
    /// the session, never saved.
    pub api_key: String,
    /// The assistant may build and design without asking (destructive
    /// tools always ask, unless the project allows them).
    pub auto_approve: bool,
    /// Serve the IDE's tools over MCP (for other agents) on this port; 0:
    /// not served.
    pub mcp_port: u16,
    /// `openai` or `anthropic` (the wire format).
    pub api: String,
    /// The most tokens of one answer.
    pub max_tokens: u32,
    /// What runs without asking: Ask (edits wait for review as a diff
    /// with Accept and Reject per hunk), Auto-accept edits, or YOLO.
    pub mode: ApprovalMode,
    /// What agents may do over MCP.
    pub mcp: McpSettings,
    /// The host the user lets the key go to over plain HTTP (empty: none but this computer).
    pub plain_http_host: String,
}

/// The host a plain HTTP `url` goes to (`None`: HTTPS).
fn plain_http_host(url: &str) -> Option<String> {
    let url = url.trim().to_ascii_lowercase();
    if url.is_empty() || url.starts_with("https://") {
        return None;
    }
    let rest = url.split_once("://").map_or(url.as_str(), |(_, r)| r);
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    Some(match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default().to_string(),
        None => host.split(':').next().unwrap_or_default().to_string(),
    })
}

/// Whether `host` is this computer.
fn is_this_computer(host: &str) -> bool {
    host == "localhost"
        || host.ends_with(".localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// The MCP server's default port.
pub const MCP_PORT: u16 = 7457;

impl Default for AssistantConfig {
    /// Google Gemini, when its key is in the environment; else the first
    /// preset whose key is.
    fn default() -> Self {
        let p = PROVIDERS
            .iter()
            .find(|p| !p.key_env.is_empty() && std::env::var_os(p.key_env).is_some())
            .unwrap_or(&PROVIDERS[0]);
        AssistantConfig::for_provider(p)
    }
}

impl AssistantConfig {
    pub fn for_provider(p: &Provider) -> Self {
        AssistantConfig {
            provider: p.id.into(),
            base_url: p.base_url.into(),
            model: p.model.into(),
            key_env: p.key_env.into(),
            api_key: String::new(),
            auto_approve: true,
            mcp_port: MCP_PORT,
            api: p.api.into(),
            max_tokens: 32000,
            mode: ApprovalMode::Ask,
            mcp: McpSettings::default(),
            plain_http_host: String::new(),
        }
    }

    /// The host the key would be sent to unencrypted: the server's address is plain HTTP and
    /// not this computer.
    pub fn key_exposed_to(&self) -> Option<String> {
        self.key()?;
        plain_http_host(&self.base_url).filter(|h| !is_this_computer(h))
    }

    /// Refuses a request that would send the key unencrypted to a host the user did not allow.
    fn check_key_transport(&self) -> Result<(), String> {
        match self.key_exposed_to() {
            Some(host) if host != self.plain_http_host => Err(format!(
                "The API key was not sent: {host} is reached over plain HTTP, where others on the network can read the key. Use an https:// address, or confirm the server in Tools > Options > AI Assistant (OK asks)."
            )),
            _ => Ok(()),
        }
    }

    /// Edits of existing files wait for the user's review.
    pub fn review_edits(&self) -> bool {
        self.mode == ApprovalMode::Ask
    }

    /// `%APPDATA%\Final Forge\assistant.txt`, beside the other settings.
    pub fn default_file() -> Option<PathBuf> {
        crate::designer::shared::default_settings_file().map(|f| f.with_file_name("assistant.txt"))
    }

    /// The settings in `path` (defaults when there are none).
    pub fn load(path: &Path) -> AssistantConfig {
        let mut c = AssistantConfig::default();
        let Ok(text) = std::fs::read_to_string(path) else {
            return c;
        };
        let mut api = None;
        let mut mode = None;
        let mut review = true;
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim().to_string();
            match k.trim() {
                "provider" => c.provider = v,
                "base_url" => c.base_url = v,
                "model" => c.model = v,
                "key_env" => c.key_env = v,
                "api_key" => c.api_key = v,
                "auto_approve" => c.auto_approve = v == "true",
                "mcp_port" => c.mcp_port = v.parse().unwrap_or(MCP_PORT),
                "api" => api = Some(v),
                "max_tokens" => c.max_tokens = v.parse().unwrap_or(32000),
                "plain_http_host" => c.plain_http_host = v,
                "review_edits" => review = v != "false",
                "mode" => mode = ApprovalMode::from_id(&v),
                k => {
                    c.mcp.set(k, &v);
                }
            }
        }
        // Older files had no api line: the provider's.
        // Older files had review_edits only.
        c.mode = mode.unwrap_or(if review {
            ApprovalMode::Ask
        } else {
            ApprovalMode::AutoEdits
        });
        c.api = api.unwrap_or_else(|| {
            provider(&c.provider)
                .map_or("openai", |p| p.api)
                .to_string()
        });
        c
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let t = format!(
            "# Final Forge's AI Assistant (Tools > Options > AI Assistant).\n# Keep keys in environment variables (key_env); a key typed in Options is never saved.\nprovider={}\napi={}\nbase_url={}\nmodel={}\nkey_env={}\nauto_approve={}\nmode={}\nmax_tokens={}\nmcp_port={}\nplain_http_host={}\n",
            self.provider,
            self.api,
            self.base_url,
            self.model,
            self.key_env,
            self.auto_approve,
            self.mode.id(),
            self.max_tokens,
            self.mcp_port,
            self.plain_http_host
        );
        // The typed key is not written: keys stay off the disk.
        ccl::fsutil::write_atomic(path, format!("{t}{}", self.mcp.lines()))
    }

    /// The key: the named variable's, else the typed one (`None`: none,
    /// fine for local servers).
    pub fn key(&self) -> Option<String> {
        if !self.key_env.is_empty()
            && let Ok(k) = std::env::var(&self.key_env)
            && !k.trim().is_empty()
        {
            return Some(k.trim().to_string());
        }
        Some(self.api_key.trim().to_string()).filter(|k| !k.is_empty())
    }

    /// What the status shows: `Google Gemini · gemini-flash-latest`.
    pub fn describe(&self) -> String {
        let name = provider(&self.provider).map_or(self.provider.as_str(), |p| p.name);
        format!("{name} · {}", self.model)
    }

    pub fn wire(&self) -> Wire {
        if self.api == "anthropic" {
            Wire::Anthropic
        } else {
            Wire::OpenAi
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.base_url.trim_end_matches('/'))
    }

    /// The request headers, the key's included (they go to curl on its
    /// standard input only).
    fn headers(&self, model: &str) -> Vec<String> {
        let mut h = Vec::new();
        match self.wire() {
            Wire::Anthropic => {
                if let Some(k) = self.key() {
                    h.push(format!("x-api-key: {k}"));
                }
                h.push(format!(
                    "anthropic-version: {}",
                    crate::ai::anthropic::VERSION
                ));
                if let Some(b) = crate::ai::anthropic::beta_header(model) {
                    h.push(format!("anthropic-beta: {b}"));
                }
            }
            Wire::OpenAi => {
                if let Some(k) = self.key() {
                    h.push(format!("Authorization: Bearer {k}"));
                }
                // OpenRouter asks who calls it.
                h.push("X-Title: Final Forge".into());
            }
        }
        h
    }

    /// The body of a streamed request.
    pub fn request_body(
        &self,
        model: &str,
        messages: &[Value],
        tools: &[Value],
        max_tokens: u32,
    ) -> Value {
        // Older CCL reference answers are a line (they are sent with every request).
        let messages = &crate::ai::ccl_reference::prune_history(
            messages,
            crate::ai::ccl_reference::KEEP_TURNS,
        );
        match self.wire() {
            Wire::Anthropic => {
                crate::ai::anthropic::request_body(model, max_tokens, messages, tools, true)
            }
            Wire::OpenAi => {
                // Private keys (`_anthropic`) stay home.
                let clean: Vec<Value> = messages
                    .iter()
                    .map(|m| match m.as_object() {
                        Some(o) => Value::Object(
                            o.iter()
                                .filter(|(k, _)| !k.starts_with('_'))
                                .map(|(k, v)| (k.clone(), v.clone()))
                                .collect(),
                        ),
                        None => m.clone(),
                    })
                    .collect();
                let clean = repair_history(clean);
                let mut body = json!({ "model": model, "messages": clean, "stream": true });
                if !tools.is_empty() {
                    body["tools"] = Value::Array(tools.to_vec());
                }
                // Usage at the end of the stream, where it is known to work.
                if matches!(
                    self.provider.as_str(),
                    "openai" | "gemini" | "openrouter" | "groq" | "deepseek" | "xai" | "mistral"
                ) {
                    body["stream_options"] = json!({"include_usage": true});
                }
                if max_tokens > 0 {
                    let key = if self.provider == "openai" {
                        "max_completion_tokens"
                    } else {
                        "max_tokens"
                    };
                    body[key] = json!(max_tokens);
                }
                body
            }
        }
    }
}

/// A history the server accepts (a broken one is refused with "invalid
/// argument" on every later request): each call's arguments are a JSON
/// object, and each call has an answer.
pub fn repair_history(messages: Vec<Value>) -> Vec<Value> {
    let answered: std::collections::HashSet<String> = messages
        .iter()
        .filter(|m| m["role"] == "tool")
        .filter_map(|m| m["tool_call_id"].as_str().map(str::to_string))
        .collect();
    let mut out = Vec::with_capacity(messages.len());
    for mut m in messages {
        let mut missing = Vec::new();
        if let Some(calls) = m.get_mut("tool_calls").and_then(Value::as_array_mut) {
            for c in calls.iter_mut() {
                let a = c["function"]["arguments"].as_str().unwrap_or_default();
                if !serde_json::from_str::<Value>(a).is_ok_and(|v| v.is_object()) {
                    c["function"]["arguments"] = json!("{}");
                }
                let id = c["id"].as_str().unwrap_or_default().to_string();
                if !answered.contains(&id) {
                    missing.push((
                        id,
                        c["function"]["name"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                    ));
                }
            }
        }
        out.push(m);
        for (id, name) in missing {
            out.push(json!({"role": "tool", "tool_call_id": id, "name": name, "content": "Error: this call got no answer."}));
        }
    }
    out
}

/// curl's command line: no secrets on it (they are in the configuration,
/// `-K -`).
pub fn curl_args(url: &str, stream: bool) -> Vec<String> {
    let mut a = vec!["-K".to_string(), "-".to_string()];
    if stream {
        a.push("-N".into());
    }
    a.push(url.to_string());
    a
}

/// curl's configuration (fed on its standard input): the headers, with the type of a JSON
/// body when the request has one.
pub fn curl_config(headers: &[String], json_body: bool) -> String {
    // No overall time limit: an answer may take longer than any fixed limit; a silent
    // connection ends at `IDLE_LIMIT`, and Stop ends it at once (MCP-27).
    let mut c = String::from("silent\nshow-error\nconnect-timeout = 20\n");
    for h in headers {
        // Nothing in a header (a pasted key's stray line break) may end
        // its line or its quotes and add configuration of its own.
        let h: String = h
            .chars()
            .filter(|c| !matches!(c, '\\' | '"' | '\r' | '\n'))
            .collect();
        c.push_str(&format!("header = \"{h}\"\n"));
    }
    if json_body {
        c.push_str("header = \"Content-Type: application/json\"\n");
    }
    c
}

/// The client of every request, made on first use: a follow-up goes over the connection of the
/// request before it.
fn http_agent() -> &'static crate::httpcompat::Agent {
    static AGENT: std::sync::OnceLock<crate::httpcompat::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        // Request bodies were files in this folder once: none stays behind.
        let _ = std::fs::remove_dir_all(crate::remote::workspace::cache_dir().join("ai-tmp"));
        crate::httpcompat::agent(std::time::Duration::from_secs(30))
    })
}

/// The request curl's command line and `config` describe, made by the IDE's
/// own HTTP client on a thread of this process.  No program is started for
/// it: the executable is not always the IDE (a test, a tool embedding the
/// assistant), so one started "as curl" may be anything.  `body` is posted
/// from memory.  The answer comes out of the reader as it arrives; the
/// thread ends with curl's exit code and error text.
fn start_request(
    url: &str,
    stream: bool,
    config: &str,
    body: Option<Arc<[u8]>>,
    stop: Option<crate::httpcompat::StopFlag>,
) -> Result<(std::io::PipeReader, std::thread::JoinHandle<(i32, String)>), String> {
    let mut opts = crate::httpcompat::parse(&curl_args(url, stream), &mut || config.to_string())?;
    opts.stop = stop;
    let (reader, mut writer) =
        std::io::pipe().map_err(|e| format!("could not start the HTTP client: {e}"))?;
    let thread = std::thread::spawn(move || {
        let mut err = Vec::new();
        // A reader that stopped listening (Stop) closes the pipe: the
        // next write fails and the request ends.
        let code = crate::httpcompat::fetch_with(
            http_agent(),
            body.as_deref(),
            &opts,
            &mut writer,
            &mut err,
        );
        (code, String::from_utf8_lossy(&err).trim().to_string())
    });
    Ok((reader, thread))
}

/// A GET (the model list): its JSON.
fn get_json(config: &AssistantConfig, url: &str) -> Result<Value, String> {
    use std::io::Read;
    config.check_key_transport()?;
    // Options waits for this list: a short limit (curl's last max-time
    // counts), not the time an answer may take.
    let mut cfg = curl_config(&config.headers(&config.model), false);
    cfg.push_str("max-time = 20\n");
    let (mut reader, thread) = start_request(url, false, &cfg, None, None)?;
    let mut body = Vec::new();
    let _ = reader.read_to_end(&mut body);
    let (code, stderr) = thread
        .join()
        .map_err(|_| "the HTTP client failed".to_string())?;
    if code != 0 {
        return Err(format!("{stderr} ({url})"));
    }
    let v: Value = serde_json::from_slice(&body).map_err(|e| {
        format!(
            "not JSON from {url}: {e}: {}",
            String::from_utf8_lossy(&body)
                .chars()
                .take(300)
                .collect::<String>()
        )
    })?;
    let err = v.get("error").or_else(|| {
        v.as_array()
            .and_then(|a| a.first())
            .and_then(|e| e.get("error"))
    });
    if let Some(e) = err {
        return Err(e
            .get("message")
            .and_then(Value::as_str)
            .map_or_else(|| e.to_string(), str::to_string));
    }
    Ok(v)
}

/// The provider's models (`GET {base}/models`), sorted.
pub fn list_models(config: &AssistantConfig) -> Result<Vec<String>, String> {
    let v = get_json(config, &config.url("models"))?;
    let mut ids: Vec<String> = v
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("id").and_then(Value::as_str))
        .map(|s| s.trim_start_matches("models/").to_string())
        .collect();
    ids.sort();
    Ok(ids)
}

/// One streamed round with `model` (empty: the configured one):
/// `messages` (OpenAI format) and the `tools` (function definitions).
/// `on` hears each delta as it comes; `stop` ends it early.  Blocks: call
/// it on a worker thread.
pub fn stream_with(
    config: &AssistantConfig,
    model: &str,
    messages: &[Value],
    tools: &[Value],
    max_tokens: u32,
    stop: &AtomicBool,
    on: &mut dyn FnMut(Delta),
) -> Result<Reply, String> {
    let model = if model.trim().is_empty() {
        config.model.as_str()
    } else {
        model
    };
    config.check_key_transport()?;
    let body = config.request_body(model, messages, tools, max_tokens);
    let body: Arc<[u8]> = serde_json::to_vec(&body).map_err(|e| e.to_string())?.into();
    let url = match config.wire() {
        Wire::Anthropic => config.url("messages"),
        Wire::OpenAi => config.url("chat/completions"),
    };
    // Rate limits, overloaded servers and broken connections are tried
    // again after a pause (the server's own delay when it names one).
    let mut attempt = 0;
    let r = loop {
        let mut got_output = false;
        let r = run_stream(config, model, &url, &body, stop, &mut |d| {
            if matches!(d, Delta::Text(_) | Delta::ToolCall(_)) {
                got_output = true;
            }
            on(d)
        });
        let failure = match &r {
            Ok(_) => break r,
            Err(f) => f.clone(),
        };
        // An answer that broke in the middle is not asked for again (the same time, the same
        // bill): only failures before any output, or with an HTTP error status, are (MCP-27).
        let cut_midway = got_output && failure.status.is_none_or(|s| s < 400);
        if stop.load(Ordering::SeqCst)
            || attempt >= MAX_RETRIES
            || cut_midway
            || !failure.retryable()
        {
            break r;
        }
        attempt += 1;
        let wait = failure.wait_secs(attempt);
        on(Delta::Retry {
            attempt,
            of: MAX_RETRIES,
            wait_secs: wait,
            reason: failure.short_reason(),
        });
        let until = std::time::Instant::now() + std::time::Duration::from_secs(wait);
        while std::time::Instant::now() < until && !stop.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if stop.load(Ordering::SeqCst) {
            break Err(StreamFailure::stopped());
        }
    };
    r.map_err(|f| f.text)
}

/// How often a failed request is tried again.
pub const MAX_RETRIES: u32 = 4;

/// No byte for this long: the connection is taken for dead.
const IDLE_LIMIT: std::time::Duration = std::time::Duration::from_secs(240);

/// How long the end of a complete answer may take to arrive.
const END_GRACE: std::time::Duration = std::time::Duration::from_millis(200);

/// Why a request failed, and whether trying again may help.
#[derive(Clone, Debug, PartialEq)]
pub struct StreamFailure {
    pub text: String,
    /// The HTTP status (`None`: no answer at all).
    pub status: Option<u16>,
    /// A network failure (no connection, a broken or silent one).
    pub network: bool,
}

impl StreamFailure {
    fn stopped() -> Self {
        StreamFailure {
            text: "stopped".into(),
            status: None,
            network: false,
        }
    }

    /// Rate limits (unless a daily quota is used up), server errors,
    /// overload and network trouble.
    pub fn retryable(&self) -> bool {
        if self.text == "stopped" {
            return false;
        }
        let t = self.text.to_lowercase();
        if t.contains("perday")
            || t.contains("per day")
            || t.contains("billing")
            || t.contains("api key not valid")
            || t.contains("api_key_invalid")
        {
            return false;
        }
        matches!(
            self.status,
            Some(408 | 409 | 425 | 429 | 500 | 502 | 503 | 504 | 520..=529)
        ) || self.network
            || [
                "overloaded",
                "unavailable",
                "resource_exhausted",
                "rate limit",
                "high demand",
                "try again",
                "timed out",
                "internal error",
            ]
            .iter()
            .any(|k| t.contains(k))
    }

    /// The pause before attempt `attempt` (1-based): the server's delay
    /// when it gives one, else 2, 4, 8, 16 s; never more than a minute.
    pub fn wait_secs(&self, attempt: u32) -> u64 {
        let backoff = 2u64.pow(attempt.min(5));
        server_delay(&self.text)
            .map_or(backoff, |d| d.max(1))
            .min(60)
    }

    /// A few words for the chat: `rate limited (429)`.
    pub fn short_reason(&self) -> String {
        let t = self.text.to_lowercase();
        let what = match self.status {
            Some(429) => "rate limited",
            Some(503) | Some(529) => "the server is overloaded",
            Some(s) if s >= 500 => "a server error",
            _ if self.network => "a network problem",
            _ if t.contains("overloaded") || t.contains("high demand") => {
                "the server is overloaded"
            }
            _ => "an error",
        };
        match self.status {
            Some(s) if s != 200 => format!("{what} ({s})"),
            _ => what.to_string(),
        }
    }
}

/// The delay a rate-limit answer asks for: Gemini's `"retryDelay": "27s"`,
/// "retry in 27.5s", "Retry-After: 30".
pub fn server_delay(text: &str) -> Option<u64> {
    let lower = text.to_lowercase();
    for key in ["retrydelay", "retry in ", "retry-after", "retry after "] {
        let Some(at) = lower.find(key) else { continue };
        let rest = &lower[at + key.len()..];
        // Only a number close to the key.
        if !rest
            .find(|c: char| c.is_ascii_digit())
            .is_some_and(|i| i < 8)
        {
            continue;
        }
        let digits: String = rest
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        if let Ok(f) = digits.parse::<f64>() {
            return Some(f.ceil() as u64);
        }
    }
    None
}

/// The marker curl writes after the body (`write-out`): the HTTP status.
const STATUS_MARK: &str = ":rs-http-status ";

fn run_stream(
    config: &AssistantConfig,
    model: &str,
    url: &str,
    body: &Arc<[u8]>,
    stop: &AtomicBool,
    on: &mut dyn FnMut(Delta),
) -> Result<Reply, StreamFailure> {
    let fail = |text: String, status: Option<u16>, network: bool| StreamFailure {
        text,
        status,
        network,
    };
    let mut cfg = curl_config(&config.headers(model), true);
    cfg.push_str(&format!(
        "write-out = \"\\n{STATUS_MARK}%{{http_code}}\\n\"\n"
    ));
    // Set whenever this function is left (Stop, a dead connection, the end), so the fetch
    // thread and its socket end at the next chunk and not at the next bytes only (MCP-27).
    struct CutOnDrop(crate::httpcompat::StopFlag);
    impl Drop for CutOnDrop {
        fn drop(&mut self) {
            self.0.set();
        }
    }
    let cut = crate::httpcompat::StopFlag::default();
    let _cut_on_exit = CutOnDrop(cut.clone());
    let (stdout, request) = start_request(url, true, &cfg, Some(body.clone()), Some(cut))
        .map_err(|e| fail(e, None, false))?;
    // The lines are read on their own thread, so Stop is heard while the
    // server is silent (a long think before the first token); leaving them
    // (Stop, a dead connection) ends that thread and the request with the
    // next bytes that come, or at curl's max-time.
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut buf = Vec::new();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if tx.send(buf).is_err() {
                        break;
                    }
                }
            }
        }
    });
    let mut parser = SseParser::default();
    let mut a = Assembler::new(config.wire());
    let mut sse = false;
    let mut status: Option<u16> = None;
    let mut last = std::time::Instant::now();
    let mut silent = false;
    loop {
        if stop.load(Ordering::SeqCst) {
            return Err(StreamFailure::stopped());
        }
        let buf = match rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(b) => b,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if last.elapsed() > IDLE_LIMIT {
                    silent = true;
                    break;
                }
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        last = std::time::Instant::now();
        let line = String::from_utf8_lossy(&buf);
        let line = line.trim_end_matches(['\n', '\r']);
        if let Some(code) = line.strip_prefix(STATUS_MARK) {
            status = code.trim().parse().ok().filter(|c| *c != 0);
            continue;
        }
        if line.starts_with("data:") || line.starts_with("event:") || line.starts_with(':') {
            sse = true;
        } else if !sse && !line.is_empty() {
            a.other.push_str(line);
            a.other.push('\n');
            continue;
        }
        if let Some(e) = parser.line(line) {
            for d in a.event(&e) {
                on(d);
            }
            if a.is_done() {
                break;
            }
        }
    }
    if let Some(e) = parser.flush() {
        for d in a.event(&e) {
            on(d);
        }
    }
    let done = a.is_done();
    if done {
        // A connection whose answer was read to its end serves the next request: the end follows
        // the last event at once, unless the server keeps the stream open.
        let end = std::time::Instant::now() + END_GRACE;
        while rx
            .recv_timeout(end.saturating_duration_since(std::time::Instant::now()))
            .is_ok()
        {}
    }
    if silent {
        return Err(fail(
            format!(
                "the server sent nothing for {} s ({url})",
                IDLE_LIMIT.as_secs()
            ),
            None,
            true,
        ));
    }
    // Not done: the body ended, so the request is over (its exit code at hand).
    let (code, stderr) = if done {
        (0, String::new())
    } else {
        request
            .join()
            .map_err(|_| fail("the HTTP client failed".into(), None, false))?
    };
    if !done && code != 0 && a.other.trim().is_empty() {
        // No answer, or one cut off in the middle.
        let what = if sse {
            format!("the connection broke in the middle of the answer: {stderr}")
        } else {
            format!("{stderr} ({url})")
        };
        return Err(fail(what, status, true));
    }
    let http_error = status.filter(|s| *s >= 400);
    match a.finish() {
        Ok(r) if http_error.is_none() => Ok(r),
        Ok(_) => Err(fail(
            format!(
                "the server answered HTTP {}",
                http_error.unwrap_or_default()
            ),
            http_error,
            false,
        )),
        Err(e) => {
            let network = e == "the server sent nothing";
            Err(fail(
                e,
                http_error.or(status.filter(|s| *s != 200)),
                network,
            ))
        }
    }
}

/// [`stream_with`] with the configured model and token limit.
pub fn stream(
    config: &AssistantConfig,
    messages: &[Value],
    tools: &[Value],
    stop: &AtomicBool,
    on: &mut dyn FnMut(Delta),
) -> Result<Reply, String> {
    stream_with(config, "", messages, tools, config.max_tokens, stop, on)
}

/// One round without watching the deltas (short requests: a commit
/// message, an inline completion).
pub fn chat(
    config: &AssistantConfig,
    messages: &[Value],
    tools: &[Value],
) -> Result<Reply, String> {
    stream(
        config,
        messages,
        tools,
        &AtomicBool::new(false),
        &mut |_| {},
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_answer_is_not_sent_again() {
        // MCP-27: the server sends two events and closes; one request, not five.
        use std::io::{BufRead, BufReader, Read, Write};
        use std::sync::atomic::AtomicUsize;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let count = std::sync::Arc::new(AtomicUsize::new(0));
        let c2 = count.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                c2.fetch_add(1, Ordering::SeqCst);
                let mut r = BufReader::new(stream.try_clone().unwrap());
                let mut len = 0usize;
                loop {
                    let mut l = String::new();
                    if r.read_line(&mut l).unwrap_or(0) == 0 || l.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = l.to_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; len];
                let _ = r.read_exact(&mut body);
                let mut s = stream;
                let ev = "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n";
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 100000\r\nConnection: close\r\n\r\n{ev}{ev}"
                );
                let _ = s.flush();
            }
        });
        let mut c = AssistantConfig::for_provider(provider("openai").unwrap());
        c.base_url = format!("http://127.0.0.1:{port}/v1");
        c.key_env = String::new();
        c.api_key = "k".into();
        let mut got = 0;
        let r = stream(
            &c,
            &[json!({"role": "user", "content": "hi"})],
            &[],
            &AtomicBool::new(false),
            &mut |d| {
                if matches!(d, Delta::Text(_)) {
                    got += 1
                }
            },
        );
        assert!(got >= 1, "the text came");
        assert!(r.is_err(), "{r:?}");
        assert_eq!(
            count.load(Ordering::SeqCst),
            1,
            "the request was sent again"
        );
    }

    /// A server that answers `answers` requests with a complete stream over however many
    /// connections they come: its port, and (connections, requests) so far.
    fn keep_alive_server() -> (
        u16,
        Arc<std::sync::atomic::AtomicUsize>,
        Arc<std::sync::atomic::AtomicUsize>,
    ) {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (connections, requests): (
            Arc<std::sync::atomic::AtomicUsize>,
            Arc<std::sync::atomic::AtomicUsize>,
        ) = Default::default();
        let (c, r) = (connections.clone(), requests.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                c.fetch_add(1, Ordering::SeqCst);
                let requests = r.clone();
                std::thread::spawn(move || {
                    let mut s = stream.try_clone().unwrap();
                    let mut r = BufReader::new(stream);
                    loop {
                        let mut len = 0usize;
                        loop {
                            let mut l = String::new();
                            if r.read_line(&mut l).unwrap_or(0) == 0 {
                                return;
                            }
                            if l.trim().is_empty() {
                                break;
                            }
                            if let Some(v) = l.to_lowercase().strip_prefix("content-length:") {
                                len = v.trim().parse().unwrap_or(0);
                            }
                        }
                        let mut body = vec![0; len];
                        r.read_exact(&mut body).unwrap();
                        assert!(String::from_utf8(body).unwrap().contains("\"stream\":true"));
                        requests.fetch_add(1, Ordering::SeqCst);
                        let ev = "data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\ndata: [DONE]\n\n";
                        write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{ev}\r\n0\r\n\r\n", ev.len()).unwrap();
                        s.flush().unwrap();
                    }
                });
            }
        });
        (port, connections, requests)
    }

    #[test]
    fn requests_share_a_connection_and_write_no_file() {
        let (port, connections, requests) = keep_alive_server();
        let mut c = AssistantConfig::for_provider(provider("openai").unwrap());
        c.base_url = format!("http://127.0.0.1:{port}/v1");
        c.key_env = String::new();
        // What an older version left behind.
        let tmp = crate::remote::workspace::cache_dir().join("ai-tmp");
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("final-forge-ai-0-0.json"), "{}").unwrap();
        for _ in 0..3 {
            let r = chat(&c, &[json!({"role": "user", "content": "hi"})], &[]).unwrap();
            assert_eq!(r.text, "Hi");
        }
        assert_eq!(requests.load(Ordering::SeqCst), 3);
        assert_eq!(
            connections.load(Ordering::SeqCst),
            1,
            "a connection per request"
        );
        assert!(!tmp.exists(), "request bodies were on the disk");
    }

    #[test]
    fn a_key_is_not_sent_over_plain_http_to_another_computer() {
        let mut c = AssistantConfig::for_provider(provider("openai").unwrap());
        c.key_env = String::new();
        c.api_key = "k".into();
        for (url, exposed) in [
            ("https://api.example.com/v1", None),
            ("http://localhost:11434/v1", None),
            ("http://127.0.0.1:8080/v1", None),
            ("http://[::1]:8080/v1", None),
            ("http://192.168.1.5:8000/v1", Some("192.168.1.5")),
            ("HTTP://Api.Example.com/v1", Some("api.example.com")),
            ("http://localhost@evil.example/v1", Some("evil.example")),
            (
                "http://localhost.evil.example/v1",
                Some("localhost.evil.example"),
            ),
            ("api.example.com/v1", Some("api.example.com")),
        ] {
            c.base_url = url.into();
            assert_eq!(c.key_exposed_to().as_deref(), exposed, "{url}");
        }
        // 192.0.2.0/24 is no real network: the refusal comes before any connection.
        c.base_url = "http://192.0.2.1/v1".into();
        for e in [
            chat(&c, &[json!({"role": "user", "content": "hi"})], &[]).unwrap_err(),
            list_models(&c).unwrap_err(),
        ] {
            assert!(e.contains("The API key was not sent: 192.0.2.1"), "{e}");
        }
        // The user's confirmation covers that host only; without a key nothing is at risk.
        c.plain_http_host = "192.0.2.1".into();
        assert!(c.check_key_transport().is_ok());
        c.base_url = "http://192.0.2.2/v1".into();
        assert!(c.check_key_transport().is_err());
        c.api_key = String::new();
        assert!(c.check_key_transport().is_ok());
    }

    #[test]
    fn the_token_is_required_by_default() {
        assert!(McpSettings::default().require_token);
        let dir = std::env::temp_dir().join(format!("ff-mcp02-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let none = dir.join("none.txt");
        std::fs::write(&none, "provider=openai\nmcp_port=7457\n").unwrap();
        assert!(AssistantConfig::load(&none).mcp.require_token);
        let off = dir.join("off.txt");
        std::fs::write(&off, "mcp_require_token=false\n").unwrap();
        assert!(!AssistantConfig::load(&off).mcp.require_token);
        let on = dir.join("on.txt");
        std::fs::write(&on, "mcp_require_token=true\n").unwrap();
        assert!(AssistantConfig::load(&on).mcp.require_token);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tokens_are_64_hex_digits_and_differ() {
        let (a, b) = (
            McpSettings::random_token().unwrap(),
            McpSettings::random_token().unwrap(),
        );
        for t in [&a, &b] {
            assert_eq!(t.len(), 64, "{t}");
            assert!(t.bytes().all(|c| c.is_ascii_hexdigit()), "{t}");
        }
        assert_ne!(a, b);
    }

    #[test]
    fn the_config_round_trips_and_keeps_keys_in_the_environment() {
        let dir =
            std::env::temp_dir().join(format!("final-forge-assistant-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("assistant.txt");
        let mut c = AssistantConfig::for_provider(provider("gemini").unwrap());
        c.model = "gemini-pro-latest".into();
        c.mode = ApprovalMode::Yolo;
        c.save(&f).unwrap();
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(
            text.contains("key_env=GEMINI_API_KEY") && !text.contains("api_key="),
            "{text}"
        );
        assert_eq!(AssistantConfig::load(&f), c);
        // A typed key is never written.
        c.api_key = "sk-TYPED-1".into();
        c.save(&f).unwrap();
        assert!(!std::fs::read_to_string(&f).unwrap().contains("sk-TYPED-1"));
        // An old file without an api line takes the provider's.
        std::fs::write(&f, "provider=anthropic\nbase_url=https://api.anthropic.com/v1\nmodel=claude-sonnet-5-5\nkey_env=ANTHROPIC_API_KEY\n").unwrap();
        assert_eq!(AssistantConfig::load(&f).api, "anthropic");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failures_that_pass_are_retried_after_the_servers_delay() {
        let f = |text: &str, status: Option<u16>, network: bool| StreamFailure {
            text: text.into(),
            status,
            network,
        };
        assert!(f("Resource has been exhausted", Some(429), false).retryable());
        assert!(
            f(
                "The model is overloaded. Please try again later.",
                None,
                false
            )
            .retryable()
        );
        assert!(f("connection reset", None, true).retryable());
        assert!(
            !f(
                "Quota exceeded for metric: ..., limit: 50 PerDay",
                Some(429),
                false
            )
            .retryable()
        );
        assert!(
            !f(
                "API key not valid. Please pass a valid API key.",
                Some(400),
                false
            )
            .retryable()
        );
        assert!(!f("stopped", None, false).retryable());
        assert_eq!(server_delay("{\"retryDelay\": \"27s\"}"), Some(27));
        assert_eq!(server_delay("Please retry in 3.2s."), Some(4));
        assert_eq!(server_delay("nothing here"), None);
        assert_eq!(f("x", Some(503), false).wait_secs(1), 2);
        assert_eq!(f("retry in 300s", Some(429), false).wait_secs(1), 60);
        assert_eq!(
            f("x", Some(429), false).short_reason(),
            "rate limited (429)"
        );
    }

    #[test]
    fn keys_go_to_curls_input_never_its_command_line() {
        let mut c = AssistantConfig::for_provider(provider("openai").unwrap());
        c.key_env = String::new();
        c.api_key = "sk-SECRET-123".into();
        let args = curl_args("https://api.openai.com/v1/chat/completions", true);
        assert!(!args.iter().any(|a| a.contains("SECRET")));
        assert!(
            curl_config(&c.headers("gpt-5"), false).contains("Authorization: Bearer sk-SECRET-123")
        );
        c.api = "anthropic".into();
        let h = c.headers("claude-opus-5-5");
        assert!(
            h.contains(&"x-api-key: sk-SECRET-123".to_string())
                && h.iter().any(|x| x.starts_with("anthropic-version: "))
        );
        // The body never holds it.
        let body = c.request_body(
            "claude-opus-5-5",
            &[json!({"role":"user","content":"hi"})],
            &[],
            100,
        );
        assert!(!body.to_string().contains("SECRET"));
    }
}

/// A real round trip with the configured provider (needs the key and the
/// network: `cargo test --lib assistant_live -- --ignored`); a tiny
/// prompt, a tool call, and the answer to the tool's result.
#[cfg(test)]
#[test]
#[ignore = "needs the internet"]
fn assistant_live() {
    let c = AssistantConfig::default_file()
        .map(|f| AssistantConfig::load(&f))
        .unwrap_or_default();
    let tools = vec![
        json!({"type":"function","function":{"name":"read_file","description":"Reads a file of the project.","parameters":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}}}),
    ];
    let mut messages = vec![
        json!({"role":"system","content":"You are a coding assistant. Use the tools."}),
        json!({"role":"user","content":"What does src/main.rs print? Read it."}),
    ];
    let mut deltas = 0;
    let r = stream(&c, &messages, &tools, &AtomicBool::new(false), &mut |_| {
        deltas += 1
    })
    .unwrap();
    assert_eq!(
        r.tool_calls.first().map(|t| t.name.as_str()),
        Some("read_file"),
        "{r:?}"
    );
    messages.push(r.message.clone());
    messages.push(json!({"role":"tool","tool_call_id": r.tool_calls[0].id, "name":"read_file","content":"fn main() { println!(\"hello\"); }"}));
    let r2 = stream(&c, &messages, &tools, &AtomicBool::new(false), &mut |_| {
        deltas += 1
    })
    .unwrap();
    assert!(r2.text.to_lowercase().contains("hello"), "{r2:?}");
    eprintln!(
        "{}: {} ({deltas} deltas; usage {:?})",
        c.describe(),
        r2.text,
        r2.usage
    );
}
