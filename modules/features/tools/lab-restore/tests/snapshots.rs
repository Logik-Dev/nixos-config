//! Lecture de vraies sorties `restic snapshots --json`.
//!
//! Les fixtures de `tests/fixtures` sont les dix snapshots du dépôt `traefik`,
//! relevés le 2026-10-14 sur ses deux cibles (`usb` local et `hetzner`
//! offsite), avec restic 0.19.1. Seul le formatage a été repris (`jq .`) pour
//! que les diffs restent lisibles : les clés et les valeurs sont celles de
//! restic, `summary` et `program_version` compris.
//!
//! Là où les tests unitaires du module couvrent les cas limites en JSON
//! inline, ceux-ci vérifient que la forme réellement émise par restic passe —
//! y compris les champs que le crate ignore et ceux qu'il ne voit jamais.
//!
//! Pour rafraîchir les fixtures :
//!
//! ```sh
//! ssh hyper 'sudo bash -c "set -a; . /run/agenix/restic.env; set +a; \
//!   restic -r /mnt/usb/restic/traefik snapshots --json"' \
//!   | jq . > tests/fixtures/traefik-usb.json
//! ```

use std::collections::HashSet;
use std::time::Duration;

use lab_restore::{Snapshot, snapshots_from_str};

/// Dépôt local, disque externe dédié.
const USB: &str = include_str!("fixtures/traefik-usb.json");

/// Dépôt offsite, Hetzner Storage Box en sftp.
const HETZNER: &str = include_str!("fixtures/traefik-hetzner.json");

/// La politique de rétention (`--keep-daily 7 --keep-weekly 3 --keep-monthly 6
/// --keep-yearly 2`) laissait dix snapshots dans chaque dépôt au relevé.
const SNAPSHOTS_PER_REPOSITORY: usize = 10;

/// L'unique chemin de la source `traefik`, soit le `dataDir` du service.
const TRAEFIK_DATA_DIR: &str = "/mnt/ultra/traefik";

/// Ce que `--keep-daily 7` impose au minimum entre le plus ancien et le plus
/// récent snapshot. Les fixtures en couvrent une vingtaine de jours.
const MIN_RETENTION_SPAN: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Les snapshots d'une fixture, ou échec du test.
fn read(output: &str) -> Vec<Snapshot> {
    snapshots_from_str(output).expect("la sortie restic devait passer")
}

