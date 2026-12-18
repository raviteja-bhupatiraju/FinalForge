//! The IDE side of the .NET gap packages (N0/N1/N3/N5): the features a
//! form's extension properties and binding classes need, the registration
//! code of lean programs, the Binding pickers of the Object Inspector and
//! its categorized view.

use ccl::binding::{Binding, BindingSource};
use ccl::prelude::*;
use final_forge::designer::codegen::{features_for_form, with_feature_registrations};
use final_forge::designer::editors2::binding;
use final_forge::designer::palette;
use final_forge::designer::propgrid::{build_rows, categorized, is_category_row};

#[test]
fn extension_properties_and_binding_classes_pick_features() {
    final_forge::register_languages();
    let rfm = "object Form1: Form\n  object Edit1: Edit\n    CausesValidation = False\n    AccessibleName = 'First name'\n  end\n  object Src: BindingSource\n  end\n  object B1: Binding\n    ValidationRules = 'required'\n  end\n  object Set1: ObjectDataSet\n  end\n  object Grid: PropertyGrid\n  end\n  object Sum: ValidationSummaryList\n  end\nend\n";
    let f = features_for_form(rfm);
    for want in [
        "validation",
        "accessibility",
        "binding",
        "db",
        "property-grid",
        "prop-meta",
    ] {
        assert!(f.contains(&want), "{want} missing from {f:?}");
    }
    let plain = features_for_form(
        "object Form1: Form\n  object Edit1: Edit\n    Text = 'CausesValidation'\n  end\nend\n",
    );
    assert!(!plain.contains(&"validation"), "{plain:?}");
    assert!(!plain.contains(&"accessibility"), "{plain:?}");
}

#[test]
fn lean_programs_register_binding() {
    final_forge::register_languages();
    let main = final_forge::lang::rust::project::main_rs(&[]);
    let with = with_feature_registrations(&main, &["binding"]).expect("added");
    assert!(
        with.contains("ccl::binding::register_classes(&mut app.classes);"),
        "{with}"
    );
    assert!(with_feature_registrations(&with, &["binding"]).is_none());
    let both =
        with_feature_registrations(&with, &["binding", "std-actions"]).expect("std actions added");
    assert!(both.contains("ccl::stdactns::register_classes(&mut app.classes);"));
    let none = with_feature_registrations(&both, &[]).expect("removed");
    assert!(
        !none.contains("ccl::binding::register_classes")
            && !none.contains("ccl::stdactns::register_classes"),
        "{none}"
    );
}

#[test]
fn palette_and_default_events() {
    final_forge::register_languages();
    let cats = palette::standard_categories();
    let all: Vec<&str> = cats
        .iter()
        .flat_map(|c| c.classes.iter().map(String::as_str))
        .collect();
    for c in [
        "BindingSource",
        "Binding",
        "ObjectDataSet",
        "PropertyGrid",
        "ValidationSummaryList",
    ] {
        assert!(all.contains(&c), "{c} not on the palette");
    }
    assert_eq!(palette::default_event("Binding"), Some("OnBindingComplete"));
    assert_eq!(
        palette::default_event("BindingSource"),
        Some("OnCurrentChanged")
    );
}

#[test]
fn binding_pickers_and_categories() {
    final_forge::register_languages();
    let mut app = App::headless();
    let f = app.create_form::<Form>();
    ccl::rfm::load_into(&mut app, f, "object Form1: Form\n  object NameEdit: Edit\n    AccessibleName = 'Name'\n  end\n  object Other: Edit\n  end\n  object B1: Binding\n    Source = Other\n    Target = NameEdit\n  end\n  object Src: BindingSource\n  end\nend\n").unwrap();
    let f = f.id();
    let b = app.find::<Binding>(f, "B1").unwrap();
    let target = binding::candidates(&app, b.id(), "TargetProperty").unwrap();
    assert!(
        target.iter().any(|s| s == "Text") && target.iter().any(|s| s == "Font.Size"),
        "{target:?}"
    );
    assert!(!target.iter().any(|s| s == "OnChange"));
    let source = binding::candidates(&app, b.id(), "SourcePath").unwrap();
    assert!(source.iter().any(|s| s == "Text"), "{source:?}");
    let conv = binding::candidates(&app, b.id(), "Converter").unwrap();
    assert!(conv.iter().any(|s| s == "Not") && conv.iter().any(|s| s == "Upper"));
    assert!(binding::candidates(&app, b.id(), "FormatString").is_none());
    let edit = app.find::<Edit>(f, "NameEdit").unwrap();
    assert!(binding::candidates(&app, edit.id(), "Text").is_none());
    assert!(app.find::<BindingSource>(f, "Src").is_some());

    // The inspector lists the extension properties, by category on demand.
    let rows = build_rows(&app, edit.id(), false, &Default::default());
    let acc = rows
        .iter()
        .find(|r| r.path == "AccessibleName")
        .expect("AccessibleName listed");
    assert_eq!(acc.category, "Accessibility");
    assert!(!acc.description.is_empty());
    let cv = rows
        .iter()
        .find(|r| r.path == "CausesValidation")
        .expect("CausesValidation listed");
    assert_eq!(cv.category, "Behavior");
    let cats = categorized(rows);
    let heads: Vec<&str> = cats
        .iter()
        .filter(|r| is_category_row(r))
        .map(|r| r.name.as_str())
        .collect();
    assert!(
        heads.contains(&"Accessibility") && heads.contains(&"Layout"),
        "{heads:?}"
    );
    assert_eq!(heads.last(), Some(&"Misc"));
    // AccessibleName sits under its heading.
    let at = cats
        .iter()
        .position(|r| is_category_row(r) && r.name == "Accessibility")
        .unwrap();
    let next_head = cats[at + 1..]
        .iter()
        .position(is_category_row)
        .map_or(cats.len(), |p| at + 1 + p);
    assert!(
        cats[at..next_head]
            .iter()
            .any(|r| r.path == "AccessibleName")
    );
    let events = build_rows(&app, edit.id(), true, &Default::default());
    assert!(events.iter().any(|r| r.path == "OnValidating"));
}
