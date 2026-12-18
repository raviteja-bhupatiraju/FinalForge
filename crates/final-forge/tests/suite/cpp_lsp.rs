//! C and C++ as the IDE has them, with the real clangd: the requests the editor makes (hover,
//! completion with documentation, definition across files, references, rename, formatting,
//! inlay hints, semantic tokens, clang-tidy diagnostics with fixes, Switch Header/Source), a C++23
//! and a C23 project with their standards (nothing the standard allows is flagged), and a CMake
//! build whose compiler messages are read from the real output.
//!
//! The tools are found like the IDE finds them (`lang::cpp::find_clangd`: the PATH, `~/tools/clangd`,
//! `/usr/lib/llvm-*`, ...).  The tests are `#[ignore]`d (`external:`): run them with `--run-ignored`; a missing tool fails them.  No display is
//! needed.

use crate::support_ide::scratch_in;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use final_forge::designer::build::BuildEvent;
use final_forge::lang::cpp as cpplang;
use final_forge::lang::{self, ToolPaths};
use final_forge::lsp::{CharPos, CharRange, LspClient, LspEvent};
use lsp_types as lt;
use lsp_types::request as req;

fn scratch(name: &str) -> PathBuf {
    scratch_in("rs-cpp", name, "proj")
}

fn require_clangd() {
    assert!(
        cpplang::find_clangd("").is_some(),
        "clangd is not installed"
    );
}

fn line_of(text: &str, needle: &str) -> u32 {
    text.lines()
        .position(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("{needle}")) as u32
}

fn uri(p: &Path) -> String {
    final_forge::lsp::path_to_uri(p).as_str().to_string()
}

/// A running clangd, started the way the IDE starts it (its command line and its `.clangd`).
struct Server {
    client: LspClient,
    diagnostics: std::collections::HashMap<PathBuf, Vec<lt::Diagnostic>>,
}

impl Server {
    fn start(root: &Path) -> Server {
        let l = lang::by_id("cpp").unwrap();
        let s = l.server().unwrap();
        let paths = ToolPaths::default();
        let (program, args) = s.command_for(&paths, root).expect("clangd");
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let client = LspClient::start(
            &program,
            &args,
            root,
            s.settings_for(&paths, root),
            Box::new(|| {}),
        )
        .unwrap();
        let mut me = Server {
            client,
            diagnostics: Default::default(),
        };
        let end = Instant::now() + Duration::from_secs(60);
        while !me.client.is_ready() {
            assert!(Instant::now() < end, "clangd did not become ready");
            me.pump();
            std::thread::sleep(Duration::from_millis(10));
        }
        me
    }

    fn pump(&mut self) -> Vec<LspEvent> {
        let mut others = Vec::new();
        for e in self.client.poll() {
            match e {
                LspEvent::Diagnostics {
                    path, diagnostics, ..
                } => {
                    self.diagnostics.insert(path, diagnostics);
                }
                other => others.push(other),
            }
        }
        others
    }

