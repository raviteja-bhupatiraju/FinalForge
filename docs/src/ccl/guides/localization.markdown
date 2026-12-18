# Localization

Final Forge helps you ship a program in several languages: translated
forms, translated strings in code, number and date formats from the user's
locale, and right-to-left layouts for Arabic or Hebrew. Programs that use
none of it are exactly as small as before; Final Forge turns on CCL's
`i18n` feature only when a form needs it.

## Translating a form

Open the form in the designer and choose **Tools > Localize Form...**.

- Pick a culture in the **Culture** box (`de`, `fr-CA`, `ja`...). The
  box lists the cultures the form already has, then common ones; you can
  type any culture name.
- The grid lists every caption, hint, text and list of the form: the
  component, the property, the designed text and your translation. Leave a
  translation empty to keep the designed text.
- **Preview** opens the form translated in a window of its own.
- **Save** writes a *culture delta* beside the form: `unit1.de.rfm` next to
  `unit1.rfm`. It holds only what the culture changes, like a `.resx` file
  in .NET. You can add sizes and positions to it by hand when a longer text
  needs a wider button:

```text
object Form1: Form
  Caption = 'Kunden'
  object Button1: Button
    Caption = '&Speichern'
    Width = 96
  end
end
```

A project with a delta builds with `i18n`, and Final Forge adds
`ccl::i18n_setup!(app);` to `main.rs`. When the program starts, it loads
the deltas and catalogs of the project's `src` folder and of a `locale`
folder beside the program, and switches to the user's language
(`CCL_UI_CULTURE=de` overrides it while you test).

**Tools > Preview Form in Culture...** shows the designed form in any
culture that has a delta. Right-to-left cultures (`ar`, `he`) preview
mirrored. The designer itself always shows the form as designed.

## Strings in code

Write the strings your code shows with `tr!`:

```rust
self.status(&ccl::tr!("Saved."));
let msg = ccl::tr!("Hello {name}", name = user);
let files = ccl::tr_n!("{n} file", "{n} files", count);

ccl::resourcestring! {
    pub SAVE_PROMPT = "Save changes?";
}
```

Without the `i18n` feature these are just the English text.

**Tools > Extract Strings...** collects the strings of every form and every
`tr!`, `tr_n!` and `resourcestring!` in the project. Save them as a gettext
template (`messages.pot`), as one culture's catalog (`de.po`: translations
already in the file are kept) or as a Fluent file (`fr.ftl`). Put the
translated files in `locale/` (or `src/`). CCL reads `.po` and simple `.ftl`
files itself; turn on `i18n-fluent` for full Fluent (plurals, selectors) or
`i18n-gettext` for compiled `.mo` files.

## Switching the language at run time

`ccl::i18n::set_ui_culture(app, "fr")` re-applies the culture to every open
form: the previous culture's changes are undone, then the new delta, the
catalog strings and CCL's own captions apply. `ccl::i18n::on_culture_change`
tells your code, so it can rebuild texts it made itself.

CCL's own strings (dialog buttons, the data navigator's hints, the standard
actions, the print dialogs and the calendar) come in English, German,
French and Spanish. Add other languages with
`ccl::i18n::add_builtin_translations`.

## Numbers and dates

With `i18n`, `NumberBox`, `ValidateEdit`, `DateEdit`, `MonthCalendar`, a
field's `DisplayFormat` and chart marks use the user's separators, date
order, month and day names and first day of the week, read from Windows or
from `LC_*`/`LANG` on Linux. `ccl::i18n::set_culture(app, "de-DE")` switches
the formats and the language together.

## Right to left

Every control has `BiDiMode` (and `ParentBiDiMode`) in the Object
Inspector. `bdRightToLeft` mirrors the layout (`alLeft` becomes `alRight`,
anchors and positions flip), flips `Alignment`, and makes native controls
read right to left. A right-to-left UI culture sets it for the whole
program.
