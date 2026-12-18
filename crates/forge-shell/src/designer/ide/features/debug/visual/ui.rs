use super::*;

fn combo(
    app: &mut App,
    me: ComponentId,
    parent: ComponentId,
    left: i32,
    width: i32,
    values: &[&str],
) -> Handle<ComboBox> {
    let c = app.create_control::<ComboBox>(Some(me), parent);
    app[c].ctl.set_bounds(left, 3, width, 24);
    app[c].style = ComboBoxStyle::DropDownList;
    for value in values {
        app[c].items_mut().add(*value);
    }
    app[c].set_item_index(0);
    c
}

fn row(app: &mut App, me: ComponentId, parent: ComponentId) -> Handle<Panel> {
    let p = app.create_control::<Panel>(Some(me), parent);
    app[p].ctl.set_align(Align::Top);
    app[p].ctl.set_height(30);
    app[p].bevel_outer = BevelKind::None;
    p
}

impl DebugFeature {
    pub(in super::super) fn build_visual(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(sheet) = ide.page(PAGE_VISUAL) else {
            return;
        };
        let me = ide.me();
        let expression_row = row(app, me, sheet.id());
        let load = app.create_control::<Button>(Some(me), expression_row.id());
        app[load].ctl.set_align(Align::Right);
        app[load].ctl.set_width(72);
        app[load].set_caption("Load");
        let expression = app.create_control::<Edit>(Some(me), expression_row.id());
        app[expression].ctl.set_align(Align::Client);
        app[expression].set_text_hint("Variable or expression from the paused frame");
        app[expression].ctl.on_key_down.set(move |app, sender, a| {
            if a.key == Some(VirtualKey::RETURN) {
                a.key = None;
                let id = sender.base().id();
                app.defer_until_back(id, move |app| {
                    features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                        d.visual_load_input(ide, app)
                    });
                });
            }
        });
        app[load].on_click.set(move |app, sender, _| {
            let id = sender.base().id();
            app.defer_until_back(id, move |app| {
                features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                    d.visual_load_input(ide, app)
                });
            });
        });
        self.button_bar(
            app,
            me,
            sheet.id(),
            &[
                (
                    "Refresh",
                    "Reload the displayed value from the paused frame",
                    |d, ide, app| d.visual_refresh(ide, app),
                ),
                (
                    "Previous",
                    "Show the previous page of the collection",
                    |d, ide, app| d.visual_page(ide, app, false),
                ),
                (
                    "Next",
                    "Show the next page of the collection",
                    |d, ide, app| d.visual_page(ide, app, true),
                ),
                (
                    "Copy CSV",
                    "Copy the displayed table with column headings as CSV",
                    |d, _, app| d.copy_visual_csv(app),
                ),
            ],
        );
        let options = row(app, me, sheet.id());
        let mode = combo(
            app,
            me,
            options.id(),
            4,
            100,
            &["Table", "Plot", "Objects", "Image", "Comparison"],
        );
        let column = combo(app, me, options.id(), 112, 150, &["Value"]);
        self.install_snapshot_buttons(snapshot_controls::build(app, me, options.id()));
        app[column]
            .ctl
            .set_hint("Numeric column to plot; missing and nonnumeric values leave gaps.");
        let image_options = row(app, me, sheet.id());
        let label = app.create_control::<Label>(Some(me), image_options.id());
        app[label].set_caption("Pixels W x H:");
        app[label].ctl.set_position(5, 7);
        let width = app.create_control::<Edit>(Some(me), image_options.id());
        app[width].ctl.set_bounds(95, 3, 44, 24);
        app[width].set_text("16");
        let height = app.create_control::<Edit>(Some(me), image_options.id());
        app[height].ctl.set_bounds(145, 3, 44, 24);
        app[height].set_text("16");
        let format = combo(
            app,
            me,
            image_options.id(),
            195,
            86,
            &["Gray8", "RGB8", "RGBA8", "BGRA8"],
        );
        let zoom = combo(
            app,
            me,
            image_options.id(),
            287,
            65,
            &["Fit", "1x", "2x", "4x", "8x", "16x"],
        );
        let render = app.create_control::<Button>(Some(me), image_options.id());
        app[render].ctl.set_bounds(358, 3, 70, 24);
        app[render].set_caption("Render");
        app[render].on_click.set(move |app, sender, _| {
            let id = sender.base().id();
            app.defer_until_back(id, move |app| {
                features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                    d.visual_render_image(ide, app)
                });
            });
        });
        app[mode].on_change.set(move |app, sender, _| {
            let id = sender.base().id();
            app.defer_until_back(id, move |app| {
                features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                    // Comparison mode only displays saved data: never reload for it.
                    if d.reject_empty_comparison(app) || app[mode].item_index() == 4 {
                        d.render_visual(ide, app);
                        return;
                    }
                    if app[mode].item_index() != 3 && d.visual.count != PAGE_SIZE {
                        d.visual.count = PAGE_SIZE;
                        d.visual.start = 0;
                        if d.phase == Phase::Paused && d.visual.source.is_some() {
                            d.load_visual_page(ide, app);
                            return;
                        }
                    }
                    d.render_visual(ide, app);
                });
            });
        });
        app[column].on_change.set(move |app, sender, _| {
            let selected = sender
                .downcast_ref::<ComboBox>()
                .map(|c| c.text().to_string());
            let id = sender.base().id();
            app.defer_until_back(id, move |app| {
                features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                    d.visual.plot_column = selected;
                    d.render_visual(ide, app);
                });
            });
        });
        app[zoom].on_change.set(move |app, sender, _| {
            let id = sender.base().id();
            app.defer_until_back(id, move |app| {
                features::with_feature::<DebugFeature, _>(app, me, |d, ide, app| {
                    d.render_visual(ide, app)
                });
            });
        });
        let info = app.create_control::<Label>(Some(me), sheet.id());
        app[info].ctl.set_align(Align::Bottom);
        app[info].ctl.set_height(26);
        let grid = app.create_control::<StringGrid>(Some(me), sheet.id());
        app[grid].ctl.set_align(Align::Client);
        app[grid].set_fixed_cols(0);
        app[grid].set_fixed_rows(1);
        let plot = app.create_control::<PaintBox>(Some(me), sheet.id());
        app[plot].ctl_mut().set_align(Align::Client);
        let state = self.visual.render.clone();
        app[plot].on_paint_event.set(move |app, _, canvas, args| {
            let dark = app.get::<Ide>(me).is_some_and(Ide::dark_editors);
            render::plot(canvas, args, &state.borrow().points, dark);
        });
        let graph = app.create_control::<GraphView>(Some(me), sheet.id());
        app[graph].ctl_mut().set_align(Align::Client);
        app[graph].ctl_mut().on_resize.set(|app, sender, _| {
            if let Some(graph) = sender.downcast_mut::<GraphView>() {
                graph.fit(app);
            }
        });
        source::wire_graph_navigation(app, graph, me);
        let image_scroll = app.create_control::<ScrollBox>(Some(me), sheet.id());
        app[image_scroll].ctl.set_align(Align::Client);
        let image = app.create_control::<PaintBox>(Some(me), image_scroll.id());
        app[image].ctl_mut().set_align(Align::Client);
        let state = self.visual.render.clone();
        app[image].on_paint_event.set(move |_, _, canvas, args| {
            render::image(canvas, args, &state.borrow());
        });
        for (id, name) in [
            (expression.id(), "DebugVisualExpression"),
            (load.id(), "DebugVisualLoad"),
            (mode.id(), "DebugVisualMode"),
            (column.id(), "DebugVisualColumn"),
            (width.id(), "DebugVisualWidth"),
            (height.id(), "DebugVisualHeight"),
            (format.id(), "DebugVisualFormat"),
            (zoom.id(), "DebugVisualZoom"),
            (render.id(), "DebugVisualRender"),
            (grid.id(), "DebugVisualTable"),
            (graph.id(), "DebugVisualGraph"),
            (info.id(), "DebugVisualStatus"),
        ] {
            if let Some(control) = app.control_mut(id) {
                control.ctl_mut().base.set_name(name);
            }
        }
        self.visual.controls = Some(Controls {
            expression,
            mode,
            column,
            image_options,
            width,
            height,
            format,
            zoom,
            info,
            grid,
            plot,
            graph,
            image_scroll,
            image,
        });
        self.clear_visual(
            app,
            "Pause a program, then select a variable or enter an expression and Load.",
        );
        self.render_visual(ide, app);
    }
}
