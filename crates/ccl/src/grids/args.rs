//! The arguments of the grids' events.

use super::*;

/// `OnSelectCell`: the cell about to be selected; clear `can_select` to
/// refuse it.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectCellArgs {
    pub col: usize,
    pub row: usize,
    pub can_select: bool,
}

/// `OnSetEditText`: the editor's text is stored into the cell (change
/// `value` to store something else).
#[derive(Clone, Debug, PartialEq)]
pub struct SetEditTextArgs {
    pub col: usize,
    pub row: usize,
    pub value: String,
}

/// `OnGetEditText`: the text the in-place editor starts with (the cell's;
/// change `value` to edit something else, a formula behind a result).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetEditTextArgs {
    pub col: usize,
    pub row: usize,
    pub value: String,
}

/// `OnGetEditMask`: the edit mask of a cell (`EditMask` syntax, empty for
/// none); kept in [`StringGrid::edit_mask`] while editing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetEditMaskArgs {
    pub col: usize,
    pub row: usize,
    pub value: String,
}

/// `OnValidateEntry`: an edited cell is about to change from `old_value`
/// to `new_value`; change `new_value`, or clear `valid` to keep the old
/// one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ValidateEntryArgs {
    pub col: usize,
    pub row: usize,
    pub old_value: String,
    pub new_value: String,
    pub valid: bool,
}

/// `OnHeaderClick`: a fixed cell was clicked: column `index` (in the fixed
/// rows) when `is_column`, else row `index` (in the fixed columns).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeaderClickArgs {
    pub is_column: bool,
    pub index: usize,
}

/// `OnColRowMoved`: a column (`is_column`) or row moved from `from` to `to`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColRowMovedArgs {
    pub is_column: bool,
    pub from: usize,
    pub to: usize,
}

/// `OnCheckboxToggled`: a cell of a check box column changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CheckboxToggledArgs {
    pub col: usize,
    pub row: usize,
    pub checked: bool,
}

/// `OnButtonClick`: the button of a cell (an ellipsis or button column).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridCellArgs {
    pub col: usize,
    pub row: usize,
}

/// `OnCompareCells`: `SortColRow` compares two cells; set `result`
/// negative, zero or positive.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompareCellsArgs {
    pub a_col: usize,
    pub a_row: usize,
    pub b_col: usize,
    pub b_row: usize,
    pub result: i32,
}

/// `OnPrepareCanvas` (paint time): before cell (`col`, `row`) is drawn, a
/// handler may change its background `color`, its `font` and `text_color`.
#[derive(Clone, Debug, PartialEq)]
pub struct PrepareCanvasArgs {
    pub col: i32,
    pub row: i32,
    pub rect: Rect,
    pub state: OwnerDrawState,
    pub color: Color,
    pub font: Font,
    pub text_color: Color,
}
