# Architecture de supervision (hôte hyper)

Stack complète : collecte → stockage → visualisation → alerting.

## Vue d'ensemble {#grafana}

```
exporters → Prometheus (9090) → Grafana (3002)
                                ↓
                        Alertmanager (9093) → alertmanager-ntfy (8000, /hook) → ntfy (2586)
```

| Composant | Port | Module |
|---|---|---|
| Prometheus | 9090 | `monitoring/prometheus.nix` |
| Grafana | 3002 | `monitoring/grafana.nix` |
| Alertmanager | 9093 | `monitoring/alertmanager.nix` |
| alertmanager-ntfy | 8000 | `monitoring/alertmanager.nix` (bridge webhook → ntfy, **`POST /hook`**) |
| ntfy | 2586 | `monitoring/notification.nix` |
| Glance (dashboard) | 3004 | `monitoring/glance.nix` |

## Exporters Prometheus

Les ports des exporters nixpkgs sont référencés dynamiquement
(`config.services.prometheus.exporters.*.port`).

| Exporter | Port | Module | Job name |
|---|---|---|---|
| node_exporter | 9100 | `monitoring/node.nix` | `node` |
| postgres_exporter | 9187 | `monitoring/postgres.nix` | `postgres` |
| nvidia-gpu exporter | 9835 | `monitoring/gpu.nix` | `nvidia-gpu` |
| blackbox_exporter | 9115 | `monitoring/blackbox.nix` | `blackbox_http` |
| **traefik** (métriques natives) | 8083 | `networking/traefik/static.nix` | `traefik` |
| **authelia** (métriques natives) | 9959 | `security/authelia.nix` | `authelia` |
| **fail2ban exporter** | 9191 | `security/fail2ban.nix` | `fail2ban` |

Les métriques restic ne sont **pas** produites par un exporter : chaque unité de
backup *pousse* ses métriques dans le textfile de node_exporter
(`monitoring/lib/_restic-metrics.nix`). L'ancien `prometheus-restic-exporter`
(un process par repo, 56 au total, en sftp) a été supprimé le 2026-09-27.

### Blackbox

Scrape tous les services traefik (`config.traefik.services`) via le module
`http_2xx`. Attention : `valid_status_codes = [200, 301, 302, 401, 403]` et
`follow_redirects = true` — 401/403 comptent comme « up » (apps à auth propre :
Immich, Jellyfin, Vaultwarden) et, pour les services derrière Authelia, le probe
suit la redirection et valide le portail, **pas** le backend (couvert par les
`check-url` directs de Glance). Le relabel extrait le nom du service depuis l'URL.

## Alertes

Les règles sont dans `monitoring/prometheus-alerts.nix`, toutes groupées dans
Alertmanager → ntfy :

- **Disponibilité** : `ServiceDown` (`up == 0`), `ProbeFailure`,
  `PostgresDown`, `Fail2banExporterUnhealthy`.
- **Certificats / disques** : `TLSCertExpirySoon`, `HighDiskUsage`,
  `MountPointMissing` (/mnt/usb, /mnt/ultra), `FilesystemReadOnly`.
- **Charge / température** : `HighCpuLoad`, `HighMemoryPressure`,
  `TemperatureHigh`, `GpuTemperatureHigh`, `SystemdUnitFailed`.
- **Web / auth** : `TraefikHigh5xxRate`, `AutheliaAuthFailureSpike` (POST 401/403).
- **Postgres / PITR** : `PgWalArchiveStale`, `PgWalArchiveFailures`,
  `PgbackrestBackupStale`, `PgbackrestSpoolGrowing`, `PgbackrestMetricsMissing`.
- **Backups** : `ResticBackupStale` (max par repo), `ResticCheckFailed`,
  `ResticRepoEmpty`, `ResticMetricsMissing` (dead-man des métriques push), `DrillStale` (dead-man des drills).
- **MQTT (MON-11)** : `MqttClientDisconnected`, `MqttMonitorMissing` (dead-man).
- **Routeur EdgeOS** : `RouterTailscaleOffline`, `RouterTailscaleMonitorMissing`
  (dead-man du moniteur).

### Clients MQTT (`monitoring/mqtt-clients.nix`) {#clients-mqtt}

