use super::{
    callback_http,
    error::BackendError,
    storage::{CredentialStore, StoredTokens},
    IntegrationStatus,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use rand::{distributions::Alphanumeric, Rng};
use reqwest::blocking::Client;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    net::TcpListener,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};
use url::Url;
use zeroize::Zeroize;

const CLIENT_ID: &str = "decdc6d5198546dfa4aaab08b8d7b034";
const REDIRECT_URI: &str = "http://127.0.0.1:8888/callback";
const AUTHORIZATION_ENDPOINT: &str = "https://accounts.spotify.com/authorize";
const TOKEN_ENDPOINT: &str = "https://accounts.spotify.com/api/token";
const SCOPES: &str = "user-read-playback-state user-modify-playback-state user-read-currently-playing playlist-read-private playlist-read-collaborative user-library-read";
const REFRESH_MARGIN_SECONDS: u64 = 60;
const REFRESH_CHECK_INTERVAL: Duration = Duration::from_secs(30);

static AUTH_IN_PROGRESS: AtomicBool = AtomicBool::new(false);
static REFRESH_WORKER_STARTED: AtomicBool = AtomicBool::new(false);

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
}

#[derive(Deserialize)]
struct OAuthErrorResponse {
    error: Option<String>,
}

struct AuthInProgressGuard;

impl Drop for AuthInProgressGuard {
    fn drop(&mut self) {
        AUTH_IN_PROGRESS.store(false, Ordering::Release);
    }
}

/// Opens Spotify authorization in the user's default browser.
/// The callback listener and token exchange run on a background thread.
pub fn start_auth(app: AppHandle) -> Result<(), String> {
    if AUTH_IN_PROGRESS
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("Une connexion Spotify est déjà en cours.".into());
    }

    thread::spawn(move || {
        let _guard = AuthInProgressGuard;
        let state = app.state::<super::AppState>();
        if let Err(error) = authorize(&state.credential_store) {
            eprintln!("Spotify OAuth failed: {error}");
        }
    });

    Ok(())
}

/// Starts one background worker that refreshes credentials shortly before expiry.
/// A legacy credential without expiry metadata is refreshed on the first check.
pub fn start_refresh_worker(app: AppHandle) {
    if REFRESH_WORKER_STARTED
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }

    thread::spawn(move || loop {
        {
            let state = app.state::<super::AppState>();
            if let Err(error) = refresh_if_needed(&state.credential_store) {
                eprintln!("Spotify token refresh: {error}");
            }
        }
        thread::sleep(REFRESH_CHECK_INTERVAL);
    });
}

/// Refreshes credentials when needed and returns a short-lived access-token copy.
pub(crate) fn fresh_access_token(
    store: &CredentialStore,
) -> Result<zeroize::Zeroizing<String>, String> {
    refresh_if_needed(store)?;
    let tokens = store
        .load_tokens()
        .map_err(|_| "Impossible de lire les jetons Spotify dans le Gestionnaire d'identifiants Windows.")?
        .ok_or_else(|| "Connecte d'abord ton compte Spotify.".to_string())?;

    Ok(zeroize::Zeroizing::new(tokens.access_token().to_owned()))
}

pub fn disconnect(store: &CredentialStore) -> Result<(), BackendError> {
    store.clear_tokens()
}

pub fn auth_status(store: &CredentialStore) -> IntegrationStatus {
    match store.load_tokens() {
        Ok(Some(_)) => IntegrationStatus::Ready,
        Ok(None) => IntegrationStatus::NotConfigured,
        Err(_) => IntegrationStatus::Unavailable,
    }
}

pub fn playback_status() -> IntegrationStatus {
    IntegrationStatus::NotImplemented
}

fn random_url_safe(length: usize) -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(length)
        .map(char::from)
        .collect()
}

