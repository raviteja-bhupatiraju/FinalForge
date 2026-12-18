//! What a C/C++ project needs before CMake (or Make, Meson) runs, found first and reported in
//! plain words when it is missing, instead of CMake's own errors:
//!
//! * **detection** ([`detect`]): cmake, ninja, make (`mingw32-make`), meson, msbuild; on Windows
//!   Visual Studio (`vswhere`, then `VC\Auxiliary\Build\vcvars64.bat`), MinGW-w64 / WinLibs /
//!   MSYS2 / scoop g++, LLVM clang++; elsewhere `c++`, `clang++`, `g++`;
//! * **the generator** ([`choose`]): the project's own choice wins; on Windows the Visual Studio
//!   generator when VS or its Build Tools are there (multi-config), else Ninja with a compiler
//!   (MSVC inside the `vcvars64` environment), else MinGW Makefiles (the compiler named
//!   explicitly), else NMake Makefiles in `vcvars64`; on Linux and macOS Ninja, else Unix
//!   Makefiles;
//! * **what is missing** ([`Missing`]): the IDE shows it ("C++ toolchain not found") with the
//!   installs, and does not run CMake.
//!
//! The logic takes a [`Probe`] (the machine as data), so it is tested with fake folders.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The machine, as far as detection looks at it.
pub struct Probe<'a> {
    pub windows: bool,
    pub macos: bool,
    /// A program by name on the `PATH` or in its usual install folders.
    pub which: &'a dyn Fn(&str) -> Option<PathBuf>,
    pub exists: &'a dyn Fn(&Path) -> bool,
    /// `vswhere`'s answer: the installation path and its version (`17.9.34622.214`).
    pub vswhere: Option<(PathBuf, String)>,
    /// What `cmake --help` lists as generators.
    pub cmake_help: String,
    /// Folders that may hold a MinGW-w64 `g++` and `mingw32-make` (Windows).
    pub mingw_dirs: Vec<PathBuf>,
    /// Folders that may hold LLVM's `clang++` (Windows).
    pub llvm_dirs: Vec<PathBuf>,
}

/// A Visual Studio (or Build Tools) installation with the C++ tools.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vs {
    pub install: PathBuf,
    pub major: u32,
    /// `vcvars64.bat`, which puts `cl`, `link`, `nmake` and the headers in the environment.
    pub vcvars: PathBuf,
    /// The CMake generator for it (`Visual Studio 17 2022`), when this CMake has one.
    pub generator: Option<String>,
}

/// A MinGW-w64 toolchain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MinGw {
    pub bin: PathBuf,
    pub gcc: PathBuf,
    pub gxx: PathBuf,
    pub make: PathBuf,
}

/// What was found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Detected {
    pub cmake: Option<PathBuf>,
    pub ninja: Option<PathBuf>,
    pub meson: Option<PathBuf>,
    pub msbuild: Option<PathBuf>,
    /// `make` (Linux, macOS, MSYS2) or `mingw32-make`.
    pub make: Option<PathBuf>,
    pub vs: Option<Vs>,
    pub mingw: Option<MinGw>,
    /// LLVM's `clang++` and `clang`.
    pub clang: Option<(PathBuf, PathBuf)>,
    /// `c++`/`g++`/`clang++` on Linux and macOS.
    pub unix_cxx: Option<PathBuf>,
    pub unix_cc: Option<PathBuf>,
}

/// The generator for Visual Studio major version `major` out of `cmake --help`'s list.
pub fn vs_generator_for(major: u32, help: &str) -> Option<String> {
    let prefix = format!("Visual Studio {major} ");
    for line in help.lines() {
        let t = line.trim_start().trim_start_matches('*').trim_start();
        if let Some(rest) = t.strip_prefix(&prefix) {
            let year: String = rest.chars().take_while(char::is_ascii_digit).collect();
            if year.len() == 4 {
                return Some(format!("{prefix}{year}"));
            }
        }
    }
    None
}

/// Visual Studio's major version from `installationVersion`.
pub fn vs_major(version: &str) -> Option<u32> {
    version.trim().split('.').next()?.parse().ok()
}

