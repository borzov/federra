use element_native::{TextSpan, formatting};
use gpui_kit::App;

pub(super) fn pasted(cx: &App) -> Option<Vec<TextSpan>> {
    if let Some(item) = cx.read_from_clipboard()
        && let Some(metadata) = item.metadata()
        && let Some(html) = metadata.strip_prefix("federra-html:")
    {
        let spans = formatting::from_html(html);
        return (!spans.is_empty()).then_some(spans);
    }
    #[cfg(target_os = "macos")]
    {
        native_html(&objc2_app_kit::NSPasteboard::generalPasteboard())
    }
    #[cfg(target_os = "windows")]
    {
        use windows::ApplicationModel::DataTransfer::{
            Clipboard, HtmlFormatHelper, StandardDataFormats,
        };
        let item = Clipboard::GetContent().ok()?;
        if !item.Contains(&StandardDataFormats::Html().ok()?).ok()? {
            return None;
        }
        let request = item.GetHtmlFormatAsync().ok()?;
        // shortcut: delayed providers paste plain text, use async paste if needed.
        if request.Status().ok()? != windows_future::AsyncStatus::Completed {
            return None;
        }
        let html = HtmlFormatHelper::GetStaticFragment(&request.GetResults().ok()?).ok()?;
        parse(&html.to_string_lossy())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    None
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
fn parse(html: &str) -> Option<Vec<TextSpan>> {
    let spans = formatting::from_clipboard_html(html);
    (!spans.is_empty()).then_some(spans)
}

#[cfg(target_os = "macos")]
fn native_html(board: &objc2_app_kit::NSPasteboard) -> Option<Vec<TextSpan>> {
    let html = board.stringForType(&objc2_foundation::NSString::from_str("public.html"))?;
    parse(&html.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "desktop-tests")]
    #[test]
    fn paste_prefers_federra_metadata_to_plain_text() {
        gpui_kit::TestAppContext::single().update(|cx| {
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string_with_metadata(
                "text".into(),
                "federra-html:<em>text</em>".into(),
            ));
            let spans = pasted(cx).unwrap();
            assert!(spans[0].italic);
            assert_eq!(spans[0].text, "text");
        });
    }

    #[test]
    fn paste_keeps_basic_inline_styles_and_drops_active_content() {
        let spans = parse(r#"<span style="font-weight: 700; font-style: italic; text-decoration: underline"><a href="javascript:bad()">Word</a></span><script>hidden</script>"#).unwrap();
        assert_eq!(spans.len(), 1);
        let word = &spans[0];
        assert_eq!(word.text, "Word");
        assert!(word.bold && word.italic && word.underline && word.link.is_none());
        assert!(parse("<script>hidden</script>").is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_pasteboard_reads_public_html() {
        use objc2_foundation::NSString;
        let board = objc2_app_kit::NSPasteboard::pasteboardWithUniqueName();
        assert!(board.setString_forType(
            &NSString::from_str("<b>Фото</b>"),
            &NSString::from_str("public.html")
        ));
        let spans = native_html(&board).unwrap();
        board.clearContents();
        assert!(spans[0].bold);
        assert_eq!(spans[0].text, "Фото");
    }
}
