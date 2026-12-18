#!/usr/bin/env python3
"""Moves a group of IDE features out of forge-shell into a crate of their own above the shell.

  split_feat.py <group> <module>...      e.g.  split_feat.py db dbexplorer dbdesigner qbe

The crate is `crates/forge-feat-<group>`.  Like the language crates (`split_lang.py`), it keeps the module paths the code
had (`crate::designer::ide::features::<module>`) through shadow modules that re-export the shell's, so the moved files'
`super::` and `crate::` paths keep working.  Mechanical parts only: it moves `features/<module>.rs` (and the folder of
the same name), writes Cargo.toml and lib.rs (with `register()`), and removes the module declarations and the
`builtin_features` entries from the shell.  What the compiler then reports (a private item of the shell that the crate
needs, a call from the shell into a moved feature) is fixed by hand.  The top crate (`final-forge`) is updated by hand
too: its lib.rs re-exports the modules and `register_languages` calls `forge_feat_<group>::register()`.
"""
import os, re, sys

ROOT = "C:/code/FinalForge"
SHELL = ROOT + "/crates/forge-shell"
FEATS = SHELL + "/src/designer/ide/features"


def rd(p): return open(p, encoding="utf-8", newline="").read()


def wr(p, t):
    os.makedirs(os.path.dirname(p), exist_ok=True)
    open(p, "w", encoding="utf-8", newline="").write(t)


INC = re.compile(r'(include_(?:str|bytes)!\(\s*(?:concat!\(\s*)?)"([^"]+)"')


def move(old, new):
    """Moves a file or folder, recomputing relative include paths."""
    if os.path.isdir(old):
        for dp, _, fs in os.walk(old):
            for f in fs:
                o = os.path.join(dp, f)
                move(o, os.path.join(new, os.path.relpath(o, old)))
        for dp, _, _ in sorted(os.walk(old), key=lambda x: -len(x[0])):
            try: os.rmdir(dp)
            except OSError: pass
        return
    if not old.endswith(".rs"):
        os.makedirs(os.path.dirname(new), exist_ok=True)
        open(new, "wb").write(open(old, "rb").read()); os.remove(old); return
    t = rd(old)

    def fix(m):
        p = m.group(2)
        if not p.startswith(".."): return m.group(0)
        target = os.path.normpath(os.path.join(os.path.dirname(old), p))
        np_ = os.path.relpath(target, os.path.dirname(new)).replace(os.sep, "/")
        if p.endswith("/") and not np_.endswith("/"): np_ += "/"
        return m.group(1) + '"' + np_ + '"'
    wr(new, INC.sub(fix, t)); os.remove(old)


def top_imports(lines, limit):
    lines = [l.rstrip() for l in lines[:limit]]
    return [l for l in lines if l.startswith("use ") and "super::" not in l and l.endswith(";")]


def imports_block():
    """What the moved files find through `use super::*` in the shell's `features` module: its own imports and ide.rs's."""
    ide = rd(SHELL + "/src/designer/ide.rs").split("\n")
    feat = rd(FEATS + ".rs").split("\n")
    imps = top_imports(ide, 60) + top_imports(feat, 100)
    seen, out = set(), []
    for l in imps:
        if l not in seen: seen.add(l); out.append(l)
    return "".join("            #[allow(unused_imports)]\n            " + l + "\n" for l in out)


def main():
    group, mods = sys.argv[1], sys.argv[2:]
    name = f"forge-feat-{group}"
    crate = f"{ROOT}/crates/{name}"
    feat_rs = rd(FEATS + ".rs")
    nl = "\r\n" if "\r\n" in feat_rs else "\n"
    feat_rs = feat_rs.replace("\r\n", "\n")
    # the constructor expressions, from builtin_features
    ctors = []
    for m in mods:
        pat = re.compile(r'(?m)^[ \t]*Box::new\(' + re.escape(m) + r'::([^\n]*)\),[ \t]*\n')
        found = pat.findall(feat_rs)
        ctors += [f"{m}::{c}" for c in found]
        feat_rs = pat.sub("", feat_rs)
        feat_rs, n = re.subn(r'(?m)^(pub )?mod ' + re.escape(m) + r';\n', "", feat_rs)
        assert n == 1, f"no `mod {m};` in features.rs"
    imports = imports_block()  # before the shell's text changes: the imports do not
    for m in mods:
        if os.path.isfile(f"{FEATS}/{m}.rs"): move(f"{FEATS}/{m}.rs", f"{crate}/src/designer/ide/features/{m}.rs")
        if os.path.isdir(f"{FEATS}/{m}"): move(f"{FEATS}/{m}", f"{crate}/src/designer/ide/features/{m}")
    wr(FEATS + ".rs", feat_rs.replace("\n", nl))
    cargo = rd(SHELL + "/Cargo.toml").replace("\r\n", "\n")
    cargo = cargo.replace('name = "forge-shell"', f'name = "{name}"', 1)
    cargo = re.sub(r'description = "[^"]*"', f'description = "The {group} features of Final Forge\'s IDE (a crate above the shell)"', cargo, count=1)
    cargo = cargo.replace('forge-core = { path = "../forge-core" }\n', 'forge-core = { path = "../forge-core" }\nforge-shell = { path = "../forge-shell" }\n', 1)
    cargo = cargo.replace('[lib]\nname = "forge_shell"', f'[lib]\nname = "forge_feat_{group}"')
    cargo = re.sub(r'"forge-core/(\w[\w-]*)"\]', r'"forge-core/\1", "forge-shell/\1"]', cargo)
    wr(crate + "/Cargo.toml", cargo)
    feat_mods = "".join(f"            pub mod {m};\n" for m in mods)
    regs = "".join(f"        Box::new(designer::ide::features::{c}),\n" for c in ctors)
    wr(crate + "/src/lib.rs", f'''//! The {group} features of Final Forge's IDE, a crate above the shell: the program calls [`register`] once at start.
//!
//! The paths inside are the ones the code had when it lived in the shell (`crate::designer::ide::features::...`): the
//! modules below re-export the shell's beside what is added here.

pub use forge_shell::*;

pub mod designer {{
    pub use forge_shell::designer::*;
    pub mod ide {{
        pub use forge_shell::designer::ide::*;
        pub mod features {{
            pub use forge_shell::designer::ide::features::*;
            // What `use super::*` found in the shell's `features` module (its own imports) for the files below.
            #[allow(unused_imports)]
            use super::*;
{imports}{feat_mods}        }}
    }}
}}

/// Registers the IDE features of this crate.  Idempotent.
pub fn register() {{
    forge_shell::designer::ide::features::register_feature_provider(|| {{
        vec![
{regs.replace("        Box", "            Box")}        ]
    }});
}}
''')
    r = rd(ROOT + "/Cargo.toml")
    if f"crates/{name}" not in r:
        r = r.replace('"crates/forge-shell",', f'"crates/forge-shell", "crates/{name}",')
        wr(ROOT + "/Cargo.toml", r)
    print("moved", mods, "->", crate)
    print("features:", ctors)


main()
