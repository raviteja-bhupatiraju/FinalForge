//! The Craw Control Gallery template (the "craw_control_gallery" project): the CCL Component Gallery's pages as designed
//! forms for the default desktop widgetset.  The files are generated from samples/gallery/src/gallery_form.rfm by
//! templates/control_gallery/make_forms.py: edit the Rust gallery's form and run it again, do not edit them here.

/// The window (`Shell.crawform`) and one form per page of the Rust gallery, in the order of the tabs.
pub const FORMS: &[(&str, &str)] = &[
    (
        "Shell.crawform",
        include_str!("../../templates/control_gallery/Shell.crawform"),
    ),
    (
        "StandardPage.crawform",
        include_str!("../../templates/control_gallery/StandardPage.crawform"),
    ),
    (
        "ButtonsPage.crawform",
        include_str!("../../templates/control_gallery/ButtonsPage.crawform"),
    ),
    (
        "ModernPage.crawform",
        include_str!("../../templates/control_gallery/ModernPage.crawform"),
    ),
    (
        "EditorsPage.crawform",
        include_str!("../../templates/control_gallery/EditorsPage.crawform"),
    ),
    (
        "ListsPage.crawform",
        include_str!("../../templates/control_gallery/ListsPage.crawform"),
    ),
    (
        "GridsPage.crawform",
        include_str!("../../templates/control_gallery/GridsPage.crawform"),
    ),
    (
        "CommonPage.crawform",
        include_str!("../../templates/control_gallery/CommonPage.crawform"),
    ),
    (
        "LayoutPage.crawform",
        include_str!("../../templates/control_gallery/LayoutPage.crawform"),
    ),
    (
        "ContainersPage.crawform",
        include_str!("../../templates/control_gallery/ContainersPage.crawform"),
    ),
    (
        "NavigationPage.crawform",
        include_str!("../../templates/control_gallery/NavigationPage.crawform"),
    ),
    (
        "CommandPage.crawform",
        include_str!("../../templates/control_gallery/CommandPage.crawform"),
    ),
    (
        "TextPage.crawform",
        include_str!("../../templates/control_gallery/TextPage.crawform"),
    ),
    (
        "MarkdownPage.crawform",
        include_str!("../../templates/control_gallery/MarkdownPage.crawform"),
    ),
    (
        "DataPage.crawform",
        include_str!("../../templates/control_gallery/DataPage.crawform"),
    ),
    (
        "SqlPage.crawform",
        include_str!("../../templates/control_gallery/SqlPage.crawform"),
    ),
    (
        "BindingsPage.crawform",
        include_str!("../../templates/control_gallery/BindingsPage.crawform"),
    ),
    (
        "ChartPage.crawform",
        include_str!("../../templates/control_gallery/ChartPage.crawform"),
    ),
    (
        "DashboardPage.crawform",
        include_str!("../../templates/control_gallery/DashboardPage.crawform"),
    ),
    (
        "DialogsPage.crawform",
        include_str!("../../templates/control_gallery/DialogsPage.crawform"),
    ),
    (
        "ActionsPage.crawform",
        include_str!("../../templates/control_gallery/ActionsPage.crawform"),
    ),
    (
        "SystemPage.crawform",
        include_str!("../../templates/control_gallery/SystemPage.crawform"),
    ),
    (
        "ValidationPage.crawform",
        include_str!("../../templates/control_gallery/ValidationPage.crawform"),
    ),
    (
        "GraphicsPage.crawform",
        include_str!("../../templates/control_gallery/GraphicsPage.crawform"),
    ),
    (
        "MediaPage.crawform",
        include_str!("../../templates/control_gallery/MediaPage.crawform"),
    ),
    (
        "WebPage.crawform",
        include_str!("../../templates/control_gallery/WebPage.crawform"),
    ),
    (
        "ThemePage.crawform",
        include_str!("../../templates/control_gallery/ThemePage.crawform"),
    ),
    (
        "LookPage.crawform",
        include_str!("../../templates/control_gallery/LookPage.crawform"),
    ),
    (
        "AccessPage.crawform",
        include_str!("../../templates/control_gallery/AccessPage.crawform"),
    ),
    (
        "PackagesPage.crawform",
        include_str!("../../templates/control_gallery/PackagesPage.crawform"),
    ),
];

/// `main.craw`: the handlers, and the window's load.
pub const MAIN: &str = include_str!("../../templates/control_gallery/main.craw");

#[cfg(test)]
mod tests {
    use super::FORMS;

    /// The properties of each control directly on a page, by control name (indent 4 is the page's own objects).
    fn top_level(text: &str) -> Vec<(String, Vec<String>)> {
        let mut found: Vec<(String, Vec<String>)> = Vec::new();
        for line in text.lines() {
            let indent = line.len() - line.trim_start().len();
            if indent == 4 && line.trim_start().starts_with("object ") {
                found.push((line.trim().to_string(), Vec::new()));
            } else if indent == 8
                && let Some((_, keys)) = found.last_mut()
            {
                keys.extend(line.split(" = ").next().map(|k| k.trim().to_string()));
            }
        }
        found
    }

    /// The designer runs no main.craw and applies no `align`, so a page's controls say where they are.
    #[test]
    fn every_top_level_control_of_a_page_has_explicit_geometry() {
        let pages: Vec<_> = FORMS
            .iter()
            .filter(|(name, _)| *name != "Shell.crawform")
            .collect();
        assert!(!pages.is_empty());
        for (name, text) in pages {
            let controls = top_level(text);
            assert!(!controls.is_empty(), "{name}: no controls");
            for (object, keys) in controls {
                for key in ["left", "top", "width", "height"] {
                    assert!(
                        keys.iter().any(|k| k == key),
                        "{name}: {object} has no {key}"
                    );
                }
                assert!(
                    !keys.iter().any(|k| k == "align"),
                    "{name}: {object} still has align"
                );
            }
        }
    }

    /// A caption broken into lines is written with `\n` (the designer draws no word wrap of its own).
    #[test]
    fn wrapped_labels_are_broken_into_lines() {
        let text = FORMS
            .iter()
            .find(|(name, _)| *name == "PackagesPage.crawform")
            .unwrap()
            .1;
        let line = text
            .lines()
            .find(|l| l.contains("caption = \"Component > Install Package"))
            .unwrap();
        assert!(line.contains("\\n"), "{line}");
    }
}
