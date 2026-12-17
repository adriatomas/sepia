//! Where GitHub / GitLab tokens are kept: the macOS Keychain (one generic
//! password per host), or a 0600 JSON file for tests and development.

use crate::error::{Error, Result};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const SERVICE: &str = "dev.local.sepia";
/// Service name used while the app was called GitOcean.
#[cfg(target_os = "macos")]
const LEGACY_SERVICE: &str = "dev.local.gitocean";

#[derive(Debug, Clone)]
pub enum Secrets {
    #[cfg(target_os = "macos")]
    Keychain,
    File(PathBuf),
}

impl Secrets {
    /// `SEPIA_SECRETS_FILE` wins (development: never touches the real
    /// Keychain); otherwise the Keychain, or a file next to the settings.
    pub fn from_env(config_dir: &std::path::Path) -> Self {
        if let Some(p) = std::env::var_os("SEPIA_SECRETS_FILE") {
            return Secrets::File(PathBuf::from(p));
        }
        #[cfg(target_os = "macos")]
        {
            let _ = config_dir;
            Secrets::Keychain
        }
        #[cfg(not(target_os = "macos"))]
        Secrets::File(config_dir.join("secrets.json"))
    }

    pub fn get(&self, account: &str) -> Option<String> {
        match self {
            #[cfg(target_os = "macos")]
            Secrets::Keychain => {
                let read = |service| {
                    security_framework::passwords::get_generic_password(service, account)
                        .ok()
                        .and_then(|b| String::from_utf8(b).ok())
                };
                read(SERVICE).or_else(|| {
                    // saved before the rename: move it to the new name
                    let token = read(LEGACY_SERVICE)?;
                    let _ = security_framework::passwords::set_generic_password(SERVICE, account, token.as_bytes());
                    Some(token)
                })
            }
            Secrets::File(p) => read_file(p).remove(account),
        }
    }

    pub fn set(&self, account: &str, secret: &str) -> Result<()> {
        match self {
            #[cfg(target_os = "macos")]
            Secrets::Keychain => security_framework::passwords::set_generic_password(SERVICE, account, secret.as_bytes())
                .map_err(|e| Error::Internal(format!("Keychain: {e}"))),
            Secrets::File(p) => {
                let mut all = read_file(p);
                all.insert(account.to_string(), secret.to_string());
                write_file(p, &all)
            }
        }
    }

    pub fn delete(&self, account: &str) -> Result<()> {
        match self {
            #[cfg(target_os = "macos")]
            Secrets::Keychain => {
                // deleting a missing item is fine
                let _ = security_framework::passwords::delete_generic_password(SERVICE, account);
                let _ = security_framework::passwords::delete_generic_password(LEGACY_SERVICE, account);
                Ok(())
            }
            Secrets::File(p) => {
                let mut all = read_file(p);
                all.remove(account);
                write_file(p, &all)
            }
        }
    }
}

fn read_file(p: &PathBuf) -> BTreeMap<String, String> {
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn write_file(p: &PathBuf, all: &BTreeMap<String, String>) -> Result<()> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let body = serde_json::to_string_pretty(all).map_err(|e| Error::Internal(e.to_string()))?;
    std::fs::write(p, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}
