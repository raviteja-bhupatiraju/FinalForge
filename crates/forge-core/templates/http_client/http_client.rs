//! $NAME: asks GitHub's web API about repositories with reqwest, several
//! at once, and reads the JSON answers into Rust types with serde.

use std::time::Duration;

use anyhow::{Context, Result};
use serde::Deserialize;

/// The fields of a repository this program uses (serde skips the rest).
#[derive(Debug, PartialEq, Deserialize)]
struct Repository {
    full_name: String,
    description: Option<String>,
    stargazers_count: u64,
    forks_count: u64,
    open_issues_count: u64,
    language: Option<String>,
    html_url: String,
}

impl Repository {
    /// A few lines about it.
    fn summary(&self) -> String {
        format!(
            "{} ({})\n  {}\n  {} stars, {} forks, {} open issues\n  {}\n",
            self.full_name,
            self.language.as_deref().unwrap_or("no language"),
            self.description.as_deref().unwrap_or("(no description)"),
            self.stargazers_count,
            self.forks_count,
            self.open_issues_count,
            self.html_url
        )
    }
}

/// GETs `owner/name` from the GitHub API.
async fn fetch(client: &reqwest::Client, repo: &str) -> Result<Repository> {
    let url = format!("https://api.github.com/repos/{repo}");
    let response = client.get(&url).send().await.with_context(|| format!("GET {url}"))?;
    let response = response.error_for_status().with_context(|| format!("GET {url}"))?;
    Ok(response.json().await?)
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut repos: Vec<String> = std::env::args().skip(1).collect();
    if repos.is_empty() {
        repos = vec!["rust-lang/rust".into(), "tokio-rs/tokio".into(), "seanmonstar/reqwest".into()];
    }
    // GitHub wants a User-Agent from every client.
    let client = reqwest::Client::builder()
        .user_agent(concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(20))
        .build()?;
    // Every request starts now; the answers are printed in order.
    let tasks: Vec<_> = repos
        .iter()
        .map(|repo| {
            let (client, repo) = (client.clone(), repo.clone());
            tokio::spawn(async move { fetch(&client, &repo).await })
        })
        .collect();
    for (repo, task) in repos.iter().zip(tasks) {
        match task.await? {
            Ok(r) => println!("{}", r.summary()),
            Err(e) => eprintln!("{repo}: {e:#}\n"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_fields_it_needs_and_skips_the_rest() {
        let json = r#"{"full_name": "a/b", "description": null, "stargazers_count": 3, "forks_count": 1,
            "open_issues_count": 0, "language": "Rust", "html_url": "https://github.com/a/b", "private": false}"#;
        let repo: Repository = serde_json::from_str(json).unwrap();
        assert_eq!(repo.language.as_deref(), Some("Rust"));
        assert!(repo.summary().contains("3 stars"));
        assert!(repo.summary().contains("(no description)"));
    }
}
