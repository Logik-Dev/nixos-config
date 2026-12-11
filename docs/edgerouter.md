# EdgeRouter X — accès, Tailscale et dépannage

Le routeur EdgeOS est **hors Nix** : il n'est ni dans le flake ni dans les
backups restic. Cette page fige l'état, les accès et les procédures apprises en
décembre 2026, pour que le prochain dépannage ne reparte pas de zéro.

Matériel : **EdgeRouter X (ER-e50)**, EdgeOS `3.0.1.5862409.250924.1407`.

## Topologie et accès {#acces}

Le même routeur porte deux LAN :

| Réseau | Usage | Adresse du routeur | DHCP / DNS |
|---|---|---|---|
| `192.168.10.0/24` | infra (hyper `192.168.10.100`, AdGuard) | `192.168.10.1` | DNS `192.168.10.100`, `1.1.1.1` |
| `192.168.20.0/24` | clients (m4 `192.168.20.8`) | `192.168.20.1` | DNS `192.168.10.100`, `1.1.1.1` |
| `192.168.21.0/24` | IoT (via hyper/`br-iot`) | — | — |

`192.168.10.1` et `192.168.20.1` sont **le même équipement** (même MAC
`e4:38:83:d1:b0:5b`, mêmes clés SSH, même page EdgeOS). Depuis m4 (LAN `.20`),
utiliser `https://192.168.20.1` ; depuis hyper/serveurs, `https://192.168.10.1`.

Accès Tailscale du routeur : **`100.95.230.79`** (nœud `router`). Le SSH 22 est
ouvert depuis le tailnet ; le HTTPS 443 est **bloqué par les ACL Tailscale**
depuis hyper et m4 (le WebUI répond pourtant en local sur cette IP). Pour le
WebUI distant, deux options :

1. passer par le subnet route de hyper : `https://192.168.10.1` (recommandé,
   aucune ACL à toucher) ;
2. ajouter une règle ACL `router:443` dans la console Tailscale, si l'on veut
   joindre directement `https://100.95.230.79`.

Le routeur n'est **pas** un subnet router : hyper annonce déjà `192.168.10.0/24`
et `192.168.21.0/24` ; le routeur reste un nœud feuille.

## Ajouter une clé SSH sans mot de passe {#ssh}

Si le mot de passe EdgeOS est perdu mais que le WebUI est accessible :

1. **Users → Add User** : créer un admin temporaire (`m4admin`, mot de passe
   fort, rôle Admin), se connecter en SSH avec ce compte.
2. Ajouter la clé publique de m4 (`~/.ssh/id_ed25519.pub`, `logikdev@m4`, cf.
   `modules/features/system/constants.nix`) à l'utilisateur principal :
   ```sh
   configure
   set system login user logikdev authentication public-keys m4 type ssh-ed25519
   set system login user logikdev authentication public-keys m4 key '<blob base64>'
   commit comment "Add m4 SSH key"
   save
   exit
   ```
3. Vérifier `ssh -i ~/.ssh/id_ed25519 logikdev@192.168.20.1`, puis supprimer
   l'admin temporaire depuis la session avec la clé.

Le Config Tree (onglet séparé, pas dans « System ») permet aussi d'ajouter
`system > login > user > … > authentication > public-keys`, mais l'onglet
**Users** est plus simple. Ne pas compter sur le bouton CLI du WebUI : il
redemande le mot de passe.

## Tailscale {#tailscale}

Installation via le fork **`Dude4Linux/tailscale-edgeos` branche `EdgeOS_3xx`**
(le guide upstream ne gère pas l'espace flash de l'ER-X). Scripts persistants :

- `/config/scripts/firstboot.d/tailscale.sh` : certificats, dépôt apt, mount
  `/var/lib/tailscale`, overrides systemd (`After=vyatta-router.service`),
  régénération du script de post-config ;
- `/config/scripts/post-config.d/tailscale.sh` : nettoie les anciens `.deb` et
  le cache apt, **supprime l'image de secours EdgeOS** pour libérer la flash,
  puis installe Tailscale.

Le state est un bind mount :

```text
/config/tailscale/state  →  /var/lib/tailscale
```

Il survit donc aux reboots et aux upgrades (le reste de `/var` peut être
recréé). Vérifier avec `findmnt -T /var/lib/tailscale` et `ls -li` des deux
fichiers `tailscaled.state`.

Pièges :

- **Ne jamais faire `apt-get upgrade`** sur EdgeOS. Mettre à jour avec
  `apt-get update && apt-get install tailscale` (ou une version précise).
- Tailscale **1.96.2 crash en SIGSEGV sur MIPS/ER-X** ; utiliser ≥ 1.96.4
  (1.106.4 en production en décembre 2026).
- `tailscale set --accept-dns=false` : EdgeOS doit garder la main sur
  `/etc/resolv.conf`. Le warning « Some peers are advertising routes but
  `--accept-routes` is false » est **normal** : le routeur ne doit pas accepter
  les routes.
- **Expiration de clé** : la désactiver pour `router` dans Machines → router →
  Disable key expiry. Si le nœud est déjà expiré :
  ```sh
  # console Tailscale → Settings → Keys → générer une clé non éphémère
  sudo tailscale up --authkey tskey-auth-...
  ```
  Le nœud conserve normalement `100.95.230.79`.

