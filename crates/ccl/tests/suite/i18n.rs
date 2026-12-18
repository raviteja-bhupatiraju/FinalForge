//! N9: localization (`ccl::i18n`): culture deltas merged at load, the
//! runtime culture switch, catalogs and `tr!`, built-in captions,
//! `FormatSettings`, `BiDiMode` mirroring, string extraction.

use ccl::ctlext::BiDiMode;
use ccl::datetime::{Date, DateTime, Time};
use ccl::i18n::{self, Delta, FormatSettings, PoCatalog, extract};
use ccl::prelude::*;
use ccl::reflect::Value;

const FORM: &str = "object Form1: Form
  Caption = 'Customers'
  ClientWidth = 400
  ClientHeight = 300
  object Label1: Label
    Left = 8
    Top = 8
    Caption = 'Name'
  end
  object Button1: Button
    Left = 8
    Top = 40
    Width = 80
    Caption = '&Save'
  end
  object Button2: Button
    Left = 100
    Top = 40
    Width = 80
    Caption = 'Cancel'
  end
end
";

const DE: &str = "object Form1: Form
  Caption = 'Kunden'
  object Button1: Button
    Caption = '&Speichern'
    Width = 96
  end
end
";

const FR: &str = "object Form1: Form
  Caption = 'Clients'
  object Button1: Button
    Caption = '&Enregistrer'
  end
end
";

fn load(app: &mut App, text: &str) -> ComponentId {
    let f = ccl::rfm::load(app, text).unwrap().root.unwrap();
    app.show_form(f);
    app.pump(1);
    f
}

fn prop(app: &App, f: ComponentId, name: &str, p: &str) -> Value {
    let id = if name.is_empty() {
        f
    } else {
        app.find_component(f, name).unwrap()
    };
    app.get_dyn(id).unwrap().get_prop(p).unwrap()
}

fn caption(app: &App, f: ComponentId, name: &str) -> String {
    match prop(app, f, name, "Caption") {
        Value::Str(s) => s,
        v => panic!("{v:?}"),
    }
}

#[test]
fn delta_merged_at_load() {
    let mut app = App::headless();
    i18n::register_delta("de", DE).unwrap();
    i18n::set_ui_culture(&mut app, "de-AT");
    let f = load(&mut app, FORM);
    assert_eq!(caption(&app, f, ""), "Kunden");
    assert_eq!(caption(&app, f, "Button1"), "&Speichern");
    assert_eq!(
        prop(&app, f, "Button1", "Width"),
        Value::Int(96),
        "sizes come with the delta"
    );
    assert_eq!(
        caption(&app, f, "Label1"),
        "Name",
        "what the delta does not name stays"
    );
    // The built-in caption of a standard button follows the culture.
    assert_eq!(caption(&app, f, "Button2"), "Abbrechen");
    assert_eq!(
        i18n::original_value(f, "Button1", "Caption"),
        Some(Value::Str("&Save".into()))
    );
}

#[test]
fn culture_switch_reapplies_deltas_restores_the_original_and_notifies_listeners() {
    let mut app = App::headless();
    let f = load(&mut app, FORM);
    assert_eq!(caption(&app, f, "Button1"), "&Save");
    i18n::register_delta("de", DE).unwrap();
    i18n::register_delta("fr", FR).unwrap();
    let mut changes = 0;
    thread_local!(static N: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });
    i18n::on_culture_change(|_| N.with(|n| n.set(n.get() + 1)));
    i18n::set_ui_culture(&mut app, "de");
    assert_eq!(caption(&app, f, "Button1"), "&Speichern");
    assert_eq!(prop(&app, f, "Button1", "Width"), Value::Int(96));
    i18n::set_ui_culture(&mut app, "fr-FR");
    assert_eq!(caption(&app, f, ""), "Clients");
    assert_eq!(caption(&app, f, "Button1"), "&Enregistrer");
    assert_eq!(
        prop(&app, f, "Button1", "Width"),
        Value::Int(80),
        "the German width is undone"
    );
    assert_eq!(caption(&app, f, "Button2"), "Annuler");
    i18n::set_ui_culture(&mut app, "");
    assert_eq!(caption(&app, f, ""), "Customers");
    assert_eq!(caption(&app, f, "Button1"), "&Save");
    assert_eq!(caption(&app, f, "Button2"), "Cancel");
    changes += N.with(|n| n.get());
    assert_eq!(changes, 3, "listeners run on every switch");
    assert_eq!(
        i18n::available_cultures(),
        vec!["de".to_string(), "fr".to_string()]
    );
}