L'angle mort que ces deux règles ferment : `notify.services` surveille l'*unité*
mosquitto, qui peut rester parfaitement verte pendant qu'un **client** disparaît.
C'est exactement ce qui s'est produit — Home Assistant décroché du courtier
pendant 2,5 jours sans qu'aucune alerte ne parte, tout le Zigbee muet (P0-9).

`mqtt-monitor.timer` (2 min) relève les clients **côté hôte** avec `ss` : pas de
compte MQTT dédié, pas d'ACL `$SYS` à ouvrir, pas de mot de passe qui circule.
Chaque client est identifié par son **unité systemd**, via
pid → `/proc/<pid>/cgroup` — et non par le nom de processus, qui ne discrimine
rien ici (`ss` rapporte `MainThread` pour zigbee2mqtt, `.rankoder-wrapp` pour
rankoder).

| Métrique | Sens |
|---|---|
| `mqtt_client_connected{client="<unité>"}` | 1/0 par client **attendu** |
| `mqtt_clients_total` | connexions établies, attendues ou non |
| `mqtt_monitor_timestamp_seconds` | témoin de fraîcheur du relevé |

La liste des clients attendus est explicite dans le module, pas déduite des
connexions observées : **on ne détecte pas une absence à partir de ce qui est
présent**. Elle compte trois entrées depuis le 2026-09-29 —
`home-assistant.service` (natif), `zigbee2mqtt.service` et `rankoder.service`.

Vérifié par test négatif le 2026-09-29 (arrêt bref de rankoder) : la jauge tombe
bien à 0 pour le client coupé **et reste à 1 pour l'autre** — la règle discrimine
au lieu d'échouer en bloc.

### Routeur EdgeOS (Tailscale) {#routeur-tailscale}

`monitoring/router-tailscale.nix` — le routeur est hors Nix et les ACL Tailscale
bloquent hyper → router, donc pas de probe réseau. `router-tailscale-monitor.timer`
(5 min) lit `tailscale status --json` sur hyper et publie :

| Métrique | Sens |
|---|---|
| `router_tailscale_online{host="router"}` | 1 si le pair `router` est online |
| `router_tailscale_monitor_timestamp_seconds` | fraîcheur du relevé |

`RouterTailscaleOffline` alerte après 15 min hors ligne ;
`RouterTailscaleMonitorMissing` rattrape un moniteur arrêté (timestamp figé,
même logique que `VpnMonitorMissing`). Procédure : [edgerouter.md](edgerouter.md#depannage).

## Notification (`notify.services`) {#notifications}

`monitoring/notification.nix` expose l'option `notify.services` (listOf str).
Chaque service voulant une notif on-failure s'y ajoute ; un template
`notify-failure@.service` pousse les 30 dernières lignes de journal vers ntfy.
**Piège** : le module crée lui-même l'unité — un nom fautif donne une unité
fantôme jamais déclenchée (cf. audit P0-3/FAC-5).

Topics ntfy : `homelab-alerts` (Alertmanager), `service-failure` (notify),
`backup-verify` (drills). La route publique Traefik est **lecture seule**
(`GET/HEAD/OPTIONS`) ; seule la publication locale (`localhost:2586`) écrit.

**Publication garantie** : `homelab-tools ntfy publish` réessaie ~28 s puis
**met en attente dans `/var/lib/ntfy-spool`** (drop-box `1733` : les publieurs
non-root, comme le drill postgres, y déposent sans pouvoir lister).
`ntfy-spool-drain.timer` (2 min) rejoue les messages et expose
`ntfy_spool_pending` / `ntfy_spool_oldest_age_seconds` /
`ntfy_spool_drain_timestamp_seconds` → alertes `NtfySpoolStuck` et
`NtfySpoolDrainMissing`. Motif : un `curl` sans reprise perdait des alertes en
silence au boot (ntfy-sh écoute après les premières unités en échec) — cf.
[notifications-plan.md](notifications-plan.md) §2.1.

Le `--collector.systemd.unit-include` de node_exporter (`monitoring/node.nix`)
est construit par **union** de motifs larges et de `config.notify.services` :
la liste écrite à la main avait dérivé et laissait 15 unités notifiées hors de
portée de `SystemdUnitFailed` (§2.4 du même plan).

## Glance dashboard {#glance}

`monitoring/glance.nix` auto-génère ses widgets monitor depuis
`config.traefik.services` filtré par `category` : chaque service avec une
catégorie non-null devient un site entry. Voir [modules-pattern.md](modules-pattern.md).
