//! Which refactorings each language has.
//!
//! The table is what the language servers offer (from their documentation
//! and the code actions we know them to return) plus the fallbacks of
//! [`super::fallback`].  A server's real answer wins: the Refactor menu
//! lists what the running server returns at the caret, and this table
//! decides what to say when it returns nothing.

use std::path::Path;

/// A refactoring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    RenameSymbol,
    RenameFile,
    ExtractFunction,
    ExtractVariable,
    InlineVariable,
    InlineFunction,
    ChangeSignature,
    MoveToModule,
    IntroduceParameter,
    ConvertForm,
    OrganizeImports,
    SafeDelete,
    FindUsages,
    Generate,
    SurroundWith,
}

pub const OPS: [Op; 15] = [
    Op::RenameSymbol,
    Op::RenameFile,
    Op::ExtractFunction,
    Op::ExtractVariable,
    Op::InlineVariable,
    Op::InlineFunction,
    Op::ChangeSignature,
    Op::MoveToModule,
    Op::IntroduceParameter,
    Op::ConvertForm,
    Op::OrganizeImports,
    Op::SafeDelete,
    Op::FindUsages,
    Op::Generate,
    Op::SurroundWith,
];

impl Op {
    pub fn name(self) -> &'static str {
        match self {
            Op::RenameSymbol => "Rename symbol",
            Op::RenameFile => "Rename / move file (fix imports)",
            Op::ExtractFunction => "Extract function / method",
            Op::ExtractVariable => "Extract variable",
            Op::InlineVariable => "Inline variable",
            Op::InlineFunction => "Inline function",
            Op::ChangeSignature => "Change signature",
            Op::MoveToModule => "Move to module / file",
            Op::IntroduceParameter => "Introduce parameter",
            Op::ConvertForm => "Convert between forms",
            Op::OrganizeImports => "Organize imports",
            Op::SafeDelete => "Safe delete",
            Op::FindUsages => "Find usages",
            Op::Generate => "Generate (constructor, accessors, stubs)",
            Op::SurroundWith => "Surround with",
        }
    }
}

/// The languages with a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lang {
    Rust,
    Nim,
    Zig,
    Python,
    Html,
    Css,
    JsTs,
    Craw,
    Go,
}

pub const LANGS: [Lang; 9] = [
    Lang::Rust,
    Lang::Nim,
    Lang::Zig,
    Lang::Python,
    Lang::Html,
    Lang::Css,
    Lang::JsTs,
    Lang::Craw,
    Lang::Go,
];

impl Lang {
    pub fn name(self) -> &'static str {
        match self {
            Lang::Rust => "Rust",
            Lang::Nim => "Nim",
            Lang::Zig => "Zig",
            Lang::Python => "Python",
            Lang::Html => "HTML",
            Lang::Css => "CSS",
            Lang::JsTs => "JavaScript/TypeScript",
            Lang::Craw => "Craw",
            Lang::Go => "Go",
        }
    }

    /// The server that serves it.
    pub fn server(self) -> &'static str {
        match self {
            Lang::Rust => "rust-analyzer",
            Lang::Nim => "nimlangserver",
            Lang::Zig => "zls",
            Lang::Python => "basedpyright",
            Lang::Html => "vscode-html-language-server",
            Lang::Css => "vscode-css-language-server",
            Lang::JsTs => "typescript-language-server",
            Lang::Craw => "craw lsp",
            Lang::Go => "gopls",
        }
    }

    pub fn of_path(path: &Path) -> Option<Lang> {
        let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
        Some(match ext.as_str() {
            "rs" => Lang::Rust,
            "nim" | "nims" | "nimble" => Lang::Nim,
            "zig" | "zon" => Lang::Zig,
            "py" | "pyi" => Lang::Python,
            "html" | "htm" => Lang::Html,
            "css" | "scss" | "less" => Lang::Css,
            "js" | "mjs" | "cjs" | "jsx" | "ts" | "tsx" => Lang::JsTs,
            "craw" | "crawform" => Lang::Craw,
            "go" => Lang::Go,
            _ => return None,
        })
    }
}

