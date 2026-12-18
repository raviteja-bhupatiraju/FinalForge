//! Small helpers over the jni 0.22 API for the Android host: calls by name and signature given as text (the
//! Java half is called by name, as it was with jni 0.21), classes by name, and Java strings as `String`.
//! Every call takes the `Env` of a thread attachment (`JavaVM::attach_current_thread`), which clears a
//! pending Java exception when its closure ends.

use jni::Env;
use jni::errors::Result;
use jni::objects::{JClass, JObject, JString, JValue, JValueOwned};
use jni::signature::{RuntimeFieldSignature, RuntimeMethodSignature};
use jni::strings::JNIString;

/// `obj.name(args)` with the method's signature `sig` (`"(ILjava/lang/String;)V"`).
pub(super) fn call<'l, 'o, O: AsRef<JObject<'o>>>(
    env: &mut Env<'l>,
    obj: O,
    name: &str,
    sig: &str,
    args: &[JValue],
) -> Result<JValueOwned<'l>> {
    let sig = RuntimeMethodSignature::from_str(sig)?;
    env.call_method(obj, JNIString::new(name), sig.method_signature(), args)
}

/// `Class.name(args)` for a static method.
pub(super) fn call_static<'l>(
    env: &mut Env<'l>,
    class: &JClass<'_>,
    name: &str,
    sig: &str,
    args: &[JValue],
) -> Result<JValueOwned<'l>> {
    let sig = RuntimeMethodSignature::from_str(sig)?;
    env.call_static_method(class, JNIString::new(name), sig.method_signature(), args)
}

/// The class `name` (`"android/content/ClipData"`).
pub(super) fn class_named<'l>(env: &mut Env<'l>, name: &str) -> Result<JClass<'l>> {
    env.find_class(JNIString::new(name))
}

/// The instance field `name` of `obj` with the type `sig` (`"F"`).
pub(super) fn field<'l, 'o, O: AsRef<JObject<'o>>>(
    env: &mut Env<'l>,
    obj: O,
    name: &str,
    sig: &str,
) -> Result<JValueOwned<'l>> {
    let sig = RuntimeFieldSignature::from_str(sig)?;
    env.get_field(obj, JNIString::new(name), sig.field_signature())
}

/// A Java string object as a Rust `String`.
pub(super) fn string_of(env: &mut Env<'_>, obj: JObject<'_>) -> Result<String> {
    let s = env.cast_local::<JString>(obj)?;
    s.try_to_string(env)
}
