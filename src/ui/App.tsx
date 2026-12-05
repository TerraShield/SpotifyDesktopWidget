import { useEffect, useRef, useState } from "react";
import { PhysicalPosition, PhysicalSize } from "@tauri-apps/api/dpi";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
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
type RuntimeInfo = { appVersion: string; desktopLayer: string; backend: BackendStatus };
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

function formatTime(milliseconds: number): string {
  const totalSeconds = Math.floor(Math.max(0, milliseconds) / 1000);
  return String(Math.floor(totalSeconds / 60)) + ":" + String(totalSeconds % 60).padStart(2, "0");
}

type PlayerPanelProps = {
  snapshot: PlaybackSnapshot | null;
  currentPositionMs: number;
  progressPercent: number;
  connected: boolean;
  busy: boolean;
  feedback: string | null;
  sessionMessage: string | null;
  onCommand: (command: PlaybackCommand) => void;
  onOpenLibrary: () => void;
};

function PlayerPanel(props: PlayerPanelProps) {
  const snapshot = props.snapshot;
  const disabled = !props.connected || props.busy;

  return (
    <section className="glass-panel player-panel">
      <div className="panel-heading">
        <div>
          <span className="eyebrow">LECTEUR</span>
          <h1>À l'écoute</h1>
        </div>
        <button className="icon-button" onClick={props.onOpenLibrary} aria-label="Ouvrir la bibliothèque" title="Bibliothèque">☷</button>
      </div>

      <div className="track-artwork" aria-hidden="true">
        <div className="artwork-orbit artwork-orbit-one" />
        <div className="artwork-orbit artwork-orbit-two" />
        <span>♫</span>
      </div>

      <div className="track-information">
        <span className="track-state">{snapshot ? (snapshot.isPlaying ? "EN LECTURE" : "EN PAUSE") : "EN ATTENTE"}</span>
        <h2 title={snapshot ? snapshot.title : "Aucun morceau détecté"}>{snapshot ? snapshot.title : "Aucun morceau détecté"}</h2>
        <p title={snapshot ? snapshot.artist : "Lance Spotify pour commencer"}>{snapshot ? snapshot.artist : "Lance Spotify pour commencer"}</p>
        {snapshot && snapshot.album ? <span className="track-album">{snapshot.album}</span> : null}
      </div>

      <div className="progress-section">
        <div className="progress-track" role="progressbar" aria-label="Progression du morceau" aria-valuemin={0} aria-valuemax={snapshot ? snapshot.durationMs : 0} aria-valuenow={props.currentPositionMs}>
          <div className="progress-fill" style={{ width: String(props.progressPercent) + "%" }} />
        </div>
        <div className="progress-times">
          <span>{formatTime(props.currentPositionMs)}</span>
          <span>{snapshot && snapshot.durationMs > 0 ? formatTime(snapshot.durationMs) : "--:--"}</span>
        </div>
      </div>

      <div className="player-controls" aria-label="Contrôles de lecture">
        <button className="transport-button" aria-label="Morceau précédent" title="Précédent" disabled={disabled} onClick={() => props.onCommand("spotify_previous_track")}>|◀</button>
        <button className="transport-button primary" aria-label={snapshot && snapshot.isPlaying ? "Mettre en pause" : "Reprendre la lecture"} title={snapshot && snapshot.isPlaying ? "Pause" : "Lecture"} disabled={disabled} onClick={() => props.onCommand(snapshot && snapshot.isPlaying ? "spotify_pause_playback" : "spotify_resume_playback")}>{snapshot && snapshot.isPlaying ? "Ⅱ" : "▶"}</button>
        <button className="transport-button" aria-label="Morceau suivant" title="Suivant" disabled={disabled} onClick={() => props.onCommand("spotify_next_track")}>▶|</button>
      </div>

      <div className="player-feedback" aria-live="polite">
        {props.feedback || (!props.connected ? "Connecte Spotify pour activer les commandes." : props.sessionMessage || "Synchronisé avec Windows")}
      </div>
    </section>
  );
}

