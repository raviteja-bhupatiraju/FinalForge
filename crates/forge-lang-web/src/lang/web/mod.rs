//! The web languages: HTML, CSS (with SCSS and Less), JavaScript with
//! TypeScript, and JSON.  None designs forms or is built by Final Forge;
//! each has a language server of the usual Node.js ones, found on the
//! PATH or in npm's global folder (`npm prefix -g`), or the command set in
//! Tools > Options > Languages:
//!
//! * `vscode-html-language-server`, `vscode-css-language-server` and
//!   `vscode-json-language-server` (npm `vscode-langservers-extracted`);
//! * for `.js`, `.jsx`, `.ts` and `.tsx` alike, TypeScript's own: the
//!   native compiler of TypeScript 7 and later (npm `typescript`) is a
//!   language server (`tsc --lsp --stdio`); with an older TypeScript,
//!   `typescript-language-server` (npm, over TypeScript's `tsserver`);
//! * beside the HTML and CSS servers, optionally, `emmet-language-server`
//!   (npm `@olrtg/emmet-language-server`, over VS Code's own Emmet,
//!   `@vscode/emmet-helper`): its abbreviations join the completions
//!   ([`companion`]).
//!
//! What VS Code's HTML extension adds to its server is the editor's here:
//! closing tags and attribute quotes typed for you (the HTML server's
//! `html/autoInsert`), tag names renamed together (linked editing),
//! Ctrl+Click on `href` and `src` (document links), color swatches in
//! CSS, Enter between tags and comments by the embedded language
//! (`crate::designer::ide::lsp` and `ccl::extra::CodeEdit`).
//!
//! [`install_command`] is the `npm i -g` line that installs them all.  The
//! JavaScript language has two project templates (a web page with its
//! style sheet and script, a Node.js program) and Node.js as its
//! toolchain; F9 serves a web project with [`serve`] (the IDE's `web`
//! feature) or runs `npm start`.

pub mod serve;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use ccl::extra::CodeLanguage;
use serde_json::json;

use super::{Comments, Language, LanguageServer, ProjectTemplate, ToolPaths, Toolchain};

pub use super::web_install::{
    EMMET_PACKAGE, IDS, SERVER_PACKAGES, install_args, install_command, is_web,
};

// ---- finding Node.js, npm and the servers -------------------------------------

/// The folders npm puts global commands in, besides the PATH: what `npm
/// prefix -g` says (asked once), `%APPDATA%\npm` on Windows, and Node's
/// own folder.
pub fn npm_global_dirs() -> &'static [PathBuf] {
    static DIRS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    DIRS.get_or_init(|| {
        let mut dirs = Vec::new();
        let bin = |prefix: PathBuf| {
            if cfg!(windows) {
                prefix
            } else {
                prefix.join("bin")
            }
        };
        if let Some(npm) = super::find_on_path("npm") {
            let mut c = std::process::Command::new(&npm);
            c.args(["prefix", "--global"])
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            crate::workflow::hide_console(&mut c);
            if let Ok(out) = c.output() {
                let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if out.status.success() && !p.is_empty() {
                    dirs.push(bin(PathBuf::from(p)));
                }
            }
        }
        if cfg!(windows) {
            if let Some(a) = std::env::var_os("APPDATA").filter(|a| !a.is_empty()) {
                dirs.push(PathBuf::from(a).join("npm"));
            }
            if let Some(p) = std::env::var_os("ProgramFiles").filter(|a| !a.is_empty()) {
                dirs.push(PathBuf::from(p).join("nodejs"));
            }
        } else if let Some(h) = super::home_dir() {
            dirs.push(h.join(".npm-global").join("bin"));
            dirs.push(h.join(".local").join("bin"));
            dirs.push(PathBuf::from("/usr/local/bin"));
        }
        if let Some(node) =
            super::find_on_path("node").and_then(|n| n.parent().map(Path::to_path_buf))
        {
            dirs.push(node);
        }
        dirs.dedup();
        dirs
    })
}

/// Command `name` of an npm package: on the PATH, else in npm's global
/// folders (`name.cmd` on Windows).
pub fn find_npm_command(name: &str) -> Option<PathBuf> {
    super::find_on_path(name).or_else(|| {
        let file = if cfg!(windows) {
            format!("{name}.cmd")
        } else {
            name.to_string()
        };
        npm_global_dirs()
            .iter()
            .map(|d| d.join(&file))
            .find(|p| p.is_file())
    })
}

/// `node`: `configured` when set, else on the PATH or where Node.js
/// installs.
pub fn find_node(configured: &str) -> Option<PathBuf> {
    super::locate_program(configured, "node", npm_global_dirs())
}

/// `npm` (beside the `node` found when it is not on the PATH).
pub fn find_npm(node_configured: &str) -> Option<PathBuf> {
    let beside = find_node(node_configured).and_then(|n| {
        let dir = n.parent()?.to_path_buf();
        [if cfg!(windows) { "npm.cmd" } else { "npm" }]
            .iter()
            .map(|f| dir.join(f))
            .find(|p| p.is_file())
    });
    if !node_configured.trim().is_empty() && beside.is_some() {
        return beside;
    }
    super::find_on_path("npm").or(beside)
}

