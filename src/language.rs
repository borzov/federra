//! Translate only UI literals. Message bodies, IDs and user-supplied names stay untouched.
use std::sync::atomic::{AtomicUsize, Ordering};

pub mod tr {
    include!(concat!(env!("OUT_DIR"), "/translations.rs"));
}

static LANGUAGE: AtomicUsize = AtomicUsize::new(usize::MAX);

fn preferred(locales: impl IntoIterator<Item = impl AsRef<str>>) -> usize {
    for tag in locales {
        let tag = tag.as_ref().replace('_', "-").to_ascii_lowercase();
        let base = tag.split('-').next().unwrap();
        let code = match base {
            "zh" if tag
                .split('-')
                .any(|p| matches!(p, "hant" | "tw" | "hk" | "mo"))
                && !tag.contains("-hans") =>
            {
                continue;
            }
            "zh" => "zh-Hans",
            "pt" => "pt-BR",
            _ => base,
        };
        if let Some(i) = tr::LANGUAGES.iter().position(|&s| s == code) {
            return i;
        }
    }
    tr::LANGUAGES.iter().position(|&s| s == "en").unwrap()
}

#[uniffi::export]
pub fn initialize_language(language: String) {
    LANGUAGE.store(preferred([language]), Ordering::Relaxed);
}

fn index() -> usize {
    let current = LANGUAGE.load(Ordering::Relaxed);
    if current != usize::MAX {
        return current;
    }
    let detected = preferred(
        std::env::var("ELEMENT_LANGUAGE")
            .into_iter()
            .chain(sys_locale::get_locales()),
    );
    LANGUAGE
        .compare_exchange(usize::MAX, detected, Ordering::Relaxed, Ordering::Relaxed)
        .map_or_else(|existing| existing, |_| detected)
}

pub fn desktop_language() -> &'static str {
    tr::LANGUAGES[index()]
}

#[test]
fn first_supported_language_wins() {
    let choose = |tags: &[&str]| tr::LANGUAGES[preferred(tags)];
    assert_eq!(choose(&["sv", "ru_RU", "en"]), "ru");
    assert_eq!(choose(&["EN-gb"]), "en");
    assert_eq!(choose(&["de-DE", "ru"]), "de");
    assert_eq!(choose(&["ja", "pt-BR"]), "ja");
    assert_eq!(choose(&["zh-Hans-HK"]), "zh-Hans");
    assert_eq!(choose(&["uk-UA"]), "en");
    assert_eq!(choose(&["zh-TW", "ru"]), "ru");
}