## DNS et AdGuard {#dns}

Les clients du LAN `.20` reçoivent `192.168.10.100` (AdGuard sur hyper) et
`1.1.1.1` en secours. AdGuard a dû passer de Quad9 à **Cloudflare DoH** : sur ce
réseau, le port 53 en clair vers Quad9 (`9.9.9.9`/`149.112.112.112`) est bloqué
et le DoT Quad9:853 échoue à la poignée de main (`EOF`). `https://cloudflare-dns.com/dns-query`
(port 443) est joignable et testé depuis hyper et m4.

Correctif dans `modules/features/networking/adguard.nix` :

- `upstream_dns = [ "https://cloudflare-dns.com/dns-query" ]` ;
- `bootstrap_dns = [ "1.1.1.1" "8.8.8.8" ]` ;
- fallback de hyper `networking.nameservers = [ "127.0.0.1" "1.1.1.1" ]`.

Vérifier après déploiement :

```sh
dig +short @192.168.10.100 example.com
```

Le routeur lui-même résout via `192.168.10.100` puis `1.1.1.1` (EdgeOS
`system name-server`).

## TV TCL — DNS forcé vers AdGuard {#tv-dns}

La TV est le mapping statique IoT `TV` → `192.168.21.187` (MAC
`90:7a:be:e1:4a:75`) sur `switch0.21`.

- **Port 53** : le NAT EdgeOS `service nat rule 1` redirige tout le port 53 de
  `.187` vers `192.168.10.100` (AdGuard). Vérifier avec `show nat rules` et
  `iptables -t nat -L VYATTA_DNAT -v -n`.
- **DoT/DoH** : `/config/scripts/post-config.d/tv-dns.sh` insère dans la chaîne
  `IOT_IN` les drops 853 tcp/udp et 443 tcp/udp vers les IP DoH publiques
  (Cloudflare, Google, Quad9, OpenDNS, AdGuard DNS). Le script est idempotent
  et rejoué au boot.
- **Pourquoi pas dans la config EdgeOS** : EdgeOS 3.0.1 refuse la création d'un
  groupe firewall à chaud (`Updating non-existent group`) et refuse de
  reconstruire `IOT_IN` attaché à `switch0.21` (`Cannot delete rule set ...
  still in use`). D'où le script iptables direct. **Relancer le script après
  toute modification du firewall EdgeOS** (le ruleset est reconstruit).
- **Limite** : un DoH vers un résolveur non listé reste possible ; activer la
  liste AdGuard « DoH » pour bloquer les domaines connus. Le port 53 et DoT
  sont, eux, fermés.
- **Vérifier** : AdGuard → journal de requêtes depuis `.187` ; `iptables -S
  IOT_IN` / `show firewall`.

## Supervision {#supervision}

Les ACL Tailscale bloquant hyper → router, un probe blackbox ne peut pas
mesurer le nœud. `monitoring/router-tailscale.nix` lance donc
`router-tailscale-monitor.timer` (5 min) sur hyper : il lit
`tailscale status --json` et écrit dans le textfile collector :

| Métrique | Sens |
|---|---|
| `router_tailscale_online{host="router"}` | 1 si le pair `router` est online |
| `router_tailscale_monitor_timestamp_seconds` | fraîcheur du relevé |

Alertes : `RouterTailscaleOffline` (jauge à 0 depuis 15 min) et
`RouterTailscaleMonitorMissing` (moniteur arrêté/figé). Le clic ntfy pointe vers
la page lab-doc de l'alerte ; ce document est le runbook.

## Dépannage {#depannage}

1. **WebUI local** : `https://192.168.20.1` (clients) ou `https://192.168.10.1`
   (infra). Si le mot de passe est perdu, cf. [SSH](#ssh).
2. **SSH local** : `ssh logikdev@192.168.20.1` (clé m4). Le SSH via
   `100.95.230.79` fonctionne aussi depuis m4 (ACL `router:22`).
3. **État Tailscale** :
   ```sh
   tailscale version
   systemctl status tailscaled --no-pager
   tailscale status
   findmnt -T /var/lib/tailscale
   df -h /
   ```
4. **Paquet absent / espace plein** : relancer les scripts du fork
   (`firstboot.d` puis `post-config.d`). Le script supprime l'image de secours :
   garder une sauvegarde de `/config/config.boot` avant.
5. **Nœud expiré** : générer une clé d'auth, `tailscale up --authkey …`, puis
   désactiver l'expiration dans la console.
6. **WebUI via `100.95.230.79` timeout** : c'est l'ACL, pas EdgeOS. Utiliser
   `https://192.168.10.1` via hyper, ou ajouter `router:443` aux ACL.
7. **DNS `.20` cassé** : vérifier AdGuard bootstrap (Quad9:53 bloqué) et
   `dig @192.168.10.100` ; cf. [DNS](#dns).

Voir aussi : [architecture réseau](networking.md#edgerouter),
[supervision](monitoring.md#routeur-tailscale), [ACL Tailscale](tailscale-acl.md).
