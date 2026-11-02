#!/usr/bin/env nu
# musique-prepare en Nushell (B1, tranche 2/3) : découpe et met en file les
# téléchargements terminés (slskd, torrents classique), tente l'import beets
# auto (opt-in) et notifie sur transition.
#
# Les chemins viennent de l'environnement (posés par l'unité systemd) avec les
# valeurs de production par défaut, pour permettre les tests en bac à sable sur
# des répertoires temporaires (même idiome que `homelab-tools classique-reaper`).
# Gating : MUSIQUE_SLSKD=1 active la passe slskd, MUSIQUE_AUTO_IMPORT=1 la passe
# beets, MUSIQUE_QBT_BASE (secret déployé) la passe torrents. Les compteurs et
# les messages reprennent le bash : prepared/failed/autoTried/skipped/importFailed,
# état `pending` et `import-failed` sous MUSIQUE_STATE.
#
# Le contrat systemd est « exit 0 » : un échec par téléchargement est compté et
# notifié, il ne doit pas marquer l'unité en échec (le bash finissait par
# `exit 0`).

const TPL = '{{printf .Input.TrackNumberFmt .Track.Number}} - {{.Track.Title | Elem}}'
const TITLE = "🎼 Musique classique"

def env-or [key: string, fallback: string]: nothing -> string {
    $env | get -o $key | default $fallback
}

