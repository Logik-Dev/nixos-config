//! État vivant (phase 4) : `systemctl is-active` par subprocess (zéro crate,
//! lecture seule) et sonde blackbox `probe_success` via l'API Prometheus
//! (client HTTP minimal sur loopback, pas de TLS).

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::Command;
use std::time::Duration;

use lab_core::facts::Facts;

#[derive(Debug, Clone, Default)]
pub struct ServiceStatus {
    pub systemd_active: Option<bool>,
    pub probe_success: Option<bool>,
}

/// État brut d'une unité pour `/actions` (`ActiveState`/`SubState`) : les
/// unités oneshot passent par `activating` pendant leur exécution, que
/// `is-active` écrase en un vague « est actif ou non ».
#[derive(Debug, Clone, Default)]
pub struct UnitState {
    pub active_state: String,
    pub sub_state: String,
}

/// Un `systemctl show` par action déclarée (3 en pratique) : c'est la page qui
/// décide de la fraîcheur, comme pour `/services`.
pub fn collect_actions(facts: &Facts) -> BTreeMap<String, UnitState> {
    let systemctl = std::env::var("LAB_DOC_SYSTEMCTL").unwrap_or_else(|_| "systemctl".to_string());
    facts
        .actions
        .iter()
        .map(|(name, action)| {
            (
                name.clone(),
                unit_state(&systemctl, &action.unit).unwrap_or_default(),
            )
        })
        .collect()
}

/// `systemctl show --property=ActiveState --property=SubState <unité>` : on
/// parse ligne à ligne (`Clé=Valeur`) car l'ordre de sortie de systemd n'est
/// pas celui des options de la ligne de commande.
fn unit_state(systemctl: &str, unit: &str) -> Option<UnitState> {
    let output = Command::new(systemctl)
        .args([
            "show",
            "--property=ActiveState",
            "--property=SubState",
            unit,
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_show_output(&String::from_utf8_lossy(&output.stdout))
}

fn parse_show_output(text: &str) -> Option<UnitState> {
    let mut state = UnitState::default();
    for line in text.lines() {
        match line.split_once('=') {
            Some(("ActiveState", value)) => state.active_state = value.to_string(),
            Some(("SubState", value)) => state.sub_state = value.to_string(),
            _ => {}
        }
    }
    if state.active_state.is_empty() {
        None
    } else {
        Some(state)
    }
}

pub fn collect(facts: &Facts) -> BTreeMap<String, ServiceStatus> {
    let systemctl = std::env::var("LAB_DOC_SYSTEMCTL").unwrap_or_else(|_| "systemctl".to_string());
    let prometheus = std::env::var("LAB_DOC_PROMETHEUS_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:9090".to_string());
    let domain = facts
        .constants
        .get("domain")
        .and_then(|value| value.as_str())
        .unwrap_or("");

    let mut statuses = BTreeMap::new();
    for (name, service) in &facts.services {
        let mut status = ServiceStatus::default();
        if let Some(health) = &service.health {
            status.systemd_active = systemctl_is_active(&systemctl, &health.unit);
        }
        if service.port.is_some() && !domain.is_empty() {
            // La config blackbox relabelle le nom de service dans `service`
            // (`service="seerr"`), l'`instance` restant l'exporteur local.
            status.probe_success = probe_success(&prometheus, name);
        }
        statuses.insert(name.clone(), status);
    }
    statuses
}

fn systemctl_is_active(systemctl: &str, unit: &str) -> Option<bool> {
    let output = Command::new(systemctl)
        .args(["is-active", unit])
        .output()
        .ok()?;
    match String::from_utf8_lossy(&output.stdout).trim() {
        "active" => Some(true),
        "inactive" | "failed" | "deactivating" | "activating" | "reloading" => Some(false),
        _ => None,
    }
}

fn probe_success(prometheus: &str, service: &str) -> Option<bool> {
    let query = format!("probe_success{{service=\"{service}\"}}");
    let body = http_get(
        prometheus,
        &format!("/api/v1/query?query={}", urlencode(&query)),
    )
    .ok()?;
    let json: serde_json::Value = serde_json::from_str(&body).ok()?;
    let value = json.pointer("/data/result/0/value/1")?.as_str()?;
    Some(value == "1")
}

fn urlencode(input: &str) -> String {
    let mut out = String::new();
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// GET HTTP/1.1 minimal (loopback, clair) : évite une dépendance client HTTP.
fn http_get(base: &str, path: &str) -> Result<String, String> {
    let rest = base
        .strip_prefix("http://")
        .ok_or_else(|| format!("URL sans http:// : {base}"))?;
    let host_port = rest.split('/').next().ok_or("hôte manquant")?;
    let (host, port) = match host_port.split_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().map_err(|e| e.to_string())?),
        None => (host_port, 80),
    };
    let socket_addr = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("résolution {host}:{port} : {e}"))?
        .next()
        .ok_or("aucune adresse résolue")?;
    let mut stream = TcpStream::connect_timeout(&socket_addr, Duration::from_secs(2))
        .map_err(|e| format!("connexion {socket_addr} : {e}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .map_err(|e| format!("timeout : {e}"))?;
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .map_err(|e| format!("écriture : {e}"))?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|e| format!("lecture : {e}"))?;
    let (_, body) = response
        .split_once("\r\n\r\n")
        .ok_or_else(|| format!("réponse sans corps : {response:?}"))?;
    Ok(body.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urlencode_escapes_promql() {
        assert_eq!(
            urlencode("probe_success{instance=\"https://lab.hyper.logikdev.fr\"}"),
            "probe_success%7Binstance%3D%22https%3A%2F%2Flab.hyper.logikdev.fr%22%7D"
        );
    }

    #[test]
    fn http_get_reads_a_stub_response() {
        // Stub TcpListener (zéro dépendance), comme les tests du crate
        // homelab-tools — attention au O_NONBLOCK hérité sur Darwin, cf.
        // AGENTS.md. On lit jusqu'à la fin des en-têtes et on draine avant de
        // fermer, sinon la fermeture avec des octets non lus envoie un RST.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_nonblocking(false).unwrap();
            let mut request = Vec::new();
            let mut chunk = [0u8; 512];
            while let Ok(n) = socket.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..n]);
                if request.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                .unwrap();
            socket.shutdown(std::net::Shutdown::Write).unwrap();
            let mut sink = [0u8; 256];
            while let Ok(n) = socket.read(&mut sink) {
                if n == 0 {
                    break;
                }
            }
        });
        let body = http_get(&format!("http://{addr}"), "/api/v1/query?query=x")
            .unwrap_or_else(|e| panic!("http_get: {e}"));
        assert_eq!(body, "{}");
        handle.join().unwrap();
    }

    #[test]
    fn systemctl_reports_unknown_units() {
        // Un binaire inexistant ne doit pas paniquer : statut inconnu.
        assert_eq!(
            systemctl_is_active("/nonexistent/systemctl", "x.service"),
            None
        );
    }

    #[test]
    fn unit_state_parses_show_output() {
        let state = parse_show_output("ActiveState=activating\nSubState=start\n").unwrap();
        assert_eq!(state.active_state, "activating");
        assert_eq!(state.sub_state, "start");
        assert!(parse_show_output("garbage").is_none());
        assert!(unit_state("/nonexistent/systemctl", "x.service").is_none());
    }
}
