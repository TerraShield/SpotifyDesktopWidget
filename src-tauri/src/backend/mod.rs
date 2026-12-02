pub mod error;
pub mod lyrics;
pub mod spotify;
pub mod storage;

use serde::Serialize;
use std::time::Instant;

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegrationStatus {
    NotImplemented,
    NotConfigured,
    Ready,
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
///
/// Services will be added here as they are implemented. Keeping one managed
/// state object avoids creating independent, unsynchronised service instances.
pub struct AppState {
    started_at: Instant,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            started_at: Instant::now(),
        }
    }

    pub fn status(&self) -> BackendStatus {
        BackendStatus {
            version: env!("CARGO_PKG_VERSION"),
            uptime_seconds: self.started_at.elapsed().as_secs(),
            spotify_auth: spotify::auth_status(),
            playback: spotify::playback_status(),
            lyrics: lyrics::status(),
            secure_storage: storage::status(),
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
    fn status_reports_unimplemented_integrations_explicitly() {
        let status = AppState::new().status();

        assert_eq!(status.version, env!("CARGO_PKG_VERSION"));
        assert!(matches!(status.spotify_auth, IntegrationStatus::NotConfigured));
        assert!(matches!(status.playback, IntegrationStatus::NotImplemented));
        assert!(matches!(status.lyrics, IntegrationStatus::NotImplemented));
        assert!(matches!(status.secure_storage, IntegrationStatus::NotImplemented));
    }
}
