use super::{ChatError, Notice, Sender, Target};
use windows::UI::Notifications::ToastNotificationManager;
const APP_ID: &str = "org.example.ElementNative";

pub(super) fn clear() {
    if let Ok(history) = ToastNotificationManager::History() {
        let _ = history.ClearWithId(&APP_ID.into());
    }
}

pub(super) fn authorize() -> Result<(), ChatError> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))
        .map_err(|_| ChatError::Notifications)?;
    key.set_value("DisplayName", &"Federra")
        .map_err(|_| ChatError::Notifications)
}

pub(super) fn show(n: Notice, tag: String, tx: Sender<Target>) -> bool {
    tauri_winrt_notification::Toast::new(APP_ID)
        .title(&n.title)
        .text1(&n.body)
        .on_activated(move |_| {
            let _ = tx.try_send(Target {
                room: n.room.clone(),
                tag: Some(tag.clone()),
            });
            Ok(())
        })
        .show()
        .is_ok()
}
