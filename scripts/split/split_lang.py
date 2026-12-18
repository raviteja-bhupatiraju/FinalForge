#!/usr/bin/env python3
"""Moves one language out of forge-core/forge-shell into its own crate above the shell.

  split_lang.py <name>        # reads scripts/split/langs.json for <name>

What it does (the parts that are mechanical; the places other code names the language are fixed by hand, with the
compiler's help):
  * moves the language's files (crates/forge-core/src/lang/..., the shell's feature and ide-level modules) into
    crates/final-forge/langs/<name>/src/..., keeping their module paths through shadow modules (so `super::` and `crate::` paths work),
    and re-relativizes their include_str!/include_bytes! paths;
  * writes the crate's Cargo.toml and lib.rs (with `register()`);
  * removes the `pub mod` lines and built-in entries from lang/mod.rs and features.rs;
  * regenerates the top crate's lib.rs glue and dependency lines (`gen_top` below) from all entries of langs.json.
"""
import json, os, re, sys

ROOT = "/mnt/c/Code/RustStudio"
IDE = ROOT + "/ide"
CFG = ROOT + "/scripts/split/langs.json"

def rd(p): return open(p, encoding="utf-8", newline="").read()
def wr(p, t):
    os.makedirs(os.path.dirname(p), exist_ok=True); open(p, "w", encoding="utf-8", newline="").write(t)

INC = re.compile(r'(include_(?:str|bytes)!\(\s*(?:concat!\(\s*)?)"([^"]+)"')

def move(old, new):
    """Moves a file or folder of .rs/other files, rewriting relative include paths."""
    if os.path.isdir(old):
        for dp, _, fs in os.walk(old):
            for f in fs:
                o = os.path.join(dp, f); n = os.path.join(new, os.path.relpath(o, old))
                move(o, n)
        for dp, dn, fs in sorted(os.walk(old), key=lambda x: -len(x[0])):
            try: os.rmdir(dp)
            except OSError: pass
        return
    if not old.endswith(".rs"):
        os.makedirs(os.path.dirname(new), exist_ok=True)
        open(new, "wb").write(open(old, "rb").read()); os.remove(old); return
    t = rd(old)
    def fix(m):
        p = m.group(2)
        if not p.startswith("..") : return m.group(0)
        target = os.path.normpath(os.path.join(os.path.dirname(old), p))
        np_ = os.path.relpath(target, os.path.dirname(new)).replace(os.sep, "/")
        if p.endswith("/") and not np_.endswith("/"): np_ += "/"
        return m.group(1) + '"' + np_ + '"'
    t = INC.sub(fix, t)
    # the crate is one level deeper than crates/forge-core: paths from CARGO_MANIFEST_DIR to the repository need one more `..`
    t = t.replace('.join("..").join("..")', '.join("..").join("..").join("..")').replace('join("../../', 'join("../../../')
    wr(new, t); os.remove(old)

def cargo_toml(name):
    s = rd(IDE + "/shell/Cargo.toml")
    s = s.replace('name = "forge-shell"', f'name = "forge-lang-{name}"', 1)
    s = re.sub(r'description = "[^"]*"', f'description = "{name} for Final Forge (a language crate above the shell)"', s, count=1)
    s = s.replace('[lib]\nname = "forge_shell"', f'[lib]\nname = "forge_lang_{name}"')
    s = s.replace('forge-core = { path = "../core" }\n', 'forge-core = { path = "../../core" }\nstudio-shell = { path = "../../shell" }\n', 1)
    s = s.replace('path = "../.."', 'path = "../../.."')
    s = re.sub(r'"forge-core/(\w[\w-]*)"\]', r'"forge-core/\1", "forge-shell/\1"]', s)
    return s

