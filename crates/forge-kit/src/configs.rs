//! Build configurations: Debug and Release (Cargo's `dev` and `release`
//! profiles) and custom ones a project defines, each a `[profile.NAME]`
//! in its `Cargo.toml` that inherits from another.  The options are
//! described once ([`OPTIONS`]) for the Build Configurations dialog,
//! which shows a configuration's effective values and writes only those
//! that differ from what it inherits.

use std::collections::BTreeMap;

/// What an option's control edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionKind {
    /// A combo box: `(TOML value, label)`; an empty value is "not set".
    Choice(&'static [(&'static str, &'static str)]),
    /// A check box: `true` / `false`.
    Flag,
    /// A number.
    Number,
}

/// One profile setting.
#[derive(Clone, Copy, Debug)]
pub struct OptionDef {
    /// The key in `[profile.NAME]`.
    pub key: &'static str,
    pub label: &'static str,
    /// The dialog page it is on.
    pub page: &'static str,
    pub kind: OptionKind,
    pub hint: &'static str,
}

/// The dialog's pages, in order.
pub const PAGES: &[&str] = &["Code Generation", "Linking", "Debugging"];

pub const OPTIONS: &[OptionDef] = &[
    OptionDef {
        key: "opt-level",
        label: "Optimization level",
        page: "Code Generation",
        kind: OptionKind::Choice(&[
            ("0", "0 - none (fastest build)"),
            ("1", "1 - basic"),
            ("2", "2 - some"),
            ("3", "3 - all (fastest code)"),
            ("\"s\"", "s - small code"),
            ("\"z\"", "z - smallest code"),
        ]),
        hint: "How hard the compiler optimizes (-C opt-level).",
    },
    OptionDef {
        key: "codegen-units",
        label: "Codegen units",
        page: "Code Generation",
        kind: OptionKind::Number,
        hint: "Parallel code generation units: more builds faster, 1 gives the best code.",
    },
    OptionDef {
        key: "incremental",
        label: "Incremental compilation",
        page: "Code Generation",
        kind: OptionKind::Flag,
        hint: "Reuse work from the previous build (faster rebuilds).",
    },
    OptionDef {
        key: "lto",
        label: "Link-time optimization",
        page: "Linking",
        kind: OptionKind::Choice(&[
            ("false", "Off (this crate only)"),
            ("\"off\"", "None"),
            ("\"thin\"", "Thin (all crates, quick)"),
            ("\"fat\"", "Fat (all crates, best)"),
        ]),
        hint: "Optimize across crates while linking.",
    },
    OptionDef {
        key: "strip",
        label: "Strip",
        page: "Linking",
        kind: OptionKind::Choice(&[
            ("\"none\"", "Nothing"),
            ("\"debuginfo\"", "Debug information"),
            ("\"symbols\"", "Symbols too (smallest)"),
        ]),
        hint: "What is removed from the executable.",
    },
    OptionDef {
        key: "panic",
        label: "Panic strategy",
        page: "Linking",
        kind: OptionKind::Choice(&[
            ("\"unwind\"", "Unwind"),
            (
                "\"abort\"",
                "Abort (smaller; thread panics end the program)",
            ),
        ]),
        hint: "What a panic does.",
    },
    OptionDef {
        key: "rpath",
        label: "Set rpath",
        page: "Linking",
        kind: OptionKind::Flag,
        hint: "Record library search paths in the executable (Unix).",
    },
    OptionDef {
        key: "debug",
        label: "Debug information",
        page: "Debugging",
        kind: OptionKind::Choice(&[
            ("false", "None"),
            ("\"line-tables-only\"", "Line tables only"),
            ("\"limited\"", "Limited"),
            ("true", "Full"),
        ]),
        hint: "Debug information for debuggers and backtraces.",
    },
    OptionDef {
        key: "debug-assertions",
        label: "Debug assertions",
        page: "Debugging",
        kind: OptionKind::Flag,
        hint: "debug_assert! and cfg(debug_assertions) code.",
    },
    OptionDef {
        key: "overflow-checks",
        label: "Overflow checks",
        page: "Debugging",
        kind: OptionKind::Flag,
        hint: "Panic on integer overflow.",
    },
    OptionDef {
        key: "split-debuginfo",
        label: "Split debug information",
        page: "Debugging",
        kind: OptionKind::Choice(&[
            ("", "Platform default"),
            ("\"off\"", "Off"),
            ("\"packed\"", "Packed"),
            ("\"unpacked\"", "Unpacked"),
        ]),
        hint: "Whether debug information goes into separate files.",
    },
];