#[test]
fn catalogs_translate_forms_and_code() {
    let mut app = App::headless();
    let po = r#"
msgid ""
msgstr ""
"Language: es\n"

msgctxt "Form1.Label1.Caption"
msgid "Name"
msgstr "Nombre"

msgid "Hello {name}"
msgstr "Hola {name}"

msgid "Save changes?"
msgstr "¿Guardar los cambios?"

msgid "{n} file"
msgid_plural "{n} files"
msgstr[0] "{n} archivo"
msgstr[1] "{n} archivos"

#, fuzzy
msgid "Draft"
msgstr "Borrador"
"#;
    i18n::load_po("es", po);
    let f = load(&mut app, FORM);
    assert_eq!(
        ccl::tr!("Save changes?"),
        "Save changes?",
        "no UI culture: the text"
    );
    i18n::set_ui_culture(&mut app, "es-MX");
    assert_eq!(caption(&app, f, "Label1"), "Nombre");
    assert_eq!(caption(&app, f, "Button2"), "Cancelar");
    assert_eq!(ccl::tr!("Save changes?"), "¿Guardar los cambios?");
    assert_eq!(ccl::tr!("Hello {name}", name = "Ana"), "Hola Ana");
    assert_eq!(ccl::tr!("Draft"), "Draft", "fuzzy entries are not used");
    assert_eq!(ccl::tr_n!("{n} file", "{n} files", 1), "1 archivo");
    assert_eq!(ccl::tr_n!("{n} file", "{n} files", 4), "4 archivos");
    ccl::resourcestring! {
        SAVE_PROMPT = "Save changes?";
    }
    assert_eq!(format!("{SAVE_PROMPT}"), "¿Guardar los cambios?");
    assert_eq!(SAVE_PROMPT.id(), "Save changes?");
    i18n::set_ui_culture(&mut app, "de");
    assert_eq!(
        ccl::tr_n!("{n} file", "{n} files", 2),
        "2 files",
        "no German catalog: English"
    );
}

#[test]
fn builtin_captions_in_four_languages() {
    let mut app = App::headless();
    let cases = [
        ("", "Cancel", "&Yes", "First record"),
        ("de", "Abbrechen", "&Ja", "Erster Datensatz"),
        ("fr", "Annuler", "&Oui", "Premier enregistrement"),
        ("es", "Cancelar", "&Sí", "Primer registro"),
    ];
    for (culture, cancel, yes, first) in cases {
        i18n::set_ui_culture(&mut app, culture);
        assert_eq!(i18n::builtin("Cancel"), cancel);
        assert_eq!(
            ccl::dialogs::button_caption(ccl::types::MsgDlgBtn::Yes),
            yes
        );
        assert_eq!(i18n::builtin("First record"), first);
    }
    i18n::add_builtin_translations("it", &[("Cancel", "Annulla")]);
    i18n::set_ui_culture(&mut app, "it-IT");
    assert_eq!(i18n::builtin("Cancel"), "Annulla");
    assert_eq!(i18n::builtin("OK"), "OK", "untranslated: English");
    assert!(i18n::builtin_strings().contains(&"Print Preview"));
}

