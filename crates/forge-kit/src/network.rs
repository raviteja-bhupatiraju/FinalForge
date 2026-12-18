//! Every outbound request Final Forge makes on its own account, and the setting that gates it
//! (PKG-06, XCUT-06, REL-34).  There is no telemetry and no update check.  This table is the one
//! place to keep current when a request is added: the manual's network page is written from it.
//!
//! Offline mode (Tools > Options > Packages) is read once by the Packages feature and kept here
//! ([`set_offline`]), so code far from the IDE settings (the dependency lookups of
//! `workflow`) stops fetching too.  A download the user starts explicitly (an installer) is not
//! blocked: its confirmation says that Offline mode is on.

use std::sync::atomic::{AtomicBool, Ordering};

static OFFLINE: AtomicBool = AtomicBool::new(false);

/// Whether Offline mode is on.
pub fn offline() -> bool {
    OFFLINE.load(Ordering::Relaxed)
}

/// Sets Offline mode (the Packages feature, from the `pkg.offline` setting).
pub fn set_offline(on: bool) {
    OFFLINE.store(on, Ordering::Relaxed);
}

/// When a request is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// While editing or when a project opens, without being asked.
    Automatic,
    /// When the user opens a dialog or presses a button that looks something up.
    Dialog,
    /// When the user agrees to install something.
    Install,
    /// The AI assistant, once a provider is configured.
    Assistant,
}

/// What stops it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    /// Offline mode (`pkg.offline`).
    Offline,
    /// Offline mode, and the "check for vulnerabilities" option (`pkg.vulns`).
    OfflineAndVulns,
    /// Offline mode, and the "newer-version hints" option (`pkg.hints`).
    OfflineAndHints,
    /// Only the user's own action starts it; Offline mode is announced in the confirmation.
    UserAction,
    /// Only when a provider and key are configured (AI assistant options).
    ProviderConfigured,
}

/// One kind of request.
#[derive(Debug)]
pub struct Entry {
    pub hosts: &'static [&'static str],
    pub what: &'static str,
    pub when: When,
    pub gate: Gate,
}

/// Everything, grouped as the manual's network page is.
pub const INVENTORY: &[Entry] = &[
    Entry {
        hosts: &["crates.io", "index.crates.io"],
        what: "crate names typed in Cargo.toml (completion) and versions of the dependencies",
        when: When::Automatic,
        gate: Gate::Offline,
    },
    Entry {
        hosts: &[
            "crates.io",
            "index.crates.io",
            "registry.npmjs.org",
            "pypi.org",
            "hugovk.github.io",
            "proxy.golang.org",
            "center2.conan.io",
            "raw.githubusercontent.com",
        ],
        what: "package names and versions of the open manifests (newer-version hints)",
        when: When::Automatic,
        gate: Gate::OfflineAndHints,
    },
    Entry {
        hosts: &["api.osv.dev"],
        what: "the dependency names and versions of the project, to look for known vulnerabilities",
        when: When::Automatic,
        gate: Gate::OfflineAndVulns,
    },
    Entry {
        hosts: &["crates.io", "index.crates.io", "raw.githubusercontent.com"],
        what: "Manage Dependencies: search, versions, the Nim package list (git ls-remote for Nim and Zig)",
        when: When::Dialog,
        gate: Gate::Offline,
    },
    Entry {
        hosts: &[
            "registry.npmjs.org",
            "pypi.org",
            "proxy.golang.org",
            "center2.conan.io",
            "raw.githubusercontent.com",
        ],
        what: "the Packages dialog",
        when: When::Dialog,
        gate: Gate::Offline,
    },
    Entry {
        hosts: &[
            "static.rust-lang.org",
            "sh.rustup.rs",
            "api.github.com",
            "github.com",
            "go.dev",
            "nodejs.org",
            "ziglang.org",
            "astral.sh",
            "nim-lang.org",
            "get-ghcup.haskell.org",
            "dl-cdn.alpinelinux.org",
        ],
        what: "installing a toolchain, language server, debugger or build tool (checked against a pinned or published SHA-256 where the project publishes one)",
        when: When::Install,
        gate: Gate::UserAction,
    },
    Entry {
        hosts: &["api.github.com", "github.com"],
        what: "the debug adapter (CodeLLDB), the GTK runtime, appimagetool",
        when: When::Install,
        gate: Gate::UserAction,
    },
    Entry {
        hosts: &[
            "api.anthropic.com",
            "api.openai.com",
            "api.deepseek.com",
            "api.groq.com",
            "api.mistral.ai",
            "api.x.ai",
            "openrouter.ai",
            "generativelanguage.googleapis.com",
        ],
        what: "the AI assistant: your question, the files the tools read, and your key (or the endpoint you configured)",
        when: When::Assistant,
        gate: Gate::ProviderConfigured,
    },
];

/// The inventory as the lines of a Markdown table (the manual's network page).
pub fn markdown() -> String {
    let mut s = String::from("| When | Hosts | What | Switched off by |\n|---|---|---|---|\n");
    for e in INVENTORY {
        let when = match e.when {
            When::Automatic => "automatic",
            When::Dialog => "when you open a dialog",
            When::Install => "when you install",
            When::Assistant => "assistant",
        };
        let gate = match e.gate {
            Gate::Offline => "Offline mode",
            Gate::OfflineAndVulns => "Offline mode; the vulnerabilities option (off by default)",
            Gate::OfflineAndHints => "Offline mode; the newer-version hints option",
            Gate::UserAction => "nothing starts without your confirmation",
            Gate::ProviderConfigured => "no provider configured",
        };
        s.push_str(&format!(
            "| {when} | {} | {} | {gate} |\n",
            e.hosts.join(", "),
            e.what
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_automatic_request_has_an_offline_gate() {
        for e in INVENTORY {
            if e.when == When::Automatic {
                assert!(
                    matches!(
                        e.gate,
                        Gate::Offline | Gate::OfflineAndVulns | Gate::OfflineAndHints
                    ),
                    "{}",
                    e.what
                );
            }
            assert!(!e.hosts.is_empty() && e.hosts.iter().all(|h| !h.contains("/")));
        }
        assert!(markdown().lines().count() > INVENTORY.len());
    }

    #[test]
    fn offline_mode_stops_the_dependency_lookups() {
        // XCUT-06: the flag is read by `workflow::http_get` (no request is made).
        set_offline(true);
        let r = crate::workflow::http_get("https://127.0.0.1:1/never");
        set_offline(false);
        assert!(r.is_none());
        assert!(!offline());
    }
}
