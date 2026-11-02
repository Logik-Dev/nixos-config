#!/usr/bin/env nu
# musique-import en Nushell (B1, tranche 3/3) : liste la file, prépare/importe
# les albums classique, grave un magnet/.torrent dans qBittorrent (catégorie
# `classique`) et réaffecte un album mal apparié (M16, `corriger`).
#
# Les chemins et l'outillage viennent de l'environnement (posés par le wrapper
# `writeNuBin`), avec les valeurs de production par défaut pour permettre les
# tests en bac à sable (même idiome que `musique-prepare.nu` et du reaper).
# Le secret `musique.env` est lu par `MUSIQUE_SECRET` ; sans lui, `add` et la
# section torrents de `liste` sont indisponibles (comme le bash).
#
# Le CLI tourne sous le compte logikdev sur hyper ; il n'y a pas de
# `CREDENTIALS_DIRECTORY` interactif, d'où `MUSIQUE_SECRET` (chemin du secret).
# Le verrou beets est pris par appel (`flock -n -E 42`) plutôt que tenu sur
# toute la commande : le code 42 distingue « verrou occupé » d'un échec beet.

const CATEGORY = "classique"

def env-or [key: string, fallback: string]: nothing -> string {
    $env | get -o $key | default $fallback
}

def now-seconds []: nothing -> int {
    ^date +%s | str trim | into int
}

def try-run [exe: string, args: list<string>]: nothing -> record {
    let r = (^$exe ...$args | complete)
    {
        ok: ($r.exit_code == 0)
        code: $r.exit_code
        out: ($r.stdout | str trim)
        err: ($r.stderr | str trim)
    }
}

def audio [dir: string]: nothing -> int {
    ^find $dir -type f "(" -iname '*.flac' -o -iname '*.ape' -o -iname '*.wv' ")" | lines | length
}

def audio-direct [dir: string]: nothing -> int {
    ^find $dir -maxdepth 1 -type f "(" -iname '*.flac' -o -iname '*.ape' -o -iname '*.wv' ")" | lines | length
}

def unique-dest [parent: string, name: string]: nothing -> string {
    let candidate = $parent | path join $name
    if ($candidate | path exists) { $"($candidate)-(now-seconds)" } else { $candidate }
}

# `dest="$sources/$name-$(date +%s)"; [ -e ] && dest="$dest-$$"`
def rescue-dest [sources: string, name: string]: nothing -> string {
    let base = $"($sources)/($name)-(now-seconds)"
    if ($base | path exists) { $"($base)-($nu.pid)" } else { $base }
}

def display-ratio [ratio: number]: nothing -> string {
    (($ratio * 100 | math floor) / 100) | into string
}

def qbt-mark [state: string]: nothing -> string {
    match $state {
        "uploading" | "stalledUP" | "forcedUP" | "queuedUP" => "↑"
        "downloading" | "stalledDL" | "forcedDL" | "metaDL" => "↓"
        "pausedDL" | "pausedUP" | "stoppedDL" | "stoppedUP" => "‖"
        "error" | "missingFiles" => "!"
        "checkingDL" | "checkingUP" | "checkingResumeData" | "moving" => "…"
        _ => "?"
    }
}

# QBT_USER/QBT_PASS bruts, comme le `.` du bash.
def load-secret [path: string]: nothing -> record {
    if $path == "" {
        return {user: "", pass: ""}
    }
    let text = (try { open --raw $path } catch { "" })
    mut user = ""
    mut pass = ""
    for line in ($text | lines) {
        let entry = $line | str trim | str replace --regex '^export ' ''
        if ($entry | str starts-with "QBT_USER=") {
            $user = (
                $entry
                | str replace "QBT_USER=" ""
                | str trim --char '"'
                | str trim --char "'"
            )
        }
        if ($entry | str starts-with "QBT_PASS=") {
            $pass = (
                $entry
                | str replace "QBT_PASS=" ""
                | str trim --char '"'
                | str trim --char "'"
            )
        }
    }
    {user: $user, pass: $pass}
}

