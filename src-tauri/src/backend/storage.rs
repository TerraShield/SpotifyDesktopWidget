use super::{error::BackendError, IntegrationStatus};
use keyring::{Entry, Error as KeyringError};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use zeroize::Zeroize;

const SERVICE_NAME: &str = "fr.terrashield.spotifydesktopwidget";
const TOKEN_ENTRY_NAME: &str = "spotify.oauth.tokens";

/// OAuth tokens are kept together in one credential so an access/refresh pair
/// is replaced as a single value rather than leaving a half-updated pair.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredTokens {
    access_token: String,
    refresh_token: String,
    // Optional for backwards compatibility with credentials saved by the first OAuth build.
    #[serde(default)]
    expires_at_unix: Option<u64>,
}

impl StoredTokens {
    pub(crate) fn new(
        access_token: String,
        refresh_token: String,
        expires_in: u64,
    ) -> Result<Self, BackendError> {
        if access_token.trim().is_empty() || refresh_token.trim().is_empty() || expires_in == 0 {
            return Err(BackendError::InvalidInput(
                "OAuth tokens or expiry cannot be empty",
            ));
        }

        let now = unix_timestamp()?;
        let expires_at_unix = now.saturating_add(expires_in);

        Ok(Self {
            access_token,
            refresh_token,
            expires_at_unix: Some(expires_at_unix),
        })
    }

    pub(crate) fn access_token(&self) -> &str {
        &self.access_token
    }

    pub(crate) fn refresh_token(&self) -> &str {
        &self.refresh_token
    }

    pub(crate) fn expires_soon(&self, margin_seconds: u64) -> bool {
        self.expires_soon_at(unix_timestamp().unwrap_or(u64::MAX), margin_seconds)
    }

    pub(crate) fn expires_soon_at(&self, now: u64, margin_seconds: u64) -> bool {
        match self.expires_at_unix {
            Some(expiry) => expiry <= now.saturating_add(margin_seconds),
            // Legacy credentials have no known expiry, so refresh them once.
            None => true,
        }
    }
}

fn unix_timestamp() -> Result<u64, BackendError> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .map_err(|_| BackendError::OperationFailed("System clock is before the Unix epoch"))
}

impl Drop for StoredTokens {
    fn drop(&mut self) {
        self.access_token.zeroize();
        self.refresh_token.zeroize();
    }
}

/// Windows Credential Manager adapter.
///
/// All operations are serialized. The keyring crate documents that concurrent
/// access to Windows credentials should be avoided.
pub struct CredentialStore {
    operation_lock: Mutex<u64>,
}

impl CredentialStore {
    pub fn new() -> Self {
        Self {
            operation_lock: Mutex::new(0),
        }
    }

    fn entry() -> Result<Entry, BackendError> {
        Entry::new(SERVICE_NAME, TOKEN_ENTRY_NAME)
            .map_err(|_| BackendError::OperationFailed("Windows Credential Manager is unavailable"))
    }

    pub(crate) fn save_tokens(&self, tokens: &StoredTokens) -> Result<(), BackendError> {
        let mut generation = self
            .operation_lock
            .lock()
            .map_err(|_| BackendError::OperationFailed("Secure storage lock is unavailable"))?;

        let entry = Self::entry()?;
        let mut serialized = serde_json::to_string(tokens)
            .map_err(|_| BackendError::OperationFailed("Could not encode OAuth credentials"))?;

        let result = entry.set_password(&serialized).map_err(|_| {
            BackendError::OperationFailed(
                "Could not save credentials to Windows Credential Manager",
            )
        });

        serialized.zeroize();
        if result.is_ok() {
            *generation = generation.wrapping_add(1);
        }
        result
    }

    pub(crate) fn load_tokens(&self) -> Result<Option<StoredTokens>, BackendError> {
        self.load_tokens_versioned().map(|(tokens, _)| tokens)
    }

    pub(crate) fn load_tokens_versioned(
        &self,
    ) -> Result<(Option<StoredTokens>, u64), BackendError> {
        let generation = self
            .operation_lock
            .lock()
            .map_err(|_| BackendError::OperationFailed("Secure storage lock is unavailable"))?;

        let entry = Self::entry()?;
        let mut serialized = match entry.get_password() {
            Ok(value) => value,
            Err(KeyringError::NoEntry) => return Ok((None, *generation)),
            Err(_) => {
                return Err(BackendError::OperationFailed(
                    "Could not read credentials from Windows Credential Manager",
                ));
            }
        };

        let parsed = serde_json::from_str::<StoredTokens>(&serialized)
            .map_err(|_| BackendError::OperationFailed("Stored OAuth credentials are invalid"));

        serialized.zeroize();
        parsed.map(|tokens| (Some(tokens), *generation))
    }

