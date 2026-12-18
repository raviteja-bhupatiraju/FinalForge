//! Which guide F1 opens where the focus is not on something with a page
//! of its own (a component, a property, a word): by tool window, and by
//! command id (the prefix before the dot).

/// The guide of the feature page `page` (`PageSpec::id`), `None` for a
/// page that has no guide of its own.
pub fn guide_for_page(page: &str) -> Option<&'static str> {
    Some(match page {
        "dbexplorer" | "sql" => "sql-database",
        "assistant" => "ai-assistant",
        "preview" => "form-designer",
        "problems" | "outline" | "references" => "code-editor",
        "scm" | "git" => "source-control",
        "terminal" => "terminal",
        "tests" => "testing",
        "coverage" => "coverage",
        "profiler" | "timeline" => "profiling",
        p if p.starts_with("debug.") => "debugging",
        _ => return None,
    })
}

/// The guide of command `id` (`DbExplorer.Properties`): by the part
/// before the dot.
pub fn guide_for_command(id: &str) -> Option<&'static str> {
    let prefix = id.split('.').next().unwrap_or("");
    Some(match prefix {
        "DbExplorer" | "SqlEditor" | "Qbe" | "DbDesigner" | "DataTools" | "DemoDb" => {
            "sql-database"
        }
        "Debug" | "debug" => "debugging",
        "Test" | "Coverage" => "testing",
        "Run" | "Toolchain" => "building-running",
        "Setup" | "Python" => "languages",
        "Craw" => "craw",
        "Wsl" => "wsl",
        "AI" | "ai" => "ai-assistant",
        "Tour" => "language-tours",
        "Onboarding" => "first-run",
        "Profiler" => "profiling",
        "Deps" | "deps" => "dependencies",
        "Nav" | "Search" | "Palette" | "Editor" | "Lint" | "Problems" => "code-editor",
        "git" => "source-control",
        "Web" => "web",
        "Help" | "Docs" => "finding-your-way",
        "View" => "window-layout",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_and_commands_find_their_guides() {
        assert_eq!(guide_for_page("dbexplorer"), Some("sql-database"));
        assert_eq!(guide_for_page("debug.locals"), Some("debugging"));
        assert_eq!(guide_for_page("nothing"), None);
        assert_eq!(guide_for_command("Qbe.New"), Some("sql-database"));
        assert_eq!(guide_for_command("Craw.Repl"), Some("craw"));
        assert_eq!(guide_for_command("Zzz.Other"), None);
    }
}
