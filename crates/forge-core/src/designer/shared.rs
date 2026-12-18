//! Small helpers the designer's editors and the IDE shell both use (they used to live in the shell, which the editors
//! cannot depend on): the palette's class list, command-line splitting, the lines dialog, the settings file's place.

use std::path::PathBuf;

use ccl::app::App;
use ccl::extctrls::Panel;
use ccl::forms::Form;
use ccl::stdctrls::{Button, Memo};
use ccl::types::*;

/// Classes offered on the palette (all categories, in order).
pub fn palette_classes() -> Vec<String> {
    super::palette::standard_categories()
        .into_iter()
        .flat_map(|c| c.classes)
        .collect()
}

pub use forge_kit::cmdline::split_args;

/// A modal editor for a list of lines (string lists, collections).
/// Returns the edited lines, or `None` when canceled.
pub fn edit_lines_dialog(app: &mut App, title: &str, lines: Vec<String>) -> Option<Vec<String>> {
    let f = app.create_form::<Form>();
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption(title);
        form.form.ctl.set_size(520, 360);
        form.form.set_position(Position::MainFormCenter);
    }
    let bottom = app.create_control::<Panel>(Some(f.id()), f.id());
    {
        let p = app.get_mut::<Panel>(bottom).unwrap();
        p.ctl.set_height(44);
        p.ctl.set_align(Align::Bottom);
        p.bevel_outer = BevelKind::None;
    }
    let memo = app.create_control::<Memo>(Some(f.id()), f.id());
    {
        let m = app.get_mut::<Memo>(memo).unwrap();
        m.set_align(Align::Client);
        m.set_scroll_bars(ccl::stdctrls::ScrollStyle::Both);
        m.lines_mut().set_from_vec(lines);
    }
    for (caption, result, x) in [
        ("OK", ModalResult::Ok, 330),
        ("Cancel", ModalResult::Cancel, 420),
    ] {
        let b = app.create_control::<Button>(Some(f.id()), bottom.id());
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.ctl.set_caption(caption);
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl.set_bounds(x, 9, 80, 26);
        btn.ctl
            .set_anchors(Anchors::of(&[AnchorKind::Top, AnchorKind::Right]));
    }
    app.sync();
    app.set_focus(memo.id());
    let r = app.show_modal(f.id());
    let out = (r == ModalResult::Ok).then(|| {
        app.get::<Memo>(memo)
            .map(|m| m.lines().to_vec())
            .unwrap_or_default()
    });
    app.destroy(f);
    out
}

/// `%APPDATA%\Final Forge\settings.txt` (`~/.config/final-forge/settings.txt`
/// elsewhere).
pub fn default_settings_file() -> Option<PathBuf> {
    settings_file_in(
        std::env::var_os("APPDATA"),
        std::env::var_os("XDG_CONFIG_HOME"),
        std::env::var_os("HOME"),
    )
}

/// [`default_settings_file`] for the given environment values (REL-14): a non-empty `XDG_CONFIG_HOME` wins over
/// `~/.config`, as it does for the first-start migration, the caches and the C API.
fn settings_file_in(
    appdata: Option<std::ffi::OsString>,
    xdg_config_home: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    if let Some(appdata) = appdata {
        return Some(
            PathBuf::from(appdata)
                .join("Final Forge")
                .join("settings.txt"),
        );
    }
    let config = match xdg_config_home.filter(|v| !v.is_empty()) {
        Some(x) => PathBuf::from(x),
        None => PathBuf::from(home?).join(".config"),
    };
    Some(config.join("final-forge").join("settings.txt"))
}

#[cfg(test)]
mod settings_file_tests {
    use super::*;
    use std::ffi::OsString;

    /// REL-14: `XDG_CONFIG_HOME` (when non-empty) decides where the settings file is on Linux; Windows is unchanged.
    #[test]
    fn settings_file_honors_xdg_config_home() {
        let os = |s: &str| Some(OsString::from(s));
        assert_eq!(
            settings_file_in(None, os("/x/cfg"), os("/home/u")),
            Some(PathBuf::from("/x/cfg/final-forge/settings.txt"))
        );
        assert_eq!(
            settings_file_in(None, os(""), os("/home/u")),
            Some(PathBuf::from("/home/u/.config/final-forge/settings.txt"))
        );
        assert_eq!(
            settings_file_in(None, None, os("/home/u")),
            Some(PathBuf::from("/home/u/.config/final-forge/settings.txt"))
        );
        assert_eq!(
            settings_file_in(os("/appdata"), os("/x/cfg"), os("/home/u")),
            Some(PathBuf::from("/appdata/Final Forge/settings.txt"))
        );
    }
}
