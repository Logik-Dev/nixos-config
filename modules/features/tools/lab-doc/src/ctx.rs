//! Contexte de rendu : tout ce qu'une page peut lire, et rien d'autre.
//! `live: None` = bundle hors ligne : aucun effet de bord ne peut être appelé.
//! Les données coûteuses (audit, fraîcheur, génération précédente, états) sont
//! chargées paresseusement : une route qui n'en a pas besoin ne les paie pas.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use lab_core::facts::Facts;
use lab_core::markdown::Nav;
use maud::{Markup, html};

use crate::audit::{self, AuditItem, DocFreshness};
use crate::ports::{Auditor, Git, Notify, Probe, SystemCtl};
use crate::session::{Cooldowns, Sessions};
use crate::status::{self, ServiceStatus, StatusCache, UnitState};

/// Capacités vivantes : absentes du rendu statique, c'est *ça* qui désactive
/// les boutons d'action et l'état systemd — pas un `bool` passé de main en main.
pub struct Live<'a> {
    pub systemctl: &'a dyn SystemCtl,
    pub probe: &'a dyn Probe,
    pub notify: &'a dyn Notify,
    pub auditor: &'a dyn Auditor,
    pub sessions: &'a Sessions,
    pub cooldowns: &'a Cooldowns,
}

pub struct Ctx<'a> {
    pub docs: &'a Path,
    pub repo: Option<&'a Path>,
    pub nav: &'a Nav,
    pub facts: Option<&'a Facts>,
    pub git: &'a dyn Git,
    pub assets: Option<&'a Path>,
    pub live: Option<&'a Live<'a>>,
    /// Query string de la requête (pages `/search`, `/risques`).
    pub query: Option<&'a str>,
    /// Jeton CSRF de session (page `/actions` servie en direct).
    pub csrf: Option<&'a str>,
    options_src: Option<&'a Path>,
    previous_dir: &'a Path,
    status_cache: Option<&'a StatusCache>,
    options: OnceLock<Option<String>>,
    audit: OnceLock<Vec<AuditItem>>,
    freshness: OnceLock<Vec<DocFreshness>>,
    previous: OnceLock<Option<(String, Facts)>>,
    service_statuses: OnceLock<Arc<BTreeMap<String, ServiceStatus>>>,
    unit_states: OnceLock<BTreeMap<String, UnitState>>,
}

impl<'a> Ctx<'a> {
    pub fn new(
        docs: &'a Path,
        repo: Option<&'a Path>,
        nav: &'a Nav,
        facts: Option<&'a Facts>,
        git: &'a dyn Git,
    ) -> Self {
        Self {
            docs,
            repo,
            nav,
            facts,
            git,
            assets: None,
            live: None,
            query: None,
            csrf: None,
            options_src: None,
            previous_dir: Path::new("/nix/var/nix/profiles"),
            status_cache: None,
            options: OnceLock::new(),
            audit: OnceLock::new(),
            freshness: OnceLock::new(),
            previous: OnceLock::new(),
            service_statuses: OnceLock::new(),
            unit_states: OnceLock::new(),
        }
    }

    pub fn live(mut self, live: Option<&'a Live<'a>>) -> Self {
        self.live = live;
        self
    }

    pub fn query(mut self, query: Option<&'a str>) -> Self {
        self.query = query;
        self
    }

    pub fn csrf(mut self, csrf: Option<&'a str>) -> Self {
        self.csrf = csrf;
        self
    }

    pub fn assets(mut self, assets: Option<&'a Path>) -> Self {
        self.assets = assets;
        self
    }

    pub fn options(mut self, options_src: Option<&'a Path>) -> Self {
        self.options_src = options_src;
        self
    }

    pub fn previous_dir(mut self, dir: &'a Path) -> Self {
        self.previous_dir = dir;
        self
    }

    pub fn status_cache(mut self, cache: Option<&'a StatusCache>) -> Self {
        self.status_cache = cache;
        self
    }

    /// Les faits, ou le même message d'état vide pour toutes les pages.
    pub fn facts(&self) -> Result<&'a Facts, Markup> {
        match self.facts {
            Some(facts) => Ok(facts),
            None => Err(empty_facts()),
        }
    }

    pub fn facts_opt(&self) -> Option<&'a Facts> {
        self.facts
    }

    /// Rend la page avec les faits, ou l'état vide unique.
    pub fn with_facts(&self, render: impl FnOnce(&'a Facts) -> Markup) -> Markup {
        match self.facts {
            Some(facts) => render(facts),
            None => empty_facts(),
        }
    }

    pub fn domain(&self) -> Option<&'a str> {
        self.facts?.domain()
    }

    pub fn query_param(&self, key: &str) -> String {
        crate::http::query_param(self.query, key)
    }

    pub fn options_md(&self) -> Option<&str> {
        self.options
            .get_or_init(|| {
                self.options_src
                    .and_then(|path| std::fs::read_to_string(path).ok())
            })
            .as_deref()
    }

    pub fn audit(&self) -> &[AuditItem] {
        self.audit.get_or_init(|| {
            std::fs::read_to_string(self.docs.join("audit-2026-09.md"))
                .map(|text| audit::parse_audit(&text))
                .unwrap_or_default()
        })
    }

    pub fn freshness(&self) -> &[DocFreshness] {
        self.freshness.get_or_init(|| {
            self.repo
                .map(|repo| audit::freshness(repo, self.docs, self.git))
                .unwrap_or_default()
        })
    }

    pub fn previous(&self) -> Option<(&str, &Facts)> {
        self.previous
            .get_or_init(|| previous_generation_facts(self.previous_dir))
            .as_ref()
            .map(|(label, facts)| (label.as_str(), facts))
    }

    pub fn service_statuses(&self) -> &BTreeMap<String, ServiceStatus> {
        self.service_statuses.get_or_init(|| {
            let collect = || match (self.facts, self.live) {
                (Some(facts), Some(live)) => {
                    status::collect(facts, live.systemctl, live.probe, self.domain())
                }
                _ => BTreeMap::new(),
            };
            match self.status_cache {
                Some(cache) => cache.get_or_collect(collect),
                None => Arc::new(collect()),
            }
        })
    }

    pub fn unit_states(&self) -> &BTreeMap<String, UnitState> {
        self.unit_states
            .get_or_init(|| match (self.facts, self.live) {
                (Some(facts), Some(live)) => status::collect_actions(facts, live.systemctl),
                _ => BTreeMap::new(),
            })
    }
}