/// Finds everything (see [`Detected`]).
pub fn detect(p: &Probe) -> Detected {
    let mut d = Detected {
        cmake: (p.which)("cmake"),
        ninja: (p.which)("ninja"),
        meson: (p.which)("meson"),
        msbuild: (p.which)("msbuild"),
        ..Default::default()
    };
    if p.windows {
        if let Some((install, version)) = &p.vswhere {
            let vcvars = install
                .join("VC")
                .join("Auxiliary")
                .join("Build")
                .join("vcvars64.bat");
            if (p.exists)(&vcvars) {
                let major = vs_major(version).unwrap_or(0);
                d.vs = Some(Vs {
                    install: install.clone(),
                    major,
                    vcvars,
                    generator: vs_generator_for(major, &p.cmake_help),
                });
            }
        }
        d.mingw = p.mingw_dirs.iter().find_map(|dir| {
            let (gxx, gcc) = (dir.join("g++.exe"), dir.join("gcc.exe"));
            let make = ["mingw32-make.exe", "make.exe"]
                .iter()
                .map(|m| dir.join(m))
                .find(|m| (p.exists)(m))?;
            ((p.exists)(&gxx) && (p.exists)(&gcc)).then(|| MinGw {
                bin: dir.clone(),
                gcc,
                gxx,
                make,
            })
        });
        d.clang = p.llvm_dirs.iter().find_map(|dir| {
            let (cxx, cc) = (dir.join("clang++.exe"), dir.join("clang.exe"));
            ((p.exists)(&cxx) && (p.exists)(&cc)).then_some((cxx, cc))
        });
        // On the PATH too (scoop, MSYS2's shells, a developer prompt).
        if d.mingw.is_none()
            && let (Some(gxx), Some(gcc)) = ((p.which)("g++"), (p.which)("gcc"))
        {
            let bin = gxx.parent().map(Path::to_path_buf).unwrap_or_default();
            if let Some(make) = (p.which)("mingw32-make").or_else(|| (p.which)("make")) {
                d.mingw = Some(MinGw {
                    bin,
                    gcc,
                    gxx,
                    make,
                });
            }
        }
        d.make = d
            .mingw
            .as_ref()
            .map(|m| m.make.clone())
            .or_else(|| (p.which)("mingw32-make"))
            .or_else(|| (p.which)("make"));
    } else {
        d.make = (p.which)("make");
        d.unix_cxx = ["c++", "g++", "clang++"].iter().find_map(|n| (p.which)(n));
        d.unix_cc = ["cc", "gcc", "clang"].iter().find_map(|n| (p.which)(n));
    }
    d
}

/// What CMake is to be run with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigurePlan {
    /// `-G`.
    pub generator: String,
    /// `-A` (`x64`) of the Visual Studio generators.
    pub arch: Option<String>,
    /// The build type is chosen at build time (`--config`), not configure time.
    pub multi_config: bool,
    /// More `-D` arguments (the compilers, named explicitly).
    pub cache_args: Vec<String>,
    /// `vcvars64.bat` to run before cmake (MSVC with Ninja or NMake).
    pub env_script: Option<PathBuf>,
    /// Folders to put first on the `PATH` (MinGW's `bin`).
    pub path_prepend: Vec<PathBuf>,
    /// The compiler for the Messages line.
    pub compiler: String,
}

impl ConfigurePlan {
    /// The first line of Messages: `Configuring with Ninja, compiler C:\...\g++.exe`.
    pub fn summary(&self) -> String {
        format!(
            "Configuring with {}, compiler {}",
            self.generator, self.compiler
        )
    }

    /// `-G`, `-A` and the compilers as cmake arguments.
    pub fn args(&self) -> Vec<String> {
        let mut a = vec!["-G".to_string(), self.generator.clone()];
        if let Some(arch) = &self.arch {
            a.push("-A".into());
            a.push(arch.clone());
        }
        a.extend(self.cache_args.clone());
        a
    }
}

/// What is not there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    CMake,
    Compiler,
    /// Ninja, make or MSBuild: what the generator runs.
    BuildTool,
    Meson,
}

/// The build tool in words: the project's own generator when it chose one.
fn tool_text(user: &str, default: &str) -> String {
    if user.is_empty() {
        default.to_string()
    } else {
        format!("what the {user} generator, chosen in Project > C/C++ Project Settings, runs")
    }
}

/// What a project cannot be built without.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    pub needs: Vec<Need>,
    /// What is missing about the build tool, in words (`Ninja or make`).
    pub tool: String,
}

impl Missing {
    pub const TITLE: &'static str = "C++ toolchain not found";

    /// The message: what is missing and what to install, for `windows` or elsewhere.
    pub fn text(&self, windows: bool, macos: bool) -> String {
        self.text_for(windows, macos, &crate::sysdeps::Distro::detect())
    }

    /// [`Missing::text`] for a given Linux distribution.
    pub fn text_for(&self, windows: bool, macos: bool, distro: &crate::sysdeps::Distro) -> String {
        let mut s = String::from("The project cannot be built yet: ");
        let parts: Vec<String> = self
            .needs
            .iter()
            .map(|n| match n {
                Need::CMake => "CMake (it configures the project)".to_string(),
                Need::Compiler => {
                    "a C++ compiler (Visual Studio Build Tools, MinGW-w64 GCC or LLVM clang)"
                        .to_string()
                }
                Need::BuildTool => format!("a build tool ({})", self.tool),
                Need::Meson => "Meson".to_string(),
            })
            .collect();
        let parts = if windows {
            parts
        } else {
            parts
                .into_iter()
                .map(|p| {
                    p.replace(
                        "a C++ compiler (Visual Studio Build Tools, MinGW-w64 GCC or LLVM clang)",
                        "a C++ compiler (g++ or clang++)",
                    )
                })
                .collect()
        };
        s.push_str(&parts.join(", "));
        s.push_str(" was not found.\n\nInstall:\n");
        for n in &self.needs {
            for line in install_lines_for(*n, windows, macos, distro) {
                s.push_str("  ");
                s.push_str(&line);
                s.push('\n');
            }
        }
        if windows {
            s.push_str("\nThen press Re-detect (restart Final Forge if a new PATH is needed). Visual Studio is found by itself: no Developer Command Prompt is needed.");
        } else {
            s.push_str(if macos {
                "\nThen press Re-detect."
            } else {
                "\nOr press Install (administrator) to have Final Forge run it, then Re-detect."
            });
        }
        s
    }
}

/// The commands that install `need`.
pub fn install_lines(need: Need, windows: bool, macos: bool) -> Vec<String> {
    install_lines_for(need, windows, macos, &crate::sysdeps::Distro::detect())
}

