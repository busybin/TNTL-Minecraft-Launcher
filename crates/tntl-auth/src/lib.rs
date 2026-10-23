//! Accounts: offline identities, Microsoft device-code sign-in, local skins.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

mod msa;
mod skin;
mod store;

pub use msa::{
    CapeEntry, DeviceCode, DevicePoll, MsaProfile, MsaSession, SkinEntry, capes, clear_cape, fetch_profile,
    poll_device_code, refresh_session, request_device_code, reset_skin, save_cape_image, save_skin_image, set_cape,
    upload_skin,
};
pub use skin::{
    is_legacy_skin, png_dimensions, read_cape, read_skin, remove_skin, validate_skin, write_cape, write_skin,
};
pub use store::{
    ACCOUNTS_FILE, AccountKind, AccountStore, AccountViews, SkinModel, StoredAccount, cape_path, skin_path, skins_dir,
};

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("invalid player name: {0}")]
    InvalidName(String),
    #[error("not implemented yet: {0}")]
    NotImplemented(&'static str),
    #[error("io error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid account file at {path}: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("invalid skin: {0}")]
    InvalidSkin(String),
    #[error("Microsoft sign-in needs a client ID; add one in Settings")]
    MissingClientId,
    #[error(transparent)]
    Source(#[from] tntl_source::SourceError),
    #[error(transparent)]
    Store(#[from] tntl_store::StoreError),
    #[error("{0}")]
    Api(String),
    #[error("no account named {0}")]
    UnknownAccount(String),
}

/// What the game needs to start: name, UUID and a session token.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub username: String,
    /// Undashed UUID.
    pub uuid: String,
    pub access_token: String,
    /// `msa` or `legacy`.
    pub user_type: String,
}

impl Account {
    /// Offline account. UUID v5 of `OfflinePlayer:<name>`, as the vanilla
    /// launcher does.
    pub fn offline(username: &str) -> Result<Self, AuthError> {
        if !valid_username(username) {
            return Err(AuthError::InvalidName(username.to_string()));
        }
        Ok(Self {
            username: username.to_string(),
            uuid: offline_uuid(username),
            access_token: "0".to_string(),
            user_type: "legacy".to_string(),
        })
    }
}

pub fn offline_uuid(username: &str) -> String {
    let uuid = Uuid::new_v5(&Uuid::NAMESPACE_OID, format!("OfflinePlayer:{username}").as_bytes());
    uuid.simple().to_string()
}

/// Vanilla rule: 3-16 characters, ASCII letters, digits and underscore.
pub fn valid_username(username: &str) -> bool {
    (3..=16).contains(&username.chars().count()) && username.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

pub(crate) fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}

pub(crate) fn io_error(path: &std::path::Path, source: std::io::Error) -> AuthError {
    AuthError::Io {
        path: path.to_path_buf(),
        source,
    }
}

pub(crate) fn json_error(path: &std::path::Path, source: serde_json::Error) -> AuthError {
    AuthError::Json {
        path: path.to_path_buf(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_accounts_are_stable_and_validated() {
        let first = Account::offline("Player").unwrap();
        let second = Account::offline("Player").unwrap();
        assert_eq!(first.uuid, second.uuid);
        assert_eq!(first.uuid.len(), 32);
        assert!(Account::offline("ab").is_err());
        assert!(Account::offline("bad name").is_err());
        assert!(Account::offline("ok_name123").is_ok());
    }
}