def qbt-login [base: string, secret: record]: nothing -> record {
    let resp = (try {
        http post --full --content-type "application/x-www-form-urlencoded" $"($base)/api/v2/auth/login" {username: $secret.user, password: $secret.pass}
    } catch { null })
    if $resp == null or $resp.status < 200 or $resp.status >= 300 {
        return {ok: false, sid: ""}
    }
    let rows = $resp.headers.response | where name == "set-cookie"
    let cookie = (
        if ($rows | is-empty) { "" } else {
            $rows | get value | first
        }
    )
    {
        ok: true
        sid: (
            $cookie
            | split row ";"
            | first
            | str trim
        )
    }
}

def qbt-get [base: string, sid: string, path: string]: nothing -> list<record> {
    let resp = (try {
        http get --full --raw --headers {Cookie: $sid} $"($base)/api/v2/($path)"
    } catch { null })
    if $resp == null or $resp.status < 200 or $resp.status >= 300 {
        return []
    }
    let parsed = (
        try {
            $resp.body | from json
        } catch { null }
    )
    let kind = $parsed | describe
    if ($kind | str starts-with "list") or ($kind | str starts-with "table") { $parsed } else { [] }
}

# `flock -n -E 42` : 42 = verrou occupé, distinct d'un échec de la commande.
def lock-run [lock: string, exe: string, args: list<string>]: nothing -> record {
    (try-run "flock" (["-n" "-E" "42" $lock $exe] | append $args))
}

def lock-busy [lock: string]: nothing -> bool {
    (try-run "flock" ["-n" "-E" "42" $lock "true"]).code == 42
}

def cover-sweep [beet_dir: string] {
    let me = (^id -un | str trim)
    let _ = (
        ^find $beet_dir -type f -name 'cover.*' -user $me "!" -perm -040 -exec chmod g+r '{}' +
        | complete
    )
}

# Import beets d'un album de la file ; déplace les résidus quand l'audio est
# parti. Le statut de beet est volontairement ignoré (le bash faisait de même :
# c'est la disparition de l'audio qui décide), l'appelant juge sur l'état.
def imp [album: string, release: string]: nothing -> bool {
    let beet = (env-or "MUSIQUE_BEET" "beet-classique")
    let lock = (env-or "MUSIQUE_BEET_LOCK" "/mnt/ultra/beets-classique/.import.lock")
    let sources = (env-or "MUSIQUE_SOURCES" "/mnt/storage/medias/downloads/musique-sources")
    let beet_dir = (env-or "MUSIQUE_BEET_DIR" "/mnt/storage/medias/musique/classique")
    let nested = (try-run "find" [
        $album "-mindepth" "2" "-type" "f" "-iname" "*.flac" "-print" "-quit"
    ]).out
    let flat = (if (audio-direct $album) == 0 and $nested != "" { ["--flat"] } else { [] })
    let rel = (if $release != "" { ["-S" $release] } else { [] })
    let imported = (
        (lock-run
            $lock
            $beet
            (
                ["import"]
                | append $rel
                | append $flat
                | append ["-m" $album]
            )
        )
    )
    if (audio $album) == 0 {
        let dest = unique-dest $sources ($album | path basename)
        let _ = (try-run "mv" ["-T" $album $dest])
    }
    cover-sweep $beet_dir
    $imported.ok
}

def sel []: nothing -> list<string> {
    let queue = (env-or "MUSIQUE_QUEUE" "/mnt/storage/medias/downloads/musique-a-importer")
    ^find $queue -mindepth 1 -maxdepth 1 -type d "!" -name '.tmp-*'
    | ^fzf --multi --prompt='Album à importer > ' --preview 'find {} -maxdepth 2 -type f -printf "%P\n" | sort | head -40'
    | lines
}

def usage [] {
    print "usage: musique-import [liste|prepare|journal|brut|add|corriger]"
}

