//! The Skia / Material Gallery templates of the languages that use CCL through its C ABI, and their Android target.
//!
//! * The form is [`common::GALLERY_RFM`](super::common::GALLERY_RFM) in every language; each language writes its own
//!   handlers (see `common::skia_gallery`).
//! * On Android the APK holds two libraries per ABI: `libccl.so` (CCL's C ABI built with the `skia` and `material`
//!   features; it is the NativeActivity: `android_main` is in it) and `libapp.so` (the language's code built with the
//!   NDK), which `android_main` loads and starts through its exported `int ccl_app_main(void)`.  The project gets
//!   `android/AndroidManifest.xml` and `build-android.ps1` (options `-Abis`, `-Run`, `-Serial` like the Rust projects').
//!
//! [`script`] and [`manifest`] fill the templates under `crates/forge-core/templates/android-ndk/`.

use std::path::Path;

/// The languages whose Android build is implemented (the others: see docs/src/ccl/guides/skia-languages.markdown).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AndroidLang {
    Cpp,
    Nim,
}

const SCRIPT: &str = include_str!("../../templates/android-ndk/build-android.ps1");
const MANIFEST: &str = include_str!("../../templates/android-ndk/AndroidManifest.xml");
const PRE_CPP: &str = include_str!("../../templates/android-ndk/pre-cpp.ps1");
const LANG_CPP: &str = include_str!("../../templates/android-ndk/lang-cpp.ps1");
const LANG_NIM: &str = include_str!("../../templates/android-ndk/lang-nim.ps1");
const NIM_SHIM: &str = include_str!("../../templates/skia-gallery/nim/android_shim.c");

pub const CPP_UNIT_HPP: &str = include_str!("../../templates/skia-gallery/cpp/unit1.hpp");
pub const CPP_UNIT_CPP: &str = include_str!("../../templates/skia-gallery/cpp/unit1.cpp");
pub const CPP_MAIN: &str = include_str!("../../templates/skia-gallery/cpp/main.cpp");
pub const CPP_ANDROID_ENTRY: &str =
    include_str!("../../templates/skia-gallery/cpp/android_entry.cpp");

impl AndroidLang {
    pub fn name(self) -> &'static str {
        match self {
            AndroidLang::Cpp => "C++",
            AndroidLang::Nim => "Nim",
        }
    }
}

/// The Android package name for a project named `name`: `dev.finalforge.<letters and digits>`.
pub fn package_name(name: &str) -> String {
    let id: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    let id = if id.is_empty() || id.starts_with(|c: char| c.is_ascii_digit()) {
        format!("app{id}")
    } else {
        id
    };
    format!("dev.finalforge.{id}")
}

/// `AndroidManifest.xml` for the project: the package and the label (XML-escaped).
pub fn manifest(name: &str) -> String {
    let esc = |t: &str| {
        t.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('"', "&quot;")
    };
    MANIFEST
        .replace("@PACKAGE@", &package_name(name))
        .replace("@LABEL@", &esc(name))
}

/// `build-android.ps1` for a project: `main` is the program's main module (Nim), `apk` the APK's file name without extension.
pub fn script(lang: AndroidLang, main: &str, apk: &str) -> String {
    let (pre, build, needs) = match lang {
        AndroidLang::Cpp => (
            PRE_CPP.to_string(),
            LANG_CPP.to_string(),
            ", and the NDK's clang++ (it comes with the NDK)",
        ),
        AndroidLang::Nim => (
            String::new(),
            LANG_NIM.replace("@MAIN@", main),
            ", and Nim (nim.exe on the PATH)",
        ),
    };
    SCRIPT
        .replace("#@PRE@", pre.trim_end())
        .replace("#@LANG_BUILD@", build.trim_end())
        .replace("@LANG@", lang.name())
        .replace("@NEEDS@", needs)
        .replace("@APKNAME@", apk)
}

