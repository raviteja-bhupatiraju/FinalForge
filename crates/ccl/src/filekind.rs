//! What a file or folder is, by name: the one table behind every file icon of the IDE (Projects tree, tabs, lists,
//! browsers). A kind has a bundled (Lucide) icon with a tint for the GUI and a one-cell symbol for the terminal.

/// The kinds of files and folders the IDE tells apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    File,
    Folder,
    FolderOpen,
    Src,
    Tests,
    Target,
    Git,
    Docs,
    Assets,
    Examples,
    Symlink,
    Rust,
    Form,
    FormCode,
    Project,
    Cargo,
    Lock,
    Markdown,
    Toml,
    Json,
    Yaml,
    Xml,
    Html,
    Css,
    Js,
    Ts,
    Tsx,
    Python,
    Nim,
    Zig,
    Go,
    OCaml,
    Haskell,
    C,
    Cpp,
    Header,
    CSharp,
    Java,
    Kotlin,
    Shell,
    PowerShell,
    Bat,
    Sql,
    Database,
    Image,
    Font,
    Audio,
    Video,
    Archive,
    Pdf,
    Doc,
    Text,
    Log,
    License,
    Readme,
    GitIgnore,
    Dotfile,
    Env,
    Build,
    Docker,
    Config,
    Executable,
    Library,
    Code,
    Cert,
    Diff,
    Craw,
    CrawForm,
}

use FileKind::*;

/// Every kind with its icon name, tint (`#RRGGBB`) and terminal symbol, in declaration order.
pub const KINDS: &[(FileKind, &str, &str, char)] = &[
    (File, "file", "#9AA5B1", '◊'),
    (Folder, "folder", "#E3B341", '▬'),
    (FolderOpen, "folder-open", "#E3B341", '▀'),
    (Src, "folder-code", "#E3B341", '▌'),
    (Tests, "folder-check", "#56B870", '√'),
    (Target, "folder-archive", "#7D8590", '▒'),
    (Git, "folder-git-2", "#F05133", '╠'),
    (Docs, "folder-open-dot", "#4C9AFF", '≡'),
    (Assets, "folder-heart", "#C678DD", '▄'),
    (Examples, "folder-kanban", "#56B870", '☼'),
    (Symlink, "link", "#56B6C2", '∞'),
    (Rust, "file-code", "#DEA584", '®'),
    (Form, "app-window", "#4C9AFF", '□'),
    (FormCode, "file-code-2", "#C678DD", '©'),
    (Project, "package", "#E3B341", '♦'),
    (Cargo, "package-2", "#DEA584", 'Ç'),
    (Lock, "lock", "#7D8590", '⌐'),
    (Markdown, "file-text", "#56B6C2", 'M'),
    (Toml, "settings-2", "#9C6B4E", '§'),
    (Json, "braces", "#E3B341", '{'),
    (Yaml, "file-cog", "#E06C75", '≈'),
    (Xml, "file-code-2", "#E8884D", '<'),
    (Html, "globe", "#E8884D", '‹'),
    (Css, "palette", "#4C9AFF", '#'),
    (Js, "file-code", "#E3B341", 'J'),
    (Ts, "file-code", "#4C9AFF", 'T'),
    (Tsx, "file-code", "#56B6C2", 'X'),
    (Python, "file-code", "#4C9AFF", 'P'),
    (Nim, "crown", "#E3B341", 'N'),
    (Zig, "zap", "#E8884D", 'Z'),
    (Go, "file-code", "#56B6C2", 'G'),
    (OCaml, "file-code", "#E8884D", 'O'),
    (Haskell, "file-code", "#C678DD", 'λ'),
    (C, "file-code", "#4C9AFF", 'C'),
    (Cpp, "file-code", "#4C9AFF", '+'),
    (Header, "file-code-2", "#9AA5B1", 'h'),
    (CSharp, "file-code", "#56B870", '¤'),
    (Java, "coffee", "#E06C75", 'j'),
    (Kotlin, "file-code", "#C678DD", 'K'),
    (Shell, "square-terminal", "#56B870", '$'),
    (PowerShell, "terminal", "#4C9AFF", '»'),
    (Bat, "terminal", "#9AA5B1", '!'),
    (Sql, "database", "#4C9AFF", 'Q'),
    (Database, "database", "#E3B341", '▦'),
    (Image, "image", "#56B870", '▓'),
    (Font, "type", "#9AA5B1", 'A'),
    (Audio, "music", "#C678DD", '♪'),
    (Video, "film", "#C678DD", '►'),
    (Archive, "archive", "#E8884D", '■'),
    (Pdf, "file-text", "#E06C75", 'Þ'),
    (Doc, "file-text", "#4C9AFF", '¶'),
    (Text, "file-text", "#9AA5B1", '─'),
    (Log, "scroll-text", "#9AA5B1", '…'),
    (License, "scale", "#E3B341", '©'),
    (Readme, "book-open", "#56B6C2", 'i'),
    (GitIgnore, "git-branch", "#F05133", '∙'),
    (Dotfile, "file-cog", "#9AA5B1", '·'),
    (Env, "key-round", "#E3B341", '%'),
    (Build, "hammer", "#E8884D", '¥'),
    (Docker, "container", "#4C9AFF", '╤'),
    (Config, "settings", "#9AA5B1", '§'),
    (Executable, "cpu", "#E06C75", '▲'),
    (Library, "puzzle", "#9AA5B1", '╬'),
    (Code, "file-code", "#9AA5B1", '«'),
    (Cert, "shield-check", "#56B870", '¢'),
    (Diff, "file-diff", "#E8884D", '±'),
    (Craw, "shell", "#E06C75", 'Ψ'),
    (CrawForm, "app-window", "#E06C75", 'ψ'),
];

