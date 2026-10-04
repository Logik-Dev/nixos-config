# Push-based restic metrics (portage du bash `_restic-metrics.nix`).
#
# Appelé par le script de backup après un `backup` réussi : exporte le nombre de
# snapshots et la taille du dépôt vers le collecteur textfile de node_exporter.
# Une erreur de restic n'est *pas* une erreur du script — les compteurs
# retombent à 0, comme le `|| echo 0` bash — seule l'écriture du fichier peut
# faire échouer l'appelant (dernier code de sortie, comme `mv`).
#
# `RESTIC_METRICS_DIR` n'est qu'un seam de test : l'unité laisse le défaut.

const default_dir = "/var/lib/node-exporter-textfile"

# JSON d'un appel restic ; null si la commande échoue ou si la sortie n'est pas
# du JSON (`from json` non-strict rend la chaîne telle quelle). `try` par-dessus
# `complete` : un binaire restic absent (PATH cassé) doit retomber à 0 comme le
# bash, pas tuer le backup qui vient de réussir. `complete` garde stderr hors
# du journal, là où le bash faisait `2>/dev/null`.
def restic_json [repo: string, args: list<string>] {
    let run = (
        try { ^restic -r $repo ...$args | complete } catch { { exit_code: 1, stdout: "", stderr: "" } }
    )
    if $run.exit_code != 0 { return null }
    try {
        $run.stdout | from json
    } catch { null }
}

def main [src: string, key: string, repo: string] {
    let dir = $env.RESTIC_METRICS_DIR? | default $default_dir
    let file = $"($dir)/restic-($src)-($key).prom"
    let tmp = $"($file).tmp"

    let snapshots = (restic_json $repo [snapshots --json])
    let stats = (restic_json $repo [stats --json])
    let snap_desc = $snapshots | describe
    let stats_desc = $stats | describe

    let count = (
        if (($snap_desc | str starts-with "list") or ($snap_desc | str starts-with "table")) {
            $snapshots | length
        } else {
            0
        }
    )
    let size = (
        if ($stats_desc | str starts-with "record") {
            $stats.total_size? | default 0 | into int
        } else {
            0
        }
    )
    let now = (^date +%s | str trim)

    let prom = ([
        $"restic_backup_timestamp{repository=\"($src)-($key)\"} ($now)"
        $"restic_snapshots_total{repository=\"($src)-($key)\"} ($count)"
        $"restic_backup_size_total{repository=\"($src)-($key)\"} ($size)"
    ] | str join (char nl)) + (char nl)

    $prom | save --raw --force $tmp
    let moved = (^mv -f $tmp $file | complete)
    exit $moved.exit_code
}