#[test]
fn format_settings_parse_and_format() {
    let inv = FormatSettings::invariant();
    assert_eq!(inv.format_float("#,##0.00", 1234.5), "1,234.50");
    let de = FormatSettings::for_culture("de-DE").unwrap();
    assert_eq!(de.format_float("#,##0.00", 1234.5), "1.234,50");
    assert_eq!(de.parse_float("1.234,5"), Some(1234.5));
    assert_eq!(de.format_currency(-12.5), "-12,50 €");
    assert_eq!(
        de.localize_number("Total: 1,234.5 kg."),
        "Total: 1.234,5 kg."
    );
    let fr = FormatSettings::for_culture("fr").unwrap();
    assert_eq!(fr.format_float("#,##0.0", 1234.5), "1\u{a0}234,5");
    assert_eq!(fr.parse_float("1 234,5"), Some(1234.5));
    let d = Date::new(2026, 3, 5).unwrap();
    assert_eq!(de.format_date(d), "05.03.2026");
    assert_eq!(de.format_long_date(d), "Donnerstag, 5. März 2026");
    assert_eq!(
        FormatSettings::for_culture("en-US").unwrap().format_date(d),
        "3/5/2026"
    );
    assert_eq!(
        FormatSettings::for_culture("en-GB").unwrap().format_date(d),
        "05/03/2026"
    );
    assert_eq!(
        FormatSettings::for_culture("es")
            .unwrap()
            .format_long_date(d),
        "jueves, 5 de marzo de 2026"
    );
    assert_eq!(de.parse_date("05.03.2026"), Some(d));
    assert_eq!(de.format_time(Time::new(14, 7, 9).unwrap()), "14:07:09");
    assert!(de.day_first());
    assert_eq!(de.first_day_of_week, 1);
    assert_eq!(
        FormatSettings::for_culture("en").unwrap().first_day_of_week,
        0
    );
    assert!(FormatSettings::for_culture("xx").is_none());
    // OS patterns in Delphi's letters.
    assert_eq!(
        i18n::locale::from_windows_pattern("dd.MM.yyyy"),
        "dd.mm.yyyy"
    );
    assert_eq!(
        i18n::locale::from_windows_pattern("h:mm:ss tt"),
        "h:nn:ss ampm"
    );
    assert_eq!(
        i18n::locale::from_windows_pattern("dddd, d' de 'MMMM' de 'yyyy"),
        "dddd, d' de 'mmmm' de 'yyyy"
    );
    assert_eq!(
        i18n::locale::from_strftime_pattern("%d.%m.%Y"),
        "dd.mm.yyyy"
    );
    assert_eq!(
        i18n::locale::from_strftime_pattern("%I:%M:%S %p"),
        "hh:nn:ss ampm"
    );
    assert_eq!(i18n::locale::from_strftime_pattern("%m/%d/%y"), "mm/dd/yy");
}

#[test]
fn controls_use_the_format_settings() {
    let mut app = App::headless();
    // The headless widgetset reports no locale: invariant, as without i18n.
    assert_eq!(i18n::format_settings().decimal_separator, '.');
    assert_eq!(
        ccl::datetime::format(
            "mmmm",
            DateTime::new(Date::new(2026, 3, 1).unwrap(), Time::default())
        ),
        "March"
    );
    i18n::set_culture(&mut app, "de-DE");
    assert_eq!(i18n::ui_culture(), "de-DE");
    assert_eq!(
        ccl::datetime::format(
            "dddd d. mmmm",
            DateTime::new(Date::new(2026, 3, 1).unwrap(), Time::default())
        ),
        "Sonntag 1. März"
    );
    let f = app.create_form::<Form>();
    let nb = app.create_control::<ccl::numberbox::NumberBox>(Some(f.id()), f.id());
    app[nb].set_mode(ccl::numberbox::NumberBoxMode::Float);
    app[nb].set_value(1234.5);
    assert_eq!(app[nb].display_text(), "1234,5");
    assert_eq!(app[nb].parse_text("1.234,25"), Some(1234.25));
    app[nb].set_display_format("#,##0.00");
    assert_eq!(app[nb].display_text(), "1.234,50");
    let cal = ccl::calendar::MonthCalendar::default();
    assert_eq!(cal.first_day(), ccl::calendar::FirstDayOfWeek::Monday);
    i18n::set_culture(&mut app, "en-US");
    assert_eq!(
        ccl::calendar::MonthCalendar::default().first_day(),
        ccl::calendar::FirstDayOfWeek::Sunday
    );
    assert_eq!(app[nb].display_text(), "1,234.50");
    i18n::set_format_settings(FormatSettings::invariant());
}

const BIDI: &str = "object Form1: Form
  ClientWidth = 400
  ClientHeight = 200
  BiDiMode = bdRightToLeft
  object Panel1: Panel
    Align = alLeft
    Width = 100
  end
  object Button1: Button
    Left = 110
    Top = 10
    Width = 80
    Anchors = [akLeft, akTop]
  end
  object Label1: Label
    Left = 110
    Top = 50
    AutoSize = False
    Width = 120
    Alignment = taLeftJustify
    Caption = 'Name'
  end
end
";

