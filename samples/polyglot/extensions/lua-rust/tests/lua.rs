//! `cargo test` runs tests/test.lua with a Lua interpreter of the version
//! the module is built for (5.4, or 5.5 with `--no-default-features
//! --features lua55`) against the module cargo built for the tests
//! (skipped, with a message, when there is none: set LUA to its path).

use std::path::PathBuf;
use std::process::Command;

/// The version of Lua the module is built for (its feature).
const VERSION: &str = if cfg!(feature = "lua55") { "5.5" } else { "5.4" };

/// The interpreter of that version: $LUA, else lua5.x, lua5x or lua when
/// it is that version.
fn interpreter() -> Option<String> {
    if let Ok(lua) = std::env::var("LUA") {
        return Some(lua);
    }
    [format!("lua{VERSION}"), format!("lua{}", VERSION.replace('.', "")), "lua".into()].into_iter().find(|p| {
        Command::new(p).arg("-v").output().is_ok_and(|o| {
            let version = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
            version.contains(&format!("Lua {VERSION}"))
        })
    })
}

#[test]
fn lua_tests() {
    let Some(lua) = interpreter() else {
        let other = if VERSION == "5.4" { "--no-default-features --features lua55" } else { "(the default features)" };
        eprintln!("no Lua {VERSION} interpreter found (set LUA): tests/test.lua skipped; for the other Lua, cargo test {other}");
        return;
    };
    // The test runs from target/<profile>/deps, where cargo built the
    // library for it (`cargo build` puts it in target/<profile>).
    let deps: PathBuf = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
    let file = format!("{}lua_rust{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
    let built = [deps.join(&file), deps.parent().unwrap().join(&file)].into_iter().find(|p| p.exists()).expect("the library was not built");
    // Lua looks for `lua_rust.so` (lua_rust.dll on Windows): the library under the
    // name `require` asks for, in a folder of its own.
    let ext = if cfg!(windows) { "dll" } else { "so" };
    let modules = deps.join("lua-modules");
    std::fs::create_dir_all(&modules).unwrap();
    std::fs::copy(&built, modules.join(format!("lua_rust.{ext}"))).unwrap();
    let cpath = format!("{}/?.{ext};;", modules.display());
    let status = Command::new(&lua).arg("tests/test.lua").current_dir(env!("CARGO_MANIFEST_DIR")).env("LUA_CPATH", cpath).status().unwrap();
    assert!(status.success(), "tests/test.lua failed");
}