/// Adds the icon of every kind to `il`: the image of each kind, by discriminant.
pub fn add_images(il: &mut crate::imglist::ImageList) -> Vec<i32> {
    #[cfg(feature = "icons")]
    crate::icons::register_all();
    KINDS
        .iter()
        .map(|(kind, ..)| {
            let i = il.add_icon_name(&kind.icon_spec());
            il.set_cell_glyph(i, kind.glyph());
            i
        })
        .collect()
}

/// The kind a `kind:Name` icon reference names (see [`FileKind::reference`]).
pub fn from_reference(spec: &str) -> Option<FileKind> {
    let name = spec.strip_prefix("kind:")?;
    KINDS
        .iter()
        .map(|r| r.0)
        .find(|k| format!("{k:?}").eq_ignore_ascii_case(name))
}

impl FileKind {
    /// The kind as an icon name any icon user takes (`kind:Rust`): its own symbol in the terminal, its icon and tint on a pixel canvas.
    pub fn reference(self) -> String {
        format!("kind:{self:?}")
    }
    fn row(self) -> &'static (FileKind, &'static str, &'static str, char) {
        &KINDS[self as usize]
    }
    /// The bundled icon name.
    pub fn icon(self) -> &'static str {
        self.row().1
    }
    /// The tint of the icon (`#RRGGBB`).
    pub fn tint(self) -> &'static str {
        self.row().2
    }
    /// The icon spec with its tint (`file-code|#DEA584`), as an image list takes it.
    pub fn icon_spec(self) -> String {
        format!("{}|{}", self.row().1, self.row().2)
    }
    /// The one-cell symbol for a character-cell canvas.
    pub fn glyph(self) -> char {
        self.row().3
    }
}

/// The kind of the folder `name` (`open`: shown expanded).
pub fn folder_kind(name: &str, open: bool) -> FileKind {
    match name.to_ascii_lowercase().as_str() {
        "src" | "source" | "lib" => Src,
        "tests" | "test" | "spec" => Tests,
        "target" | "build" | "dist" | "out" | "node_modules" => Target,
        ".git" | ".github" => Git,
        "docs" | "doc" => Docs,
        "assets" | "resources" | "images" | "static" => Assets,
        "examples" | "example" | "samples" => Examples,
        _ if open => FolderOpen,
        _ => Folder,
    }
}