/// Cargo's built-in values of a base profile.
fn builtin(profile: &str, key: &str) -> &'static str {
    let release = profile == "release";
    match key {
        "opt-level" => {
            if release {
                "3"
            } else {
                "0"
            }
        }
        "codegen-units" => {
            if release {
                "16"
            } else {
                "256"
            }
        }
        "incremental" | "debug" | "debug-assertions" | "overflow-checks" => {
            if release {
                "false"
            } else {
                "true"
            }
        }
        "lto" => "false",
        // Since Cargo 1.77 a release build without debug information
        // strips it.
        "strip" => {
            if release {
                "\"debuginfo\""
            } else {
                "\"none\""
            }
        }
        "panic" => "\"unwind\"",
        "rpath" => "false",
        _ => "",
    }
}

/// The spelling of a value the dialog uses (`debug = 2` is `true`,
/// `strip = true` is `"symbols"`).
pub fn canonical(key: &str, value: &str) -> String {
    let v = value.trim();
    let s = match (key, v) {
        ("debug", "0" | "\"none\"") => "false",
        ("debug", "1") => "\"limited\"",
        ("debug", "2" | "\"full\"") => "true",
        ("strip", "false") => "\"none\"",
        ("strip", "true") => "\"symbols\"",
        ("lto", "true") => "\"fat\"",
        ("opt-level", "\"0\"" | "\"1\"" | "\"2\"" | "\"3\"") => {
            return v.trim_matches('"').to_string();
        }
        _ => v,
    };
    s.to_string()
}

/// A configuration as the project's manifest defines it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct BuildConfig {
    /// The Cargo profile: `dev`, `release`, or a custom name.
    pub profile: String,
    /// What a custom profile inherits from (`dev`, `release`, another).
    pub inherits: Option<String>,
    /// Values set in the manifest, by key, as TOML text.
    pub values: BTreeMap<String, String>,
}

impl BuildConfig {
    /// The name the IDE shows: Debug, Release, or the profile's name.
    pub fn display_name(&self) -> String {
        display_name(&self.profile)
    }
}

pub fn display_name(profile: &str) -> String {
    match profile {
        "dev" => "Debug".into(),
        "release" => "Release".into(),
        p => p.to_string(),
    }
}

/// The profile a display name stands for.
pub fn profile_of(name: &str) -> String {
    match name {
        "Debug" => "dev".into(),
        "Release" => "release".into(),
        n => n.to_string(),
    }
}

/// The configurations of a manifest: Debug, Release, then its custom
/// profiles in the order they appear.
pub fn read_configs(manifest: &str) -> Vec<BuildConfig> {
    let doc = manifest.parse::<toml_edit::DocumentMut>().ok();
    let profiles = doc
        .as_ref()
        .and_then(|d| d.get("profile"))
        .and_then(|p| p.as_table_like());
    let read = |name: &str| {
        let table = profiles
            .and_then(|p| p.get(name))
            .and_then(|t| t.as_table_like());
        let mut c = BuildConfig {
            profile: name.to_string(),
            ..Default::default()
        };
        if let Some(t) = table {
            c.inherits = t
                .get("inherits")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            c.values = OPTIONS
                .iter()
                .filter_map(|o| {
                    t.get(o.key)
                        .and_then(|v| v.as_value())
                        .map(|v| (o.key.to_string(), canonical(o.key, &v.to_string())))
                })
                .collect();
        }
        c
    };
    let custom = profiles
        .into_iter()
        .flat_map(|p| p.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>())
        .filter(|k| {
            !matches!(
                k.as_str(),
                "dev" | "release" | "test" | "bench" | "doc" | "build-override"
            )
        });
    ["dev".to_string(), "release".to_string()]
        .into_iter()
        .chain(custom)
        .map(|n| read(&n))
        .collect()
}