def liste [] {
    let queue = (env-or "MUSIQUE_QUEUE" "/mnt/storage/medias/downloads/musique-a-importer")
    for dir in (
        ^find $queue -mindepth 1 -maxdepth 1 -type d "!" -name '.tmp-*'
        | lines
        | sort
    ) {
        let size = (
            ^du -sh $dir
            | str trim
            | split row (char tab)
            | first
        )
        print $"(audio $dir | fill --alignment right --width 3) pistes  ($size | fill --alignment right --width 6)  ($dir | path basename)"
    }

    let base = (env-or "MUSIQUE_QBT_BASE" "")
    if $base != "" {
        let login = (qbt-login $base (load-secret (env-or "MUSIQUE_SECRET" "")))
        if $login.ok {
            print ""
            print "Téléchargements classique (qBittorrent) :"
            let torrents = (
                (qbt-get
                    $base
                    $login.sid
                    $"torrents/info?category=($CATEGORY)&sort=added_on"
                )
            )
            if ($torrents | length) == 0 {
                print "  (aucun)"
            } else {
                for t in $torrents {
                    print $"((qbt-mark ($t.state? | default ""))) (($t.progress? | default 0) * 100 | math floor)%  ratio (display-ratio ($t.ratio? | default 0))  ($t.name? | default "")"
                }
            }
        } else {
            print -e "échec de connexion qBittorrent"
        }
    }

    print ""
    ^tail -n 5 (env-or "MUSIQUE_BEET_LOG" "/var/log/beets-classique/import.log")
    exit 0
}

def prepare [] {
    let r = (try-run "sudo" ["systemctl" "start" "--no-block" "musique-prepare.service"])
    if not $r.ok {
        print -e $"échec systemctl : ($r.err)"
        exit 1
    }
    exec journalctl -fu musique-prepare --no-pager
}

def brut [] {
    let beet = (env-or "MUSIQUE_BEET" "beet-classique")
    let lock = (env-or "MUSIQUE_BEET_LOCK" "/mnt/ultra/beets-classique/.import.lock")
    let chosen = (sel)
    if ($chosen | length) == 0 { exit 0 }
    for album in $chosen {
        let r1 = (lock-run $lock $beet ["import" "--noautotag" "-m" $album])
        if $r1.code == 42 {
            print "import déjà en cours, réessayer"
            exit 1
        }
        let r2 = (lock-run $lock $beet ["edit"])
        if $r2.code == 42 {
            print "import déjà en cours, réessayer"
            exit 1
        }
    }
}

def import-selected [] {
    let chosen = (sel)
    if ($chosen | length) == 0 { exit 0 }
    for album in $chosen {
        if not (imp $album "") {
            print -e $"échec import beets : ($album | path basename)"
            exit 1
        }
    }
    exit 0
}

# Multipart manuel : le sérialiseur de nu 0.115 n'émet pas de `filename` sur un
# part binaire, et qBittorrent refuse alors le `.torrent` (HTTP 409 vérifié).
def torrent-add [
    base: string
    sid: string
    torrent_dir: string
    tmp: string
    raw: binary
]: nothing -> int {
    let boundary = $"----homelab($nu.pid)-(now-seconds)"
    let fields = {category: $CATEGORY, savepath: $torrent_dir, tags: $CATEGORY}
    let head = (
        $fields
        | transpose key value
        | each {|f| $"--($boundary)\r\nContent-Disposition: form-data; name=\"($f.key)\"\r\n\r\n($f.value)\r\n" }
        | str join ""
        | into binary
    )
    let file_head = $"--($boundary)\r\nContent-Disposition: form-data; name=\"torrents\"; filename=\"($tmp | path basename)\"\r\nContent-Type: application/x-bittorrent\r\n\r\n" | into binary
    let tail = $"\r\n--($boundary)--\r\n" | into binary
    let body = (
        (($head | bytes add --end $file_head) | bytes add --end $raw)
        | bytes add --end $tail
    )
    # `--headers` (et pas `--content-type`) : nu refuse un corps binaire dès
    # que `--content-type` vaut multipart (il attend un record).
    let r = (try {
        http post --full --allow-errors --headers {Cookie: $sid, Content-Type: $"multipart/form-data; boundary=($boundary)"} $"($base)/api/v2/torrents/add" $body
    } catch { null })
    if $r == null { -1 } else { $r.status }
}