/// The kind of the file `name` (name and extension, any case).
pub fn file_kind(name: &str) -> FileKind {
    let lower = name.to_ascii_lowercase();
    let by_name = match lower.as_str() {
        "cargo.toml" => Some(Cargo),
        "cargo.lock" | "package-lock.json" | "yarn.lock" | "pnpm-lock.yaml" | "poetry.lock"
        | "go.sum" => Some(Lock),
        "makefile" | "gnumakefile" | "cmakelists.txt" | "build.rs" | "justfile" | "build.zig"
        | "meson.build" => Some(Build),
        "dockerfile" | "docker-compose.yml" | "docker-compose.yaml" | ".dockerignore" => {
            Some(Docker)
        }
        ".gitignore" | ".gitattributes" | ".gitmodules" => Some(GitIgnore),
        "go.mod" => Some(Go),
        _ if lower.starts_with("license") || lower.starts_with("copying") => Some(License),
        _ if lower.starts_with("readme") => Some(Readme),
        _ if lower == ".env" || lower.starts_with(".env.") => Some(Env),
        _ => None,
    };
    if let Some(k) = by_name {
        return k;
    }
    let ext = lower.rsplit_once('.').map_or("", |(_, e)| e);
    match ext {
        "rs" => Rust,
        "rfm" | "lfm" => Form,
        "craw" => Craw,
        "crawform" => CrawForm,
        "ffproj" | "forge" | "sln" | "csproj" | "vcxproj" | "fsproj" | "cabal" => Project,
        "lock" => Lock,
        "md" | "markdown" | "mdx" => Markdown,
        "toml" => Toml,
        "json" | "jsonc" | "json5" => Json,
        "yaml" | "yml" => Yaml,
        "xml" | "xaml" | "xsd" | "xsl" | "plist" | "svgz" => Xml,
        "html" | "htm" | "xhtml" => Html,
        "css" | "scss" | "sass" | "less" => Css,
        "js" | "mjs" | "cjs" | "jsx" => Js,
        "ts" | "mts" | "cts" => Ts,
        "tsx" => Tsx,
        "py" | "pyi" | "pyw" => Python,
        "nim" | "nims" | "nimble" => Nim,
        "zig" => Zig,
        "go" => Go,
        "ml" | "mli" | "mll" | "mly" => OCaml,
        "hs" | "lhs" => Haskell,
        "c" => C,
        "cpp" | "cc" | "cxx" | "c++" => Cpp,
        "h" | "hpp" | "hh" | "hxx" => Header,
        "cs" => CSharp,
        "java" => Java,
        "kt" | "kts" => Kotlin,
        "sh" | "bash" | "zsh" | "fish" => Shell,
        "ps1" | "psm1" | "psd1" => PowerShell,
        "bat" | "cmd" => Bat,
        "sql" => Sql,
        "db" | "sqlite" | "sqlite3" | "mdb" | "accdb" => Database,
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "ico" | "bmp" | "webp" | "tif" | "tiff" => Image,
        "ttf" | "otf" | "woff" | "woff2" | "fon" => Font,
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" => Audio,
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" => Video,
        "zip" | "tar" | "gz" | "tgz" | "7z" | "rar" | "xz" | "bz2" | "zst" => Archive,
        "pdf" => Pdf,
        "doc" | "docx" | "odt" | "rtf" | "xls" | "xlsx" | "ppt" | "pptx" => Doc,
        "txt" | "text" | "csv" => Text,
        "log" => Log,
        "ini" | "cfg" | "conf" | "properties" | "editorconfig" => Config,
        "exe" | "msi" | "com" | "appimage" => Executable,
        "rb" | "php" | "swift" | "lua" | "dart" | "scala" | "ex" | "exs" | "erl" | "clj" | "pl"
        | "r" | "jl" | "vue" | "svelte" | "v" | "sv" | "vhd" | "asm" | "s" | "wasm" | "wat"
        | "gradle" | "groovy" | "tcl" | "d" | "fs" => Code,
        "pem" | "crt" | "cer" | "key" | "pfx" | "p12" | "pub" | "gpg" | "asc" => Cert,
        "diff" | "patch" => Diff,
        "dll" | "so" | "dylib" | "lib" | "a" | "rlib" | "o" | "obj" => Library,
        _ if name.starts_with('.') => Dotfile,
        _ => File,
    }
}

/// The kind of the entry at `path`: a symbolic link (of the file system, not followed), else by its name.
pub fn path_kind(path: &std::path::Path, open: bool) -> FileKind {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink()) {
        return Symlink;
    }
    let name = path
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
    kind_of(&name, path.is_dir(), open)
}

