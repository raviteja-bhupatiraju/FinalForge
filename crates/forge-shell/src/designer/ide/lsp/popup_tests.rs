use super::*;
use ccl::widgetsets::text::TextWidgetset;

struct Fixture {
    app: App,
    ide: Handle<Ide>,
    primary: Handle<CodeEdit>,
    secondary: Handle<CodeEdit>,
}

fn fixture() -> Fixture {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = Ide::open(&mut app, None);
    app.show_form(ide);
    app.sync();
    let path = std::env::temp_dir().join("forge-popup-response-fixture.rs");
    let (primary, secondary) = app
        .with_taken_as::<Ide, _>(ide, |app, ide| {
            let i = ide.new_doc(
                app,
                &path,
                crate::designer::textfile::decode(b"fn f(value: u8) {}\n"),
            );
            let primary = ide.docs[i].editor;
            ide.split_editor(app, i, false);
            let secondary = ide
                .docs
                .iter()
                .find(|d| d.path == path && d.editor != primary)
                .unwrap()
                .editor;
            (primary, secondary)
        })
        .unwrap();
    Fixture {
        app,
        ide,
        primary,
        secondary,
    }
}

#[test]
fn hover_response_targets_the_requesting_split_view() {
    let mut f = fixture();
    let pending = Pending::Hover {
        origin: f.app[f.ide]
            .request_origin(&f.app, f.secondary.id(), TextPos::new(0, 3))
            .unwrap(),
    };
    f.app.with_taken_as::<Ide, _>(f.ide, |app, ide| {
        ide.lsp_response(
            app,
            pending,
            serde_json::json!({"contents": {"kind": "markdown", "value": "secondary hover"}}),
        );
    });
    assert!(f.app[f.secondary].hover_visible());
    assert!(!f.app[f.primary].hover_visible());
}

#[test]
fn signature_response_targets_the_requesting_split_view() {
    let mut f = fixture();
    let pending = Pending::Signature {
        origin: f.app[f.ide]
            .request_origin(&f.app, f.secondary.id(), f.app[f.secondary].caret())
            .unwrap(),
    };
    f.app.with_taken_as::<Ide, _>(f.ide, |app, ide| {
        ide.lsp_response(
            app,
            pending,
            serde_json::json!({"signatures": [{"label": "f(value: u8)"}]}),
        );
    });
    assert!(f.app[f.secondary].signature_visible());
    assert!(!f.app[f.primary].signature_visible());
}

#[test]
fn popup_responses_reject_changed_or_closed_source_views() {
    for signature in [false, true] {
        for close in [false, true] {
            let mut f = fixture();
            let origin = f.app[f.ide]
                .request_origin(&f.app, f.secondary.id(), f.app[f.secondary].caret())
                .unwrap();
            if close {
                f.app.with_taken_as::<Ide, _>(f.ide, |app, ide| {
                    let i = ide.doc_of_editor(f.secondary.id()).unwrap();
                    assert!(ide.close_doc(app, i, false));
                    let i = ide.doc_of_editor(f.primary.id()).unwrap();
                    ide.split_editor(app, i, false);
                });
            } else {
                f.app[f.secondary].set_text("changed");
            }
            let pending = if signature {
                Pending::Signature { origin }
            } else {
                Pending::Hover { origin }
            };
            let response = if signature {
                serde_json::json!({"signatures": [{"label": "f(value: u8)"}]})
            } else {
                serde_json::json!({"contents": {"kind": "markdown", "value": "stale hover"}})
            };
            f.app.with_taken_as::<Ide, _>(f.ide, |app, ide| {
                ide.lsp_response(app, pending, response)
            });
            for doc in &f.app[f.ide].docs {
                assert!(
                    !f.app[doc.editor].hover_visible(),
                    "closed={close}, signature={signature}"
                );
                assert!(
                    !f.app[doc.editor].signature_visible(),
                    "closed={close}, signature={signature}"
                );
            }
        }
    }
}

