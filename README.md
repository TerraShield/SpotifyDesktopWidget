# SpotifyDesktopWidget

Application Windows de bureau, autonome de Seelen UI, destinée à afficher et contrôler Spotify depuis un widget toujours accessible.

## Objectifs

- Connexion au compte Spotify via OAuth (sans stocker le mot de passe).
- Affichage de la bibliothèque : playlists, albums et titres enregistrés.
- Affichage du morceau en cours et commandes de lecture.
- Recherche automatique de paroles à partir du titre et de l'artiste.
- Affichage des paroles avec attribution et lien vers leur source, dans le respect des licences et conditions des fournisseurs.
- Fenêtre compacte, déplaçable et personnalisable.

## Architecture envisagée

- **Hôte Windows :** C# / .NET (WPF au démarrage).
- **Interface :** HTML / CSS / JavaScript intégrable ensuite avec WebView2 si cela apporte un réel bénéfice.
- **Spotify :** Web API officielle et OAuth Authorization Code avec PKCE.
- **Paroles :** fournisseur(s) tiers à sélectionner après vérification de leurs API, licences et conditions d'utilisation.

La lecture et le contrôle Spotify dépendront des capacités actuellement autorisées par Spotify et, pour certaines fonctions, d'un abonnement Premium.

## État du projet

Le dépôt contient le squelette initial de l'application. Les prochaines étapes sont :
1. Créer et lancer la fenêtre Windows minimale.
2. Concevoir l'interface du widget.
3. Mettre en place l'authentification Spotify (PKCE).
4. Lire les playlists et l'état de lecture.
5. Ajouter la recherche de paroles via une source compatible.

## Prérequis de développement

- Windows 10/11
- .NET 8 SDK ou version ultérieure compatible
- Visual Studio 2022 ou Visual Studio Code (facultatif, mais pratique)

## Lancement

Depuis le dossier du projet :

```powershell
dotnet restore .\src\SpotifyDesktopWidget\SpotifyDesktopWidget.csproj
dotnet run --project .\src\SpotifyDesktopWidget\SpotifyDesktopWidget.csproj
```

Aucun identifiant Spotify ni secret ne doit être ajouté au dépôt. Les secrets et jetons d'accès devront rester dans le stockage local sécurisé de Windows.
