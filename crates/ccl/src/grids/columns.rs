//! `Columns` of a [`StringGrid`] (`TGridColumn`) and the selection
//! rectangle.

use super::*;

crate::ccl_enum! {
    /// `ButtonStyle` of a grid column: what its cells edit with.
    pub enum ColumnButtonStyle {
        /// A pick list when `PickList` has items, else a plain editor.
        Auto => "cbsAuto",
        Ellipsis => "cbsEllipsis",
        None => "cbsNone",
        PickList => "cbsPickList",
        CheckboxColumn => "cbsCheckboxColumn",
        Button => "cbsButton",
        ButtonColumn => "cbsButtonColumn",
    }
}

/// A column of a [`StringGrid`] (`TGridColumn`).  With `Columns`, each
/// visible column is one scrollable grid column (after the fixed ones).
#[derive(Clone, Debug, PartialEq)]
pub struct GridColumn {
    /// `Title.Caption`: shown in the first fixed row.
    pub title: String,
    pub width: i32,
    pub alignment: Alignment,
    pub button_style: ColumnButtonStyle,
    /// The values to pick from (`cbsPickList`, `cbsAuto`).
    pub pick_list: Vec<String>,
    pub read_only: bool,
    pub visible: bool,
    /// The cells' background; `clDefault`: the grid's.
    pub color: Color,
    /// What a check box column stores for checked and unchecked.
    pub value_checked: String,
    pub value_unchecked: String,
    /// `Style` (feature `grid-extras`): how the cells draw (text, image,
    /// link, progress bar).
    #[cfg(feature = "grid-extras")]
    pub style: super::ColumnStyle,
    /// `MaxValue` (feature `grid-extras`): the value of a full progress
    /// bar in a `csProgress` column.
    #[cfg(feature = "grid-extras")]
    pub max_value: i32,
}

impl Default for GridColumn {
    fn default() -> Self {
        GridColumn {
            title: String::new(),
            width: 64,
            alignment: Alignment::LeftJustify,
            button_style: ColumnButtonStyle::Auto,
            pick_list: Vec::new(),
            read_only: false,
            visible: true,
            color: Color::DEFAULT,
            value_checked: "1".into(),
            value_unchecked: "0".into(),
            #[cfg(feature = "grid-extras")]
            style: super::ColumnStyle::Text,
            #[cfg(feature = "grid-extras")]
            max_value: 100,
        }
    }
}

impl GridColumn {
    /// The column edits by picking from its list.
    pub fn has_pick_list(&self) -> bool {
        match self.button_style {
            ColumnButtonStyle::PickList => true,
            ColumnButtonStyle::Auto => !self.pick_list.is_empty(),
            _ => false,
        }
    }
}

impl CollectionItem for GridColumn {
    fn display_name(&self) -> String {
        if self.title.is_empty() {
            "GridColumn".into()
        } else {
            self.title.clone()
        }
    }
}

/// The published rows of a column (the extras' rows with `grid-extras`).
macro_rules! column_published {
    ($($extra:tt)*) => {
crate::published! {
    impl GridColumn {
        Title: Str (title);
        Width: Int (width);
        Alignment: Ident (alignment);
        ButtonStyle: Ident (button_style);
        PickList: Strings { get(s) s.pick_list.clone(); set(s, v) s.pick_list = v; }
        ReadOnly: Bool (read_only);
        Visible: Bool (visible);
        Color: Color (color);
        ValueChecked: Str (value_checked);
        ValueUnchecked: Str (value_unchecked);
        $($extra)*
    }
}
    };
}
#[cfg(not(feature = "grid-extras"))]
column_published!();
#[cfg(feature = "grid-extras")]
column_published!(Style: Ident (style); MaxValue: Int (max_value););

/// A range of cells (`TGridRect`), inclusive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GridRect {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

impl GridRect {
    /// The rectangle spanning two corners in any order.
    pub fn span(a: (usize, usize), b: (usize, usize)) -> Self {
        GridRect {
            left: a.0.min(b.0),
            top: a.1.min(b.1),
            right: a.0.max(b.0),
            bottom: a.1.max(b.1),
        }
    }
    pub fn contains(&self, col: usize, row: usize) -> bool {
        (self.left..=self.right).contains(&col) && (self.top..=self.bottom).contains(&row)
    }
}
