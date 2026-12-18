//! Go as the IDE has it, with the real Go tools: gopls answering the
//! requests the editor makes, the build (`go build`) and its messages read
//! from the compiler's real output, `go test -json` read into the Test
//! Explorer's results, and a breakpoint under Delve with locals,
//! goroutines and a conditional breakpoint.
//!
//! The tools are found like the IDE finds them (`lang::go::find_go`,
//! `find_tool`: the PATH, `~/tools/go/bin`, `~/go/bin`, ...).  Where one is
//! missing a test fails (the tests are `#[ignore]`d: run them with `--run-ignored`).  No display is needed.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::support_ide::scratch_in;
use ccl::extra::TextPos;
use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::debug::AdapterKind;
use final_forge::designer::build::BuildEvent;
use final_forge::designer::ide::features::debug::{self as dbg, DebugFeature, Phase};
use final_forge::designer::ide::features::{self};
use final_forge::designer::ide::{ExtCommand, Ide, IdeCommand};
use final_forge::lang::go::{self as golang, Go};
use final_forge::lang::testing::TestEvent;
use final_forge::lang::{self, Language, ToolPaths};
use final_forge::lsp::{CharPos, CharRange, LspClient, LspEvent};
use final_forge::testing::TestStatus;
use lsp_types as lt;
use lsp_types::request as req;

fn scratch(name: &str) -> PathBuf {
    scratch_in("rs-go", name, "proj")
}

fn require(what: &[&str]) {
    for t in what {
        let found = if *t == "go" {
            golang::find_go("").is_some()
        } else {
            golang::find_tool(t, "").is_some()
        };
        assert!(found, "{t} is not installed");
    }
}

fn go() -> PathBuf {
    golang::find_go("").unwrap()
}

/// Runs go in `dir` with the IDE's environment; its output (both streams) and success.
fn run_go(dir: &Path, args: &[&str]) -> (String, bool) {
    let mut c = std::process::Command::new(go());
    c.args(args).current_dir(dir).envs(golang::go_env(&go()));
    let o = c.output().unwrap();
    (
        format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        ),
        o.status.success(),
    )
}

fn line_of(text: &str, needle: &str) -> u32 {
    text.lines()
        .position(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("{needle}")) as u32
}

/// `text` with the cursor marked `|`: the text without it, and the position.
fn at(marked: &str) -> (String, CharPos) {
    let i = marked.find('|').expect("a | marks the cursor");
    let before = &marked[..i];
    let line = before.matches('\n').count() as u32;
    let col = before.rsplit('\n').next().unwrap().chars().count() as u32;
    (marked.replacen('|', "", 1), CharPos::new(line, col))
}

/// A running gopls, started the way the IDE starts it.
struct Server {
    client: LspClient,
    diagnostics: std::collections::HashMap<PathBuf, Vec<lt::Diagnostic>>,
}

