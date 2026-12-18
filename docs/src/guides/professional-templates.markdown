# Professional templates

Most finished programs have the same few forms: a splash screen while
they start, an About box, a wizard or two, a settings dialog and a main
window that looks like it belongs on today's desktop. **File > New
Items...**, page **Templates**, makes them for you, laid out, wired up and
ready to change in the designer:

| Item | What it makes |
|---|---|
| **Modern Main Window** | a new project: a main window with a Mica backdrop, a navigation pane, a command bar, a status bar and pages that fade in, plus an About Box and a Settings Dialog it opens |
| **Splash Screen** | a form in the open project, shown from `main.rs` while the program starts |
| **About Box** | a form in the open project: name, version, copyright, links and credits |
| **Modern Wizard Dialog** | a form in the open project: a steps rail, sliding pages, Back / Next / Finish, a check of each page |
| **Settings Dialog** | a form in the open project: categories in a tree beside their pages, kept in the user's configuration folder |

The four forms are added to the project you have open (its `main.rs`
lists them and `Cargo.toml` gets the CCL features they use); the Modern
Main Window makes a new project. Each form is ordinary CCL: an `.rfm` you
design and a unit whose handlers are filled in, with the code it needs
after them. Every name and version comes from the project's
`Cargo.toml`, both in the form (so the designer shows it) and at run time
(`env!("CARGO_PKG_VERSION")`, so it never goes stale).

All of them use system colors, so they follow the program's style: the
pictures below are the same forms in **Windows11 Light** and **Windows11
Dark**, drawn at 200%.

## Modern Main Window

![The Modern Main Window, light](../images/template-main-window-light.png)

![The Modern Main Window, dark](../images/template-main-window-dark.png)

- **Mica backdrop** (`Backdrop = bdMica`) and a title bar that follows
  the desktop's light or dark setting (`TitleBarTheme = tbSystem`); the
  project's style is **System** (Project > Application Style), so the
  whole window turns dark with the desktop.
- **Navigation pane**: a `SplitView` of flat buttons with icons. The menu
  button collapses it to its icons (`CloseStyle = svcCompact`) and opens
  it again; Home, Documents and Reports switch the pages of a `CardPanel`
  that fades between them (`Transition = ttFade`). Settings and About sit
  at the bottom and open the Settings Dialog and the About Box.
- **Command bar**: a flat tool bar with icons and captions (New, Open,
  Save, Share, Refresh); each button has a handler that says what to do.
- **Status bar** with two panels: what happened, and light or dark.
- The theme the user picks in Settings is applied at start-up
  (`FormCreate`).

## Splash Screen

![The splash screen, light](../images/template-splash-light.png)

![The splash screen, dark](../images/template-splash-dark.png)

The logo, the program's name and version, what start-up is doing, a
progress bar and the copyright line, on a borderless window with round
corners that stays on top. Adding it to a project also puts the call in
`main.rs`, before the forms are made:

```rust
    // The splash screen, until the main form shows (splash_screen.rs).
    splash_screen::SplashForm::show_splash(&mut app);
    // rust-studio: forms (created at start-up; the first form is the main form)
    if main_form::MainForm::create(&mut app).is_none() {
```

- It **fades in** (its opacity, `AlphaBlendValue`, rises over a quarter
  of a second) and **fades out once the main form shows**, after being
  seen for at least 1.2 seconds (at most 15 seconds if no main form ever
  shows). With the desktop's reduced motion it appears and goes at once.
- It is never the main form: closing it does not end the program.
- `SplashForm::set_progress(app, "Loading settings…", 40)` reports slow
  start-up work (call it between the steps, in `main` or in the main
  form's `OnCreate`); `SplashForm::close_splash(app)` sends it away early.

## About Box

![The About box, light](../images/template-about-light.png)

![The About box, dark](../images/template-about-dark.png)

`AboutBox::show_about(app)` (the Modern Main Window's About button does
this) shows the program's icon, name, version, description and copyright,
links (`LinkLabel`: they open in the browser), and the open-source
components the program uses with their licenses. The credits are made
from `Cargo.toml`'s dependencies: a path dependency's license is read from
its manifest, a crates.io one from cargo's cache when it is on the
machine. They are a `CREDITS` table in `about_box.rs`; tools such as
`cargo about` or `cargo license` list every crate the program links if you
want them all. **Copy system info** puts the program, its version and the
operating system on the clipboard, for bug reports.

## Modern Wizard Dialog

![The wizard, light](../images/template-wizard-light.png)

![The wizard, dark](../images/template-wizard-dark.png)

A `Stepper` down the left lists the steps (Account, Project, Options,
Summary) with a check on those done; the pages are cards of a `CardPanel`
that **slide in** from the right going forward and from the left going
back. **Next** checks the page first: when something is missing or wrong
it says why in red beside the buttons, marks the step in the rail and puts
the cursor in the field to fix. Clicking a step done goes back to it. On
the last page Next becomes **Finish**, and the summary lists the answers.

```rust
if let Some(answers) = WizardDialog::run(self) {
    // answers.name, answers.email, answers.project, answers.folder, ...
}
```

Change the pages in the designer and the checks in `check` in
`wizard_dialog.rs`.

## Settings Dialog

![The settings dialog, light](../images/template-settings-light.png)

![The settings dialog, dark](../images/template-settings-dark.png)

Categories in a tree on the left (a `TreeView`) beside their pages
(a `PageList` that fades between them), like Final Forge's own Options:
**General** (open the last file, check for updates, language),
**Appearance** (theme, text size, compact layout), **Notifications** and
**Advanced** (log level, reset, where the file is). The tree lists the
pages in their order: add a page to the `PageList` and a line to the
tree's `Items`.

The values are an `observable!` struct, `Prefs`, kept by an `AppSettings`
(feature `settings`) in the user's configuration folder as JSON; **OK** and
**Apply** store them (saved at the next idle moment) and apply the theme
at once, **Reset** puts the defaults back. Anywhere in the program:

```rust
let size = SettingsDialog::prefs().borrow().font_size();
if SettingsDialog::show_settings(self) { /* OK was clicked */ }
```

Add a setting by adding a line to `Prefs`, a control to a page, and a line
each to `load_controls` and `store_controls`.
