import { useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";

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

function formatStatus(status: IntegrationStatus): string {
  switch (status) {
    case "ready":
      return "Prêt";
    case "not_configured":
      return "Non configuré";
    case "unavailable":
      return "Indisponible";
    case "not_implemented":
      return "À implémenter";
  }
}

function App() {
  const [runtimeInfo, setRuntimeInfo] = useState<RuntimeInfo | null>(null);
  const [runtimeError, setRuntimeError] = useState<string | null>(null);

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
        <div className="eyebrow">JALON 2 · STOCKAGE SÉCURISÉ</div>
        <h1>Ton espace musical.</h1>
        <p className="subtitle">
          Le backend prépare le stockage des identifiants Spotify dans le gestionnaire
          d’identifiants Windows. Les secrets restent exclusivement côté Rust.
        </p>

        <div className="panel-preview">
          <article className="preview-card player-card">
            <div className="card-label">LECTEUR</div>
            <div className="disc-placeholder">♫</div>
            <strong>Spotify</strong>
            <span>Connexion à venir</span>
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
          <button className="secondary-button" onClick={inspectRuntime}>
            Vérifier le backend
          </button>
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
        <span>NON CONNECTÉ</span>
        <span>Stockage sécurisé Windows</span>
      </footer>
    </main>
  );
}

export default App;
