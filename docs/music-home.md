# Musique maison — Spotify Famille, Alexa, Sonos, Music Assistant

Documentation de la stack « musique multi-utilisateurs » : problème, architecture
retenue, comportement, limites et procédures. Mise en place le **2026-09-26**.
**Music Assistant est redéployé en natif sur hyper le 2026-10-03** (lot C du
dossier HA) : la VM HAOS qui le portait est arrêtée depuis le 2026-09-30, HA
tourne en natif, et MA est déclaré dans `modules/features/medias/music-assistant.nix`.

## Problème

Famille de 5 (2 adultes + 3 enfants), abonnement **Spotify Family** (jusqu'à 6
comptes), enceintes **Sonos**, assistants **Alexa**.

La skill Spotify d'Alexa ne se lie qu'à **un seul compte Spotify** par compte
Amazon. Conséquences : tout le monde écoute le compte du titulaire, les lectures
se marchent dessus, et les recommandations sont mélangées. Les profils Amazon
enfant (< 13 ans) ne peuvent de toute façon **pas** lier Spotify.

Un premier contournement existait : de petits scripts Home Assistant exposés en
routines Alexa. Cette doc décrit la version fiabilisée + multi-comptes.

## Architecture {#music-assistant}

```
Spotify Family (comptes par personne)
        │  providers OAuth
        ▼
Music Assistant (natif hyper, :8095 ; flux :8097)
   ├── providers Spotify + Spotify Connect (Soloist), Sonos, OpenSubsonic
   │      └── Navidrome (127.0.0.1:4533) — bibliothèque locale, compte dédié
   ├── état SQLite /var/lib/private/music-assistant (backup restic)
   └── UI/API en loopback, exposée par Traefik
        │  players Sonos + plugin Spotify Connect
        ▼
Home Assistant (natif hyper)
   ├── script.musique_personne (routage par area)       ← à reprendre
   ├── Assist (pipeline FR : STT/TTS cloud)             ← à recréer
   ├── alexa_media (HACS) + Nabu Casa (Alexa smart home) ← à recréer
   └── Sonos (intégration native) / cast / dlna
```

- **Music Assistant** est un service **natif** de hyper
  (`modules/features/medias/music-assistant.nix`, `services.music-assistant`) :
  la VM HAOS n'est plus dans la boucle. Providers déclarés en nix : `sonos`,
  `opensubsonic`, `spotify`, `spotify_connect`.
- **Route Traefik** `music-assistant.hyper.logikdev.fr` **sans Authelia** (auth
  propre de MA, comme HA/Jellyfin/Navidrome) ; le backend est en loopback
  (`127.0.0.1:8095`).
- **Réseau (VLAN IoT)** : les Sonos vivent sur `br-iot` et tirent eux-mêmes les
  URL de flux **depuis** MA. Le pare-feu ouvre donc, **uniquement sur `br-iot`** :
  `8095` (médias/pochettes + rappels d'événements UPnP), `8097` (serveur de flux),
  `5353`/`1900` (découverte mDNS/SSDP). Jamais `openFirewall`, qui ouvrirait ces
  ports sur toutes les interfaces.
- **Base URL / Published IP** (UI MA → *Réglages*, *Streams*) : pointer les deux
  sur `192.168.21.241`, l'adresse de hyper sur `br-iot` — **pas** l'IP LAN
  `192.168.10.100`. Raison : **SEC-14** filtre IoT → LAN, donc un flux annoncé en
  LAN serait injoignable pour les Sonos.
- **Navidrome** : MA s'y connecte en loopback (`http://127.0.0.1:4533`, provider
  **OpenSubsonic**) avec un **compte Navidrome dédié** (pas l'admin) ; son mot de
  passe est rangé dans **Vaultwarden**. Aucun secret dans ce dépôt.
- La **VM Home Assistant** (dossier `libvirt.nix`) est arrêtée et son qcow2 n'est
  qu'un plan de repli ; HA tourne en natif (`docs/home-assistant-nix-plan.md`).
- ⚠️ **Même piège mDNS que HA** : MA choisit son adaptateur de découverte d'après
  la route par défaut, donc il se lie à `management` (le LAN) et n'entend pas les
  Sonos. Le bind se règle dans l'UI, pas en nix.

## Comptes et profils

| Personne | Compte Spotify (provider MA) | User MA | Playlist MA (Liked Songs) |
|---|---|---|---|
| Cédric | `spotify--BS4tzzio` (« Spotify Cédric ») | `cedric` | `library://playlist/7` |
| Charlotte | `spotify--3moX93oJ` (« Spotify Charlotte ») | `charlotte` | `library://playlist/58` |
| Lou | `spotify--jq8Ln9Rg` (« Spotify Lou ») | `lou` | `library://playlist/55` |
| — (admin) | — | `logikdev` (admin) | — |

> **Léa n'a pas encore de profil** (à ajouter : compte Spotify Family + provider
> MA + user MA + entrée script + wrapper + exposition Alexa).

