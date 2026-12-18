//! `tr!`, `tr_n!`, `resourcestring!` and [`ResStr`]: translatable strings
//! in code (N9).  With feature `i18n` they look the text up in the UI
//! culture's catalogs (`ccl::i18n`); without it they are the text itself,
//! so code written with them builds either way and costs nothing extra.
//! Final Forge's "Extract Strings" finds them (`ccl::i18n::extract`).

/// A `resourcestring`: a static English text that reads translated
/// (`format!("{SAVE_PROMPT}")`, `SAVE_PROMPT.get()`).  Declare them with
/// [`resourcestring!`](crate::resourcestring).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResStr(&'static str);

impl ResStr {
    pub const fn new(text: &'static str) -> ResStr {
        ResStr(text)
    }
    /// The English text (the message id).
    pub const fn id(&self) -> &'static str {
        self.0
    }
    /// The text in the UI culture.
    pub fn get(&self) -> String {
        #[cfg(feature = "i18n")]
        {
            crate::i18n::tr(self.0)
        }
        #[cfg(not(feature = "i18n"))]
        {
            self.0.to_string()
        }
    }
}

impl std::fmt::Display for ResStr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.get())
    }
}

/// Fills `{name}` placeables (what `tr!` with arguments does without a
/// catalog).
#[doc(hidden)]
pub fn fill_args(text: &str, args: &[(&str, String)]) -> String {
    // One pass: a value that itself holds `{name}` is not filled in again.
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}').and_then(|close| {
            args.iter()
                .find(|(k, _)| *k == &after[..close])
                .map(|(_, v)| (close, v))
        }) {
            Some((close, v)) => {
                out.push_str(v);
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `tr!("Save changes?")`: the text in the UI culture (a `String`);
/// `tr!("Hello {name}", name = user)` fills `{name}` after translating.
/// Without feature `i18n`: the text.
#[cfg(feature = "i18n")]
#[macro_export]
macro_rules! tr {
    ($text:literal) => {
        $crate::i18n::tr($text)
    };
    ($text:literal, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::i18n::tr_args($text, &[$((stringify!($name), ($value).to_string())),+])
    };
}

/// `tr!("Save changes?")`: the text in the UI culture (a `String`);
/// `tr!("Hello {name}", name = user)` fills `{name}` after translating.
/// Without feature `i18n`: the text.
#[cfg(not(feature = "i18n"))]
#[macro_export]
macro_rules! tr {
    ($text:literal) => {
        ::std::string::String::from($text)
    };
    ($text:literal, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::resstr::fill_args($text, &[$((stringify!($name), ($value).to_string())),+])
    };
}

/// `tr_n!("{n} file", "{n} files", count)`: the singular or plural for
/// `count` (the catalog's plural rule with `i18n-gettext`/`i18n-fluent`),
/// `{n}` filled.
#[cfg(feature = "i18n")]
#[macro_export]
macro_rules! tr_n {
    ($one:literal, $other:literal, $n:expr) => {
        $crate::i18n::tr_n($one, $other, ($n) as i64)
    };
}

/// `tr_n!("{n} file", "{n} files", count)`: the singular or plural for
/// `count`, `{n}` filled.
#[cfg(not(feature = "i18n"))]
#[macro_export]
macro_rules! tr_n {
    ($one:literal, $other:literal, $n:expr) => {{
        let n = ($n) as i64;
        $crate::resstr::fill_args(if n == 1 { $one } else { $other }, &[("n", n.to_string())])
    }};
}

/// Delphi's `resourcestring` section:
///
/// ```ignore
/// ccl::resourcestring! {
///     pub SAVE_PROMPT = "Save changes?";
///     NOT_FOUND = "File not found";
/// }
/// // ...
/// let s = SAVE_PROMPT.get();      // or format!("{SAVE_PROMPT}")
/// ```
#[macro_export]
macro_rules! resourcestring {
    ($($vis:vis $name:ident = $text:literal;)*) => {
        $(
            #[allow(non_upper_case_globals)]
            $vis static $name: $crate::resstr::ResStr = $crate::resstr::ResStr::new($text);
        )*
    };
}

/// A built-in CCL string (a dialog button, a navigator hint) in the UI
/// culture with feature `i18n`; the English text as it is without.
#[doc(hidden)]
#[cfg(feature = "i18n")]
#[macro_export]
macro_rules! bstr {
    ($e:expr) => {
        $crate::i18n::builtin($e)
    };
}

/// A built-in CCL string (a dialog button, a navigator hint) in the UI
/// culture with feature `i18n`; the English text as it is without.
#[doc(hidden)]
#[cfg(not(feature = "i18n"))]
#[macro_export]
macro_rules! bstr {
    ($e:expr) => {
        $e
    };
}

/// Sets up localization in a program (feature `i18n`): loads the
/// catalogs and culture deltas of `locale/` beside the program and of the
/// project's `src/`, then switches to the OS's UI culture
/// (`CCL_UI_CULTURE` overrides it).  Final Forge writes it into `main.rs`.
#[cfg(feature = "i18n")]
#[macro_export]
macro_rules! i18n_setup {
    ($app:expr) => {
        $crate::i18n::setup(&mut $app, concat!(env!("CARGO_MANIFEST_DIR"), "/src"))
    };
}

#[cfg(test)]
mod tests {
    #[test]
    fn args_are_filled_once() {
        let args = [("a", "{b}".to_string()), ("b", "2".to_string())];
        assert_eq!(
            super::fill_args("{a} and {b}, {c} {", &args),
            "{b} and 2, {c} {"
        );
    }
}