def add [] {
    let base = (env-or "MUSIQUE_QBT_BASE" "")
    if $base == "" {
        print -e "secret musique.env absent : add indisponible"
        exit 2
    }
    let torrent_dir = (env-or "MUSIQUE_TORRENT_DIR" "/mnt/storage/medias/downloads/classique")
    let raw = (open --raw /dev/stdin)
    let bytes = $raw | into binary
    if ($bytes | bytes length) == 0 {
        print -e "entrée vide"
        exit 2
    }
    let tmp = (^mktemp | str trim)
    $bytes | save -f $tmp

    if (try-run "grep" ["-q" 'viewtopic\.php?t=' $tmp]).ok {
        let _ = (^rm -f $tmp | complete)
        print -e "lien de page de forum : copie le lien magnet ou télécharge le .torrent"
        exit 2
    }

    let login = (qbt-login $base (load-secret (env-or "MUSIQUE_SECRET" "")))
    if not $login.ok {
        let _ = (^rm -f $tmp | complete)
        print -e "échec de connexion qBittorrent"
        exit 1
    }
    # createCategory est idempotent : un 409 « existe déjà » n'est pas une erreur.
    let _ = (
        try {
            http post --full --headers {Cookie: $login.sid} --content-type "application/x-www-form-urlencoded" $"($base)/api/v2/torrents/createCategory" {category: $CATEGORY, savePath: $torrent_dir}
            | ignore
        } catch { null }
    )

    mut hash = ""
    let status = (if (try-run "head" ["-c" "7" $tmp]).out == "magnet:" {
        let magnet = (
            try {
                $bytes | decode
            } catch { "" }
        )
        $hash = (try {
            $magnet | parse --regex '(?i)xt=urn:btih:([0-9a-z]+)' | get capture0 | first | str lowercase
        } catch { "" })
        let r = (try {
            http post --full --allow-errors --headers {Cookie: $login.sid} --content-type "application/x-www-form-urlencoded" $"($base)/api/v2/torrents/add" {urls: $magnet, category: $CATEGORY, savepath: $torrent_dir, tags: $CATEGORY}
        } catch { null })
        if $r == null { -1 } else { $r.status }
    } else {
        torrent-add $base $login.sid $torrent_dir $tmp $bytes
    })
    let _ = (^rm -f $tmp | complete)
    if $status < 200 or $status >= 300 {
        if $status < 0 {
            print -e "qBittorrent injoignable, ajout non confirmé"
        } else {
            print -e $"échec de l'ajout qBittorrent \(HTTP ($status)\)"
        }
        exit 1
    }

    # AutoTMM est désactivé : c'est le savepath posé à l'ajout qui décide (P24).
    # Présence vérifiée par hash si le magnet en porte un, sinon par le torrent
    # le plus récemment ajouté de la catégorie.
    sleep 1sec
    let info = (if $hash != "" {
        qbt-get $base $login.sid $"torrents/info?hashes=($hash)"
    } else {
        qbt-get $base $login.sid $"torrents/info?category=($CATEGORY)&sort=added_on&reverse=true"
    })
    if ($info | length) > 0 {
        let t = $info | first
        print $"Ajouté \(catégorie ($CATEGORY)\) : ($t.name? | default "") — (qbt-mark ($t.state? | default "")) (($t.progress? | default 0) * 100 | math floor)% · ratio (display-ratio ($t.ratio? | default 0))"
    } else {
        print "envoyé à qBittorrent, pas encore visible — vérifier avec « musique liste »"
    }
    exit 0
}

def rescue [tmp: string, name: string, sources: string] {
    if ($tmp | path exists) {
        let dest = (rescue-dest $sources $name)
        if (try-run "mv" ["-T" $tmp $dest]).ok {
            print -e $"copie de sécurité conservée : ($dest)"
        }
    }
}

