# Export quotidien du dernier full réussi par dépôt pgBackRest, portage B2 du
# script bash de `metrics.nix` : le pipeline jq (avec son `group_by(.repo)`)
# devient un group-by nu, `du` reste un appel externe.
#
# Le .prom est écrit atomiquement ; toute erreur (pgbackrest, JSON, `du`)
# remonte et laisse le .prom précédent en place, comme le `set -euo pipefail`
# d'origine — un fichier périmé mais lisible vaut mieux qu'un fichier tronqué,
# et l'unité est de toute façon branchée sur `notify.services`.

# `PGBACKREST_METRICS_DIR` n'est qu'un seam de test : l'unité laisse le défaut.
let dir = $env.PGBACKREST_METRICS_DIR? | default "/var/lib/node-exporter-textfile"
let file = $"($dir)/pgbackrest.prom"
# L'unité tourne en root (env file root-only, traversée des dépôts postgres).
# pgBackRest ≥ 2.60 refuse `info` en root (rc=31) : `--allow-root` est licite
# pour cette commande en lecture seule.
let pgb = (^pgbackrest --stanza=default --allow-root info --output=json | complete)
if $pgb.exit_code != 0 {
    error make {
        msg: $"pgbackrest info a échoué rc=($pgb.exit_code): ($pgb.stderr | str trim)"
    }
}
let info = $pgb.stdout | from json

let rows = (
    $info
    | each {|stanza|
        $stanza.backup? | default [] | where {|b| $b.type == "full" and ($b.error? | default false) == false } | each {|b|
            {
                stanza: $stanza.name
                repo: ($b.database."repo-key" | into string)
                ts: $b.timestamp.stop
            }
        }
    }
    | flatten
)

# Un point par dépôt, trié par dépôt pour reproduire l'ordre lexicographique
# du `group_by(.repo)` de jq (le `group-by` de nu ne trie pas).
let lines = (
    $rows
    | group-by repo
    | transpose repo rows
    | sort-by repo
    | each {|g|
        let stanza = $g.rows | first | get stanza
        let ts = $g.rows | get ts | math max
        $"pgbackrest_last_full_timestamp_seconds{stanza=\"($stanza)\",repo=\"($g.repo)\"} ($ts)"
    }
)

let du_run = (^du -sb /var/spool/pgbackrest | complete)
if $du_run.exit_code != 0 {
    error make {msg: $"du a échoué rc=($du_run.exit_code): ($du_run.stderr | str trim)"}
}
let spool_bytes = (
    $du_run.stdout
    | split row (char tab)
    | first
    | str trim
)

let prom = (
    [
        "# HELP pgbackrest_last_full_timestamp_seconds Timestamp of the last successful full backup (epoch seconds)"
        "# TYPE pgbackrest_last_full_timestamp_seconds gauge"
    ]
    | append $lines
    | append [
        "# HELP pgbackrest_spool_size_bytes Current size of the async archive-push spool"
        "# TYPE pgbackrest_spool_size_bytes gauge"
        $"pgbackrest_spool_size_bytes ($spool_bytes)"
    ]
    | str join (char nl)
) + (char nl)

let tmp = $"($dir)/.pgbackrest.prom.tmp"
$prom | save --raw --force $tmp
# Équivalent du `umask 022` bash : lisibilité par node_exporter quel que soit
# l'umask du service.
^chmod 644 $tmp
let moved = (^mv -f $tmp $file | complete)
exit $moved.exit_code
