//! Text accepted by the composer.
pub fn message(input: String) -> Option<String> {
    (!input.trim().is_empty()).then_some(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_messages() {
        for text in ["", " \n\t", "\u{2003}"] {
            assert_eq!(message(text.into()), None);
        }
    }

    #[test]
    fn preserves_indentation_and_unicode() {
        let text = "  пример\n    👋  ";
        assert_eq!(message(text.into()).as_deref(), Some(text));
    }
}
