use super::{spotify, storage::CredentialStore};
use reqwest::{blocking::Client, header::CONTENT_LENGTH, Method, StatusCode};
use std::time::Duration;

const PLAYER_API_BASE: &str = "https://api.spotify.com/v1/me/player";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy)]
enum PlaybackCommand {
    Resume,
    Pause,
    Next,
    Previous,
}

impl PlaybackCommand {
    fn method(self) -> Method {
        match self {
            Self::Resume | Self::Pause => Method::PUT,
            Self::Next | Self::Previous => Method::POST,
        }
    }

    fn endpoint(self) -> &'static str {
        match self {
            Self::Resume => "play",
            Self::Pause => "pause",
            Self::Next => "next",
            Self::Previous => "previous",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Resume => "reprendre la lecture",
            Self::Pause => "mettre la lecture en pause",
            Self::Next => "passer au morceau suivant",
            Self::Previous => "revenir au morceau précédent",
        }
    }
}

pub fn resume(store: &CredentialStore) -> Result<(), String> {
    send_command(store, PlaybackCommand::Resume)
}

pub fn pause(store: &CredentialStore) -> Result<(), String> {
    send_command(store, PlaybackCommand::Pause)
}

pub fn next(store: &CredentialStore) -> Result<(), String> {
    send_command(store, PlaybackCommand::Next)
}

pub fn previous(store: &CredentialStore) -> Result<(), String> {
    send_command(store, PlaybackCommand::Previous)
}

/// Starts playback of one track URI on the user's active Spotify device.
pub fn play_track(store: &CredentialStore, track_uri: &str) -> Result<(), String> {
    validate_track_uri(track_uri)?;

    let access_token = spotify::fresh_access_token(store)?;
    let client = Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|_| "Impossible d'initialiser la connexion à Spotify.".to_string())?;

    let response = client
        .put(format!("{PLAYER_API_BASE}/play"))
        .bearer_auth(access_token.as_str())
        .json(&serde_json::json!({ "uris": [track_uri] }))
        .send()
        .map_err(|_| "Impossible de contacter Spotify pour lancer ce morceau.".to_string())?;

    if response.status().is_success() {
        return Ok(());
    }

    let status = response.status();
    let retry_after = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);

    Err(command_error(status, retry_after.as_deref()))
}

fn validate_track_uri(track_uri: &str) -> Result<(), String> {
    let Some(track_id) = track_uri.strip_prefix("spotify:track:") else {
        return Err("URI de morceau Spotify invalide.".into());
    };

    if track_id.is_empty()
        || track_id.len() > 64
        || !track_id.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        return Err("URI de morceau Spotify invalide.".into());
    }

    Ok(())
}

fn send_command(store: &CredentialStore, command: PlaybackCommand) -> Result<(), String> {
    let access_token = spotify::fresh_access_token(store)?;
    let client = Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|_| "Impossible d'initialiser la connexion à Spotify.".to_string())?;

    let response = client
        .request(
            command.method(),
            format!("{PLAYER_API_BASE}/{}", command.endpoint()),
        )
        .bearer_auth(access_token.as_str())
        // Spotify's player endpoints accept an empty payload, but the request
        // must still carry an explicit length for servers requiring it.
        .header(CONTENT_LENGTH, "0")
        .body("")
        .send()
        .map_err(|_| format!("Impossible de contacter Spotify pour {}.", command.label()))?;

    if response.status().is_success() {
        return Ok(());
    }

    let status = response.status();
    let retry_after = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);

    Err(command_error(status, retry_after.as_deref()))
}

fn command_error(status: StatusCode, retry_after: Option<&str>) -> String {
    match status {
        StatusCode::UNAUTHORIZED => {
            "La session Spotify n'est plus autorisée. Reconnecte ton compte.".into()
        }
        StatusCode::FORBIDDEN => {
            "Spotify a refusé la commande. Vérifie que ton compte est Premium et que l'autorisation de contrôle est accordée.".into()
        }
        StatusCode::NOT_FOUND => {
            "Aucun appareil Spotify actif n'a été trouvé. Lance Spotify sur un appareil puis réessaie.".into()
        }
        StatusCode::TOO_MANY_REQUESTS => match retry_after {
            Some(seconds) => format!(
                "Spotify limite temporairement les commandes. Réessaie dans {seconds} secondes."
            ),
            None => "Spotify limite temporairement les commandes. Réessaie dans quelques instants.".into(),
        },
        status if status.is_server_error() => {
            "Le service Spotify rencontre un problème temporaire. Réessaie plus tard.".into()
        }
        _ => format!("Spotify a refusé la commande (HTTP {}).", status.as_u16()),
    }
}

#[cfg(test)]
mod tests {
    use super::{command_error, validate_track_uri};
    use reqwest::StatusCode;

    #[test]
    fn validates_spotify_track_uris() {
        assert!(validate_track_uri("spotify:track:4iV5W9uYEdYUVa79Axb7Rh").is_ok());
        assert!(validate_track_uri("spotify:playlist:3cEYpjA9oz9GiPac4AsH4n").is_err());
        assert!(validate_track_uri("spotify:track:../me/player").is_err());
    }

    #[test]
    fn explains_missing_active_device() {
        assert!(command_error(StatusCode::NOT_FOUND, None).contains("appareil Spotify actif"));
    }

    #[test]
    fn explains_premium_or_permission_requirement() {
        assert!(command_error(StatusCode::FORBIDDEN, None).contains("Premium"));
    }

    #[test]
    fn preserves_retry_after_for_rate_limits() {
        assert!(command_error(StatusCode::TOO_MANY_REQUESTS, Some("7")).contains("7 secondes"));
    }

    #[test]
    fn handles_expired_authorization() {
        assert!(command_error(StatusCode::UNAUTHORIZED, None).contains("Reconnecte"));
    }
}