def corriger [arg: string] {
    let queue = (env-or "MUSIQUE_QUEUE" "/mnt/storage/medias/downloads/musique-a-importer")
    let sources = (env-or "MUSIQUE_SOURCES" "/mnt/storage/medias/downloads/musique-sources")
    let beet = (env-or "MUSIQUE_BEET" "beet-classique")
    let lock = (env-or "MUSIQUE_BEET_LOCK" "/mnt/ultra/beets-classique/.import.lock")
    let beet_dir = (env-or "MUSIQUE_BEET_DIR" "/mnt/storage/medias/musique/classique")

    mut release = ""
    if $arg != "" {
        if ($arg | str contains "release-group") {
            print -e "référence release-group refusée : donner l'ID d'un release"
            exit 2
        }
        # Extraction bash pure : dernier composant du chemin, sans query/fragment,
        # en minuscules (hyper re-valide même quand m4 a déjà normalisé l'URL).
        let component = (
            $arg
            | path basename
            | str replace --regex '[?#].*$' ''
            | str lowercase
        )
        if not ($component =~ '^[0-9a-f]{8}-([0-9a-f]{4}-){3}[0-9a-f]{12}$') {
            print -e $"release MusicBrainz invalide : ($arg)"
            exit 2
        }
        $release = $component
    }

    # `\t` littéral (beets n'interprète pas les échappements dans -f) ; colonnes
    # affichées 3,4,5, chemin intact pour l'aperçu.
    let fmt = (
        [
            "$id"
            "$mb_albumid"
            "$albumartist"
            "$album"
            "$year"
            "$path"
        ]
        | str join (char tab)
    )
    let lines = (
        ^$beet ls -a -f $fmt
        | ^fzf --prompt='Album à corriger > ' --delimiter=(char tab) --with-nth='3,4,5' --preview='find {6} -maxdepth 2 -type f -printf "%P\n" 2>/dev/null | sort | head -40'
        | lines
    )
    if ($lines | length) == 0 { exit 1 }
    let fields = $lines | first | split row (char tab)
    if ($fields | length) < 6 {
        print -e "sortie beets inattendue"
        exit 1
    }
    let album_id = $fields | get 0
    let mb_album_id = $fields | get 1
    let album_artist = $fields | get 2
    let album = $fields | get 3
    let year = $fields | get 4
    let album_path = $fields | get 5

    # B1 : chemin absolu, à au moins deux niveaux sous la bibliothèque
    # (Artiste/Album) — pas de repli relatif (M5).
    let album_parts = $album_path | path split | length
    let beet_parts = $beet_dir | path split | length
    let depth = ($album_parts - $beet_parts)
    if not ($album_path | str starts-with $"($beet_dir)/") or $depth < 2 {
        print -e $"chemin d'album inattendu \(hors ($beet_dir)\) : ($album_path)"
        exit 1
    }
    if not (($album_path | path exists) and (($album_path | path type) == "dir")) {
        print -e $"dossier introuvable : ($album_path)"
        exit 1
    }
    if $release != "" and $release == $mb_album_id {
        print -e "le release demandé est déjà appliqué, rien à corriger"
        exit 1
    }

    let cible = (if $release == "" { "interactif" } else { $release })
    print $"Album   : ($album) — ($album_artist) ($year)"
    print $"Dossier : ($album_path)"
    print $"Cible   : release ($cible) \(actuel : ($mb_album_id)\)"
    let forced = (env-or "MUSIQUE_CONFIRM" "")
    let reponse = (if $forced != "" { $forced } else {
        try { input } catch { "" }
    })
    if not ($reponse =~ '^(o|O|oui|y|Y)$') {
        print -e "annulé"
        exit 1
    }

    # I1 : verrou vérifié après la sélection (longue) et avant la copie.
    if (lock-busy $lock) {
        print "import déjà en cours, réessayer"
        exit 1
    }

    let name = $album_path | path basename
    # MUSIQUE_PID : seam de test pour pouvoir pré-créer le dossier interrompu.
    let pid = env-or "MUSIQUE_PID" ($nu.pid | into string)
    let tmp = $"($queue)/.tmp-corriger.($pid)-($name)"
    # Un reste d'exécution interrompue n'est jamais écrasé.
    if ($tmp | path exists) {
        print -e $"travail interrompu déjà présent : ($tmp) — le déplacer avant de relancer"
        exit 1
    }

    # I4 : la copie de sécurité double l'album dans la file.
    let need = (
        ^du -sk $album_path
        | str trim
        | split row (char tab)
        | first
        | into int
    )
    let avail = (
        ^df -k --output=avail $queue
        | lines
        | last
        | str trim
        | into int
    )
    if $need > $avail {
        print -e $"espace insuffisant dans ($queue) : ($need) Ko requis, ($avail) Ko libres"
        exit 1
    }

    # B3 : `--no-preserve=ownership` — les albums auto-importés sont
    # beets:media ; le chown implicite de `cp -a` échouerait en EPERM sous
    # logikdev. Aucun rm : tout échec déplace le travail vers musique-sources.
    let cp = (try-run "cp" ["-a" "--no-preserve=ownership" $album_path $tmp])
    if not $cp.ok {
        print -e $"copie impossible : ($cp.err)"
        rescue $tmp $name $sources
        exit 1
    }

    # remove AVANT import : `duplicate_action: skip` ferait refuser l'album
    # encore en base. La copie préalable rend le `-d` sûr (M16).
    let removed = (lock-run $lock $beet ["remove" "-a" "-d" "-f" $"id:($album_id)"])
    if $removed.code == 42 {
        print "import déjà en cours, réessayer"
        rescue $tmp $name $sources
        exit 1
    }
    if not $removed.ok {
        print -e $"échec remove : ($removed.err)"
        rescue $tmp $name $sources
        exit 1
    }

    imp $tmp $release
    mut corrected = true
    if ($tmp | path exists) {
        # skip/abandon de l'importeur : l'album a quitté la bibliothèque
        # (`remove -d`) et la copie redevient la seule source.
        $corrected = false
        let dest = (rescue-dest $sources $name)
        if (try-run "mv" ["-T" $tmp $dest]).ok {
            print -e $"import interrompu : l'album a QUITTÉ la bibliothèque ; copie conservée en ($dest) — réimporter avec « musique » puis imp \"($dest)\" \"($release)\""
        }
    }

    # Résidus de l'ancien emplacement (pochettes, .log) : déplacés ou dossier
    # vide retiré — jamais rm.
    if ($album_path | path exists) {
        let residual = (^find $album_path -mindepth 1 -maxdepth 1 -print -quit | str trim)
        if $residual != "" {
            let dest = (rescue-dest $sources $"($name)-ancien")
            if (try-run "mv" ["-T" $album_path $dest]).ok {
                print -e $"résidus de l'ancien album conservés : ($dest)"
            }
        } else {
            let _ = (^rmdir $album_path | complete)
        }
    }

    # Purge du fantôme Navidrome : PurgeMissing=full ne s'applique qu'au scan
    # complet (`-f`), jamais au watcher.
    if $corrected {
        let navidrome = (env-or "MUSIQUE_NAVIDROME" "")
        if $navidrome != "" {
            let scan = (try-run "sudo" [
                "-u" "navidrome" $navidrome "scan" "-f"
                "--datafolder" (env-or "MUSIQUE_NAVIDROME_DATAFOLDER" "/var/lib/navidrome")
                "-c" (env-or "MUSIQUE_NAVIDROME_CONFIG" "")
            ])
            if not $scan.ok {
                print -e "purge Navidrome échouée — lancer un Full scan dans l'UI"
            }
        }
    }

    # M4 : traçabilité de la réaffectation.
    let ancien = (if $mb_album_id == "" { "inconnu" } else { $mb_album_id })
    print $"Réaffectation : « ($album) », ancien release ($ancien) → ($cible)"
    if not $corrected { exit 1 }
}

def main [command?: string, arg?: string] {
    match ($command | default "") {
        "liste" => { liste }
        "prepare" => { prepare }
        "journal" => { ^journalctl -u musique-prepare -n 50 --no-pager }
        "brut" => { brut }
        "add" => { add }
        "corriger" => { corriger ($arg | default "") }
        "" | "import" => { import-selected }
        _ => {
            usage
            exit 2
        }
    }
}
