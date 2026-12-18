//! Go in the IDE (the language itself: `crate::lang::go`):
//!
//! * Tools > Options > Go: GOROOT, GOPATH, GOFLAGS, GOPROXY, GOPRIVATE,
//!   GOTOOLCHAIN, CGO and its C compiler, build tags, linker flags, the
//!   program's output folder, extra `go build` and `go test` arguments,
//!   and gopls' options.  They apply to every go command the IDE starts
//!   and to gopls ([`crate::lang::go::settings`]);
//! * Tools > Go: Mod Tidy / Download / Vendor / Verify, Vet Packages,
//!   Generate, Organize Imports (`gopls imports -w`), Environment
//!   (`go env`), Install or Update Tools (gopls, dlv, goimports,
//!   staticcheck with `go install`) and Profile (a pprof file in the
//!   browser);
//! * F9 / Ctrl+F9 on a `.go` file outside a Go module run it with `go
//!   run`;
//! * the active run configuration's "features" box holds Go build tags.
//!
//! Compile, Run, Debug and the Test Explorer need nothing here: they are
//! the language's ([`crate::lang::go::Go`]).

use std::path::{Path, PathBuf};

use super::*;
use crate::designer::build::BuildStep;
use crate::lang::go as golang;
use crate::lang::go::GoSettings;
use ccl::stdctrls::CheckBox;

pub const MOD_TIDY: &str = "Go.ModTidy";
pub const MOD_DOWNLOAD: &str = "Go.ModDownload";
pub const MOD_VENDOR: &str = "Go.ModVendor";
pub const MOD_VERIFY: &str = "Go.ModVerify";
pub const VET: &str = "Go.Vet";
pub const GENERATE: &str = "Go.Generate";
pub const ORGANIZE: &str = "Go.OrganizeImports";
pub const ENV: &str = "Go.Env";
pub const TOOLS: &str = "Go.InstallTools";
pub const PPROF: &str = "Go.Profile";

const M: &str = "&Tools/&Go";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(MOD_TIDY, "Go: Mod &Tidy (go mod tidy)")
        .menu(M)
        .group(1),
    CommandSpec::new(MOD_DOWNLOAD, "Go: Mod &Download (go mod download)")
        .menu(M)
        .group(1),
    CommandSpec::new(MOD_VENDOR, "Go: Mod &Vendor (go mod vendor)")
        .menu(M)
        .group(1),
    CommandSpec::new(MOD_VERIFY, "Go: Mod Verif&y (go mod verify)")
        .menu(M)
        .group(1),
    CommandSpec::new(VET, "Go: Vet Pac&kages (go vet ./...)")
        .menu(M)
        .group(2),
    CommandSpec::new(GENERATE, "Go: &Generate (go generate ./...)")
        .menu(M)
        .group(2),
    CommandSpec::new(ORGANIZE, "Go: &Organize Imports (gopls)")
        .menu(M)
        .group(3),
    CommandSpec::new(ENV, "Go: &Environment (go env)")
        .menu(M)
        .group(4),
    CommandSpec::new(
        TOOLS,
        "Go: In&stall or Update Tools (gopls, dlv, goimports, staticcheck)",
    )
    .menu(M)
    .group(4),
    CommandSpec::new(PPROF, "Go: &Profile (open a pprof file)")
        .menu(M)
        .group(5),
];

/// The tools `go install` makes for Go development.
pub const TOOL_PACKAGES: &[&str] = &[
    "golang.org/x/tools/gopls@latest",
    "github.com/go-delve/delve/cmd/dlv@latest",
    "golang.org/x/tools/cmd/goimports@latest",
    "honnef.co/go/tools/cmd/staticcheck@latest",
];

// ---- settings ---------------------------------------------------------------------