impl Server {
    fn start(root: &Path) -> Server {
        let l = lang::by_id("go").unwrap();
        let s = l.server().unwrap();
        let (program, args) = s.command(&ToolPaths::default()).expect("gopls");
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let client =
            LspClient::start(&program, &args, root, s.settings(), Box::new(|| {})).unwrap();
        let mut me = Server {
            client,
            diagnostics: Default::default(),
        };
        let end = Instant::now() + Duration::from_secs(60);
        while !me.client.is_ready() {
            assert!(Instant::now() < end, "gopls did not become ready");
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
            assert!(Instant::now() < end, "no answer from gopls");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn open(&mut self, file: &Path, text: &str) {
        std::fs::write(file, text).unwrap();
        self.client.did_open(file, Go.lsp_language_id(file), text);
    }

    fn change(&mut self, file: &Path, text: &str) {
        std::fs::write(file, text).unwrap();
        self.client.did_change(file, text);
    }

    fn diagnostics_matching(&mut self, file: &Path, needle: &str) -> Vec<lt::Diagnostic> {
        let end = Instant::now() + Duration::from_secs(60);
        while Instant::now() < end {
            self.pump();
            if let Some(d) = self
                .diagnostics
                .iter()
                .find(|(p, _)| final_forge::lsp::same_path(p, file))
                .map(|(_, d)| d)
                .filter(|d| d.iter().any(|d| d.message.contains(needle)))
            {
                return d.clone();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.diagnostics
            .iter()
            .find(|(p, _)| final_forge::lsp::same_path(p, file))
            .map(|(_, d)| d.clone())
            .unwrap_or_default()
    }

    fn raw(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
        let id = self.client.request_raw(method, params);
        self.answer(id)
    }
}

fn uri(p: &Path) -> String {
    final_forge::lsp::path_to_uri(p).as_str().to_string()
}

const GEOMETRY: &str = "package main

import (
	\"fmt\"
	\"os\"
)

// Shape has an area.
type Shape interface {
	Area() float64
}

// Rect is a rectangle.
type Rect struct {
	W, H float64
	Name string
}

// Area returns the area of r.
func (r Rect) Area() float64 { return r.W * r.H }

// Scale returns r scaled by k.
func Scale(r Rect, k float64) Rect {
	return Rect{W: r.W * k, H: r.H * k, Name: r.Name}
}

func main() {
	r := Rect{W: 2, H: 3}
	big := Scale(r, 2)
	unused := 5
	var s Shape = big
	fmt.Println(s.Area(), undefinedName)
}
";

#[test]
#[ignore = "external: go, gopls and dlv"]
fn gopls_answers_what_an_editor_asks() {
    final_forge::register_languages();
    require(&["go", "gopls"]);
    let dir = scratch("lsp");
    std::fs::write(
        dir.join("go.mod"),
        format!(
            "module example.com/demo\n\ngo {}\n",
            golang::language_version()
        ),
    )
    .unwrap();
    let file = dir.join("main.go");
    let mut s = Server::start(&dir);
    let caps = s.client.capabilities().cloned().unwrap();
    s.open(&file, GEOMETRY);

    // Diagnostics: the undefined name, the unused variable and the unused import.
    let d = s.diagnostics_matching(&file, "undefinedName");
    let all: Vec<&str> = d.iter().map(|d| d.message.as_str()).collect();
    assert!(
        all.iter().any(|m| m.contains("undefined: undefinedName")),
        "{all:?}"
    );
    assert!(
        all.iter().any(|m| m.contains("declared and not used")),
        "{all:?}"
    );
    assert!(
        all.iter()
            .any(|m| m.contains("\"os\" imported and not used")),
        "{all:?}"
    );
    let undefined = d
        .iter()
        .find(|d| d.message.contains("undefinedName"))
        .unwrap();
    assert_eq!(
        undefined.range.start.line,
        line_of(GEOMETRY, "undefinedName")
    );

    // Hover, signature help.
    let scale_call = line_of(GEOMETRY, "big := Scale");
    let id = s.client.hover(&file, CharPos::new(scale_call, 10));
    let hover = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(
        hover.contains("func Scale(r Rect, k float64) Rect"),
        "{hover}"
    );
    let id = s.client.signature_help(&file, CharPos::new(scale_call, 16));
    let sig = s.answer(id);
    assert!(
        sig["signatures"][0]["label"]
            .as_str()
            .is_some_and(|l| l.starts_with("Scale(r Rect, k float64)")),
        "{sig}"
    );

    // Definition, type definition, implementation, references.
    let id = s
        .client
        .goto_definition(&file, CharPos::new(scale_call, 10));
    let def = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(
        def.contains(&format!("\"line\":{}", line_of(GEOMETRY, "func Scale"))),
        "{def}"
    );
    let use_s = line_of(GEOMETRY, "fmt.Println(s.Area()");
    let id = s
        .client
        .goto_type_definition(&file, CharPos::new(use_s, 14));
    let tdef = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(
        tdef.contains(&format!(
            "\"line\":{}",
            line_of(GEOMETRY, "type Shape interface")
        )),
        "{tdef}"
    );
    let id = s.client.goto_implementation(
        &file,
        CharPos::new(line_of(GEOMETRY, "type Shape interface") + 1, 2),
    );
    let imp = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(
        imp.contains(&format!(
            "\"line\":{}",
            line_of(GEOMETRY, "func (r Rect) Area")
        )),
        "{imp}"
    );
    let id = s
        .client
        .references(&file, CharPos::new(scale_call, 10), true);
    let refs = LspClient::parse::<req::References>(s.answer(id))
        .unwrap()
        .unwrap();
    assert_eq!(refs.len(), 2, "{refs:?}");

    // Rename: the declaration and its use.
    let id = s.client.prepare_rename(&file, CharPos::new(scale_call, 10));
    let prep = s.answer(id);
    assert!(!prep.is_null(), "prepareRename answers");
    let id = s
        .client
        .rename(&file, CharPos::new(scale_call, 10), "Resize");
    let edit = LspClient::parse::<req::Rename>(s.answer(id))
        .unwrap()
        .unwrap();
    let edits: usize = edit
        .changes
        .map(|c| c.values().map(Vec::len).sum())
        .unwrap_or(0)
        + match edit.document_changes {
            Some(lt::DocumentChanges::Edits(e)) => e.iter().map(|d| d.edits.len()).sum(),
            _ => 0,
        };
    assert!(
        edits >= 2,
        "rename edits (the declaration, the use, and the doc comment that names it): {edits}"
    );

    // Completion with auto-import: `strings.Spl` is not imported yet; the item adds the import.
    let (text, pos) = at("package main\n\nfunc main() {\n\t_ = strings.Spl|\n}\n");
    s.change(&file, &text);
    let id = s.client.completion(&file, pos, None);
    let items = match LspClient::parse::<req::Completion>(s.answer(id)).unwrap() {
        Some(lt::CompletionResponse::Array(a)) => a,
        Some(lt::CompletionResponse::List(l)) => l.items,
        None => Vec::new(),
    };
    let split = items
        .iter()
        .find(|i| i.label == "Split")
        .unwrap_or_else(|| {
            panic!(
                "{:?}",
                items.iter().take(20).map(|i| &i.label).collect::<Vec<_>>()
            )
        });
    let adds = split.additional_text_edits.clone().unwrap_or_default();
    assert!(
        adds.iter().any(|e| e.new_text.contains("\"strings\"")),
        "auto-import: {adds:?}"
    );
    // Members after a dot.
    let (text, pos) = at("package main\n\nimport \"fmt\"\n\nfunc main() {\n\tfmt.Prin|\n}\n");
    s.change(&file, &text);
    let id = s.client.completion(&file, pos, None);
    let items = match LspClient::parse::<req::Completion>(s.answer(id)).unwrap() {
        Some(lt::CompletionResponse::Array(a)) => a,
        Some(lt::CompletionResponse::List(l)) => l.items,
        None => Vec::new(),
    };
    assert!(
        items.iter().any(|i| i.label == "Println"),
        "{:?}",
        items.iter().map(|i| &i.label).collect::<Vec<_>>()
    );

    // Code actions: organize imports, fill struct, extract function and variable.
    s.change(&file, GEOMETRY);
    s.diagnostics_matching(&file, "undefinedName");
    let whole = CharRange::new(
        CharPos::new(0, 0),
        CharPos::new(line_of(GEOMETRY, "fmt.Println(s.Area()") + 1, 0),
    );
    let id = s.client.code_actions(&file, whole, Vec::new());
    let actions = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(
        actions.contains("source.organizeImports"),
        "organize imports among: {actions}"
    );
    let fill_line = line_of(GEOMETRY, "r := Rect{W: 2, H: 3}");
    let id = s.client.code_actions(
        &file,
        CharRange::new(CharPos::new(fill_line, 7), CharPos::new(fill_line, 7)),
        Vec::new(),
    );
    let fill = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(fill.contains("Fill Rect"), "fill struct: {fill}");
    let ext_line = line_of(GEOMETRY, "return Rect{W: r.W * k");
    let statement = GEOMETRY
        .lines()
        .nth(usize::try_from(ext_line).unwrap())
        .unwrap();
    let statement_end = u32::try_from(statement.chars().count()).unwrap();
    let kinds = |v: &serde_json::Value| -> Vec<String> {
        v.as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|a| a["kind"].as_str().map(str::to_string))
            .collect()
    };
    // A whole statement: extract function.
    let id = s.client.code_actions(
        &file,
        CharRange::new(
            CharPos::new(ext_line, 1),
            CharPos::new(ext_line, statement_end),
        ),
        Vec::new(),
    );
    let ext = kinds(&s.answer(id));
    eprintln!("code action kinds on a statement: {ext:?}");
    assert!(
        ext.iter().any(|k| k == "refactor.extract.function"),
        "extract function: {ext:?}"
    );
    // An expression: extract variable.
    let ext_col = u32::try_from(statement.find("r.W * k").unwrap()).unwrap();
    let id = s.client.code_actions(
        &file,
        CharRange::new(
            CharPos::new(ext_line, ext_col),
            CharPos::new(ext_line, ext_col + 7),
        ),
        Vec::new(),
    );
    let ext = kinds(&s.answer(id));
    eprintln!("code action kinds on an expression: {ext:?}");
    assert!(
        ext.iter().any(|k| k == "refactor.extract.variable"),
        "extract variable: {ext:?}"
    );

    // Document and workspace symbols, folding, inlay hints, semantic tokens, formatting.
    let id = s.client.document_symbols(&file);
    let syms = serde_json::to_string(&s.answer(id)).unwrap();
    for name in ["Rect", "Scale", "Shape", "main"] {
        assert!(
            syms.contains(&format!("\"name\":\"{name}\"")),
            "{name} in {syms}"
        );
    }
    let id = s.client.workspace_symbols("Scale");
    assert!(
        serde_json::to_string(&s.answer(id))
            .unwrap()
            .contains("Scale")
    );
    let id = s.client.folding_ranges(&file);
    assert!(s.answer(id).as_array().is_some_and(|a| !a.is_empty()));
    let id = s.client.inlay_hints(
        &file,
        CharRange::new(CharPos::new(0, 0), CharPos::new(40, 0)),
    );
    let hints = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(
        hints.contains("\"r:\"") || hints.contains("r:") || hints.contains("k:"),
        "parameter name hints: {hints}"
    );
    let id = s.client.semantic_tokens_full(&file);
    let tokens = LspClient::parse::<req::SemanticTokensFullRequest>(s.answer(id))
        .unwrap()
        .unwrap();
    let lt::SemanticTokensResult::Tokens(tokens) = tokens else {
        panic!("tokens")
    };
    let decoded = s.client.decode_semantic_tokens(&file, &tokens);
    let is = |name: &str| decoded.tokens.iter().any(|t| decoded.type_name(t) == name);
    assert!(
        is("function") && (is("struct") || is("type")),
        "{:?}",
        decoded.tokens.iter().take(10).collect::<Vec<_>>()
    );
    let messy = "package main\n\nfunc   main( ) {\nx:=1\n_ = x\n}\n";
    s.change(&file, messy);
    let id = s.client.formatting(&file, 4, false);
    let fmt = LspClient::parse::<req::Formatting>(s.answer(id))
        .unwrap()
        .unwrap_or_default();
    // gofmt's answer is a set of small edits: the tab indenting `x := 1` and the spaces around `:=`.
    assert!(
        fmt.iter().any(|e| e.new_text == "\t")
            && fmt.iter().any(|e| e.new_text == " ")
            && fmt.iter().any(|e| e.new_text.is_empty()),
        "gofmt: {fmt:?}"
    );
    s.change(&file, GEOMETRY);

    // Call hierarchy.
    let prep = s.raw("textDocument/prepareCallHierarchy", serde_json::json!({ "textDocument": { "uri": uri(&file) }, "position": { "line": line_of(GEOMETRY, "func Scale"), "character": 7 } }));
    assert!(
        serde_json::to_string(&prep).unwrap().contains("Scale"),
        "{prep}"
    );
    let incoming = s.raw(
        "callHierarchy/incomingCalls",
        serde_json::json!({ "item": prep[0] }),
    );
    assert!(
        serde_json::to_string(&incoming).unwrap().contains("main"),
        "main calls Scale: {incoming}"
    );

    // Code lens in a test file: Run test / Debug test (gopls "test" lens).
    let tfile = dir.join("geometry_test.go");
    let ttext = "package main\n\nimport \"testing\"\n\nfunc TestArea(t *testing.T) {\n\tif Rect{W: 2, H: 3}.Area() != 6 {\n\t\tt.Fatal(\"area\")\n\t}\n}\n";
    s.open(&tfile, ttext);
    s.diagnostics_matching(&tfile, "zzz");
    let lens = s.raw(
        "textDocument/codeLens",
        serde_json::json!({ "textDocument": { "uri": uri(&tfile) } }),
    );
    let lens = serde_json::to_string(&lens).unwrap();
    assert!(
        lens.contains("run test")
            || lens.contains("debug test")
            || lens.contains("gopls.run_tests"),
        "code lens: {lens}"
    );

    // The capabilities the IDE relies on are on offer.
    assert!(
        caps.call_hierarchy_provider.is_some()
            && caps.signature_help_provider.is_some()
            && caps.workspace_symbol_provider.is_some()
            && caps.rename_provider.is_some()
            && caps.semantic_tokens_provider.is_some()
            && caps.inlay_hint_provider.is_some()
            && caps.implementation_provider.is_some()
            && caps.type_definition_provider.is_some()
            && caps.code_lens_provider.is_some()
            && caps.document_formatting_provider.is_some()
    );
    eprintln!("gopls code action kinds: {:?}", caps.code_action_provider);
    eprintln!(
        "gopls willRename: {:?}",
        caps.workspace
            .as_ref()
            .and_then(|w| w.file_operations.as_ref())
            .map(|f| f.will_rename.is_some())
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// `replace` to a local module and a vendor folder do not break navigation.
#[test]
#[ignore = "external: go, gopls and dlv"]
fn replace_and_vendor_directives_keep_navigation_working() {
    final_forge::register_languages();
    require(&["go", "gopls"]);
    let root = scratch("vendor");
    let dep = root.join("dep");
    let app = root.join("app");
    std::fs::create_dir_all(&dep).unwrap();
    std::fs::create_dir_all(&app).unwrap();
    let v = golang::language_version();
    std::fs::write(
        dep.join("go.mod"),
        format!("module example.com/dep\n\ngo {v}\n"),
    )
    .unwrap();
    std::fs::write(
        dep.join("dep.go"),
        "package dep\n\n// Twice doubles n.\nfunc Twice(n int) int { return n * 2 }\n",
    )
    .unwrap();
    std::fs::write(app.join("go.mod"), format!("module example.com/app\n\ngo {v}\n\nrequire example.com/dep v0.0.0\n\nreplace example.com/dep => ../dep\n")).unwrap();
    let main = "package main\n\nimport (\n\t\"fmt\"\n\n\t\"example.com/dep\"\n)\n\nfunc main() {\n\tfmt.Println(dep.Twice(21))\n}\n";
    std::fs::write(app.join("main.go"), main).unwrap();
    let (out, ok) = run_go(&app, &["build", "./..."]);
    assert!(ok, "go build with replace: {out}");
    let mut s = Server::start(&app);
    s.open(&app.join("main.go"), main);
    let call = line_of(main, "dep.Twice");
    let id = s
        .client
        .goto_definition(&app.join("main.go"), CharPos::new(call, 18));
    let def = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(def.contains("dep.go"), "definition through replace: {def}");
    s.client.did_close(&app.join("main.go"));
    drop(s);
    // Now vendored: `go mod vendor` copies the replaced module; navigation lands in vendor/.
    let (out, ok) = run_go(&app, &["mod", "vendor"]);
    assert!(ok, "go mod vendor: {out}");
    assert!(
        app.join("vendor")
            .join("example.com")
            .join("dep")
            .join("dep.go")
            .is_file()
    );
    let mut s = Server::start(&app);
    s.open(&app.join("main.go"), main);
    let id = s
        .client
        .goto_definition(&app.join("main.go"), CharPos::new(call, 18));
    let def = serde_json::to_string(&s.answer(id)).unwrap();
    assert!(def.contains("dep.go"), "definition with vendor: {def}");
    let id = s.client.hover(&app.join("main.go"), CharPos::new(call, 18));
    assert!(
        serde_json::to_string(&s.answer(id))
            .unwrap()
            .contains("Twice")
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[ignore = "external: go, gopls and dlv"]
fn build_errors_are_read_from_the_compilers_real_output() {
    final_forge::register_languages();
    require(&["go"]);
    let dir = scratch("build");
    Go.create_from_template("go_console", &dir).unwrap();
    // A good project builds into bin/ through the language's own build.
    let (events, ok, exe) = build(&dir, "dev");
    assert!(ok, "{events:?}");
    let exe = exe.expect("the program");
    assert_eq!(
        exe,
        dir.join("bin").join(format!(
            "{}{}",
            golang::exe_name(&dir),
            std::env::consts::EXE_SUFFIX
        ))
    );
    let out = std::process::Command::new(&exe)
        .arg("-name")
        .arg("IDE")
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "Hello, IDE!");
    // A broken one: messages with file, line and column.
    std::fs::write(dir.join("greet.go"), "package main\n\nimport (\n\t\"fmt\"\n\t\"os\"\n)\n\nfunc Greet(name string) string {\n\tcount := 1\n\treturn fmt.Sprintf(\"Hello, %s!\", nme)\n}\n").unwrap();
    let (events, ok, exe) = build(&dir, "dev");
    assert!(!ok && exe.is_none(), "{events:?}");
    let msgs: Vec<_> = events
        .iter()
        .filter_map(|e| {
            if let BuildEvent::Message(m) = e {
                Some(m.clone())
            } else {
                None
            }
        })
        .collect();
    let undefined = msgs
        .iter()
        .find(|m| m.text.contains("undefined: nme"))
        .unwrap_or_else(|| panic!("{msgs:?}"));
    assert_eq!(
        (undefined.line, undefined.column, undefined.level.as_str()),
        (10, 35, "error")
    );
    assert!(
        undefined
            .file
            .as_ref()
            .is_some_and(|f| f.ends_with("greet.go"))
    );
    assert!(
        msgs.iter()
            .any(|m| m.text.contains("declared and not used")),
        "{msgs:?}"
    );
    assert!(
        msgs.iter()
            .any(|m| m.text.contains("\"os\" imported and not used")),
        "{msgs:?}"
    );
    // go vet's own lines.
    std::fs::write(dir.join("greet.go"), "package main\n\nimport \"fmt\"\n\nfunc Greet(name string) string {\n\tfmt.Printf(\"%d\\n\", name)\n\treturn \"x\"\n}\n").unwrap();
    let (text, ok) = run_go(&dir, &["vet", "./..."]);
    assert!(!ok);
    let vet = golang::parse_go_output(&dir, &text, "warning");
    assert!(
        vet.iter()
            .any(|m| m.line == 6 && m.text.contains("%d") && m.level == "warning"),
        "{text}\n{vet:?}"
    );
    // A panic's stderr.
    std::fs::write(dir.join("greet.go"), "package main\n\nfunc Greet(name string) string {\n\tvar xs []int\n\t_ = xs[5]\n\treturn name\n}\n").unwrap();
    let (events, ok, exe) = build(&dir, "dev");
    assert!(ok, "{events:?}");
    let out = std::process::Command::new(exe.unwrap()).output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    let all: Vec<_> = err
        .lines()
        .filter_map(|l| golang::parse_runtime_line(&dir, l))
        .collect();
    assert!(
        all.iter()
            .any(|m| m.is_error() && m.text.contains("index out of range")),
        "{err}"
    );
    assert!(
        all.iter().any(|m| m.level == "note"
            && m.file.as_ref().is_some_and(|f| f.ends_with("greet.go"))
            && m.line == 5),
        "{err}\n{all:?}"
    );
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

fn build(dir: &Path, profile: &str) -> (Vec<BuildEvent>, bool, Option<PathBuf>) {
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let e2 = events.clone();
    let job = Go
        .build(
            dir,
            profile,
            &go(),
            Box::new(move |ev| e2.lock().unwrap().push(ev)),
        )
        .expect("a build");
    let end = Instant::now() + Duration::from_secs(300);
    loop {
        let finished = events
            .lock()
            .unwrap()
            .iter()
            .find(|e| matches!(e, BuildEvent::Finished { .. }))
            .cloned();
        if let Some(BuildEvent::Finished {
            success,
            executable,
            ..
        }) = finished
        {
            let all = events.lock().unwrap().clone();
            drop(job);
            return (all, success, executable);
        }
        assert!(Instant::now() < end, "the build did not finish");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Runs the test explorer's commands for `items` (all when `None`) and feeds the parser.
fn run_tests(
    dir: &Path,
    items: Option<&[final_forge::testing::TestItem]>,
    known: &[final_forge::testing::TestItem],
) -> Vec<TestEvent> {
    let support = lang::by_id("go").unwrap().tests().unwrap();
    let mut events = Vec::new();
    for cmd in support.run_commands(dir, &go(), items) {
        let mut c = std::process::Command::new(&cmd.program);
        c.args(&cmd.args)
            .current_dir(&cmd.dir)
            .envs(golang::go_env(&go()));
        let o = c.output().unwrap();
        let mut parser = support.parser(dir, known);
        for line in String::from_utf8_lossy(&o.stdout)
            .lines()
            .chain(String::from_utf8_lossy(&o.stderr).lines())
        {
            events.extend(parser.line(line));
        }
        events.extend(parser.finish(o.status.code()));
    }
    events
}

fn results(events: &[TestEvent]) -> Vec<(String, TestStatus)> {
    events
        .iter()
        .filter_map(|e| match e {
            TestEvent::Finished(id, r) => Some((id.clone(), r.status)),
            TestEvent::Discovered(i, r) => Some((i.id.clone(), r.status)),
            _ => None,
        })
        .collect()
}

#[test]
#[ignore = "external: go, gopls and dlv"]
fn go_test_json_becomes_explorer_results() {
    final_forge::register_languages();
    require(&["go"]);
    let dir = scratch("tests");
    Go.create_from_template("go_tests", &dir).unwrap();
    let support = lang::by_id("go").unwrap().tests().unwrap();
    // The scan finds tests, benchmarks, the fuzz test and the example without building.
    let scanned = support.scan(&dir);
    let labels: Vec<&str> = scanned.iter().map(|i| i.label.as_str()).collect();
    for want in [
        "TestAdd",
        "TestDiv",
        "ExampleAdd",
        "BenchmarkFib",
        "FuzzAdd",
    ] {
        assert!(labels.contains(&want), "{want} in {labels:?}");
    }
    // `go test -list` agrees (the exact list).
    let list = support.list_command(&dir, &go()).unwrap();
    let mut c = std::process::Command::new(&list.program);
    c.args(&list.args)
        .current_dir(&list.dir)
        .envs(golang::go_env(&go()));
    let o = c.output().unwrap();
    let listed = support.parse_list(&dir, &String::from_utf8_lossy(&o.stdout), &scanned);
    assert_eq!(
        listed.len(),
        scanned.len(),
        "the scan and the list agree: {listed:?}"
    );

    // Everything passes; the subtests are discovered below their test; the benchmark is only listed.
    let events = run_tests(&dir, None, &scanned);
    let r = results(&events);
    let status = |id: &str| r.iter().find(|(i, _)| i.ends_with(id)).map(|(_, s)| *s);
    assert_eq!(status("::TestAdd"), Some(TestStatus::Passed), "{r:?}");
    assert_eq!(
        status("::TestAdd/positive"),
        Some(TestStatus::Passed),
        "{r:?}"
    );
    assert_eq!(status("::ExampleAdd"), Some(TestStatus::Passed));
    assert_eq!(
        status("::FuzzAdd"),
        Some(TestStatus::Passed),
        "the fuzz seed corpus runs as a test"
    );
    let sub = events
        .iter()
        .find_map(|e| {
            if let TestEvent::Discovered(i, _) = e {
                Some(i.clone())
            } else {
                None
            }
        })
        .expect("a subtest was discovered");
    assert_eq!(sub.groups.len(), 2, "{sub:?}");

    // One test, one subtest and the benchmark on their own.
    let pick: Vec<_> = scanned
        .iter()
        .filter(|i| i.label == "TestDiv")
        .cloned()
        .collect();
    let r = results(&run_tests(&dir, Some(&pick), &scanned));
    assert_eq!(r.len(), 1, "{r:?}");
    let bench: Vec<_> = scanned
        .iter()
        .filter(|i| i.label == "BenchmarkFib")
        .cloned()
        .collect();
    let r = results(&run_tests(&dir, Some(&bench), &scanned));
    assert!(
        r.iter()
            .any(|(i, s)| i.ends_with("::BenchmarkFib") && *s == TestStatus::Passed),
        "benchmark: {r:?}"
    );

    // A failing subtest: the message and the place (file:line) come from the output.
    let t = std::fs::read_to_string(dir.join("calc_test.go")).unwrap();
    std::fs::write(
        dir.join("calc_test.go"),
        t.replace("{\"positive\", 2, 3, 5}", "{\"positive\", 2, 3, 6}"),
    )
    .unwrap();
    let events = run_tests(&dir, None, &scanned);
    let failed = events.iter().find_map(|e| match e {
        TestEvent::Discovered(i, r) if i.label == "positive" => Some(r.clone()),
        _ => None,
    });
    let failed = failed.expect("the failing subtest");
    assert_eq!(failed.status, TestStatus::Failed);
    assert!(
        failed.message.contains("Add(2, 3) = 5, want 6"),
        "{failed:?}"
    );
    let (file, line) = failed.location.clone().expect("a place");
    assert!(
        file.ends_with("calc_test.go") && line > 0,
        "{file:?}:{line}"
    );
    assert_eq!(
        results(&events)
            .iter()
            .find(|(i, _)| i.ends_with("::TestAdd"))
            .map(|(_, s)| *s),
        Some(TestStatus::Failed)
    );

    // A package that does not compile fails its tests with the compiler's first message.
    std::fs::write(
        dir.join("calc.go"),
        "package proj\n\nfunc Add(a, b int) int { return a + c }\n",
    )
    .unwrap();
    let events = run_tests(&dir, None, &scanned);
    let r = results(&events);
    assert!(
        r.iter()
            .filter(|(i, _)| i.ends_with("::TestAdd") || i.ends_with("::TestDiv"))
            .all(|(_, s)| *s == TestStatus::Failed),
        "{r:?}"
    );
    let msg = events
        .iter()
        .find_map(|e| {
            if let TestEvent::Finished(_, r) = e {
                Some(r.message.clone())
            } else {
                None
            }
        })
        .unwrap();
    assert!(msg.contains("undefined: c"), "{msg}");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
#[ignore = "external: go, gopls and dlv"]
fn the_coverage_profile_of_a_real_run_is_read() {
    final_forge::register_languages();
    require(&["go"]);
    let dir = scratch("cover");
    Go.create_from_template("go_tests", &dir).unwrap();
    let stop = final_forge::profile::sampler::StopFlag::default();
    let cov = final_forge::coverage::go::local(&dir, &go(), &stop, &|_| {}).unwrap();
    let calc = cov.file(&dir.join("calc.go")).expect("calc.go covered");
    assert!(calc.covered() > 0 && calc.percent() > 50.0, "{calc:?}");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

// ---- Delve ---------------------------------------------------------------------------

const PROGRAM: &str = "package main

import (
	\"fmt\"
	\"sync\"
)

func work(id int, wg *sync.WaitGroup, out chan<- int) {
	defer wg.Done()
	sq := id * id
	out <- sq
}

func main() {
	count := 3
	total := 0
	var wg sync.WaitGroup
	out := make(chan int, count)
	for i := 1; i <= count; i++ {
		wg.Add(1)
		go work(i, &wg, out)
	}
	wg.Wait()
	close(out)
	for v := range out {
		total += v
	}
	fmt.Printf(\"%d items, %d total\\n\", count, total)
	var xs []int
	idx := total
	fmt.Println(xs[idx])
}
";

fn with<R>(
    app: &mut App,
    ide: Handle<Ide>,
    f: impl FnOnce(&mut DebugFeature, &mut Ide, &mut App) -> R,
) -> R {
    features::with_feature::<DebugFeature, _>(app, ide.id(), f)
        .expect("the debug feature is installed")
}

fn exec(app: &mut App, ide: Handle<Ide>, id: &'static str) {
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.execute(app, IdeCommand::Ext(ExtCommand(id)))
    });
}

fn feature(app: &App, ide: Handle<Ide>) -> &DebugFeature {
    app[ide].feature::<DebugFeature>().unwrap()
}

fn wait_for(
    app: &mut App,
    ide: Handle<Ide>,
    secs: u64,
    what: &str,
    cond: impl Fn(&DebugFeature, &App) -> bool,
) {
    let t = Instant::now();
    loop {
        app.pump(2);
        with(app, ide, |f, ide, app| f.poll(ide, app));
        if cond(feature(app, ide), app) {
            return;
        }
        if t.elapsed() > Duration::from_secs(secs) {
            let f = feature(app, ide);
            panic!(
                "timed out waiting for {what}; phase {:?}; status {:?}; frames {:?}; console {:?}",
                f.phase,
                app[ide].last_message,
                f.frames.iter().take(3).collect::<Vec<_>>(),
                f.console_lines(app)
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn local(f: &DebugFeature, app: &App, name: &str) -> Option<String> {
    f.locals_rows(app)
        .into_iter()
        .filter(|(d, _)| *d == 0)
        .map(|(_, t)| t)
        .find(|t| t.starts_with(&format!("{name} = ")))
}

#[test]
#[ignore = "external: go, gopls and dlv"]
fn delve_stops_at_breakpoints_with_locals_goroutines_and_panics() {
    final_forge::register_languages();
    require(&["go", "dlv"]);
    let dir = scratch("dlv");
    std::fs::write(
        dir.join("go.mod"),
        format!(
            "module example.com/dbg\n\ngo {}\n",
            golang::language_version()
        ),
    )
    .unwrap();
    let src = dir.join("main.go");
    std::fs::write(&src, PROGRAM).unwrap();
    // The IDE's debug build: no optimization, no inlining.
    let (events, ok, exe) = {
        let support = lang::by_id("go").unwrap().debug().unwrap();
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let e2 = events.clone();
        let job = support
            .debug_build(&dir, &go(), Box::new(move |ev| e2.lock().unwrap().push(ev)))
            .ok()
            .expect("a debug build");
        let end = Instant::now() + Duration::from_secs(300);
        loop {
            let fin = events.lock().unwrap().iter().find_map(|e| {
                if let BuildEvent::Finished {
                    success,
                    executable,
                    ..
                } = e
                {
                    Some((*success, executable.clone()))
                } else {
                    None
                }
            });
            if let Some((ok, exe)) = fin {
                drop(job);
                break (events.lock().unwrap().clone(), ok, exe);
            }
            assert!(Instant::now() < end, "the debug build did not finish");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    assert!(ok, "{events:?}");
    let exe = exe.expect("the debug program");
    assert!(exe.to_string_lossy().contains("debug"), "{exe:?}");

    let language = lang::by_id("go").unwrap();
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.set_feature_setting(app, dbg::SET_ADAPTER, AdapterKind::DelveDap.id())
    });
    let _ = app.with_taken_as::<Ide, _>(ide, |app, i| i.open_project_dir(app, &dir));
    let stop_line = PROGRAM
        .lines()
        .position(|l| l.contains("fmt.Printf(\"%d items"))
        .unwrap();
    let sq_line = PROGRAM
        .lines()
        .position(|l| l.contains("out <- sq"))
        .unwrap();
    assert!(
        app.with_taken_as::<Ide, _>(ide, |app, i| i.open_file(
            app,
            &src,
            Some(TextPos::new(stop_line, 2))
        ))
        .unwrap()
    );

    // A conditional breakpoint inside the goroutine (only id == 3), and a plain one after the loop.
    with(&mut app, ide, |f, ide, app| {
        f.toggle_breakpoint(ide, app, &src, sq_line)
    });
    let bp_id = with(&mut app, ide, |f, _, _| {
        f.state.breakpoints.at(&src, sq_line).map(|b| b.id)
    })
    .expect("a breakpoint");
    with(&mut app, ide, |f, ide, app| {
        f.set_breakpoint_properties(ide, app, bp_id, true, ("id == 3", "", ""))
    });
    with(&mut app, ide, |f, ide, app| {
        f.toggle_breakpoint(ide, app, &src, stop_line)
    });
    with(&mut app, ide, |f, ide, app| {
        f.launch_program(ide, app, &exe, &dir, language, None)
    });
    wait_for(
        &mut app,
        ide,
        120,
        "the conditional stop in the goroutine",
        |f, app| {
            f.phase == Phase::Paused
                && f.frames.first().is_some_and(|fr| fr.line == sq_line + 1)
                && local(f, app, "id").is_some()
        },
    );
    assert_eq!(
        feature(&app, ide).session.as_ref().unwrap().kind(),
        AdapterKind::DelveDap
    );
    let locals: Vec<String> = feature(&app, ide)
        .locals_rows(&app)
        .into_iter()
        .filter(|(d, _)| *d == 0)
        .map(|(_, t)| t)
        .collect();
    eprintln!("locals in the goroutine: {locals:?}");
    assert!(
        local(feature(&app, ide), &app, "id").is_some_and(|r| r.starts_with("id = 3")),
        "the condition id == 3: {locals:?}"
    );
    // Goroutines are the Threads pane's rows.
    let threads = &feature(&app, ide).threads;
    eprintln!(
        "threads: {:?}",
        threads.iter().map(|t| t.name.clone()).collect::<Vec<_>>()
    );
    assert!(
        !threads.is_empty()
            && threads
                .iter()
                .any(|t| t.name.to_lowercase().contains("goroutine")
                    || t.name.contains("main")
                    || t.name.contains("work")),
        "{:?}",
        threads.iter().map(|t| &t.name).collect::<Vec<_>>()
    );

    // Continue to the second breakpoint: count and total.
    exec(&mut app, ide, dbg::CONTINUE);
    wait_for(&mut app, ide, 60, "the stop after the loop", |f, app| {
        f.phase == Phase::Paused
            && f.frames.first().is_some_and(|fr| fr.line == stop_line + 1)
            && local(f, app, "total").is_some()
    });
    let count = local(feature(&app, ide), &app, "count");
    let total = local(feature(&app, ide), &app, "total");
    assert!(
        count.is_some_and(|r| r.starts_with("count = 3")),
        "{:?}",
        feature(&app, ide).locals_rows(&app)
    );
    assert!(
        total.is_some_and(|r| r.starts_with("total = 14")),
        "1+4+9: {:?}",
        feature(&app, ide).locals_rows(&app)
    );

    // Break on panic: the index out of range stops in the runtime's panic, with main.main below it.
    exec(&mut app, ide, dbg::CONTINUE);
    wait_for(&mut app, ide, 60, "the panic stop", |f, _| {
        f.phase == Phase::Paused && f.frames.iter().any(|fr| fr.name.contains("main.main"))
    });
    eprintln!(
        "panic stop: {} / {:?}",
        feature(&app, ide).stop_reason,
        feature(&app, ide)
            .frames
            .iter()
            .take(4)
            .map(|f| f.name.clone())
            .collect::<Vec<_>>()
    );
    with(&mut app, ide, |f, ide, app| f.stop(ide, app));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}
