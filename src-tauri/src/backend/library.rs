use super::{spotify, storage::CredentialStore};
use reqwest::{blocking::Client, StatusCode};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const API_BASE: &str = "https://api.spotify.com/v1";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const PAGE_SIZE: u32 = 50;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistPage {
    pub items: Vec<Playlist>,
    pub total: u32,
    pub offset: u32,
    pub has_more: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub uri: String,
    pub description: Option<String>,
    pub images: Vec<SpotifyImage>,
    pub owner: Option<PlaylistOwner>,
    pub public: Option<bool>,
    pub collaborative: bool,
    pub item_count: u32,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyImage {
    pub url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistOwner {
    #[serde(rename = "displayName", alias = "display_name")]
    pub display_name: Option<String>,
    pub id: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistItemsPage {
    pub items: Vec<PlaylistItem>,
    pub total: u32,
    pub offset: u32,
    pub has_more: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistItem {
    pub track: Option<SpotifyTrack>,
    pub added_at: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedTracksPage {
    pub items: Vec<SavedTrack>,
    pub total: u32,
    pub offset: u32,
    pub has_more: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedTrack {
    pub track: Option<SpotifyTrack>,
    pub added_at: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyTrack {
    pub id: Option<String>,
    pub uri: Option<String>,
    pub name: String,
    #[serde(rename = "durationMs", alias = "duration_ms")]
    pub duration_ms: Option<u64>,
    #[serde(default)]
    pub artists: Vec<SpotifyArtist>,
    pub album: Option<SpotifyAlbum>,
    #[serde(rename = "isPlayable", alias = "is_playable")]
    pub is_playable: Option<bool>,
    #[serde(rename = "type")]
    pub item_type: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyArtist {
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyAlbum {
    pub name: String,
    #[serde(default)]
    pub images: Vec<SpotifyImage>,
}

#[derive(Deserialize)]
struct Paging<T> {
    items: Vec<T>,
    total: u32,
    offset: u32,
    next: Option<String>,
}

#[derive(Deserialize)]
struct PlaylistResponse {
    id: String,
    name: String,
    uri: String,
    description: Option<String>,
    #[serde(default)]
    images: Vec<SpotifyImage>,
    owner: Option<PlaylistOwner>,
    public: Option<bool>,
    #[serde(default)]
    collaborative: bool,
    items: Option<ItemCount>,
    tracks: Option<ItemCount>,
}

#[derive(Deserialize)]
struct ItemCount {
    total: u32,
}

#[derive(Deserialize)]
struct PlaylistItemResponse {
    item: Option<SpotifyTrack>,
    track: Option<SpotifyTrack>,
    #[serde(rename = "addedAt", alias = "added_at")]
    added_at: Option<String>,
}

#[derive(Deserialize)]
struct SavedTrackResponse {
    track: Option<SpotifyTrack>,
    #[serde(rename = "addedAt", alias = "added_at")]
    added_at: Option<String>,
}

/// Retrieves playlists owned or followed by the authenticated Spotify user.
pub fn get_playlists(store: &CredentialStore, offset: u32) -> Result<PlaylistPage, String> {
    let page: Paging<PlaylistResponse> = get_page(
        store,
        &format!("{API_BASE}/me/playlists"),
        offset,
    )?;

    let items = page
        .items
        .into_iter()
        .map(|playlist| Playlist {
            id: playlist.id,
            name: playlist.name,
            uri: playlist.uri,
            description: playlist.description,
            images: playlist.images,
            owner: playlist.owner,
            public: playlist.public,
            collaborative: playlist.collaborative,
            item_count: playlist
                .items
                .or(playlist.tracks)
                .map(|summary| summary.total)
                .unwrap_or(0),
        })
        .collect();

    Ok(PlaylistPage {
        items,
        total: page.total,
        offset: page.offset,
        has_more: page.next.is_some(),
    })
}

/// Retrieves one page of items from a playlist.
pub fn get_playlist_items(
    store: &CredentialStore,
    playlist_id: &str,
    offset: u32,
) -> Result<PlaylistItemsPage, String> {
    validate_playlist_id(playlist_id)?;
    let page: Paging<PlaylistItemResponse> = get_page(
        store,
        &format!("{API_BASE}/playlists/{playlist_id}/items"),
        offset,
    )?;

    Ok(PlaylistItemsPage {
        items: page
            .items
            .into_iter()
            .map(|entry| PlaylistItem {
                track: entry.item.or(entry.track),
                added_at: entry.added_at,
            })
            .collect(),
        total: page.total,
        offset: page.offset,
        has_more: page.next.is_some(),
    })
}

/// Retrieves one page of tracks saved in the authenticated user's library.
pub fn get_saved_tracks(
    store: &CredentialStore,
    offset: u32,
) -> Result<SavedTracksPage, String> {
    let page: Paging<SavedTrackResponse> =
        get_page(store, &format!("{API_BASE}/me/tracks"), offset)?;

    Ok(SavedTracksPage {
        items: page
            .items
            .into_iter()
            .map(|entry| SavedTrack {
                track: entry.track,
                added_at: entry.added_at,
            })
            .collect(),
        total: page.total,
        offset: page.offset,
        has_more: page.next.is_some(),
    })
}

fn get_page<T: for<'de> Deserialize<'de>>(
    store: &CredentialStore,
    endpoint: &str,
    offset: u32,
) -> Result<Paging<T>, String> {
    let access_token = spotify::fresh_access_token(store)?;
    let client = Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|_| "Impossible d'initialiser la connexion à Spotify.".to_string())?;

    let response = client
        .get(endpoint)
        .bearer_auth(access_token.as_str())
        .query(&[("limit", PAGE_SIZE.to_string()), ("offset", offset.to_string())])
        .send()
        .map_err(|_| "Impossible de contacter Spotify pour charger la bibliothèque.".to_string())?;

    if !response.status().is_success() {
        let status = response.status();
        let retry_after = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        return Err(api_error(status, retry_after.as_deref()));
    }

    response
        .json()
        .map_err(|_| "Spotify a renvoyé une réponse de bibliothèque illisible.".to_string())
}

/// Opens a Spotify playlist or track in the user's default Spotify handler/browser.
pub fn open_in_spotify(uri: &str) -> Result<(), String> {
    let (kind, id) = uri
        .strip_prefix("spotify:")
        .and_then(|value| value.split_once(':'))
        .ok_or_else(|| "URI Spotify invalide.".to_string())?;

    if !matches!(kind, "playlist" | "track")
        || id.is_empty()
        || id.len() > 64
        || !id.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        return Err("Seules les playlists et les morceaux Spotify peuvent être ouverts.".into());
    }

    open::that(format!("https://open.spotify.com/{kind}/{id}"))
        .map_err(|_| "Impossible d'ouvrir le contenu dans Spotify.".to_string())
}

fn validate_playlist_id(playlist_id: &str) -> Result<(), String> {
    if playlist_id.is_empty()
        || playlist_id.len() > 64
        || !playlist_id.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        return Err("Identifiant de playlist Spotify invalide.".into());
    }
    Ok(())
}

fn api_error(status: StatusCode, retry_after: Option<&str>) -> String {
    match status {
        StatusCode::UNAUTHORIZED => {
            "La session Spotify n'est plus autorisée. Reconnecte ton compte.".into()
        }
        StatusCode::FORBIDDEN => {
            "Spotify refuse l'accès à ces données. Vérifie les autorisations OAuth et, pour le contenu d'une playlist, que tu en es propriétaire ou collaborateur.".into()
        }
        StatusCode::NOT_FOUND => "Cette playlist Spotify est introuvable ou inaccessible.".into(),
        StatusCode::TOO_MANY_REQUESTS => match retry_after {
            Some(seconds) => format!(
                "Spotify limite temporairement les requêtes. Réessaie dans {seconds} secondes."
            ),
            None => "Spotify limite temporairement les requêtes. Réessaie dans quelques instants.".into(),
        },
        status if status.is_server_error() => {
            "Le service Spotify rencontre un problème temporaire. Réessaie plus tard.".into()
        }
        _ => format!("Spotify a refusé la requête (HTTP {}).", status.as_u16()),
    }
}

#[cfg(test)]
mod tests {
    use super::{api_error, validate_playlist_id};
    use reqwest::StatusCode;


    #[test]
    fn deserializes_current_playlist_items_shape() {
        let json = r#"{
            "items": [{
                "item": {
                    "id": "4iV5W9uYEdYUVa79Axb7Rh",
                    "uri": "spotify:track:4iV5W9uYEdYUVa79Axb7Rh",
                    "name": "Example track",
                    "duration_ms": 192000,
                    "artists": [{ "name": "Example artist" }],
                    "album": { "name": "Example album", "images": [] },
                    "type": "track"
                },
                "added_at": "2026-01-01T00:00:00Z"
            }],
            "total": 1,
            "offset": 0,
            "next": null
        }"#;

        let page: super::Paging<super::PlaylistItemResponse> =
            serde_json::from_str(json).unwrap();
        let track = page.items[0].item.as_ref().unwrap();
        assert_eq!(track.name, "Example track");
        assert_eq!(track.artists[0].name, "Example artist");
        assert_eq!(track.duration_ms, Some(192000));
        assert_eq!(track.item_type.as_deref(), Some("track"));

        let serialized = serde_json::to_value(track).unwrap();
        assert_eq!(serialized["durationMs"], 192000);
        assert!(serialized.get("duration_ms").is_none());
    }

    #[test]
    fn deserializes_playlist_item_count_and_legacy_track_shape() {
        let playlist_json = r#"{
            "id": "3cEYpjA9oz9GiPac4AsH4n",
            "name": "Example playlist",
            "uri": "spotify:playlist:3cEYpjA9oz9GiPac4AsH4n",
            "description": null,
            "images": [],
            "owner": { "display_name": "Listener", "id": "listener" },
            "public": false,
            "collaborative": false,
            "items": { "href": "https://api.spotify.com/v1/playlists/example/items", "total": 12 }
        }"#;

        let playlist: super::PlaylistResponse = serde_json::from_str(playlist_json).unwrap();
        assert_eq!(playlist.items.unwrap().total, 12);
        assert_eq!(
            playlist.owner.unwrap().display_name.as_deref(),
            Some("Listener")
        );

        let item_json = r#"{
            "track": {
                "id": "4iV5W9uYEdYUVa79Axb7Rh",
                "uri": "spotify:track:4iV5W9uYEdYUVa79Axb7Rh",
                "name": "Legacy track shape",
                "artists": [],
                "type": "track"
            },
            "added_at": null
        }"#;
        let item: super::PlaylistItemResponse = serde_json::from_str(item_json).unwrap();
        assert_eq!(item.track.unwrap().name, "Legacy track shape");
    }

    #[test]
    fn rejects_empty_or_malformed_playlist_ids() {
        assert!(validate_playlist_id("").is_err());
        assert!(validate_playlist_id("../me/tracks").is_err());
        assert!(validate_playlist_id("playlist id").is_err());
    }

    #[test]
    fn accepts_spotify_base62_playlist_ids() {
        assert!(validate_playlist_id("3cEYpjA9oz9GiPac4AsH4n").is_ok());
    }

    #[test]
    fn explains_missing_library_permissions() {
        assert!(api_error(StatusCode::FORBIDDEN, None).contains("autorisations"));
    }

    #[test]
    fn preserves_retry_after_for_rate_limits() {
        assert!(api_error(StatusCode::TOO_MANY_REQUESTS, Some("8")).contains("8 secondes"));
    }
}