/// The program and arguments that start npm command `shim` (`name.cmd`,
/// found by [`find_npm_command`]).  On Windows the shim is a batch file
/// that runs `node` on the package's script: that is started directly
/// (no `cmd.exe` between the IDE and the server, which then ends with
/// it).  Elsewhere (a link to the script) it runs as it is.
pub fn node_launch(shim: &Path, package: &str, command: &str) -> (PathBuf, Vec<String>) {
    let direct = (shim.to_path_buf(), Vec::new());
    if !shim
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd"))
    {
        return direct;
    }
    let Some(dir) = shim.parent() else {
        return direct;
    };
    let pkg = dir.join("node_modules").join(package);
    let Some(script) = package_bin(&pkg, command) else {
        return direct;
    };
    let node = [dir.join("node.exe")]
        .into_iter()
        .find(|p| p.is_file())
        .or_else(|| super::find_on_path("node"));
    match node {
        Some(node) if script.is_file() => (node, vec![script.to_string_lossy().into_owned()]),
        _ => direct,
    }
}

/// The script of command `command` of the npm package in `pkg` (its
/// `package.json`'s `bin`).
pub fn package_bin(pkg: &Path, command: &str) -> Option<PathBuf> {
    let text = std::fs::read_to_string(pkg.join("package.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let rel = match v.get("bin")? {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Object(m) => m.get(command)?.as_str()?.to_string(),
        _ => return None,
    };
    Some(pkg.join(rel))
}

/// The `start` script of the `package.json` in `dir`.
pub fn start_script(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("package.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v.get("scripts")?
        .get("start")?
        .as_str()
        .map(str::to_string)
        .filter(|s| !s.trim().is_empty())
}

// ---- the languages -----------------------------------------------------------

/// HTML.
pub struct Html;

impl Language for Html {
    fn companion_server(&self) -> Option<(&'static dyn LanguageServer, PathBuf, Vec<String>)> {
        companion(self.id()).map(|(s, p, a)| (s as &'static dyn LanguageServer, p, a))
    }
    fn id(&self) -> &'static str {
        "html"
    }
    fn name(&self) -> &'static str {
        "HTML"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["html", "htm", "xhtml"]
    }
    /// None: a page in any folder is served (its folder is the root).
    fn project_markers(&self) -> &'static [&'static str] {
        &[]
    }
    fn comments(&self) -> Comments {
        Comments {
            line: "",
            block: Some(("<!--", "-->")),
        }
    }
    fn highlighting(&self) -> CodeLanguage {
        CodeLanguage::Html
    }
    fn server(&self) -> Option<&dyn LanguageServer> {
        Some(&HTML_SERVER)
    }
}

/// CSS, SCSS and Less.
pub struct Css;

impl Language for Css {
    fn companion_server(&self) -> Option<(&'static dyn LanguageServer, PathBuf, Vec<String>)> {
        companion(self.id()).map(|(s, p, a)| (s as &'static dyn LanguageServer, p, a))
    }
    fn id(&self) -> &'static str {
        "css"
    }
    fn name(&self) -> &'static str {
        "CSS"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["css", "scss", "less"]
    }
    fn project_markers(&self) -> &'static [&'static str] {
        &[]
    }
    fn comments(&self) -> Comments {
        Comments {
            line: "",
            block: Some(("/*", "*/")),
        }
    }
    fn highlighting(&self) -> CodeLanguage {
        CodeLanguage::Css
    }
    fn lsp_language_id(&self, path: &Path) -> &'static str {
        match ext(path).as_str() {
            "scss" => "scss",
            "less" => "less",
            _ => "css",
        }
    }
    fn server(&self) -> Option<&dyn LanguageServer> {
        Some(&CSS_SERVER)
    }
}

/// JavaScript and TypeScript: one language server serves both.
pub struct JavaScript;

impl Language for JavaScript {
    fn tool_present(&self, key: &str, paths: &ToolPaths) -> Option<bool> {
        Some(match key {
            "node" => find_node(&paths.toolchain).is_some(),
            "emmet" => EMMET_SERVER.find().is_some(),
            _ => return None,
        })
    }
    fn id(&self) -> &'static str {
        "javascript"
    }
    fn name(&self) -> &'static str {
        "JavaScript"
    }
    fn uml_frontend(&self) -> Option<Box<dyn crate::model::Frontend>> {
        crate::model::symbols::frontend("javascript")
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx"]
    }
    fn project_markers(&self) -> &'static [&'static str] {
        &["package.json", "tsconfig.json", "jsconfig.json"]
    }
    fn comments(&self) -> Comments {
        Comments {
            line: "//",
            block: Some(("/*", "*/")),
        }
    }
    fn highlighting(&self) -> CodeLanguage {
        CodeLanguage::JavaScript
    }
    /// TypeScript files are TypeScript's.
    fn highlighting_of(&self, path: &Path) -> CodeLanguage {
        CodeLanguage::from_path(path)
    }
    fn lsp_language_id(&self, path: &Path) -> &'static str {
        match ext(path).as_str() {
            "jsx" => "javascriptreact",
            "ts" | "mts" | "cts" => "typescript",
            "tsx" => "typescriptreact",
            _ => "javascript",
        }
    }
    fn toolchain(&self) -> Option<&dyn Toolchain> {
        Some(&Node)
    }
    fn templates(&self) -> &'static [ProjectTemplate] {
        TEMPLATES
    }
    fn create_from_template(&self, key: &str, dir: &Path) -> std::io::Result<PathBuf> {
        create_template(key, dir)
    }
    fn server(&self) -> Option<&dyn LanguageServer> {
        Some(&TsServer)
    }
}

