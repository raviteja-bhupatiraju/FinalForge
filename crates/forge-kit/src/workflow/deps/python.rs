//! Read-only Python distribution requirements and Pixi environment packages.
use super::{Dependency, DocumentMut, Item};

pub(super) fn read(text: &str, standalone_pixi: bool) -> Vec<Dependency> {
    let Ok(doc) = text.trim_start_matches('\u{feff}').parse::<DocumentMut>() else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    let project = doc.get("project");
    requirements(
        project.and_then(|p| p.get("dependencies")),
        "PyPI",
        &mut rows,
    );
    for (groups, prefix) in [
        (
            project.and_then(|p| p.get("optional-dependencies")),
            "optional",
        ),
        (doc.get("dependency-groups"), "group"),
    ] {
        if let Some(groups) = groups.and_then(Item::as_table_like) {
            for (name, deps) in groups.iter() {
                requirements(Some(deps), &format!("PyPI {prefix} {name}"), &mut rows);
            }
        }
    }
    let tool = doc.get("tool");
    requirements(
        tool.and_then(|t| t.get("uv")?.get("dev-dependencies")),
        "PyPI dev",
        &mut rows,
    );
    if let Some(pixi) = if standalone_pixi {
        Some(doc.as_item())
    } else {
        tool.and_then(|t| t.get("pixi"))
    } {
        pixi_group(pixi, "", &mut rows);
    }
    rows
}

fn requirements(item: Option<&Item>, group: &str, rows: &mut Vec<Dependency>) {
    if let Some(requirements) = item.and_then(Item::as_array) {
        for requirement in requirements
            .iter()
            .filter_map(|v| v.as_str())
            .map(str::trim)
        {
            let end = requirement
                .find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_' | '.'))
                .unwrap_or(requirement.len());
            if end > 0 {
                rows.push(row(&requirement[..end], requirement[end..].trim(), group));
            }
        }
    }
}

fn row(name: &str, version: &str, group: &str) -> Dependency {
    Dependency {
        name: name.into(),
        version: version.into(),
        group: Some(group.into()),
        default_features: true,
        ..Dependency::default()
    }
}

fn pixi_group(item: &Item, qualifier: &str, rows: &mut Vec<Dependency>) {
    for (table, source) in [
        ("dependencies", "conda"),
        ("host-dependencies", "conda host"),
        ("build-dependencies", "conda build"),
        ("pypi-dependencies", "PyPI"),
    ] {
        if let Some(deps) = item.get(table).and_then(Item::as_table_like) {
            for (name, spec) in deps.iter() {
                let version = spec
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| spec.to_string().trim().to_owned());
                rows.push(row(name, &version, &format!("{source}{qualifier}")));
            }
        }
    }
    for key in ["feature", "target"] {
        if let Some(groups) = item.get(key).and_then(Item::as_table_like) {
            for (name, group) in groups.iter() {
                pixi_group(group, &format!("{qualifier} {key} {name}"), rows);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uv_requirements_keep_constraints_and_group_names() {
        let rows = read(
            r#"[project]
dependencies = ["pillow>=10"]
[project.optional-dependencies]
http = ["requests[socks]>=2 ; python_version >= '3.10'"]
[dependency-groups]
dev = ["pytest~=8"]
"#,
            false,
        );
        assert_eq!(
            rows,
            vec![
                row("pillow", ">=10", "PyPI"),
                row(
                    "requests",
                    "[socks]>=2 ; python_version >= '3.10'",
                    "PyPI optional http"
                ),
                row("pytest", "~=8", "PyPI group dev")
            ]
        );
    }

    #[test]
    fn pixi_conda_and_python_requirements_stay_distinct() {
        let rows = read(
            r#"[tool.pixi.dependencies]
numpy = ">=2"
[tool.pixi.feature.test.pypi-dependencies]
numpy = "<3"
"#,
            false,
        );
        assert_eq!(
            rows,
            vec![
                row("numpy", ">=2", "conda"),
                row("numpy", "<3", "PyPI feature test")
            ]
        );
    }
}