À ces profils MA s'ajoute le **compte Navidrome dédié** du provider OpenSubsonic
de MA : distinct de l'admin Navidrome (`logikdev`), il ne sert qu'à la lecture de
la bibliothèque locale en loopback. Son mot de passe est dans **Vaultwarden**.

Les « Liked Songs » sont propres à chaque compte et **non adressables par un
autre compte** : d'où l'importance de router par provider/utilisateur MA.

## Players disponibles

MA expose les Sonos suivants (les autres pièces n'ont qu'un Echo, non ciblable
par MA) :

| Pièce | Player MA | ID Sonos |
|---|---|---|
| Salon | `media_player.playbar` | `RINCON_000E58B01D1D01400` |
| Cuisine | `media_player.cuisine_2` | `RINCON_000E587F617201400` |
| Chambre des enfants | `media_player.unnamed_room` | `RINCON_000E587FC0B801400` |

Sonos « Chambre principale » : **hors service** (`unavailable`).

## Phase A — routage multi-utilisateurs

### Areas

Les **areas** HA sont la clé du routage : quand un Echo est sollicité, on joue sur
le player MA de **la même area**.

| Area | Devices (Echo et/ou player) |
|---|---|
| Salon | `playbar` (MA), `salon` / `salon_3` (Sonos), `vision`, `stick_salon` |
| Cuisine | `cuisine_2` (MA), `cuisine` / `cuisine_4` (Sonos) |
| Chambre des enfants | `unnamed_room` (MA), `unnamed_room_unnamed_room` (Sonos), `les_supers_coquins`, `chambre_des_enfants` |
| Chambre de Lou | `loupiotte` (Echo) — **pas de player MA** |
| Salle de bains | `echo_salle_de_bain` — **pas de player MA** |
| Notre Chambre | `chambre_principale` (Echo), `notre_chambre*` (Sonos offline) |

### Script

`script.musique_personne` — **dans l'ancienne VM HAOS, il n'existe plus sur HA
natif** ; le YAML est archivé dans `docs/legacy-haos/scripts.yaml` (à reprendre,
cf. § Suivi) :

1. `alexa_media.update_last_called` + lecture de l'attribut `last_called` pour
   identifier l'Echo qui a été sollicité (sauf si `lecteur` est fourni).
2. `area_id(echo)` → recherche du `media_player` de l'intégration
   `music_assistant` présent dans la même area (`integration_entities` ∩
   `area_entities`), en excluant les `unavailable`.
3. Si une cible existe → `music_assistant.play_media` avec `username` = personne
   (donc **le bon compte Spotify**) et la playlist du profil.
4. Sinon → **annonce TTS** sur l'Echo : « Désolé, il n'y a pas d'enceinte dans
   cette pièce. »

Wrappers `script.musique_cedric` / `musique_charlotte` / `musique_lou` → exposés à
**Alexa** via Nabu Casa (dans la VM). Sur HA natif, cette chaîne est **à
recréer** : scripts + `alexa_media_player` + Nabu Casa (cf. § Suivi).

## Phase B — Spotify Connect via Music Assistant

Plugin **Spotify Connect** de MA (moteur **Soloist**, officiel) :

- Cibles publiées = les 3 Sonos (Salon, Cuisine, Chambre des enfants), noms
  « player only ».