/// JSON (with comments: `.jsonc`).
pub struct Json;

impl Language for Json {
    fn id(&self) -> &'static str {
        "json"
    }
    fn name(&self) -> &'static str {
        "JSON"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["json", "jsonc"]
    }
    fn project_markers(&self) -> &'static [&'static str] {
        &[]
    }
    fn comments(&self) -> Comments {
        Comments {
            line: "//",
            block: Some(("/*", "*/")),
        }
    }
    fn highlighting(&self) -> CodeLanguage {
        CodeLanguage::Json
    }
    fn lsp_language_id(&self, path: &Path) -> &'static str {
        if ext(path) == "jsonc" {
            "jsonc"
        } else {
            "json"
        }
    }
    fn server(&self) -> Option<&dyn LanguageServer> {
        Some(&JSON_SERVER)
    }
}

fn ext(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Node.js, the JavaScript language's toolchain (it runs `npm start`).
pub struct Node;

impl Toolchain for Node {
    fn program(&self) -> &'static str {
        "node"
    }
    fn locate(&self, configured: &str) -> Option<PathBuf> {
        find_node(configured)
    }
    fn install_hint(&self) -> &'static str {
        if cfg!(target_os = "linux") {
            "Install Node.js: Tools > Check Dependencies installs it (your package manager, or the tarball in your home folder), or https://nodejs.org; or set node in Tools > Options > Languages."
        } else {
            "Install Node.js (https://nodejs.org; it brings npm), or set node in Tools > Options > Languages."
        }
    }
}

// ---- the language servers --------------------------------------------------------

/// A language server that is an npm package's command, run with
/// `--stdio`.
pub struct NodeServer {
    /// Its name in the status bar.
    pub name: &'static str,
    /// The command (`vscode-css-language-server`).
    pub command: &'static str,
    /// The npm package it comes in.
    pub package: &'static str,
    /// The language it serves (for its `initializationOptions`).
    lang: &'static str,
}

pub static HTML_SERVER: NodeServer = NodeServer {
    name: "vscode-html-language-server",
    command: "vscode-html-language-server",
    package: "vscode-langservers-extracted",
    lang: "html",
};
pub static CSS_SERVER: NodeServer = NodeServer {
    name: "vscode-css-language-server",
    command: "vscode-css-language-server",
    package: "vscode-langservers-extracted",
    lang: "css",
};
pub static JSON_SERVER: NodeServer = NodeServer {
    name: "vscode-json-language-server",
    command: "vscode-json-language-server",
    package: "vscode-langservers-extracted",
    lang: "json",
};
/// typescript-language-server, the TypeScript server before TypeScript 7.
pub static TS_LS: NodeServer = NodeServer {
    name: "typescript-language-server",
    command: "typescript-language-server",
    package: "typescript-language-server",
    lang: "javascript",
};
/// The Emmet language server: abbreviations as completions.
pub static EMMET_SERVER: NodeServer = NodeServer {
    name: "emmet-language-server",
    command: "emmet-language-server",
    package: EMMET_PACKAGE,
    lang: "emmet",
};

/// The second server of language `lang`'s files, when it has one and it
/// is installed: Emmet's for HTML and CSS (its completions join the main
/// server's, as VS Code's Emmet does).
pub fn companion(lang: &str) -> Option<(&'static NodeServer, PathBuf, Vec<String>)> {
    if !matches!(lang, "html" | "css") || std::env::var_os("FINAL_FORGE_NO_EMMET").is_some() {
        return None;
    }
    let (program, args) = EMMET_SERVER.command(&ToolPaths::default())?;
    Some((&EMMET_SERVER, program, args))
}

pub use super::web_install::completion_triggers;

impl NodeServer {
    /// Where its command is (`None`: not installed).
    pub fn find(&self) -> Option<PathBuf> {
        find_npm_command(self.command)
    }
}

