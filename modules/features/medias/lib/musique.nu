#!/usr/bin/env nu
# Commande `musique` (m4) : pass-through SSH vers `musique-import` sur hyper.
# `add` transfère stdin en binaire (magnet, `.torrent`, presse-papier) sans
# TTY ; `corriger` normalise l'URL MusicBrainz avant SSH ; le reste garde le
# TTY (`ssh -t`) pour fzf, `journalctl -f` et les éditeurs.

def main [command?: string, arg?: string] {
    let cmd = $command | default ""
    let value = $arg | default ""

    if $cmd == "add" {

        # `add` transfère stdin en binaire : surtout pas de `-t`, un TTY
        # corromprait le `.torrent`/le magnet.
        let result = (if $value == "" {
            ^/usr/bin/pbpaste | ^ssh hyper -- musique-import add - | complete
        } else if (($value | path exists) and ($value | path type) == "file") {
            open --raw $value | ^ssh hyper -- musique-import add - | complete
        } else {
            ^printf '%s' $value | ^ssh hyper -- musique-import add - | complete
        })
        print -n $result.stdout
        print -n -e $result.stderr
        exit $result.exit_code
    }

    if $cmd == "corriger" and ($value | str contains "release-group") {
        print -e "référence release-group refusée : donner l'ID d'un release"
        exit 2
    }
    if $cmd == "corriger" and ($value | str contains "musicbrainz.org/") {
        # `/release/<uuid>`, `/release/<uuid>/disc/N`, `?inc=…#` : hyper
        # re-valide de toute façon par regex.
        let id = (
            $value
            | str replace --regex '/disc/.*$' ''
            | str replace --regex '[?#].*$' ''
            | path basename
        )
        exec ssh -t hyper -- musique-import corriger $id
    }

    let args = (if $value == "" { [$cmd] } else { [$cmd $value] })
    exec ssh -t hyper -- musique-import ...$args
}
