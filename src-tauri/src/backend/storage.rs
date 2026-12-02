use super::IntegrationStatus;

/// Secure token storage will use the Windows credential store. No credentials
/// are written to files or logs by the current foundation.
pub fn status() -> IntegrationStatus {
    IntegrationStatus::NotImplemented
}