impl LanguageServer for NodeServer {
    fn name(&self) -> &'static str {
        self.name
    }
    /// The command line set in Options (a path, or a command found like
    /// the servers), else the server found, with `--stdio`.
    fn command(&self, paths: &ToolPaths) -> Option<(PathBuf, Vec<String>)> {
        let custom = paths.server.trim();
        if !custom.is_empty() {
            let mut parts = crate::designer::shared::split_args(custom).into_iter();
            let first = parts.next()?;
            let cmd = Some(PathBuf::from(&first))
                .filter(|p| p.is_file())
                .or_else(|| find_npm_command(&first))?;
            return Some((cmd, parts.collect()));
        }
        let shim = self.find()?;
        let (program, mut args) = node_launch(&shim, self.package, self.command);
        args.push("--stdio".into());
        Some((program, args))
    }
    fn settings(&self) -> crate::lsp::ServerSettings {
        let initialization_options = match self.lang {
            "html" => json!({
                "provideFormatter": true,
                "embeddedLanguages": { "css": true, "javascript": true },
                "configurationSection": ["html", "css", "javascript"],
            }),
            "css" | "json" => json!({ "provideFormatter": true }),
            // VS Code's Emmet defaults.
            "emmet" => {
                json!({ "showExpandedAbbreviation": "always", "showAbbreviationSuggestions": true, "showSuggestionsAsSnippets": false })
            }
            _ => {
                // The `typescript` (before 7) of npm's global folder when
                // the project has none of its own.
                let tsserver = global_typescript()
                    .filter(|t| t.tsserver.is_some())
                    .map(|t| t.dir.join("lib"));
                let mut o = json!({ "hostInfo": "Final Forge", "preferences": { "includeCompletionsForModuleExports": true, "includeCompletionsWithInsertText": true } });
                if let Some(t) = tsserver {
                    o["tsserver"] = json!({ "fallbackPath": t.to_string_lossy() });
                }
                o
            }
        };
        // The `workspace/configuration` sections they ask for: the CSS
        // server fails on a `null` one.
        // VS Code's defaults.
        let css = json!({
            "validate": true,
            "lint": {},
            "completion": { "triggerPropertyValueCompletion": true, "completePropertyWithSemicolon": true },
            "hover": { "documentation": true, "references": true },
            "format": { "enable": true, "newlineBetweenSelectors": true, "newlineBetweenRules": true, "spaceAroundSelectorSeparator": false, "braceStyle": "collapse", "preserveNewLines": true },
        });
        let configuration = match self.lang {
            // `autoClosingTags` leaves closing tags to `html/autoInsert`
            // (the editor asks for them as `>` and `</` are typed) instead
            // of offering them as completions.
            "html" => json!({
                "html": {
                    "validate": { "scripts": true, "styles": true },
                    "suggest": { "html5": true },
                    "hover": { "documentation": true, "references": true },
                    "autoClosingTags": true,
                    "autoCreateQuotes": true,
                    "completion": { "attributeDefaultValue": "doublequotes" },
                    "format": {
                        "enable": true,
                        "wrapLineLength": 120,
                        "unformatted": "wbr",
                        "contentUnformatted": "pre,code,textarea",
                        "indentInnerHtml": false,
                        "preserveNewLines": true,
                        "indentHandlebars": false,
                        "endWithNewline": false,
                        "extraLiners": "head, body, /html",
                        "wrapAttributes": "auto",
                        "templating": false,
                        "unformattedContentDelimiter": "",
                    },
                },
                "css": css,
                "javascript": { "validate": { "enable": true }, "format": { "enable": true } },
                "js/ts": { "implicitProjectConfig": { "checkJs": false } },
            }),
            "css" => json!({ "css": css, "scss": css, "less": css }),
            "json" => {
                json!({ "json": { "validate": { "enable": true }, "format": { "enable": true } } })
            }
            _ => serde_json::Value::Null,
        };
        crate::lsp::ServerSettings {
            initialization_options,
            section: String::new(),
            configuration,
        }
    }
    /// Any folder does: the open project folder, else the file's.
    fn needs_project(&self) -> bool {
        false
    }
    fn not_found(&self) -> (String, String) {
        (
            format!("{}: not found", self.name),
            format!(
                "{} was not found: Tools > Install Web Language Servers installs it ({}), or set it in Tools > Options > Languages. Syntax highlighting only.",
                self.name,
                install_command()
            ),
        )
    }
}

/// A TypeScript installed with npm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeScript {
    /// Its package folder (`.../node_modules/typescript`).
    pub dir: PathBuf,
    /// Its major version.
    pub major: u32,
    /// Its native compiler (TypeScript 7 and later), the language server.
    pub native: Option<PathBuf>,
    /// Its `tsserver.js` (before 7).
    pub tsserver: Option<PathBuf>,
}

/// The `node_modules` folders of npm's global packages.
pub fn global_node_modules() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = npm_global_dirs().to_vec();
    if let Some(d) = super::find_on_path("tsc").and_then(|t| t.parent().map(Path::to_path_buf)) {
        dirs.insert(0, d);
    }
    let mut out: Vec<PathBuf> = dirs
        .iter()
        .map(|d| {
            if cfg!(windows) {
                d.join("node_modules")
            } else {
                d.parent().map_or_else(
                    || d.join("node_modules"),
                    |p| p.join("lib").join("node_modules"),
                )
            }
        })
        .filter(|m| m.is_dir())
        .collect();
    out.dedup();
    out
}

