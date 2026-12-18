//! A data model with serde: one set of types, read and written as JSON
//! and TOML.  The attributes show the usual needs: renamed fields,
//! defaults, optional fields left out, an enum tagged by a field, and a
//! field with a format of its own (a `Duration` as seconds).

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// A project's build settings (project.toml is an example).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Project {
    pub name: String,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    /// Written as whole seconds.
    #[serde(with = "seconds", default = "default_timeout")]
    pub build_timeout: Duration,
    #[serde(default)]
    pub steps: Vec<Step>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
}

/// A build step, told apart by its `type` field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Step {
    Run {
        command: String,
        #[serde(default)]
        args: Vec<String>,
    },
    Copy {
        from: String,
        to: String,
    },
    Test,
}

fn default_version() -> String {
    "0.1.0".into()
}

fn default_timeout() -> Duration {
    Duration::from_secs(600)
}

/// A `Duration` as a number of seconds.
mod seconds {
    use std::time::Duration;

    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(d: &Duration, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u64(d.as_secs())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Duration, D::Error> {
        u64::deserialize(d).map(Duration::from_secs)
    }
}

pub fn from_json(text: &str) -> serde_json::Result<Project> {
    serde_json::from_str(text)
}

pub fn to_json(project: &Project) -> serde_json::Result<String> {
    serde_json::to_string_pretty(project)
}

pub fn from_toml(text: &str) -> Result<Project, toml::de::Error> {
    toml::from_str(text)
}

pub fn to_toml(project: &Project) -> Result<String, toml::ser::Error> {
    toml::to_string_pretty(project)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Project {
        from_toml(include_str!("../project.toml")).unwrap()
    }

    #[test]
    fn reads_the_sample() {
        let p = sample();
        assert_eq!(p.name, "demo");
        assert_eq!(p.build_timeout, Duration::from_secs(90));
        assert_eq!(p.steps[1], Step::Test);
        assert_eq!(p.version, "0.1.0", "the default");
    }

    #[test]
    fn round_trips_through_json_and_toml() {
        let p = sample();
        assert_eq!(from_json(&to_json(&p).unwrap()).unwrap(), p);
        assert_eq!(from_toml(&to_toml(&p).unwrap()).unwrap(), p);
    }

    #[test]
    fn the_json_shape() {
        let p = Project { name: "x".into(), version: "1.0.0".into(), authors: vec![], homepage: None, build_timeout: Duration::from_secs(5), steps: vec![Step::Copy { from: "a".into(), to: "b".into() }], env: BTreeMap::new() };
        let json: serde_json::Value = serde_json::from_str(&to_json(&p).unwrap()).unwrap();
        assert_eq!(json, serde_json::json!({"name": "x", "version": "1.0.0", "build-timeout": 5, "steps": [{"type": "copy", "from": "a", "to": "b"}]}));
    }

    #[test]
    fn unknown_fields_are_errors() {
        let e = from_json(r#"{"name": "x", "colour": "red"}"#).unwrap_err();
        assert!(e.to_string().contains("unknown field `colour`"), "{e}");
    }
}
