//! Numeric dates and membership counts shared by search and chat views.

pub fn date_formats() -> (&'static str, &'static str) {
    formats_for(crate::desktop_language())
}

fn formats_for(language: &str) -> (&'static str, &'static str) {
    match language {
        "en" => ("%m/%d/%Y", "%m/%d"),
        "fr" | "es" | "it" | "pt-BR" => ("%d/%m/%Y", "%d/%m"),
        "ja" | "zh-Hans" => ("%Y/%m/%d", "%m/%d"),
        "nl" => ("%d-%m-%Y", "%d-%m"),
        _ => ("%d.%m.%Y", "%d.%m"),
    }
}

pub fn members(n: u64) -> String {
    use crate::tr;
    match crate::desktop_language() {
        "ru" if (11..=14).contains(&(n % 100)) => tr::members_other(&n),
        "ru" if n % 10 == 1 => tr::members_one(&n),
        "ru" if (2..=4).contains(&(n % 10)) => tr::members_few(&n),
        "fr" | "pt-BR" if n == 0 => tr::members_one(&n),
        _ if n == 1 => tr::members_one(&n),
        _ => tr::members_other(&n),
    }
}

#[test]
fn date_formats_match_language() {
    assert_eq!(formats_for("en"), ("%m/%d/%Y", "%m/%d"));
    assert_eq!(formats_for("ja"), ("%Y/%m/%d", "%m/%d"));
    assert_eq!(formats_for("fr"), ("%d/%m/%Y", "%d/%m"));
}
