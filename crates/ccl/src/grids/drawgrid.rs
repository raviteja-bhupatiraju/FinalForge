//! `DrawGrid`: the grid without stored texts, its cells painted by
//! `OnDrawCell`.

use super::*;

/// `DrawGrid`: a [`CustomGrid`] whose cells a program paints from
/// `OnDrawCell` (and `OnPrepareCanvas`); the texts and `Objects` of a
/// [`StringGrid`] work too, but are only allocated when written.
pub type DrawGrid = CustomGrid<DrawCells>;

crate::impl_component!(DrawGrid, class = "DrawGrid", control = ctl);

impl Component for DrawGrid {}

#[cfg(not(feature = "grid-extras"))]
grid_published!(DrawGrid);
#[cfg(feature = "grid-extras")]
grid_published!(DrawGrid; Images: Ref (images); OnGetCellText: Event (on_get_cell_text); OnSetCellText: Event (on_set_cell_text); OnLinkClick: Event (on_link_click););