fn empty_facts() -> Markup {
    html! { div.empty-state { "Aucun fichier de faits chargé." } }
}

/// Avant-dernière génération NixOS qui porte un `facts.json`
/// (`/nix/var/nix/profiles/system-<n>-link/etc/homelab/facts.json`). La
/// génération active est lue sur le lien `system` : après un rollback, « la
/// plus récente » n'est pas forcément l'active.
fn previous_generation_facts(profiles: &Path) -> Option<(String, Facts)> {
    let entries = std::fs::read_dir(profiles).ok()?;
    let mut generations: Vec<(u64, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if let Some(number) = name
            .strip_prefix("system-")
            .and_then(|rest| rest.strip_suffix("-link"))
            .and_then(|number| number.parse::<u64>().ok())
        {
            let facts = entry.path().join("etc/homelab/facts.json");
            if facts.is_file() {
                generations.push((number, facts));
            }
        }
    }
    generations.sort_by_key(|(number, _)| *number);
    let (number, path) = match current_generation(profiles) {
        Some(current) => generations
            .iter()
            .rev()
            .find(|(number, _)| *number < current)?,
        None => generations.iter().rev().nth(1)?,
    };
    let facts = Facts::from_json(&std::fs::read_to_string(path).ok()?).ok()?;
    Some((format!("system-{number}"), facts))
}

/// Numéro de la génération active (`system` → `system-<n>-link`).
fn current_generation(profiles: &Path) -> Option<u64> {
    let target = std::fs::read_link(profiles.join("system")).ok()?;
    let name = target.file_name()?.to_str()?;
    name.strip_prefix("system-")?
        .strip_suffix("-link")?
        .parse::<u64>()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::fakes::NoopGit;

    fn write_generation(profiles: &Path, number: u64, schema: u32) {
        let etc = profiles
            .join(format!("system-{number}-link"))
            .join("etc/homelab");
        std::fs::create_dir_all(&etc).unwrap();
        std::fs::write(
            etc.join("facts.json"),
            format!(r#"{{"schema":{schema},"host":"hyper"}}"#),
        )
        .unwrap();
    }

    #[test]
    fn previous_generation_returns_the_second_newest() {
        let profiles = std::env::temp_dir().join(format!("lab-doc-prof-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&profiles);
        write_generation(&profiles, 41, 1);
        write_generation(&profiles, 43, 1);
        // La 42 n'a pas de facts.json : elle ne compte pas.
        std::fs::create_dir_all(profiles.join("system-42-link")).unwrap();

        let (label, facts) = previous_generation_facts(&profiles).expect("génération");
        assert_eq!(label, "system-41");
        assert_eq!(facts.host, "hyper");
        let _ = std::fs::remove_dir_all(&profiles);
    }

    #[cfg(unix)]
    #[test]
    fn previous_generation_follows_the_active_link() {
        use std::os::unix::fs::symlink;

        let profiles =
            std::env::temp_dir().join(format!("lab-doc-prof-actif-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&profiles);
        write_generation(&profiles, 41, 1);
        write_generation(&profiles, 43, 1);
        symlink("system-43-link", profiles.join("system")).unwrap();
        assert_eq!(
            previous_generation_facts(&profiles).expect("précédente").0,
            "system-41"
        );

        // Rollback : l'active est la 41, aucune génération antérieure avec faits.
        std::fs::remove_file(profiles.join("system")).unwrap();
        symlink("system-41-link", profiles.join("system")).unwrap();
        assert!(previous_generation_facts(&profiles).is_none());
        let _ = std::fs::remove_dir_all(&profiles);
    }

    #[test]
    fn previous_generation_is_none_without_history() {
        let profiles =
            std::env::temp_dir().join(format!("lab-doc-prof-vide-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&profiles);
        std::fs::create_dir_all(&profiles).unwrap();
        assert!(previous_generation_facts(&profiles).is_none());
        let _ = std::fs::remove_dir_all(&profiles);
    }

    #[test]
    fn empty_ctx_renders_the_single_empty_state() {
        let nav = Nav::default();
        let ctx = Ctx::new(Path::new("."), None, &nav, None, &NoopGit);
        assert!(ctx.facts().is_err());
        assert!(ctx.facts_opt().is_none());
        assert!(ctx.domain().is_none());
        assert!(
            ctx.with_facts(|_| html! {})
                .into_string()
                .contains("Aucun fichier")
        );
    }
}
