use super::*;
#[test]
fn folders_never_collide_with_archive_or_builtin_tags() {
    assert!(folder_tag("  ").is_err());
    assert!(folder_tag("a\nb").is_err());
    assert!(folder_tag(&"a".repeat(65)).is_err());
    assert!(folder_tag(&"я".repeat(64)).is_ok());
    assert_ne!(folder_tag("archive").unwrap(), ARCHIVE);
    assert_eq!(folder_tag("  Работа  ").unwrap(), "u.folder.Работа");
}
#[test]
fn widgets_cannot_execute_code_or_receive_implicit_session_data() {
    for bad in [
        "javascript:alert(1)",
        "https://u@a.org",
        "http://host",
        "https://a.org/$matrix_user_id",
        "file:///etc",
    ] {
        assert!(widget_link(bad).is_err());
    }
    assert!(widget_link("https://example.org/calendar").is_ok());
}