function LyricsPanel({ snapshot }: { snapshot: PlaybackSnapshot | null }) {
  return (
    <section className="glass-panel lyrics-panel">
      <div className="lyrics-heading">
        <span className="eyebrow">PAROLES</span>
        <span className="lyrics-mode">SYNCHRONISATION À VENIR</span>
      </div>
      <div className="lyrics-stage">
        <div className="lyrics-orb" aria-hidden="true" />
        <span className="lyrics-kicker">{snapshot ? "MORCEAU EN COURS" : "ESPACE MUSICAL"}</span>
        <h2>{snapshot ? snapshot.title : "Les paroles prendront vie ici."}</h2>
        <p>{snapshot ? snapshot.artist : "Lance un morceau sur Spotify pour commencer."}</p>
        <div className="lyrics-divider" />
        <span className="lyrics-empty-title">En attente des paroles</span>
        <span className="lyrics-empty-copy">Les lignes originales et leur synchronisation apparaîtront dans cet espace.</span>
      </div>
      <div className="lyrics-footer">
        <span>ORIGINAL</span>
        <span>ROMANISATION · AUTO</span>
      </div>
    </section>
  );
}


type WindowMode = "normal" | "retracting" | "compact" | "expanded" | "restoring";
type SavedWindowGeometry = { x: number; y: number; width: number; height: number };

type MiniPlayerProps = {
  mode: Exclude<WindowMode, "normal" | "restoring">;
  snapshot: PlaybackSnapshot | null;
  currentPositionMs: number;
  progressPercent: number;
  connected: boolean;
  busy: boolean;
  onCommand: (command: PlaybackCommand) => void;
  onMouseEnter: () => void;
  onMouseLeave: () => void;
};

