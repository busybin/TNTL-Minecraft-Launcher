//! Accounts. Offline accounts today; Microsoft device-code auth follows.

#![forbid(unsafe_code)]

use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("invalid player name: {0}")]
    InvalidName(String),
    #[error("not implemented yet: {0}")]
    NotImplemented(&'static str),
}

#[derive(Debug, Clone)]
pub struct Account {
    pub username: String,
    /// Undashed UUID.
    pub uuid: String,
    pub access_token: String,
    /// `msa` or `legacy`.
    pub user_type: String,
}

impl Account {
    /// Offline account. UUID v3 of `OfflinePlayer:<name>`, as the vanilla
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
