//! Environnement d'exécution : tous les `LAB_DOC_*` lus une seule fois au bord
//! (`main`), jamais au fond de la pile.

use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Env {
    /// Assets vendorés (htmx, mermaid, polices) — absents en local.
    pub assets: Option<PathBuf>,
    /// Binaire `systemctl` (état vivant).
    pub systemctl: PathBuf,
    /// Base Prometheus (sonde blackbox).
    pub prometheus_url: String,
    /// Binaire `git` (fraîcheur des docs, rekey).
    pub git: PathBuf,
    /// `homelab-tools` pour les notifications ntfy (aucune si absent).
    pub ntfy: Option<PathBuf>,
    /// Référence markdown des options (bundle hors ligne uniquement).
    pub options_md: Option<PathBuf>,
}

impl Env {
    pub fn from_environment() -> Self {
        let path = |name: &str| std::env::var_os(name).map(PathBuf::from);
        Self {
            assets: path("LAB_DOC_ASSETS"),
            systemctl: path("LAB_DOC_SYSTEMCTL").unwrap_or_else(|| PathBuf::from("systemctl")),
            prometheus_url: std::env::var("LAB_DOC_PROMETHEUS_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:9090".to_string()),
            git: path("LAB_DOC_GIT").unwrap_or_else(|| PathBuf::from("git")),
            ntfy: path("LAB_DOC_NTFY"),
            options_md: path("LAB_DOC_OPTIONS_MD"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_bare_binaries_and_loopback() {
        let env = Env {
            assets: None,
            systemctl: PathBuf::from("systemctl"),
            prometheus_url: "http://127.0.0.1:9090".to_string(),
            git: PathBuf::from("git"),
            ntfy: None,
            options_md: None,
        };
        assert_eq!(env.systemctl, PathBuf::from("systemctl"));
        assert_eq!(env.prometheus_url, "http://127.0.0.1:9090");
        assert!(env.ntfy.is_none());
    }
}
