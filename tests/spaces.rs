use element_native::{ChatError, initialize_language, tr};

#[test]
fn space_errors_differ_and_rate_limit_includes_the_delay() {
    for &language in tr::LANGUAGES {
        initialize_language(language.into());
        let uncertain = ChatError::SpaceUncertain.to_string();
        let alias = ChatError::SpaceAliasTaken.to_string();
        let network = ChatError::Network.to_string();
        let wait = ChatError::SpaceRateLimited { seconds: 3 }.to_string();
        let later = ChatError::SpaceRateLimited { seconds: 4 }.to_string();
        let directory = ChatError::SpaceDirectoryDenied.to_string();
        let messages = [&uncertain, &alias, &network, &wait, &directory];
        for text in messages {
            assert!(!text.is_empty(), "{language}");
        }
        for (i, left) in messages.iter().enumerate() {
            for right in messages.iter().skip(i + 1) {
                assert_ne!(left, right, "{language}");
            }
        }
        assert_ne!(wait, later, "{language}");
        assert!(wait.contains('3'), "{language}: {wait}");
        assert!(later.contains('4'), "{language}: {later}");
    }
}