fn authorize(store: &CredentialStore) -> Result<(), String> {
    let listener = TcpListener::bind("127.0.0.1:8888")
        .map_err(|_| "Impossible d'ouvrir le callback local sur le port 8888.".to_string())?;
    listener
        .set_nonblocking(true)
        .map_err(|_| "Impossible de configurer le callback OAuth.".to_string())?;

    let mut verifier = random_url_safe(64);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let expected_state = random_url_safe(32);

    let mut authorization_url = Url::parse(AUTHORIZATION_ENDPOINT)
        .map_err(|_| "URL d'autorisation Spotify invalide.".to_string())?;
    authorization_url
        .query_pairs_mut()
        .append_pair("client_id", CLIENT_ID)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", REDIRECT_URI)
        .append_pair("scope", SCOPES)
        .append_pair("state", &expected_state)
        .append_pair("code_challenge_method", "S256")
        .append_pair("code_challenge", &challenge);

    open::that(authorization_url.as_str())
        .map_err(|_| "Impossible d'ouvrir le navigateur par défaut.".to_string())?;

    let started = Instant::now();
    let callback = loop {
        if started.elapsed() > Duration::from_secs(180) {
            verifier.zeroize();
            return Err("Délai dépassé pendant la connexion Spotify.".into());
        }

        match listener.accept() {
            Ok((mut stream, _)) => {
                let request_line = match callback_http::read_request(&mut stream) {
                    Ok(Some(request_line)) => request_line,
                    Ok(None) | Err(_) => {
                        write_http_response(
                            &mut stream,
                            "400 Bad Request",
                            "Requête de callback incomplète ou invalide. Vous pouvez fermer cette fenêtre.",
                        );
                        continue;
                    }
                };

                let mut parts = request_line.split_whitespace();
                let method = parts.next().unwrap_or("");
                let target = parts.next().unwrap_or("");
                let version = parts.next().unwrap_or("");
                if method != "GET"
                    || !target.starts_with("/callback?")
                    || !matches!(version, "HTTP/1.0" | "HTTP/1.1")
                    || parts.next().is_some()
                {
                    write_http_response(&mut stream, "404 Not Found", "Callback non reconnu.");
                    continue;
                }

                let callback_url = match Url::parse(&format!("http://127.0.0.1{target}")) {
                    Ok(url) if url.path() == "/callback" => url,
                    _ => {
                        write_http_response(
                            &mut stream,
                            "400 Bad Request",
                            "URL de callback invalide. Vous pouvez fermer cette fenêtre.",
                        );
                        continue;
                    }
                };
                let params: std::collections::HashMap<String, String> =
                    callback_url.query_pairs().into_owned().collect();

                if params.get("state").map(String::as_str) != Some(expected_state.as_str()) {
                    write_http_response(
                        &mut stream,
                        "400 Bad Request",
                        "État OAuth invalide. Vous pouvez fermer cette fenêtre.",
                    );
                    continue;
                }

                if let Some(error) = params.get("error") {
                    write_http_response(
                        &mut stream,
                        "200 OK",
                        "Autorisation Spotify refusée. Vous pouvez fermer cette fenêtre.",
                    );
                    verifier.zeroize();
                    return Err(format!("Spotify a refusé l'autorisation ({error})."));
                }

                let code = match params.get("code") {
                    Some(code) if !code.is_empty() => code.clone(),
                    _ => {
                        write_http_response(
                            &mut stream,
                            "400 Bad Request",
                            "Le callback Spotify ne contient aucun code valide.",
                        );
                        continue;
                    }
                };
                write_http_response(
                    &mut stream,
                    "200 OK",
                    "Spotify est connecté. Vous pouvez fermer cette fenêtre et revenir au widget.",
                );
                break code;
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(150));
            }
            Err(_) => {
                verifier.zeroize();
                return Err("Erreur lors de l'attente du callback Spotify.".into());
            }
        }
    };

    let token_result = exchange_code(&callback, &verifier);
    verifier.zeroize();
    let mut tokens = token_result?;
    let refresh_token = tokens
        .refresh_token
        .take()
        .ok_or_else(|| "Spotify n'a pas fourni de jeton de renouvellement.".to_string())?;
    let stored = StoredTokens::new(
        std::mem::take(&mut tokens.access_token),
        refresh_token,
        tokens.expires_in,
    )
    .map_err(|_| "Les jetons reçus de Spotify sont invalides.".to_string())?;
    store.save_tokens(&stored).map_err(|_| {
        "Impossible d'enregistrer les jetons dans le Gestionnaire d'identifiants Windows."
            .to_string()
    })
}