/// The value `key` has in configuration `profile`: its own, or what it
/// inherits, down to Cargo's built-in one.
pub fn effective(configs: &[BuildConfig], profile: &str, key: &str) -> String {
    let mut name = profile.to_string();
    for _ in 0..16 {
        let Some(c) = configs.iter().find(|c| c.profile == name) else {
            break;
        };
        if let Some(v) = c.values.get(key) {
            return v.clone();
        }
        match (&c.inherits, name.as_str()) {
            (_, "dev" | "release") => return builtin(&name, key).to_string(),
            (Some(parent), _) => name = parent.clone(),
            (None, _) => break,
        }
    }
    builtin("dev", key).to_string()
}

/// Why `name` cannot be a new configuration's profile name, if it cannot.
pub fn invalid_name(configs: &[BuildConfig], name: &str) -> Option<String> {
    let reserved = [
        "dev",
        "release",
        "test",
        "bench",
        "doc",
        "debug",
        "build",
        "check",
        "build-override",
        "Debug",
        "Release",
    ];
    if name.is_empty() {
        Some("A configuration needs a name.".into())
    } else if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        || name.starts_with('-')
    {
        Some("Use letters, digits, - and _ only.".into())
    } else if reserved.iter().any(|r| r.eq_ignore_ascii_case(name)) {
        Some(format!("{name} is reserved by Cargo."))
    } else if configs.iter().any(|c| c.profile.eq_ignore_ascii_case(name)) {
        Some(format!("There is already a configuration {name}."))
    } else {
        None
    }
}

/// `manifest` with its profiles set to `configs`: a configuration that
/// changed gets the values that differ from what it inherits (other keys
/// in its table are kept), one that did not is left as written; custom
/// profiles not in `configs` are deleted.
pub fn write_configs(manifest: &str, configs: &[BuildConfig]) -> Result<String, String> {
    let before = read_configs(manifest);
    let mut doc = manifest
        .strip_prefix('\u{FEFF}')
        .unwrap_or(manifest)
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| e.to_string())?;
    let root = doc.as_table_mut();
    if !root.contains_key("profile") {
        let mut t = toml_edit::Table::new();
        t.set_implicit(true);
        root.insert("profile", toml_edit::Item::Table(t));
    }
    let profiles = root["profile"]
        .as_table_like_mut()
        .ok_or("[profile] is not a table")?;
    let wanted: Vec<&str> = configs.iter().map(|c| c.profile.as_str()).collect();
    let stale: Vec<String> = profiles
        .iter()
        .map(|(k, _)| k.to_string())
        .filter(|k| {
            !matches!(
                k.as_str(),
                "dev" | "release" | "test" | "bench" | "doc" | "build-override"
            ) && !wanted.contains(&k.as_str())
        })
        .collect();
    for k in stale {
        profiles.remove(&k);
    }
    for c in configs.iter().filter(|c| !before.contains(c)) {
        // What the configuration inherits decides what it needs to say.
        let parent = |key: &str| match (c.profile.as_str(), &c.inherits) {
            ("dev" | "release", _) => builtin(&c.profile, key).to_string(),
            (_, Some(p)) => effective(configs, p, key),
            (_, None) => builtin("dev", key).to_string(),
        };
        let mut entries: Vec<(&str, toml_edit::Value)> = Vec::new();
        if let Some(p) = c
            .inherits
            .as_ref()
            .filter(|_| !matches!(c.profile.as_str(), "dev" | "release"))
        {
            entries.push(("inherits", p.as_str().into()));
        }
        for o in OPTIONS {
            if let Some(v) = c
                .values
                .get(o.key)
                .filter(|v| !v.is_empty() && **v != parent(o.key))
            {
                entries.push((
                    o.key,
                    v.parse::<toml_edit::Value>()
                        .map_err(|e| format!("{}: {e}", o.key))?,
                ));
            }
        }
        let exists = profiles.get(&c.profile).is_some();
        if !exists && entries.is_empty() {
            continue;
        }
        if !exists {
            profiles.insert(&c.profile, toml_edit::Item::Table(toml_edit::Table::new()));
        }
        let table = profiles
            .get_mut(&c.profile)
            .and_then(|t| t.as_table_like_mut())
            .ok_or_else(|| format!("[profile.{}] is not a table", c.profile))?;
        table.remove("inherits");
        for o in OPTIONS {
            table.remove(o.key);
        }
        for (k, v) in entries {
            table.insert(k, toml_edit::Item::Value(v));
        }
    }
    Ok(crate::codegen::toml_roundtrip(manifest, &doc))
}