/// The TypeScript package in `dir`, when it is one.
pub fn typescript_in(dir: &Path) -> Option<TypeScript> {
    let text = std::fs::read_to_string(dir.join("package.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let major = v
        .get("version")?
        .as_str()?
        .split('.')
        .next()?
        .parse()
        .ok()?;
    let tsserver = Some(dir.join("lib").join("tsserver.js")).filter(|p| p.is_file());
    // The native compiler is in the package of this platform, nested or
    // beside it.
    let os = match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        o => o,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        a => a,
    };
    let platform = format!("typescript-{os}-{arch}");
    let exe = format!("tsc{}", std::env::consts::EXE_SUFFIX);
    let nested = dir.join("node_modules").join("@typescript").join(&platform);
    let beside = dir.parent().map(|m| m.join("@typescript").join(&platform));
    let native = if major >= 7 {
        [Some(nested), beside]
            .into_iter()
            .flatten()
            .map(|p| p.join("lib").join(&exe))
            .find(|p| p.is_file())
    } else {
        None
    };
    Some(TypeScript {
        dir: dir.to_path_buf(),
        major,
        native,
        tsserver,
    })
}

/// The TypeScript of npm's global packages.
pub fn global_typescript() -> Option<TypeScript> {
    global_node_modules()
        .iter()
        .find_map(|m| typescript_in(&m.join("typescript")))
}

/// The JavaScript and TypeScript language server: TypeScript 7's native
/// compiler (`tsc --lsp --stdio`), else typescript-language-server.
pub struct TsServer;

impl TsServer {
    /// The native server's command line, when TypeScript 7 is installed.
    pub fn native() -> Option<(PathBuf, Vec<String>)> {
        let ts = global_typescript().filter(|t| t.major >= 7)?;
        let args = vec!["--lsp".to_string(), "--stdio".to_string()];
        match ts.native {
            Some(exe) => Some((exe, args)),
            // Through its Node launcher.
            None => {
                let js = ts.dir.join("lib").join("tsc.js");
                let node = find_node("")?;
                js.is_file().then(|| {
                    (
                        node,
                        std::iter::once(js.to_string_lossy().into_owned())
                            .chain(args)
                            .collect(),
                    )
                })
            }
        }
    }
}

impl LanguageServer for TsServer {
    fn name(&self) -> &'static str {
        "TypeScript"
    }
    /// The command line set in Options, else TypeScript 7's server, else
    /// typescript-language-server.
    fn command(&self, paths: &ToolPaths) -> Option<(PathBuf, Vec<String>)> {
        if !paths.server.trim().is_empty() {
            return TS_LS.command(paths);
        }
        Self::native().or_else(|| TS_LS.command(paths))
    }
    fn settings(&self) -> crate::lsp::ServerSettings {
        if Self::native().is_some() {
            crate::lsp::ServerSettings::default()
        } else {
            TS_LS.settings()
        }
    }
    fn needs_project(&self) -> bool {
        false
    }
    fn not_found(&self) -> (String, String) {
        (
            "TypeScript: not found".into(),
            format!(
                "No TypeScript language server was found (TypeScript 7's tsc, or typescript-language-server): Tools > Install Web Language Servers installs it ({}), or set it in Tools > Options > Languages. Syntax highlighting only.",
                install_command()
            ),
        )
    }
}

// ---- project templates -----------------------------------------------------------

/// The JavaScript language's templates.
pub const TEMPLATES: &[ProjectTemplate] = &[
    ProjectTemplate {
        lang: "javascript",
        key: "web_application",
        title: "Web: Application",
        description: "The web's analogue of an empty main form (there is no CCL form in a browser): an empty page, titled Form1, with its style sheet and script: index.html, style.css and app.js (an ES module), and jsconfig.json, which makes the folder a project and has app.js type-checked. F9 serves the folder on a local address and opens index.html in the browser; the HTML, CSS and TypeScript language servers give completion, hover and diagnostics (Tools > Install Web Language Servers installs them with npm).",
        runs: true,
        form: false,
    },
    ProjectTemplate {
        lang: "javascript",
        key: "web_button_demo",
        title: "Web: Button and Event Demo",
        description: "The empty page plus Button1 (Click me) and Label1 (Ready), the web's analogue of the form demos: the click handler is already written in app.js and counts the clicks in the label (Clicked 1 time), so F9 shows event handling working in the browser at once.",
        runs: true,
        form: false,
    },
    ProjectTemplate {
        lang: "javascript",
        key: "node_application",
        title: "Web: Console Application",
        description: "A program without a window: hello world, its command-line arguments and an exit code. A Node.js program: package.json (an ES module package whose start script runs index.js) and index.js. F9 runs npm start in a terminal tab. Needs Node.js; typescript-language-server gives completion and diagnostics.",
        runs: true,
        form: false,
    },
    ProjectTemplate {
        lang: "javascript",
        key: "web_library",
        title: "Web: Library",
        description: "A reusable library with one documented function and a test: an ES module package (package.json, src/index.js) and test/index.test.js, which node --test (npm test) runs. Needs Node.js.",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: "javascript",
        key: "web_greeting",
        title: "Web: Greeting Page (HTML, CSS, JavaScript)",
        description: "A web page that does something: a form that greets by name and a counter button, with its style sheet and script (index.html, style.css, app.js and jsconfig.json). F9 serves the folder and opens it in the browser.",
        runs: true,
        form: false,
    },
];

