use super::*;
use ccl::widgetsets::text::TextWidgetset;

pub(super) fn with_visual(f: impl FnOnce(&mut DebugFeature, &mut Ide, &mut App)) {
    let mut app = App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ));
    let ide = Ide::open(&mut app, None);
    app.show_form(ide);
    app.sync();
    features::with_feature::<DebugFeature, _>(&mut app, ide.id(), |d, ide, app| {
        d.phase = Phase::Paused;
        f(d, ide, app);
    })
    .unwrap();
}

pub(super) fn variable(name: &str, reference: i64) -> Variable {
    Variable {
        name: name.into(),
        value: name.into(),
        reference,
        type_name: None,
        evaluate_name: None,
        memory_reference: None,
        named_variables: None,
        indexed_variables: None,
    }
}

#[test]
fn unknown_indexed_total_does_not_disable_next_after_zero_named_count() {
    with_visual(|d, ide, app| {
        let mut source = variable("unknown", 1);
        source.named_variables = Some(0);
        d.visual.source = Some(source);
        d.visual.count = PAGE_SIZE;
        d.load_visual_page(ide, app);
        d.visual_variables(
            ide,
            app,
            d.next_tag,
            (0..PAGE_SIZE)
                .map(|n| variable(&n.to_string(), 0))
                .collect(),
        );
        d.visual_page(ide, app, true);
        d.visual_variables(ide, app, d.next_tag, vec![variable("128", 0)]);
        let grid = d.visual.controls.unwrap().grid;
        assert_eq!(app[grid].cell(0, 1), "128");
        assert_eq!(app[grid].row_count(), 2);
    });
}

#[test]
fn oversized_root_and_field_replies_are_errors_and_refresh_can_retry() {
    for child in [false, true] {
        with_visual(|d, ide, app| {
            d.visual.source = Some(variable("root", 1));
            d.visual.count = PAGE_SIZE;
            d.load_visual_page(ide, app);
            if child {
                d.visual_variables(ide, app, d.next_tag, vec![variable("row", 2)]);
            }
            let limit = if child { MAX_FIELDS + 1 } else { PAGE_SIZE };
            d.visual_variables(
                ide,
                app,
                d.next_tag,
                (0..=limit).map(|n| variable(&n.to_string(), 0)).collect(),
            );
            assert!(
                !app[d.visual.controls.unwrap().info]
                    .caption()
                    .contains(" | rows "),
                "oversized reply must not masquerade as a valid page"
            );
            assert!(
                app[d.visual.controls.unwrap().info]
                    .caption()
                    .contains("exceeded")
            );
            d.load_visual_page(ide, app);
            d.visual_variables(ide, app, d.next_tag, vec![variable("recovered", 0)]);
            assert!(
                app[d.visual.controls.unwrap().info]
                    .caption()
                    .contains(" | rows ")
            );
            assert_eq!(app[d.visual.controls.unwrap().grid].cell(0, 1), "recovered");
        });
    }
}

#[test]
fn assignment_reply_clears_snapshot_without_adapter_invalidation_event() {
    with_visual(|d, ide, app| {
        d.locals_variables(ide, app, None, &[variable("x", 0)]);
        let node = d.local_node("x").unwrap();
        d.visual.source = Some(variable("x", 0));
        d.load_visual_page(ide, app);
        let grid = d.visual.controls.unwrap().grid;
        assert_eq!(app[grid].row_count(), 2);
        let tag = d.tag(Tag::SetValue {
            pane: Pane::Locals,
            node,
            name: "x".into(),
            type_name: None,
            old: "x".into(),
        });
        d.value_set(ide, app, tag, Ok(variable("7", 0)));
        assert_eq!(app[grid].row_count(), 1);
        assert!(
            !app[d.visual.controls.unwrap().info]
                .caption()
                .contains(" | rows ")
        );
    });
}
