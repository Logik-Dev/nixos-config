# Homelab — logikdev

Documentation du homelab : trois machines, un flake Nix unique.

| Hôte | Arch | Rôle |
|---|---|---|
| `hyper` | x86_64-linux | Serveur de production (médias, sauvegardes, supervision) |
| `sonicmaster` | x86_64-linux | Serveur multimédia (hors ligne) |
| `m4` | aarch64-darwin | Portable (édition, déploiement) |

## Par où commencer

| Sujet | Page |
|---|---|
| Structure du repo | [Le pattern modulaire (dendritique)](modules-pattern.md) |
| Réseau | [Architecture réseau (hôte hyper)](networking.md) |
| Sécurité et secrets | [Sécurité du homelab](security.md) |
| Services applicatifs | [Stack applicative (hôte hyper)](services.md) |
| Sauvegardes et restauration | [Architecture des backups](backups.md) · [Restore drill](restore-drill.md) |
| Supervision | [Architecture de supervision](monitoring.md) |
| Documentation dérivée | [lab-doc — le dispositif](lab-doc.md) |

Les conventions du repo, les commandes de déploiement et les quirks connus
vivent dans `AGENTS.md` (racine du repo, hors de ce site). Les chantiers en
cours ou passés sont listés dans « Plans & historique ».