#[test]
fn bidi_mirrors_a_form() {
    let mut app = App::headless();
    let f = load(&mut app, BIDI);
    let cw = app.control(f).unwrap().client_rect().width();
    let b = |app: &App, n: &str| {
        app.control(app.find_component(f, n).unwrap())
            .unwrap()
            .ctl()
            .bounds()
    };
    assert_eq!(
        i18n::bidi_mode_of(&app, app.find_component(f, "Button1").unwrap()),
        BiDiMode::RightToLeft,
        "ParentBiDiMode inherits"
    );
    assert_eq!(
        prop(&app, f, "Panel1", "Align"),
        Value::Ident("alRight".into())
    );
    assert_eq!(b(&app, "Panel1").right, cw, "the panel is on the right");
    assert_eq!(b(&app, "Button1").left, cw - 190);
    assert_eq!(
        prop(&app, f, "Button1", "Anchors"),
        Value::Set(vec!["akTop".into(), "akRight".into()])
    );
    assert_eq!(
        prop(&app, f, "Label1", "Alignment"),
        Value::Ident("taRightJustify".into())
    );
    // Back to left to right: exactly the designed layout.
    app.control_mut(f)
        .unwrap()
        .ctl_mut()
        .set_bidi_mode(BiDiMode::LeftToRight);
    i18n::apply_bidi(&mut app, f);
    app.pump(1);
    assert_eq!(
        prop(&app, f, "Panel1", "Align"),
        Value::Ident("alLeft".into())
    );
    assert_eq!(b(&app, "Panel1").left, 0);
    assert_eq!(b(&app, "Button1").left, 110);
    assert_eq!(
        prop(&app, f, "Label1", "Alignment"),
        Value::Ident("taLeftJustify".into())
    );
    // A right-to-left UI culture mirrors forms that inherit the mode.
    let g = load(
        &mut app,
        &BIDI
            .replace("  BiDiMode = bdRightToLeft\n", "")
            .replace("Form1", "Form2"),
    );
    assert_eq!(
        app.control(app.find_component(g, "Button1").unwrap())
            .unwrap()
            .ctl()
            .bounds()
            .left,
        110
    );
    i18n::set_ui_culture(&mut app, "ar-EG");
    app.pump(1);
    assert_eq!(
        app.control(app.find_component(g, "Button1").unwrap())
            .unwrap()
            .ctl()
            .bounds()
            .left,
        cw - 190
    );
    assert_eq!(
        app.control(app.find_component(f, "Button1").unwrap())
            .unwrap()
            .ctl()
            .bounds()
            .left,
        110,
        "Form1 says left to right itself"
    );
    i18n::set_ui_culture(&mut app, "en");
    app.pump(1);
    assert_eq!(
        app.control(app.find_component(g, "Button1").unwrap())
            .unwrap()
            .ctl()
            .bounds()
            .left,
        110
    );
}

#[test]
fn bidi_streams_and_reaches_the_widgetset() {
    let mut app = App::headless();
    let f = load(&mut app, BIDI);
    let text = ccl::rfm::write(&app, f);
    assert!(text.contains("BiDiMode = bdRightToLeft"), "{text}");
    assert!(text.contains("ParentBiDiMode = False"), "{text}");
    // The controls hold the mirrored layout now; designers turn auto-apply
    // off so that they stream the designed one.
    let log = app
        .widgetset_mut()
        .as_any_mut()
        .downcast_mut::<ccl::widgetset::NoGui>()
        .unwrap()
        .take_log();
    assert!(
        log.iter()
            .any(|l| l.starts_with("bidi ") && l.ends_with("bdRightToLeft")),
        "{log:?}"
    );
}

#[test]
fn designers_turn_auto_apply_off() {
    let mut app = App::headless();
    i18n::set_auto_apply(false);
    i18n::register_delta("de", DE).unwrap();
    i18n::set_ui_culture(&mut app, "de");
    let f = load(&mut app, BIDI);
    assert_eq!(
        prop(&app, f, "Panel1", "Align"),
        Value::Ident("alLeft".into()),
        "as designed"
    );
    i18n::set_auto_apply(true);
}

