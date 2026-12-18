//! Event handlers of DialogsPage (Dialogs.rfm).
//!
//! Final Forge adds a method here when you double-click an event;
//! the rest of the file is yours.  `#[ccl::handlers]` registers the
//! methods under the names the `.rfm` uses (`register(&mut
//! app.methods)`, before loading the form).

#![allow(unused_variables, unused_imports)]

use ccl::prelude::*;

ccl::form! {
    /// The form's components by their designer names (Final Forge keeps
    /// this list up to date): `self.Edit1()` is the control.
    pub DialogsPage in "Dialogs.rfm" {
        Section1: Panel,
        MdText1001: ccl::material::MdText,
        MdText1002: ccl::material::MdText,
        DlgInfo: ccl::material::MdButton,
        DlgAsk: ccl::material::MdButton,
        DlgWarn: ccl::material::MdButton,
        Section2: Panel,
        MdText2001: ccl::material::MdText,
        DlgResult: ccl::material::MdText,
        MdText2002: ccl::material::MdText,
        DlgSnack: ccl::material::MdButton,
        Section3: Panel,
        MdText3001: ccl::material::MdText,
        DlgSheet: ccl::material::MdButton,
        DlgDate: ccl::material::MdButton,
        DlgTime: ccl::material::MdButton,
        DlgColor: ccl::material::MdButton,
        DlgMenu: ccl::material::MdButton,
        Section4: Panel,
        MdText4001: ccl::material::MdText,
        DlgCopy: ccl::material::MdButton,
        DlgPaste: ccl::material::MdButton,
        DlgOpen: ccl::material::MdButton,
    }
}

#[ccl::handlers]
impl DialogsPage {
    /// Handles `OnClick` (`DlgInfoClick` in the form).
    fn dlg_info_click(&mut self, sender: &mut ccl::material::MdButton) {
        let r = self.message_dlg(
            "CCL Gallery",
            "Your changes were saved.",
            MsgDlgType::Information,
            MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
        );
        self.DlgResult().ctl.set_text(format!("You chose {r:?}"));
    }

    /// Handles `OnClick` (`DlgAskClick` in the form).
    fn dlg_ask_click(&mut self, sender: &mut ccl::material::MdButton) {
        let r = self.message_dlg(
            "CCL Gallery",
            "Delete this conversation?",
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        );
        self.DlgResult().ctl.set_text(format!("You chose {r:?}"));
    }

    /// Handles `OnClick` (`DlgWarnClick` in the form).
    fn dlg_warn_click(&mut self, sender: &mut ccl::material::MdButton) {
        let r = self.message_dlg(
            "CCL Gallery",
            "The battery is low. Continue anyway?",
            MsgDlgType::Warning,
            MsgDlgButtons::of(&[MsgDlgBtn::Cancel, MsgDlgBtn::Ok]),
        );
        self.DlgResult().ctl.set_text(format!("You chose {r:?}"));
    }

    /// Handles `OnClick` (`DlgSnackClick` in the form): a snackbar with an action, above the navigation bar.
    fn dlg_snack_click(&mut self, sender: &mut ccl::material::MdButton) {
        ccl::widgetsets::skia::snackbar(
            self,
            "Conversation archived",
            Some("Undo"),
            Some(Box::new(|| println!("gallery: undo"))),
        );
        self.DlgResult().ctl.set_text("Snackbar shown");
    }

    /// Handles `OnClick` (`DlgSheetClick` in the form).
    fn dlg_sheet_click(&mut self, sender: &mut ccl::material::MdButton) {
        let items = ["Share", "Copy link", "Move to...", "Delete"];
        let text = match ccl::widgetsets::skia::bottom_sheet(self, "Conversation", &items) {
            Some(i) => format!("Sheet: {}", items[i]),
            None => "Sheet dismissed".to_string(),
        };
        self.DlgResult().ctl.set_text(text);
    }

