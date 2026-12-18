//! The settings bundle: what Settings: Export writes and Import reads, as pure functions.
//!
//! One file holds the portable settings (`settings.txt` without machine paths, trust and
//! secrets) and the user's keymaps, snippets and themes:
//!
//! ```text
//! FFSETTINGS 1
//! file 123 settings.txt
//! <123 bytes>
//! file 40 keymaps/mine.txt
//! <40 bytes>
//! end 00ab12cd34ef5678
//! ```
//!
//! The last line is an FNV-1a 64-bit hash of everything before it, so a truncated or edited
//! file is refused instead of half applied.  Names are checked on the way in: only
//! `settings.txt` and files under `keymaps/`, `snippets/` and `themes/` are accepted, never a
//! path that leaves those folders.

use std::collections::BTreeMap;

pub const MAGIC: &str = "FFSETTINGS 1";
pub const SETTINGS: &str = "settings.txt";
/// The folders (beside the settings file) the bundle carries.
pub const FOLDERS: &[&str] = &["keymaps", "snippets", "themes"];
/// One file may not be larger than this.
pub const MAX_FILE: usize = 2 * 1024 * 1024;
/// A bundle holds at most this many files.
pub const MAX_FILES: usize = 500;
/// The largest encoded bundle, including headers and checksum.
pub const MAX_BUNDLE: usize = 64 * 1024 * 1024;

/// The files of a bundle, by name (`settings.txt`, `keymaps/mine.txt`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bundle {
    pub files: BTreeMap<String, String>,
}

/// One setting that an import changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub key: String,
    /// The value now (`None`: not set).
    pub old: Option<String>,
    /// The value after the import (`None`: removed).
    pub new: Option<String>,
}

impl Change {
    /// A line for the preview: `editor.font_size: 10 -> 12`.
    pub fn line(&self) -> String {
        self.line_named(&self.key)
    }

    /// A line for the preview with the setting's display label (the key when it has none):
    /// `Skip library and std frames when stepping into: true -> false`.
    pub fn labeled_line(&self) -> String {
        self.line_named(setting_label(&self.key).unwrap_or(&self.key))
    }

    fn line_named(&self, name: &str) -> String {
        match (&self.old, &self.new) {
            (None, Some(n)) => format!("{name}: added ({n})"),
            (Some(o), None) => format!("{name}: removed (was {o})"),
            (Some(o), Some(n)) => format!("{name}: {o} -> {n}"),
            (None, None) => name.to_string(),
        }
    }
}

/// The label Tools > Options shows for a feature setting key (`feature.` prefix optional).
pub fn setting_label(key: &str) -> Option<&'static str> {
    let k = key.strip_prefix("feature.").unwrap_or(key);
    Some(match k {
        "debug.skip_library_frames" => "Skip library and std frames when stepping into",
        "palette.recent" => "Recently used commands of the command bar",
        "debug.break_on_panic" => "Break on panic",
        "debug.inline_values" => "Show inline values",
        "debug.adapter" => "Debug adapter",
        "debug.keys" => "Debugger keyboard scheme",
        "debug.smart_f9" => "F9 debugs when breakpoints are set",
        "editor.hot_exit" => "Hot exit",
        "editor.word_wrap" => "Word wrap",
        "editor.whitespace" => "Show whitespace",
        "editor.sticky_scroll" => "Sticky scroll",
        "editor.bracket_colors" => "Bracket pair colors",
        "editor.error_lens" => "Error lens",
        "editor.code_lens" => "Code lens",
        "editor.format_on_save" => "Format on save",
        "editor.organize_on_save" => "Organize imports on save",
        "editor.fix_all_on_save" => "Fix all on save",
        "editor.format_on_paste" => "Format on paste",
        "editor.format_on_type" => "Format on type",
        "editor.completion_pending_tint" => "Tint the caret's line while completions load",
        "editor.ligatures" => "Font ligatures",
        "editor.line_height" => "Line height",
        "editor.rulers" => "Rulers",
        "editor.zoom" => "Editor zoom",
        "editor.editorconfig" => "Use .editorconfig files",
        "files.auto_save" => "Auto save",
        "files.trim_trailing_whitespace" => "Trim trailing whitespace",
        "files.insert_final_newline" => "Insert final newline",
        "files.restore_session" => "Restore the session on start",
        "largefile.enabled" => "Large file mode",
        "largefile.threshold_mb" => "Large file threshold (MB)",
        "rust.clippy_on_save" => "Run Clippy on save",
        "rust.clippy_args" => "Clippy arguments",
        "appearance.density" => "Density",
        "appearance.animations" => "Animations",
        "appearance.ui_font" => "Interface font",
        "appearance.icon_size" => "Icon size",
        "appearance.tooltips" => "Tooltips",
        "a11y.scale" => "Interface scale",
        "a11y.motion" => "Reduce motion",
        "a11y.announce" => "Screen reader announcements",
        "status.tint" => "Status bar tint",
        "git.inline_diff" => "Inline diff",
        "git.tree_view" => "Changes as a tree",
        "terminal.shell" => "Terminal shell",
        "terminal.scrollback" => "Terminal scrollback",
        "problems.showSuppressed" => "Show suppressed problems",
        "problems.analyzeCommand" => "Analyze command",
        "pkg.offline" => "Package offline mode",
        "pkg.vulns" => "Check packages for vulnerabilities",
        "settings.profile" => "Settings profile",
        _ => return None,
    })
}