    pub(crate) fn save_tokens_if_generation(
        &self,
        expected_generation: u64,
        tokens: &StoredTokens,
    ) -> Result<bool, BackendError> {
        let mut generation = self
            .operation_lock
            .lock()
            .map_err(|_| BackendError::OperationFailed("Secure storage lock is unavailable"))?;
        if *generation != expected_generation {
            return Ok(false);
        }

        let entry = Self::entry()?;
        let mut serialized = serde_json::to_string(tokens)
            .map_err(|_| BackendError::OperationFailed("Could not encode OAuth credentials"))?;
        let result = entry.set_password(&serialized).map_err(|_| {
            BackendError::OperationFailed(
                "Could not save credentials to Windows Credential Manager",
            )
        });
        serialized.zeroize();
        result?;
        *generation = generation.wrapping_add(1);
        Ok(true)
    }

    pub(crate) fn clear_tokens(&self) -> Result<(), BackendError> {
        let mut generation = self
            .operation_lock
            .lock()
            .map_err(|_| BackendError::OperationFailed("Secure storage lock is unavailable"))?;

        match Self::entry()?.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => {
                *generation = generation.wrapping_add(1);
                Ok(())
            }
            Err(_) => Err(BackendError::OperationFailed(
                "Could not delete credentials from Windows Credential Manager",
            )),
        }
    }

    pub(crate) fn clear_tokens_if_generation(
        &self,
        expected_generation: u64,
    ) -> Result<bool, BackendError> {
        let mut generation = self
            .operation_lock
            .lock()
            .map_err(|_| BackendError::OperationFailed("Secure storage lock is unavailable"))?;
        if *generation != expected_generation {
            return Ok(false);
        }

        match Self::entry()?.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => {
                *generation = generation.wrapping_add(1);
                Ok(true)
            }
            Err(_) => Err(BackendError::OperationFailed(
                "Could not delete credentials from Windows Credential Manager",
            )),
        }
    }

    fn is_available(&self) -> bool {
        Self::entry().is_ok()
    }
}

impl Default for CredentialStore {
    fn default() -> Self {
        Self::new()
    }
}

pub fn status(store: &CredentialStore) -> IntegrationStatus {
    if cfg!(windows) && store.is_available() {
        IntegrationStatus::Ready
    } else {
        IntegrationStatus::Unavailable
    }
}

#[cfg(test)]
mod tests {
    use super::StoredTokens;

    #[test]
    fn rejects_empty_oauth_tokens_or_expiry() {
        assert!(StoredTokens::new(String::new(), "refresh".into(), 3600).is_err());
        assert!(StoredTokens::new("access".into(), String::new(), 3600).is_err());
        assert!(StoredTokens::new("access".into(), "refresh".into(), 0).is_err());
    }

    #[test]
    fn token_pair_and_expiry_round_trip() {
        let tokens =
            StoredTokens::new("access-value".into(), "refresh-value".into(), 3600).unwrap();
        let encoded = serde_json::to_string(&tokens).unwrap();
        let decoded: StoredTokens = serde_json::from_str(&encoded).unwrap();

        assert_eq!(decoded.access_token(), "access-value");
        assert_eq!(decoded.refresh_token(), "refresh-value");
        assert!(!decoded.expires_soon(60));
    }

    #[test]
    fn expiry_can_be_simulated_without_waiting_for_real_time() {
        let tokens =
            StoredTokens::new("access-value".into(), "refresh-value".into(), 3600).unwrap();
        let now = super::unix_timestamp().unwrap();

        assert!(!tokens.expires_soon_at(now, 60));
        assert!(tokens.expires_soon_at(now + 3540, 60));
        assert!(tokens.expires_soon_at(now + 3600, 60));
    }

    #[test]
    fn legacy_credentials_without_expiry_are_refreshed() {
        let decoded: StoredTokens = serde_json::from_str(
            r#"{"access_token":"access-value","refresh_token":"refresh-value"}"#,
        )
        .unwrap();

        assert!(decoded.expires_soon(60));
    }
}