/// Makes template `key` in `dir`: the file to open.
pub fn create_template(key: &str, dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let name = crate::designer::codegen::package_name(dir);
    let write = |file: &str, text: &str| -> std::io::Result<PathBuf> {
        let p = dir.join(file);
        if !p.exists() {
            std::fs::write(&p, text)?;
        }
        Ok(p)
    };
    match key {
        "web_greeting" => {
            let index = write("index.html", &WEB_INDEX.replace("$TITLE", &name))?;
            write("style.css", WEB_STYLE)?;
            write("app.js", WEB_APP)?;
            write("jsconfig.json", WEB_JSCONFIG)?;
            write(
                "README.md",
                &format!(
                    "# {name}\n\nA web page made with Final Forge: F9 serves this folder and opens index.html.\n"
                ),
            )?;
            write(".gitignore", "node_modules/\n")?;
            Ok(index)
        }
        "web_application" | "web_button_demo" => {
            let demo = key == "web_button_demo";
            let index = write(
                "index.html",
                &(if demo { PAGE_DEMO } else { PAGE_EMPTY }).replace("$TITLE", "Form1"),
            )?;
            write(
                "style.css",
                if demo {
                    WEB_STYLE_DEMO
                } else {
                    WEB_STYLE_EMPTY
                },
            )?;
            write("app.js", if demo { APP_DEMO } else { APP_EMPTY })?;
            write("jsconfig.json", WEB_JSCONFIG)?;
            write(
                "README.md",
                &format!(
                    "# {name}\n\nA web page made with Final Forge: F9 serves this folder on a local address and opens index.html in the browser.\n\n- index.html is the page (the web's counterpart of Form1), style.css its look, app.js its code (an ES module).\n"
                ),
            )?;
            write(".gitignore", "node_modules/\n")?;
            Ok(index)
        }
        "web_library" => {
            let pkg = npm_name(&name);
            write("package.json", &LIBRARY_PACKAGE.replace("$NAME", &pkg))?;
            std::fs::create_dir_all(dir.join("src"))?;
            std::fs::create_dir_all(dir.join("test"))?;
            let main = write("src/index.js", LIBRARY_INDEX)?;
            write("test/index.test.js", LIBRARY_TEST)?;
            write(
                "README.md",
                &format!(
                    "# {pkg}\n\nA JavaScript library made with Final Forge (an ES module package).\n\n- `npm test` runs test/index.test.js with `node --test` (Needs Node.js).\n- Other projects `import {{ add }} from \"{pkg}\"` after `npm install`.\n"
                ),
            )?;
            write(".gitignore", "node_modules/\n")?;
            Ok(main)
        }
        "node_application" => {
            write(
                "package.json",
                &NODE_PACKAGE.replace("$NAME", &npm_name(&name)),
            )?;
            let main = write("index.js", NODE_INDEX)?;
            write(
                "README.md",
                &format!(
                    "# {name}\n\nA Node.js console program made with Final Forge.\n\n- F9 runs `npm start`; `npm start -- Ada` greets Ada. The exit code is 0 (`process.exitCode = 1` would fail).\n"
                ),
            )?;
            write(".gitignore", "node_modules/\n")?;
            Ok(main)
        }
        _ => Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            format!("JavaScript has no template {key}"),
        )),
    }
}

/// A valid npm package name from a folder's (lower case, no spaces).
fn npm_name(name: &str) -> String {
    let n: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let n = n.trim_matches(|c| c == '-' || c == '.').to_string();
    if n.is_empty() { "app".into() } else { n }
}

const WEB_INDEX: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>$TITLE</title>
  <link rel="stylesheet" href="style.css">
  <script type="module" src="app.js"></script>
</head>
<body>
  <main>
    <h1>$TITLE</h1>
    <p>Made with Final Forge. Edit index.html, style.css and app.js, then press F9.</p>
    <form id="greet">
      <label for="name">Your name</label>
      <input id="name" name="name" placeholder="Ada" autocomplete="off">
      <button type="submit">Greet</button>
    </form>
    <p id="greeting" aria-live="polite"></p>
    <p><button id="count" type="button">Clicked 0 times</button></p>
  </main>
</body>
</html>
"#;

const WEB_STYLE: &str = r#":root {
  --accent: #b7410e;
  --text: #1f2328;
  --background: #ffffff;
  color-scheme: light dark;
}

@media (prefers-color-scheme: dark) {
  :root {
    --text: #e6edf3;
    --background: #0d1117;
  }
}

body {
  margin: 0;
  font-family: system-ui, sans-serif;
  color: var(--text);
  background: var(--background);
}

main {
  max-width: 40rem;
  margin: 3rem auto;
  padding: 0 1rem;
}

h1 {
  color: var(--accent);
}

form {
  display: flex;
  gap: 0.5rem;
  align-items: center;
}

button {
  padding: 0.4rem 0.9rem;
  border: 1px solid var(--accent);
  border-radius: 6px;
  background: transparent;
  color: inherit;
  cursor: pointer;
}

button:hover {
  background: var(--accent);
  color: white;
}
"#;

const WEB_APP: &str = r#"// The page's script (an ES module: index.html loads it with type="module").

/**
 * The greeting for `name`.
 * @param {string} name
 * @returns {string}
 */
export function greeting(name) {
  return `Hello, ${name.trim() || "world"}!`;
}

const form = /** @type {HTMLFormElement} */ (document.getElementById("greet"));
const input = /** @type {HTMLInputElement} */ (document.getElementById("name"));
const output = /** @type {HTMLElement} */ (document.getElementById("greeting"));

form.addEventListener("submit", (event) => {
  event.preventDefault();
  output.textContent = greeting(input.value);
});

