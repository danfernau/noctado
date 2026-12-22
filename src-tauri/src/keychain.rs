//! The Outlook login lives in the macOS keychain, never in the database.

use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};

use crate::error::{Error, Result};

const SERVICE: &str = "com.nox.desktop";
const ACCOUNT: &str = "outlook";
const NOT_FOUND: i32 = -25300;

pub fn load() -> Result<Option<String>> {
    match get_generic_password(SERVICE, ACCOUNT) {
        Ok(bytes) => Ok(String::from_utf8(bytes).ok()),
        Err(e) if e.code() == NOT_FOUND => Ok(None),
        Err(e) => Err(failed(e)),
    }
}

pub fn save(token: &str) -> Result<()> {
    set_generic_password(SERVICE, ACCOUNT, token.as_bytes()).map_err(failed)
}

pub fn clear() -> Result<()> {
    match delete_generic_password(SERVICE, ACCOUNT) {
        Err(e) if e.code() != NOT_FOUND => Err(failed(e)),
        _ => Ok(()),
    }
}

fn failed(e: security_framework::base::Error) -> Error {
    Error::other(format!("Schlüsselbund: {e}"))
}
