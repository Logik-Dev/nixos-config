# Pin Lidarr's metadata provider config (portage B2 du bash `lidarr-metadata-switch`).
#
# Lidarr n'expose ni metadataSource ni writeAudioTags dans config.xml — ce sont
# des réglages en base (IConfigService), donc aucun override d'environnement
# n'existe. Les deux sont de l'état impératif, et c'est le même appel API qui
# les porte. Mêmes messages, mêmes endpoints et mêmes codes de sortie que le
# script d'origine : la clé API vient de config.xml, le provider local doit
# répondre (healthz) avant qu'on bascule la source, et la config est relue pour
# vérifier que le PUT a pris.

const cfg = "/mnt/ultra/lidarr/config.xml"
const api = "http://127.0.0.1:8686/api/v1/config/metadataprovider"
const healthz = "http://127.0.0.1:5001/healthz"
# Lidarr appends /{route} to metadataSource : le slash final est requis.
const target = "http://localhost:5001/"
const tags = "allFiles"

def fail [msg: string] {
    print --stderr $msg
    exit 1
}

def get_api [key: string, timeout: duration] {
    try {
        http get --max-time $timeout --headers { "X-Api-Key": $key } $api
    } catch {
        fail "API Lidarr injoignable"
    }
}

if not ($cfg | path exists) {
    fail "config.xml pas encore écrit par Lidarr"
}

let keys = open --raw $cfg | parse --regex '<ApiKey>(?<key>[^<]*)</ApiKey>'

let key = (
    if ($keys | is-empty) { "" } else {
        $keys | get key | first
    }
)
if $key == "" {
    fail $"clé API introuvable dans ($cfg)"
}

let current = (get_api $key 10sec)
let cur_source = $current.metadataSource? | default ""
let cur_tags = $current.writeAudioTags? | default ""
let cur_embed = $current.embedCoverArt? | default false

if $cur_source == $target and $cur_tags == $tags and $cur_embed == true {
    print "config metadata déjà conforme (source, writeAudioTags, embedCoverArt)"
    exit 0
}

# Ne bascule la source que si le provider répond : sinon on laisserait Lidarr
# sur un metadataSource injoignable si le conteneur est en échec. Les autres
# réglages n'en dépendent pas.
if $cur_source != $target {
    try {
        http get --max-time 5sec $healthz | ignore
    } catch {
        fail "metadata-provider pas prêt (healthz KO)"
    }
}

let updated = (
    $current
    | upsert metadataSource $target
    | upsert writeAudioTags $tags
    | upsert embedCoverArt true
)
try {
    http put --max-time 30sec --content-type application/json --headers { "X-Api-Key": $key } $api $updated | ignore
} catch {
    fail "PUT refusé par Lidarr"
}

let verify = (get_api $key 10sec)
let v_source = $verify.metadataSource? | default ""
let v_tags = $verify.writeAudioTags? | default ""
let v_embed = $verify.embedCoverArt? | default false
if $v_source == $target and $v_tags == $tags and $v_embed == true {
    print $"Lidarr : source=($target), writeAudioTags=($tags), embedCoverArt=true"
} else {
    print $"la config n'a pas pris : source=($v_source) tags=($v_tags) embed=($v_embed)"
    exit 1
}