let clicks = 0;
const counter = /** @type {HTMLButtonElement} */ (document.getElementById("count"));
counter.addEventListener("click", () => {
  clicks += 1;
  counter.textContent = `Clicked ${clicks} time${clicks === 1 ? "" : "s"}`;
});
"#;

const WEB_JSCONFIG: &str = r#"{
  "compilerOptions": {
    "target": "ES2022",
    "module": "ES2022",
    "lib": ["ES2022", "DOM", "DOM.Iterable"],
    "checkJs": true,
    "strict": true
  },
  "exclude": ["node_modules"]
}
"#;

const NODE_PACKAGE: &str = r#"{
  "name": "$NAME",
  "version": "0.1.0",
  "private": true,
  "type": "module",
  "main": "index.js",
  "scripts": {
    "start": "node index.js"
  }
}
"#;

const NODE_INDEX: &str = r#"// A Node.js program made by Final Forge: F9 runs `npm start`.

/**
 * The greeting for `name`.
 * @param {string} name
 */
function greeting(name) {
  return `Hello, ${name}!`;
}

const name = process.argv[2] ?? "Node.js";
console.log(greeting(name));
console.log(`Running on Node ${process.version} (${process.platform}).`);
// The exit code: 0 is success; set process.exitCode = 1 to report a failure.
process.exitCode = 0;
"#;

const PAGE_EMPTY: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>$TITLE</title>
  <link rel="stylesheet" href="style.css">
  <script type="module" src="app.js"></script>
</head>
<body>
  <main id="Form1">
  </main>
</body>
</html>
"#;

const PAGE_DEMO: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>$TITLE</title>
  <link rel="stylesheet" href="style.css">
  <script type="module" src="app.js"></script>
</head>
<body>
  <main id="Form1">
    <button id="Button1" type="button">Click me</button>
    <p id="Label1" aria-live="polite">Ready</p>
  </main>
</body>
</html>
"#;

const WEB_STYLE_EMPTY: &str = r#":root {
  color-scheme: light dark;
}

body {
  margin: 0;
  font-family: system-ui, sans-serif;
}

/* The page's counterpart of Form1: 480 x 360, centered. */
#Form1 {
  box-sizing: border-box;
  width: 480px;
  min-height: 360px;
  margin: 3rem auto;
  padding: 24px;
}
"#;

const WEB_STYLE_DEMO: &str = r#":root {
  color-scheme: light dark;
}

body {
  margin: 0;
  font-family: system-ui, sans-serif;
}

/* The page's counterpart of Form1: 480 x 360, centered. */
#Form1 {
  box-sizing: border-box;
  width: 480px;
  min-height: 360px;
  margin: 3rem auto;
  padding: 24px;
}

#Button1 {
  width: 120px;
  height: 32px;
}

#Label1 {
  margin: 16px 0 0;
  height: 24px;
}
"#;

const APP_EMPTY: &str = r#"// The page's script (an ES module: index.html loads it with type="module").
"#;

const APP_DEMO: &str = r#"// The page's script (an ES module: index.html loads it with type="module").

const button = /** @type {HTMLButtonElement} */ (document.getElementById("Button1"));
const label = /** @type {HTMLElement} */ (document.getElementById("Label1"));

let clicks = 0;

// Handles the click of Button1.
button.addEventListener("click", () => {
  clicks += 1;
  label.textContent = `Clicked ${clicks} time${clicks === 1 ? "" : "s"}`;
});
"#;

const LIBRARY_PACKAGE: &str = r#"{
  "name": "$NAME",
  "version": "0.1.0",
  "type": "module",
  "main": "src/index.js",
  "exports": "./src/index.js",
  "scripts": {
    "test": "node --test"
  }
}
"#;

const LIBRARY_INDEX: &str = r#"// A library made by Final Forge.

/**
 * The sum of `a` and `b`.
 * @param {number} a
 * @param {number} b
 * @returns {number}
 */
export function add(a, b) {
  return a + b;
}
"#;

const LIBRARY_TEST: &str = r#"import assert from "node:assert/strict";
import { test } from "node:test";

import { add } from "../src/index.js";

