//! Extra controls: `Panel`, `GroupBox`, `ProgressBar`, `Splitter`, `Timer`,
//! `RadioGroup`, `CheckGroup`, `Bevel`, `Shape`, `Image`, `PaintBox`,
//! `LabeledEdit`.

use std::time::{Duration, Instant};

use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, PenStyle};
use crate::messages::*;
use crate::strings::Strings;
use crate::types::*;

// One file per class (or family); everything is re-exported here, and
// `ccl::extctrls::X` is the path to name a type by (the class registry gives
// that path, see `component::FLATTENED_MODULES`).
pub mod image;
pub mod labeled_edit;
pub mod panel;
pub mod progressbar;
pub mod radiogroup;
pub mod shape;
pub mod splitter;
pub mod timer;

pub use image::*;
pub use labeled_edit::*;
pub use panel::*;
pub use progressbar::*;
pub use radiogroup::*;
pub use shape::*;
pub use splitter::*;
pub use timer::*;
