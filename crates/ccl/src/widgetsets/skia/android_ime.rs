//! The Rust half of the input method bridge (`CclInput.java`, in the APK's `classes.dex`): finds the
//! Java class, calls it to show and hide the keyboard and to put the field's text in the mirror, and
//! runs a thread that waits for what the keyboard did and wakes the event loop.
//! Without the class (an APK built without the Java helper) `Ime::start` is `None` and the host
//! falls back to the key events of the NativeActivity.

use std::sync::{Arc, Mutex};

use android_activity::AndroidApp;
use jni::objects::{Global, JClass, JObject};

use super::android_jni as j;

use super::host::{HostEvent, ImeAction, TextField, TextKind};
use super::textinput::utf16_to_char;

const CLASS: &str = "dev.finalforge.ccl.CclInput";

pub(super) struct Ime {
    app: AndroidApp,
    class: Arc<Global<JClass<'static>>>,
    pub events: Arc<Mutex<Vec<HostEvent>>>,
}

fn input_type(f: &TextField) -> i32 {
    const CLASS_TEXT: i32 = 1;
    const CLASS_NUMBER: i32 = 2;
    const CLASS_PHONE: i32 = 3;
    let mut t = match f.kind {
        TextKind::Text => CLASS_TEXT,
        TextKind::Password => CLASS_TEXT | 0x80,
        TextKind::Number => CLASS_NUMBER,
        TextKind::Decimal => CLASS_NUMBER | 0x2000,
        TextKind::Email => CLASS_TEXT | 0x20,
        TextKind::Url => CLASS_TEXT | 0x10,
        TextKind::Phone => CLASS_PHONE,
    };
    if f.multiline {
        t |= 0x2_0000 | 0x4000; // multi line, capitalize sentences
    }
    t
}

fn ime_options(a: ImeAction) -> i32 {
    match a {
        ImeAction::None => 1,
        ImeAction::Go => 2,
        ImeAction::Search => 3,
        ImeAction::Send => 4,
        ImeAction::Next => 5,
        ImeAction::Done => 6,
    }
}

fn utf16_len_to(text: &str, chars: usize) -> i32 {
    text.chars().take(chars).map(|c| c.len_utf16() as i32).sum()
}

impl Ime {
    /// Loads the Java class and starts the thread that takes its events; `None` without the helper.
    pub fn start(app: &AndroidApp) -> Option<Ime> {
        let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) };
        let class = vm
            .attach_current_thread(
                |env| -> jni::errors::Result<Option<Global<JClass<'static>>>> {
                    let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr().cast()) };
                    let loader = j::call(
                        env,
                        &activity,
                        "getClassLoader",
                        "()Ljava/lang/ClassLoader;",
                        &[],
                    )?
                    .l()?;
                    let name = env.new_string(CLASS)?;
                    let cls = j::call(
                        env,
                        &loader,
                        "loadClass",
                        "(Ljava/lang/String;)Ljava/lang/Class;",
                        &[(&name).into()],
                    )?
                    .l()?;
                    let jc = env.cast_local::<JClass>(cls)?;
                    let ok = j::call_static(
                        env,
                        &jc,
                        "init",
                        "(Landroid/app/Activity;)Z",
                        &[(&activity).into()],
                    )?
                    .z()?;
                    Ok(if ok {
                        Some(env.new_global_ref(&jc)?)
                    } else {
                        None
                    })
                },
            )
            .ok()??;
        let class = Arc::new(class);
        let events: Arc<Mutex<Vec<HostEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let waker = app.create_waker();
        let (class2, ev2) = (class.clone(), events.clone());
        std::thread::Builder::new()
            .name("ccl-ime".into())
            .spawn(move || {
                loop {
                    // One attachment per event: its local references are freed when it ends.
                    let line =
                        vm.attach_current_thread(|env| -> jni::errors::Result<Option<String>> {
                            let o = j::call_static(
                                env,
                                class2.as_ref(),
                                "take",
                                "()Ljava/lang/String;",
                                &[],
                            )?
                            .l()?;
                            if o.is_null() {
                                Ok(None)
                            } else {
                                Ok(Some(j::string_of(env, o)?))
                            }
                        });
                    match line {
                        Ok(Some(s)) => {
                            if let Some(ev) = parse(&s) {
                                ev2.lock()
                                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                                    .push(ev);
                                waker.wake();
                            }
                        }
                        Ok(None) => {}
                        // A Java exception ends the helper (as it did); another error is tried again.
                        Err(jni::errors::Error::CaughtJavaException { .. }) => return,
                        Err(_) => {}
                    }
                }
            })
            .ok()?;
        Some(Ime {
            app: app.clone(),
            class,
            events,
        })
    }

    fn call(&self, f: impl FnOnce(&mut jni::Env, &JClass) -> jni::errors::Result<()>) {
        let vm = unsafe { jni::JavaVM::from_raw(self.app.vm_as_ptr().cast()) };
        let _ = vm.attach_current_thread(|env| f(env, self.class.as_ref()));
    }

    pub fn show(&self, f: &TextField) {
        let (ty, opt) = (input_type(f), ime_options(f.action));
        let (s, e) = (
            utf16_len_to(&f.text, f.sel.0),
            utf16_len_to(&f.text, f.sel.1),
        );
        self.call(|env, cls| {
            let t = env.new_string(&f.text)?;
            j::call_static(
                env,
                cls,
                "show",
                "(IILjava/lang/String;II)V",
                &[ty.into(), opt.into(), (&t).into(), s.into(), e.into()],
            )?;
            Ok(())
        });
    }

    pub fn hide(&self) {
        self.call(|env, cls| j::call_static(env, cls, "hide", "()V", &[]).map(|_| ()));
    }

    pub fn set_state(&self, text: &str, sel: (usize, usize)) {
        let (s, e) = (utf16_len_to(text, sel.0), utf16_len_to(text, sel.1));
        self.call(|env, cls| {
            let t = env.new_string(text)?;
            j::call_static(
                env,
                cls,
                "setState",
                "(Ljava/lang/String;II)V",
                &[(&t).into(), s.into(), e.into()],
            )?;
            Ok(())
        });
    }
}

/// An event line of `CclInput`: `T s e cs ce text`, `A action`, `K keycode meta` (separated by U+0001).
fn parse(line: &str) -> Option<HostEvent> {
    let mut it = line.splitn(6, '\u{1}');
    match it.next()? {
        "T" => {
            let n: Vec<i64> = (0..4)
                .map(|_| it.next().and_then(|v| v.parse().ok()).unwrap_or(-1))
                .collect();
            let text = it.next().unwrap_or("").to_string();
            let c = |i: i64| utf16_to_char(&text, i.max(0) as usize);
            let (a, b) = (c(n[0]), c(n[1]));
            let comp = (n[2] >= 0 && n[3] >= 0 && n[2] != n[3]).then(|| (c(n[2]), c(n[3])));
            Some(HostEvent::ImeState {
                sel: (a.min(b), a.max(b)),
                comp,
                text,
            })
        }
        "A" => {
            let a: i32 = it.next()?.parse().ok()?;
            Some(HostEvent::ImeAction(match a {
                2 => ImeAction::Go,
                3 => ImeAction::Search,
                4 => ImeAction::Send,
                5 => ImeAction::Next,
                1 => ImeAction::None,
                _ => ImeAction::Done,
            }))
        }
        "K" => {
            let code: u32 = it.next()?.parse().ok()?;
            let meta: u32 = it.next()?.parse().ok()?;
            Some(HostEvent::ImeKey { code, meta })
        }
        _ => None,
    }
}
