import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type IntegrationStatus = "not_implemented" | "not_configured" | "ready" | "unavailable";

type BackendStatus = {
  version: string;
  uptimeSeconds: number;
  spotifyAuth: IntegrationStatus;
  playback: IntegrationStatus;
  lyrics: IntegrationStatus;
  secureStorage: IntegrationStatus;
};

type RuntimeInfo = {
  appVersion: string;
  desktopLayer: string;
  backend: BackendStatus;
};

type PlaybackSnapshot = {
  sourceAppId: string;
  title: string;
  artist: string;
  album: string;
  durationMs: number;
  positionMs: number;
  isPlaying: boolean;
  playbackStatus: string;
  timelineUpdatedAtUnixMs: number | null;
};

function formatStatus(status: IntegrationStatus): string {
  switch (status) {
    case "ready":
      return "Connecté";
    case "not_configured":
      return "Non connecté";
    case "unavailable":
      return "Indisponible";
    case "not_implemented":
      return "À implémenter";
  }
}

function formatTime(milliseconds: number): string {
  const totalSeconds = Math.floor(milliseconds / 1000);
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return `${minutes}:${String(seconds).padStart(2, "0")}`;
}

function App() {
  const [runtimeInfo, setRuntimeInfo] = useState<RuntimeInfo | null>(null);
  const [runtimeError, setRuntimeError] = useState<string | null>(null);
  const [authMessage, setAuthMessage] = useState<string | null>(null);
  const [authBusy, setAuthBusy] = useState(false);
  const [smtcBusy, setSmtcBusy] = useState(false);
  const [smtcSnapshot, setSmtcSnapshot] = useState<PlaybackSnapshot | null>(null);
  const [smtcMessage, setSmtcMessage] = useState<string | null>(null);

  async function inspectRuntime() {
    try {
      const [appVersion, desktopLayer, backend] = await Promise.all([
        getVersion(),
        invoke<string>("desktop_layer_status"),
        invoke<BackendStatus>("backend_status")
      ]);
      setRuntimeInfo({ appVersion, desktopLayer, backend });
      setRuntimeError(null);
    } catch (error) {
      setRuntimeError(String(error));
    }
  }

  async function connectSpotify() {
    setAuthBusy(true);
    setAuthMessage(null);
    try {
      await invoke("start_spotify_auth");
      setAuthMessage("Le navigateur va s'ouvrir pour autoriser Spotify. Après validation, reviens ici et actualise le statut.");
    } catch (error) {
      setAuthMessage(String(error));
    } finally {
      setAuthBusy(false);
    }
  }

  async function disconnectSpotify() {
    try {
      await invoke("disconnect_spotify");
      setAuthMessage("Compte Spotify déconnecté.");
      await inspectRuntime();
    } catch (error) {
      setAuthMessage(String(error));
    }
  }

  async function detectWindowsMediaSession() {
    setSmtcBusy(true);
    setSmtcMessage(null);
    try {
      const snapshot = await invoke<PlaybackSnapshot | null>("detect_windows_media_session");
      setSmtcSnapshot(snapshot);
      setSmtcMessage(snapshot ? null : "Aucune session Spotify n'est actuellement exposée par Windows.");
    } catch (error) {
      setSmtcSnapshot(null);
      setSmtcMessage(String(error));
    } finally {
      setSmtcBusy(false);
    }
  }

  useEffect(() => {
    void inspectRuntime();
  }, []);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;

    async function startPlaybackMonitoring() {
      try {
        // Register the listener before starting the worker so the initial
        // playback snapshot cannot be missed.
        const stopListening = await listen<PlaybackSnapshot | null>(
          "smtc-playback",
          (event) => {
            setSmtcSnapshot(event.payload);
            setSmtcMessage(
              event.payload
                ? null
                : "Aucune session Spotify n'est actuellement exposée par Windows."
            );
          }
        );

        if (cancelled) {
          stopListening();
          return;
        }

        unlisten = stopListening;
        await invoke("start_smtc_monitor");
      } catch (error) {
        if (!cancelled) {
          setSmtcMessage(`Monitoring Windows indisponible : ${String(error)}`);
        }
      }
    }

    void startPlaybackMonitoring();

    return () => {
      cancelled = true;
      unlisten?.();
      void invoke("stop_smtc_monitor").catch((error) => {
        console.error("Could not stop Windows media monitoring:", error);
      });
    };
  }, []);

  return (
    <main className="window-shell">
      <header className="titlebar" data-tauri-drag-region>
        <div className="brand" data-tauri-drag-region>
          <span className="brand-mark">♫</span>
          <span>Spotify Desktop Widget</span>
        </div>
        <div className="window-controls">
          <button className="window-control" aria-label="Minimize" onClick={() => invoke("minimize_window")}>−</button>
          <button className="window-control close" aria-label="Hide to tray" onClick={() => invoke("hide_window")}>×</button>
        </div>
      </header>

      <section className="welcome">
        <div className="eyebrow">JALON 4 · WINDOWS MEDIA SESSION</div>
        <h1>Ton espace musical.</h1>
        <p className="subtitle">
          Détection expérimentale de Spotify via Windows Media Session. Cette lecture des métadonnées
          est indépendante de l'authentification Spotify.
        </p>

        <div className="panel-preview">
          <article className="preview-card player-card">
            <div className="card-label">LECTEUR</div>
            <div className="disc-placeholder">♫</div>
            <strong>Spotify</strong>
            <span>Spotify Connect à venir</span>
          </article>
          <article className="preview-card lyrics-card">
            <div className="card-label">PAROLES</div>
            <div className="lyrics-lines">
              <span className="muted-line">Les paroles originales</span>
              <strong>La romanisation apparaîtra ici</strong>
              <span className="muted-line">Synchronisation à venir</span>
            </div>
          </article>
        </div>

        <div className="status-area">
          <div className="auth-actions">
            <button className="secondary-button" onClick={connectSpotify} disabled={authBusy}>
              {authBusy ? "Ouverture…" : "Connecter Spotify"}
            </button>
            <button className="secondary-button" onClick={disconnectSpotify}>
              Déconnecter
            </button>
            <button className="secondary-button" onClick={inspectRuntime}>
              Actualiser le statut
            </button>
            <button className="secondary-button" onClick={detectWindowsMediaSession} disabled={smtcBusy}>
              {smtcBusy ? "Détection…" : "Tester la détection Windows"}
            </button>
          </div>
          {authMessage && <p className="runtime-info">{authMessage}</p>}
          {smtcMessage && <p className="runtime-info">{smtcMessage}</p>}
          {smtcSnapshot && (
            <div className="runtime-info">
              <p><strong>{smtcSnapshot.title || "Titre inconnu"}</strong> — {smtcSnapshot.artist || "Artiste inconnu"}</p>
              <p>{smtcSnapshot.album || "Album inconnu"}</p>
              <p>
                {smtcSnapshot.isPlaying ? "En lecture" : "En pause"} · {formatTime(smtcSnapshot.positionMs)}
                {" / "}{formatTime(smtcSnapshot.durationMs)}
              </p>
              <p>Session Windows : {smtcSnapshot.sourceAppId}</p>
              <p>État SMTC : {smtcSnapshot.playbackStatus}</p>
            </div>
          )}
          {runtimeInfo && (
            <div className="runtime-info">
              <p>
                Tauri {runtimeInfo.appVersion} · Backend Rust {runtimeInfo.backend.version}
              </p>
              <p>Bureau Windows : {runtimeInfo.desktopLayer}</p>
              <p>OAuth Spotify : {formatStatus(runtimeInfo.backend.spotifyAuth)}</p>
              <p>Lecture : {formatStatus(runtimeInfo.backend.playback)}</p>
              <p>Paroles : {formatStatus(runtimeInfo.backend.lyrics)}</p>
              <p>Gestionnaire d’identifiants : {formatStatus(runtimeInfo.backend.secureStorage)}</p>
            </div>
          )}
          {runtimeError && <p className="runtime-error">{runtimeError}</p>}
        </div>
      </section>

      <footer>
        <span>{runtimeInfo?.backend.spotifyAuth === "ready" ? "SPOTIFY CONNECTÉ" : "NON CONNECTÉ"}</span>
        <span>Jetons protégés par Windows</span>
      </footer>
    </main>
  );
}

export default App;