fn exchange_code(code: &str, verifier: &str) -> Result<TokenResponse, String> {
    let client = Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| "Impossible d'initialiser la connexion sécurisée à Spotify.".to_string())?;

    let response = client
        .post(TOKEN_ENDPOINT)
        .form(&[
            ("client_id", CLIENT_ID),
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", REDIRECT_URI),
            ("code_verifier", verifier),
        ])
        .send()
        .map_err(|_| "Impossible de contacter le service OAuth Spotify.".to_string())?;

    if !response.status().is_success() {
        return Err(format!(
            "Spotify a rejeté l'échange OAuth (HTTP {}).",
            response.status().as_u16()
        ));
    }

    let mut tokens: TokenResponse = response
        .json()
        .map_err(|_| "Réponse OAuth Spotify illisible.".to_string())?;
    if tokens.access_token.trim().is_empty()
        || tokens
            .refresh_token
            .as_deref()
            .unwrap_or("")
            .trim()
            .is_empty()
        || tokens.expires_in == 0
    {
        tokens.access_token.zeroize();
        return Err("Spotify n'a pas fourni la paire de jetons attendue.".into());
    }

    Ok(tokens)
}

trait RefreshTokenStore {
    fn load(&self) -> Result<(Option<StoredTokens>, u64), String>;
    fn save_if_unchanged(&self, generation: u64, tokens: &StoredTokens) -> Result<bool, String>;
    fn clear_if_unchanged(&self, generation: u64) -> Result<bool, String>;
}

impl RefreshTokenStore for CredentialStore {
    fn load(&self) -> Result<(Option<StoredTokens>, u64), String> {
        self.load_tokens_versioned().map_err(|_| {
            "Impossible de lire les jetons dans le Gestionnaire d'identifiants Windows.".into()
        })
    }

    fn save_if_unchanged(&self, generation: u64, tokens: &StoredTokens) -> Result<bool, String> {
        self.save_tokens_if_generation(generation, tokens)
            .map_err(|_| "Impossible d'enregistrer les nouveaux jetons Spotify.".into())
    }

    fn clear_if_unchanged(&self, generation: u64) -> Result<bool, String> {
        self.clear_tokens_if_generation(generation)
            .map_err(|_| "Le jeton Spotify est expiré et sa suppression a échoué.".into())
    }
}

fn refresh_if_needed(store: &CredentialStore) -> Result<(), String> {
    let now = unix_timestamp()?;
    refresh_if_needed_with(store, now, request_refreshed_tokens)
}

fn refresh_if_needed_with<F>(
    store: &dyn RefreshTokenStore,
    now: u64,
    mut request: F,
) -> Result<(), String>
where
    F: FnMut(&str) -> Result<TokenResponse, RefreshError>,
{
    let (tokens, generation) = store.load()?;
    let Some(tokens) = tokens else {
        return Ok(());
    };

    if !tokens.expires_soon_at(now, REFRESH_MARGIN_SECONDS) {
        return Ok(());
    }

    let mut refresh_token = tokens.refresh_token().to_owned();
    drop(tokens);

    let mut response = match request(&refresh_token) {
        Ok(response) => response,
        Err(RefreshError::InvalidGrant) => {
            refresh_token.zeroize();
            let _ = store.clear_if_unchanged(generation)?;
            return Err("Le jeton de renouvellement Spotify a expiré ou a été révoqué. Reconnectez votre compte.".into());
        }
        Err(RefreshError::Temporary(message)) => {
            refresh_token.zeroize();
            return Err(message.to_string());
        }
    };

    let next_refresh_token = response
        .refresh_token
        .take()
        .unwrap_or_else(|| std::mem::take(&mut refresh_token));
    refresh_token.zeroize();
    let renewed = StoredTokens::new(
        std::mem::take(&mut response.access_token),
        next_refresh_token,
        response.expires_in,
    )
    .map_err(|_| "Spotify a renvoyé des jetons de renouvellement invalides.")?;

    if !store.save_if_unchanged(generation, &renewed)? {
        eprintln!("Discarded stale Spotify token refresh after credentials changed.");
        return Ok(());
    }
    eprintln!("Spotify access token refreshed successfully.");
    Ok(())
}

