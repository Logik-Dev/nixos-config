---
name: systemd and network forensics
description: Use when a systemd unit misbehaves, a service looks healthy but is not, a boot is degraded, or a VPN/netns listener is unreachable - diagnose before changing config
---

# systemd and network forensics

The repo has a history of **silent failures**: empty `systemctl --failed`,
"active" service that does nothing, frozen metric. Always look for evidence
before concluding.

## 1. Failing unit

```bash
systemctl --failed
systemctl is-system-running            # degraded même sans unité en échec
journalctl -b | grep -i 'ordering cycle'
systemctl show -p Result -p ExecMainStatus <unit>
journalctl -u <unit> -b --no-pager | tail -50
```

- `is-system-running` = `degraded` with `--failed` **empty** → startup job
  deleted by an ordering cycle (lived through on `wireguard-wg0`).
- `start-limit-hit`: `StartLimitBurst` counts **all** starts, including
  successful ones. A 10 min timer = 6/h; a burst of 5 refuses the 6th tick
  without the unit being broken. Size it above (ticks/h + retries).
- `Restart=on-failure` on a job that depends on a service unavailable during
  a switch: wide `StartLimitIntervalSec` window (1 h / 12) rather than a
  crash-loop.

## 2. Metrics collector

- The node_exporter textfile serves a `.prom` **indefinitely**: a crashed
  producer leaves its last values, so `absent()` detects nothing.
  Test **freshness**: `time() - <timestamp written on every run>`.
- NixOS prefixes the `script` with `set -e`: start with **`set +e`** for a
  collector that must run to completion, and avoid `-u` (unbound variable = shell
  death).
- A unit's `path` **replaces** `PATH` (`/run/current-system/sw/bin`
  disappears): every called binary must be listed there, `bash` included.
- A packaged bare script (`writeNuBin`) takes its `PATH` from the wrapper
  (`makeWrapperArgs --prefix PATH`), not from the unit's `path`.

## 3. Network, VPN, netns

```bash
ip netns list
ip netns exec vpn ss -tlnp | grep -E 'wg0|8095|8097'
ip netns exec vpn curl -s https://ifconfig.co/port/<port>
sudo tcpdump -nni management udp port 1637
```

- A service that binds an interface to the tunnel (qBittorrent) must restart
  with `wireguard-wg0`: `partOf` **and** `wantedBy` (both).
- `wg show` counts "sent" bytes even if nothing leaves; the only reliable
  handshake diagnostic is `tcpdump` on `management`.
- The AirVPN port forward requires **public = local = `forwardedPort`**, and the
  check is done **from the netns** (`ip netns exec`), not from the host.
- `NetworkNamespacePath` does not bind-mount `/etc/netns/<ns>/*`: netns services
  have an explicit `BindReadOnlyPaths` on `/etc/resolv.conf`.
- Netns DNS: AirVPN resolver for runtime, AdGuard via the veth
  (`10.200.0.1`) for bootstrap (`wg set … endpoint` must resolve the pool).

## 4. Two verification traps

- `curl` from hyper to its own LAN IP goes through `lo` and proves **nothing**
  about a port being open. Test from another machine or read
  `iptables -S`.
- Traefik only listens on `192.168.10.100`: `https://127.0.0.1` returns `000`
  without anything being broken.

## 5. Conclude

Always produce **fresh evidence** (command output, metric, log line) before
saying "fixed". If the evidence is missing, say what is missing.
