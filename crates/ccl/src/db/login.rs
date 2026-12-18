//! The login prompt (`db-login`): a server connection with `LoginPrompt`
//! asks for the user name and password when it connects at run time
//! (never while designed).  `OnLogin` comes first: a handler that fills
//! `user_name`/`password` and sets `handled` answers instead of the
//! prompt (from a settings store, a keyring, single sign-on).  Canceling
//! the prompt cancels the connect ([`LOGIN_CANCELLED`]).

use std::cell::RefCell;

use super::transaction::Connection;
use crate::app::App;

/// `OnLogin`: the user name proposed (the connection's `UserName`); set
/// both values and `handled` to skip the prompt.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoginArgs {
    pub user_name: String,
    pub password: String,
    pub handled: bool,
}

/// Why connecting failed: the login prompt was canceled.
pub const LOGIN_CANCELLED: &str = "the login was canceled";

type Answer = Box<dyn Fn(&str, &str) -> Option<(String, String)>>;

thread_local! {
    static ANSWER: RefCell<Option<Answer>> = const { RefCell::new(None) };
}

/// Answers the login prompts from now on instead of the dialog (tests,
/// scripted runs): `f(connection name, proposed user)` gives the user
/// name and password, `None` cancels.  `None` shows the dialog again.
pub fn set_login_answer(f: Option<Answer>) {
    ANSWER.with(|a| *a.borrow_mut() = f);
}

/// The prompt for `name`: the dialog, or the answer set in code.
fn ask(app: &mut App, name: &str, user: &str) -> Option<(String, String)> {
    if let Some(r) = ANSWER.with(|a| a.borrow().as_ref().map(|f| f(name, user))) {
        return r;
    }
    let mut v = [user.to_string(), String::new()];
    crate::dialogs::input_query_multi(
        app,
        &format!("Log in to {name}"),
        &["User name:", "\u{1}Password:"],
        &mut v,
    )
    .then(|| {
        let [u, p] = v;
        (u, p)
    })
}

/// Before `c` connects: `OnLogin`, then the prompt (with `LoginPrompt`, at
/// run time, for a server); the answer becomes its user and password.
pub(crate) fn login(app: &mut App, c: &mut dyn Connection) -> Result<(), String> {
    if !c.connection().login_prompt || c.connection().base.is_designing() {
        return Ok(());
    }
    let Some(user) = c.login_user() else {
        return Ok(());
    };
    let mut a = LoginArgs {
        user_name: user,
        ..Default::default()
    };
    crate::fire!(
        c.connection_mut().on_login,
        app,
        c.as_component_mut(),
        &mut a
    );
    if !a.handled {
        let name = c.connection().base.name().to_string();
        let (u, p) = ask(app, &name, &a.user_name).ok_or_else(|| LOGIN_CANCELLED.to_string())?;
        (a.user_name, a.password) = (u, p);
    }
    c.set_login(&a.user_name, &a.password);
    Ok(())
}
