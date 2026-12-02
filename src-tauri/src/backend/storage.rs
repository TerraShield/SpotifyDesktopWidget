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
}

impl StoredTokens {
    #[allow(dead_code)] // Used by the OAuth flow introduced in the next step.
    pub(crate) fn new(
        access_token: String,
        refresh_token: String,
    ) -> Result<Self, BackendError> {
        if access_token.trim().is_empty() || refresh_token.trim().is_empty() {
            return Err(BackendError::InvalidInput("OAuth tokens cannot be empty"));
        }

        Ok(Self {
            access_token,
            refresh_token,
        })
    }

    #[allow(dead_code)] // Used by Spotify API client once OAuth is connected.
    pub(crate) fn access_token(&self) -> &str {
        &self.access_token
    }

    #[allow(dead_code)] // Used by the refresh-token flow.
    pub(crate) fn refresh_token(&self) -> &str {
        &self.refresh_token
    }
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
    operation_lock: Mutex<()>,
}

impl CredentialStore {
    pub fn new() -> Self {
        Self {
            operation_lock: Mutex::new(()),
        }
    }

    fn entry() -> Result<Entry, BackendError> {
        Entry::new(SERVICE_NAME, TOKEN_ENTRY_NAME)
            .map_err(|_| BackendError::OperationFailed("Windows Credential Manager is unavailable"))
    }

    #[allow(dead_code)] // Called by the OAuth callback after successful token exchange.
    pub(crate) fn save_tokens(&self, tokens: &StoredTokens) -> Result<(), BackendError> {
        let _guard = self
            .operation_lock
            .lock()
            .map_err(|_| BackendError::OperationFailed("Secure storage lock is unavailable"))?;

        let entry = Self::entry()?;
        let mut serialized = serde_json::to_string(tokens)
            .map_err(|_| BackendError::OperationFailed("Could not encode OAuth credentials"))?;

        let result = entry
            .set_password(&serialized)
            .map_err(|_| BackendError::OperationFailed("Could not save credentials to Windows Credential Manager"));

        serialized.zeroize();
        result
    }

    #[allow(dead_code)] // Called by the Spotify API client before authenticated requests.
    pub(crate) fn load_tokens(&self) -> Result<Option<StoredTokens>, BackendError> {
        let _guard = self
            .operation_lock
            .lock()
            .map_err(|_| BackendError::OperationFailed("Secure storage lock is unavailable"))?;

        let entry = Self::entry()?;
        let mut serialized = match entry.get_password() {
            Ok(value) => value,
            Err(KeyringError::NoEntry) => return Ok(None),
            Err(_) => {
                return Err(BackendError::OperationFailed(
                    "Could not read credentials from Windows Credential Manager",
                ));
            }
        };

        let parsed = serde_json::from_str::<StoredTokens>(&serialized)
            .map_err(|_| BackendError::OperationFailed("Stored OAuth credentials are invalid"));

        serialized.zeroize();
        parsed.map(Some)
    }

    #[allow(dead_code)] // Called when the user disconnects their Spotify account.
    pub(crate) fn clear_tokens(&self) -> Result<(), BackendError> {
        let _guard = self
            .operation_lock
            .lock()
            .map_err(|_| BackendError::OperationFailed("Secure storage lock is unavailable"))?;

        match Self::entry()?.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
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
    fn rejects_empty_oauth_tokens() {
        assert!(StoredTokens::new(String::new(), "refresh".into()).is_err());
        assert!(StoredTokens::new("access".into(), String::new()).is_err());
    }

    #[test]
    fn token_pair_round_trips() {
        let tokens = StoredTokens::new("access-value".into(), "refresh-value".into()).unwrap();
        let encoded = serde_json::to_string(&tokens).unwrap();
        let decoded: StoredTokens = serde_json::from_str(&encoded).unwrap();

        assert_eq!(decoded.access_token(), "access-value");
        assert_eq!(decoded.refresh_token(), "refresh-value");
    }
}