- Chaque membre, depuis **son** app Spotify (son compte) → sélecteur d'appareil →
  choisit la pièce. Le son sort dessus depuis son propre compte.
- Nécessite une **clé API Soloist** (créée sur
  `https://developer.spotify.com/dashboard/soloist` avec un compte Premium ;
  stockée chiffrée par MA). L'instance native est neuve : la clé est à ressaisir
  dans l'UI (elle n'a pas suivi la VM).

> ⚠️ **Réseau** : Spotify Connect se découvre en **mDNS (5353)**, qui ne traverse
> pas les VLAN. MA doit lier sa découverte au VLAN IoT pour voir les Sonos ; les
> mobiles doivent donc être sur le **même VLAN** (`vlan21` / `br-iot`) pour voir
> les cibles Spotify Connect, ou prévoir un **reflector mDNS (Avahi)**. Sinon les
> cibles n'apparaissent pas.

## Phase C — Assist (voix) en français

> **État natif** : le pipeline ci-dessous vivait dans la VM HAOS. La décision
> « repartir de zéro » (2026-09-29) ne l'a pas repris — il est donc à recréer sur
> HA natif (cf. § Suivi). Le comportement décrit reste la référence à reconstruire.

Pipeline Assist **« Assist FR »** créé et défini **par défaut** :

- STT/TTS = **Home Assistant Cloud** en **`fr-FR`** (le cloud n'accepte pas le
  code `fr` nu).
