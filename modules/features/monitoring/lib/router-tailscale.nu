# État du nœud Tailscale du routeur EdgeOS, vu depuis hyper.
#
# Le routeur n'expose ni node_exporter ni blackbox joignable : les ACL Tailscale
# bloquent le trafic direct hyper -> router (443 et même ICMP), alors que
# `tailscaled` sur hyper connaît l'état du pair. On publie donc cet état dans le
# textfile collector, avec un horodatage de fraîcheur (même idiome que
# vpn_monitor_timestamp_seconds).

let dir = $env.ROUTER_TAILSCALE_DIR? | default "/var/lib/node-exporter-textfile"
let file = $"($dir)/router-tailscale.prom"
let res = (^tailscale status --json | complete)
if $res.exit_code != 0 {
    error make {msg: $"tailscale status --json failed: ($res.stderr)"}
}

let status = $res.stdout | from json
let peers = $status.Peer | default {} | values
let peer = $peers | where HostName == "router" | first

let online = if $peer == null {
    0
} else if $peer.Online == true {
    1
} else {
    0
}

let ts = (
    ^date +%s
    | complete
    | get stdout
    | str trim
)

let prom = (
    [
        "# HELP router_tailscale_online Whether the EdgeOS router peer is online in the tailnet."
        "# TYPE router_tailscale_online gauge"
        $"router_tailscale_online{host=\"router\"} ($online)"
        "# HELP router_tailscale_monitor_timestamp_seconds Unix time of the last successful router peer survey."
        "# TYPE router_tailscale_monitor_timestamp_seconds gauge"
        $"router_tailscale_monitor_timestamp_seconds ($ts)"
    ]
    | str join (char nl)
) + (char nl)

let tmp = $"($file).tmp"
$prom | save --raw --force $tmp
let moved = (^mv -f $tmp $file | complete)
exit $moved.exit_code
