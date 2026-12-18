//! The Android host's calls into the Java half (`CclActivity`, see `android_host/`) and into the framework:
//! system bar insets, bar icon colors, text size and layout direction, the Storage Access Framework pickers,
//! links and the share sheet.  Every call tolerates a missing helper class (a plain NativeActivity): it answers
//! `None`/`false` and the host falls back to its simple behavior.

use std::time::{Duration, Instant};

use jni::Env;
use jni::objects::{JIntArray, JObject, JObjectArray, JString, JValue};

use super::android_jni as j;

use super::host::Insets;
use super::platform;

/// What the system tells about the window's surroundings.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Surroundings {
    pub insets: Insets,
    pub ime: i32,
}

/// The system settings the app follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub font_scale: f32,
    pub rtl: bool,
    pub night: bool,
}

pub struct Sys {
    vm: jni::JavaVM,
    activity: *mut std::ffi::c_void,
    /// The activity is a `CclActivity` (its helper methods exist).
    pub helper: bool,
    serial: u32,
}

// The activity pointer is a global reference that lives as long as the process.
unsafe impl Send for Sys {}

impl Sys {
    pub fn new(app: &android_activity::AndroidApp) -> Option<Sys> {
        let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr().cast()) };
        let mut sys = Sys {
            vm,
            activity: app.activity_as_ptr().cast(),
            helper: false,
            serial: 0,
        };
        sys.helper = sys
            .call(|env, act| {
                let cls = env.get_object_class(act)?;
                let name = j::call(env, &cls, "getName", "()Ljava/lang/String;", &[])?.l()?;
                let s = j::string_of(env, name)?;
                Ok(s == "dev.finalforge.ccl.CclActivity")
            })
            .unwrap_or(false);
        Some(sys)
    }

    /// Runs `f` on this thread with the JNI environment and the activity; a Java exception (cleared) is `None`.
    fn call<R>(&self, f: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<R>) -> Option<R> {
        self.vm
            .attach_current_thread(|env| {
                let activity = unsafe { JObject::from_raw(env, self.activity.cast()) };
                f(env, &activity)
            })
            .ok()
    }

    /// The system bars, cutouts and keyboard around the window; `None` without the helper (or before the window
    /// is attached).
    pub fn surroundings(&self) -> Option<Surroundings> {
        if !self.helper {
            return None;
        }
        self.call(|env, act| {
            let obj = j::call(env, act, "insets", "()[I", &[])?.l()?;
            if obj.is_null() {
                return Ok(None);
            }
            let arr = env.cast_local::<JIntArray>(obj)?;
            let mut v = [0i32; 5];
            env.get_int_array_region(&arr, 0, &mut v)?;
            Ok(Some(Surroundings {
                insets: Insets {
                    left: v[0],
                    top: v[1],
                    right: v[2],
                    bottom: v[3],
                },
                ime: v[4],
            }))
        })
        .flatten()
    }

    pub fn set_bar_icons(&self, dark_status: bool, dark_nav: bool) {
        if self.helper {
            self.call(|env, act| {
                j::call(
                    env,
                    act,
                    "setBarIcons",
                    "(ZZ)V",
                    &[JValue::Bool(dark_status), JValue::Bool(dark_nav)],
                )
                .map(|_| ())
            });
        }
    }

    pub fn set_backdrop(&self, argb: u32) {
        if self.helper {
            self.call(|env, act| {
                j::call(env, act, "setBackdrop", "(I)V", &[JValue::Int(argb as i32)]).map(|_| ())
            });
        }
    }

    /// The text size factor, the layout direction and the dark mode of the activity's resources.
    pub fn settings(&self) -> Option<Settings> {
        self.call(|env, act| {
            let res = j::call(
                env,
                act,
                "getResources",
                "()Landroid/content/res/Resources;",
                &[],
            )?
            .l()?;
            let cfg = j::call(
                env,
                &res,
                "getConfiguration",
                "()Landroid/content/res/Configuration;",
                &[],
            )?
            .l()?;
            let font_scale = j::field(env, &cfg, "fontScale", "F")?.f()?;
            let ui_mode = j::field(env, &cfg, "uiMode", "I")?.i()?;
            let dir = j::call(env, &cfg, "getLayoutDirection", "()I", &[])?.i()?;
            Ok(Settings {
                font_scale,
                rtl: dir == 1,
                night: ui_mode & 0x30 == 0x20,
            })
        })
    }

    pub fn finish(&self) {
        self.call(|env, act| j::call(env, act, "finish", "()V", &[]).map(|_| ()));
    }

    pub fn open_url(&self, url: &str) -> bool {
        self.helper
            && self
                .call(|env, act| {
                    let u = env.new_string(url)?;
                    j::call(env, act, "openUrl", "(Ljava/lang/String;)V", &[(&u).into()])
                        .map(|_| ())
                })
                .is_some()
    }

    pub fn share_text(&self, text: &str) -> bool {
        self.helper
            && self
                .call(|env, act| {
                    let u = env.new_string(text)?;
                    j::call(
                        env,
                        act,
                        "shareText",
                        "(Ljava/lang/String;)V",
                        &[(&u).into()],
                    )
                    .map(|_| ())
                })
                .is_some()
    }

    fn cache_dir(&self) -> Option<String> {
        self.call(|env, act| {
            let f = j::call(env, act, "getCacheDir", "()Ljava/io/File;", &[])?.l()?;
            let p = j::call(env, &f, "getAbsolutePath", "()Ljava/lang/String;", &[])?.l()?;
            j::string_of(env, p)
        })
    }

    /// Runs the system picker and waits for it (`wait` is called about every 50 ms to keep the app's own loop
    /// alive; it returns `false` to give up).  Open and folder choices come back as local copies in the cache
    /// (a folder: a directory with copies of its files is not made; the content URI of the tree is returned);
    /// a save choice comes back as a cache path whose content is copied into the document once the app wrote it.
    pub fn pick(
        &mut self,
        mode: u8,
        mime: &str,
        name: &str,
        multiple: bool,
        wait: &mut dyn FnMut() -> bool,
    ) -> Option<Vec<String>> {
        if !self.helper {
            return None;
        }
        self.call(|env, act| {
            let m = env.new_string(mime)?;
            let n = env.new_string(name)?;
            j::call(
                env,
                act,
                "startPick",
                "(ILjava/lang/String;Ljava/lang/String;Z)V",
                &[
                    JValue::Int(mode as i32),
                    (&m).into(),
                    (&n).into(),
                    JValue::Bool(multiple),
                ],
            )
            .map(|_| ())
        })?;
        let started = Instant::now();
        let uris: Vec<String> = loop {
            let state = self.call(|env, act| {
                let obj = j::call(env, act, "pickState", "()[Ljava/lang/String;", &[])?.l()?;
                if obj.is_null() {
                    return Ok(None);
                }
                let arr = env.cast_local::<JObjectArray<JString>>(obj)?;
                let n = arr.len(env)?;
                let mut out = Vec::new();
                for i in 0..n {
                    let s = arr.get_element(env, i)?;
                    out.push(s.try_to_string(env)?);
                }
                Ok(Some(out))
            })?;
            if let Some(v) = state {
                break v;
            }
            if !wait() || started.elapsed() > Duration::from_secs(600) {
                return None;
            }
        };
        if uris.is_empty() {
            return None;
        }
        let cache = self.cache_dir()?;
        let mut out = Vec::new();
        for uri in uris {
            if mode == 2 {
                out.push(uri);
                continue;
            }
            self.serial += 1;
            let display = self.call(|env, act| {
                let u = env.new_string(&uri)?;
                let s = j::call(
                    env,
                    act,
                    "displayName",
                    "(Ljava/lang/String;)Ljava/lang/String;",
                    &[(&u).into()],
                )?
                .l()?;
                j::string_of(env, s)
            });
            let path = platform::temp_document_path(
                &cache,
                self.serial,
                &platform::document_file_name(display.as_deref(), &uri),
            );
            if let Some(dir) = std::path::Path::new(&path).parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if mode == 0 {
                let ok = self
                    .call(|env, act| {
                        let (u, p) = (env.new_string(&uri)?, env.new_string(&path)?);
                        j::call(
                            env,
                            act,
                            "copyFromUri",
                            "(Ljava/lang/String;Ljava/lang/String;)Z",
                            &[(&u).into(), (&p).into()],
                        )?
                        .z()
                    })
                    .unwrap_or(false);
                if ok {
                    out.push(path);
                }
            } else {
                // The app writes the file; a helper thread copies it into the document when it appears and
                // each time it changes (for a while).
                self.watch_save(path.clone(), uri);
                out.push(path);
            }
        }
        Some(out)
    }

    fn watch_save(&self, path: String, uri: String) {
        let vm = self.vm.clone();
        let act = self.activity as usize;
        std::thread::spawn(move || {
            let mut last: Option<(std::time::SystemTime, u64)> = None;
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(900) {
                std::thread::sleep(Duration::from_millis(700));
                let Ok(meta) = std::fs::metadata(&path) else {
                    continue;
                };
                let stamp = (meta.modified().unwrap_or(std::time::UNIX_EPOCH), meta.len());
                if last == Some(stamp) || meta.len() == 0 {
                    continue;
                }
                // Written and quiet for a moment.
                std::thread::sleep(Duration::from_millis(400));
                let Ok(meta2) = std::fs::metadata(&path) else {
                    continue;
                };
                if (
                    meta2.modified().unwrap_or(std::time::UNIX_EPOCH),
                    meta2.len(),
                ) != stamp
                {
                    continue;
                }
                last = Some(stamp);
                let _ = vm.attach_current_thread(|env| {
                    let activity = unsafe { JObject::from_raw(env, act as *mut _) };
                    let (p, u) = (env.new_string(&path)?, env.new_string(&uri)?);
                    j::call(
                        env,
                        &activity,
                        "copyToUri",
                        "(Ljava/lang/String;Ljava/lang/String;)Z",
                        &[(&p).into(), (&u).into()],
                    )
                    .map(|_| ())
                });
            }
        });
    }
}