    fn answer(&mut self, id: final_forge::lsp::RequestId) -> serde_json::Value {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            for e in self.pump() {
                if let LspEvent::Response { id: i, result, .. } = e
                    && i == id
                {
                    return result.unwrap_or_else(|e| panic!("error answer: {e:?}"));
                }
            }
            assert!(Instant::now() < end, "no answer from clangd");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn open(&mut self, file: &Path) -> String {
        let text = std::fs::read_to_string(file).unwrap();
        self.client.did_open(
            file,
            lang::by_id("cpp").unwrap().lsp_language_id(file),
            &text,
        );
        text
    }

    /// The diagnostics clangd published for `file` (waits for the first publication, and for one
    /// that holds `needle` when given).
    fn diagnostics_of(&mut self, file: &Path, needle: Option<&str>) -> Vec<lt::Diagnostic> {
        let end = Instant::now() + Duration::from_secs(90);
        while Instant::now() < end {
            self.pump();
            if let Some(d) = self.diagnostics.get(file)
                && needle.is_none_or(|n| {
                    d.iter().any(|d| {
                        d.message.contains(n)
                            || d.code.as_ref().is_some_and(
                                |c| matches!(c, lt::NumberOrString::String(s) if s.contains(n)),
                            )
                    })
                })
            {
                return d.clone();
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        self.diagnostics.get(file).cloned().unwrap_or_default()
    }

    fn raw(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
        let id = self.client.request_raw(method, params);
        self.answer(id)
    }

    fn items(&mut self, file: &Path, pos: CharPos) -> Vec<lt::CompletionItem> {
        let id = self.client.completion(file, pos, None);
        match LspClient::parse::<req::Completion>(self.answer(id)).unwrap() {
            Some(lt::CompletionResponse::Array(a)) => a,
            Some(lt::CompletionResponse::List(l)) => l.items,
            None => Vec::new(),
        }
    }
}

fn write(dir: &Path, rel: &str, text: &str) -> PathBuf {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, text).unwrap();
    p
}

const GEO_HPP: &str = "#pragma once
#include <string>

/// A shape with a name and an area.
struct Shape {
    std::string name;
    double width = 0;
    double height = 0;
    /// The area of the shape in square units.
    double area() const;
};

/// Adds two numbers.
int add(int first, int second);
";

const GEO_CPP: &str = "#include \"geo.hpp\"

double Shape::area() const { return width * height; }

int add(int first, int second) { return first + second; }
";

const MAIN_CPP: &str = "#include <cstdlib>
#include <print>
#include <vector>

#include \"geo.hpp\"

// C++23: deducing this and std::print.
struct Counter {
    int value = 0;
    auto&& bump(this auto&& self, int n) {
        self.value += n;
        return self;
    }
};

int main() {
    Shape sh;
    sh.width = 2;
    sh.height = 3;
    Counter c;
    c.bump(1).bump(2);
    std::vector<int> v{1, 2, 3};
    auto total = add(c.value, static_cast<int>(v.size()));
    std::println(\"{} {} {}\", sh.area(), total, sh.name);
    return EXIT_SUCCESS;
}
";

#[test]
#[ignore = "external: clangd, cmake and a C++ compiler"]
fn clangd_answers_what_an_editor_asks_of_a_cpp23_project() {
    final_forge::register_languages();
    require_clangd();
    let dir = scratch("cpp23");
    write(
        &dir,
        "CMakeLists.txt",
        "cmake_minimum_required(VERSION 3.20)\nproject(geo LANGUAGES CXX)\nset(CMAKE_CXX_STANDARD 23)\nadd_executable(geo main.cpp geo.cpp)\n",
    );
    let hpp = write(&dir, "geo.hpp", GEO_HPP);
    let cpp = write(&dir, "geo.cpp", GEO_CPP);
    let main = write(&dir, "main.cpp", MAIN_CPP);
    let mut s = Server::start(&dir);
    // The IDE wrote the project's .clangd: the default standard, since there is no database yet.
    let clangd_cfg = std::fs::read_to_string(dir.join(".clangd")).unwrap();
    assert!(clangd_cfg.contains("'-std=c++23'"), "{clangd_cfg}");
    let caps = s.client.capabilities().cloned().unwrap();
    assert!(
        caps.hover_provider.is_some()
            && caps.definition_provider.is_some()
            && caps.rename_provider.is_some()
            && caps.semantic_tokens_provider.is_some()
            && caps.inlay_hint_provider.is_some()
    );
    s.open(&hpp);
    s.open(&cpp);
    s.open(&main);

    // C++23 is not an error: deducing this and <print> are known.
    let d = s.diagnostics_of(&main, None);
    let errors: Vec<&str> = d
        .iter()
        .filter(|d| d.severity == Some(lt::DiagnosticSeverity::ERROR))
        .map(|d| d.message.as_str())
        .collect();
    assert!(errors.is_empty(), "C++23 code flagged: {errors:?}");

    // Hover: the signature and the documentation comment.
    let call = line_of(MAIN_CPP, "auto total = add(");
    let add_col = MAIN_CPP
        .lines()
        .nth(call as usize)
        .unwrap()
        .find("add(")
        .unwrap() as u32
        + 1;
    let id = s.client.hover(&main, CharPos::new(call, add_col));
    let hover = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(
        hover.contains("int add(int first, int second)") && hover.contains("Adds two numbers"),
        "{hover}"
    );
    let id = s
        .client
        .hover(&main, CharPos::new(line_of(MAIN_CPP, "Shape sh;"), 6));
    assert!(
        serde_json::to_string(&s.answer(id))
            .unwrap()
            .contains("A shape with a name and an area")
    );

    // Completion with documentation: members after a dot.
    let broken = MAIN_CPP.replace("sh.height = 3;", "sh.hei");
    std::fs::write(&main, &broken).unwrap();
    s.client.did_change(&main, &broken);
    let line = line_of(&broken, "sh.hei");
    let items = s.items(&main, CharPos::new(line, 10));
    let height = items
        .iter()
        .find(|i| i.label.trim_start_matches(['•', ' ']).starts_with("height"))
        .unwrap_or_else(|| {
            panic!(
                "{:?}",
                items.iter().take(15).map(|i| &i.label).collect::<Vec<_>>()
            )
        });
    assert!(
        height
            .detail
            .as_deref()
            .is_some_and(|d| d.contains("double"))
            || height.label_details.is_some(),
        "detail: {height:?}"
    );
    let broken2 = MAIN_CPP.replace("sh.height = 3;", "sh.ar");
    s.client.did_change(&main, &broken2);
    let items = s.items(&main, CharPos::new(line_of(&broken2, "sh.ar"), 9));
    let area = items
        .iter()
        .find(|i| i.label.contains("area"))
        .unwrap_or_else(|| {
            panic!(
                "{:?}",
                items.iter().take(15).map(|i| &i.label).collect::<Vec<_>>()
            )
        });
    // Documentation arrives with the item or on resolve.
    let doc = match &area.documentation {
        Some(d) => format!("{d:?}"),
        None => {
            let id = s.client.request_raw(
                "completionItem/resolve",
                serde_json::to_value(area).unwrap(),
            );
            s.answer(id).to_string()
        }
    };
    assert!(doc.contains("area of the shape"), "documentation: {doc}");
    s.client.did_change(&main, MAIN_CPP);
    std::fs::write(&main, MAIN_CPP).unwrap();

    // Definition across files, from a use to the declaration and from the declaration to the definition.
    let id = s.client.goto_definition(&main, CharPos::new(call, add_col));
    let def = serde_json::to_string(&s.answer(id)).unwrap();
    // clangd goes to the definition when it knows it (geo.cpp), else the declaration (geo.hpp).
    assert!(
        def.contains("geo.cpp") || def.contains("geo.hpp\""),
        "{def}"
    );
    assert!(
        def.contains(&format!("\"line\":{}", line_of(GEO_CPP, "int add(")))
            || def.contains(&format!("\"line\":{}", line_of(GEO_HPP, "int add("))),
        "{def}"
    );
    let id = s
        .client
        .goto_definition(&hpp, CharPos::new(line_of(GEO_HPP, "int add("), 5));
    let to_def = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(
        to_def.contains("geo.cpp"),
        "declaration to definition: {to_def}"
    );

    // Switch Header/Source.
    let to_header = s.raw(
        "textDocument/switchSourceHeader",
        serde_json::json!({ "uri": uri(&cpp) }),
    );
    assert_eq!(
        to_header.as_str().map(|u| u.ends_with("/geo.hpp")),
        Some(true),
        "{to_header}"
    );
    let to_source = s.raw(
        "textDocument/switchSourceHeader",
        serde_json::json!({ "uri": uri(&hpp) }),
    );
    assert_eq!(
        to_source.as_str().map(|u| u.ends_with("/geo.cpp")),
        Some(true),
        "{to_source}"
    );

    // References and rename across the files.
    let id = s
        .client
        .references(&main, CharPos::new(call, add_col), true);
    let refs = LspClient::parse::<req::References>(s.answer(id))
        .unwrap()
        .unwrap();
    assert!(refs.len() >= 2, "{refs:?}");
    let id = s.client.rename(&main, CharPos::new(call, add_col), "sum");
    let edit = LspClient::parse::<req::Rename>(s.answer(id))
        .unwrap()
        .unwrap();
    let files = edit.changes.map(|c| c.len()).unwrap_or(0);
    assert!(
        files >= 2,
        "rename touches the header, the source and the use: {files}"
    );

    // Inlay hints: parameter names and deduced types.
    let id = s.client.inlay_hints(
        &main,
        CharRange::new(CharPos::new(0, 0), CharPos::new(30, 0)),
    );
    let hints = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(
        hints.contains("first") || hints.contains("n:"),
        "parameter hints: {hints}"
    );
    assert!(hints.contains("int"), "deduced type: {hints}");

    // Semantic tokens: functions and types.
    let id = s.client.semantic_tokens_full(&main);
    let tokens = LspClient::parse::<req::SemanticTokensFullRequest>(s.answer(id))
        .unwrap()
        .unwrap();
    let lt::SemanticTokensResult::Tokens(tokens) = tokens else {
        panic!("tokens")
    };
    let decoded = s.client.decode_semantic_tokens(&main, &tokens);
    let is = |name: &str| decoded.tokens.iter().any(|t| decoded.type_name(t) == name);
    assert!(
        is("function") && (is("class") || is("type")),
        "{:?}",
        decoded.tokens.iter().take(10).collect::<Vec<_>>()
    );

    // Document symbols and workspace symbols (after the background index).
    let id = s.client.document_symbols(&hpp);
    let syms = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(syms.contains("Shape") && syms.contains("add"), "{syms}");

    // Formatting follows .clang-format.
    std::fs::write(
        dir.join(".clang-format"),
        cpplang::clang_format_text("LLVM", 4, 100),
    )
    .unwrap();
    let messy = "int   main( ){int x=1;\nreturn   x;}\n";
    let messy_file = write(&dir, "messy.cpp", messy);
    s.open(&messy_file);
    let id = s.client.formatting(&messy_file, 4, true);
    let fmt = LspClient::parse::<req::Formatting>(s.answer(id))
        .unwrap()
        .unwrap_or_default();
    assert!(!fmt.is_empty(), "clang-format answers with edits");
    // Small edits, like gofmt: the brace moves to the line of main, the body is indented by 4.
    assert!(
        fmt.iter().any(|e| e.new_text.contains("\n    ")) && fmt.iter().any(|e| e.new_text == " "),
        "{fmt:?}"
    );

    // Errors are flagged: an undeclared name.
    let bad = write(&dir, "bad.cpp", "int main() { return undefined_name; }\n");
    s.open(&bad);
    let d = s.diagnostics_of(&bad, Some("undefined_name"));
    assert!(
        d.iter().any(|d| d.message.contains("undefined_name")
            && d.severity == Some(lt::DiagnosticSeverity::ERROR)),
        "{d:?}"
    );

    // clang-tidy: modernize-use-nullptr, with a fix the code actions offer.
    let tidy = write(
        &dir,
        "tidy.cpp",
        "int main() {\n    int* p = 0;\n    return p == nullptr;\n}\n",
    );
    s.open(&tidy);
    let d = s.diagnostics_of(&tidy, Some("modernize-use-nullptr"));
    let nullptr = d.iter().find(|d| d.code.as_ref().is_some_and(|c| matches!(c, lt::NumberOrString::String(s) if s.contains("modernize-use-nullptr")))).unwrap_or_else(|| panic!("clang-tidy diagnostics: {d:?}"));
    eprintln!("clang-tidy severity: {:?}", nullptr.severity);
    let range = CharRange::new(
        CharPos::new(nullptr.range.start.line, nullptr.range.start.character),
        CharPos::new(nullptr.range.end.line, nullptr.range.end.character),
    );
    let id = s.client.code_actions(&tidy, range, vec![nullptr.clone()]);
    let actions = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(
        actions.contains("quickfix") && actions.contains("nullptr"),
        "clang-tidy fix-it as a quick fix: {actions}"
    );
}

const C23_MAIN: &str = "#include <stdio.h>

[[nodiscard]] int answer(void) {
    constexpr int base = 40;
    return base + 2;
}

static const unsigned char data[] = {
#embed \"data.bin\"
};

int main(void) {
    int *none = nullptr;
    typeof(answer()) value = answer();
    bool flag = true;
    printf(\"%d %d %zu\\n\", value, flag, sizeof data);
    return none == nullptr ? 0 : 1;
}
";

#[test]
#[ignore = "external: clangd, cmake and a C++ compiler"]
fn clangd_knows_c23() {
    final_forge::register_languages();
    require_clangd();
    let dir = scratch("c23");
    write(
        &dir,
        "CMakeLists.txt",
        "cmake_minimum_required(VERSION 3.20)\nproject(c23app LANGUAGES C)\nset(CMAKE_C_STANDARD 23)\nadd_executable(c23app main.c)\n",
    );
    std::fs::write(dir.join("data.bin"), [1u8, 2, 3, 4]).unwrap();
    let main = write(&dir, "main.c", C23_MAIN);
    let mut s = Server::start(&dir);
    let cfg = std::fs::read_to_string(dir.join(".clangd")).unwrap();
    assert!(cfg.contains("'-std=c23'"), "{cfg}");
    assert_eq!(lang::by_id("cpp").unwrap().lsp_language_id(&main), "c");
    s.open(&main);
    let d = s.diagnostics_of(&main, None);
    let errors: Vec<&str> = d
        .iter()
        .filter(|d| d.severity == Some(lt::DiagnosticSeverity::ERROR))
        .map(|d| d.message.as_str())
        .collect();
    assert!(
        errors.is_empty(),
        "C23 code flagged (constexpr, nullptr, typeof, [[nodiscard]], #embed, bool): {errors:?}"
    );
    // With an older standard the same code is an error: the standard is applied.
    let old = write(
        &dir,
        "old.c",
        "int main(void) { int *p = nullptr; return p == nullptr; }\n",
    );
    let p = cpplang::CppProject {
        c_std: "c99".into(),
        ..Default::default()
    };
    p.save(&dir).unwrap();
    s.client.shutdown();
    let mut s2 = Server::start(&dir);
    let cfg = std::fs::read_to_string(dir.join(".clangd")).unwrap();
    assert!(cfg.contains("'-std=c99'"), "{cfg}");
    s2.open(&old);
    let d = s2.diagnostics_of(&old, Some("nullptr"));
    assert!(
        d.iter()
            .any(|d| d.severity == Some(lt::DiagnosticSeverity::ERROR)),
        "nullptr is not C99: {d:?}"
    );
    let id = s2.client.hover(&old, CharPos::new(0, 6));
    let _ = s2.answer(id);
}

fn build(dir: &Path, release: bool) -> (Vec<BuildEvent>, bool, Option<PathBuf>) {
    let l = lang::by_id("cpp").unwrap();
    let compiler = cpplang::find_compiler("").expect("a C++ compiler");
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = events.clone();
    let job = l
        .build(
            dir,
            if release { "release" } else { "dev" },
            &compiler,
            Box::new(move |e| sink.lock().unwrap().push(e)),
        )
        .expect("a build");
    let end = Instant::now() + Duration::from_secs(300);
    loop {
        let done = events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, BuildEvent::Finished { .. }));
        if done {
            break;
        }
        assert!(Instant::now() < end, "the build did not finish");
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(job);
    let evs = std::mem::take(&mut *events.lock().unwrap());
    let (ok, exe) = evs
        .iter()
        .find_map(|e| match e {
            BuildEvent::Finished {
                success,
                executable,
                ..
            } => Some((*success, executable.clone())),
            _ => None,
        })
        .unwrap();
    (evs, ok, exe)
}

#[test]
#[ignore = "external: clangd, cmake and a C++ compiler"]
fn cmake_builds_write_the_database_and_report_the_compilers_messages() {
    final_forge::register_languages();
    assert!(
        cpplang::find_tool("cmake", "").is_some() && cpplang::find_compiler("").is_some(),
        "cmake or a C++ compiler not installed"
    );
    let l = lang::by_id("cpp").unwrap();
    let dir = scratch("build").join("hello-app");
    let main = l.create_from_template("cpp_console", &dir).unwrap();
    assert!(main.ends_with("src/main.cpp"));
    let (events, ok, exe) = build(&dir, false);
    let text: Vec<String> = events.iter().map(|e| format!("{e:?}")).collect();
    assert!(ok, "the template builds: {}", text.join("\n"));
    assert!(
        dir.join("build/compile_commands.json").is_file(),
        "CMake wrote the compilation database"
    );
    let exe = exe.expect("the program");
    assert!(exe.is_file(), "{}", exe.display());
    let out = std::process::Command::new(&exe).output().unwrap();
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("The answer is 42"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    // The .clangd follows the database.
    assert!(
        std::fs::read_to_string(dir.join(".clangd"))
            .unwrap()
            .contains("CompilationDatabase: 'build'")
    );
    // A compile error becomes a message with its place.
    std::fs::write(&main, "int main() {\n    return missing_function(1);\n}\n").unwrap();
    let (events, ok, _) = build(&dir, false);
    assert!(!ok);
    let msgs: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            BuildEvent::Message(m) => Some(m.clone()),
            _ => None,
        })
        .collect();
    let m = msgs
        .iter()
        .find(|m| m.is_error() && m.text.contains("missing_function"))
        .unwrap_or_else(|| panic!("{msgs:?}"));
    assert_eq!(m.line, 2);
    assert_eq!(
        m.file
            .as_ref()
            .map(|f| f.file_name().unwrap().to_string_lossy().to_string()),
        Some("main.cpp".to_string())
    );
    assert!(
        m.file.as_ref().unwrap().is_file(),
        "the message's path opens: {:?}",
        m.file
    );
}

#[test]
#[ignore = "external: clangd, cmake and a C++ compiler"]
fn a_plain_folder_builds_with_the_compiler_itself() {
    final_forge::register_languages();
    assert!(cpplang::find_compiler("").is_some(), "no C++ compiler");
    let dir = scratch("plain").join("plain-app");
    write(
        &dir,
        "main.cpp",
        "#include <iostream>\nint main() { std::cout << \"plain ok\\n\"; }\n",
    );
    let (events, ok, exe) = build(&dir, false);
    assert!(ok, "{events:?}");
    let out = std::process::Command::new(exe.unwrap()).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "plain ok");
}

/// Runs a test command like the explorer's runner does and feeds the output to the support's parser.
fn run_tests(
    root: &Path,
    items: Option<&[final_forge::testing::TestItem]>,
) -> std::collections::BTreeMap<String, final_forge::testing::TestResult> {
    use final_forge::lang::testing::{TestEvent, TestSupport};
    let support = final_forge::lang::cpp_tests::CppTests;
    let known = support.scan(root);
    let mut out = std::collections::BTreeMap::new();
    for c in support.run_commands(root, Path::new("unused"), items) {
        let o = std::process::Command::new(&c.program)
            .args(&c.args)
            .current_dir(&c.dir)
            .output()
            .unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        let mut p = support.parser(root, &known);
        let mut ev: Vec<TestEvent> = text.lines().flat_map(|l| p.line(l)).collect();
        ev.extend(p.finish(o.status.code()));
        for e in ev {
            if let TestEvent::Finished(id, r)
            | TestEvent::Discovered(final_forge::testing::TestItem { id, .. }, r) = e
            {
                out.insert(id, r);
            }
        }
    }
    out
}

#[test]
#[ignore = "external: clangd, cmake and a C++ compiler"]
fn ctest_tests_are_listed_run_and_debugged_through_the_explorer_support() {
    final_forge::register_languages();
    use final_forge::lang::testing::TestSupport;
    use final_forge::testing::TestStatus;
    assert!(
        cpplang::find_tool("cmake", "").is_some()
            && cpplang::find_tool("ctest", "").is_some()
            && cpplang::find_compiler("").is_some(),
        "cmake, ctest or a C++ compiler not installed"
    );
    let dir = scratch("ctest");
    write(
        &dir,
        "CMakeLists.txt",
        "cmake_minimum_required(VERSION 3.20)\nproject(ct LANGUAGES CXX)\nenable_testing()\n\
        add_executable(t_pass pass.cpp)\nadd_executable(t_fail fail.cpp)\nadd_executable(t_skip skip.cpp)\n\
        add_test(NAME pass COMMAND t_pass)\nadd_test(NAME Suite.Fails COMMAND t_fail)\nadd_test(NAME skipper COMMAND t_skip)\n\
        set_tests_properties(skipper PROPERTIES SKIP_RETURN_CODE 77 LABELS slow)\n\
        add_test(NAME switched_off COMMAND t_pass)\nset_tests_properties(switched_off PROPERTIES DISABLED TRUE)\n",
    );
    write(&dir, "pass.cpp", "int main() { return 0; }\n");
    write(
        &dir,
        "fail.cpp",
        "#include <cstdio>\nint main() { std::puts(\"expected 4 got 5\"); return 1; }\n",
    );
    write(&dir, "skip.cpp", "int main() { return 77; }\n");
    let (events, ok, _) = build(&dir, false);
    assert!(ok, "{events:?}");
    let support = final_forge::lang::cpp_tests::CppTests;
    let items = support.scan(&dir);
    let by = |n: &str| {
        items
            .iter()
            .find(|i| i.filter == n)
            .unwrap_or_else(|| panic!("{n} in {items:?}"))
    };
    assert_eq!(items.len(), 4, "{items:?}");
    assert_eq!(
        by("Suite.Fails").groups.last().map(String::as_str),
        Some("Suite")
    );
    assert_eq!(by("skipper").groups, ["slow"], "grouped by label");
    assert_eq!(by("pass").groups, ["tests"]);
    assert!(by("switched_off").ignored, "DISABLED");
    assert!(
        by("pass")
            .file
            .as_ref()
            .is_some_and(|f| f.ends_with("CMakeLists.txt")),
        "the add_test line: {:?}",
        by("pass").file
    );
    assert_eq!(by("pass").line, 6, "0-based line of add_test");

    // Run all.
    let r = run_tests(&dir, None);
    assert_eq!(r["ctest::pass"].status, TestStatus::Passed, "{r:?}");
    assert_eq!(r["ctest::Suite.Fails"].status, TestStatus::Failed, "{r:?}");
    assert!(
        r["ctest::Suite.Fails"].output.contains("expected 4 got 5"),
        "captured output on the node: {:?}",
        r["ctest::Suite.Fails"]
    );
    assert_eq!(
        r["ctest::skipper"].status,
        TestStatus::Ignored,
        "SKIP_RETURN_CODE: {r:?}"
    );
    assert_eq!(
        r["ctest::switched_off"].status,
        TestStatus::Ignored,
        "{r:?}"
    );
    // Run one, run failed.
    let one = run_tests(&dir, Some(&[by("pass").clone()]));
    assert_eq!(one.len(), 1, "{one:?}");
    let failed = run_tests(&dir, Some(&[by("Suite.Fails").clone()]));
    assert_eq!(failed.keys().collect::<Vec<_>>(), ["ctest::Suite.Fails"]);
    // Debug one: the test's own program and folder.
    let d = support
        .debug_target(&dir, Path::new("unused"), by("Suite.Fails"))
        .unwrap();
    assert!(
        d.program
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("t_fail")
            && d.program.is_file(),
        "{d:?}"
    );
    assert_eq!(d.language, "cpp");
    assert!(d.cwd.is_dir());

    // A timeout is a failure; Exception too (a crashing test).
    write(
        &dir,
        "crash.cpp",
        "#include <csignal>\nint main() { raise(SIGSEGV); }\n",
    );
    let cml = std::fs::read_to_string(dir.join("CMakeLists.txt")).unwrap();
    std::fs::write(
        dir.join("CMakeLists.txt"),
        cml + "add_executable(t_crash crash.cpp)\nadd_test(NAME crashes COMMAND t_crash)\n",
    )
    .unwrap();
    let (_, ok, _) = build(&dir, false);
    assert!(ok);
    let r = run_tests(&dir, None);
    assert_eq!(r["ctest::crashes"].status, TestStatus::Failed, "{r:?}");
}

#[test]
#[ignore = "external: clangd, cmake and a C++ compiler"]
fn test_programs_run_without_ctest() {
    final_forge::register_languages();
    use final_forge::lang::testing::TestSupport;
    use final_forge::testing::TestStatus;
    assert!(cpplang::find_compiler("").is_some(), "no C++ compiler");
    let dir = scratch("progs").join("plain-tests");
    write(&dir, "main.cpp", "int main() { return 0; }\n");
    let (_, ok, exe) = build(&dir, false);
    assert!(ok);
    // The program has no "test" in its name: add one that has.
    let tp = dir.join("build").join("unit_test");
    std::fs::copy(exe.unwrap(), &tp).unwrap();
    let failing = dir.join("build").join("other_test");
    std::fs::write(&failing, "#!/bin/sh\necho oops\nexit 2\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&failing, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let items = final_forge::lang::cpp_tests::CppTests.scan(&dir);
    assert!(
        items.iter().all(|i| i.id.starts_with("bin::")) && items.len() >= 2,
        "{items:?}"
    );
    let r = run_tests(&dir, None);
    assert_eq!(r["bin::unit_test"].status, TestStatus::Passed, "{r:?}");
    #[cfg(unix)]
    {
        assert_eq!(r["bin::other_test"].status, TestStatus::Failed, "{r:?}");
        assert!(r["bin::other_test"].output.contains("oops"));
    }
}

/// Every C/C++ template as the IDE makes it: it builds with CMake (the direct one too), the console programs run, and the
/// form projects are plain C++ against the prebuilt CCL C library: no Rust or cargo in their text, and clangd's include
/// cleaner (MissingIncludes: Strict) has nothing to say about their sources.  The form programs open a window, so they are
/// only built here.  Skipped where cmake, a compiler or the CCL runtime is missing.
#[test]
#[ignore = "external: clangd, cmake and a C++ compiler"]
fn every_cpp_template_builds_and_form_projects_are_plain_cpp() {
    final_forge::register_languages();
    assert!(
        cpplang::find_tool("cmake", "").is_some() && cpplang::find_compiler("").is_some(),
        "cmake or a C++ compiler not installed"
    );
    let l = lang::by_id("cpp").unwrap();
    for key in [
        "cpp_console",
        "c_console",
        "cpp_library",
        "cpp_shared_library",
        "cpp_application",
        "cpp_button_demo",
        "cpp_ccl_direct",
    ] {
        let dir = scratch(key).join("my app");
        let first = match l.create_from_template(key, &dir) {
            Ok(f) => f,
            Err(e) if key == "cpp_ccl_direct" => {
                eprintln!("{key}: no CCL C library here ({e})");
                continue;
            }
            Err(e) => panic!("{key}: {e}"),
        };
        let (events, ok, exe) = build(&dir, false);
        let text: Vec<String> = events.iter().map(|e| format!("{e:?}")).collect();
        let text = text.join("\n");
        assert!(ok, "{key} builds:\n{text}");
        let form = key == "cpp_application" || key == "cpp_button_demo";
        if form {
            // Nothing in the form projects' text names Rust or cargo ("Final Forge" is the IDE's name).
            for f in [
                "README.md",
                "CMakeLists.txt",
                "build.cmd",
                "src/main.cpp",
                "src/unit1.cpp",
                "main.cpp",
            ] {
                let t = std::fs::read_to_string(dir.join(f))
                    .unwrap_or_default()
                    .replace("Final Forge", "the IDE");
                assert!(
                    !t.to_lowercase().contains("cargo")
                        && !t.contains("Rust")
                        && !t.contains("rustc"),
                    "{key}/{f} mentions Rust or cargo:\n{t}"
                );
            }
        }
        if form && std::env::var_os("FINAL_FORGE_PREBUILT_RUNTIME").is_some() {
            assert!(
                !text.to_lowercase().contains("cargo")
                    && !text.contains("Compiling")
                    && !text.contains("rustc"),
                "{key}: the prebuilt runtime is used, no cargo:\n{text}"
            );
        }
        if !key.ends_with("_library") && !form && key != "cpp_ccl_direct" {
            let out = std::process::Command::new(exe.expect("the program"))
                .output()
                .unwrap();
            assert!(
                out.status.success()
                    && String::from_utf8_lossy(&out.stdout).contains("The answer is 42"),
                "{key}: {}",
                String::from_utf8_lossy(&out.stdout)
            );
        }
        if key.ends_with("_library") {
            let st = std::process::Command::new("ctest")
                .arg("--test-dir")
                .arg(dir.join("build"))
                .output();
            if let Ok(o) = st {
                assert!(
                    o.status.success(),
                    "{key}: ctest\n{}",
                    String::from_utf8_lossy(&o.stdout)
                );
            }
        }
        if form {
            require_clangd();
            let src = dir.join("src").join("unit1.cpp");
            assert!(first.ends_with("unit1.rfm"));
            let mut s = Server::start(&dir);
            s.open(&src);
            let d = s.diagnostics_of(&src, None);
            let bad: Vec<&str> = d
                .iter()
                .filter(|d| d.severity != Some(lt::DiagnosticSeverity::HINT))
                .map(|d| d.message.as_str())
                .chain(
                    d.iter()
                        .filter(|d| d.message.contains("No header providing"))
                        .map(|d| d.message.as_str()),
                )
                .collect();
            assert!(
                bad.is_empty(),
                "{key}: clangd has something to say about unit1.cpp: {bad:?}"
            );
            s.client.shutdown();
        }
    }
}