- Agent de conversation = `conversation.home_assistant` (intent local, **pas de
  LLM** — suffisant pour l'intent média « Search and Play » + MA).
- Players MA exposés à Assist.

**Important — exposition à Assist** : n'exposer à l'assistant `conversation` que
les players **Music Assistant** (`playbar`, `cuisine_2`, `unnamed_room`). Si
plusieurs `media_player` (Sonos natifs, cast, jellyfin…) sont exposés dans la même
area, le ciblage par pièce échoue (`no_valid_targets`, ambiguïté). Les autres
players restent visibles d'Alexa/HA mais sont retirés d'Assist.

Formulations qui marchent (testées) :

- par **pièce** : « joue Stromae dans la cuisine », « mets l'album Random Access
  Memories dans le salon », « mets liked songs lou maunier dans la chambre des
  enfants » ;
- par **player** : « … sur le playbar ».
- Les requêtes vagues (« joue de la musique ») échouent (`no_valid_targets`) : il
  faut nommer un titre/album/playlist **existant** dans la bibliothèque.
- Certains artistes à forte discographie peuvent échouer (`failed_to_handle`) :
  cibler un album/titre plutôt que l'artiste.

Front-end possible : **app HA / Assist iOS** (« Assist in app » + raccourci Siri
ou Voice Control), et à terme un **HA Voice PE**.

## Limites connues

- **MA ne peut pas jouer sur les Echo** nativement (Amazon ne l'autorise pas) :
  il faudrait le **player provider Alexa** de MA, un skill custom expérimental
  (Docker + SSL public + compte dev Amazon). Donc les pièces sans Sonos (Lou,
  salle de bains, Notre Chambre) n'ont **pas** de lecture, seulement l'annonce.
- Pas de profil **Léa** (4e compte Spotify Family à créer).
- « Notre Chambre » : Sonos hors service.
- Le routage dépend de `alexa_media.update_last_called` (latence ~1 s).

## Procédures d'exploitation

### Ajouter une personne

1. Créer un **compte Spotify Family** (email distinct, **pas** un compte Spotify
   Kids qui partage les identifiants du titulaire).
2. MA → *Réglages → Providers* → ajouter un provider **Spotify**, se connecter
   avec le nouveau compte (créer un user MA du même nom).
3. Mettre à jour les `profils` de `script.musique_personne` (playlist + user).
4. Ajouter un wrapper `script.musique_<personne>` (alias + appel du script).
5. Exposer le wrapper à Alexa (Nabu Casa) et créer la routine.

### Ajouter une playlist nommée (voix déterministe)

La recherche média intégrée fait du **matching flou** : « joue la playlist Léa »
peut tomber sur une playlist Spotify publique (ex. « charlotte aux fraises »). Pour
un nom personnel, on **mappe la phrase exacte** vers l'URI de la playlist :

- `script.musique_playlist` — mapping `playlists` (clé → `{uri, utilisateur}`),
  résolution de la pièce par **nom** (slot) et repli sur `media_player.playbar` ;
- des **automatisations** à déclencheur `conversation` (phrases
  « joue/mets [la] playlist <Nom> [dans <pièce>] », « joue/mets <Nom> ») ;
- des **wrappers** `script.musique_playlist_<clé>` exposés à **Alexa** (routines).

Table actuelle :

| Clé / phrase | Playlist (URI) | Compte (`username`) |
|---|---|---|
| `lea` / Léa | `library://playlist/62` | charlotte |
| `lou` / Lou | `library://playlist/57` (« M'y Lou ») | cedric |
| `charlotte` / Charlotte | `library://playlist/58` | charlotte |
| `cedric` / Cédric | `library://playlist/7` | cedric |
| `miraculous` / Miraculous | `library://playlist/59` | lou |

Pour en ajouter une : entrée dans `playlists` du script, automation
`conversation` sur le même modèle, wrapper + exposition Alexa.

### Ajouter une pièce

1. Affecter l'**area** à l'Echo et au player MA correspondants.
2. Vérifier que le player MA est **exposé à HA** et disponible.
3. (Option) Publier le player dans le plugin Spotify Connect.

### Dépannage — « il joue n'importe quoi » (recherche Spotify HS)

Symptôme : « joue Stromae … » lance une **radio TuneIn** (« Xtrema ») au lieu de
l'artiste. Cause : la **recherche catalogue du provider Spotify de MA est
bloquée** ; elle ne renvoie que la bibliothèque, l'intent média tombe alors sur le
premier résultat radio.

Vérifier (token HA, HA natif) :

```bash
curl -s -H "Authorization: Bearer $HA_TOKEN" -H "Content-Type: application/json" \
  -X POST -d '{"config_entry_id":"<MA_entry_id>","name":"stromae"}' \
  "https://ha.hyper.logikdev.fr/api/services/music_assistant/search?return_response" \
  | jq '.service_response | {artists:(.artists|length),albums:(.albums|length),tracks:(.tracks|length),radio:(.radio|length)}'
```

Si `artists/albums/tracks = 0` mais `radio > 0` → provider bloqué.

Corriger : **recharger le(s) provider(s) Spotify** (MA → *Réglages → Providers* →
reload, ou API `config/providers/reload`). Après reload, la recherche remonte
(`artists=5 albums=5 tracks=5`).

### Vérifier le routage

```bash
# Depuis n'importe où avec le token HA (HA natif) :
curl -s -H "Authorization: Bearer $HA_TOKEN" \
  https://ha.hyper.logikdev.fr/api/states/media_player.playbar | jq '{state,media_title}'
```

## Sécurité / secrets

- **Aucun secret dans ce dépôt.** La clé API Soloist est stockée chiffrée par MA ;
  le mot de passe du **compte Navidrome dédié** est dans **Vaultwarden**.
- Les tokens HA (long-lived) et MA (API) sont révocables :
  - HA : *Profil → Sécurité → Tokens*.
  - MA : *Réglages → Jetons d'API*.
- Home Assistant **et Music Assistant** ne sont **pas** derrière Authelia (cf.
  audit SEC-2) ; en tenir compte pour l'exposition. MA a sa propre auth ; seuls
  ses ports de service (8095/8097 + découverte) sont ouverts, et seulement sur
  `br-iot`.

## Suivi — reste à faire

État au **2026-10-03**. Détail par bloc.

### Fait — redéploiement natif (2026-10-03)

- [x] **Music Assistant natif** sur hyper (`medias/music-assistant.nix`) :
      providers `sonos`, `opensubsonic`, `spotify`, `spotify_connect` ; route
      Traefik sans Authelia ; `notify` ; backup restic de l'état SQLite.
- [x] **Ports `br-iot`** pour les Sonos : TCP 8095/8097, UDP 5353/1900.
- [x] **Navidrome** en provider OpenSubsonic loopback (`127.0.0.1:4533`), compte
      dédié, mot de passe dans Vaultwarden.
- [x] **Base URL / Published IP** réglées sur `192.168.21.241` (SEC-14).

### Fait — dans la VM HAOS (référence, à reconstruire)

Ces fonctions tournaient dans la VM, arrêtée le 2026-09-30. La décision « repartir
de zéro » n'a rien repris : le YAML est archivé dans `docs/legacy-haos/`.

- [x] Areas assignées (Salon, Cuisine, Chambre des enfants, Chambre de Lou,
      Salle de bains, Notre Chambre) ; `script.musique_personne` route par area
      (+ TTS de repli). Testé.
- [x] Pipeline **Assist FR** par défaut (STT/TTS cloud `fr-FR`), players non-MA
      retirés d'Assist. Testé.
- [x] Plugin MA **Spotify Connect** (Soloist) → 3 Sonos publiés.
- [x] Dépannage « recherche Spotify bloquée » (reload provider) documenté.
- [x] Playlists nommées : `script.musique_playlist` + déclencheurs de phrase
      (lea, lou, charlotte, cedric, miraculous) + wrappers Alexa exposés. Testé.

### À faire — lot C (côté HA natif)

- [ ] **Recréer l'entrée d'intégration `music_assistant`** (elle venait du
      Supervisor et pointait l'add-on ; la cible est `http://127.0.0.1:8095`).
- [ ] **Reprendre les scripts/automatisations musique** : `script.musique_personne`,
      `script.musique_playlist` + wrappers et automatisations `conversation`
      (sources dans `docs/legacy-haos/scripts.yaml` et `automations.yaml`).
- [ ] **Alexa** : `alexa_media_player` en `customComponents` + Nabu Casa sur HA
      natif — sans ça, les wrappers exposés ne répondent plus.
- [ ] **Providers MA** : ré-authentifier les comptes Spotify (OAuth), ressaisir la
      clé Soloist, puis vérifier la découverte Sonos et le bind mDNS dans l'UI.

### À faire — côté utilisateur (hors API)

- [ ] **Révoquer/régénérer les tokens HA et MA** exposés en session.
- [ ] **iPhone** : créer le raccourci « Assist in app » (pipeline *Assist FR*)
      et **désactiver « On-device STT »** (sinon dictée Apple au lieu du cloud FR).
- [ ] **Alexa** : créer une routine par playlist → `script.musique_playlist_<clé>`.
- [ ] **Vérifier Spotify Connect** dans l'app Spotify (cibles Salon/Cuisine/
      Chambre des enfants visibles) → dépend du **mDNS/VLAN** (cf. § Phase B).
- [ ] **Confirmer les associations** des playlists nommées (surtout Lou =
      « M'y Lou », Charlotte = « Liked Songs Boulet », Cédric = Liked) et
      indiquer les **noms supplémentaires** à brancher.

### À faire — implémentation (peut être assistée via API)

- [ ] **Léa** : créer le profil complet (compte Spotify Family + provider MA +
      user MA + entrée `profils`/`playlists` + wrapper + exposition Alexa).
- [ ] **Phase D** : 1× **HA Voice PE** en pièce de vie, puis extension (Chambre de
      Lou, chambre des enfants) — voix locale mains-libres.
- [ ] **Option E (labo)** : player provider Alexa de MA pour cibler les Echo
      (pièces sans Sonos : Lou, salle de bains, Notre Chambre).
- [ ] **Playlists nommées** : ajouter les autres noms demandés au même modèle.
- [ ] **Assist sans pièce** : le défaut est `media_player.playbar` (Salon) —
      éventuellement rendre la cible dépendante de la pièce de l'appareil Assist.
- [ ] Surveiller le **provider Spotify MA** (search bloquée de nouveau ?) → reload.

### Doc / repo

- [x] Docs mises à jour et commitées le **2026-10-03** : `docs/music-home.md`,
      `docs/audit-2026-09.md`, `AGENTS.md`, `docs/services.md`,
      `docs/security.md`, `docs/networking.md`, `docs/backups.md`,
      `docs/restore-drill.md`, `docs/home-assistant-nix-plan.md` et
      `docs/music-library-plan.md`.
