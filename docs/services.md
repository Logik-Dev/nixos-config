# Stack applicative (hôte hyper)

Inventaire des services applicatifs : URL publique, port interne, authentification
et dépendances. Les ports sont ceux de `config.traefik.services` (backend loopback
par défaut). URL = `https://<nom>.hyper.logikdev.fr`.

## Services exposés (via Traefik) {#services-exposes}

| Service | Port | Catégorie Glance | Authelia | Dépendances / notes |
|---|---|---|---|---|
| `jellyfin` | 8096 | Médias | **non** (clients TV/apps) | GPU (VAAPI) |
| `immich` | 2283 | Médias | **non** (apps natives) | Postgres, Redis, containeur `immich-ml` (GPU) |
| `seerr` | 5055 | Médias | oui | SQLite (`/var/lib/private/jellyseerr`) |
| `radarr` | 7878 | Médias | oui | Postgres (main+logs), `/mnt/ultra` |
| `sonarr` | 8989 | Médias | oui | Postgres (main+logs), `/mnt/ultra` |
| `lidarr` | 8686 | Médias | oui | Postgres (main+logs), `/mnt/ultra` (`RequiresMountsFor`), provider de métadonnées auto-hébergé |
| `slskd` | 5030 | Médias | oui | Soulseek ; AirVPN, **network namespace `vpn`** (joint sur `10.200.0.2:5030`), port forward `54500` ; partage `/mnt/storage/medias/musique` en lecture seule |
| `navidrome` | 4533 | Médias | **non** (clients Subsonic + Music Assistant) | `/var/lib/navidrome` (SQLite), bibliothèque `/mnt/storage/medias/musique` montée en lecture seule dans son sandbox |
| `music-assistant` | 8095 | Médias | **non** (auth propre MA) | **natif** ; providers Sonos/OpenSubsonic (Navidrome loopback)/Spotify/Spotify Connect ; flux `:8097` + découverte (5353/1900) + médias/pochettes `:8095` ouverts **sur `br-iot`** pour les Sonos ; état SQLite `/var/lib/private/music-assistant` (DynamicUser, sauvegardé) |
| `prowlarr` | 9696 | Médias | oui | Postgres (socket Unix), **network namespace `vpn`** (joint sur `10.200.0.2:9696`) ; dataDir défaut `/var/lib/private/prowlarr` (DynamicUser) |
| `qbittorrent` | 8090 | Médias | oui | AirVPN, **network namespace `vpn`** (joint sur `10.200.0.2:8090`), `/mnt/storage/medias` ; catégorie `classique` (RuTracker) purgée par `classique-reaper` |
| `audiobookshelf` | 13378 | Médias | **non** (apps natives) | `/var/lib/audiobookshelf` (DB/meta), bibliothèques `/mnt/storage/medias/{books,audiobooks}` |
| `bindery` | 8787 | Médias | oui | **containeur podman** (`--network=host`, UID 1000:991) ; Prowlarr/qBittorrent ; config `/mnt/ultra/bindery`, **mount unique** `/mnt/storage/medias` (hardlinks downloads→bibliothèques, chemins identiques à l'hôte → pas de remap) |
| `rankoder` | 8765 | Médias | oui | MQTT, GPU, `/mnt/storage/medias/rankoder` |
| `ha` | 8123 | Maison | **non** (auth propre) | **natif** sur l'hôte ; loopback + `br-iot` (1400 UPnP Sonos, 8123 média/TTS) ; recorder sur PostgreSQL |
| `mealie` | 9999 | Maison | oui | Postgres, `/var/lib/private/mealie` |
| `paperless` | 28981 | Maison | oui (SSO `Remote-User`) | Postgres, Gotenberg, Tika, `/mnt/local` |
| `vaultwarden` | 8082 | Maison | **non** (clients Bitwarden) | Postgres |
| `zigbee` | 8788 | Maison | oui | MQTT, dongle `/dev/ttyUSB0` |
| `grafana` | 3002 | Supervision | oui | Prometheus |
| `ntfy` | 2586 | Supervision | **non** (auth ntfy ; public en lecture seule) | Secrets `ntfy-reader-pw` |
| `dns` | 3000 | Réseau & Stockage | oui | AdGuard Home (DNS de l'hôte) |
| `unifi` | 8443 | Réseau & Stockage | oui | HTTPS self-signed, MongoDB-ce |
| `syncthing` | 8384 | Réseau & Stockage | oui | Sync `paperless-consume` (m4↔hyper) |
| `n8n` | 5678 | Automatisation | oui | Postgres (`n8n`, store + données), Ollama |
| `kaneo` | 5173 | Automatisation | **non** (auth propre + API MCP/webhook) | **containeur podman** (`--network=host`, image épinglée) ; Postgres base `kaneo` ; `/var/lib/kaneo` cache reconstruit |

Hors glossaire (non catégorisés) : `auth` (portail Authelia 9091) et `home`
(Glance 3004) — exclus du dashboard.

Hors Traefik : **OpenCode distant** (`opencode-remote.service`, loopback `:4096`
exposé uniquement au tailnet par Tailscale Serve sur
`https://hyper.bream-toad.ts.net`) — voir
[remote-opencode.md](remote-opencode.md).

Stack livres : **Bindery** (containeur podman ; acquisition/renommage via Prowlarr +
qBittorrent existant) dépose ses imports dans
`/mnt/storage/medias/{books,audiobooks}`, servis par **Audiobookshelf** (audiobooks +
podcasts + ebooks). Bindery ne passe pas par le VPN (Prowlarr porte le trafic
indexeurs) ; `BINDERY_DOWNLOAD_ALLOW_LOOPBACK=1` est requis car Prowlarr est sur
loopback. Remplace **Readarr** (projet archivé le 2025-06-27, backend métadonnées mort).

Stack musique : **Lidarr** (mainstream) importe dans
`/mnt/storage/medias/musique/populaire` depuis qBittorrent ; son serveur
de métadonnées est **auto-hébergé** (containeur `lidarr-metadata`, réseau hôte,
`:5001` fermé sur le LAN, dataset ~9 Go sur `/mnt/ultra/lidarr-metadata`,
rafraîchi toutes les 72 h). La bascule de `metadataSource` est de l'état
impératif : unité `lidarr-metadata-switch` (timer, idempotente, surveillée par
notify). Le **classique ne passe pas par Lidarr** — `beet-classique` (beets +
`parentwork`, état `/mnt/ultra/beets-classique`) et `unflac` pour les
`image+.cue` alimentent `musique/classique`. Deux sources : **slskd** (Soulseek,
netns VPN) et **RuTracker** — recherche au navigateur sur m4, puis `musique add`
(magnet du presse-papiers ou `.torrent`, **stdin**) qui dépose le torrent dans
qBittorrent, catégorie `classique` (savepath
`/mnt/storage/medias/downloads/classique`, AutoTMM désactivé). Le pipeline est
**automatique** : `musique-prepare.service` (oneshot, timer 5 min, utilisateur
système `beets`) découpe les `image+.cue` et **copie** les albums torrents
(seed intact, marqueur `/var/lib/musique/prepared/<hash>`), met chaque album
prêt dans `/mnt/storage/medias/downloads/musique-a-importer/` et déplace les
originaux slskd dans `musique-sources/` (purgés à 14 j) ; notification ntfy
topic `musique` **sur changement** seulement. L'import est **full auto** sur
hyper (`musique.autoImport = true`) : match fort → bibliothèque, match faible →
reste en file + « à corriger ». L'import nominal (autotag MusicBrainz +
`parentwork`) reste **interactif depuis m4** : commande `musique`
(`liste|prepare|journal|brut|add|corriger`, sélection fzf, verrou partagé
avec `beet edit`) ; `brut` (`--noautotag`) exige `EDITOR` dans la session
(sinon beets ouvre vi) ; `corriger [<release-mbid|url>]` réaffecte un album
mal apparié (fzf → copie de sécurité → `remove -d` → ré-import `-S` → purge
Navidrome par scan complet) et remplace le runbook manuel M16.
`classique-reaper.service` (timer 10 min, hôte) purge les
seeds classique (`deleteFiles=true`) à ratio ≥ 2.0 ou 30 j, uniquement si
l'album a été préparé (marqueur) et hors cross-seed. Les deux racines sont
servies par **Navidrome**, lui-même raccordé à **Music Assistant** (natif, provider
OpenSubsonic en loopback avec un compte Navidrome dédié) qui alimente les Sonos.
Plan et pièges : [music-library-plan.md](music-library-plan.md) ; stack voix :
[music-home.md](music-home.md).

## Exceptions Authelia

Volontairement sans forwardAuth (clients natifs ne gèrent pas une redirection) :
**Audiobookshelf, Immich, Jellyfin, Kaneo, Music Assistant, Navidrome, Vaultwarden,
Home Assistant, ntfy**. Chacun a sa propre auth (app, API token ou mot de passe). Traefik
`stripAuthHeaders` empêche toute usurpation de `Remote-User`.
Détails : [security.md](security.md).

## Dépendances internes

- **Postgres 16** : authelia, immich, n8n, paperless, mealie, vaultwarden,
  prowlarr/radarr/sonarr/lidarr (bases `-main`/`-logs`, ownership via hook
  `seedbox-db-ownership`). PITR pgBackRest + dump logique.
- **Redis** : cache Immich (`services.redis.servers.immich`).
- **Mosquitto (MQTT)** : zigbee2mqtt, rankoder, Home Assistant (natif) — loopback seul.
- **Tableau de bord HA** : déclaratif en nix (`home/home-assistant-dashboard.nix`,
  6 vues), `ui-lovelace.yaml` en lien vers le store donc **non éditable à l'UI** ;
  le tableau de bord d'onboarding reste disponible à côté.
- **Pronote (HA)** : intégration custom `hass-pronote` 2.7.0 + cartes
  `lovelace-pronote` 2.6.2 packagées en nix
  (`home/home-assistant-pronote.nix`, dépendance `pronotepy` incluse) ; pas de
  HACS, identifiants saisis à l'UI (`.storage`, donc dans les backups).
- **Gotenberg + Tika** : conversion/OCR Paperless (Gotenberg déplacé sur 3001,
  conflit port 3000 avec AdGuard).
- **Ollama** (P4000) : tri de mails n8n ; `ollama` sur m4 = booster batch.

## GPU P4000 (8 Go) partagé

Accélération partagée entre : `immich-ml` (CUDA), `ollama-cuda`, `jellyfin`
(nvidia-vaapi), `rankoder` (hardwareAcceleration). Contraintes :

- un seul modèle Ollama chargé à la fois (`OLLAMA_MAX_LOADED_MODELS=1`,
  `OLLAMA_KEEP_ALIVE=5m`) pour rendre la VRAM à immich-ml ;
- la P4000 est Pascal (sm_61) : Ollama est épinglé sur `cudaCapabilities = ["6.1"]`.

## Contraintes `/mnt/ultra`

- Monté `nofail` ; les jobs/services qui en dépendent utilisent
  `RequiresMountsFor` (sinon écriture silencieuse sur le disque racine).
- Appartient à `logikdev:media` (tmpfiles) ; les services média tournent en
  `group = "media"` (UMask 0002).
- **Paperless est volontairement sur `/mnt/local`** (et non `/mnt/ultra`) :
  systemd-tmpfiles refuse de créer des sous-dossiers via une « unsafe path
  transition » sous un parent non-root.
- Les exclusions de backup (cache/thumbs/transcodes) et le détail 3-2-1 :
  [backups.md](backups.md).
