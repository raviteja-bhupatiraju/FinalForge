//! What the install catalog (`install.rs`) and the project wizards know about the web languages without linking them:
//! the npm packages of their servers and the ids.  (The languages themselves are in the `forge-lang-web` crate.)

/// The npm packages of the language servers (TypeScript 7's compiler is
/// its language server).
pub const SERVER_PACKAGES: &[&str] = &["vscode-langservers-extracted", "typescript"];

/// The npm package of the Emmet language server (optional: installed by
/// hand, `npm install --global @olrtg/emmet-language-server`).
pub const EMMET_PACKAGE: &str = "@olrtg/emmet-language-server";

/// The arguments of `npm` that install every web language server.
pub fn install_args() -> Vec<String> {
    ["install", "--global"]
        .iter()
        .chain(SERVER_PACKAGES)
        .map(|s| s.to_string())
        .collect()
}

/// `npm install --global ...`, for messages.
pub fn install_command() -> String {
    format!("npm {}", install_args().join(" "))
}

/// The ids of the web languages.
pub const IDS: &[&str] = &["html", "css", "javascript", "json"];

/// Whether `id` is one of the web languages.
pub fn is_web(id: &str) -> bool {
    IDS.contains(&id)
}

/// The characters typed in an editor that ask for
/// completions: the servers' trigger characters (`<`, `"`, `=`, `:`,
/// Emmet's `>`, `*`, digits, ...), not letters (typing a word asks
/// anyway) or blanks.
pub fn completion_triggers(server: &[String], companion: &[String]) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    for t in server.iter().chain(companion) {
        let mut cs = t.chars();
        let (Some(c), None) = (cs.next(), cs.next()) else {
            continue;
        };
        if c.is_alphabetic() || c.is_whitespace() || c == '_' || out.contains(&c) {
            continue;
        }
        out.push(c);
    }
    out
}