/// The dependency a Linux install of `need` is for.
pub fn dep_of(need: Need) -> Option<crate::sysdeps::Dep> {
    use crate::sysdeps::Dep;
    match need {
        Need::CMake => Some(Dep::CMake),
        Need::Compiler => Some(Dep::Compiler),
        Need::BuildTool => Some(Dep::Ninja),
        Need::Meson => None,
    }
}

/// [`install_lines`] with the Linux commands of `distro`.
pub fn install_lines_for(
    need: Need,
    windows: bool,
    macos: bool,
    distro: &crate::sysdeps::Distro,
) -> Vec<String> {
    if !windows
        && !macos
        && let Some(dep) = dep_of(need)
    {
        return crate::sysdeps::install_hint(&[dep], distro);
    }
    match (need, windows, macos) {
        (Need::CMake, true, _) => vec!["winget install Kitware.CMake".into()],
        (Need::CMake, _, true) => vec!["brew install cmake".into()],
        (Need::CMake, _, _) => vec![],
        (Need::Compiler, true, _) => vec!["winget install BrechtSanders.WinLibs.POSIX.UCRT    (MinGW-w64 gcc, g++, make)".into(), "winget install Microsoft.VisualStudio.2022.BuildTools --override \"--add Microsoft.VisualStudio.Workload.VCTools --includeRecommended --passive\"".into()],
        (Need::Compiler, _, true) => vec!["xcode-select --install".into()],
        (Need::Compiler, _, _) => vec![],
        (Need::BuildTool, true, _) => vec!["winget install Ninja-build.Ninja    (or MinGW-w64's mingw32-make, or Visual Studio's MSBuild)".into()],
        (Need::BuildTool, _, true) => vec!["brew install ninja".into()],
        (Need::BuildTool, _, _) => vec![],
        (Need::Meson, _, _) => vec!["pip install --user meson    (and ninja)".into()],
    }
}