/// Les snapshots des deux dépôts, nommés pour les messages d'échec.
fn both() -> [(&'static str, Vec<Snapshot>); 2] {
    [("usb", read(USB)), ("hetzner", read(HETZNER))]
}

#[test]
fn each_repository_output_is_read() {
    for (name, snapshots) in both() {
        assert_eq!(SNAPSHOTS_PER_REPOSITORY, snapshots.len(), "dépôt {name}");
    }
}

#[test]
fn an_empty_repository_is_not_an_error() {
    // Ce que rend `restic snapshots --json` sur un dépôt fraîchement
    // initialisé, celui d'un service dont la première sauvegarde n'a pas encore
    // tourné. Vérifié sur restic 0.19.1 : `[]`, pas `null`.
    assert!(snapshots_from_str("[]").unwrap().is_empty());
}

#[test]
fn every_snapshot_was_taken_on_hyper() {
    for (name, snapshots) in both() {
        for snapshot in &snapshots {
            assert_eq!("hyper", snapshot.hostname(), "dépôt {name}");
        }
    }
}

#[test]
fn every_snapshot_covers_the_traefik_data_dir() {
    // La source ne déclare qu'un chemin (`backups.sources.traefik.paths`) : une
    // fixture qui en montrerait plusieurs signalerait un changement de config,
    // pas un bug du parseur.
    for (name, snapshots) in both() {
        for snapshot in &snapshots {
            assert_eq!([TRAEFIK_DATA_DIR], *snapshot.paths(), "dépôt {name}");
        }
    }
}

#[test]
fn no_snapshot_of_our_repositories_is_tagged() {
    // Les sauvegardes du homelab ne passent pas `--tag`, donc restic omet la
    // clé et `tags()` rend `None` — pas `Some(&[])`. Le jour où un `--tag`
    // apparaît dans `restic.nix`, ce test le dira.
    for (name, snapshots) in both() {
        for snapshot in &snapshots {
            assert_eq!(None, snapshot.tags(), "dépôt {name}");
        }
    }
}

#[test]
fn short_id_is_the_prefix_of_the_full_id() {
    // L'invariant documenté de `ShortId`, vérifié sur vingt identifiants
    // réellement produits par restic plutôt que sur un seul cas forgé.
    for (name, snapshots) in both() {
        for snapshot in &snapshots {
            let id = snapshot.id().to_string();
            let short = snapshot.short_id().to_string();

            assert!(
                id.starts_with(&short),
                "dépôt {name} : {short} n'est pas le préfixe de {id}"
            );
        }
    }
}

#[test]
fn short_id_matches_what_restic_printed() {
    // `short_id` est dérivé de l'`id`, le champ JSON ne servant qu'au contrôle
    // de cohérence : si notre troncature différait de celle de restic, la
    // lecture échouerait en `ShortIdMismatch`. Que les fixtures passent le
    // prouve déjà — ce test fixe en plus la valeur attendue du plus ancien
    // snapshot du dépôt usb, pour qu'un changement de troncature soit lisible.
    assert_eq!("ec8fefb1", read(USB)[0].short_id().to_string());
}

#[test]
fn identifiers_are_unique_within_a_repository() {
    for (name, snapshots) in both() {
        let ids: HashSet<_> = snapshots.iter().map(Snapshot::id).collect();

        assert_eq!(snapshots.len(), ids.len(), "dépôt {name}");
    }
}

#[test]
fn timestamps_are_unique_within_a_repository() {
    // Deux snapshots au même instant voudraient dire deux sauvegardes
    // concurrentes du même service — ce que le découpage un timer par source
    // exclut.
    for (name, snapshots) in both() {
        let times: HashSet<_> = snapshots.iter().map(Snapshot::time).collect();

        assert_eq!(snapshots.len(), times.len(), "dépôt {name}");
    }
}

#[test]
fn restic_lists_snapshots_from_oldest_to_newest() {
    // Propriété de la sortie de restic, et le premier test que le champ `time`
    // typé rend possible : les dix horodatages de chaque dépôt sont en +02:00
    // aujourd'hui, mais une fixture rafraîchie après le passage à l'heure
    // d'hiver mêlera +01:00 et +02:00 — comparées comme des chaînes, elles
    // seraient alors dans le désordre.
    for (name, snapshots) in both() {
        let times: Vec<_> = snapshots.iter().map(Snapshot::time).collect();
        let mut sorted = times.clone();
        sorted.sort_unstable();

        assert_eq!(sorted, times, "dépôt {name}");
    }
}

#[test]
fn the_retention_window_covers_at_least_a_week() {
    // `--keep-daily 7` garantit une semaine d'historique dès que le dépôt a cet
    // âge : un écart plus court entre le plus ancien et le plus récent voudrait
    // dire que la rétention, le timer ou le dépôt lui-même a changé. La borne
    // est volontairement basse — l'écart ne peut que croître sous cette
    // politique, une fixture rafraîchie le gardera donc vrai.
    for (name, snapshots) in both() {
        let oldest = snapshots.iter().map(Snapshot::time).min().unwrap();
        let newest = snapshots.iter().map(Snapshot::time).max().unwrap();

        let span = newest
            .duration_since(oldest)
            .expect("le plus récent est postérieur au plus ancien");

        assert!(
            span >= MIN_RETENTION_SPAN,
            "dépôt {name} : {} jours seulement",
            span.as_secs() / 86_400
        );
    }
}

#[test]
fn the_two_repositories_share_no_snapshot() {
    // Les deux cibles sont sauvegardées par deux `restic backup` successifs et
    // indépendants : même source, même contenu, mais des identifiants qui ne se
    // recoupent jamais. Un snapshot commun signalerait des fixtures dupliquées
    // plutôt qu'une sortie de chaque dépôt.
    let usb: HashSet<_> = read(USB).iter().map(Snapshot::id).collect();
    let hetzner: HashSet<_> = read(HETZNER).iter().map(Snapshot::id).collect();

    assert!(usb.is_disjoint(&hetzner));
}

#[test]
fn both_repositories_describe_the_same_source() {
    // Corollaire du test précédent : identifiants disjoints, mais hôte et
    // chemins identiques. C'est bien la même source copiée deux fois, pas deux
    // sources différentes.
    let [(_, usb), (_, hetzner)] = both();

    let source = |snapshots: &[Snapshot]| -> HashSet<(String, Vec<String>)> {
        snapshots
            .iter()
            .map(|s| (s.hostname().to_owned(), s.paths().to_vec()))
            .collect()
    };

    assert_eq!(source(&usb), source(&hetzner));
}

#[test]
fn reading_the_same_output_twice_gives_the_same_snapshots() {
    assert_eq!(read(USB), read(USB));
}