def env-flag [key: string]: nothing -> bool {
    (env-or $key "0") == "1"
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

def audio-max1 [dir: string]: nothing -> string {
    ^find $dir -maxdepth 1 -type f "(" -iname '*.flac' -o -iname '*.ape' -o -iname '*.wv' ")" -print -quit | str trim
}

def cues-count [dir: string]: nothing -> int {
    ^find $dir -maxdepth 1 -type f -iname '*.cue' | lines | length
}

def direct-dirs [dir: string]: nothing -> list<string> {
    ^find $dir -mindepth 1 -maxdepth 1 -type d | lines
}

# `dest="$dir/$name"; [ -e "$dest" ] && dest="$dest-$(date +%s)"`
def unique-dest [parent: string, name: string]: nothing -> string {
    let candidate = $parent | path join $name
    if ($candidate | path exists) { $"($candidate)-(now-seconds)" } else { $candidate }
}

def fresh-tmp [tmp: string]: nothing -> bool {
    let _ = (^rm -rf $tmp | complete)
    (try-run "mkdir" ["-p" $tmp]).ok
}

# Extrait l'album d'une arborescence nichée : descend tant qu'il n'y a pas
# d'audio direct et un seul sous-dossier (slskd peut nicher pseudo/album).
def descend-album [entry: string]: nothing -> string {
    mut album = $entry
    loop {
        if ((audio-max1 $album) | is-not-empty) { break }
        let subs = (direct-dirs $album)
        if ($subs | length) != 1 { break }
        $album = ($subs | first)
    }
    $album
}

# Découpe image+.cue vers `tmp` ; `files` peut être vide (copie intégrale).
def split-to-tmp [files: list<string>, tmp: string, total: int]: nothing -> bool {
    for cue in $files {
        let out = (if $total > 1 {
        let sub = $tmp | path join (($cue | path basename) | str replace --regex '\.cue$' '')
        if not (try-run "mkdir" ["-p" $sub]).ok { return false }
        $sub
      } else {
        $tmp
      })
        if not (try-run "unflac" [
            "-q"
            "-o" $out
            "-n" $TPL
            $cue
        ]).ok { return false }
    }
    true
}

# Retour : {status: prepared|ignored|failed, name}
def prepare-slskd [entry: string, queue: string, sources: string]: nothing -> record {
    let album = (descend-album $entry)
    let name = $album | path basename
    let a = (audio $album)
    if $a == 0 {
        print $"ignoré \(aucun audio\) : ($name)"
        return {status: "ignored", name: $name}
    }
    let c = (cues-count $album)
    let tmp = $queue | path join $".tmp-($name)"
    if not (fresh-tmp $tmp) {
        return {status: "failed", name: $name}
    }
    if $c > 0 and $a <= $c {
        # Globbing bash `"$album"/*.cue` : uniquement les .cue directs, casse exacte.
        let cue_files = (^find $album -maxdepth 1 -type f -name '*.cue' | lines | sort)
        if not (split-to-tmp $cue_files $tmp $c) {
            return {status: "failed", name: $name}
        }
        let dest = (unique-dest $sources $name)
        if not (try-run "mv" ["-T" $album $dest]).ok {
            return {status: "failed", name: $name}
        }
    } else {
        # Déjà découpé : déplacer le contenu (dossiers CD1/CD2 compris).
        let entries = (^find $album -mindepth 1 -maxdepth 1 | lines)
        if ($entries | length) > 0 and not (try-run "mv" (["-t" $tmp "--"] | append $entries)).ok {
            return {status: "failed", name: $name}
        }
        let _ = (^rmdir $album | complete)
    }
    let dest = (unique-dest $queue $name)
    if not (try-run "mv" ["-T" $tmp $dest]).ok {
        return {status: "failed", name: $name}
    }
    let _ = (^rmdir -p --ignore-fail-on-non-empty ($album | path dirname) | complete)
    {status: "prepared", name: $name}
}

# Retour : {status: prepared|failed, name}
def prepare-torrent [
    cpath: string
    hash: string
    queue: string
    state: string
]: nothing -> record {
    let name = $cpath | path basename
    # Détection récursive (CD1/CD2), pochettes exclues.
    let cue_files = (
    ^find $cpath -maxdepth 2 -type f -iname '*.cue'
      -not -ipath '*/Scans/*' -not -ipath '*/Artwork/*'
      -not -ipath '*/Covers/*' -not -ipath '*/Booklet/*'
    | lines | sort
  )
    let a = (audio $cpath)
    let c = $cue_files | length
    let tmp = $queue | path join $".tmp-($name)"
    if not (fresh-tmp $tmp) {
        return {status: "failed", name: $name}
    }
    if $c > 0 and $a <= $c {
        if not (split-to-tmp $cue_files $tmp $c) {
            return {status: "failed", name: $name}
        }
    } else {
        # Déjà découpé : copie intégrale, jamais `mv` (le seed reste intact).
        if not (try-run "cp" ["-a" $"($cpath)/." $"($tmp)/"]).ok {
            return {status: "failed", name: $name}
        }
    }
    let dest = (unique-dest $queue $name)
    if not (try-run "mv" ["-T" $tmp $dest]).ok {
        return {status: "failed", name: $name}
    }
    let marker_dir = $state | path join "prepared"
    if not (try-run "mkdir" ["-p" $marker_dir]).ok or not (try-run "touch" [
        ($marker_dir | path join $hash)
    ]).ok {
        return {status: "failed", name: $name}
    }
    {status: "prepared", name: $name}
}

# QBT_USER/QBT_PASS bruts, comme le `.` du bash.
def load-secret []: nothing -> record {
    let dir = (env-or "CREDENTIALS_DIRECTORY" "")
    if $dir == "" {
        return {user: "", pass: ""}
    }
    let path = $dir | path join "musique.env"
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

def qbt-login [base: string, user: string, password: string]: nothing -> record {
    let resp = (try {
    http post --full --content-type "application/x-www-form-urlencoded" $"($base)/api/v2/auth/login" {username: $user, password: $password}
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

# `[]` si la réponse est illisible : le bash laissait la boucle vide (curseur
# stderr de curl -sS), sans compter d'échec.
def qbt-torrents [base: string, sid: string]: nothing -> list<record> {
    let resp = (try {
    http get --full --raw --headers {Cookie: $sid} $"($base)/api/v2/torrents/info?category=classique"
  } catch { null })
    if $resp == null or $resp.status < 200 or $resp.status >= 300 {
        print -e "réponse qBittorrent illisible, passe torrents reportée"
        return []
    }
    try {
        $resp.body | from json
    } catch {
        print -e "réponse qBittorrent illisible, passe torrents reportée"
        []
    }
}

def read-state [path: string, fallback: string]: nothing -> string {
    let raw = (try { open --raw $path } catch { return $fallback })
    $raw | str trim --right --char (char nl)
}

def write-state [path: string, text: string]: nothing -> nothing {
    $text | save -f $path
}

def main []: nothing -> nothing {
    let queue = (env-or "MUSIQUE_QUEUE" "/mnt/storage/medias/downloads/musique-a-importer")
    let sources = (env-or "MUSIQUE_SOURCES" "/mnt/storage/medias/downloads/musique-sources")
    let torrent_dir = (env-or "MUSIQUE_TORRENT_DIR" "/mnt/storage/medias/downloads/classique")
    let state = (env-or "MUSIQUE_STATE" "/var/lib/musique")
    let settle = env-or "MUSIQUE_SETTLE_MINUTES" "15" | into int

    mut prepared = 0
    mut failed = 0
    mut auto_tried = 0
    mut skipped = 0
    mut import_failed = 0

    # --- Passe slskd : seuls des fichiers récents comptent (un reste abandonné
    # ne fige pas la passe) ; la passe torrents est indépendante.
    if (env-flag "MUSIQUE_SLSKD") {
        let incomplete = (env-or "MUSIQUE_INCOMPLETE" "")
        let recent = (if $incomplete == "" { "" } else {
      (try-run "find" [$incomplete "-type" "f" "-newermt" $"-($settle) minutes" "-print" "-quit"]).out
    })
        if ($recent | is-not-empty) {
            print "slskd télécharge encore, passe slskd reportée"
        } else {
            let downloads = (env-or "MUSIQUE_DOWNLOADS" "")
            for entry in (^find $downloads -mindepth 1 -maxdepth 1 -type d | lines | sort) {
                let name = $entry | path basename
                if $name in ["musique-a-importer" "musique-sources"] { continue }
                let result = (prepare-slskd $entry $queue $sources)
                if $result.status == "prepared" {
                    $prepared += 1
                } else if $result.status == "failed" {
                    print -e $"échec préparation : ($result.name)"
                    $failed += 1
                    let _ = (
                        ^rm -rf ($queue | path join $".tmp-($result.name)")
                        | complete
                    )
                }
            }
        }
    }

    # --- Passe torrents classique : complétion `amount_left == 0` +
    # `completion_on` settle ; copie (seed intact) et marqueur hors payload.
    let qbt_base = (env-or "MUSIQUE_QBT_BASE" "")
    if $qbt_base != "" {
        let secret = (load-secret)
        let login = (qbt-login $qbt_base $secret.user $secret.pass)
        if not $login.ok {
            print -e "échec de connexion qBittorrent, passe torrents reportée"
            $failed += 1
        } else {
            let now = (now-seconds)
            let candidates = (
        qbt-torrents $qbt_base $login.sid
        | where {|t| ($t.amount_left? | default (-1)) == 0 and ($t.completion_on? | default 0) > 0 and ($now - ($t.completion_on? | default 0)) >= ($settle * 60) }
      )
            for t in $candidates {
                let cpath = $t.content_path? | default ""
                if not ($cpath | str starts-with $"($torrent_dir)/") {
                    print $"torrent classique hors ($torrent_dir), ignoré : ($cpath)"
                    continue
                }
                if not (($cpath | path exists) and ($cpath | path type) == "dir") {
                    print $"torrent single-file, ignoré \(jamais purgé\) : ($cpath)"
                    continue
                }
                if (($state | path join "prepared" | path join ($t.hash? | default "")) | path exists) { continue }
                let result = (prepare-torrent
                    $cpath
                    ($t.hash? | default "")
                    $queue
                    $state
                )
                if $result.status == "prepared" {
                    $prepared += 1
                } else {
                    print -e $"échec préparation torrent : ($result.name)"
                    $failed += 1
                    let _ = (
                        ^rm -rf ($queue | path join $".tmp-($result.name)")
                        | complete
                    )
                }
            }
        }
    }

    # --- Import beets auto (opt-in) ; les albums restés en file sont comptés
    # « à corriger », un beets qui ne démarre pas est un échec d'import.
    let auto_import = (env-flag "MUSIQUE_AUTO_IMPORT")
    let beet = (env-or "MUSIQUE_BEET" "")
    let beet_dir = (env-or "MUSIQUE_BEET_DIR" "")
    if $auto_import {
        if not (try-run $beet ["--version"]).ok {
            print -e "beets ne démarre pas (HOME/config) — import auto suspendu"
            $import_failed = 1
        } else {
            let beet_lock = (env-or "MUSIQUE_BEET_LOCK" "")
            for dir in (^find $queue -mindepth 1 -maxdepth 1 -type d | lines | sort) {
                if (($dir | path basename) | str starts-with ".tmp-") { continue }
                if (audio $dir) == 0 { continue }
                $auto_tried += 1
                # `--flat` : pas d'audio direct mais du flac imbriqué (coffrets).
                let top_flac = (
                    ^find $dir -maxdepth 1 -type f -iname '*.flac' -print -quit
                    | str trim
                )
                let nested_flac = (
                    ^find $dir -mindepth 2 -type f -iname '*.flac' -print -quit
                    | str trim
                )
                let flat = (
                    if $top_flac == "" and $nested_flac != "" { ["--flat"] } else { [] }
                )
                # `-i` (incrémental) : beets mémorise les dossiers vus → pas de requêtes
                # MusicBrainz ni de réimport en boucle. `flock -E 42` : verrou occupé
                # (import interactif) = report, pas une panne.
                let r = (
                    try-run "flock" (
                        [
                            "-E" "42"
                            "-w" "5"
                            $beet_lock
                            $beet
                            "import"
                            "-i"
                            "-q"
                        ]
                        | append $flat
                        | append ["-m" $dir]
                    )
                )
                if $r.code == 42 {
                    print $"import déjà en cours \(verrou\), reporté : ($dir | path basename)"
                } else if not $r.ok {
                    print -e $"échec import \(code ($r.code)\) : ($dir | path basename)"
                    $import_failed += 1
                }
                # Résidus seuls (nfo, jpg) : déplacés, jamais rm.
                if (audio $dir) == 0 {
                    let dest = unique-dest $sources ($dir | path basename)
                    if not (try-run "mv" ["-T" $dir $dest]).ok {
                        print -e $"échec déplacement résidus : ($dir | path basename)"
                    }
                } else {
                    $skipped += 1
                }
            }
            # fetchart + `-m` dépose les covers en 0600 (repli cross-device) : ne
            # chmod que les fichiers de l'importeur courant (la règle tmpfiles de
            # beets.nix rattrape le reste au boot).
            if $beet_dir != "" {
                let _ = (
                    ^find $beet_dir -type f -name 'cover.*' -user (^id -un | str trim) "!" -perm -040 -exec chmod g+r '{}' +
                    | complete
                )
            }
        }
    }

    # --- File d'attente = dossiers contenant encore de l'audio ; état comparé
    # pour notifier sur transition seulement.
    let pending = (
    ^find $queue -mindepth 1 -maxdepth 1 -type d "!" -name '.tmp-*' | lines | sort
    | where {|d| (audio $d) > 0 }
  )
    let nl = (char nl)
    let pending_text = $pending | str join $nl
    let pending_file = $state | path join "pending"
    let pending_prev = (read-state $pending_file "")
    write-state $pending_file ($pending_text + $nl)

    let failed_file = $state | path join "import-failed"
    let failed_prev = (read-state $failed_file "0")
    write-state $failed_file (($import_failed | into string) + $nl)

    if $prepared > 0 or $failed > 0 or $pending_text != $pending_prev or ($import_failed | into string) != $failed_prev {
        let prio = (if $failed > 0 or $import_failed > 0 { "high" } else { "default" })
        let body = $"($prepared) préparé\(s\) \(slskd+torrents\), ($auto_tried - $skipped) importé\(s\), ($skipped) à corriger, ($failed) échec\(s\) de préparation, ($import_failed) échec\(s\) d'import — lancer « musique »."
        let ntfy = (env-or "MUSIQUE_NTFY" "homelab-tools")
        let click = (env-or "MUSIQUE_CLICK" "https://navidrome.hyper.logikdev.fr")
        let _ = (
            $body
            | ^$ntfy ntfy publish --topic musique --title $TITLE --tags musical_note --priority $prio --click $click
            | complete
        )
    }

    exit 0
}
