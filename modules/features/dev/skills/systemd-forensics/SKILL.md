---
name: Forensique systemd et réseau
description: Use when a systemd unit misbehaves, a service looks healthy but is not, a boot is degraded, or a VPN/netns listener is unreachable - diagnose before changing config
---

# Forensique systemd et réseau

Le dépôt a une histoire de **pannes silencieuses** : `systemctl --failed` vide,
service « actif » mais inutile, métrique figée. Toujours chercher la preuve
avant de conclure.

## 1. Unité en échec

```bash
systemctl --failed
systemctl is-system-running            # degraded même sans unité en échec
journalctl -b | grep -i 'ordering cycle'
systemctl show -p Result -p ExecMainStatus <unit>
journalctl -u <unit> -b --no-pager | tail -50
```

- `is-system-running` = `degraded` avec `--failed` **vide** → job de démarrage
  supprimé par un cycle d'ordonnancement (vécu sur `wireguard-wg0`).
- `start-limit-hit` : `StartLimitBurst` compte **tous** les démarrages, y
  compris réussis. Un timer 10 min = 6/h ; un burst à 5 refuse le 6ᵉ tick sans
  que l'unité soit malade. Dimensionner au-dessus de (ticks/h + retries).
- `Restart=on-failure` sur un job qui dépend d'un service indisponible pendant
  un switch : fenêtre `StartLimitIntervalSec` large (1 h / 12) plutôt qu'un
  crash-loop.

## 2. Collecteur de métriques

- Le textfile de node_exporter sert un `.prom` **indéfiniment** : un producteur
  planté laisse ses dernières valeurs, donc `absent()` ne détecte rien.
  Tester la **fraîcheur** : `time() - <timestamp écrit à chaque run>`.
- NixOS préfixe le `script` par `set -e` : commencer par **`set +e`** pour un
  collecteur qui doit aller au bout, et éviter `-u` (variable non liée = mort du
  shell).
- Le `path` d'une unité **remplace** le `PATH` (`/run/current-system/sw/bin`
  disparaît) : tout binaire appelé doit y figurer, `bash` compris.
- Un script nu packagé (`writeNuBin`) prend son `PATH` du wrapper
  (`makeWrapperArgs --prefix PATH`), pas du `path` de l'unité.

## 3. Réseau, VPN, netns

```bash
ip netns list
ip netns exec vpn ss -tlnp | grep -E 'wg0|8095|8097'
ip netns exec vpn curl -s https://ifconfig.co/port/<port>
sudo tcpdump -nni management udp port 1637
```

- Un service qui lie une interface au tunnel (qBittorrent) doit redémarrer avec
  `wireguard-wg0` : `partOf` **et** `wantedBy` (les deux).
- `wg show` compte des octets « sent » même si rien ne part ; le seul diagnostic
  fiable du handshake est `tcpdump` sur `management`.
- Le port forward AirVPN exige **public = local = `forwardedPort`**, et la
  vérification se fait **depuis le netns** (`ip netns exec`), pas depuis l'hôte.
- `NetworkNamespacePath` ne bind-monte pas `/etc/netns/<ns>/*` : les services du
  netns ont un `BindReadOnlyPaths` explicite sur `/etc/resolv.conf`.
- DNS du netns : résolveur AirVPN pour le runtime, AdGuard via la veth
  (`10.200.0.1`) pour l'amorçage (`wg set … endpoint` doit résoudre le pool).

## 4. Deux pièges de vérification

- `curl` depuis hyper vers sa propre IP LAN passe par `lo` et ne prouve **rien**
  sur l'ouverture d'un port. Tester depuis une autre machine ou lire
  `iptables -S`.
- Traefik n'écoute que sur `192.168.10.100` : `https://127.0.0.1` renvoie `000`
  sans que rien ne soit cassé.

## 5. Conclure

Toujours produire une **preuve fraîche** (sortie de commande, métrique, ligne de
log) avant de dire « réparé ». Si la preuve manque, dire ce qui manque.