/// The kind of the entry `name`: a folder (`open`: expanded) or a file.
pub fn kind_of(name: &str, is_dir: bool, open: bool) -> FileKind {
    if is_dir {
        folder_kind(name, open)
    } else {
        file_kind(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_follow_the_table_order() {
        for (i, (k, ..)) in KINDS.iter().enumerate() {
            assert_eq!(*k as usize, i, "{k:?}");
        }
        assert_eq!(KINDS.len(), CrawForm as usize + 1);
    }

    #[test]
    fn names_map_to_kinds() {
        let files = [
            ("main.rs", Rust),
            ("MAIN.RS", Rust),
            ("Cargo.toml", Cargo),
            ("Cargo.lock", Lock),
            ("a.rfm", Form),
            ("README.md", Readme),
            ("notes.MD", Markdown),
            ("config.toml", Toml),
            ("a.json", Json),
            ("a.yml", Yaml),
            ("a.yaml", Yaml),
            ("a.xml", Xml),
            ("index.html", Html),
            ("s.css", Css),
            ("a.js", Js),
            ("a.ts", Ts),
            ("a.tsx", Tsx),
            ("a.py", Python),
            ("a.nim", Nim),
            ("x.nimble", Nim),
            ("a.zig", Zig),
            ("a.go", Go),
            ("a.ml", OCaml),
            ("a.hs", Haskell),
            ("a.c", C),
            ("a.cpp", Cpp),
            ("a.h", Header),
            ("a.cs", CSharp),
            ("A.java", Java),
            ("a.kt", Kotlin),
            ("run.sh", Shell),
            ("a.ps1", PowerShell),
            ("a.bat", Bat),
            ("q.sql", Sql),
            ("d.sqlite", Database),
            ("d.db", Database),
            ("a.PNG", Image),
            ("a.svg", Image),
            ("a.ttf", Font),
            ("a.mp3", Audio),
            ("a.mp4", Video),
            ("a.zip", Archive),
            ("a.tar", Archive),
            ("a.gz", Archive),
            ("a.pdf", Pdf),
            ("a.docx", Doc),
            ("a.txt", Text),
            ("a.log", Log),
            ("LICENSE", License),
            ("LICENSE-MIT", License),
            (".gitignore", GitIgnore),
            (".env", Env),
            (".env.local", Env),
            (".bashrc", Dotfile),
            ("Makefile", Build),
            ("CMakeLists.txt", Build),
            ("Dockerfile", Docker),
            ("a.ini", Config),
            ("a.cfg", Config),
            ("a.exe", Executable),
            ("a.dll", Library),
            ("yarn.lock", Lock),
            ("a.lock", Lock),
            ("a.proj.ffproj", Project),
            ("a.rb", Code),
            ("a.php", Code),
            ("a.swift", Code),
            ("a.jl", Code),
            ("a.vue", Code),
            ("a.pem", Cert),
            ("id.pub", Cert),
            ("a.diff", Diff),
            ("x.patch", Diff),
            ("main.craw", Craw),
            ("Main.CRAW", Craw),
            ("form.crawform", CrawForm),
            ("mystery.xyz", File),
            ("noext", File),
        ];
        for (name, kind) in files {
            assert_eq!(file_kind(name), kind, "{name}");
        }
        let dirs = [
            ("src", false, Src),
            ("Tests", false, Tests),
            ("target", false, Target),
            (".git", false, Git),
            ("docs", false, Docs),
            ("assets", false, Assets),
            ("examples", false, Examples),
            ("misc", false, Folder),
            ("misc", true, FolderOpen),
        ];
        for (name, open, kind) in dirs {
            assert_eq!(kind_of(name, true, open), kind, "{name}");
        }
    }

    #[test]
    fn every_kind_has_a_symbol_and_a_known_icon() {
        crate::icons::register_all();
        for (k, icon, tint, g) in KINDS {
            assert!(!g.is_whitespace() && !g.is_control(), "{k:?}");
            assert!(crate::icons::find(icon).is_some(), "{k:?}: no icon {icon}");
            assert!(
                crate::icons::parse_color(tint).is_some(),
                "{k:?}: tint {tint}"
            );
        }
    }

    #[test]
    fn a_symlink_is_a_symlink_kind() {
        let dir = std::env::temp_dir().join(format!("filekind-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (real, link) = (dir.join("a.rs"), dir.join("b.rs"));
        std::fs::write(&real, "").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&real, &link).unwrap();
        #[cfg(unix)]
        assert_eq!(path_kind(&link, false), Symlink);
        assert_eq!(path_kind(&real, false), Rust);
        assert_eq!(path_kind(&dir, true), FolderOpen);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