function MiniPlayer(props: MiniPlayerProps) {
  const snapshot = props.snapshot;
  const disabled = !props.connected || props.busy;
  const expanded = props.mode === "expanded";

  return (
    <section
      className={"mini-player " + (expanded ? "is-expanded" : "is-compact")}
      onMouseEnter={props.onMouseEnter}
      onMouseLeave={props.onMouseLeave}
      aria-label="Mini-lecteur Spotify"
    >
      <div className="mini-player-main">
        <div className="mini-player-artwork" aria-hidden="true">♫</div>
        <div className="mini-player-track">
          <strong title={snapshot?.title || "Aucun morceau détecté"}>{snapshot?.title || "Aucun morceau détecté"}</strong>
          <span title={snapshot?.artist || "En attente de Spotify"}>{snapshot?.artist || "En attente de Spotify"}</span>
          {expanded && snapshot?.album ? <small title={snapshot.album}>{snapshot.album}</small> : null}
        </div>
        <div className="mini-player-controls" aria-label="Contrôles de lecture">
          <button disabled={disabled} aria-label="Morceau précédent" title="Précédent" onClick={() => props.onCommand("spotify_previous_track")}>|◀</button>
          <button className="mini-player-play" disabled={disabled} aria-label={snapshot?.isPlaying ? "Mettre en pause" : "Reprendre la lecture"} title={snapshot?.isPlaying ? "Pause" : "Lecture"} onClick={() => props.onCommand(snapshot?.isPlaying ? "spotify_pause_playback" : "spotify_resume_playback")}>{snapshot?.isPlaying ? "Ⅱ" : "▶"}</button>
          <button disabled={disabled} aria-label="Morceau suivant" title="Suivant" onClick={() => props.onCommand("spotify_next_track")}>▶|</button>
        </div>
      </div>
      {expanded ? (
        <div className="mini-player-expanded-meta">
          <span>{formatTime(props.currentPositionMs)}</span>
          <span>{snapshot && snapshot.durationMs > 0 ? formatTime(snapshot.durationMs) : "--:--"}</span>
        </div>
      ) : null}
      <div className="mini-player-progress" role="progressbar" aria-label="Progression du morceau" aria-valuemin={0} aria-valuemax={snapshot?.durationMs || 0} aria-valuenow={props.currentPositionMs}>
        <div style={{ width: String(props.progressPercent) + "%" }} />
      </div>
    </section>
  );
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
  const [libraryOpen, setLibraryOpen] = useState(false);
  const [windowMode, setWindowMode] = useState<WindowMode>("normal");
  const [snapHint, setSnapHint] = useState(false);
  const windowModeRef = useRef<WindowMode>("normal");
  const savedGeometryRef = useRef<SavedWindowGeometry | null>(null);
  const hoverTimerRef = useRef<number | null>(null);
  const enterRetractedRef = useRef<() => Promise<void>>(async () => {});
  const restoreNormalRef = useRef<() => Promise<void>>(async () => {});
  const currentWindow = getCurrentWindow();

  function updateWindowMode(nextMode: WindowMode) {
    windowModeRef.current = nextMode;
    setWindowMode(nextMode);
  }

  async function enterRetractedMode() {
    if (windowModeRef.current !== "normal") return;

    const [position, size, currentMonitor] = await Promise.all([
      currentWindow.outerPosition(),
      currentWindow.outerSize(),
      currentWindow.currentMonitor()
    ]);
    const monitor = currentMonitor ?? await currentWindow.primaryMonitor();
    if (!monitor) return;

    savedGeometryRef.current = {
      x: position.x,
      y: position.y,
      width: size.width,
      height: size.height
    };

    const bandWidth = 440;
    const bandX = Math.max(
      monitor.position.x,
      Math.min(
        Math.round(position.x + size.width / 2 - bandWidth / 2),
        monitor.position.x + monitor.size.width - bandWidth
      )
    );

    updateWindowMode("retracting");
    setLibraryOpen(false);
    setSnapHint(false);

    await currentWindow.setMinSize(new PhysicalSize(400, 64));
    await currentWindow.setSize(new PhysicalSize(bandWidth, 145));
    await currentWindow.setPosition(new PhysicalPosition(bandX, monitor.position.y));

    window.setTimeout(() => {
      if (windowModeRef.current !== "retracting") return;
      void currentWindow.setSize(new PhysicalSize(bandWidth, 64)).then(() => {
        updateWindowMode("compact");
      });
    }, 230);
  }

  async function expandMiniPlayer() {
    if (windowModeRef.current !== "compact") return;
    if (hoverTimerRef.current !== null) window.clearTimeout(hoverTimerRef.current);
    hoverTimerRef.current = null;
    updateWindowMode("expanded");
    await currentWindow.setSize(new PhysicalSize(440, 145));
  }

  function scheduleMiniPlayerCollapse() {
    if (hoverTimerRef.current !== null) window.clearTimeout(hoverTimerRef.current);
    hoverTimerRef.current = window.setTimeout(() => {
      if (windowModeRef.current !== "expanded") return;
      void currentWindow.setSize(new PhysicalSize(440, 64)).then(() => {
        updateWindowMode("compact");
      });
    }, 1200);
  }

  async function restoreNormalMode() {
    const saved = savedGeometryRef.current;
    if (!saved || windowModeRef.current === "normal" || windowModeRef.current === "restoring") return;

    if (hoverTimerRef.current !== null) window.clearTimeout(hoverTimerRef.current);
    hoverTimerRef.current = null;
    updateWindowMode("restoring");

    await currentWindow.setMinSize(new PhysicalSize(780, 520));
    await currentWindow.setSize(new PhysicalSize(saved.width, saved.height));
    await currentWindow.setPosition(new PhysicalPosition(saved.x, saved.y));
    await currentWindow.setFocus();

    savedGeometryRef.current = null;
    window.setTimeout(() => updateWindowMode("normal"), 180);
  }

  enterRetractedRef.current = enterRetractedMode;
  restoreNormalRef.current = restoreNormalMode;


  async function inspectRuntime() {
    try {
      const result = await Promise.all([
        getVersion(),
        invoke<string>("desktop_layer_status"),
        invoke<BackendStatus>("backend_status")
      ]);
      setRuntimeInfo({ appVersion: result[0], desktopLayer: result[1], backend: result[2] });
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
      setAuthMessage("Autorisation Spotify ouverte dans ton navigateur.");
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
      setLibraryOpen(false);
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

  useEffect(() => { void inspectRuntime(); }, []);
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;

    void currentWindow.onMoved(({ payload: position }) => {
      if (windowModeRef.current !== "normal") return;
      void currentWindow.currentMonitor().then((monitor) => {
        if (monitor && windowModeRef.current === "normal") {
          setSnapHint(position.y <= monitor.position.y + 25);
        }
      });
    }).then((stop) => {
      if (cancelled) stop();
      else unlisten = stop;
    }).catch((error) => console.error("Could not observe native window movement:", error));

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;

    void listen("window-move-ended", async () => {
      if (windowModeRef.current !== "normal") return;
      const [position, monitor] = await Promise.all([
        currentWindow.outerPosition(),
        currentWindow.currentMonitor()
      ]);
      if (monitor && position.y <= monitor.position.y + 25) {
        await enterRetractedRef.current();
      } else {
        setSnapHint(false);
      }
    }).then((stop) => {
      if (cancelled) stop();
      else unlisten = stop;
    });

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;

    void listen("window-restore-requested", () => {
      void restoreNormalRef.current();
    }).then((stop) => {
      if (cancelled) stop();
      else unlisten = stop;
    });

    return () => {
      cancelled = true;
      unlisten?.();
      if (hoverTimerRef.current !== null) window.clearTimeout(hoverTimerRef.current);
    };
  }, []);


  useEffect(() => {
    const timer = window.setInterval(() => setClockNow(Date.now()), 500);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") setLibraryOpen(false);
    };
    window.addEventListener("keydown", closeOnEscape);
    return () => window.removeEventListener("keydown", closeOnEscape);
  }, []);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;

    async function startPlaybackMonitoring() {
      try {
        const stopListening = await listen<PlaybackSnapshot | null>("smtc-playback", (event) => {
          setSmtcSnapshot(event.payload);
          setSmtcReceivedAt(Date.now());
          setSmtcMessage(event.payload ? null : "Aucune session Spotify n'est actuellement exposée par Windows.");
        });
        if (cancelled) {
          stopListening();
          return;
        }
        unlisten = stopListening;
        await invoke("start_smtc_monitor");
      } catch (error) {
        if (!cancelled) setSmtcMessage("Monitoring Windows indisponible : " + String(error));
      }
    }

    void startPlaybackMonitoring();
    return () => {
      cancelled = true;
      unlisten?.();
      void invoke("stop_smtc_monitor").catch((error) => console.error("Could not stop Windows media monitoring:", error));
    };
  }, []);

  const currentPositionMs = smtcSnapshot
    ? Math.min(
        smtcSnapshot.durationMs > 0 ? smtcSnapshot.durationMs : Number.MAX_SAFE_INTEGER,
        smtcSnapshot.positionMs + (smtcSnapshot.isPlaying && smtcReceivedAt !== null ? Math.max(0, clockNow - smtcReceivedAt) : 0)
      )
    : 0;
  const progressPercent = smtcSnapshot && smtcSnapshot.durationMs > 0
    ? Math.min(100, (currentPositionMs / smtcSnapshot.durationMs) * 100)
    : 0;
  const spotifyConnected = runtimeInfo?.backend.spotifyAuth === "ready";

  return (
    <main className={"window-shell glass-background window-mode-" + windowMode + (snapHint ? " is-snap-target" : "")}>
      <div className="normal-interface">
      <header
        className="titlebar"
        onMouseDown={(event) => {
          if (event.button !== 0) return;
          const target = event.target as HTMLElement;
          if (target.closest("button, a, input, [role='button']")) return;
          event.preventDefault();
          void invoke("start_custom_window_drag").catch((error) => {
            console.error("Could not start custom window dragging:", error);
          });
        }}
      >
        <div className="brand">
          <span className="brand-mark">♫</span>
          <span className="brand-name">Spotify Desktop Widget</span>
        </div>
        <div className="header-actions">
          <div className={"connection-state " + (spotifyConnected ? "is-connected" : "")}>
            <span className="connection-dot" />
            {spotifyConnected ? "Connecté" : "Déconnecté"}
          </div>
          {spotifyConnected
            ? <button className="header-button" onClick={() => void disconnectSpotify()}>Déconnecter</button>
            : <button className="header-button connect-button" onClick={() => void connectSpotify()} disabled={authBusy}>{authBusy ? "Ouverture…" : "Connecter Spotify"}</button>}
          <div className="window-controls">
            <button className="window-control" aria-label="Minimiser" onClick={() => void invoke("minimize_window")}>−</button>
            <button className="window-control close" aria-label="Masquer dans la zone de notification" onClick={() => void invoke("hide_window")}>×</button>
          </div>
        </div>
      </header>

      {(authMessage || runtimeError) && (
        <div className={"app-notice " + (runtimeError ? "notice-error" : "")} role="status">{runtimeError || authMessage}</div>
      )}

      <section className="desktop-layout">
        <div className="player-column">
          <PlayerPanel
            snapshot={smtcSnapshot}
            currentPositionMs={currentPositionMs}
            progressPercent={progressPercent}
            connected={spotifyConnected}
            busy={playerBusy}
            feedback={playerMessage}
            sessionMessage={smtcMessage}
            onCommand={(command) => void sendPlaybackCommand(command)}
            onOpenLibrary={() => setLibraryOpen(true)}
          />
          {spotifyConnected && (
            <>
              <button className={"drawer-backdrop " + (libraryOpen ? "is-open" : "")} aria-label="Fermer la bibliothèque" tabIndex={libraryOpen ? 0 : -1} onClick={() => setLibraryOpen(false)} />
              <aside className={"library-drawer " + (libraryOpen ? "is-open" : "")} aria-hidden={!libraryOpen} aria-label="Bibliothèque Spotify">
                <div className="drawer-topline">
                  <span className="eyebrow">TA COLLECTION</span>
                  <button className="icon-button drawer-close" onClick={() => setLibraryOpen(false)} aria-label="Fermer la bibliothèque">×</button>
                </div>
                <LibraryPanel onRequestAuthorization={() => void connectSpotify()} />
              </aside>
            </>
          )}
        </div>
        <div className="lyrics-column">
          <LyricsPanel snapshot={smtcSnapshot} />
        </div>
      </section>

      <footer className="app-footer">
        <span>{smtcSnapshot ? "SESSION WINDOWS ACTIVE" : "EN ATTENTE D’UNE SESSION"}</span>
        <span>SPOTIFY DESKTOP WIDGET</span>
      </footer>
      </div>
      {windowMode !== "normal" && windowMode !== "restoring" ? (
        <MiniPlayer
          mode={windowMode}
          snapshot={smtcSnapshot}
          currentPositionMs={currentPositionMs}
          progressPercent={progressPercent}
          connected={spotifyConnected}
          busy={playerBusy}
          onCommand={(command) => void sendPlaybackCommand(command)}
          onMouseEnter={() => { if (windowModeRef.current === "compact") void expandMiniPlayer(); }}
          onMouseLeave={scheduleMiniPlayerCollapse}
        />
      ) : null}
    </main>
  );
}

export default App;