#[test]
fn delta_text_round_trip() {
    let mut d = Delta::new("Form1", "TForm1");
    d.set("", "", "Caption", Value::Str("Kunden".into()));
    d.set("Button1", "Button", "Caption", Value::Str("It's".into()));
    d.set("Button1", "Button", "Width", Value::Int(96));
    d.set(
        "Memo1",
        "Memo",
        "Lines",
        Value::List(vec!["a".into(), "b".into()]),
    );
    let text = d.to_rfm();
    let back = Delta::parse(&text).unwrap();
    assert_eq!(back.form, "Form1");
    assert_eq!(
        back.get("Button1", "caption"),
        Some(&Value::Str("It's".into()))
    );
    assert_eq!(back.get("", "Caption"), Some(&Value::Str("Kunden".into())));
    assert_eq!(
        back.get("Memo1", "Lines"),
        Some(&Value::List(vec!["a".into(), "b".into()]))
    );
    d.remove("Button1", "Width");
    assert_eq!(d.entries.len(), 3);
    assert_eq!(
        i18n::delta::culture_of_file(std::path::Path::new("src/unit1.de-AT.rfm")).as_deref(),
        Some("de-AT")
    );
    assert_eq!(
        i18n::delta::culture_of_file(std::path::Path::new("src/unit1.rfm")),
        None
    );
    assert_eq!(
        i18n::delta::delta_path(std::path::Path::new("src/unit1.rfm"), "fr"),
        std::path::PathBuf::from("src/unit1.fr.rfm")
    );
}