def lib_rs(name, c, imports_block):
    lang_mods = "".join(f"    pub mod {m};\n" for m in c.get("lang_mods", []))
    lang_dirs = "".join(f"    pub mod {m};\n" for m in c.get("lang_dirs", []))
    ide_mods = "".join(f"        pub mod {m};\n" for m in c.get("ide_mods", []))
    feat_mods = "".join(f"            pub mod {m};\n" for m in c.get("feature_mods", []))
    reg_lang = "".join(f"    forge_shell::lang::register(&lang::{p});\n" for p in c.get("statics", []))
    reg_lang += "".join(f"    {s}\n" for s in c.get("register_extra", []))
    reg_feat = "".join(f"    forge_shell::designer::ide::features::register_feature_provider(|| vec![Box::new(designer::ide::features::{p})]);\n" for p in c.get("features", []))
    ide_imports = ide_imports_block() if c.get("ide_mods") else ""
    has_designer = bool(c.get("ide_mods") or c.get("feature_mods"))
    designer = ""
    if has_designer:
        designer = f'''
pub mod designer {{
    pub use forge_shell::designer::*;
    pub mod ide {{
        pub use forge_shell::designer::ide::*;
        // What `use super::*` found in ide.rs (its own imports) for the ide-level modules below.
{ide_imports}{ide_mods}        pub mod features {{
            pub use forge_shell::designer::ide::features::*;
            // What `use super::*` found in the shell's `features` module (its own imports) for the files below.
            #[allow(unused_imports)]
            use super::{{Ide, IdeCommand}};
{imports_block}{feat_mods}        }}
    }}
}}
'''
    shadows = "".join(
        f"\npub mod {s['module']} {{\n    pub use forge_shell::{s['module']}::*;\n" + "".join(f"    pub mod {m};\n" for m in s["mods"]) + "".join(f"    #[cfg(test)]\n    pub mod {m};\n" for m in s.get("test_mods", [])) + "}\n"
        for s in c.get("shadows", []))
    return f'''//! {name} in Final Forge, a language crate above the shell: the program calls [`register`] once at start.
//!
//! The paths inside are the ones the code had when it lived in the core and the shell (`crate::lang::...`,
//! `crate::designer::ide::features::...`): the modules below re-export the originals beside what is added here.

pub use forge_shell::*;

pub mod lang {{
    pub use forge_shell::lang::*;
{lang_mods}{lang_dirs}}}
{designer}{shadows}
/// Registers the language(s) and the IDE features of this crate. Idempotent.
pub fn register() {{
{reg_lang}{reg_feat}}}
'''

def ide_imports_block():
    ide = rd(IDE + "/shell/src/designer/ide.rs").split("\n")
    imps = [l for l in ide[22:41] if l.startswith("use ") and "super::" not in l]
    return "".join("        #[allow(unused_imports)]\n        " + l + "\n" for l in imps)

def imports_block():
    """What the language's feature files find through `use super::*` in the shell's `features` module: that module's own
    imports and the ones of ide.rs above it."""
    ide = rd(IDE + "/shell/src/designer/ide.rs").split("\n")
    imps = [l for l in ide[22:41] if l.startswith("use ") and "super::" not in l]
    feat = rd(IDE + "/shell/src/designer/ide/features.rs").split("\n")
    imps += [l for l in feat[:100] if l.startswith("use ") and "super::" not in l and l.endswith(";")]
    seen, out = set(), []
    for l in imps:
        if l not in seen: seen.add(l); out.append(l)
    return "".join("            #[allow(unused_imports)]\n            " + l + "\n" for l in out)

def split(name, c):
    crate = f"{IDE}/langs/{name}"
    for f in c.get("lang_files", []):
        move(f"{IDE}/core/src/lang/{f}", f"{crate}/src/lang/{f}")
    for f in c.get("lang_dirs", []):
        move(f"{IDE}/core/src/lang/{f}", f"{crate}/src/lang/{f}")
    for f in c.get("feature_files", []):
        move(f"{IDE}/shell/src/designer/ide/features/{f}", f"{crate}/src/designer/ide/features/{f}")
    for f in c.get("ide_files", []):
        move(f"{IDE}/shell/src/designer/ide/{f}", f"{crate}/src/designer/ide/{f}")
    wr(crate + "/Cargo.toml", cargo_toml(name))
    wr(crate + "/src/lib.rs", lib_rs(name, c, imports_block()))
    # drop the declarations from the core and the shell
    m = rd(IDE + "/core/src/lang/mod.rs")
    for mod in c.get("lang_mods", []) + c.get("lang_dirs", []):
        m = re.sub(r'(?m)^pub mod %s;\n' % re.escape(mod), "", m)
    wr(IDE + "/core/src/lang/mod.rs", m)
    f = rd(IDE + "/shell/src/designer/ide/features.rs")
    for mod in c.get("feature_mods", []):
        f = re.sub(r'(?m)^(pub )?mod %s;\n' % re.escape(mod), "", f)
    wr(IDE + "/shell/src/designer/ide/features.rs", f)
    i = rd(IDE + "/shell/src/designer/ide.rs")
    for mod in c.get("ide_mods", []):
        i = re.sub(r'(?m)^(pub )?mod %s;\n' % re.escape(mod), "", i)
    wr(IDE + "/shell/src/designer/ide.rs", i)

