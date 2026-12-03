# SpotifyDesktopWidget

Widget Windows 11 composé de deux panneaux adaptatifs : télécommande Spotify Connect et paroles avec romanisation.

Le dépôt conserve l'ancien prototype WPF sur `main`. Le développement Tauri/Rust se fait sur des branches `feature/*`.

## Stack

- Tauri 2 + Rust stable (backend natif)
- React + TypeScript strict + Vite
- SQLite prévu pour le cache local
- Vitest et tests Rust
- Installateur Windows NSIS

## État actuel

Le jalon 1 pose le socle Tauri et une première fenêtre sans bordure. Le menu de zone de notification permet d'afficher, masquer ou quitter l'application. La fermeture de la fenêtre masque l'application dans le tray.

La branche `feature/windows-secure-storage` ajoute l'adaptateur de stockage sécurisé :
- Windows Credential Manager via la crate Rust `keyring` et son backend natif Windows.
- Les jetons OAuth d'accès et de renouvellement sont stockés ensemble dans un seul identifiant.
- Le stockage est exclusivement accessible depuis Rust ; aucune commande Tauri ne renvoie les jetons à React.
- Les copies temporaires de jetons sont effacées au mieux de la mémoire avec `zeroize`.

La branche `feature/spotify-oauth-pkce` ajoute la connexion et le renouvellement des jetons :
- Authorization Code avec PKCE (S256), génération aléatoire du verifier et du state.
- Ouverture du navigateur par défaut, callback HTTP local sur `127.0.0.1:8888`, vérification du state.
- Échange du code auprès de Spotify sans Client Secret.
- Enregistrement des jetons et de l'expiration de l'access token dans Windows Credential Manager.
- Vérification périodique en arrière-plan ; renouvellement 60 secondes avant l'expiration.
- Si Spotify ne renvoie pas de nouveau refresh token, le précédent est conservé.
- Si Spotify répond `invalid_grant`, les jetons sont effacés et l'utilisateur doit se reconnecter.
- L'interface ne reçoit jamais les jetons.

Les refresh tokens Spotify ont une durée de vie limitée (six mois selon la documentation Spotify actuelle). Le renouvellement d'un access token ne prolonge pas cette durée ; une nouvelle autorisation peut donc être nécessaire à terme.

Les appels Spotify Connect, la persistance de la position, le lancement automatique Windows et l'hébergement dans la couche du bureau restent à implémenter.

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
cargo check --manifest-path .\src-tauri\Cargo.toml
cargo test --manifest-path .\src-tauri\Cargo.toml
npm test
```

Après une modification des dépendances Rust, conserver et committer `src-tauri/Cargo.lock` afin de figer les versions résolues.

## Générer l'installeur

Sur Windows 11 :

```powershell
npm run tauri:build
```

L'installeur NSIS sera généré sous `src-tauri/target/release/bundle/nsis/`.

## Configuration Spotify

Le Client ID (identifiant public) est configuré dans `src-tauri/src/backend/spotify.rs`. Aucun Client Secret n'est utilisé ou intégré à l'application. L'URI de redirection enregistrée dans le tableau de bord Spotify doit être exactement :

```text
http://127.0.0.1:8888/callback
```

La connexion demande uniquement les scopes Spotify Connect nécessaires à la lecture et au contrôle. Le callback local écoute sur le port 8888 pendant trois minutes ; si ce port est occupé, ferme l'application qui l'utilise puis relance la connexion.

## Sécurité et conformité

- Les secrets et jetons ne doivent jamais être journalisés.
- Les jetons sont stockés dans Windows Credential Manager ; aucun fallback en clair n'est prévu.
- Les préférences utilisateur non sensibles seront stockées séparément.
- Les appels Spotify utiliseront uniquement les endpoints documentés et autorisés.
- Les paroles seront obtenues auprès de fournisseurs disposant d'une API et de conditions compatibles.
- L'affichage synchronisé pendant la lecture Spotify reste soumis à une vérification de conformité avec les règles Spotify.

## Arborescence

```text
src/                 React + TypeScript
src-tauri/           Application native Rust/Tauri
src-tauri/capabilities/ Permissions frontend minimales
src-tauri/src/       Commandes et cycle de vie Windows
src-tauri/src/backend/ Services Rust (Spotify, paroles, stockage)
tests/               Tests unitaires et intégration (à compléter)
src/SpotifyDesktopWidget/ Ancien prototype WPF conservé sur main
```