/// Writes the Android target of a project in `dir` (`name`: the project's name; `main`: its main module's stem):
/// `android/AndroidManifest.xml`, `build-android.ps1` and the language's entry file.
pub fn write_android_files(dir: &Path, lang: AndroidLang, name: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir.join("android"))?;
    std::fs::write(
        dir.join("android").join("AndroidManifest.xml"),
        manifest(name),
    )?;
    std::fs::write(dir.join("build-android.ps1"), script(lang, name, name))?;
    match lang {
        AndroidLang::Cpp => {
            std::fs::write(dir.join("src").join("android_entry.cpp"), CPP_ANDROID_ENTRY)?
        }
        AndroidLang::Nim => {
            std::fs::create_dir_all(dir.join("src"))?;
            std::fs::write(dir.join("src").join("android_shim.c"), NIM_SHIM)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names_are_valid() {
        assert_eq!(package_name("My App-2"), "dev.finalforge.myapp2");
        assert_eq!(package_name("2fast"), "dev.finalforge.app2fast");
        assert_eq!(package_name("---"), "dev.finalforge.app");
    }

    #[test]
    fn scripts_have_the_options_of_the_rust_ones_and_no_placeholders() {
        for lang in [AndroidLang::Cpp, AndroidLang::Nim] {
            let s = script(lang, "demo", "demo");
            for opt in ["$Abis", "[switch]$Run", "$Serial", "$Platform"] {
                assert!(s.contains(opt), "{lang:?}: {opt}");
            }
            for ph in [
                "@LANG",
                "@MAIN",
                "@APKNAME",
                "@NEEDS",
                "#@PRE",
                "#@LANG_BUILD",
            ] {
                assert!(!s.contains(ph), "{lang:?}: {ph} is left");
            }
            assert!(s.contains("libccl.so") && s.contains("libapp.so"));
            assert!(s.contains("-s', $Serial"), "adb gets the serial");
        }
        assert!(script(AndroidLang::Nim, "demo", "demo").contains("src\\demo.nim"));
        assert!(script(AndroidLang::Nim, "demo", "demo").contains("--noMain:on"));
        assert!(script(AndroidLang::Cpp, "demo", "demo").contains("unit1_rfm.h"));
    }

    #[test]
    fn manifest_names_the_activity_library_and_escapes() {
        let m = manifest("A & B");
        assert!(
            m.contains("android:value=\"ccl\"")
                && m.contains("A &amp; B")
                && m.contains("package=\"dev.finalforge.ab\"")
        );
    }

    #[test]
    fn the_entry_files_export_ccl_app_main() {
        assert!(CPP_ANDROID_ENTRY.contains("extern \"C\" int ccl_app_main(void)"));
        assert!(NIM_SHIM.contains("int ccl_app_main(void)") && NIM_SHIM.contains("NimMain()"));
        assert!(
            CPP_UNIT_CPP.contains("ccl_material_dark")
                && CPP_UNIT_CPP.contains("FilledButtonClick")
        );
    }

    #[test]
    fn the_gallery_form_has_the_handlers_and_the_full_control_set() {
        let rfm = super::super::common::GALLERY_RFM;
        for h in [
            "OnClick = FilledButtonClick",
            "OnChange = DarkSwitchChange",
            "OnSelect = NavSelect",
        ] {
            assert!(rfm.contains(h), "{h}");
        }
        assert!(rfm.lines().count() > 1000);
        let lower = super::super::common::gallery_rfm(true);
        assert!(
            lower.contains("object appBar: MdAppBar")
                && lower.contains("OnSelect = navSelect")
                && lower.contains("object filledButton: MdButton")
        );
        assert!(
            super::super::capi::uses_material(rfm),
            "its Runtime is a Skia one"
        );
        // Every class it uses is one the C ABI registers (classes.txt).
        let classes = include_str!("../../../../bindings/capi/classes.txt");
        let known: Vec<&str> = classes
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_whitespace().next())
            .collect();
        for l in rfm.lines() {
            if let Some((_, c)) = l
                .trim_start()
                .strip_prefix("object ")
                .and_then(|r| r.split_once(':'))
            {
                assert!(known.contains(&c.trim()), "{c} is not in classes.txt");
            }
        }
    }
}
