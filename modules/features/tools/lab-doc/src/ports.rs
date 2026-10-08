//! Ports (effets de bord) : les traits que le noyau reçoit du bord, avec une
//! implémentation réelle par port. Les tests fournissent des stubs de quelques
//! lignes — plus de serveur TCP factice ni de binaire inexistant.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::status::UnitState;

/// État et contrôle des unités systemd (`is-active`, `show`, `start`).
pub trait SystemCtl: Send + Sync {
    fn is_active(&self, unit: &str) -> Option<bool>;
    fn show(&self, unit: &str) -> Option<UnitState>;
    fn start(&self, unit: &str) -> Result<(), StartError>;
}

/// Échec de `systemctl start` : réponse en échec, ou binaire inutilisable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    Refused(String),
    Spawn(String),
}

/// Sondes blackbox : une seule requête Prometheus pour tous les services.
pub trait Probe: Send + Sync {
    /// `service` → `probe_success` (vide si Prometheus est injoignable).
    fn success_all(&self) -> BTreeMap<String, bool>;
}

/// Dernier commit touchant un chemin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub date: String,
    pub epoch: i64,
}

pub trait Git: Send + Sync {
    /// Dernier commit touchant `rel`, relatif au dépôt `repo`.
    fn last_commit(&self, repo: &Path, rel: &str) -> Option<Commit>;
}

/// Notification ntfy (best-effort, jamais bloquante).
pub trait Notify: Send + Sync {
    fn publish(&self, title: &str, body: &str);
}

/// Trace d'audit append-only (journald, root-owned).
pub trait Auditor: Send + Sync {
    fn audit(&self, line: &str);
}

pub struct RealSystemCtl {
    pub bin: PathBuf,
}

impl SystemCtl for RealSystemCtl {
    fn is_active(&self, unit: &str) -> Option<bool> {
        let output = Command::new(&self.bin)
            .args(["is-active", unit])
            .output()
            .ok()?;
        match String::from_utf8_lossy(&output.stdout).trim() {
            "active" => Some(true),
            "inactive" | "failed" | "deactivating" | "activating" | "reloading" => Some(false),
            _ => None,
        }
    }

    fn show(&self, unit: &str) -> Option<UnitState> {
        let output = Command::new(&self.bin)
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
        crate::status::parse_show_output(&String::from_utf8_lossy(&output.stdout))
    }

    fn start(&self, unit: &str) -> Result<(), StartError> {
        let output = Command::new(&self.bin)
            .args(["--no-ask-password", "--no-block", "start", unit])
            .output()
            .map_err(|err| StartError::Spawn(err.to_string()))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(StartError::Refused(crate::http::first_line(
                &String::from_utf8_lossy(&output.stderr),
            )))
        }
    }
}

pub struct PrometheusProbe {
    pub base: String,
}

impl Probe for PrometheusProbe {
    fn success_all(&self) -> BTreeMap<String, bool> {
        let Some(body) = http_get(&self.base, "/api/v1/query?query=probe_success").ok() else {
            return BTreeMap::new();
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&body) else {
            return BTreeMap::new();
        };
        let mut out = BTreeMap::new();
        let Some(results) = json
            .pointer("/data/result")
            .and_then(|value| value.as_array())
        else {
            return out;
        };
        for result in results {
            let Some(service) = result
                .pointer("/metric/service")
                .and_then(|value| value.as_str())
            else {
                continue;
            };
            let value = result.pointer("/value/1").and_then(|value| value.as_str());
            out.insert(service.to_string(), value == Some("1"));
        }
        out
    }
}

pub struct CliGit {
    pub bin: PathBuf,
}

impl Git for CliGit {
    fn last_commit(&self, repo: &Path, rel: &str) -> Option<Commit> {
        let output = Command::new(&self.bin)
            .current_dir(repo)
            .args(["log", "-1", "--format=%cs%x00%ct", "--", rel])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        parse_commit(&String::from_utf8_lossy(&output.stdout))
    }
}

fn parse_commit(text: &str) -> Option<Commit> {
    let (date, epoch) = text.trim().split_once('\0')?;
    if date.is_empty() {
        return None;
    }
    Some(Commit {
        date: date.to_string(),
        epoch: epoch.trim().parse().ok()?,
    })
}

pub struct Ntfy {
    pub bin: PathBuf,
}

impl Notify for Ntfy {
    fn publish(&self, title: &str, body: &str) {
        let bin = self.bin.clone();
        let title = title.to_string();
        let body = body.to_string();
        std::thread::spawn(move || {
            let Ok(mut child) = Command::new(bin)
                .args([
                    "ntfy",
                    "publish",
                    "--topic",
                    "homelab-alerts",
                    "--title",
                    &title,
                    "--tags",
                    "robot",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            else {
                return;
            };
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(body.as_bytes());
            }
            let _ = child.wait();
        });
    }
}

pub struct NoopNotify;

impl Notify for NoopNotify {
    fn publish(&self, _title: &str, _body: &str) {}
}

pub struct JournalAuditor;

impl Auditor for JournalAuditor {
    fn audit(&self, line: &str) {
        eprintln!("{line}");
    }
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
pub(crate) mod fakes {
    use super::*;

    pub struct NoopGit;

    impl Git for NoopGit {
        fn last_commit(&self, _repo: &Path, _rel: &str) -> Option<Commit> {
            None
        }
    }

    pub static NOOP_GIT: NoopGit = NoopGit;

    pub struct NoopSystemCtl;

    impl SystemCtl for NoopSystemCtl {
        fn is_active(&self, _unit: &str) -> Option<bool> {
            None
        }

        fn show(&self, _unit: &str) -> Option<UnitState> {
            None
        }

        fn start(&self, _unit: &str) -> Result<(), StartError> {
            Ok(())
        }
    }

    pub struct NoopProbe;

    impl Probe for NoopProbe {
        fn success_all(&self) -> BTreeMap<String, bool> {
            BTreeMap::new()
        }
    }

    pub struct NoopAuditor;

    impl Auditor for NoopAuditor {
        fn audit(&self, _line: &str) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_commit_splits_date_and_epoch() {
        assert_eq!(
            parse_commit("2026-10-01\01756500000\n"),
            Some(Commit {
                date: "2026-10-01".to_string(),
                epoch: 1_756_500_000,
            })
        );
        assert_eq!(parse_commit(""), None);
        assert_eq!(parse_commit("2026-10-01\n"), None);
        assert_eq!(parse_commit("2026-10-01\0pas-un-entier"), None);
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
}
