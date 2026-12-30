use focuscut_core::constants::AppConstants;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SecretStoreError {
    #[error("credential store error: {0}")]
    Platform(String),
}

/// Windows Credential Manager on Windows (checked before env-var fallback);
/// env-var fallback (`FOCUSCUT_LLM_API_KEY`) on Linux CI or when no Credential Manager entry exists.
/// Never stores plaintext API keys inside `.focuscut` packages or repositories (D11).
pub struct SecretStore;

impl SecretStore {
    pub fn target_name(account: &str) -> String {
        format!("{}/{}", AppConstants::LLM_KEYCHAIN_SERVICE, account)
    }

    pub fn save(account: &str, secret: &str) -> Result<(), SecretStoreError> {
        #[cfg(windows)]
        {
            win32::write_credential(&Self::target_name(account), account, secret)
        }
        #[cfg(not(windows))]
        {
            let _ = (account, secret);
            Err(SecretStoreError::Platform(
                "OS Credential Manager is only available on Windows; set FOCUSCUT_LLM_API_KEY env var on Linux/macOS".into(),
            ))
        }
    }

    pub fn load(account: &str) -> Result<Option<String>, SecretStoreError> {
        #[cfg(windows)]
        {
            if let Some(secret) = win32::read_credential(&Self::target_name(account))? {
                if !secret.trim().is_empty() {
                    return Ok(Some(secret));
                }
            }
            if let Ok(val) = std::env::var("FOCUSCUT_LLM_API_KEY") {
                if !val.trim().is_empty() && account == "default" {
                    return Ok(Some(val));
                }
            }
            Ok(None)
        }
        #[cfg(not(windows))]
        {
            if let Ok(val) = std::env::var("FOCUSCUT_LLM_API_KEY") {
                if !val.trim().is_empty() && account == "default" {
                    return Ok(Some(val));
                }
            }
            Ok(None)
        }
    }

    pub fn delete(account: &str) -> Result<(), SecretStoreError> {
        #[cfg(windows)]
        {
            win32::delete_credential(&Self::target_name(account))
        }
        #[cfg(not(windows))]
        {
            let _ = account;
            Ok(())
        }
    }
}

#[cfg(windows)]
mod win32 {
    use super::SecretStoreError;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };

    const CRED_MAX_BLOB_BYTES: usize = 2560;

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    pub fn write_credential(target: &str, user: &str, secret: &str) -> Result<(), SecretStoreError> {
        let blob = secret.as_bytes();
        if blob.len() > CRED_MAX_BLOB_BYTES {
            return Err(SecretStoreError::Platform(format!(
                "credential exceeds Windows {CRED_MAX_BLOB_BYTES}-byte limit"
            )));
        }
        let mut target_w = to_wide(target);
        let mut user_w = to_wide(user);
        let cred = CREDENTIALW {
            Flags: 0,
            Type: CRED_TYPE_GENERIC,
            TargetName: target_w.as_mut_ptr(),
            Comment: std::ptr::null_mut(),
            LastWritten: unsafe { std::mem::zeroed() },
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_ptr() as *mut u8,
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: std::ptr::null_mut(),
            UserName: user_w.as_mut_ptr(),
        };
        let ok = unsafe { CredWriteW(&cred, 0) };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            Err(SecretStoreError::Platform(format!("CredWriteW failed (Win32 error {err})")))
        } else {
            Ok(())
        }
    }

    pub fn read_credential(target: &str) -> Result<Option<String>, SecretStoreError> {
        let target_w = to_wide(target);
        let mut ptr: *mut CREDENTIALW = std::ptr::null_mut();
        let ok = unsafe { CredReadW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) };
        if ok == 0 || ptr.is_null() {
            return Ok(None);
        }
        let result = unsafe {
            let cred = &*ptr;
            if cred.CredentialBlob.is_null() || cred.CredentialBlobSize == 0 {
                Some(String::new())
            } else {
                let slice = std::slice::from_raw_parts(
                    cred.CredentialBlob,
                    cred.CredentialBlobSize as usize,
                );
                String::from_utf8(slice.to_vec()).ok()
            }
        };
        unsafe { CredFree(ptr as *const core::ffi::c_void) };
        Ok(result)
    }

    pub fn delete_credential(target: &str) -> Result<(), SecretStoreError> {
        let target_w = to_wide(target);
        unsafe {
            let _ = CredDeleteW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0);
        }
        Ok(())
    }
}
