//! `DSADialog` (`TJvDSADialog`, "don't show again"): a message with a
//! check box; once checked, later `execute`s return the remembered answer
//! without showing anything.  The answers are kept in an app storage
//! (or, without one, for the rest of the run).

use std::cell::RefCell;
use std::collections::HashMap;

use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId, Operation};
use crate::event::Event;
use crate::stdctrls::CheckBox;
use crate::types::*;

use super::appstorage::{app_storage, app_storage_mut};

thread_local! {
    /// Answers of dialogs without an app storage: `id` -> result.
    static REMEMBERED: RefCell<HashMap<String, ModalResult>> = RefCell::new(HashMap::new());
}

/// `DSADialog`.
#[derive(Debug)]
pub struct DSADialog {
    pub(crate) base: ComponentBase,
    pub caption: String,
    /// `Text`: the message.
    pub text: String,
    pub dlg_type: MsgDlgType,
    pub buttons: MsgDlgButtons,
    /// `DefaultButton`: the button Enter presses.
    pub default_button: Option<MsgDlgBtn>,
    /// `CheckText`: the check box caption.
    pub check_text: String,
    /// `DialogID`: the key the answer is kept under (empty: the
    /// component's name).
    pub dialog_id: String,
    /// `IgnoreDSAChkMrResults`: these answers are not remembered even with
    /// the box checked (Cancel by default).
    pub ignore_results: Vec<ModalResult>,
    pub(crate) app_storage: Option<ComponentId>,
    pub app_storage_path: String,
    /// After `execute`: whether the box was checked.
    pub checked: bool,
    /// After `execute`: whether it was suppressed (nothing shown).
    pub suppressed: bool,
    pub on_show: Event<()>,
    pub on_close: Event<()>,
}

impl Default for DSADialog {
    fn default() -> Self {
        DSADialog {
            base: ComponentBase::default(),
            caption: String::new(),
            text: String::new(),
            dlg_type: MsgDlgType::Information,
            buttons: MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            default_button: None,
            check_text: "&Do not show this message again".into(),
            dialog_id: String::new(),
            ignore_results: vec![ModalResult::Cancel],
            app_storage: None,
            app_storage_path: "DSA".into(),
            checked: false,
            suppressed: false,
            on_show: Event::new(),
            on_close: Event::new(),
        }
    }
}

impl DSADialog {
    fn key(&self) -> String {
        if !self.dialog_id.is_empty() {
            self.dialog_id.clone()
        } else if !self.base.name.is_empty() {
            self.base.name.clone()
        } else {
            self.text
                .chars()
                .filter(|c| c.is_alphanumeric())
                .take(40)
                .collect()
        }
    }
    /// The remembered answer, if the message is not shown any more.
    pub fn remembered(&self, app: &App) -> Option<ModalResult> {
        let key = self.key();
        match self.app_storage.and_then(|s| app_storage(app, s)) {
            Some(st) => {
                let path = format!("{}/{key}", self.app_storage_path);
                if !st.read_boolean(&format!("{path}/Suppressed"), false) {
                    return None;
                }
                Some(
                    ModalResult::from_ident(&st.read_string(&format!("{path}/Result"), "mrOk"))
                        .unwrap_or(ModalResult::Ok),
                )
            }
            None => REMEMBERED.with(|r| r.borrow().get(&key).copied()),
        }
    }
    fn remember(&self, app: &mut App, result: Option<ModalResult>) {
        let key = self.key();
        let path = format!("{}/{key}", self.app_storage_path);
        match self.app_storage.and_then(|s| app_storage_mut(app, s)) {
            Some(st) => match result {
                Some(r) => {
                    st.write_boolean(&format!("{path}/Suppressed"), true);
                    st.write_string(&format!("{path}/Result"), r.ident());
                }
                None => st.delete_sub_tree(&path),
            },
            None => REMEMBERED.with(|m| {
                let mut m = m.borrow_mut();
                match result {
                    Some(r) => m.insert(key, r),
                    None => m.remove(&key),
                };
            }),
        }
    }
    /// Shows the message again from now on.
    pub fn reset(&mut self, app: &mut App) {
        self.remember(app, None);
    }

    /// `Execute`: the answer; the remembered one (nothing shown) after
    /// "don't show again".
    pub fn execute(&mut self, app: &mut App) -> ModalResult {
        self.checked = false;
        if let Some(r) = self.remembered(app) {
            self.suppressed = true;
            return r;
        }
        self.suppressed = false;
        crate::fire!(self.on_show, app, self, &mut ());
        let list: Vec<(String, ModalResult)> = self
            .buttons
            .iter()
            .map(|b| {
                (
                    crate::dialogs::button_caption(b).to_string(),
                    b.modal_result(),
                )
            })
            .collect();
        let f = crate::dialogs::create_message_dialog(
            app,
            &self.caption,
            &self.text,
            self.dlg_type,
            &list,
            self.default_button.map(|b| b.modal_result()),
        );
        // The check box under the buttons.
        let (w, h) = app
            .control(f)
            .map(|c| (c.ctl().width(), c.ctl().height()))
            .unwrap_or((360, 140));
        let check = app.create_named::<CheckBox>(Some(f), "DontShowAgain");
        app.set_parent(check.id(), Some(f));
        app[check].set_caption(self.check_text.as_str());
        app[check].ctl.set_bounds(16, h - 40, w - 32, 20);
        if let Some(c) = app.control_mut(f) {
            c.ctl_mut().set_size(w, h + 24);
        }
        let r = app.show_modal(f);
        self.checked = app[check].checked();
        app.destroy(f);
        if self.checked && !self.ignore_results.contains(&r) {
            self.remember(app, Some(r));
        }
        crate::fire!(self.on_close, app, self, &mut ());
        r
    }
}

/// `DSAMessageDlg`: a message with "don't show again", remembered under
/// `id` for the rest of the run.
pub fn dsa_message_dlg(
    app: &mut App,
    id: &str,
    caption: &str,
    msg: &str,
    dlg_type: MsgDlgType,
    buttons: MsgDlgButtons,
) -> ModalResult {
    let mut d = DSADialog {
        dialog_id: id.to_string(),
        caption: caption.to_string(),
        text: msg.to_string(),
        dlg_type,
        buttons,
        ..Default::default()
    };
    d.execute(app)
}

crate::impl_component!(DSADialog, class = "DSADialog", base = base);

impl Component for DSADialog {
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove && self.app_storage == Some(component) {
            self.app_storage = None;
        }
    }
}

crate::published! {
    impl DSADialog {
        @base base;
        Caption: Str { get(s) s.caption.clone(); set(s, v) s.caption = v; }
        Text: Str { get(s) s.text.clone(); set(s, v) s.text = v; }
        DlgType: Ident { get(s) s.dlg_type; set(s, v) s.dlg_type = v; }
        Buttons: Set { get(s) s.buttons; set(s, v) s.buttons = v; }
        CheckText: Str { get(s) s.check_text.clone(); set(s, v) s.check_text = v; }
        DialogID: Str { get(s) s.dialog_id.clone(); set(s, v) s.dialog_id = v; }
        AppStorage: Ref { get(s) s.app_storage; set(s, v) s.app_storage = v; }
        AppStoragePath: Str { get(s) s.app_storage_path.clone(); set(s, v) s.app_storage_path = v; }
        OnShow: Event (on_show);
        OnClose: Event (on_close);
    }
}
