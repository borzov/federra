use super::{APP_ID, Notice, Quick, QuickRequest, Request, Sender, Target, tr};
use windows::UI::Notifications::{NotificationSetting, ToastNotificationManager};

pub(super) fn clear() {
    if let Ok(history) = ToastNotificationManager::History() {
        let _ = history.ClearWithId(&APP_ID.into());
    }
}

pub(super) fn authorize() -> Result<(), &'static str> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))
        .map_err(|_| tr::windows_notification_registration())?;
    key.set_value("DisplayName", &"Federra")
        .map_err(|_| tr::windows_notification_registration())?;
    let setting = ToastNotificationManager::CreateToastNotifierWithId(&APP_ID.into())
        .and_then(|notifier| notifier.Setting())
        .map_err(|_| tr::windows_notification_registration())?;
    match setting {
        NotificationSetting::Enabled => Ok(()),
        NotificationSetting::DisabledByGroupPolicy => Err(tr::windows_notification_policy()),
        NotificationSetting::DisabledForApplication | NotificationSetting::DisabledForUser => {
            Err(tr::windows_notification_disabled())
        }
        _ => Err(tr::windows_notification_registration()),
    }
}

pub(super) fn clear_profile(tag: &str) -> bool {
    ToastNotificationManager::History()
        .and_then(|history| history.RemoveGroupWithId(&tag.into(), &APP_ID.into()))
        .is_ok()
}

fn toast_xml(locked: bool) -> String {
    // Only application labels belong in the template. Message data is always text.
    let actions = if locked {
        String::new()
    } else {
        format!(
            r#"<actions><input id="body" type="text" placeHolderContent="{}"/>
        <action content="{}" arguments="reply" hint-inputId="body"/>
        <action content="{}" arguments="read"/>
        <action content="{}" arguments="mute"/></actions>"#,
            tr::message(),
            tr::reply(),
            tr::mark_read_action(),
            tr::mute_chat()
        )
    };
    format!(
        r#"<toast><visual><binding template="ToastGeneric"><text/><text/></binding></visual>{actions}</toast>"#
    )
}

pub(super) fn show(
    n: Notice,
    tag: String,
    tx: Sender<Request>,
    locked: bool,
) -> windows::core::Result<()> {
    use windows::{
        Data::Xml::Dom::XmlDocument,
        Foundation::{IPropertyValue, TypedEventHandler},
        UI::Notifications::{ToastActivatedEventArgs, ToastNotification},
        core::{IInspectable, Interface, h},
    };
    let xml = XmlDocument::new()?;
    xml.LoadXml(&toast_xml(locked).into())?;
    let texts = xml.GetElementsByTagName(h!("text"))?;
    for (i, text) in [n.title, n.body].into_iter().enumerate() {
        texts
            .Item(i as u32)?
            .AppendChild(&xml.CreateTextNode(&text.into())?)?;
    }
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    if !tag.is_empty() {
        toast.SetGroup(&tag.as_str().into())?;
    }
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
        move |_, args| {
            let args = args.ok()?.cast::<ToastActivatedEventArgs>()?;
            let id = args.Arguments()?.to_string_lossy();
            let request = if id.is_empty() {
                Request::Open(Target {
                    room: n.room.clone(),
                    event: None,
                    tag: Some(tag.clone()),
                })
            } else {
                let text = if id == "reply" {
                    Some(
                        args.UserInput()?
                            .Lookup(h!("body"))?
                            .cast::<IPropertyValue>()?
                            .GetString()?
                            .to_string_lossy(),
                    )
                } else {
                    None
                };
                let Some(action) = Quick::parse(&id, text) else {
                    return Ok(());
                };
                Request::Action(QuickRequest {
                    room: n.room.clone(),
                    event: n.event.clone(),
                    tag: tag.clone(),
                    action,
                })
            };
            let _ = tx.try_send(request);
            Ok(())
        },
    ))?;
    ToastNotificationManager::CreateToastNotifierWithId(&APP_ID.into())?.Show(&toast)
}

#[test]
fn locked_toast_has_no_quick_actions() {
    let locked = toast_xml(true);
    assert!(locked.contains("<visual>"));
    assert!(!locked.contains("<actions>"));
    let open = toast_xml(false);
    for action in ["reply", "read", "mute"] {
        assert!(open.contains(&format!("arguments=\"{action}\"")));
    }
}