/// The generator and compilers CMake runs with: `user` (the project's choice, empty: automatic)
/// wins when it can be satisfied; `project_compiler` names the C++ compiler the project chose.
pub fn choose(
    d: &Detected,
    user: &str,
    project_compiler: &str,
    windows: bool,
) -> Result<ConfigurePlan, Missing> {
    let user = user.trim();
    let mut needs = Vec::new();
    if d.cmake.is_none() {
        needs.push(Need::CMake);
    }
    let want = |g: &str| {
        user.is_empty()
            || user.eq_ignore_ascii_case(g)
            || (g == "Visual Studio" && user.starts_with("Visual Studio"))
    };
    let explicit = |cxx: &Path, cc: &Path| {
        vec![
            format!("-DCMAKE_CXX_COMPILER={}", cxx.display()),
            format!("-DCMAKE_C_COMPILER={}", cc.display()),
        ]
    };
    let chosen_cxx =
        (!project_compiler.trim().is_empty()).then(|| PathBuf::from(project_compiler.trim()));
    if windows {
        // 1. Visual Studio's own generator.
        if let Some(vs) = &d.vs
            && want("Visual Studio")
            && let Some(g) = vs
                .generator
                .clone()
                .filter(|g| user.is_empty() || user == g || user == "Visual Studio")
            && d.cmake.is_some()
        {
            return Ok(ConfigurePlan {
                generator: g,
                arch: Some("x64".into()),
                multi_config: true,
                cache_args: Vec::new(),
                env_script: None,
                path_prepend: Vec::new(),
                compiler: format!("MSVC ({})", vs.install.display()),
            });
        }
        // 2. Ninja with a compiler.
        if let Some(ninja) = &d.ninja
            && want("Ninja")
        {
            if let Some(vs) = &d.vs {
                let _ = ninja;
                if d.cmake.is_some() && chosen_cxx.is_none() {
                    return Ok(ConfigurePlan {
                        generator: "Ninja".into(),
                        arch: None,
                        multi_config: false,
                        cache_args: vec![
                            "-DCMAKE_CXX_COMPILER=cl".into(),
                            "-DCMAKE_C_COMPILER=cl".into(),
                        ],
                        env_script: Some(vs.vcvars.clone()),
                        path_prepend: Vec::new(),
                        compiler: format!("MSVC cl ({})", vs.install.display()),
                    });
                }
            }
            if let Some(m) = &d.mingw {
                let (cxx, cc) = chosen_cxx
                    .clone()
                    .map(|c| (c.clone(), c.with_file_name("gcc.exe")))
                    .unwrap_or((m.gxx.clone(), m.gcc.clone()));
                if d.cmake.is_some() {
                    return Ok(ConfigurePlan {
                        generator: "Ninja".into(),
                        arch: None,
                        multi_config: false,
                        cache_args: explicit(&cxx, &cc),
                        env_script: None,
                        path_prepend: vec![m.bin.clone()],
                        compiler: cxx.display().to_string(),
                    });
                }
            }
            if let Some((cxx, cc)) = &d.clang
                && d.cmake.is_some()
            {
                let (cxx, cc) = chosen_cxx
                    .clone()
                    .map(|c| (c.clone(), cc.clone()))
                    .unwrap_or((cxx.clone(), cc.clone()));
                return Ok(ConfigurePlan {
                    generator: "Ninja".into(),
                    arch: None,
                    multi_config: false,
                    cache_args: explicit(&cxx, &cc),
                    env_script: d.vs.as_ref().map(|v| v.vcvars.clone()),
                    path_prepend: Vec::new(),
                    compiler: cxx.display().to_string(),
                });
            }
        }
        // 3. MinGW Makefiles.
        if let Some(m) = &d.mingw
            && want("MinGW Makefiles")
            && d.cmake.is_some()
        {
            let (cxx, cc) = chosen_cxx
                .clone()
                .map(|c| (c.clone(), c.with_file_name("gcc.exe")))
                .unwrap_or((m.gxx.clone(), m.gcc.clone()));
            let mut args = explicit(&cxx, &cc);
            args.push(format!("-DCMAKE_MAKE_PROGRAM={}", m.make.display()));
            return Ok(ConfigurePlan {
                generator: "MinGW Makefiles".into(),
                arch: None,
                multi_config: false,
                cache_args: args,
                env_script: None,
                path_prepend: vec![m.bin.clone()],
                compiler: cxx.display().to_string(),
            });
        }
        // 4. NMake in the Visual Studio environment (the generator of this CMake is unknown to it).
        if let Some(vs) = &d.vs
            && want("NMake Makefiles")
            && d.cmake.is_some()
        {
            return Ok(ConfigurePlan {
                generator: "NMake Makefiles".into(),
                arch: None,
                multi_config: false,
                cache_args: vec![
                    "-DCMAKE_CXX_COMPILER=cl".into(),
                    "-DCMAKE_C_COMPILER=cl".into(),
                ],
                env_script: Some(vs.vcvars.clone()),
                path_prepend: Vec::new(),
                compiler: format!("MSVC cl ({})", vs.install.display()),
            });
        }
        if d.vs.is_none() && d.mingw.is_none() && d.clang.is_none() {
            needs.push(Need::Compiler);
        } else {
            needs.push(Need::BuildTool);
        }
        return Err(Missing {
            needs,
            tool: tool_text(user, "Ninja, mingw32-make or MSBuild"),
        });
    }
    // Linux and macOS.
    let Some(cxx) = chosen_cxx.clone().or_else(|| d.unix_cxx.clone()) else {
        needs.push(Need::Compiler);
        if d.ninja.is_none() && d.make.is_none() {
            needs.push(Need::BuildTool);
        }
        return Err(Missing {
            needs,
            tool: tool_text(user, "ninja or make"),
        });
    };
    let cache_args = if chosen_cxx.is_some() {
        explicit(
            &cxx,
            &chosen_cxx
                .as_ref()
                .map(|c| super::cpp::c_compiler_for(c))
                .unwrap_or_default(),
        )
    } else {
        Vec::new()
    };
    // The project's own generator is never replaced by another one.
    let generator = if user.is_empty() {
        d.ninja
            .is_some()
            .then(|| "Ninja".to_string())
            .or_else(|| d.make.is_some().then(|| "Unix Makefiles".to_string()))
    } else {
        let ok = if user.starts_with("Ninja") {
            d.ninja.is_some()
        } else {
            user == "Unix Makefiles" && d.make.is_some()
        };
        ok.then(|| user.to_string())
    };
    match generator {
        Some(g) if needs.is_empty() => Ok(ConfigurePlan {
            generator: g,
            arch: None,
            multi_config: false,
            cache_args,
            env_script: None,
            path_prepend: Vec::new(),
            compiler: cxx.display().to_string(),
        }),
        Some(_) => Err(Missing {
            needs,
            tool: tool_text(user, "ninja or make"),
        }),
        None => {
            needs.push(Need::BuildTool);
            Err(Missing {
                needs,
                tool: tool_text(user, "ninja or make"),
            })
        }
    }
}

/// What a project of kind `kind` needs besides CMake's plan: Meson needs meson and ninja, Make
/// needs make and a compiler, a plain folder a compiler.  `None` when it is all there.
pub fn missing_for_others(
    d: &Detected,
    kind: super::cpp::Kind,
    windows: bool,
    compiler_found: bool,
) -> Option<Missing> {
    use super::cpp::Kind;
    let mut needs = Vec::new();
    match kind {
        Kind::Meson => {
            if d.meson.is_none() {
                needs.push(Need::Meson);
            }
            if d.ninja.is_none() {
                needs.push(Need::BuildTool);
            }
            if !compiler_found {
                needs.push(Need::Compiler);
            }
        }
        Kind::Make => {
            if d.make.is_none() {
                needs.push(Need::BuildTool);
            }
            if !compiler_found {
                needs.push(Need::Compiler);
            }
        }
        Kind::VisualStudio => {
            if d.msbuild.is_none() && d.vs.is_none() {
                needs.push(Need::Compiler);
            }
        }
        Kind::Plain | Kind::CompileCommands => {
            if !compiler_found {
                needs.push(Need::Compiler);
            }
        }
        Kind::CMake => {}
    }
    let _ = windows;
    (!needs.is_empty()).then(|| Missing {
        needs,
        tool: if windows {
            "make or MSBuild".into()
        } else {
            "make".into()
        },
    })
}

// ---- the real machine ---------------------------------------------------------------------

