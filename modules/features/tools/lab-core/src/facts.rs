//! Faits produits par Nix (`environment.etc."homelab/facts.json"`).
//!
//! Le schéma est volontairement tolérant : tous les champs OS-spécifiques sont
//! optionnels et `#[serde(default)]`, car le fichier est produit par deux
//! modules (`nixos` et `darwin`) et doit rester lisible pendant qu'il évolue.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer};

/// Schéma attendu par ce binaire : un `facts.json` plus récent reste lisible
/// (les champs inconnus sont ignorés) mais ne doit pas servir à un diff.
pub const CURRENT_SCHEMA: u32 = 1;

/// Couverture d'un état ou d'un mount par les `backups.sources`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Coverage {
    Full,
    Partial,
    None,
    /// Statut absent ou inconnu : jamais confondu avec « non couvert ».
    #[default]
    Unknown,
}

impl<'de> Deserialize<'de> for Coverage {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "full" => Coverage::Full,
            "partial" => Coverage::Partial,
            "none" => Coverage::None,
            _ => Coverage::Unknown,
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Facts {
    pub schema: u32,
    pub host: String,
    #[serde(default)]
    pub flake_rev: Option<String>,
    /// `constants` du flake (non typé : attrsOf unspecified côté Nix).
    #[serde(default)]
    pub constants: serde_json::Value,
    /// Routes Traefik, par clé de service (nixos uniquement).
    #[serde(default)]
    pub services: BTreeMap<String, Service>,
    #[serde(default)]
    pub nixos_version: Option<String>,
    #[serde(default)]
    pub nix_version: Option<String>,
    #[serde(default)]
    pub timers: BTreeMap<String, Timer>,
    /// Règles Prometheus aplaties (pages d'alerte de lab-doc).
    #[serde(default)]
    pub alerts: Vec<Alert>,
    #[serde(default)]
    pub secrets: BTreeMap<String, Secret>,
    #[serde(default)]
    pub mounts: Vec<Mount>,
    #[serde(default)]
    pub firewall: Option<Firewall>,
    /// Agents launchd bruts (darwin uniquement).
    #[serde(default)]
    pub launchd: Option<serde_json::Value>,
    /// Casks/brews bruts (darwin uniquement).
    #[serde(default)]
    pub homebrew: Option<serde_json::Value>,
    /// Couverture de sauvegarde : mounts + StateDirectory vs paths restic.
    #[serde(default)]
    pub backup_coverage: Option<BackupCoverage>,
    /// Services isolés dans le network namespace VPN (nixos, si activé).
    #[serde(default)]
    pub vpn: Option<Vpn>,
    /// Bases PostgreSQL (page graphe).
    #[serde(default)]
    pub postgresql: Option<Postgres>,
    /// Pouvoir exposé par l'UI (phase 6) : `lab.actions` sérialisé.
    #[serde(default)]
    pub actions: BTreeMap<String, Action>,
}

/// Une action de l'UI lab-doc : exactement une unité systemd démarrable.
#[derive(Debug, Clone, Deserialize)]
pub struct Action {
    pub unit: String,
    #[serde(default)]
    pub confirm: bool,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Vpn {
    pub namespace: String,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub services: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Postgres {
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub databases: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupCoverage {
    #[serde(default)]
    pub sources: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub state_dirs: Vec<CoverageEntry>,
    #[serde(default)]
    pub mounts: Vec<MountCoverage>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverageEntry {
    pub path: String,
    #[serde(default)]
    pub units: Vec<String>,
    #[serde(default)]
    pub status: Coverage,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MountCoverage {
    pub mount_point: String,
    #[serde(default)]
    pub status: Coverage,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Service {
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub protocol: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub enable_authelia: bool,
    /// Référence documentaire (obligatoire côté config depuis la phase 3).
    #[serde(default)]
    pub doc: Option<Doc>,
    /// Unité systemd qui porte le service (phase 4, état vivant).
    #[serde(default)]
    pub health: Option<Health>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Health {
    pub unit: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Doc {
    pub path: String,
    pub anchor: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Timer {
    /// systemd accepte une chaîne, une liste, ou rien (`null`).
    #[serde(default, rename = "OnCalendar")]
    pub on_calendar: Option<serde_json::Value>,
    #[serde(default)]
    pub unit: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Alert {
    pub alert: String,
    #[serde(default)]
    pub expr: String,
    #[serde(default, rename = "for")]
    pub for_seconds: Option<String>,
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    #[serde(default)]
    pub annotations: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Secret {
    pub path: String,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub rekey_file: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mount {
    pub mount_point: String,
    pub device: String,
    pub fs_type: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Firewall {
    #[serde(default)]
    pub allowed_tcp_ports: Vec<u16>,
    #[serde(default)]
    pub allowed_udp_ports: Vec<u16>,
}

impl Facts {
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    /// Version de l'OS telle que déclarée par l'hôte (nixos ou darwin).
    pub fn os_version(&self) -> Option<&str> {
        self.nixos_version
            .as_deref()
            .or(self.nix_version.as_deref())
    }

    /// Domaine public des routes (`constants.domain`).
    pub fn domain(&self) -> Option<&str> {
        self.constants
            .get("domain")
            .and_then(|value| value.as_str())
    }

    /// URL publique d'un service (`<nom>.<hôte>.<domaine>`).
    pub fn service_url(&self, name: &str) -> Option<String> {
        Some(format!("https://{name}.{}.{}", self.host, self.domain()?))
    }

    /// Tableau de bord Grafana de l'hôte.
    pub fn grafana_url(&self) -> Option<String> {
        Some(format!(
            "https://grafana.{}.{}/d/homelab/homelab?from=now-24h&to=now&kiosk",
            self.host,
            self.domain()?
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_minimal_nixos_facts_file() {
        let facts = Facts::from_json(
            r#"{
              "schema": 1,
              "host": "hyper",
              "flakeRev": "abc-dirty",
              "constants": {"domain": "example.org"},
              "services": {
                "jellyfin": {
                  "port": 8096,
                  "enableAuthelia": false,
                  "category": "Médias",
                  "doc": {"path": "services.md", "anchor": "services-exposes"}
                }
              },
              "timers": {"fstrim": {"OnCalendar": ["", "weekly"], "unit": ["timers.target"]}},
              "secrets": {"mqtt": {"path": "/run/agenix/mqtt", "owner": "mosquitto", "mode": "0400"}},
              "mounts": [{"mountPoint": "/", "device": "/dev/vg/root", "fsType": "ext4"}],
              "firewall": {"allowedTCPPorts": [22], "allowedUDPPorts": []}
            }"#,
        )
        .expect("facts valides");

        assert_eq!(facts.host, "hyper");
        assert_eq!(facts.os_version(), None);
        let jellyfin = &facts.services["jellyfin"];
        assert_eq!(jellyfin.port, Some(8096));
        assert_eq!(jellyfin.doc.as_ref().unwrap().path, "services.md");
        assert_eq!(
            facts.timers["fstrim"].on_calendar.as_ref().unwrap(),
            &serde_json::json!(["", "weekly"])
        );
    }

    #[test]
    fn reads_actions_with_confirm_flag() {
        let facts = Facts::from_json(
            r#"{
              "schema": 1,
              "host": "hyper",
              "actions": {
                "musique-prepare": {
                  "unit": "musique-prepare.service",
                  "confirm": false,
                  "description": "Découpe et met en file."
                },
                "gmail-cleanup": { "unit": "gmail-cleanup.service", "confirm": true, "description": "Nettoyage Gmail." }
              }
            }"#,
        )
        .expect("facts avec actions");

        assert_eq!(facts.actions.len(), 2);
        assert_eq!(
            facts.actions["musique-prepare"].unit,
            "musique-prepare.service"
        );
        assert!(!facts.actions["musique-prepare"].confirm);
        assert!(facts.actions["gmail-cleanup"].confirm);
    }

    #[test]
    fn coverage_statuses_are_typed_and_unknown_is_tolerated() {
        let facts = Facts::from_json(
            r#"{"schema":1,"host":"hyper","backupCoverage":{
                 "stateDirs":[{"path":"/var/lib/a","status":"full"},
                              {"path":"/var/lib/b","status":"bizarre"},
                              {"path":"/var/lib/c"}],
                 "mounts":[{"mountPoint":"/mnt/x","status":"none"}]}}"#,
        )
        .expect("facts");
        let coverage = facts.backup_coverage.expect("couverture");
        assert_eq!(coverage.state_dirs[0].status, Coverage::Full);
        assert_eq!(coverage.state_dirs[1].status, Coverage::Unknown);
        assert_eq!(coverage.state_dirs[2].status, Coverage::Unknown);
        assert_eq!(coverage.mounts[0].status, Coverage::None);
    }

    #[test]
    fn urls_are_derived_from_constants() {
        let facts =
            Facts::from_json(r#"{"schema":1,"host":"hyper","constants":{"domain":"logikdev.fr"}}"#)
                .expect("facts");
        assert_eq!(facts.domain(), Some("logikdev.fr"));
        assert_eq!(
            facts.service_url("jellyfin").as_deref(),
            Some("https://jellyfin.hyper.logikdev.fr")
        );
        assert!(
            facts
                .grafana_url()
                .is_some_and(|url| url.contains("grafana.hyper.logikdev.fr"))
        );

        let sans = Facts::from_json(r#"{"schema":1,"host":"hyper"}"#).expect("facts");
        assert_eq!(sans.service_url("x"), None);
        assert_eq!(sans.grafana_url(), None);
    }

    #[test]
    fn reads_a_darwin_facts_file_without_nixos_fields() {
        let facts = Facts::from_json(
            r#"{
              "schema": 1,
              "host": "m4",
              "nixVersion": "2.34.8",
              "launchd": {"user": {"ollama": {"runAtLoad": true}}},
              "homebrew": {"casks": ["slack"], "brews": ["glow"]}
            }"#,
        )
        .expect("facts darwin valides");

        assert_eq!(facts.host, "m4");
        assert_eq!(facts.os_version(), Some("2.34.8"));
        assert!(facts.services.is_empty());
        assert!(facts.launchd.is_some());
    }
}
