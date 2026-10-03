# `/config` de l'ancienne VM HAOS — archive de lecture

Copie des fichiers YAML de la VM Home Assistant OS, récupérée le 2026-09-29 juste
avant son arrêt. **Rien ici n'est actif** : c'est une trace lisible.

La VM a été arrêtée le 2026-09-29 puis **retirée le 2026-10-03** (domaine
`undefine --remove-all-storage`, `libvirtd` désactivé) — le lot D du dossier est
clos. Avant suppression, seul l'état complet (le qcow2) a été **archivé compressé
hors hyper**, avec la NVRAM et le XML du domaine :

| Fichier | Emplacement (`m4`) | sha256 |
|---|---|---|
| `haos_ova-16.3.qcow2.zst` (9,2 G, décompressé 31 G) | `~/Homelab/archives/haos/` | `f2257580…` (qcow2 décompressé) |
| `home-assistant_VARS.fd` (NVRAM) | idem | — |
| `home-assistant.domain.xml` | idem | — |

Restauration éventuelle : réinstaller `libvirt`, décompresser le qcow2, `virsh
define` le XML — et surtout **retirer l'intégration MQTT de HA natif d'abord**,
sans quoi deux HA commanderaient chaque appareil deux fois.

Ce qui a été repris, et où :

| Origine | Devenu |
|---|---|
| 3 automatisations `rankoder_*` + capteurs MQTT de `configuration.yaml` | `modules/features/medias/rankoder.nix` |
| 3 automatisations d'arrosage + `binary_sensor.il_va_pleuvoir` | `modules/features/home/home-assistant-arrosage.nix` |

Tout le reste a été **écarté sciemment** : musique (5 automatisations, 11 scripts),
médias (2 automatisations + `script.notifier`), mouvement chambre des enfants,
`script.dejeuner`, capteurs Mealie, `input_boolean.poubelles_sorties`.

Les défauts trouvés dans ces fichiers sont documentés en §11 de
[`../home-assistant-nix-plan.md`](../home-assistant-nix-plan.md) — ils expliquent
pourquoi la reprise n'a pas été une simple traduction.
