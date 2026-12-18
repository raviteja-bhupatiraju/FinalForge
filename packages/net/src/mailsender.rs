//! `MailSender`: SMTP mail from a form.

use ccl::component::ComponentBase;
use ccl::prelude::*;

use crate::mail::{self, Mail, Security, Server};

ccl::ccl_enum! {
    /// How the connection to the server is secured.
    pub enum MailSecurity {
        None => "msNone",
        StartTls => "msStartTls",
        Tls => "msTls",
    }
}

impl MailSecurity {
    fn security(self) -> Security {
        match self {
            MailSecurity::None => Security::None,
            MailSecurity::StartTls => Security::StartTls,
            MailSecurity::Tls => Security::Tls,
        }
    }
}

/// `OnSent`: the server took the mail.
#[derive(Clone, Debug, Default)]
pub struct SentArgs {
    pub to: String,
    pub subject: String,
}

/// `OnError`: the mail was not sent.
#[derive(Clone, Debug, Default)]
pub struct MailErrorArgs {
    pub message: String,
}

/// `MailSender`: `Host`, `Security`, `UserName`, `Password` (or
/// `PasswordEnv`, the name of an environment variable that holds it), then
/// fill `From`, `To`, `Subject`, `Body` and call `Send`, or `SendTo`.  The
/// answer comes to `OnSent` or `OnError` on the UI thread (with `Async` off,
/// before `Send` returns).
pub struct MailSender {
    base: ComponentBase,
    pub host: String,
    /// 0: the usual port of `Security` (587, 465, 25).
    pub port: i64,
    pub security: MailSecurity,
    pub user_name: String,
    pub password: String,
    pub password_env: String,
    /// `AllowInsecureAuth`: send the password even without TLS to a remote host.
    pub allow_insecure_auth: bool,
    pub timeout_ms: i64,
    pub async_mode: bool,
    pub from: String,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: String,
    pub html: bool,
    pub attachments: Vec<String>,
    busy: bool,
    pub on_sent: Event<SentArgs>,
    pub on_error: Event<MailErrorArgs>,
}

impl std::fmt::Debug for MailSender {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MailSender({})", self.host)
    }
}

impl Default for MailSender {
    fn default() -> Self {
        MailSender {
            base: ComponentBase::default(),
            host: String::new(),
            port: 0,
            security: MailSecurity::StartTls,
            user_name: String::new(),
            password: String::new(),
            password_env: String::new(),
            allow_insecure_auth: false,
            timeout_ms: 30_000,
            async_mode: true,
            from: String::new(),
            to: String::new(),
            cc: String::new(),
            bcc: String::new(),
            subject: String::new(),
            body: String::new(),
            html: false,
            attachments: Vec::new(),
            busy: false,
            on_sent: Event::new(),
            on_error: Event::new(),
        }
    }
}

ccl::impl_component!(MailSender, class = "MailSender", base = base);
impl Component for MailSender {}

impl MailSender {
    /// A send is in flight.
    pub fn is_busy(&self) -> bool {
        self.busy
    }

    /// `Send` with `To`, `Subject` and `Body` given.
    pub fn send_to(&mut self, app: &mut App, to: &str, subject: &str, body: &str) {
        self.to = to.into();
        self.subject = subject.into();
        self.body = body.into();
        self.send(app);
    }

    /// Sends the mail the properties describe.
    pub fn send(&mut self, app: &mut App) {
        if self.busy {
            self.fail(app, "a mail is being sent".into());
            return;
        }
        let password = match self.password_env.trim() {
            "" => self.password.clone(),
            var => match std::env::var(var) {
                Ok(p) => p,
                Err(_) => {
                    self.fail(
                        app,
                        format!("the environment variable {var} (PasswordEnv) is not set"),
                    );
                    return;
                }
            },
        };
        let server = Server {
            host: self.host.clone(),
            port: self.port.clamp(0, 65535) as u16,
            security: self.security.security(),
            user: self.user_name.clone(),
            password,
            timeout_ms: self.timeout_ms.max(0) as u64,
            allow_insecure_auth: self.allow_insecure_auth,
        };
        let mail = Mail {
            from: self.from.clone(),
            to: self.to.clone(),
            cc: self.cc.clone(),
            bcc: self.bcc.clone(),
            subject: self.subject.clone(),
            body: self.body.clone(),
            html: self.html,
            attachments: self.attachments.clone(),
        };
        self.busy = true;
        if !self.async_mode {
            let result = mail::send(&server, &mail);
            self.finished(app, mail, result);
            return;
        }
        let (me, sender) = (self.base.id(), app.sender());
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(|| mail::send(&server, &mail))
                .unwrap_or_else(|_| Err("the mail thread panicked".to_string()));
            sender.queue(move |app| {
                app.with_taken_as::<MailSender, _>(me, |app, m| m.finished(app, mail, result));
            });
        });
    }

    fn finished(&mut self, app: &mut App, mail: Mail, result: Result<(), String>) {
        self.busy = false;
        match result {
            Ok(()) => ccl::fire!(
                self.on_sent,
                app,
                self,
                &mut SentArgs {
                    to: mail.to,
                    subject: mail.subject
                }
            ),
            Err(message) => self.fail(app, message),
        }
    }

    fn fail(&mut self, app: &mut App, message: String) {
        ccl::fire!(self.on_error, app, self, &mut MailErrorArgs { message });
    }
}

ccl::published! {
    impl MailSender {
        @base base;
        Host: Str (host);
        Port: Int (port);
        Security: Ident (security);
        UserName: Str (user_name);
        Password: Str (password);
        PasswordEnv: Str (password_env);
        AllowInsecureAuth: Bool (allow_insecure_auth);
        TimeoutMs: Int (timeout_ms);
        Async: Bool (async_mode);
        From: Str (from);
        To: Str (to);
        Cc: Str (cc);
        Bcc: Str (bcc);
        Subject: Str (subject);
        Body: Str (body);
        Html: Bool (html);
        Attachments: Strings { get(s) s.attachments.clone(); set(s, v) s.attachments = v; }
        OnSent: Event (on_sent);
        OnError: Event (on_error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn errors_come_to_on_error() {
        let mut app = App::headless();
        let m = app.create::<MailSender>(None);
        let seen = Rc::new(RefCell::new(Vec::new()));
        app.with_taken_as::<MailSender, _>(m, |app, ms| {
            ms.async_mode = false;
            let s = seen.clone();
            ms.on_error
                .add(move |_app, _sender, a| s.borrow_mut().push(a.message.clone()));
            ms.send(app);
            ms.host = "127.0.0.1".into();
            ms.password_env = "CCL_NET_NO_SUCH_VARIABLE".into();
            ms.send(app);
            assert!(!ms.is_busy());
        });
        let seen = seen.borrow();
        assert_eq!(seen.len(), 2);
        assert!(seen[1].contains("CCL_NET_NO_SUCH_VARIABLE"), "{seen:?}");
    }
}