/// A setting's key and the field it sets.
pub type SettingKey = (&'static str, fn(&mut GoSettings) -> &mut String);

pub const KEYS: &[SettingKey] = &[
    ("go.goroot", |s| &mut s.goroot),
    ("go.gopath", |s| &mut s.gopath),
    ("go.goflags", |s| &mut s.goflags),
    ("go.goproxy", |s| &mut s.goproxy),
    ("go.goprivate", |s| &mut s.goprivate),
    ("go.gotoolchain", |s| &mut s.gotoolchain),
    ("go.cgo", |s| &mut s.cgo_enabled),
    ("go.cc", |s| &mut s.cc),
    ("go.tags", |s| &mut s.tags),
    ("go.ldflags", |s| &mut s.ldflags),
    ("go.outdir", |s| &mut s.out_dir),
    ("go.buildargs", |s| &mut s.build_args),
    ("go.testargs", |s| &mut s.test_args),
];
const SET_STATICCHECK: &str = "go.staticcheck";
const SET_GOFUMPT: &str = "go.gofumpt";
const SET_UNIMPORTED: &str = "go.complete_unimported";

/// The Go settings in the IDE's feature settings.
pub fn settings_of(values: &FeatureSettings) -> GoSettings {
    let mut s = GoSettings::default();
    for (key, field) in KEYS {
        *field(&mut s) = values.get(key).unwrap_or("").to_string();
    }
    s.staticcheck = values.get_bool(SET_STATICCHECK, false);
    s.gofumpt = values.get_bool(SET_GOFUMPT, false);
    s.complete_unimported = Some(values.get_bool(SET_UNIMPORTED, true));
    s
}

const CGO: [(&str, &str); 3] = [
    ("", "Automatic (Go decides; on when a C compiler is found)"),
    ("0", "Off (CGO_ENABLED=0: pure Go builds)"),
    ("1", "On (CGO_ENABLED=1)"),
];

#[derive(Default)]
pub struct GoOptions {
    edits: Vec<(&'static str, Handle<Edit>)>,
    cgo: Option<Handle<ComboBox>>,
    staticcheck: Option<Handle<CheckBox>>,
    gofumpt: Option<Handle<CheckBox>>,
    unimported: Option<Handle<CheckBox>>,
}

impl OptionsPage for GoOptions {
    fn caption(&self) -> &str {
        "Go"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        let get = |k: &str| values.get(k).unwrap_or("").to_string();
        page.text(app, "These apply to every go command the IDE starts (build, run, test, vet, debug builds) and to gopls. An empty box leaves Go's own default or your environment. The paths of go, gopls and Delve are on the Languages and Debugger pages.");
        page.group(app, "Environment");
        let rows: [(&'static str, &str, &str); 6] = [
            ("go.goroot", "&GOROOT:", "Automatic (where go is)"),
            ("go.gopath", "GO&PATH:", "Automatic (~/go)"),
            ("go.goflags", "GOFLA&GS:", "for example -mod=mod"),
            (
                "go.goproxy",
                "GOPRO&XY:",
                "Automatic (https://proxy.golang.org,direct)",
            ),
            (
                "go.goprivate",
                "GOPRI&VATE:",
                "module paths that skip the proxy, for example example.com/*",
            ),
            (
                "go.gotoolchain",
                "GOTOOL&CHAIN:",
                "Automatic (auto: downloads the toolchain go.mod asks for)",
            ),
        ];
        for (key, label, hint) in rows {
            let e = page.edit(app, label, &get(key), Width::Fill);
            app[e].set_text_hint(hint);
            self.edits.push((key, e));
        }
        page.group(app, "cgo");
        let at = CGO
            .iter()
            .position(|(v, _)| *v == get("go.cgo"))
            .unwrap_or(0) as i32;
        self.cgo = Some(page.combo(
            app,
            "&CGO_ENABLED:",
            CGO.iter().map(|(_, l)| l.to_string()).collect(),
            at,
            Width::Fixed(420),
        ));
        let e = page.edit(app, "C co&mpiler (CC):", &get("go.cc"), Width::Fill);
        self.edits.push(("go.cc", e));
        page.note(app, "cgo needs a C compiler: gcc or clang on Linux and macOS; on Windows MinGW-w64 (winget install BrechtSanders.WinLibs.POSIX.UCRT, or MSYS2's mingw-w64-ucrt-x86_64-gcc) or Zig (CC=zig cc). Forms made with the CCL Go bindings need it.");
        page.group(app, "Build");
        for (key, label, hint) in [
            (
                "go.tags",
                "Build &tags:",
                "comma separated, for example integration,sqlite (a run configuration's Features box adds more)",
            ),
            (
                "go.ldflags",
                "&Linker flags:",
                "added to -ldflags (release builds also get -s -w), for example -X main.version=1.0",
            ),
            (
                "go.outdir",
                "&Output folder:",
                "bin (relative to the project)",
            ),
            (
                "go.buildargs",
                "Extra go &build arguments:",
                "for example -race -trimpath",
            ),
            (
                "go.testargs",
                "Extra go t&est arguments:",
                "for example -race -timeout 30s",
            ),
        ] {
            let e = page.edit(app, label, &get(key), Width::Fill);
            app[e].set_text_hint(hint);
            self.edits.push((key, e));
        }
        page.group(app, "gopls");
        self.unimported = Some(page.check(
            app,
            "Complete unimported &packages (adds the import)",
            values.get_bool(SET_UNIMPORTED, true),
        ));
        self.staticcheck = Some(page.check(
            app,
            "Run &staticcheck analyses",
            values.get_bool(SET_STATICCHECK, false),
        ));
        self.gofumpt = Some(page.check(
            app,
            "Format with go&fumpt",
            values.get_bool(SET_GOFUMPT, false),
        ));
        page.note(app, "Changes restart gopls. Go > Install or Update Tools (Tools menu) installs gopls, dlv, goimports and staticcheck.");
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        for (key, e) in &self.edits {
            values.set(key, app[*e].text().trim());
        }
        if let Some(c) = self.cgo {
            let i = app[c].item_index().max(0) as usize;
            values.set("go.cgo", CGO.get(i).map_or("", |(v, _)| *v));
        }
        for (key, c, default) in [
            (SET_STATICCHECK, self.staticcheck, false),
            (SET_GOFUMPT, self.gofumpt, false),
            (SET_UNIMPORTED, self.unimported, true),
        ] {
            if let Some(c) = c {
                let on = app[c].checked();
                values.set(
                    key,
                    if on == default {
                        ""
                    } else if on {
                        "true"
                    } else {
                        "false"
                    },
                );
            }
        }
        golang::set_settings(settings_of(values));
    }
}

// ---- the feature -------------------------------------------------------------------

#[derive(Default)]
pub struct GoFeature {
    /// Tools are being installed: gopls restarts when that build ends.
    installing: bool,
    /// The run configuration's tags last pushed to the language.
    tags_seen: String,
}

impl GoFeature {
    fn sync(&mut self, ide: &Ide) -> bool {
        let new = settings_of(&ide.settings.features);
        let changed = golang::settings()
            != GoSettings {
                run_tags: golang::settings().run_tags,
                ..new.clone()
            };
        golang::set_settings(GoSettings {
            run_tags: golang::settings().run_tags,
            ..new
        });
        changed
    }

    /// The module (or workspace) folder to act on: the open project when
    /// it is a Go one, else the one above the active file.
    fn project(ide: &Ide, app: &App) -> Option<PathBuf> {
        let open = ide
            .project_root
            .clone()
            .filter(|r| crate::lang::of_project(r).is_some_and(|l| l.id() == "go"));
        open.or_else(|| {
            ide.active_path(app)
                .and_then(|p| crate::lang::find_project(&p))
                .filter(|(_, l)| l.id() == "go")
                .map(|(d, _)| d)
        })
    }

    fn go(ide: &Ide) -> PathBuf {
        super::runcfg::resolve_tool(ide, "go")
    }

    fn run_go(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        what: &str,
        args: &[&str],
        level: &'static str,
    ) {
        let Some(root) = Self::project(ide, app) else {
            ide.set_status(app, "Open a Go module (a folder with go.mod) first.");
            return;
        };
        let go = Self::go(ide);
        if golang::find_go(&ide.settings.tool_paths("go").toolchain).is_none() {
            ide.set_status(
                app,
                crate::lang::Toolchain::install_hint(&golang::GoToolchain),
            );
            return;
        }
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let step = golang::go_step(&go, &args, &root, level);
        ide.run_steps_in_messages(
            app,
            &root,
            what,
            &crate::workflow::command_line("go", &args),
            vec![step],
        );
    }

    fn organize(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(file) = ide.active_path(app).filter(|p| golang::is_go_source(p)) else {
            ide.set_status(app, "Open a Go file to organize its imports.");
            return;
        };
        let Some(gopls) = golang::find_tool("gopls", &ide.settings.tool_paths("go").server) else {
            ide.set_status(
                app,
                "gopls was not found: Tools > Go > Install or Update Tools installs it.",
            );
            return;
        };
        let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
        let args = vec![
            "imports".to_string(),
            "-w".into(),
            file.to_string_lossy().to_string(),
        ];
        let step = BuildStep::Run {
            program: gopls,
            args: args.clone(),
            dir: dir.clone(),
            env: golang::go_env(&Self::go(ide)),
            read: Box::new(|_, l| crate::designer::build::LineKind::Status(l.to_string())),
            on_line: None,
        };
        ide.run_steps_in_messages(
            app,
            &dir,
            "Organize Imports",
            &crate::workflow::command_line("gopls", &args),
            vec![step],
        );
    }

    fn install_tools(&mut self, ide: &mut Ide, app: &mut App) {
        let go = Self::go(ide);
        if golang::find_go(&ide.settings.tool_paths("go").toolchain).is_none() {
            ide.set_status(
                app,
                crate::lang::Toolchain::install_hint(&golang::GoToolchain),
            );
            return;
        }
        let dir = crate::lang::home_dir().unwrap_or_else(std::env::temp_dir);
        let steps: Vec<BuildStep> = TOOL_PACKAGES
            .iter()
            .map(|p| golang::go_step(&go, &["install".to_string(), p.to_string()], &dir, "error"))
            .collect();
        if ide.run_steps_in_messages(
            app,
            &dir,
            "Install Go tools",
            "go install gopls, dlv, goimports, staticcheck",
            steps,
        ) {
            self.installing = true;
        }
    }

    fn profile(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(file) = ide.active_path(app).filter(|p| {
            p.extension()
                .is_some_and(|e| e == "pprof" || e == "prof" || e == "pb" || e == "gz")
        }) else {
            ide.set_status(app, "Open a pprof profile (.pprof, .prof or .pb.gz) in the editor tab first; go test -cpuprofile cpu.pprof makes one.");
            return;
        };
        let go = Self::go(ide);
        let mut cmd = std::process::Command::new(&go);
        cmd.args(["tool", "pprof", "-http=localhost:0"])
            .arg(&file)
            .envs(golang::go_env(&go))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        crate::workflow::hide_console(&mut cmd);
        match cmd.spawn() {
            Ok(mut child) => {
                // Reaped when the user stops the server (no zombie left on Unix).
                std::thread::spawn(move || child.wait());
                ide.set_status(
                    app,
                    format!("go tool pprof serves {} in the browser.", file.display()),
                );
            }
            Err(e) => ide.set_status(app, format!("Could not start go tool pprof: {e}")),
        }
    }

    /// F9 / Ctrl+F9 on a `.go` file with no module around it: `go run file.go`.
    fn run_file(&mut self, ide: &mut Ide, app: &mut App) -> bool {
        let Some(file) = ide.active_path(app).filter(|p| golang::is_go_source(p)) else {
            return false;
        };
        if crate::lang::find_project(&file).is_some_and(|(_, l)| l.id() == "go")
            || ide
                .project_root
                .as_deref()
                .and_then(crate::lang::of_project)
                .is_some()
        {
            return false;
        }
        let go = Self::go(ide);
        let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
        let args = vec![
            "run".to_string(),
            file.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
        ];
        let step = golang::go_step(&go, &args, &dir, "error");
        ide.run_steps_in_messages(
            app,
            &dir,
            "go run",
            &crate::workflow::command_line("go", &args),
            vec![step],
        );
        true
    }
}

impl IdeFeature for GoFeature {
    fn id(&self) -> &'static str {
        "go"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::new(GoOptions::default())]
    }

    fn setup(&mut self, ide: &mut Ide, _app: &mut App) {
        self.sync(ide);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            MOD_TIDY => self.run_go(ide, app, "go mod tidy", &["mod", "tidy"], "error"),
            MOD_DOWNLOAD => self.run_go(ide, app, "go mod download", &["mod", "download"], "error"),
            MOD_VENDOR => self.run_go(ide, app, "go mod vendor", &["mod", "vendor"], "error"),
            MOD_VERIFY => self.run_go(ide, app, "go mod verify", &["mod", "verify"], "error"),
            VET => self.run_go(ide, app, "go vet", &["vet", "./..."], "warning"),
            GENERATE => self.run_go(ide, app, "go generate", &["generate", "./..."], "error"),
            ENV => self.run_go(ide, app, "go env", &["env"], "error"),
            ORGANIZE => self.organize(ide, app),
            TOOLS => self.install_tools(ide, app),
            PPROF => self.profile(ide, app),
            _ => {}
        }
    }

    fn claim_command(&mut self, ide: &mut Ide, app: &mut App, cmd: IdeCommand) -> bool {
        match cmd {
            IdeCommand::RunApp | IdeCommand::Compile => self.run_file(ide, app),
            _ => false,
        }
    }

    fn idle(&mut self, ide: &mut Ide, _app: &mut App) {
        // A run configuration's "Features" box holds build tags for Go.
        let tags = ide
            .active_run_config()
            .map(|c| c.features.clone())
            .unwrap_or_default();
        if tags != self.tags_seen {
            let mut s = golang::settings();
            s.run_tags = tags.clone();
            golang::set_settings(s);
            self.tags_seen = tags;
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::SettingsChanged | IdeEvent::SettingsFileAttached => {
                if self.sync(ide)
                    && ide
                        .project_root
                        .as_deref()
                        .and_then(crate::lang::of_project)
                        .is_some_and(|l| l.id() == "go")
                {
                    ide.execute(app, IdeCommand::RestartLanguageServer);
                }
            }
            IdeEvent::BuildFinished { success }
                if std::mem::take(&mut self.installing) && *success =>
            {
                ide.execute(app, IdeCommand::RestartLanguageServer);
                ide.set_status(app, "Go tools installed: gopls restarts.");
            }
            _ => {}
        }
    }
}