#[test]
fn files_load_from_a_folder() {
    let dir = std::env::temp_dir().join(format!("ccl-i18n-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("es")).unwrap();
    std::fs::write(dir.join("unit1.rfm"), FORM).unwrap();
    std::fs::write(dir.join("unit1.de.rfm"), DE).unwrap();
    std::fs::write(
        dir.join("es").join("messages.po"),
        "msgid \"Name\"\nmsgstr \"Nombre\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("fr.ftl"),
        "save-changes = Enregistrer les modifications ?\n",
    )
    .unwrap();
    let n = i18n::load_dir(&dir);
    assert_eq!(n, 3, "the form itself is not a delta");
    assert_eq!(
        i18n::delta::delta_cultures(&dir.join("unit1.rfm")),
        vec!["de".to_string()]
    );
    let mut app = App::headless();
    i18n::set_ui_culture(&mut app, "fr");
    assert_eq!(ccl::tr!("Save changes?"), "Enregistrer les modifications ?");
    i18n::set_ui_culture(&mut app, "es");
    assert_eq!(ccl::tr!("Name"), "Nombre");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn extraction_to_po_and_ftl() {
    let msgs = extract::from_rfm(FORM, "src/unit1.rfm");
    let ids: Vec<(&str, &str)> = msgs
        .iter()
        .map(|m| (m.context.as_deref().unwrap(), m.id.as_str()))
        .collect();
    assert_eq!(
        ids,
        vec![
            ("Form1.Caption", "Customers"),
            ("Form1.Label1.Caption", "Name"),
            ("Form1.Button1.Caption", "&Save"),
            ("Form1.Button2.Caption", "Cancel")
        ]
    );
    let src = r##"
fn main() {
    let a = ccl::tr!("Save changes?");
    let b = tr!("Hello {name}", name = n);
    let c = tr_n!("{n} file", "{n} files", k);
    // tr!("commented out")
    let d = "tr!(\"in a string\")";
    let e = tr!(r#"raw "quoted""#);
}
ccl::resourcestring! {
    pub NOT_FOUND = "File not found";
}
static X: ResStr = ResStr::new("Static text");
"##;
    let code = extract::from_source(src, "src/main.rs");
    let ids: Vec<&str> = code.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "Save changes?",
            "Hello {name}",
            "{n} file",
            "raw \"quoted\"",
            "File not found",
            "Static text"
        ]
    );
    assert_eq!(code[2].plural.as_deref(), Some("{n} files"));
    assert_eq!(code[0].locations, vec!["src/main.rs:3".to_string()]);
    let mut all = msgs.clone();
    all.extend(code);
    let all = extract::merge(all);
    let pot = extract::to_pot(&all);
    assert!(
        pot.contains("msgctxt \"Form1.Button1.Caption\"\nmsgid \"&Save\"\nmsgstr \"\""),
        "{pot}"
    );
    assert!(pot.contains("msgid_plural \"{n} files\""), "{pot}");
    // A translated .po reads back.
    let po = extract::to_po(&all, "de", |ctx, id| match (ctx, id) {
        (Some("Form1.Button1.Caption"), _) => Some("&Speichern".into()),
        (None, "Save changes?") => Some("Änderungen speichern?".into()),
        _ => None,
    });
    let cat = PoCatalog::parse(&po);
    use ccl::i18n::Catalog;
    assert_eq!(
        cat.get(Some("Form1.Button1.Caption"), "&Save").as_deref(),
        Some("&Speichern")
    );
    assert_eq!(
        cat.get(None, "Save changes?").as_deref(),
        Some("Änderungen speichern?")
    );
    assert_eq!(cat.get(None, "File not found"), None, "untranslated");
    let ftl = extract::to_ftl(&all, |_, _| None);
    assert!(ftl.contains("form1-button1-caption = &Save"), "{ftl}");
    assert!(ftl.contains("save-changes = Save changes?"), "{ftl}");
    // A whole project folder.
    let dir = std::env::temp_dir().join(format!("ccl-extract-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("target")).unwrap();
    std::fs::write(dir.join("src").join("unit1.rfm"), FORM).unwrap();
    std::fs::write(dir.join("src").join("unit1.de.rfm"), DE).unwrap();
    std::fs::write(dir.join("src").join("main.rs"), src).unwrap();
    std::fs::write(dir.join("target").join("junk.rs"), "tr!(\"no\")").unwrap();
    let found = extract::extract_dir(&dir);
    assert_eq!(found.len(), 10, "{found:?}");
    assert!(found.iter().all(|m| m.id != "no" && m.id != "Kunden"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fluent_catalog_with_plurals() {
    let mut app = App::headless();
    i18n::load_ftl(
        "de",
        "hello = Hallo { $name }!\nfiles = { $n ->\n    [one] eine Datei\n   *[other] { $n } Dateien\n}\nform1-label1-caption = Name (de)\n",
    );
    i18n::set_ui_culture(&mut app, "de");
    assert_eq!(ccl::tr!("hello", name = "Ana"), "Hallo Ana!");
    assert_eq!(ccl::tr_n!("files", "files", 1), "eine Datei");
    assert_eq!(ccl::tr_n!("files", "files", 3), "3 Dateien");
    let f = load(&mut app, FORM);
    assert_eq!(
        caption(&app, f, "Label1"),
        "Name (de)",
        "form strings by their context key"
    );
}

/// A `.mo` file with `entries` (sorted by id), `Plural-Forms` in its header.
fn mo(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut all: Vec<(String, String)> = vec![(
        String::new(),
        "Content-Type: text/plain; charset=UTF-8\nPlural-Forms: nplurals=2; plural=(n != 1);\n"
            .into(),
    )];
    all.extend(entries.iter().map(|(a, b)| (a.to_string(), b.to_string())));
    all.sort();
    let n = all.len() as u32;
    let (orig_at, trans_at) = (28u32, 28 + n * 8);
    let mut strings = Vec::new();
    let mut table_o = Vec::new();
    let mut table_t = Vec::new();
    let base = 28 + n * 16;
    for (o, _) in &all {
        table_o.push((o.len() as u32, base + strings.len() as u32));
        strings.extend_from_slice(o.as_bytes());
        strings.push(0);
    }
    for (_, t) in &all {
        table_t.push((t.len() as u32, base + strings.len() as u32));
        strings.extend_from_slice(t.as_bytes());
        strings.push(0);
    }
    let mut out = Vec::new();
    for v in [0x950412deu32, 0, n, orig_at, trans_at, 0, 0] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for (l, o) in table_o.iter().chain(table_t.iter()) {
        out.extend_from_slice(&l.to_le_bytes());
        out.extend_from_slice(&o.to_le_bytes());
    }
    out.extend(strings);
    out
}

#[test]
fn gettext_mo_catalog() {
    let mut app = App::headless();
    let data = mo(&[
        ("Save changes?", "Änderungen speichern?"),
        ("{n} file\u{0}{n} files", "{n} Datei\u{0}{n} Dateien"),
    ]);
    let dir = std::env::temp_dir().join(format!("ccl-mo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("de.mo"), &data).unwrap();
    assert!(i18n::load_file(&dir.join("de.mo")));
    i18n::set_ui_culture(&mut app, "de");
    assert_eq!(ccl::tr!("Save changes?"), "Änderungen speichern?");
    assert_eq!(ccl::tr_n!("{n} file", "{n} files", 1), "1 Datei");
    assert_eq!(ccl::tr_n!("{n} file", "{n} files", 5), "5 Dateien");
    let _ = std::fs::remove_dir_all(&dir);
}
