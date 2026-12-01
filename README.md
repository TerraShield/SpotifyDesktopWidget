# SpotifyDesktopWidget

Widget Windows 11 composé de deux panneaux adaptatifs : télécommande Spotify Connect et paroles avec romanisation.

Le dépôt conserve l'ancien prototype WPF sur `main`. Le développement Tauri/Rust se fait sur la branche `feature/tauri-foundation`.

## Stack

- Tauri 2 + Rust stable (backend natif)
- React + TypeScript strict + Vite
- SQLite prévu pour le cache local
- Vitest et tests Rust
- Installateur Windows NSIS

## État actuel

Le jalon 1 pose le socle Tauri et une première fenêtre sans bordure. Le menu de zone de notification permet d'afficher, masquer ou quitter l'application. La fermeture de la fenêtre masque l'application dans le tray.

**Non implémenté à ce stade :** intégration Spotify, OAuth, persistance de la position, lancement automatique Windows et hébergement dans la couche du bureau.

Le comportement demandé avec `Win + D` est un point de validation natif séparé. Le statut affiché par le prototype reste volontairement `not-integrated` tant qu'un test sur Windows 11 n'a pas validé la technique avec Explorer.

## Prérequis Windows 11

1. Installer Node.js LTS et npm.
2. Installer Rust via rustup et choisir la toolchain `stable-x86_64-pc-windows-msvc`.
3. Installer Visual Studio 2022 Build Tools avec la charge de travail **Développement Desktop en C++**.
4. Vérifier la présence de Microsoft Edge WebView2 Runtime (normalement présent sur Windows 11).

Documentation officielle : https://v2.tauri.app/start/prerequisites/

Vérifier les installations dans PowerShell :

```powershell
node --version
npm --version
rustc --version
cargo --version
```

## Lancement en développement

Depuis la racine du dépôt :

```powershell
npm install
npm run tauri:dev
```

Compilation du frontend et tests :

```powershell
npm run build
npm test
```

## Générer l'installeur

Sur Windows 11 :

```powershell
npm run tauri:build
```

L'installeur NSIS sera généré sous `src-tauri/target/release/bundle/nsis/`.

## Configuration Spotify (à venir)

Le fichier `.env.example` documente les variables locales prévues. Aucun Client ID réel, token ou secret ne doit être commité. Le flux OAuth PKCE sera exécuté côté Rust ; aucun client secret ne sera intégré à l'application.

## Sécurité et conformité

- Les secrets et jetons ne doivent jamais être journalisés.
- Les appels Spotify utiliseront uniquement les endpoints documentés et autorisés.
- Les paroles seront obtenues auprès de fournisseurs disposant d'une API et de conditions compatibles.
- L'affichage synchronisé pendant la lecture Spotify reste soumis à une vérification de conformité avec les règles Spotify.

## Arborescence

```text
src/                 React + TypeScript
src-tauri/           Application native Rust/Tauri
src-tauri/capabilities/ Permissions frontend minimales
src-tauri/src/       Commandes et cycle de vie Windows
tests/               Tests unitaires et intégration (à compléter)
src/SpotifyDesktopWidget/ Ancien prototype WPF conservé sur main
```
