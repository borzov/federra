//! Translate only UI literals. Message bodies, IDs and user-supplied names stay untouched.
use std::sync::OnceLock;

static ENGLISH: OnceLock<bool> = OnceLock::new();

fn prefers_english(locales: impl IntoIterator<Item = impl AsRef<str>>) -> bool {
    for tag in locales {
        let lang = tag.as_ref().split(['-', '_']).next().unwrap_or_default();
        if lang.eq_ignore_ascii_case("ru") {
            return false;
        }
        if lang.eq_ignore_ascii_case("en") {
            return true;
        }
    }
    false
}

#[uniffi::export]
pub fn initialize_language(language: String) {
    ENGLISH.get_or_init(|| prefers_english([language]));
}

pub fn desktop_language() -> &'static str {
    if *ENGLISH.get_or_init(|| {
        prefers_english(
            std::env::var("ELEMENT_LANGUAGE")
                .into_iter()
                .chain(sys_locale::get_locales()),
        )
    }) {
        "en"
    } else {
        "ru"
    }
}

pub fn tr(ru: &'static str, en: &'static str) -> &'static str {
    if ENGLISH.get().copied().unwrap_or_default() {
        en
    } else {
        ru
    }
}

#[macro_export]
macro_rules! translated_format {
    ($ru:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::tr("ru", "en") == "en" {
            format!($en $(, $arg)*)
        } else {
            format!($ru $(, $arg)*)
        }
    };
}

#[test]
fn prefer_first_supported_language_and_keep_russian_fallback() {
    assert!(prefers_english(["de-DE", "en-US", "ru"]));
    assert!(!prefers_english(["ru_RU", "en"]));
    assert!(!prefers_english(["english", "de"]));
    assert!(prefers_english(["EN"]));
}
