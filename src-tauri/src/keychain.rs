//! The Microsoft logins live in the macOS keychain, never in the database.

use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};

use crate::error::{Error, Result};

const SERVICE: &str = "com.nox.desktop";
const NOT_FOUND: i32 = -25300;

pub fn load(source: &str) -> Result<Option<String>> {
    match get_generic_password(SERVICE, source) {
        Ok(bytes) => Ok(String::from_utf8(bytes).ok()),
        Err(e) if e.code() == NOT_FOUND => Ok(None),
        Err(e) => Err(failed(e)),
    }
}

pub fn save(source: &str, token: &str) -> Result<()> {
    set_generic_password(SERVICE, source, token.as_bytes()).map_err(failed)
}

pub fn clear(source: &str) -> Result<()> {
    match delete_generic_password(SERVICE, source) {
        Err(e) if e.code() != NOT_FOUND => Err(failed(e)),
        _ => Ok(()),
    }
}

fn failed(e: security_framework::base::Error) -> Error {
    Error::other(format!("Schlüsselbund: {e}"))
}
