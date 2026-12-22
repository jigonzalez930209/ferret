//! Passwords of saved servers, kept by the system's keyring (GNOME Keyring, KWallet…)
//! and never by Ferret.
//!
//! Servers are mounted through GVFS, so this too is for Linux only: elsewhere
//! [`available`] is false and nothing is offered. Every call may wait for the user to
//! unlock the keyring: call from a worker.

pub fn available() -> bool {
    cfg!(target_os = "linux")
}

#[cfg(target_os = "linux")]
mod keyring {
    use std::collections::HashMap;

    use secret_service::blocking::SecretService;
    use secret_service::{EncryptionType, Error};

    fn keys(address: &str) -> HashMap<&str, &str> {
        HashMap::from([("application", "ferret-rs"), ("address", address)])
    }

    pub fn save(address: &str, password: &str) -> Result<(), Error> {
        let service = SecretService::connect(EncryptionType::Dh)?;
        let collection = service.get_default_collection()?;
        collection.ensure_unlocked()?;
        let label = format!("Ferret: {address}");
        collection.create_item(&label, keys(address), password.as_bytes(), true, "text/plain")?;
        Ok(())
    }

    pub fn load(address: &str) -> Result<Option<String>, Error> {
        let service = SecretService::connect(EncryptionType::Dh)?;
        let found = service.search_items(keys(address))?;
        let Some(item) = found.unlocked.first().or_else(|| found.locked.first()) else {
            return Ok(None);
        };
        item.ensure_unlocked()?;
        Ok(String::from_utf8(item.get_secret()?).ok())
    }

    pub fn forget(address: &str) -> Result<(), Error> {
        let service = SecretService::connect(EncryptionType::Dh)?;
        let found = service.search_items(keys(address))?;
        for item in found.unlocked.iter().chain(&found.locked) {
            item.ensure_unlocked()?;
            item.delete()?;
        }
        Ok(())
    }
}

/// Keeps the password of `address`, in place of the one there was.
#[cfg(target_os = "linux")]
pub fn save(address: &str, password: &str) -> Result<(), String> {
    keyring::save(address, password).map_err(|e| e.to_string())
}

#[cfg(target_os = "linux")]
pub fn load(address: &str) -> Option<String> {
    keyring::load(address)
        .inspect_err(|e| log::info!("no keyring: {e}"))
        .ok()
        .flatten()
}

#[cfg(target_os = "linux")]
pub fn forget(address: &str) -> Result<(), String> {
    keyring::forget(address).map_err(|e| e.to_string())
}

#[cfg(not(target_os = "linux"))]
pub fn save(_address: &str, _password: &str) -> Result<(), String> {
    Err(crate::i18n::tr("This system keeps no passwords for Ferret").into())
}

#[cfg(not(target_os = "linux"))]
pub fn load(_address: &str) -> Option<String> {
    None
}

#[cfg(not(target_os = "linux"))]
pub fn forget(_address: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    /// Writes to the keyring of the session, so `scripts/test-keyring.sh` runs it in one
    /// of its own.
    #[test]
    #[ignore = "needs a keyring: scripts/test-keyring.sh"]
    fn a_password_comes_back_and_is_forgotten() {
        assert!(
            std::env::var_os("FERRET_TEST_KEYRING").is_some(),
            "not in the user's keyring"
        );
        let address = "sftp://ana@nas/srv";
        assert_eq!(super::load(address), None);
        super::save(address, "first").unwrap();
        super::save(address, "contraseña ñ").unwrap();
        assert_eq!(super::load(address).as_deref(), Some("contraseña ñ"));
        assert_eq!(super::load("sftp://ana@other/srv"), None);
        super::forget(address).unwrap();
        assert_eq!(super::load(address), None);
    }
}