/// How a language gets a refactoring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    /// Its server offers it (the text says which request or assist).
    Server(&'static str),
    /// Only our analysis does it (and refuses when it is not safe).
    Fallback(&'static str),
    /// The server when it offers it at the place, else our analysis.
    Both(&'static str, &'static str),
    /// Neither (the text says why).
    No(&'static str),
}

impl Support {
    pub fn available(self) -> bool {
        !matches!(self, Support::No(_))
    }
    /// A short mark for the matrix: `S`erver, `F`allback, `S+F`, `-`.
    pub fn mark(self) -> &'static str {
        match self {
            Support::Server(_) => "S",
            Support::Fallback(_) => "F",
            Support::Both(..) => "S+F",
            Support::No(_) => "-",
        }
    }
    pub fn detail(self) -> String {
        match self {
            Support::Server(s) => format!("server: {s}"),
            Support::Fallback(s) => format!("built-in analysis: {s}"),
            Support::Both(s, f) => format!("server: {s}; else built-in analysis: {f}"),
            Support::No(s) => s.to_string(),
        }
    }
}

const NO_CA: &str = "the server has no code actions";

/// How `lang` does `op`.
pub fn support(op: Op, lang: Lang) -> Support {
    use Lang::*;
    use Op::*;
    use Support::*;
    let safe = Fallback("usages from the server's references; refuses when anything else uses it");
    match (lang, op) {
        // Edit > Surround With works in every editor.
        (_, SurroundWith) => {
            Fallback("Edit > Surround With: brackets, quotes, a comment or an element")
        }
        // ---- Rust (rust-analyzer assists) -----------------------------------------
        (Rust, RenameSymbol) => Server("textDocument/rename"),
        (Rust, RenameFile) => Server("workspace/willRenameFiles, when the server advertises it"),
        (Rust, ExtractFunction) => Server("Extract into function"),
        (Rust, ExtractVariable) => Both(
            "Extract into variable",
            "tree-sitter, refuses when the expression is conditional, a place or in a macro",
        ),
        (Rust, InlineVariable) => Both(
            "Inline variable",
            "tree-sitter, single binding, refuses when unsure",
        ),
        (Rust, InlineFunction) => Server("Inline call / Inline into all callers"),
        (Rust, ChangeSignature) => Server("Change signature (recent rust-analyzer)"),
        (Rust, MoveToModule) => Server("Extract module, Move module to file"),
        (Rust, IntroduceParameter) => No("rust-analyzer does not offer it"),
        (Rust, ConvertForm) => Server("rewrite assists: if let / match, for / iterator, ..."),
        (Rust, OrganizeImports) => Both(
            "merge / normalize / remove unused imports assists",
            "sorts and de-duplicates `use` groups",
        ),
        (Rust, SafeDelete) => safe,
        (Rust, FindUsages) => Server("textDocument/references"),
        (Rust, Generate) => {
            Server("generate new, getters / setters, derive, implement missing members")
        }
        // ---- Nim (nimlangserver) --------------------------------------------------
        (Nim, RenameSymbol) => Server("textDocument/rename"),
        (Nim, FindUsages) => Server("textDocument/references"),
        (Nim, SafeDelete) => safe,
        (Nim, RenameFile) => No("nimlangserver has no workspace/willRenameFiles"),
        (Nim, _) => No(NO_CA),
        // ---- Zig (zls) -------------------------------------------------------------
        (Zig, RenameSymbol) => Server("textDocument/rename"),
        (Zig, FindUsages) => Server("textDocument/references"),
        (Zig, OrganizeImports) => Server("source.organizeImports (sorts @import declarations)"),
        (Zig, Generate) => Server("quick fixes for missing struct members / switch cases"),
        (Zig, SafeDelete) => safe,
        (Zig, RenameFile) => No("zls has no workspace/willRenameFiles"),
        (Zig, _) => No("zls offers no such code action"),
        // ---- Python (basedpyright) -------------------------------------------------
        (Python, RenameSymbol) => Server("textDocument/rename"),
        (Python, FindUsages) => Server("textDocument/references"),
        (Python, OrganizeImports) => Both(
            "source.organizeImports",
            "sorts a plain top-of-file import block; refuses anything it cannot reorder safely",
        ),
        (Python, SafeDelete) => safe,
        (Python, Generate) => Server("quick fixes (add import, ...)"),
        (Python, RenameFile) => No("basedpyright has no workspace/willRenameFiles"),
        (Python, _) => No("basedpyright offers no such refactoring"),
        // ---- HTML / CSS ------------------------------------------------------------
        (Html, FindUsages) | (Css, FindUsages) => {
            Server("textDocument/references / document highlight")
        }
        (Css, RenameSymbol) => Server("textDocument/rename (variables, classes in the file)"),
        (Html, RenameSymbol) => Server("linked editing of tag names"),
        (Html, _) | (Css, _) => No("the web servers have no code actions for it"),
        // ---- JavaScript / TypeScript (tsserver) -----------------------------------
        (JsTs, RenameSymbol) => Server("textDocument/rename"),
        (JsTs, RenameFile) => Server("workspace/willRenameFiles, when the server advertises it"),
        (JsTs, ExtractFunction) => Server("refactor.extract.function"),
        (JsTs, ExtractVariable) => Server("refactor.extract.constant"),
        (JsTs, InlineVariable) | (JsTs, InlineFunction) => Server("refactor.inline"),
        (JsTs, MoveToModule) => Server("refactor.move (move to file)"),
        (JsTs, ConvertForm) => Server("refactor.rewrite (arrow function, template string, ...)"),
        (JsTs, OrganizeImports) => Server("source.organizeImports"),
        (JsTs, SafeDelete) => safe,
        (JsTs, FindUsages) => Server("textDocument/references"),
        (JsTs, Generate) => Server("generate get / set accessors, implement interface"),
        (JsTs, ChangeSignature) | (JsTs, IntroduceParameter) => {
            No("tsserver offers no such refactoring")
        }
        // ---- Craw (craw lsp) --------------------------------------------------------
        (Craw, RenameSymbol) => Server("textDocument/rename and craw/renameMember"),
        (Craw, ExtractVariable) => Server("refactor.extract code action"),
        (Craw, InlineVariable) => Server("refactor.inline code action"),
        (Craw, OrganizeImports) => Server("craw/organizeImports"),
        (Craw, FindUsages) => Server("textDocument/references"),
        (Craw, SafeDelete) => safe,
        (Craw, Generate) => Server("annotate with the inferred type, quick fixes"),
        (Craw, RenameFile) => No("craw lsp has no workspace/willRenameFiles"),
        (Craw, _) => No("craw lsp offers no such refactoring"),
        // ---- Go (gopls) ----------------------------------------------------------------
        (Go, RenameSymbol) => Server("textDocument/rename (also a package's name)"),
        (Go, RenameFile) => No("gopls has no workspace/willRenameFiles"),
        (Go, ExtractFunction) => Server("refactor.extract.function / method"),
        (Go, ExtractVariable) => Server("refactor.extract.variable / constant"),
        (Go, InlineVariable) => Server("refactor.inline.variable"),
        (Go, InlineFunction) => Server("refactor.inline.call"),
        (Go, ChangeSignature) => {
            Server("refactor.rewrite: remove unused parameter, move parameter left / right")
        }
        (Go, MoveToModule) => {
            Server("refactor.move.moveDeclaration / moveType, refactor.extract.toNewFile")
        }
        (Go, IntroduceParameter) => No("gopls does not offer it"),
        (Go, ConvertForm) => {
            Server("refactor.rewrite: invert if, split / join lines, change quotes, fill switch")
        }
        (Go, OrganizeImports) => Server("source.organizeImports"),
        (Go, SafeDelete) => safe,
        (Go, FindUsages) => Server("textDocument/references"),
        (Go, Generate) => {
            Server("fill struct, add a test, quick fixes (implement interface, add import)")
        }
    }
}

/// "Rename file ... is not available for Zig (...)".
pub fn not_available(op: Op, lang: Lang) -> String {
    let why = match support(op, lang) {
        Support::No(w) => w.to_string(),
        other => other.detail(),
    };
    format!(
        "{} is not available for {} ({}: {why}).",
        op.name(),
        lang.name(),
        lang.server()
    )
}

/// The whole table as text: one line per refactoring, one column per
/// language (`S` server, `F` our analysis, `S+F` both, `-` none).
pub fn matrix_text() -> String {
    let mut s = String::new();
    s.push_str(&format!("{:<42}", "Refactoring"));
    for l in LANGS {
        s.push_str(&format!("{:<6}", &l.name()[..l.name().len().min(5)]));
    }
    s.push('\n');
    for op in OPS {
        s.push_str(&format!("{:<42}", op.name()));
        for l in LANGS {
            s.push_str(&format!("{:<6}", support(op, l).mark()));
        }
        s.push('\n');
    }
    s.push_str("\nS: the language server offers it   F: built-in analysis (refuses when unsure)   -: not available\n");
    s
}

/// What `lang` offers, one line each (the Refactor menu's "Refactoring Support").
pub fn lang_text(lang: Lang) -> String {
    let mut s = format!("{} refactorings ({}):\n\n", lang.name(), lang.server());
    for op in OPS {
        s.push_str(&format!(
            "  {:<4} {:<42} {}\n",
            support(op, lang).mark(),
            op.name(),
            support(op, lang).detail()
        ));
    }
    s
}