/// `vswhere`'s installation path and version of the newest Visual Studio with the C++ tools.
pub fn run_vswhere() -> Option<(PathBuf, String)> {
    let pf = std::env::var_os("ProgramFiles(x86)").or_else(|| std::env::var_os("ProgramFiles"))?;
    let vswhere = PathBuf::from(pf)
        .join("Microsoft Visual Studio")
        .join("Installer")
        .join("vswhere.exe");
    if !vswhere.is_file() {
        return None;
    }
    let ask = |prop: &str| -> Option<String> {
        let mut c = std::process::Command::new(&vswhere);
        c.args([
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            prop,
        ])
        .stdin(std::process::Stdio::null());
        crate::workflow::hide_console(&mut c);
        let o = c.output().ok()?;
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map(str::to_string)
    };
    Some((
        PathBuf::from(ask("installationPath")?),
        ask("installationVersion").unwrap_or_default(),
    ))
}

/// The generators `cmake --help` lists.
pub fn cmake_help(cmake: &Path) -> String {
    let mut c = std::process::Command::new(cmake);
    c.arg("--help").stdin(std::process::Stdio::null());
    crate::workflow::hide_console(&mut c);
    c.output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}

/// MinGW-w64 folders to look in (WinLibs and MSYS2's winget and manual installs, scoop, Chocolatey).
pub fn mingw_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for msys in ["C:\\msys64", "C:\\tools\\msys64"] {
        for sub in ["ucrt64\\bin", "mingw64\\bin", "clang64\\bin"] {
            dirs.push(PathBuf::from(msys).join(sub));
        }
    }
    for root in [
        "C:\\mingw64\\bin",
        "C:\\mingw32\\bin",
        "C:\\MinGW\\bin",
        "C:\\ProgramData\\mingw64\\mingw64\\bin",
        "C:\\tools\\mingw64\\bin",
    ] {
        dirs.push(PathBuf::from(root));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        // winget's WinLibs package: Packages\BrechtSanders.WinLibs.*\mingw64\bin.
        let pk = PathBuf::from(local)
            .join("Microsoft")
            .join("WinGet")
            .join("Packages");
        for e in std::fs::read_dir(pk).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().contains("WinLibs") {
                dirs.push(e.path().join("mingw64").join("bin"));
                dirs.push(e.path().join("mingw32").join("bin"));
            }
        }
    }
    if let Some(h) = crate::lang::home_dir() {
        dirs.push(
            h.join("scoop")
                .join("apps")
                .join("mingw")
                .join("current")
                .join("bin"),
        );
        dirs.push(
            h.join("scoop")
                .join("apps")
                .join("winlibs-mingw")
                .join("current")
                .join("bin"),
        );
        dirs.push(h.join("tools").join("mingw64").join("bin"));
    }
    dirs.push(PathBuf::from(
        "C:\\ProgramData\\chocolatey\\lib\\mingw\\tools\\install\\mingw64\\bin",
    ));
    dirs
}

/// The detection on this machine.
pub fn detect_here() -> Detected {
    let windows = cfg!(windows);
    let which = |n: &str| super::cpp::find_tool(n, "");
    let exists = |p: &Path| p.is_file();
    let cmake = which("cmake");
    let help = cmake.as_deref().map(cmake_help).unwrap_or_default();
    let probe = Probe {
        windows,
        macos: cfg!(target_os = "macos"),
        which: &which,
        exists: &exists,
        vswhere: if windows { run_vswhere() } else { None },
        cmake_help: help,
        mingw_dirs: if windows { mingw_dirs() } else { Vec::new() },
        llvm_dirs: if windows {
            super::cpp::tool_dirs()
                .into_iter()
                .filter(|d| d.to_string_lossy().to_ascii_lowercase().contains("llvm"))
                .collect()
        } else {
            Vec::new()
        },
    };
    detect(&probe)
}

/// `cl.exe` of a Visual Studio installation (its newest MSVC toolset, host x64 target x64).
pub fn cl_of(vs_install: &Path) -> Option<PathBuf> {
    let tools = vs_install.join("VC").join("Tools").join("MSVC");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(tools)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    versions.sort();
    versions
        .into_iter()
        .rev()
        .map(|v| v.join("bin").join("Hostx64").join("x64").join("cl.exe"))
        .find(|p| p.is_file())
}

// ---- running cmake in the right environment --------------------------------------------------

/// A batch file that runs `vcvars` then `program args`, and the program to start for it (the
/// file).  The IDE runs steps as programs, so the environment travels in the script.
pub fn vcvars_script(
    vcvars: &Path,
    program: &Path,
    args: &[String],
    tag: &str,
) -> std::io::Result<PathBuf> {
    // A private folder of the user and a name nobody else has: no script is overwritten while a
    // step is about to run it, and scripts older than a day are removed here (LANG-12).
    let dir = forge_core::tempdirs::private_subdir("vcvars");
    forge_core::tempdirs::remove_older_than(&dir, 1, |n| {
        n.starts_with("final-forge-vcvars-") && n.ends_with(".cmd")
    });
    let file = dir.join(forge_core::tempdirs::unique_name(
        &format!("final-forge-vcvars-{tag}"),
        "cmd",
    ));
    // One quoting for cmd (LANG-12): `<>|,=!` quoted, `%` doubled for a batch file.
    let line = args
        .iter()
        .map(|a| crate::workflow::wincmd::batch_word(a))
        .collect::<Vec<_>>()
        .join(" ");
    use std::io::Write as _;
    std::fs::OpenOptions::new().write(true).create_new(true).open(&file)?.write_all(
        format!(
            "@echo off\r\nchcp 65001 >nul\r\ncall \"{}\" >nul\r\nif errorlevel 1 exit /b 1\r\n\"{}\" {}\r\nexit /b %errorlevel%\r\n",
            vcvars.display(),
            program.display(),
            line
        )
        .as_bytes(),
    )?;
    Ok(file)
}

