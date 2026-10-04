# MON-11 — relevé des clients MQTT connectés (portage du bash en Nushell).
#
# Même logique et mêmes octets de sortie que le script d'origine : `ss` liste
# les sockets établies vers le courtier, `/proc/<pid>/cgroup` identifie l'unité
# systemd, et le .prom est écrit atomiquement. Un process qui disparaît entre
# `ss` et la lecture de son cgroup ne doit pas tuer le relevé : d'où `complete`
# et `try` autour des appels fragiles. Le seul échec qui doit faire échouer
# l'unité est celui de l'écriture finale (équivalent du `set +e` bash dont la
# dernière commande remontait l'exit code de `mv`).

const dir = "/var/lib/node-exporter-textfile"
const file = $"($dir)/mqtt-clients.prom"

# Liste injectée par le module Nix (`MQTT_EXPECTED_UNITS`, séparée par espaces) :
# c'est une *absence* qu'on veut détecter, donc la liste est explicite.
let expected = (
  $env.MQTT_EXPECTED_UNITS? | default "" | split row " " | where {|s| $s != "" }
)

# Unité systemd propriétaire d'un pid, via son cgroup (`0::/system.slice/x.service`).
# null si le process a disparu ou n'appartient à aucun service.
def service_unit [pid: int] {
    try {
        open --raw $"/proc/($pid)/cgroup"
        | parse --regex '(?<unit>[^/]+\.service)'
        | get unit
        | first
    } catch { null }
}

# Unités qui détiennent une socket établie vers le courtier, dédupliquées.
def connected_units [] {
    ^ss -tnpH state established '( dport = :1883 )'
    | complete
    | get stdout
    | parse --regex 'pid=(?<pid>[0-9]+)'
    | get pid
    | uniq
    | each {|pid| service_unit ($pid | into int) }
    | compact
    | uniq
}

# Total côté serveur : compte aussi les clients *non* attendus, ce que la jauge
# par client ne peut pas faire par construction.
def connection_count [] {
    ^ss -tnH state established '( sport = :1883 )'
    | complete
    | get stdout
    | lines
    | where {|line| $line != "" }
    | length
}

let connected = (connected_units)
let total = (connection_count)

let ts = (
    ^date +%s
    | complete
    | get stdout
    | str trim
)

let client_lines = (
  $expected | each { |unit|
    let value = if ($connected | any {|c| $c == $unit }) { "1" } else { "0" }
    $"mqtt_client_connected{client=\"($unit)\"} ($value)"
  }
)

# Témoin de fraîcheur, même idiome que vpn_monitor_timestamp_seconds : le
# collecteur textfile sert un .prom indéfiniment, donc sans cet horodatage un
# relevé mort laisserait des valeurs figées qui *paraissent* saines.
let prom = (
  [
    "# HELP mqtt_client_connected Whether an expected MQTT client currently holds a connection to the broker."
    "# TYPE mqtt_client_connected gauge"
  ]
  | append $client_lines
  | append [
    "# HELP mqtt_clients_total Established connections to the broker, expected or not."
    "# TYPE mqtt_clients_total gauge"
    $"mqtt_clients_total ($total)"
    "# HELP mqtt_monitor_timestamp_seconds Unix time of the last successful MQTT client survey."
    "# TYPE mqtt_monitor_timestamp_seconds gauge"
    $"mqtt_monitor_timestamp_seconds ($ts)"
  ]
  | str join (char nl)
) + (char nl)

let tmp = $"($file).tmp"
$prom | save --raw --force $tmp
let moved = (^mv -f $tmp $file | complete)
exit $moved.exit_code