enum RefreshError {
    InvalidGrant,
    Temporary(&'static str),
}

fn request_refreshed_tokens(refresh_token: &str) -> Result<TokenResponse, RefreshError> {
    let client = Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| {
            RefreshError::Temporary("Impossible d'initialiser le renouvellement Spotify.")
        })?;

    let response = client
        .post(TOKEN_ENDPOINT)
        .form(&[
            ("client_id", CLIENT_ID),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ])
        .send()
        .map_err(|_| {
            RefreshError::Temporary("Impossible de contacter Spotify pour renouveler le jeton.")
        })?;

    if !response.status().is_success() {
        let status = response.status();
        let error = response
            .json::<OAuthErrorResponse>()
            .ok()
            .and_then(|body| body.error);

        if error.as_deref() == Some("invalid_grant") {
            return Err(RefreshError::InvalidGrant);
        }

        return Err(RefreshError::Temporary(
            if status.is_server_error() || status.as_u16() == 429 {
                "Spotify est temporairement indisponible pour le renouvellement."
            } else {
                "Spotify a refusé le renouvellement du jeton."
            },
        ));
    }

    let mut tokens: TokenResponse = response
        .json()
        .map_err(|_| RefreshError::Temporary("Réponse de renouvellement Spotify illisible."))?;

    if tokens.access_token.trim().is_empty() || tokens.expires_in == 0 {
        tokens.access_token.zeroize();
        return Err(RefreshError::Temporary(
            "Spotify a renvoyé un jeton de renouvellement invalide.",
        ));
    }

    Ok(tokens)
}

#[cfg(test)]
mod refresh_tests {
    use super::*;
    use std::sync::Mutex;

    struct MemoryTokenStore(Mutex<(Option<StoredTokens>, u64)>);

    impl MemoryTokenStore {
        fn new(tokens: StoredTokens) -> Self {
            Self(Mutex::new((Some(tokens), 0)))
        }

        fn snapshot(&self) -> Option<StoredTokens> {
            let guard = self.0.lock().unwrap();
            guard.0.as_ref().map(|tokens| {
                let encoded = serde_json::to_string(tokens).unwrap();
                serde_json::from_str(&encoded).unwrap()
            })
        }
    }

    impl RefreshTokenStore for MemoryTokenStore {
        fn load(&self) -> Result<(Option<StoredTokens>, u64), String> {
            let guard = self.0.lock().unwrap();
            let tokens = guard.0.as_ref().map(|tokens| {
                let encoded = serde_json::to_string(tokens).unwrap();
                serde_json::from_str(&encoded).unwrap()
            });
            Ok((tokens, guard.1))
        }

        fn save_if_unchanged(
            &self,
            generation: u64,
            tokens: &StoredTokens,
        ) -> Result<bool, String> {
            let mut guard = self.0.lock().unwrap();
            if guard.1 != generation {
                return Ok(false);
            }
            let encoded = serde_json::to_string(tokens).unwrap();
            guard.0 = Some(serde_json::from_str(&encoded).unwrap());
            guard.1 = guard.1.wrapping_add(1);
            Ok(true)
        }

        fn clear_if_unchanged(&self, generation: u64) -> Result<bool, String> {
            let mut guard = self.0.lock().unwrap();
            if guard.1 != generation {
                return Ok(false);
            }
            guard.0 = None;
            guard.1 = guard.1.wrapping_add(1);
            Ok(true)
        }
    }

