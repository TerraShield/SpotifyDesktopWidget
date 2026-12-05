import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { LibraryPanel } from "./LibraryPanel";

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

type PlaybackCommand =
  | "spotify_resume_playback"
  | "spotify_pause_playback"
  | "spotify_next_track"
  | "spotify_previous_track";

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
  const totalSeconds = Math.floor(Math.max(0, milliseconds) / 1000);
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return `${minutes}:${String(seconds).padStart(2, "0")}`;
}

function App() {
  const [runtimeInfo, setRuntimeInfo] = useState<RuntimeInfo | null>(null);
  const [runtimeError, setRuntimeError] = useState<string | null>(null);
  const [authMessage, setAuthMessage] = useState<string | null>(null);
  const [authBusy, setAuthBusy] = useState(false);
  const [playerBusy, setPlayerBusy] = useState(false);
  const [playerMessage, setPlayerMessage] = useState<string | null>(null);
  const [smtcSnapshot, setSmtcSnapshot] = useState<PlaybackSnapshot | null>(null);
  const [smtcReceivedAt, setSmtcReceivedAt] = useState<number | null>(null);
  const [smtcMessage, setSmtcMessage] = useState<string | null>(null);
  const [clockNow, setClockNow] = useState(Date.now());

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
      setAuthMessage("Le navigateur va s'ouvrir pour autoriser Spotify. Après validation, actualise le statut ici.");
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
      setPlayerMessage(null);
      await inspectRuntime();
    } catch (error) {
      setAuthMessage(String(error));
    }
  }

  async function sendPlaybackCommand(command: PlaybackCommand) {
    setPlayerBusy(true);
    setPlayerMessage(null);
    try {
      await invoke(command);
      setPlayerMessage("Commande envoyée à Spotify.");
    } catch (error) {
      setPlayerMessage(String(error));
    } finally {
      setPlayerBusy(false);
    }
  }

  useEffect(() => {
    void inspectRuntime();
  }, []);

  useEffect(() => {
    const timer = window.setInterval(() => setClockNow(Date.now()), 500);
    return () => window.clearInterval(timer);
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
            setSmtcReceivedAt(Date.now());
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

  const currentPositionMs = smtcSnapshot
    ? Math.min(
        smtcSnapshot.durationMs > 0 ? smtcSnapshot.durationMs : Number.MAX_SAFE_INTEGER,
        smtcSnapshot.positionMs +
          (smtcSnapshot.isPlaying && smtcReceivedAt !== null
            ? Math.max(0, clockNow - smtcReceivedAt)
            : 0)
      )
    : 0;
  const progressPercent =
    smtcSnapshot && smtcSnapshot.durationMs > 0
      ? Math.min(100, (currentPositionMs / smtcSnapshot.durationMs) * 100)
      : 0;
  const spotifyConnected = runtimeInfo?.backend.spotifyAuth === "ready";
  const controlsDisabled = !spotifyConnected || playerBusy;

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
        <div className="eyebrow">JALON 5 · LECTEUR SPOTIFY</div>
        <h1>Ton espace musical.</h1>
        <p className="subtitle">
          Le lecteur suit la session Spotify exposée par Windows et transmet les commandes
          de lecture à Spotify via ton compte connecté.
        </p>

        <div className="panel-preview">
          <article className="preview-card player-card">
            <div className="card-label">LECTEUR</div>
            <div className="track-overview">
              <div className="disc-placeholder" aria-hidden="true">♫</div>
              <div className="track-copy">
                <strong>{smtcSnapshot?.title || "Aucun morceau détecté"}</strong>
                <span>{smtcSnapshot?.artist || "Lance Spotify pour commencer"}</span>
                {smtcSnapshot?.album && <span className="track-album">{smtcSnapshot.album}</span>}
              </div>
            </div>

            <div className="progress-section">
              <div
                className="progress-track"
                role="progressbar"
                aria-label="Progression du morceau"
                aria-valuemin={0}
                aria-valuemax={smtcSnapshot?.durationMs || 0}
                aria-valuenow={currentPositionMs}
              >
                <div className="progress-fill" style={{ width: `${progressPercent}%` }} />
              </div>
              <div className="progress-times">
                <span>{formatTime(currentPositionMs)}</span>
                <span>{smtcSnapshot && smtcSnapshot.durationMs > 0 ? formatTime(smtcSnapshot.durationMs) : "--:--"}</span>
              </div>
            </div>

            <div className="player-controls" aria-label="Contrôles de lecture">
              <button
                className="transport-button"
                aria-label="Morceau précédent"
                title="Morceau précédent"
                disabled={controlsDisabled}
                onClick={() => void sendPlaybackCommand("spotify_previous_track")}
              >|◀</button>
              <button
                className="transport-button primary"
                aria-label={smtcSnapshot?.isPlaying ? "Mettre en pause" : "Reprendre la lecture"}
                title={smtcSnapshot?.isPlaying ? "Pause" : "Lecture"}
                disabled={controlsDisabled}
                onClick={() => void sendPlaybackCommand(
                  smtcSnapshot?.isPlaying ? "spotify_pause_playback" : "spotify_resume_playback"
                )}
              >{smtcSnapshot?.isPlaying ? "Ⅱ" : "▶"}</button>
              <button
                className="transport-button"
                aria-label="Morceau suivant"
                title="Morceau suivant"
                disabled={controlsDisabled}
                onClick={() => void sendPlaybackCommand("spotify_next_track")}
              >▶|</button>
            </div>

            <div className="player-feedback" aria-live="polite">
              {playerMessage || (!spotifyConnected
                ? "Connecte ton compte Spotify pour activer les commandes."
                : smtcMessage || (smtcSnapshot?.isPlaying ? "En lecture" : "En pause"))}
            </div>
            {smtcSnapshot && (
              <div className="session-meta">
                Session Windows · {smtcSnapshot.playbackStatus}
              </div>
            )}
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

        {spotifyConnected && (
          <LibraryPanel onRequestAuthorization={() => void connectSpotify()} />
        )}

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
          </div>
          {authMessage && <p className="runtime-info">{authMessage}</p>}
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
        <span>{spotifyConnected ? "SPOTIFY CONNECTÉ" : "NON CONNECTÉ"}</span>
        <span>Jetons protégés par Windows</span>
      </footer>
    </main>
  );
}

export default App;
