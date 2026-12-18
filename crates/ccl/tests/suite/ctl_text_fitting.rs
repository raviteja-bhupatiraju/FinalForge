//! Fitting text into a width on a grid of cells.

use ccl::prelude::*;

#[test]
fn fit_text_binary_search() {
    let m = ccl::graphics::MonospaceMetrics {
        cell: Size::new(8, 16),
    };
    let font = Font::default();
    assert_eq!(
        ccl::graphics::fit_text_plain(&m, "hello world", 40, &font),
        "hello"
    );
    assert_eq!(ccl::graphics::fit_text_plain(&m, "héllo", 16, &font), "hé");
    assert_eq!(ccl::graphics::fit_text_plain(&m, "abc", 7, &font), "");
    assert_eq!(ccl::graphics::fit_text_plain(&m, "abc", 100, &font), "abc");
}

#[test]
fn fit_text_ends_in_an_ellipsis_on_a_grid_of_cells() {
    let m = ccl::graphics::MonospaceMetrics {
        cell: Size::new(8, 16),
    };
    let font = Font::default();
    assert_eq!(
        ccl::graphics::fit_text(&m, "hello world", 40, &font),
        "hell…"
    );
    assert_eq!(ccl::graphics::fit_text(&m, "abc", 100, &font), "abc");
    assert_eq!(ccl::graphics::fit_text(&m, "abc", 7, &font), "");
}