/// The generator an existing build folder was configured with (`CMAKE_GENERATOR` in its cache).
pub fn cache_generator(build: &Path) -> Option<String> {
    let text = std::fs::read_to_string(build.join("CMakeCache.txt")).ok()?;
    text.lines().find_map(|l| {
        l.strip_prefix("CMAKE_GENERATOR:INTERNAL=")
            .map(|g| g.trim().to_string())
    })
}

/// The missing tools the last build or configure found (the IDE's dialog takes them).
static LAST_MISSING: Mutex<Option<Missing>> = Mutex::new(None);

pub fn set_last_missing(m: Option<Missing>) {
    *LAST_MISSING.lock().unwrap_or_else(|e| e.into_inner()) = m;
}

pub fn take_last_missing() -> Option<Missing> {
    LAST_MISSING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

/// The preflight of a project in `dir`: `Ok(plan)` for CMake projects (the plan to configure
/// with), `Ok(None)` for the others, `Err` when something is missing.
pub fn preflight(
    dir: &Path,
    kind: super::cpp::Kind,
    d: &Detected,
    compiler_found: bool,
) -> Result<Option<ConfigurePlan>, Missing> {
    let project = super::cpp::CppProject::load(dir);
    if kind == super::cpp::Kind::CMake {
        return choose(d, &project.generator, &project.compiler, cfg!(windows)).map(Some);
    }
    match missing_for_others(d, kind, cfg!(windows), compiler_found) {
        Some(m) => Err(m),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    struct Fake {
        files: HashSet<PathBuf>,
        on_path: Vec<&'static str>,
    }

    fn win(
        files: &[&str],
        on_path: &[&'static str],
        vs: Option<(&str, &str)>,
        help: &str,
    ) -> Detected {
        let fake = Fake {
            files: files
                .iter()
                .map(|f| PathBuf::from(f.replace('\\', "/")))
                .collect(),
            on_path: on_path.to_vec(),
        };
        let which = |n: &str| {
            fake.on_path
                .contains(&n)
                .then(|| PathBuf::from(format!("C:\\tools\\{n}.exe")))
        };
        // Windows paths on a Linux test machine: separators are compared as slashes.
        let exists = |p: &Path| {
            fake.files
                .contains(&PathBuf::from(p.to_string_lossy().replace('\\', "/")))
        };
        let probe = Probe {
            windows: true,
            macos: false,
            which: &which,
            exists: &exists,
            vswhere: vs.map(|(p, v)| (PathBuf::from(p), v.to_string())),
            cmake_help: help.to_string(),
            mingw_dirs: vec![
                PathBuf::from("C:\\msys64\\ucrt64\\bin"),
                PathBuf::from("C:\\winlibs\\mingw64\\bin"),
            ],
            llvm_dirs: vec![PathBuf::from("C:\\Program Files\\LLVM\\bin")],
        };
        detect(&probe)
    }

    fn unix(on_path: &[&'static str]) -> Detected {
        let p: Vec<&'static str> = on_path.to_vec();
        let which = |n: &str| {
            p.contains(&n)
                .then(|| PathBuf::from(format!("/usr/bin/{n}")))
        };
        let exists = |_: &Path| false;
        detect(&Probe {
            windows: false,
            macos: false,
            which: &which,
            exists: &exists,
            vswhere: None,
            cmake_help: String::new(),
            mingw_dirs: vec![],
            llvm_dirs: vec![],
        })
    }

    const HELP: &str = "Generators\n\nThe following generators are available on this platform (* marks default):\n\n* Visual Studio 17 2022        = Generates Visual Studio 2022 project files.\n  Visual Studio 16 2019        = Generates Visual Studio 2019 project files.\n  Ninja                        = Generates build.ninja files.\n";
    const VS_VCVARS: &str = "C:\\VS\\2022\\BuildTools\\VC\\Auxiliary\\Build\\vcvars64.bat";

    #[test]
    fn visual_studio_generators_come_from_cmakes_list() {
        crate::register();
        assert_eq!(
            vs_generator_for(17, HELP).as_deref(),
            Some("Visual Studio 17 2022")
        );
        assert_eq!(
            vs_generator_for(16, HELP).as_deref(),
            Some("Visual Studio 16 2019")
        );
        assert_eq!(
            vs_generator_for(18, HELP),
            None,
            "an older CMake does not know VS 18"
        );
        assert_eq!(
            vs_generator_for(18, "  Visual Studio 18 2026 = x\n").as_deref(),
            Some("Visual Studio 18 2026")
        );
        assert_eq!(vs_major("17.9.34622.214"), Some(17));
    }

    #[test]
    fn windows_prefers_visual_studio_then_ninja_then_mingw() {
        crate::register();
        // Visual Studio found: its multi-config generator.
        let d = win(
            &[VS_VCVARS],
            &["cmake", "ninja"],
            Some(("C:\\VS\\2022\\BuildTools", "17.9.1")),
            HELP,
        );
        assert_eq!(d.vs.as_ref().map(|v| v.major), Some(17));
        let p = choose(&d, "", "", true).unwrap();
        assert_eq!(
            (
                p.generator.as_str(),
                p.arch.as_deref(),
                p.multi_config,
                p.env_script.is_none()
            ),
            ("Visual Studio 17 2022", Some("x64"), true, true)
        );
        assert_eq!(p.args(), ["-G", "Visual Studio 17 2022", "-A", "x64"]);
        assert!(
            p.summary()
                .starts_with("Configuring with Visual Studio 17 2022, compiler MSVC")
        );
        // The user's choice wins: Ninja inside vcvars64.
        let p = choose(&d, "Ninja", "", true).unwrap();
        assert_eq!((p.generator.as_str(), p.multi_config), ("Ninja", false));
        assert_eq!(
            p.env_script
                .as_ref()
                .map(|s| s.to_string_lossy().replace('\\', "/")),
            Some(VS_VCVARS.replace('\\', "/"))
        );
        assert!(
            p.cache_args
                .contains(&"-DCMAKE_CXX_COMPILER=cl".to_string())
        );
        // An old CMake without the VS generator: NMake in vcvars64 (no ninja).
        let d = win(
            &[VS_VCVARS],
            &["cmake"],
            Some(("C:\\VS\\2022\\BuildTools", "18.0.1")),
            HELP,
        );
        let p = choose(&d, "", "", true).unwrap();
        assert_eq!(
            (p.generator.as_str(), p.env_script.is_some()),
            ("NMake Makefiles", true)
        );
        // No VS: Ninja with MinGW's g++ named explicitly, MinGW's bin first on the PATH.
        let d = win(
            &[
                "C:\\msys64\\ucrt64\\bin\\g++.exe",
                "C:\\msys64\\ucrt64\\bin\\gcc.exe",
                "C:\\msys64\\ucrt64\\bin\\mingw32-make.exe",
            ],
            &["cmake", "ninja"],
            None,
            HELP,
        );
        let p = choose(&d, "", "", true).unwrap();
        assert_eq!(p.generator, "Ninja");
        assert!(
            p.cache_args
                .iter()
                .any(|a| a.starts_with("-DCMAKE_CXX_COMPILER=") && a.ends_with("g++.exe"))
        );
        assert_eq!(p.path_prepend, [PathBuf::from("C:\\msys64\\ucrt64\\bin")]);
        // No ninja: MinGW Makefiles with the make program and both compilers explicit.
        let d = win(
            &[
                "C:\\winlibs\\mingw64\\bin\\g++.exe",
                "C:\\winlibs\\mingw64\\bin\\gcc.exe",
                "C:\\winlibs\\mingw64\\bin\\mingw32-make.exe",
            ],
            &["cmake"],
            None,
            HELP,
        );
        let p = choose(&d, "", "", true).unwrap();
        assert_eq!(p.generator, "MinGW Makefiles");
        assert!(
            p.cache_args
                .iter()
                .any(|a| a.starts_with("-DCMAKE_MAKE_PROGRAM=") && a.ends_with("mingw32-make.exe"))
        );
        assert!(
            p.cache_args
                .iter()
                .any(|a| a.starts_with("-DCMAKE_C_COMPILER=") && a.ends_with("gcc.exe"))
        );
        assert!(!p.multi_config);
    }

    #[test]
    fn windows_reports_what_is_missing() {
        crate::register();
        // Nothing at all.
        let d = win(&[], &[], None, "");
        let m = choose(&d, "", "", true).unwrap_err();
        assert_eq!(m.needs, [Need::CMake, Need::Compiler]);
        let text = m.text(true, false);
        assert!(
            text.contains("CMake") && text.contains("C++ compiler"),
            "{text}"
        );
        assert!(
            text.contains("winget install Kitware.CMake")
                && text.contains("BrechtSanders.WinLibs.POSIX.UCRT")
                && text.contains("Microsoft.VisualStudio.2022.BuildTools"),
            "{text}"
        );
        assert!(text.contains(
            "--add Microsoft.VisualStudio.Workload.VCTools --includeRecommended --passive"
        ));
        // CMake but no compiler (the user's report: Ninja missing and no compiler).
        let d = win(&[], &["cmake"], None, HELP);
        assert_eq!(
            choose(&d, "", "", true).unwrap_err().needs,
            [Need::Compiler]
        );
        // A compiler but no build tool: MinGW without make.
        let d = win(
            &[
                "C:\\msys64\\ucrt64\\bin\\g++.exe",
                "C:\\msys64\\ucrt64\\bin\\gcc.exe",
            ],
            &["cmake"],
            None,
            HELP,
        );
        assert!(choose(&d, "", "", true).is_err());
        // The user's generator that cannot be satisfied is not silently replaced by another.
        let d = win(
            &[
                "C:\\msys64\\ucrt64\\bin\\g++.exe",
                "C:\\msys64\\ucrt64\\bin\\gcc.exe",
                "C:\\msys64\\ucrt64\\bin\\mingw32-make.exe",
            ],
            &["cmake"],
            None,
            HELP,
        );
        assert!(choose(&d, "Ninja", "", true).is_err());
        assert!(choose(&d, "MinGW Makefiles", "", true).is_ok());
    }

    #[test]
    fn linux_uses_ninja_else_make_and_says_what_is_missing() {
        crate::register();
        let d = unix(&["cmake", "ninja", "make", "g++", "gcc"]);
        let p = choose(&d, "", "", false).unwrap();
        assert_eq!(
            (
                p.generator.as_str(),
                p.multi_config,
                p.cache_args.is_empty(),
                p.arch
            ),
            ("Ninja", false, true, None)
        );
        let d = unix(&["cmake", "make", "c++", "cc"]);
        assert_eq!(
            choose(&d, "", "", false).unwrap().generator,
            "Unix Makefiles"
        );
        assert_eq!(
            choose(&d, "Ninja", "", false).unwrap_err().needs,
            [Need::BuildTool]
        );
        let d = unix(&["cmake", "ninja", "clang++", "clang"]);
        assert_eq!(choose(&d, "", "", false).unwrap().generator, "Ninja");
        let d = unix(&["cmake", "make"]);
        let m = choose(&d, "", "", false).unwrap_err();
        assert_eq!(m.needs, [Need::Compiler]);
        let deb = crate::sysdeps::Distro::from_release(
            &crate::sysdeps::distro::OsRelease::parse("ID=debian\n"),
            Default::default(),
        );
        let fed = crate::sysdeps::Distro::from_release(
            &crate::sysdeps::distro::OsRelease::parse("ID=fedora\n"),
            Default::default(),
        );
        let arch = crate::sysdeps::Distro::from_release(
            &crate::sysdeps::distro::OsRelease::parse("ID=arch\n"),
            Default::default(),
        );
        assert!(
            m.text_for(false, false, &deb)
                .contains("sudo apt install build-essential")
                && !m.text_for(false, false, &deb).contains("winget")
        );
        assert!(
            m.text_for(false, false, &fed)
                .contains("sudo dnf install gcc gcc-c++ make")
        );
        assert!(
            m.text_for(false, false, &arch)
                .contains("sudo pacman -S --needed base-devel")
        );
        let m = choose(&unix(&[]), "", "", false).unwrap_err();
        assert_eq!(m.needs, [Need::CMake, Need::Compiler, Need::BuildTool]);
        assert!(
            m.text_for(false, false, &deb)
                .contains("sudo apt install cmake ninja-build")
                || m.text_for(false, false, &deb)
                    .contains("sudo apt install cmake")
        );
        assert!(
            m.text(false, true).contains("brew install cmake")
                && m.text(false, true).contains("xcode-select")
        );
        // A compiler the project chose is named explicitly.
        let d = unix(&["cmake", "ninja", "c++"]);
        let p = choose(&d, "", "/opt/gcc/bin/g++", false).unwrap();
        assert!(
            p.cache_args
                .contains(&"-DCMAKE_CXX_COMPILER=/opt/gcc/bin/g++".to_string())
        );
    }

    #[test]
    fn other_project_kinds_need_their_tools() {
        crate::register();
        use super::super::cpp::Kind;
        let d = unix(&["make", "g++"]);
        assert!(missing_for_others(&d, Kind::Make, false, true).is_none());
        assert_eq!(
            missing_for_others(&d, Kind::Meson, false, true)
                .unwrap()
                .needs,
            [Need::Meson, Need::BuildTool]
        );
        assert_eq!(
            missing_for_others(&d, Kind::Plain, false, false)
                .unwrap()
                .needs,
            [Need::Compiler]
        );
        assert!(missing_for_others(&d, Kind::Plain, false, true).is_none());
    }

    #[test]
    fn vcvars_scripts_quote_their_arguments() {
        crate::register();
        let f = vcvars_script(
            Path::new("C:\\Program Files\\VS\\vcvars64.bat"),
            Path::new("C:\\cmake\\cmake.exe"),
            &[
                "-S".into(),
                ".".into(),
                "-DX=a b".into(),
                "-DY=a|b".into(),
                "50%".into(),
            ],
            "t",
        )
        .unwrap();
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(
            text.contains("\"-DY=a|b\"") && text.contains("\"50%%\""),
            "{text}"
        );
        assert!(
            text.contains("call \"C:\\Program Files\\VS\\vcvars64.bat\" >nul")
                && text.contains("\"C:\\cmake\\cmake.exe\" -S . \"-DX=a b\""),
            "{text}"
        );
        let again = vcvars_script(Path::new("v.bat"), Path::new("c.exe"), &[], "t").unwrap();
        assert_ne!(f, again, "LANG-12: a second call never reuses a script");
        let _ = std::fs::remove_file(again);
        let _ = std::fs::remove_file(f);
    }

    #[test]
    fn a_build_folders_generator_is_read() {
        crate::register();
        let d = std::env::temp_dir().join(format!("rs-gen-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("CMakeCache.txt"),
            "CMAKE_BUILD_TYPE:STRING=Debug\nCMAKE_GENERATOR:INTERNAL=Ninja\n",
        )
        .unwrap();
        assert_eq!(cache_generator(&d).as_deref(), Some("Ninja"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_real_machine_is_detected_without_panicking() {
        crate::register();
        let d = detect_here();
        if !cfg!(windows) {
            // dn1 and CI have make or ninja and a compiler: a plan, else words.
            match choose(&d, "", "", false) {
                Ok(p) => assert!(p.generator == "Ninja" || p.generator == "Unix Makefiles"),
                Err(m) => assert!(!m.text(false, false).is_empty()),
            }
        }
    }
}
