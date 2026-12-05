import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type SpotifyImage = {
  url: string;
  width: number | null;
  height: number | null;
};

type SpotifyTrack = {
  id: string | null;
  uri: string | null;
  name: string;
  durationMs: number | null;
  artists: { name: string }[];
  album: { name: string; images: SpotifyImage[] } | null;
  isPlayable: boolean | null;
  type: string | null;
};

type Playlist = {
  id: string;
  name: string;
  uri: string;
  description: string | null;
  images: SpotifyImage[];
  owner: { displayName: string | null; id: string | null } | null;
  public: boolean | null;
  collaborative: boolean;
  itemCount: number;
};

type PlaylistPage = {
  items: Playlist[];
  total: number;
  offset: number;
  hasMore: boolean;
};

type PlaylistItemsPage = {
  items: { track: SpotifyTrack | null; addedAt: string | null }[];
  total: number;
  offset: number;
  hasMore: boolean;
};

type SavedTracksPage = {
  items: { track: SpotifyTrack | null; addedAt: string | null }[];
  total: number;
  offset: number;
  hasMore: boolean;
};

type LibraryTab = "playlists" | "saved";

function formatDuration(milliseconds: number | null): string {
  if (milliseconds === null || !Number.isFinite(milliseconds)) return "--:--";
  const seconds = Math.floor(milliseconds / 1000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

function trackSubtitle(track: SpotifyTrack): string {
  const artists = track.artists.map((artist) => artist.name).filter(Boolean).join(", ");
  if (artists) return artists;
  return track.type === "episode" ? "Épisode" : "Artiste inconnu";
}

type LibraryPanelProps = {
  onRequestAuthorization: () => void;
};

export function LibraryPanel({ onRequestAuthorization }: LibraryPanelProps) {
  const [tab, setTab] = useState<LibraryTab>("playlists");
  const [playlists, setPlaylists] = useState<Playlist[]>([]);
  const [savedTracks, setSavedTracks] = useState<SavedTracksPage["items"]>([]);
  const [playlistItems, setPlaylistItems] = useState<PlaylistItemsPage["items"]>([]);
  const [selectedPlaylist, setSelectedPlaylist] = useState<Playlist | null>(null);
  const [playlistsHasMore, setPlaylistsHasMore] = useState(false);
  const [savedHasMore, setSavedHasMore] = useState(false);
  const [playlistItemsHasMore, setPlaylistItemsHasMore] = useState(false);
  const [savedLoaded, setSavedLoaded] = useState(false);
  const [busy, setBusy] = useState(false);
  const [playingUri, setPlayingUri] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);

  async function loadPlaylists(reset: boolean) {
    setBusy(true);
    setError(null);
    setActionError(null);
    setMessage(null);
    const offset = reset ? 0 : playlists.length;
    try {
      const page = await invoke<PlaylistPage>("get_spotify_playlists", { offset });
      setPlaylists((current) => reset ? page.items : [...current, ...page.items]);
      setPlaylistsHasMore(page.hasMore);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  }

  async function loadSavedTracks(reset: boolean) {
    setBusy(true);
    setError(null);
    setActionError(null);
    setMessage(null);
    const offset = reset ? 0 : savedTracks.length;
    try {
      const page = await invoke<SavedTracksPage>("get_spotify_saved_tracks", { offset });
      setSavedTracks((current) => reset ? page.items : [...current, ...page.items]);
      setSavedHasMore(page.hasMore);
      setSavedLoaded(true);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  }

  async function loadPlaylistItems(playlist: Playlist, reset: boolean) {
    setBusy(true);
    setError(null);
    setActionError(null);
    setMessage(null);
    const offset = reset ? 0 : playlistItems.length;
    try {
      const page = await invoke<PlaylistItemsPage>("get_spotify_playlist_items", {
        playlistId: playlist.id,
        offset
      });
      setPlaylistItems((current) => reset ? page.items : [...current, ...page.items]);
      setPlaylistItemsHasMore(page.hasMore);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  }

  async function selectPlaylist(playlist: Playlist) {
    setSelectedPlaylist(playlist);
    setPlaylistItems([]);
    setPlaylistItemsHasMore(false);
    await loadPlaylistItems(playlist, true);
  }

  async function playTrack(track: SpotifyTrack) {
    if (!track.uri?.startsWith("spotify:track:") || track.isPlayable === false || track.type === "episode") return;
    setPlayingUri(track.uri);
    setError(null);
    setActionError(null);
    setMessage(null);
    try {
      await invoke("spotify_play_track", { trackUri: track.uri });
      setMessage(`Lecture demandée : ${track.name}`);
    } catch (reason) {
      setActionError(String(reason));
    } finally {
      setPlayingUri(null);
    }
  }

  async function openInSpotify(uri: string) {
    setActionError(null);
    try {
      await invoke("spotify_open_content", { uri });
    } catch (reason) {
      setActionError(String(reason));
    }
  }

  useEffect(() => {
    void loadPlaylists(true);
  }, []);

  function renderTrack(track: SpotifyTrack | null, index: number) {
    if (!track) {
      return (
        <div className="library-track unavailable" key={`unavailable-${index}`}>
          <span className="library-track-index">{index + 1}</span>
          <span className="library-track-copy">
            <strong>Contenu indisponible</strong>
            <small>Ce morceau n'est plus accessible sur Spotify</small>
          </span>
        </div>
      );
    }

    const canPlay = Boolean(track.uri?.startsWith("spotify:track:"))
      && track.isPlayable !== false
      && track.type !== "episode";

    return (
      <div className="library-track" key={`${track.uri || "track"}-${index}`}>
        <button
          className="library-track-play"
          aria-label={`Lire ${track.name}`}
          disabled={!canPlay || playingUri === track.uri}
          onClick={() => void playTrack(track)}
        >
          {playingUri === track.uri ? "…" : "▶"}
        </button>
        <span className="library-track-copy">
          <strong>{track.name || "Titre inconnu"}</strong>
          <small>{trackSubtitle(track)}{track.album?.name ? ` · ${track.album.name}` : ""}</small>
        </span>
        <span className="library-track-duration">{formatDuration(track.durationMs)}</span>
        {track.uri?.startsWith("spotify:track:") && (
          <button
            className="library-open-link"
            title="Ouvrir dans Spotify"
            aria-label={`Ouvrir ${track.name} dans Spotify`}
            onClick={() => void openInSpotify(track.uri!)}
          >↗</button>
        )}
      </div>
    );
  }

  return (
    <section className="library-panel">
      <div className="library-heading">
        <div>
          <div className="card-label">BIBLIOTHÈQUE</div>
          <h2>Ta musique.</h2>
          <p>Parcours tes playlists et tes titres enregistrés.</p>
        </div>
        <button
          className="library-refresh"
          disabled={busy}
          onClick={() => {
            if (selectedPlaylist) void loadPlaylistItems(selectedPlaylist, true);
            else if (tab === "playlists") void loadPlaylists(true);
            else void loadSavedTracks(true);
          }}
        >Actualiser</button>
      </div>

      {selectedPlaylist ? (
        <>
          <div className="library-breadcrumb">
            <button onClick={() => { setSelectedPlaylist(null); setPlaylistItems([]); setError(null); }}>
              ← Playlists
            </button>
            <span>{selectedPlaylist.name}</span>
            <button className="library-open-link" title="Ouvrir dans Spotify" onClick={() => void openInSpotify(selectedPlaylist.uri)}>↗</button>
          </div>
          <div className="library-list">
            {playlistItems.map((entry, index) => renderTrack(entry.track, index))}
            {!busy && playlistItems.length === 0 && !error && (
              <div className="library-empty">Cette playlist ne contient aucun élément lisible.</div>
            )}
          </div>
          {playlistItemsHasMore && (
            <button className="library-load-more" disabled={busy} onClick={() => void loadPlaylistItems(selectedPlaylist, false)}>
              Charger plus de titres
            </button>
          )}
          <div className="library-count">{playlistItems.length} éléments chargés</div>
        </>
      ) : (
        <>
          <div className="library-tabs">
            <button className={tab === "playlists" ? "active" : ""} onClick={() => { setTab("playlists"); setError(null); }}>
              Playlists
            </button>
            <button className={tab === "saved" ? "active" : ""} onClick={() => {
              setTab("saved");
              setError(null);
              if (!savedLoaded) void loadSavedTracks(true);
            }}>
              Titres likés
            </button>
          </div>

          {tab === "playlists" ? (
            <div className="library-list">
              {playlists.map((playlist) => (
                <button className="library-playlist" key={playlist.id} onClick={() => void selectPlaylist(playlist)}>
                  <span className="library-playlist-icon">♫</span>
                  <span className="library-playlist-copy">
                    <strong>{playlist.name}</strong>
                    <small>{playlist.itemCount} titres · {playlist.owner?.displayName || "Spotify"}</small>
                  </span>
                  <span className="library-chevron">›</span>
                </button>
              ))}
              {!busy && playlists.length === 0 && !error && (
                <div className="library-empty">Aucune playlist trouvée.</div>
              )}
            </div>
          ) : (
            <div className="library-list">
              {savedTracks.map((entry, index) => renderTrack(entry.track, index))}
              {!busy && savedLoaded && savedTracks.length === 0 && !error && (
                <div className="library-empty">Aucun titre enregistré.</div>
              )}
            </div>
          )}

          {tab === "playlists" && playlistsHasMore && (
            <button className="library-load-more" disabled={busy} onClick={() => void loadPlaylists(false)}>
              Charger plus de playlists
            </button>
          )}
          {tab === "saved" && savedHasMore && (
            <button className="library-load-more" disabled={busy} onClick={() => void loadSavedTracks(false)}>
              Charger plus de titres
            </button>
          )}
          {tab === "playlists" && (
            <div className="library-count">{playlists.length} / {playlists.length > 0 ? "playlists chargées" : "0 playlist"}</div>
          )}
          {tab === "saved" && (
            <div className="library-count">{savedTracks.length} titres chargés</div>
          )}
        </>
      )}

      {busy && <div className="library-feedback">Chargement depuis Spotify…</div>}
      {message && <div className="library-success">{message}</div>}
      {actionError && <div className="library-error">{actionError}</div>}
      {error && (
        <div className="library-error">
          <span>{error}</span>
          <p>Si tu viens d'ajouter la bibliothèque, reconnecte ton compte pour accorder les nouvelles autorisations Spotify.</p>
          <button className="library-load-more" onClick={onRequestAuthorization}>Autoriser la bibliothèque</button>
        </div>
      )}
    </section>
  );
}
