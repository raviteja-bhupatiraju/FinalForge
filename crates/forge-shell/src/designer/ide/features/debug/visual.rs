pub mod data;
mod render;
mod requests;
mod snapshot;
mod snapshot_controls;
mod snapshot_data;
mod source;
mod ui;
mod view;

use super::*;
use ccl::controls::ControlAccess;
use ccl::extctrls::PaintBox;
use ccl::forms::ScrollBox;
use ccl::graphview::{GraphEdge, GraphEdgeKind, GraphNode, GraphRow, GraphView};
use ccl::grids::StringGrid;
use ccl::stdctrls::{Button, ComboBox, ComboBoxStyle, Label};
use data::{MAX_FIELDS, PAGE_SIZE, PixelFormat, Table};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default)]
pub struct Visualizer {
    controls: Option<Controls>,
    source: Option<Variable>,
    source_expression: Option<String>,
    request: u64,
    epoch: u64,
    start: u64,
    count: u64,
    pending: usize,
    vars: Vec<Variable>,
    fields: HashMap<usize, Vec<Variable>>,
    table: Table,
    plot_column: Option<String>,
    graph_targets: HashMap<String, Variable>,
    error: Option<String>,
    render: Rc<RefCell<render::Drawing>>,
    snapshot: snapshot::State,
}

#[derive(Clone, Copy)]
struct Controls {
    expression: Handle<Edit>,
    mode: Handle<ComboBox>,
    column: Handle<ComboBox>,
    image_options: Handle<Panel>,
    width: Handle<Edit>,
    height: Handle<Edit>,
    format: Handle<ComboBox>,
    zoom: Handle<ComboBox>,
    info: Handle<Label>,
    grid: Handle<StringGrid>,
    plot: Handle<PaintBox>,
    graph: Handle<GraphView>,
    image_scroll: Handle<ScrollBox>,
    image: Handle<PaintBox>,
}

impl DebugFeature {
    fn image_format(&self, app: &App) -> PixelFormat {
        match self.visual.controls.map(|c| app[c.format].item_index()) {
            Some(1) => PixelFormat::Rgb,
            Some(2) => PixelFormat::Rgba,
            Some(3) => PixelFormat::Bgra,
            _ => PixelFormat::Gray,
        }
    }

    fn image_dimensions(&self, app: &App) -> Result<(usize, usize), String> {
        let c = self.visual.controls.ok_or("Visualizer is closed.")?;
        let width = app[c.width]
            .text()
            .parse()
            .map_err(|_| "Width must be an integer.")?;
        let height = app[c.height]
            .text()
            .parse()
            .map_err(|_| "Height must be an integer.")?;
        data::image_bytes(width, height, self.image_format(app))?;
        Ok((width, height))
    }

    fn visual_render_image(&mut self, ide: &mut Ide, app: &mut App) {
        let size = self
            .image_dimensions(app)
            .and_then(|(w, h)| data::image_bytes(w, h, self.image_format(app)));
        match size {
            Ok(size) if self.phase == Phase::Paused && self.visual.source.is_some() => {
                self.visual.count = size as u64;
                self.visual.start = 0;
                self.load_visual_page(ide, app);
            }
            Ok(_) => {
                self.visual.error =
                    Some("Pause a program and load a byte collection first.".into());
                self.render_visual(ide, app);
            }
            Err(message) => {
                self.visual.error = Some(message);
                self.render_visual(ide, app);
            }
        }
    }

    pub(super) fn clear_visual(&mut self, app: &mut App, message: &str) {
        self.invalidate_comparison(app);
        self.visual.request = self.visual.request.wrapping_add(1);
        self.visual.source = None;
        self.visual.source_expression = None;
        self.visual.start = 0;
        self.visual.count = PAGE_SIZE;
        self.visual.graph_targets.clear();
        self.visual.pending = 0;
        self.visual.vars.clear();
        self.visual.fields.clear();
        self.visual.table = Table::default();
        self.visual.plot_column = None;
        self.visual.error = None;
        *self.visual.render.borrow_mut() = render::Drawing::default();
        self.update_snapshot_buttons(app);
        let message = self.snapshot_message(message.to_string());
        if let Some(c) = self.visual.controls {
            app[c.grid].set_row_count(1);
            app[c.grid].set_col_count(2);
            app[c.grid].set_cell(0, 0, "Name");
            app[c.grid].set_cell(1, 0, "Value");
            app[c.graph].clear();
            app[c.plot].ctl_mut().invalidate();
            app[c.image].ctl_mut().invalidate();
            app[c.info].set_caption(&message);
            app[c.info].ctl.set_hint(message);
            app[c.info].ctl.set_show_hint(true);
        }
    }
}

#[cfg(test)]
mod tests;