#[test]
fn signature_response_is_ignored_after_the_caret_moves() {
    let mut f = fixture();
    let origin = f.app[f.ide]
        .request_origin(&f.app, f.secondary.id(), f.app[f.secondary].caret())
        .unwrap();
    f.app[f.secondary].set_caret(TextPos::new(0, 8), false);
    f.app.with_taken_as::<Ide, _>(f.ide, |app, ide| {
        ide.lsp_response(
            app,
            Pending::Signature { origin },
            serde_json::json!({"signatures": [{"label": "f(value: u8)"}]}),
        );
    });
    assert!(!f.app[f.secondary].signature_visible());
}

#[test]
fn definition_response_after_source_close_does_not_switch_to_designer() {
    let mut f = fixture();
    let origin = f.app[f.ide]
        .request_origin(&f.app, f.secondary.id(), f.app[f.secondary].caret())
        .unwrap();
    let pending = Pending::Definition {
        origin,
        toggle: true,
    };
    f.app.with_taken_as::<Ide, _>(f.ide, |app, ide| {
        let i = ide.doc_of_editor(f.secondary.id()).unwrap();
        assert!(ide.close_doc(app, i, false));
        let i = ide.doc_of_editor(f.primary.id()).unwrap();
        let path = ide.docs[i].path.clone();
        assert!(ide.open_file(app, &path, None));
        assert!(ide.active_doc(app).is_some());
        ide.lsp_response(app, pending, serde_json::Value::Null);
        assert!(ide.active_doc(app).is_some());
    });
}

#[test]
fn escape_cancels_popup_replies_that_have_not_arrived() {
    for signature in [false, true] {
        let mut f = fixture();
        let origin = f.app[f.ide]
            .request_origin(&f.app, f.secondary.id(), f.app[f.secondary].caret())
            .unwrap();
        f.app.key_down(VirtualKey::ESCAPE, ShiftState::default());
        let pending = if signature {
            Pending::Signature { origin }
        } else {
            Pending::Hover { origin }
        };
        let response = if signature {
            serde_json::json!({"signatures": [{"label": "f(value: u8)"}]})
        } else {
            serde_json::json!({"contents": "late hover"})
        };
        f.app
            .with_taken_as::<Ide, _>(f.ide, |app, ide| ide.lsp_response(app, pending, response));
        assert!(!f.app[f.secondary].hover_visible());
        assert!(!f.app[f.secondary].signature_visible());
    }
}

#[test]
fn hidden_source_views_do_not_receive_popups() {
    let mut f = fixture();
    let origin = f.app[f.ide]
        .request_origin(&f.app, f.secondary.id(), TextPos::new(0, 3))
        .unwrap();
    f.app.with_taken_as::<Ide, _>(f.ide, |app, ide| {
        let path = std::env::temp_dir().join("forge-popup-other-fixture.rs");
        ide.new_doc(
            app,
            &path,
            crate::designer::textfile::decode(b"fn other() {}"),
        );
        assert!(ide.open_file(app, &path, None));
        ide.lsp_response(
            app,
            Pending::Hover { origin },
            serde_json::json!({"contents": "hidden hover"}),
        );
    });
    assert!(!f.app[f.secondary].hover_visible());
    assert!(!f.app[f.primary].hover_visible());
}

#[test]
fn a_current_definition_can_still_toggle_to_the_designer() {
    let mut f = fixture();
    let origin = f.app[f.ide]
        .request_origin(&f.app, f.secondary.id(), f.app[f.secondary].caret())
        .unwrap();
    f.app.with_taken_as::<Ide, _>(f.ide, |app, ide| {
        assert!(ide.active_doc(app).is_some());
        ide.lsp_response(
            app,
            Pending::Definition {
                origin,
                toggle: true,
            },
            serde_json::Value::Null,
        );
        assert!(ide.active_doc(app).is_none());
    });
}
