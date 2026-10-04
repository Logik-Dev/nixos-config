# Dernier full réussi du JSON `pgbackrest info`, portage B2 du pipeline jq de
# `postgres-drill.nix`. Lit le JSON sur stdin et imprime `timestamp.stop` le
# plus récent, ou `null` si aucun full n'a réussi — même valeur que le `max` de
# jq sur une liste vide, que l'appelant traite déjà comme « aucun full ».
#
# `open --raw /dev/stdin` plutôt que `$in` : un script nu exécuté par son chemin
# ne reçoit pas stdin comme entrée de pipeline (vérifié en 0.115), et `main`
# n'existe que pour la forme `nu script.nu` appelée par writeNuBin.
#
# La condition de sélection sur `error` est écrite `== false` et non `not (...)`
# pour rester totalement équivalente au `(.error | not)` de jq y compris si le
# champ valait une chaîne (jq : non-booléen non vide = vrai ; nu : `not` sur une
# chaîne échoue).

def main [] {
    let info = open --raw /dev/stdin | from json
    let stops = (
        $info
        | each {|stanza| $stanza.backup? | default [] }
        | flatten
        | where {|b| $b.type == "full" and ($b.error? | default false) == false }
        | get timestamp.stop
    )
    if ($stops | is-empty) { "null" } else {
        $stops | math max
    }
}