def gen_top(cfg):
    names = sorted(cfg)
    # top Cargo.toml dependency lines and feature forwarding
    t = rd(IDE + "/Cargo.toml")
    t = re.sub(r'(?m)^forge-lang-[\w-]+ = \{ path = "langs/[\w-]+" \}\n', "", t)
    t = t.replace('forge-shell = { path = "shell" }\n', 'forge-shell = { path = "shell" }\n' + "".join(f'forge-lang-{n} = {{ path = "langs/{n}" }}\n' for n in names), 1)
    for feat in ["prefer-gtk", "qt", "prefer-qt", "webview"]:
        t = re.sub(r'(?m)^(%s = \[.*?)(\])$' % re.escape(feat), lambda m: re.sub(r', "forge-lang-[\w-]+/' + re.escape(feat) + '"', "", m.group(1)) + "".join(f', "forge-lang-{n}/{feat}"' for n in names) + "]", t)
    wr(IDE + "/Cargo.toml", t)
    # workspace members
    r = rd(ROOT + "/Cargo.toml")
    members = '[".", "ide", "crates/forge-core", "crates/forge-shell"' + "".join(f', "crates/final-forge/langs/{n}"' for n in names) + "]"
    r = re.sub(r'(?m)^members = \[.*\]$', "members = " + members, r)
    r = re.sub(r'(?m)^default-members = \[.*\]$', "default-members = " + members, r)
    wr(ROOT + "/Cargo.toml", r)
    # top lib.rs
    lang_lines = "".join(f"    pub use forge_lang_{n}::lang::{{{', '.join(cfg[n].get('lang_mods', []) + cfg[n].get('lang_dirs', []))}}};\n" for n in names if cfg[n].get("lang_mods") or cfg[n].get("lang_dirs"))
    ide_lines = "".join(f"        pub use forge_lang_{n}::designer::ide::{{{', '.join(cfg[n]['ide_mods'])}}};\n" for n in names if cfg[n].get("ide_mods"))
    feat_lines = "".join(f"            pub use forge_lang_{n}::designer::ide::features::{{{', '.join(cfg[n]['feature_mods'])}}};\n" for n in names if cfg[n].get("feature_mods"))
    regs = "".join(f"    forge_lang_{n}::register();\n" for n in names)
    shadow_mods = {}
    for n in names:
        for s in cfg[n].get("shadows", []):
            shadow_mods.setdefault(s["module"], []).extend((n, m) for m in s["mods"])
    shadow_text = "".join(
        f"\n/// The `{mod}` module: the shell's, plus the parts of the languages in crates of their own.\npub mod {mod} {{\n    pub use forge_shell::{mod}::*;\n" + "".join(f"    pub use forge_lang_{n}::{mod}::{m};\n" for n, m in items) + "}\n"
        for mod, items in shadow_mods.items())
    wr(IDE + "/src/lib.rs", f'''//! Final Forge, the IDE of CCL.  The code lives in the `forge-core` and `forge-shell` crates and one crate per language
//! that has been split out (`forge-lang-*`); this crate re-exports all of it under the paths it always had
//! (`final_forge::designer::ide::Ide`, `final_forge::lang::haskell`, ...), registers the languages
//! ([`register_languages`]) and holds the `final-forge` program and the IDE's integration tests.  Applications never link
//! this crate; they take only `ccl`, statically.
//!
//! Generated parts: the `lang`/`designer` re-exports and `register_languages` come from `scripts/split/langs.json`
//! (`scripts/split/split_lang.py --top`).

pub use forge_shell::*;

/// The `lang` module: the core's, plus the languages in crates of their own.
pub mod lang {{
{lang_lines}    pub use forge_shell::lang::*;
}}

/// The `designer` module: the shell's, plus the modules of the languages in crates of their own.
pub mod designer {{
    pub use forge_shell::designer::*;
    pub mod ide {{
{ide_lines}        pub use forge_shell::designer::ide::*;
        pub mod features {{
{feat_lines}            pub use forge_shell::designer::ide::features::*;
        }}
    }}
}}

{shadow_text}
/// Registers the languages that live in crates of their own (and their IDE features).  Idempotent; the program calls it
/// first thing, and [`open_ide`] calls it for tests.
pub fn register_languages() {{
{regs}}}

/// `Ide::open` after [`register_languages`]: what tests and tools that open the IDE use.
pub fn open_ide(app: &mut ccl::app::App, path: Option<&str>) -> ccl::component::Handle<designer::ide::Ide> {{
    register_languages();
    designer::ide::Ide::open(app, path)
}}
''')

if __name__ == "__main__":
    cfg = json.load(open(CFG))
    if sys.argv[1] == "--top":
        gen_top(cfg)
    else:
        name = sys.argv[1]
        split(name, cfg[name]); gen_top(cfg)