/// `cargo build`'s arguments for configuration `profile`.
pub fn cargo_profile_args(profile: &str) -> Vec<String> {
    match profile {
        "dev" | "" => Vec::new(),
        "release" => vec!["--release".into()],
        p => vec!["--profile".into(), p.into()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = "[package]\nname = \"app\"\n\n# The shipping build.\n[profile.release]\nopt-level = 3\nlto = \"fat\"\nstrip = true\ncustom-key = 1\n\n[profile.profiling]\ninherits = \"release\"\ndebug = 2\n";

    #[test]
    fn configurations_are_read_with_what_they_inherit() {
        let c = read_configs(MANIFEST);
        assert_eq!(
            c.iter().map(BuildConfig::display_name).collect::<Vec<_>>(),
            ["Debug", "Release", "profiling"]
        );
        assert_eq!(
            c[1].values["strip"], "\"symbols\"",
            "strip = true is spelled as the dialog shows it"
        );
        assert_eq!(c[2].inherits.as_deref(), Some("release"));
        assert_eq!(effective(&c, "profiling", "debug"), "true");
        assert_eq!(
            effective(&c, "profiling", "lto"),
            "\"fat\"",
            "from release's manifest value"
        );
        assert_eq!(
            effective(&c, "profiling", "codegen-units"),
            "16",
            "from Cargo's release default"
        );
        assert_eq!(effective(&c, "dev", "opt-level"), "0");
    }

    #[test]
    fn writing_keeps_the_rest_and_only_writes_differences() {
        let mut c = read_configs(MANIFEST);
        // A new configuration from Release, small instead of fast.
        let mut small = BuildConfig {
            profile: "small".into(),
            inherits: Some("release".into()),
            ..Default::default()
        };
        small.values.insert("opt-level".into(), "\"z\"".into());
        small.values.insert("lto".into(), "\"fat\"".into()); // as inherited: not written
        c.push(small);
        c.retain(|x| x.profile != "profiling");
        let out = write_configs(MANIFEST, &c).unwrap();
        assert!(
            out.contains("# The shipping build.\n[profile.release]")
                && out.contains("custom-key = 1"),
            "{out}"
        );
        assert!(
            out.contains("[profile.small]\ninherits = \"release\"\nopt-level = \"z\"\n"),
            "{out}"
        );
        assert!(
            !out.contains("profiling"),
            "a deleted configuration goes: {out}"
        );
        assert!(
            out.contains(
                "opt-level = 3
"
            ),
            "an unchanged configuration stays as written: {out}"
        );
        assert_eq!(
            read_configs(&out),
            c.iter()
                .map(|x| {
                    let mut x = x.clone();
                    if x.profile == "small" {
                        x.values.remove("lto");
                    }
                    x
                })
                .collect::<Vec<_>>()
        );
        assert_eq!(cargo_profile_args("small"), ["--profile", "small"]);
        assert!(
            invalid_name(&c, "small").is_some()
                && invalid_name(&c, "Debug").is_some()
                && invalid_name(&c, "a b").is_some()
                && invalid_name(&c, "fast-2").is_none()
        );
    }
}
