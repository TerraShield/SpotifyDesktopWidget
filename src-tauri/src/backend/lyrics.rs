use super::IntegrationStatus;

/// LRCLIB will be the first lyrics provider. Network access, matching,
/// synchronisation and caching are implemented in a later step.
pub fn status() -> IntegrationStatus {
    IntegrationStatus::NotImplemented
}
