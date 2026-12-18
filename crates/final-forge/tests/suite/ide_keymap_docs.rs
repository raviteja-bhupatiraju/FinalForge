//! The user guide's key tables match the key profiles shipped in `assets/keymaps`.

/// The docs table of Call Hierarchy keys is the profiles' own keys (the
/// IntelliJ map's differs from the menu's).
#[test]
fn the_docs_list_the_call_hierarchy_key_of_each_key_profile() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let docs = std::fs::read_to_string(root.join("docs/src/guides/model-views.markdown")).unwrap();
    let row = docs
        .lines()
        .find(|l| l.contains("(the menu's own key)"))
        .expect("the per-profile row");
    let cells: Vec<&str> = row.trim_matches('|').split('|').map(str::trim).collect();
    let plain = |c: &str| {
        c.replace("<kbd>", "")
            .replace("</kbd>", "")
            .replace(" (the menu's own key)", "")
            .replace(" <", " ")
            .replace(">+", "+")
            .replace("+<", "+")
            .replace(' ', "")
    };
    // delphi, eclipse, intellij, vscode, visualstudio: the order of the table.
    for (i, profile) in ["delphi", "eclipse", "intellij", "vscode", "visualstudio"]
        .iter()
        .enumerate()
    {
        let file = std::fs::read_to_string(
            root.join(format!("crates/final-forge/assets/keymaps/{profile}.keys")),
        )
        .unwrap();
        let key = file
            .lines()
            .find_map(|l| l.strip_prefix("CallHierarchy = "))
            // A profile that does not name it leaves the menu's own key.
            .unwrap_or("Shift+Alt+H");
        assert_eq!(
            plain(cells[i]).replace('+', ""),
            key.replace([' ', '+'], ""),
            "{profile}: {}",
            cells[i]
        );
    }
}
