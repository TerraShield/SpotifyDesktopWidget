pub mod callback_http;
pub mod error;
pub mod lyrics;
pub mod library;
pub mod player;
pub mod smtc;
pub mod smtc_monitor;
pub mod spotify;
pub mod storage;

use serde::Serialize;
use std::{sync::Mutex, time::Instant};

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegrationStatus {
    NotImplemented,
    NotConfigured,
    Ready,
    Unavailable,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendStatus {
    pub version: &'static str,
    pub uptime_seconds: u64,
    pub spotify_auth: IntegrationStatus,
    pub playback: IntegrationStatus,
    pub lyrics: IntegrationStatus,
    pub secure_storage: IntegrationStatus,
}

/// Shared state owned by the Tauri application.
pub struct AppState {
    started_at: Instant,
    pub(crate) credential_store: storage::CredentialStore,
    pub(crate) smtc_monitor: Mutex<Option<smtc_monitor::SmtcMonitor>>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            started_at: Instant::now(),
            credential_store: storage::CredentialStore::new(),
            smtc_monitor: Mutex::new(None),
        }
    }

    pub fn status(&self) -> BackendStatus {
        BackendStatus {
            version: env!("CARGO_PKG_VERSION"),
            uptime_seconds: self.started_at.elapsed().as_secs(),
            spotify_auth: spotify::auth_status(&self.credential_store),
            playback: spotify::playback_status(),
            lyrics: lyrics::status(),
            secure_storage: storage::status(&self.credential_store),
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{AppState, IntegrationStatus};

    #[test]
    fn status_reports_current_integration_states() {
        let status = AppState::new().status();

        assert_eq!(status.version, env!("CARGO_PKG_VERSION"));
        assert!(matches!(
            status.spotify_auth,
            IntegrationStatus::NotConfigured
                | IntegrationStatus::Ready
                | IntegrationStatus::Unavailable
        ));
        assert!(matches!(status.playback, IntegrationStatus::NotImplemented));
        assert!(matches!(status.lyrics, IntegrationStatus::NotImplemented));
        assert!(matches!(
            status.secure_storage,
            IntegrationStatus::Ready | IntegrationStatus::Unavailable
        ));
    }
}
