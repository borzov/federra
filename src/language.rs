//! Translate only UI literals. Message bodies, IDs and user-supplied names stay untouched.
use std::sync::atomic::{AtomicU8, Ordering};

const UNSET: u8 = 0;
const RUSSIAN: u8 = 1;
const ENGLISH: u8 = 2;

static LANGUAGE: AtomicU8 = AtomicU8::new(UNSET);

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

fn code(english: bool) -> u8 {
    if english { ENGLISH } else { RUSSIAN }
}

#[uniffi::export]
pub fn initialize_language(language: String) {
    LANGUAGE.store(code(prefers_english([language])), Ordering::Relaxed);
}

pub fn desktop_language() -> &'static str {
    let current = match LANGUAGE.load(Ordering::Relaxed) {
        UNSET => {
            let detected = code(prefers_english(
                std::env::var("ELEMENT_LANGUAGE")
                    .into_iter()
                    .chain(sys_locale::get_locales()),
            ));
            match LANGUAGE.compare_exchange(UNSET, detected, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => detected,
                Err(existing) => existing,
            }
        }
        existing => existing,
    };
    if current == ENGLISH { "en" } else { "ru" }
}

pub fn tr(ru: &'static str, en: &'static str) -> &'static str {
    if LANGUAGE.load(Ordering::Relaxed) == ENGLISH {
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
