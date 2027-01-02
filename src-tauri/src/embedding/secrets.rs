//! API keys live in the OS keychain; when it is unavailable keys may only be
//! kept in process memory for the current session and never fall back to a DB.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::error::AppError;

pub const SERVICE: &str = "com.bugji.imagin";

fn memory() -> &'static Mutex<HashMap<String, String>> {
    static MEMORY: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    MEMORY.get_or_init(|| Mutex::new(HashMap::new()))
}

fn entry(account: &str) -> Result<keyring::Entry, keyring::Error> {
    keyring::Entry::new(SERVICE, account)
}

pub fn get(account: &str) -> Result<Option<String>, AppError> {
    if let Ok(entry) = entry(account) {
        if let Ok(secret) = entry.get_password() {
            return Ok(Some(secret));
        }
    }
    let guard = memory().lock().unwrap_or_else(|e| e.into_inner());
    Ok(guard.get(account).cloned())
}

/// Returns `true` when persisted to the system keychain, `false` when stored
/// only in process memory for this session.
pub fn set(account: &str, secret: &str) -> Result<bool, AppError> {
    if secret.is_empty() {
        return Err(AppError::new("embeddingApiKeyMissing"));
    }
    if let Ok(entry) = entry(account) {
        if entry.set_password(secret).is_ok() {
            memory()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(account);
            return Ok(true);
        }
    }
    memory()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(account.to_string(), secret.to_string());
    Ok(false)
}

pub fn delete(account: &str) -> Result<(), AppError> {
    memory()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(account);
    if let Ok(entry) = entry(account) {
        let _ = entry.delete_credential();
    }
    Ok(())
}
