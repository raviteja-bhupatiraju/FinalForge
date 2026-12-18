//! The New Items wizard pages: every wizard sits on a page and the page decides whether it makes a project.

#[test]
fn new_items_pages_hold_every_wizard() {
    final_forge::register_languages();
    use final_forge::designer::wizards::Wizard;
    for w in Wizard::all() {
        assert!(w.page() < Wizard::PAGES.len());
        // The Applications, Templates and Samples pages make projects; Files
        // adds to the open one, and so do the professional form templates
        // (Splash Screen, About Box...) on the Templates page.
        let adds_form = matches!(w, Wizard::Pro(t) if t != final_forge::designer::templates_pro::ProTemplate::ModernMainWindow);
        assert_eq!(
            w.makes_project(),
            w.page() != 3 && !adds_form,
            "{}",
            w.title()
        );
    }
}
