use super::{ChatError, LEGACY};
use security_framework::{
    item::{ItemClass, ItemSearchOptions, ItemUpdateOptions, update_item},
    os::macos::keychain::{SecKeychain, SecPreferencesDomain},
};

const SERVICE: &str = "org.federra.matrix";
const NOT_FOUND: i32 = -25300; // errSecItemNotFound

pub(super) fn service(name: &str) -> Result<&'static str, ChatError> {
    // A separate container must never migrate or revoke the DMG's credentials.
    if crate::SANDBOX_PREVIEW {
        return Ok("org.federra.sandbox-preview.matrix");
    }
    let keychain = SecKeychain::default_for_domain(SecPreferencesDomain::User)
        .map_err(|_| ChatError::Storage)?;
    resolve(&keychain, name)
}

fn resolve(keychain: &SecKeychain, name: &str) -> Result<&'static str, ChatError> {
    let mut query = ItemSearchOptions::new();
    query
        .keychains(std::slice::from_ref(keychain))
        .class(ItemClass::generic_password())
        .account(name)
        .service(LEGACY);
    // Keep the original lookup key and ACL. Only replace the default display label.
    match query.search() {
        Ok(_) => {
            query.label(LEGACY);
            if query.search().is_ok() {
                let _ = update_item(&query, ItemUpdateOptions::new().set_label(SERVICE));
            }
            Ok(LEGACY)
        }
        Err(e) if e.code() == NOT_FOUND => Ok(SERVICE),
        Err(_) => Err(ChatError::Storage),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use security_framework::os::macos::keychain::CreateOptions;

    #[test]
    fn legacy_entry_keeps_password_and_old_lookup_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixture.keychain");
        let keychain = CreateOptions::new()
            .password("fixture")
            .create(&path)
            .unwrap();
        let account = uuid::Uuid::new_v4().to_string();
        assert_eq!(resolve(&keychain, &account).unwrap(), SERVICE);
        keychain
            .set_generic_password(LEGACY, &account, b"fixture")
            .unwrap();
        for _ in 0..2 {
            assert_eq!(resolve(&keychain, &account).unwrap(), LEGACY);
            ItemSearchOptions::new()
                .keychains(std::slice::from_ref(&keychain))
                .class(ItemClass::generic_password())
                .account(&account)
                .service(LEGACY)
                .label(SERVICE)
                .search()
                .unwrap();
        }
        assert!(
            ItemSearchOptions::new()
                .keychains(std::slice::from_ref(&keychain))
                .class(ItemClass::generic_password())
                .account(&account)
                .service(LEGACY)
                .label(LEGACY)
                .search()
                .is_err()
        );
        let (data, _) = keychain.find_generic_password(LEGACY, &account).unwrap();
        assert!(&*data == b"fixture");
        assert!(keychain.find_generic_password(SERVICE, &account).is_err());
    }
}