test("add", () => {
  assert.equal(add(2, 3), 5);
  assert.equal(add(-1, 1), 0);
});
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_files_have_their_languages_and_ids() {
        crate::register();
        let id = |p: &str| super::super::for_path(Path::new(p)).map(|l| l.id());
        assert_eq!(id("index.HTML"), Some("html"));
        assert_eq!(id("a/style.scss"), Some("css"));
        assert_eq!(id("app.mjs"), Some("javascript"));
        assert_eq!(id("App.tsx"), Some("javascript"));
        assert_eq!(id("package.json"), Some("json"));
        assert_eq!(JavaScript.lsp_language_id(Path::new("a.ts")), "typescript");
        assert_eq!(
            JavaScript.lsp_language_id(Path::new("a.jsx")),
            "javascriptreact"
        );
        assert_eq!(Css.lsp_language_id(Path::new("a.less")), "less");
        assert_eq!(Json.lsp_language_id(Path::new("tsconfig.jsonc")), "jsonc");
        // TypeScript is highlighted as TypeScript, though its language is
        // JavaScript's.
        assert_eq!(
            super::super::code_language(Path::new("a.ts")),
            CodeLanguage::TypeScript
        );
        assert_eq!(
            super::super::code_language(Path::new("a.tsx")),
            CodeLanguage::Tsx
        );
        assert_eq!(
            super::super::code_language(Path::new("a.js")),
            CodeLanguage::JavaScript
        );
        assert_eq!(
            super::super::code_language(Path::new("a.scss")),
            CodeLanguage::Css
        );
        assert_eq!(
            super::super::code_language(Path::new("a.htm")),
            CodeLanguage::Html
        );
    }

    #[test]
    fn templates_make_projects() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("rs-web-templates-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let web = dir.join("My Site");
        let index = create_template("web_application", &web).unwrap();
        assert_eq!(index, web.join("index.html"));
        assert!(std::fs::read_to_string(&index).unwrap().contains("app.js"));
        assert!(web.join("style.css").is_file() && web.join("app.js").is_file());
        assert_eq!(
            super::super::of_project(&web).map(|l| l.id()),
            Some("javascript")
        );
        assert!(start_script(&web).is_none());

        let node = dir.join("Hello Node");
        let main = create_template("node_application", &node).unwrap();
        assert_eq!(main, node.join("index.js"));
        assert_eq!(start_script(&node).as_deref(), Some("node index.js"));
        let pkg: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(node.join("package.json")).unwrap())
                .unwrap();
        assert_eq!(pkg["name"], "hello-node");
        assert!(create_template("nope", &node).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn package_bins_are_read() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("rs-web-bin-{}", std::process::id()));
        let pkg = dir.join("node_modules").join("srv");
        std::fs::create_dir_all(pkg.join("lib")).unwrap();
        std::fs::write(
            pkg.join("package.json"),
            r#"{"bin": {"srv-a": "./lib/a.js", "srv-b": "lib/b.js"}}"#,
        )
        .unwrap();
        std::fs::write(pkg.join("lib").join("a.js"), "").unwrap();
        assert_eq!(package_bin(&pkg, "srv-b"), Some(pkg.join("lib/b.js")));
        assert!(package_bin(&pkg, "srv-c").is_none());
        // A Windows shim runs the script with node (when node is found).
        let shim = dir.join("srv-a.cmd");
        std::fs::write(&shim, "").unwrap();
        let (program, args) = node_launch(&shim, "srv", "srv-a");
        if super::super::find_on_path("node").is_some() {
            assert!(
                program
                    .file_stem()
                    .is_some_and(|s| s.eq_ignore_ascii_case("node")),
                "{program:?}"
            );
            assert_eq!(args, [pkg.join("./lib/a.js").to_string_lossy()]);
        }
        // Not a shim: as it is.
        assert_eq!(
            node_launch(&dir.join("srv-a"), "srv", "srv-a"),
            (dir.join("srv-a"), Vec::new())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn typescript_packages_are_read() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("rs-web-ts-{}", std::process::id()));
        let old = dir.join("old").join("typescript");
        std::fs::create_dir_all(old.join("lib")).unwrap();
        std::fs::write(old.join("package.json"), r#"{"version": "5.9.3"}"#).unwrap();
        std::fs::write(old.join("lib").join("tsserver.js"), "").unwrap();
        let t = typescript_in(&old).unwrap();
        assert_eq!(
            (t.major, t.native.is_none(), t.tsserver.is_some()),
            (5, true, true)
        );
        let new = dir.join("new").join("typescript");
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("package.json"), r#"{"version": "7.0.2"}"#).unwrap();
        let os = if cfg!(windows) {
            "win32"
        } else if cfg!(target_os = "macos") {
            "darwin"
        } else {
            "linux"
        };
        let arch = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "x64"
        };
        let lib = new
            .join("node_modules")
            .join("@typescript")
            .join(format!("typescript-{os}-{arch}"))
            .join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        let exe = lib.join(format!("tsc{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&exe, "").unwrap();
        let t = typescript_in(&new).unwrap();
        assert_eq!((t.major, t.native, t.tsserver), (7, Some(exe), None));
        assert!(typescript_in(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn completion_triggers_leave_out_letters_and_blanks() {
        crate::register();
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let t = completion_triggers(
            &s(&[".", ":", "<", "\"", "=", "/"]),
            &s(&["!", ">", "a", "1", " ", "<"]),
        );
        assert_eq!(t, vec!['.', ':', '<', '"', '=', '/', '!', '>', '1']);
        // Emmet joins HTML and CSS only.
        assert!(companion("javascript").is_none() && companion("json").is_none());
    }

    #[test]
    fn a_configured_server_is_used() {
        crate::register();
        let shell = if cfg!(windows) { "cmd" } else { "sh" };
        let paths = ToolPaths {
            toolchain: String::new(),
            server: format!("{shell} --stdio --x"),
        };
        let (p, args) = CSS_SERVER.command(&paths).unwrap();
        assert!(p.is_file());
        assert_eq!(args, ["--stdio", "--x"]);
        assert!(install_command().starts_with("npm install --global vscode-langservers-extracted"));
        // TypeScript's too.
        assert_eq!(
            TsServer.command(&paths).map(|c| c.1),
            Some(vec!["--stdio".to_string(), "--x".to_string()])
        );
    }
}
