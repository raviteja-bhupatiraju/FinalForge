//! Tests of the language-server session.

use super::*;

#[cfg(test)]
mod component_first_tests {
    use super::*;

    fn method(label: &str) -> lt::CompletionItem {
        lt::CompletionItem {
            label: label.into(),
            kind: Some(lt::CompletionItemKind::METHOD),
            sort_text: Some("7ffffff6".into()),
            ..Default::default()
        }
    }

    #[test]
    fn a_forms_components_go_before_the_apps_own_methods() {
        let rs = Path::new("src/unit1.rs");
        assert_eq!(
            component_first(rs, &method("Button1()")).as_deref(),
            Some("0Button1")
        );
        assert_eq!(
            component_first(rs, &method("Memo_2()")).as_deref(),
            Some("0Memo_2")
        );
        // Rust's own methods, fields, functions with arguments and other languages' items are left to the server.
        assert_eq!(component_first(rs, &method("create(…)")), None);
        assert_eq!(component_first(rs, &method("with_taken_as()")), None);
        assert_eq!(component_first(rs, &method("Open(…)")), None);
        let field = lt::CompletionItem {
            kind: Some(lt::CompletionItemKind::FIELD),
            ..method("Name()")
        };
        assert_eq!(component_first(rs, &field), None);
        assert_eq!(
            component_first(Path::new("Program.cs"), &method("Button1()")),
            None
        );
    }
}

#[cfg(test)]
mod label_tests {
    use super::*;
    use crate::lsp::Encoding;

    #[test]
    fn signature_label_offsets_convert_from_utf16() {
        // "😀" is two UTF-16 units but one char.
        let label = "fn f(😀: u8, b: u8)";
        let a = label.find("b:").unwrap();
        let units_a = label[..a].encode_utf16().count() as u32;
        assert_eq!(
            label_range(label, units_a, units_a + 5, Encoding::Utf16),
            (label[..a].chars().count(), label[..a].chars().count() + 5)
        );
        let bytes_a = a as u32;
        assert_eq!(
            label_range(label, bytes_a, bytes_a + 5, Encoding::Utf8),
            (label[..a].chars().count(), label[..a].chars().count() + 5)
        );
        assert_eq!(label_range(label, 3, 5, Encoding::Utf32), (3, 5));
    }
}

#[cfg(test)]
mod preview_tests {
    use super::*;

    // `lsp_types` keys its changes by `Uri` (interior caching clippy cannot see through).
    #[allow(clippy::mutable_key_type)]
    fn edit(files: &[(&str, usize)]) -> lt::WorkspaceEdit {
        let mut changes = HashMap::new();
        for (name, n) in files {
            let uri: lt::Uri = format!("file:///proj/src/{name}").parse().unwrap();
            let edits = (0..*n)
                .map(|i| lt::TextEdit {
                    range: lt::Range::new(
                        lt::Position::new(i as u32, 0),
                        lt::Position::new(i as u32, 1),
                    ),
                    new_text: "x".into(),
                })
                .collect();
            changes.insert(uri, edits);
        }
        lt::WorkspaceEdit {
            changes: Some(changes),
            ..Default::default()
        }
    }

    #[test]
    fn a_rename_in_one_file_is_not_previewed_and_one_over_files_lists_them() {
        assert_eq!(rename_preview_text(&edit(&[("a.rs", 4)])), None);
        let text = rename_preview_text(&edit(&[("a.rs", 4), ("b.rs", 2)])).unwrap();
        assert!(text.contains("6 place(s) in 2 files"), "{text}");
        assert!(
            text.contains("a.rs: 4") && text.contains("b.rs: 2"),
            "{text}"
        );
        assert!(text.contains("Apply the rename?"));
        let many: Vec<(String, usize)> = (0..15).map(|i| (format!("f{i}.rs"), 1)).collect();
        let many: Vec<(&str, usize)> = many.iter().map(|(n, c)| (n.as_str(), *c)).collect();
        assert!(
            rename_preview_text(&edit(&many))
                .unwrap()
                .contains("and 3 more files")
        );
    }
}

#[cfg(test)]
mod format_type_tests {
    use super::*;

    #[test]
    fn the_trigger_characters_are_the_servers_first_and_more() {
        let caps = lt::ServerCapabilities {
            document_on_type_formatting_provider: Some(lt::DocumentOnTypeFormattingOptions {
                first_trigger_character: "=".into(),
                more_trigger_character: Some(vec![".".into(), "{".into()]),
            }),
            ..Default::default()
        };
        assert_eq!(on_type_triggers(Some(&caps)), ['=', '.', '{']);
        assert!(on_type_triggers(Some(&lt::ServerCapabilities::default())).is_empty());
        assert!(on_type_triggers(None).is_empty());
    }
}

#[test]
fn editor_diagnostics_carry_related_locations() {
    let d: lt::Diagnostic = serde_json::from_value(serde_json::json!({
        "range": {"start": {"line": 3, "character": 0}, "end": {"line": 3, "character": 2}},
        "message": "borrow of moved value: `v`",
        "code": "E0382",
        "source": "rustc",
        "relatedInformation": [
            {"location": {"uri": "file:///C:/p/src/main.rs",
                "range": {"start": {"line": 2, "character": 8}, "end": {"line": 2, "character": 10}}},
             "message": "value moved here"},
            {"location": {"uri": "file:///C:/p/src/lib.rs",
                "range": {"start": {"line": 5, "character": 0}, "end": {"line": 5, "character": 3}}},
             "message": "defined here"}
        ]
    }))
    .unwrap();
    let path = |u: &str| crate::lsp::uri_to_path(&u.parse::<lt::Uri>().unwrap()).unwrap();
    let main = path("file:///C:/p/src/main.rs");
    let conv = |_: &Path, r: lt::Range| {
        TextRange::new(
            TextPos::new(r.start.line as usize, r.start.character as usize),
            TextPos::new(r.end.line as usize, r.end.character as usize),
        )
    };
    let e = super::sync::editor_diagnostic(&d, &main, &conv);
    assert_eq!(e.code.as_deref(), Some("E0382"));
    assert_eq!(e.related.len(), 2);
    assert_eq!(e.related[0].file, None);
    assert_eq!(e.related[0].range, TextRange::on_line(2, 8, 10));
    assert_eq!(e.related[0].message, "value moved here");
    assert_eq!(e.related[1].file, Some(path("file:///C:/p/src/lib.rs")));
}
