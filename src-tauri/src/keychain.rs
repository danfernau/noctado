//! The Microsoft logins live in the macOS keychain, never in the database.

use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};

use crate::error::{Error, Result};
use crate::legacy;

const SERVICE: &str = "com.noctado.desktop";
const NOT_FOUND: i32 = -25300;

pub fn load(source: &str) -> Result<Option<String>> {
    if let Some(token) = read(SERVICE, source)? {
        return Ok(Some(token));
    }
    let old = read(legacy::ID, source)?;
    if let Some(token) = &old {
        save(source, token)?;
    }
    Ok(old)
}

fn read(service: &str, source: &str) -> Result<Option<String>> {
    match get_generic_password(service, source) {
        Ok(bytes) => Ok(String::from_utf8(bytes).ok()),
        Err(e) if e.code() == NOT_FOUND => Ok(None),
        Err(e) => Err(failed(e)),
    }
}

pub fn save(source: &str, token: &str) -> Result<()> {
    set_generic_password(SERVICE, source, token.as_bytes()).map_err(failed)
}

pub fn clear(source: &str) -> Result<()> {
    // The old entry too, or `load` would bring the login back.
    for service in [SERVICE, legacy::ID] {
        match delete_generic_password(service, source) {
            Err(e) if e.code() != NOT_FOUND => return Err(failed(e)),
            _ => {}
        }
    }
    Ok(())
}

fn failed(e: security_framework::base::Error) -> Error {
    Error::other(format!(
        "{}: {e}",
        crate::i18n::t("Schlüsselbund", "Keychain")
    ))
}
