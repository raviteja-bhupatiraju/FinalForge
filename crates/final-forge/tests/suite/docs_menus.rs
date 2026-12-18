//! The help's menu reference and keyboard-shortcut tables come from `docs/gen/menus.tsv`, which this
//! test writes from the IDE's real menu bar (the registry the menus are built from, the features'
//! commands included).  It fails when the menus change and the file was not made again:
//! `FF_UPDATE_MENUS=1 cargo nextest run -p final-forge docs_menus` rewrites it.

use std::path::{Path, PathBuf};

use ccl::menus::MenuItem;
use ccl::prelude::*;
use ccl::widgetset::NoGui;
use final_forge::designer::ide::Ide;
use final_forge::designer::ide::catalog::CatalogAction;

const HEADER: &str = "# The IDE's menus, from its menu bar (final-forge test docs_menus; FF_UPDATE_MENUS=1 writes it).\n# menu\tcaption\tdefault key\tcommand id (a row with caption - is a separator)\n";

fn tsv_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/gen/menus.tsv")
}

/// One row per menu item, in menu order: the menus above it, its caption, default key and id.
fn rows(app: &App, ide: Handle<Ide>) -> Vec<String> {
    let i = &app[ide];
    let ids: Vec<(ComponentId, String, String)> = i
        .commands
        .iter()
        .filter_map(|c| {
            let item = c.item?;
            let id = i
                .command_catalog(app)
                .into_iter()
                .find(|e| e.action == CatalogAction::Command(c.cmd))
                .map(|e| e.id)?;
            Some((item, id, c.default.to_string()))
        })
        .collect();
    let mut out = Vec::new();
    let bar = i.form.menu().expect("the IDE has a menu bar");
    for top in app.menu_items(bar) {
        walk(app, top, &mut Vec::new(), &ids, &mut out);
    }
    // A separator is kept only between two items of the same menu.
    let menu_of = |l: &str| l.split('\t').next().unwrap_or_default().to_string();
    (0..out.len())
        .filter(|&k| {
            !out[k].contains("\t-\t")
                || out
                    .get(k + 1)
                    .is_some_and(|n| menu_of(n) == menu_of(&out[k]))
        })
        .map(|k| out[k].clone())
        .collect()
}

fn plain(caption: &str) -> String {
    ccl::menus::strip_accel(caption.split('\t').next().unwrap_or_default())
}

fn walk(
    app: &App,
    item: ComponentId,
    path: &mut Vec<String>,
    ids: &[(ComponentId, String, String)],
    out: &mut Vec<String>,
) {
    let Some(m) = app.get::<MenuItem>(item) else {
        return;
    };
    if !m.visible() {
        return;
    }
    let children = app.menu_items(item);
    if !children.is_empty() || path.is_empty() {
        path.push(plain(m.caption()));
        for c in children {
            walk(app, c, path, ids, out);
        }
        path.pop();
        return;
    }
    let menu = path.join(" > ");
    if m.is_separator() {
        if out
            .last()
            .is_some_and(|l: &String| l.starts_with(&format!("{menu}\t")) && !l.contains("\t-\t"))
        {
            out.push(format!("{menu}\t-\t\t"));
        }
        return;
    }
    let (id, key) = ids
        .iter()
        .find(|(i, _, _)| *i == item)
        .map(|(_, id, key)| (id.as_str(), key.as_str()))
        .unwrap_or(("", ""));
    out.push(format!("{menu}\t{}\t{key}\t{id}", plain(m.caption())));
}

#[test]
fn the_menu_reference_file_matches_the_menu_bar() {
    let dir = std::env::temp_dir().join(format!("ff_docs_menus_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    final_forge::designer::ide::features::set_extra_features(None);
    final_forge::register_languages();
    let mut app = App::new(Box::new(NoGui::pixel()));
    let ide = final_forge::open_ide(&mut app, None);
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.use_settings_file(app, dir.join("settings.txt"))
    });
    app.sync();
    let text = format!("{HEADER}{}\n", rows(&app, ide).join("\n"));
    let _ = std::fs::remove_dir_all(&dir);
    let path = tsv_path();
    if std::env::var_os("FF_UPDATE_MENUS").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let changed: Vec<&str> = text
        .lines()
        .filter(|l| !old.lines().any(|o| o == *l))
        .chain(old.lines().filter(|o| !text.lines().any(|l| l == *o)))
        .take(10)
        .collect();
    assert!(
        old == text,
        "docs/gen/menus.tsv is out of date (FF_UPDATE_MENUS=1 makes it again); rows that differ: {changed:?}"
    );
}
