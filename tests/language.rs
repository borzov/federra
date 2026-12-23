use element_native::{ChatError, initialize_language, tr, translated_format};

#[test]
fn english_ui_keeps_user_text_intact() {
    initialize_language("en-GB".into());
    assert_eq!(tr("Вход", "Login"), "Login");
    assert_eq!(
        ChatError::Archive.to_string(),
        "Message unavailable in local history."
    );
    let sender = "Иван";
    assert_eq!(
        translated_format!("Ответ {sender}", "Reply {sender}"),
        "Reply Иван"
    );
    initialize_language("ru-RU".into());
    assert_eq!(tr("Вход", "Login"), "Вход");
    assert_eq!(
        ChatError::Archive.to_string(),
        "Сообщение недоступно в локальном архиве."
    );
}
