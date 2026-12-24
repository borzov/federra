use element_native::{ChatError, desktop_language, initialize_language, tr};

#[test]
fn language_switch_preserves_user_text_and_falls_back_to_english() {
    initialize_language("en-GB".into());
    assert_eq!(tr::sign_in(), "Sign in");
    assert_eq!(
        ChatError::Archive.to_string(),
        "Message unavailable in local history."
    );
    let name = "Иван {name}";
    assert_eq!(tr::folder_name(&name), "Folder · Иван {name}");
    initialize_language("ru-RU".into());
    assert_eq!(tr::folder_name(&name), "Папка · Иван {name}");
    assert_eq!(
        ChatError::Archive.to_string(),
        "Сообщение недоступно в локальном архиве."
    );
    for (count, label) in [
        (1, "1 участник"),
        (12, "12 участников"),
        (22, "22 участника"),
        (111, "111 участников"),
    ] {
        assert_eq!(element_native::localize::members(count), label);
    }
    for &language in tr::LANGUAGES {
        initialize_language(language.into());
        assert_eq!(desktop_language(), language);
        assert!(tr::folder_name(&name).contains(name));
        assert!(tr::is_typing(&name).contains(name));
        assert!(tr::remove_reaction_key(&"👍").contains("👍"));
        assert!(!tr::sign_in().is_empty());
    }
    initialize_language("zh_CN".into());
    assert_eq!(desktop_language(), "zh-Hans");
    initialize_language("pt-br".into());
    assert_eq!(desktop_language(), "pt-BR");
    initialize_language("sv-SE".into());
    assert_eq!(desktop_language(), "en");
}