    #[test]
    fn expired_token_is_refreshed_and_new_pair_is_persisted() {
        let initial =
            StoredTokens::new("old-access".into(), "stable-refresh".into(), 3600).unwrap();
        let store = MemoryTokenStore::new(initial);
        let now = unix_timestamp().unwrap() + 3540;
        let mut requested_refresh = String::new();

        refresh_if_needed_with(&store, now, |refresh_token| {
            requested_refresh = refresh_token.to_owned();
            Ok(TokenResponse {
                access_token: "new-access".into(),
                expires_in: 3600,
                refresh_token: Some("rotated-refresh".into()),
            })
        })
        .unwrap();

        assert_eq!(requested_refresh, "stable-refresh");
        let saved = store.snapshot().unwrap();
        assert_eq!(saved.access_token(), "new-access");
        assert_eq!(saved.refresh_token(), "rotated-refresh");
        assert!(!saved.expires_soon(60));
    }

    #[test]
    fn refresh_token_is_preserved_when_spotify_omits_rotation() {
        let initial =
            StoredTokens::new("old-access".into(), "keep-this-refresh".into(), 3600).unwrap();
        let store = MemoryTokenStore::new(initial);
        let now = unix_timestamp().unwrap() + 3540;

        refresh_if_needed_with(&store, now, |_| {
            Ok(TokenResponse {
                access_token: "new-access".into(),
                expires_in: 3600,
                refresh_token: None,
            })
        })
        .unwrap();

        let saved = store.snapshot().unwrap();
        assert_eq!(saved.access_token(), "new-access");
        assert_eq!(saved.refresh_token(), "keep-this-refresh");
    }

    #[test]
    fn disconnect_during_refresh_prevents_stale_tokens_from_being_saved() {
        let initial = StoredTokens::new("old-access".into(), "old-refresh".into(), 3600).unwrap();
        let store = MemoryTokenStore::new(initial);
        let now = unix_timestamp().unwrap() + 3540;

        refresh_if_needed_with(&store, now, |_| {
            // Simulate the user disconnecting while the HTTP refresh is in flight.
            assert!(store.clear_if_unchanged(0).unwrap());
            Ok(TokenResponse {
                access_token: "stale-access".into(),
                expires_in: 3600,
                refresh_token: Some("stale-refresh".into()),
            })
        })
        .unwrap();

        assert!(store.snapshot().is_none());
    }

    #[test]
    fn stale_invalid_grant_does_not_clear_a_new_login() {
        let initial = StoredTokens::new("old-access".into(), "old-refresh".into(), 3600).unwrap();
        let store = MemoryTokenStore::new(initial);
        let now = unix_timestamp().unwrap() + 3540;

        let result = refresh_if_needed_with(&store, now, |_| {
            // Simulate a fresh login replacing the credential before this request fails.
            let replacement =
                StoredTokens::new("new-access".into(), "new-refresh".into(), 3600).unwrap();
            assert!(store.save_if_unchanged(0, &replacement).unwrap());
            Err(RefreshError::InvalidGrant)
        });

        assert!(result.is_err());
        let saved = store.snapshot().unwrap();
        assert_eq!(saved.access_token(), "new-access");
        assert_eq!(saved.refresh_token(), "new-refresh");
    }

    #[test]
    fn valid_token_does_not_trigger_refresh_request() {
        let initial = StoredTokens::new("still-valid".into(), "refresh".into(), 3600).unwrap();
        let store = MemoryTokenStore::new(initial);
        let now = unix_timestamp().unwrap();
        let mut called = false;

        refresh_if_needed_with(&store, now, |_| {
            called = true;
            Err(RefreshError::Temporary("unexpected request"))
        })
        .unwrap();

        assert!(!called);
        assert_eq!(store.snapshot().unwrap().access_token(), "still-valid");
    }
}

fn unix_timestamp() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .map_err(|_| "L'horloge système est invalide.".to_string())
}

fn write_http_response(stream: &mut std::net::TcpStream, status: &str, message: &str) {
    let body = format!(
        "<!doctype html><html lang=\"fr\"><meta charset=\"utf-8\"><title>Spotify Desktop Widget</title><body style=\"font-family:Segoe UI,sans-serif;background:#111;color:#eee;padding:3rem\"><h2>{message}</h2></body></html>"
    );
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(), body
    );
    let _ = stream.write_all(response.as_bytes());
}
