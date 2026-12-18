//! `LoginDialog` (`TJvLoginDialog`): asks for a user name and a password,
//! lets `OnCheck` decide, allows `MaxPasswordAttempts` tries and can
//! remember the last user name in an app storage.

use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId, Operation};
use crate::event::Event;
use crate::types::*;

use super::appstorage::{app_storage, app_storage_mut};

/// `OnCheck`: the user name and password typed; clear `valid` to refuse.
#[derive(Clone, Debug, PartialEq)]
pub struct LoginCheckArgs {
    pub user_name: String,
    pub password: String,
    pub valid: bool,
}

/// `LoginDialog`.
#[derive(Debug)]
pub struct LoginDialog {
    pub(crate) base: ComponentBase,
    pub caption: String,
    pub user_name_caption: String,
    pub password_caption: String,
    /// `UserName`: proposed before `execute`, typed after.
    pub user_name: String,
    /// `Password`: typed (never stored in the form).
    pub password: String,
    pub allow_empty_password: bool,
    /// `MaxPasswordAttempts`: tries before `execute` gives up (0: no limit).
    pub max_password_attempts: i32,
    /// `AttemptNumber`: tries used by the last `execute`.
    pub attempt_number: i32,
    /// `InvalidMessage`: shown after a refused try.
    pub invalid_message: String,
    pub(crate) app_storage: Option<ComponentId>,
    pub app_storage_path: String,
    pub on_check: Event<LoginCheckArgs>,
    pub on_cancel: Event<()>,
}

impl Default for LoginDialog {
    fn default() -> Self {
        LoginDialog {
            base: ComponentBase::default(),
            caption: "Login".into(),
            user_name_caption: "&User name:".into(),
            password_caption: "&Password:".into(),
            user_name: String::new(),
            password: String::new(),
            allow_empty_password: false,
            max_password_attempts: 3,
            attempt_number: 0,
            invalid_message: "Invalid user name or password.".into(),
            app_storage: None,
            app_storage_path: "Login".into(),
            on_check: Event::new(),
            on_cancel: Event::new(),
        }
    }
}

impl LoginDialog {
    /// `Execute`: `true` when a try was accepted.
    pub fn execute(&mut self, app: &mut App) -> bool {
        if let Some(st) = self.app_storage.and_then(|s| app_storage(app, s))
            && self.user_name.is_empty()
        {
            self.user_name = st.read_string(&format!("{}/UserName", self.app_storage_path), "");
        }
        self.attempt_number = 0;
        let prompts = [
            self.user_name_caption.clone(),
            format!("\u{1}{}", self.password_caption),
        ];
        loop {
            let mut values = [self.user_name.clone(), String::new()];
            let p: Vec<&str> = prompts.iter().map(String::as_str).collect();
            if !crate::dialogs::input_query_multi(app, &self.caption, &p, &mut values) {
                crate::fire!(self.on_cancel, app, self, &mut ());
                return false;
            }
            let [user, password] = values;
            self.user_name = user;
            if password.is_empty() && !self.allow_empty_password {
                app.message_dlg(
                    &self.caption,
                    "Please enter a password.",
                    MsgDlgType::Warning,
                    MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                );
                continue;
            }
            self.attempt_number += 1;
            let mut a = LoginCheckArgs {
                user_name: self.user_name.clone(),
                password,
                valid: true,
            };
            crate::fire!(self.on_check, app, self, &mut a);
            if a.valid {
                self.password = a.password;
                let (path, user) = (
                    format!("{}/UserName", self.app_storage_path),
                    self.user_name.clone(),
                );
                if let Some(st) = self.app_storage.and_then(|s| app_storage_mut(app, s)) {
                    st.write_string(&path, &user);
                }
                return true;
            }
            if self.max_password_attempts > 0 && self.attempt_number >= self.max_password_attempts {
                return false;
            }
            app.message_dlg(
                &self.caption,
                &self.invalid_message,
                MsgDlgType::Error,
                MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
            );
        }
    }
}

crate::impl_component!(LoginDialog, class = "LoginDialog", base = base);

impl Component for LoginDialog {
    fn notification(&mut self, _app: &mut App, component: ComponentId, op: Operation) {
        if op == Operation::Remove && self.app_storage == Some(component) {
            self.app_storage = None;
        }
    }
}

crate::published! {
    impl LoginDialog {
        @base base;
        Caption: Str { get(s) s.caption.clone(); set(s, v) s.caption = v; }
        UserNameCaption: Str { get(s) s.user_name_caption.clone(); set(s, v) s.user_name_caption = v; }
        PasswordCaption: Str { get(s) s.password_caption.clone(); set(s, v) s.password_caption = v; }
        UserName: Str { get(s) s.user_name.clone(); set(s, v) s.user_name = v; }
        AllowEmptyPassword: Bool { get(s) s.allow_empty_password; set(s, v) s.allow_empty_password = v; }
        MaxPasswordAttempts: Int { get(s) s.max_password_attempts; set(s, v) s.max_password_attempts = v; }
        InvalidMessage: Str { get(s) s.invalid_message.clone(); set(s, v) s.invalid_message = v; }
        AppStorage: Ref { get(s) s.app_storage; set(s, v) s.app_storage = v; }
        AppStoragePath: Str { get(s) s.app_storage_path.clone(); set(s, v) s.app_storage_path = v; }
        OnCheck: Event (on_check);
        OnCancel: Event (on_cancel);
    }
}
