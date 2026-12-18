use super::*;
use ccl::stdctrls::Label;

impl StructuralFeature {
    pub(super) fn build(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(sheet) = ide.page(PAGE) else { return };
        let me = ide.component_id();
        let mut fields = Vec::new();
        for (caption, hint) in [
            (
                "Query",
                "Tree-sitter query; exactly one @match per result. Example: (identifier) @match",
            ),
            (
                "Replace",
                "Replacement template: ${capture} inserts captured source; $$ inserts a dollar. Empty text deletes matches.",
            ),
        ] {
            let row = app.create_control::<Panel>(Some(me), sheet.id());
            app[row].ctl.set_bounds(0, 0, 700, 30);
            app[row].ctl.set_align(Align::Top);
            app[row].bevel_outer = BevelKind::None;
            let label = app.create_control::<Label>(Some(me), row.id());
            app[label].ctl.set_bounds(0, 0, 72, 30);
            app[label].ctl.set_align(Align::Left);
            app[label].set_caption(caption);
            let edit = app.create_control::<Edit>(Some(me), row.id());
            app[edit].ctl.set_align(Align::Client);
            app[edit].ctl.set_hint(hint);
            app[edit].ctl.set_show_hint(true);
            app[edit].on_change.set(move |app, sender, _| {
                let id = sender.base().id();
                app.defer_until_back(id, move |app| {
                    with_feature::<StructuralFeature, _>(app, me, |f, _, app| f.field_edited(app));
                });
            });
            fields.push(edit);
        }
        self.query = fields.first().copied();
        self.replacement = fields.get(1).copied();
        if let Some(query) = self.query {
            app[query].set_text(RUST_QUERY);
        }
        if let Some(replacement) = self.replacement {
            app[replacement].set_text("new${args}");
        }
        let actions = app.create_control::<Panel>(Some(me), sheet.id());
        app[actions].ctl.set_bounds(0, 0, 700, 28);
        app[actions].ctl.set_align(Align::Top);
        app[actions].bevel_outer = BevelKind::None;
        for (caption, command, width) in [
            ("Search", SEARCH, 80),
            ("Preview Replace", PREVIEW, 130),
            ("Cancel", CANCEL, 80),
        ] {
            let button = app.create_control::<Button>(Some(me), actions.id());
            app[button].ctl.set_bounds(0, 0, width, 28);
            app[button].ctl.set_align(Align::Left);
            app[button].set_caption(caption);
            app[button].ctl.on_click.set(move |app, _, _| {
                with_feature::<StructuralFeature, _>(app, me, |f, ide, app| {
                    f.execute(ide, app, command)
                });
            });
        }
        let guide = app.create_control::<Label>(Some(me), actions.id());
        app[guide].ctl.set_align(Align::Client);
        app[guide].set_caption("Tree-sitter: @match selects a range; ${name} inserts a capture.");
        let note = app.create_control::<Label>(Some(me), sheet.id());
        app[note].ctl.set_bounds(0, 0, 700, 34);
        app[note].ctl.set_align(Align::Bottom);
        app[note].set_word_wrap(true);
        app[note].set_caption("Current file only. Rust call query prefilled; other languages use their own node names.");
        self.note = Some(note);
        let list = app.create_control::<ListBox>(Some(me), sheet.id());
        app[list].ctl.set_align(Align::Client);
        app[list].ctl.on_dbl_click.set(move |app, _, _| {
            with_feature::<StructuralFeature, _>(app, me, |f, ide, app| f.select_result(ide, app));
        });
        app[list].ctl.on_key_down.set(move |app, _, args| {
            if args.key == Some(VirtualKey::RETURN) {
                args.key = None;
                with_feature::<StructuralFeature, _>(app, me, |f, ide, app| {
                    f.select_result(ide, app)
                });
            }
        });
        self.list = Some(list);
    }
}
