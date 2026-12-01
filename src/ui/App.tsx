import { useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";

type RuntimeInfo = {
  appVersion: string;
  desktopLayer: string;
};

function App() {
  const [runtimeInfo, setRuntimeInfo] = useState<RuntimeInfo | null>(null);
  const [runtimeError, setRuntimeError] = useState<string | null>(null);

  async function inspectRuntime() {
    try {
      const [appVersion, desktopLayer] = await Promise.all([
        getVersion(),
        invoke<string>("desktop_layer_status")
      ]);
      setRuntimeInfo({ appVersion, desktopLayer });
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
        <div className="eyebrow">JALON 1 · SOCLE WINDOWS</div>
        <h1>Ton espace musical.</h1>
        <p className="subtitle">
          Le lecteur et les paroles prendront place ici. Pour le moment, on valide
          d’abord le comportement natif de la fenêtre.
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
            Vérifier le runtime
          </button>
          {runtimeInfo && (
            <p className="runtime-info">
              Tauri {runtimeInfo.appVersion} · Bureau Windows : {runtimeInfo.desktopLayer}
            </p>
          )}
          {runtimeError && <p className="runtime-error">{runtimeError}</p>}
        </div>
      </section>

      <footer>
        <span>NON CONNECTÉ</span>
        <span>Prototype de fenêtre</span>
      </footer>
    </main>
  );
}

export default App;