/// Keys of `settings.txt` that never travel: lists of recent folders, package folders and
/// external tools are this machine's.
const LOCAL_KEYS: &[&str] = &[
    "recent",
    "recent_ws",
    "recent_at",
    "package",
    "vscode.no_starter",
    "external_editor",
];

/// Words in a key that mark a secret.
const SECRET_WORDS: &[&str] = &[
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "credential",
    "credentials",
    "apikey",
];

fn segments(key: &str) -> Vec<String> {
    key.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

/// Whether `key` names a secret (an AI key, a database password...).
pub fn is_secret_key(key: &str) -> bool {
    let seg = segments(key);
    seg.iter().any(|s| SECRET_WORDS.contains(&s.as_str()))
        || seg.windows(2).any(|w| {
            w[1] == "key" && matches!(w[0].as_str(), "api" | "private" | "access" | "secret")
        })
}

/// Whether `v` (or a part of a list) is a path on this machine: absolute, `~/`, a drive or a
/// UNC share.
pub fn looks_like_path(v: &str) -> bool {
    v.split([',', ';', '|', '\n']).any(|p| {
        let p = p.trim();
        let b = p.as_bytes();
        (p.starts_with('/') && p.len() > 1)
            || p.starts_with("~/")
            // TRUST-11: a path relative to a folder of this machine is this machine's too.
            || p.starts_with("./")
            || p.starts_with(".\\")
            || p.starts_with("../")
            || p.starts_with("..\\")
            || p.starts_with("\\\\")
            || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
    })
}

/// Feature settings that hold a command line the IDE runs.
const COMMAND_KEYS: &[&str] = &[
    "problems.analyzecommand",
    "rust.clippy_args",
    "debug.adapter",
    "terminal.shell",
];

/// Whether the setting `key` makes the IDE run something (a command line, program arguments)
/// or binds a key to a trust command: an import shows these first and asks to check them.
pub fn is_sensitive(key: &str) -> bool {
    let k = key.trim().to_ascii_lowercase();
    let name = k.strip_prefix("feature.").unwrap_or(&k);
    COMMAND_KEYS.contains(&name) || k == "params" || k.starts_with("key.trust.")
}

/// Whether the setting `key=value` stays on this machine: machine paths, the trusted folders and
/// the trust switch (an import must never turn Restricted Mode off), the window's place, the
/// active profile, and anything that looks like a secret.
pub fn is_excluded(key: &str, value: &str) -> bool {
    let k = key.trim().to_ascii_lowercase();
    if LOCAL_KEYS.contains(&k.as_str()) || k.starts_with("lang.") {
        return true;
    }
    let name = k.strip_prefix("feature.").unwrap_or(&k);
    if name == "window.place"
        || name == "settings.profile"
        || name.starts_with("trust.")
        || name.starts_with("security.")
        || name.starts_with("runcfg.active.")
        // TRUST-11: a shared file must not bind keys to the trust commands.
        || k.starts_with("key.trust.")
    {
        return true;
    }
    // A path inside the key (per-folder settings) is this machine's.
    if k.contains(['/', '\\']) || k.contains(':') {
        return true;
    }
    is_secret_key(&k) || looks_like_path(value)
}

/// The `key=value` lines of a settings text.
fn pairs(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().filter_map(|l| l.split_once('='))
}

/// `settings.txt` as exported: the lines that are not excluded.
pub fn filter_settings(text: &str) -> String {
    let mut out = String::new();
    for l in text.lines() {
        if let Some((k, v)) = l.split_once('=')
            && !is_excluded(k, v)
        {
            out.push_str(l);
            out.push('\n');
        }
    }
    out
}

/// The settings of a text that travel, as a map (a repeated key: the last).
pub fn portable_map(text: &str) -> BTreeMap<String, String> {
    pairs(text)
        .filter(|(k, v)| !is_excluded(k, v))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}

/// The settings text after an import: this machine's own lines stay, the bundle's portable lines
/// replace all the others.
pub fn merge_settings(current: &str, incoming: &str) -> String {
    let mut out = String::new();
    for l in current.lines() {
        if let Some((k, v)) = l.split_once('=')
            && is_excluded(k, v)
        {
            out.push_str(l);
            out.push('\n');
        }
    }
    out.push_str(&filter_settings(incoming));
    out
}

/// What importing `incoming` over `current` changes, sorted by key.
pub fn diff(current: &str, incoming: &str) -> Vec<Change> {
    let (a, b) = (portable_map(current), portable_map(incoming));
    let mut keys: Vec<&String> = a.keys().chain(b.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter(|k| a.get(*k) != b.get(*k))
        .map(|k| Change {
            key: k.clone(),
            old: a.get(k).cloned(),
            new: b.get(k).cloned(),
        })
        .collect()
}

fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Whether `name` may be a file of a bundle.
pub fn valid_name(name: &str) -> bool {
    if name == SETTINGS {
        return true;
    }
    let Some((dir, _)) = name.split_once('/') else {
        return false;
    };
    FOLDERS.contains(&dir)
        && name.split('/').skip(1).all(|p| {
            !p.is_empty()
                && p != "."
                && p != ".."
                && !p.chars().any(char::is_control)
                && !p.contains(['\\', ':', '*', '?', '"', '<', '>', '|'])
                && !p.starts_with('.')
                && !p.ends_with(['.', ' '])
                && !matches!(
                    p.split('.')
                        .next()
                        .unwrap_or_default()
                        .to_ascii_uppercase()
                        .as_str(),
                    "CON"
                        | "PRN"
                        | "AUX"
                        | "NUL"
                        | "COM1"
                        | "COM2"
                        | "COM3"
                        | "COM4"
                        | "COM5"
                        | "COM6"
                        | "COM7"
                        | "COM8"
                        | "COM9"
                        | "LPT1"
                        | "LPT2"
                        | "LPT3"
                        | "LPT4"
                        | "LPT5"
                        | "LPT6"
                        | "LPT7"
                        | "LPT8"
                        | "LPT9"
                        | "COM¹"
                        | "COM²"
                        | "COM³"
                        | "LPT¹"
                        | "LPT²"
                        | "LPT³"
                )
        })
}

impl Bundle {
    pub(super) fn validate(&self) -> Result<(), String> {
        if !self.files.contains_key(SETTINGS) {
            return Err("The settings bundle has no settings.".into());
        }
        if self.files.len() > MAX_FILES {
            return Err(format!(
                "The settings bundle holds more than {MAX_FILES} files."
            ));
        }
        let mut size = MAGIC.len() + "\nend 0000000000000000\n".len();
        for (name, text) in &self.files {
            if !valid_name(name) {
                return Err(format!(
                    "The settings bundle cannot include the filename {name:?}."
                ));
            }
            if text.len() > MAX_FILE {
                return Err(format!(
                    "The settings file {name:?} is larger than {MAX_FILE} bytes."
                ));
            }
            size = size
                .checked_add(format!("file {} {name}\n", text.len()).len())
                .and_then(|n| n.checked_add(text.len()))
                .and_then(|n| n.checked_add(1))
                .filter(|n| *n <= MAX_BUNDLE)
                .ok_or_else(|| format!("The settings bundle is larger than {MAX_BUNDLE} bytes."))?;
        }
        Ok(())
    }

    /// The bundle as text.
    pub fn encode(&self) -> String {
        let mut out = format!("{MAGIC}\n");
        for (name, text) in &self.files {
            out.push_str(&format!("file {} {name}\n{text}\n", text.len()));
        }
        let h = fnv(out.as_bytes());
        out.push_str(&format!("end {h:016x}\n"));
        out
    }

    /// Reads a bundle; the error says what is wrong with it.
    pub fn decode(text: &str) -> Result<Bundle, String> {
        let corrupt = |why: &str| format!("This is not a usable settings file: {why}.");
        if text.len() > MAX_BUNDLE {
            return Err(corrupt("it is too large"));
        }
        let Some(end) = text.rfind("\nend ").map(|i| i + 1) else {
            return Err(corrupt("it is cut off (no end line)"));
        };
        let (body, tail) = text.split_at(end);
        let want = tail
            .trim_end()
            .strip_prefix("end ")
            .and_then(|h| u64::from_str_radix(h.trim(), 16).ok())
            .ok_or_else(|| corrupt("the end line is damaged"))?;
        if fnv(body.as_bytes()) != want {
            return Err(corrupt("its content does not match its checksum"));
        }
        let mut rest = body
            .strip_prefix(MAGIC)
            .and_then(|r| r.strip_prefix('\n'))
            .ok_or_else(|| corrupt("it does not start with the Final Forge header"))?;
        let mut files = BTreeMap::new();
        while !rest.is_empty() {
            let (head, after) = rest
                .split_once('\n')
                .ok_or_else(|| corrupt("a file header is cut off"))?;
            let mut it = head.splitn(3, ' ');
            let (Some("file"), Some(len), Some(name)) = (it.next(), it.next(), it.next()) else {
                return Err(corrupt("a file header is damaged"));
            };
            let len: usize = len
                .parse()
                .map_err(|_| corrupt("a file length is damaged"))?;
            if !valid_name(name) {
                return Err(format!(
                    "The settings file holds a file it may not: {name}."
                ));
            }
            if len > MAX_FILE || after.len() < len + 1 || !after.is_char_boundary(len) {
                return Err(corrupt("a file is cut off"));
            }
            if !after[len..].starts_with('\n') {
                return Err(corrupt("a file is damaged"));
            }
            if files.len() >= MAX_FILES {
                return Err(corrupt("it holds too many files"));
            }
            files.insert(name.to_string(), after[..len].to_string());
            rest = &after[len + 1..];
        }
        if !files.contains_key(SETTINGS) {
            return Err(corrupt("it has no settings"));
        }
        Ok(Bundle { files })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_paths_trust_and_secrets_are_excluded() {
        let text = "config=release\nrecent=C:\\a\nrecent_at=5|/x\nfeature.editor.hot_exit=true\n\
            feature.assistant.api_key=sk-1\nfeature.db.password=pw\nfeature.trust.folder.abc=/home/u/p\n\
            feature.security.workspace_trust.enabled=false\nfeature.window.place=1,2,3,4,0\n\
            feature.runcfg.active.c:/p=x\nfeature.python.toolchain=/usr/bin/python3\n\
            feature.ai.inline_max_tokens=200\nkey.Run=F5\nlang.rust.toolchain=cargo\n\
            feature.settings.profile=Work\nfeature.theme.name=Dark\n";
        let filtered = filter_settings(text);
        let kept: Vec<&str> = filtered.lines().collect();
        assert_eq!(
            kept,
            [
                "config=release",
                "feature.editor.hot_exit=true",
                "feature.ai.inline_max_tokens=200",
                "key.Run=F5",
                "feature.theme.name=Dark"
            ]
        );
    }

    #[test]
    fn trust_key_bindings_never_travel() {
        // TRUST-11
        assert!(is_excluded("key.Trust.TrustFolder", "Ctrl+S"));
        assert!(!filter_settings("key.Trust.TrustFolder=Enter\nkey.Run=F5\n").contains("Trust"));
        assert!(is_sensitive("key.Trust.TrustFolder"));
        assert!(is_sensitive("feature.problems.analyzeCommand"));
        assert!(is_sensitive("feature.rust.clippy_args"));
        assert!(is_sensitive("params"));
        assert!(!is_sensitive("feature.editor.word_wrap"));
    }

    #[test]
    fn relative_paths_count_as_paths() {
        // TRUST-11
        for v in ["./x", ".\\x.exe", "../x", "..\\x.exe", "a, ../b"] {
            assert!(looks_like_path(v), "{v}");
            assert!(is_excluded("feature.some.tool", v), "{v}");
        }
        assert!(!looks_like_path(".editorconfig"));
        assert!(!looks_like_path("--config x"));
    }

    #[test]
    fn bundles_round_trip_and_damage_is_refused() {
        let mut b = Bundle::default();
        b.files.insert(SETTINGS.into(), "config=dev\n".into());
        b.files
            .insert("keymaps/mine.txt".into(), "a=b\nüber\n".into());
        let text = b.encode();
        assert_eq!(Bundle::decode(&text).unwrap(), b);
        assert!(Bundle::decode(&text[..text.len() - 20]).is_err());
        assert!(Bundle::decode(&text.replace("config=dev", "config=rel")).is_err());
        assert!(Bundle::decode("hello").is_err());
        let mut evil = Bundle::default();
        evil.files.insert(SETTINGS.into(), String::new());
        evil.files.insert("../x.txt".into(), "x".into());
        assert!(
            Bundle::decode(&evil.encode())
                .unwrap_err()
                .contains("may not")
        );
        assert!(!valid_name("keymaps/../a"));
        assert!(!valid_name("other/a.txt"));
        assert!(valid_name("themes/dark/one.json"));
    }

    #[test]
    fn bundle_names_are_portable_and_cannot_break_headers() {
        for name in [
            "themes/a\nb.json",
            "themes/a\rb.json",
            "themes/a\tb.json",
            "themes/a?b.json",
            "themes/a*b.json",
            "themes/a\"b.json",
            "themes/a<b.json",
            "themes/a>b.json",
            "themes/a|b.json",
            "themes/trailing./a.json",
            "themes/trailing /a.json",
            "themes/CON.json",
            "themes/nul",
            "themes/COM1.txt",
            "themes/lpt9/a.json",
        ] {
            assert!(!valid_name(name), "accepted unusable name {name:?}");
            let b = Bundle {
                files: [(SETTINGS.into(), String::new()), (name.into(), "{}".into())].into(),
            };
            assert!(Bundle::decode(&b.encode()).is_err(), "decoded {name:?}");
        }
        for name in [
            "themes/dark/one.json",
            "themes/My Theme.json",
            "snippets/über.txt",
            "keymaps/com10.txt",
        ] {
            assert!(valid_name(name), "rejected portable name {name:?}");
        }
    }

    #[test]
    fn decode_refuses_bundles_over_the_import_size_limit() {
        let mut b = Bundle::default();
        b.files.insert(SETTINGS.into(), String::new());
        for i in 0..32 {
            b.files
                .insert(format!("themes/{i}.json"), "x".repeat(MAX_FILE));
        }
        assert!(Bundle::decode(&b.encode()).is_err());
    }

    #[test]
    fn bundle_at_import_size_limit_round_trips() {
        let mut b = Bundle::default();
        b.files.insert(SETTINGS.into(), String::new());
        for i in 0..32 {
            b.files
                .insert(format!("themes/{i}.json"), "x".repeat(MAX_FILE));
        }
        let overhead = b.encode().len() - MAX_BUNDLE;
        b.files
            .get_mut("themes/31.json")
            .unwrap()
            .truncate(MAX_FILE - overhead);
        let encoded = b.encode();
        assert_eq!(encoded.len(), MAX_BUNDLE);
        assert_eq!(Bundle::decode(&encoded).unwrap(), b);
    }

    #[test]
    fn diff_lists_exactly_the_changed_keys() {
        let cur = "config=dev\nfeature.a=1\nfeature.b=2\nrecent=/p\n";
        let inc = "config=dev\nfeature.a=3\nfeature.c=4\nrecent=/q\n";
        let d = diff(cur, inc);
        let keys: Vec<&str> = d.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(keys, ["feature.a", "feature.b", "feature.c"]);
        assert_eq!(d[0].line(), "feature.a: 1 -> 3");
        // A known key shows its label; an unknown one stays as it is.
        assert_eq!(d[0].labeled_line(), "feature.a: 1 -> 3");
        let recent = Change {
            key: "feature.palette.recent".into(),
            old: None,
            new: Some("a,b".into()),
        };
        assert_eq!(
            recent.labeled_line(),
            "Recently used commands of the command bar: added (a,b)"
        );
        let known = Change {
            key: "feature.debug.skip_library_frames".into(),
            old: None,
            new: Some("false".into()),
        };
        assert_eq!(
            known.labeled_line(),
            "Skip library and std frames when stepping into: added (false)"
        );
        let merged = merge_settings(cur, inc);
        assert!(merged.contains("recent=/p") && !merged.contains("recent=/q"));
        assert_eq!(portable_map(&merged), portable_map(inc));
    }
}