    /// Handles `OnClick` (`DlgDateClick` in the form).
    fn dlg_date_click(&mut self, sender: &mut ccl::material::MdButton) {
        let today = ccl::widgetsets::skia::platform::today();
        let text = match ccl::widgetsets::skia::date_picker(self, today, None, None) {
            Some((y, m, d)) => format!("Date: {y}-{m:02}-{d:02}"),
            None => "Date canceled".to_string(),
        };
        self.DlgResult().ctl.set_text(text);
    }

    /// Handles `OnClick` (`DlgTimeClick` in the form).
    fn dlg_time_click(&mut self, sender: &mut ccl::material::MdButton) {
        let text = match ccl::widgetsets::skia::time_picker(self, 9, 30, false) {
            Some((h, m)) => format!("Time: {h:02}:{m:02}"),
            None => "Time canceled".to_string(),
        };
        self.DlgResult().ctl.set_text(text);
    }

    /// Handles `OnClick` (`DlgColorClick` in the form).
    fn dlg_color_click(&mut self, sender: &mut ccl::material::MdButton) {
        let dlg = self.create::<ccl::dialogs::ColorDialog>(None);
        self[dlg].set_color(Color::Rgb(0x67, 0x50, 0xA4));
        let chosen = self
            .with_taken_as::<ccl::dialogs::ColorDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.color())
            })
            .flatten();
        self.destroy(dlg);
        let text = match chosen {
            Some(Color::Rgb(r, g, b)) => format!("Color: #{r:02X}{g:02X}{b:02X}"),
            Some(c) => format!("Color: {c:?}"),
            None => "Color canceled".to_string(),
        };
        self.DlgResult().ctl.set_text(text);
    }

    /// Handles `OnClick` (`DlgCopyClick` in the form): puts a text on the system clipboard.
    fn dlg_copy_click(&mut self, sender: &mut ccl::material::MdButton) {
        self.set_clipboard_text("Copied from the CCL gallery");
        self.DlgResult().ctl.set_text("Copied to the clipboard");
    }

    /// Handles `OnClick` (`DlgPasteClick` in the form): shows what the system clipboard holds.
    fn dlg_paste_click(&mut self, sender: &mut ccl::material::MdButton) {
        let text = self.clipboard_text();
        self.DlgResult().ctl.set_text(if text.is_empty() {
            "The clipboard is empty".to_string()
        } else {
            format!("Clipboard: {text}")
        });
    }

    /// Handles `OnClick` (`DlgOpenClick` in the form): the system document picker.
    fn dlg_open_click(&mut self, sender: &mut ccl::material::MdButton) {
        let dlg = self.create::<ccl::dialogs::OpenDialog>(None);
        let chosen = self
            .with_taken_as::<ccl::dialogs::OpenDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.file_name().to_string())
            })
            .flatten();
        self.destroy(dlg);
        self.DlgResult().ctl.set_text(match chosen {
            Some(f) if !f.is_empty() => {
                format!("File: {}", f.rsplit(['/', '\\']).next().unwrap_or(&f))
            }
            _ => "No file chosen".to_string(),
        });
    }

    /// Handles `OnClick` (`DlgMenuClick` in the form): a popup menu under the button.
    fn dlg_menu_click(&mut self, sender: &mut ccl::material::MdButton) {
        let menu = self.create::<ccl::menus::PopupMenu>(None);
        let mid = menu.id();
        let mut items = Vec::new();
        for t in ["Open", "Rename", "Share", "-", "Delete"] {
            items.push((t, self.create_menu_item(None, mid, t).id()));
        }
        // Where the finger is (a menu opens at the touch, as on Android).
        let at = self.cursor_pos();
        let picked = self.popup_menu(mid, at);
        let text = match picked.and_then(|p| items.iter().find(|(_, id)| *id == p)) {
            Some((t, _)) => format!("Menu: {t}"),
            None => "Menu dismissed".to_string(),
        };
        self.destroy(mid);
        self.DlgResult().ctl.set_text(text);
    }
}
