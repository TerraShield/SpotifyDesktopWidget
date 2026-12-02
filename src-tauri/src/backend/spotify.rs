use super::IntegrationStatus;

/// OAuth PKCE is deliberately reported as not configured until the complete
/// authorization flow and secure token persistence are implemented.
pub fn auth_status() -> IntegrationStatus {
    IntegrationStatus::NotConfigured
}

/// Playback controls will be enabled after Spotify authentication and device
/// discovery are implemented.
pub fn playback_status() -> IntegrationStatus {
    IntegrationStatus::NotImplemented
}
