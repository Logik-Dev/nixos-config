//! État vivant (phase 4) : collecte via les ports `SystemCtl` et `Probe` —
//! plus aucun accès direct à systemctl ni à Prometheus ici.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lab_core::facts::Facts;

use crate::ports::{Probe, SystemCtl};

#[derive(Debug, Clone, Default)]
pub struct ServiceStatus {
    pub systemd_active: Option<bool>,
    pub probe_success: Option<bool>,
}

/// `ActiveState` d'une unité systemd, typé : une valeur inconnue est
/// conservée telle quelle au lieu d'être confondue avec `inactive`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveState {
    Active,
    Failed,
    Inactive,
    Activating,
    Deactivating,
    Reloading,
    Unknown(String),
}

impl ActiveState {
    pub fn parse(value: &str) -> Self {
        match value {
            "active" => ActiveState::Active,
            "failed" => ActiveState::Failed,
            "inactive" => ActiveState::Inactive,
            "activating" => ActiveState::Activating,
            "deactivating" => ActiveState::Deactivating,
            "reloading" => ActiveState::Reloading,
            other => ActiveState::Unknown(other.to_string()),
        }
    }

    /// Libellé brut, tel que `systemctl show` l'a affiché.
    pub fn label(&self) -> &str {
        match self {
            ActiveState::Active => "active",
            ActiveState::Failed => "failed",
            ActiveState::Inactive => "inactive",
            ActiveState::Activating => "activating",
            ActiveState::Deactivating => "deactivating",
            ActiveState::Reloading => "reloading",
            ActiveState::Unknown(value) => value,
        }
    }
}

/// État brut d'une unité pour `/actions` (`ActiveState`/`SubState`) : les
/// unités oneshot passent par `activating` pendant leur exécution, que
/// `is-active` écrase en un vague « est actif ou non ».
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum UnitState {
    #[default]
    Unknown,
    Known {
        active: ActiveState,
        sub: String,
    },
}

/// Un `systemctl show` par action déclarée (3 en pratique).
pub fn collect_actions(facts: &Facts, systemctl: &dyn SystemCtl) -> BTreeMap<String, UnitState> {
    facts
        .actions
        .iter()
        .map(|(name, action)| {
            (
                name.clone(),
                systemctl.show(&action.unit).unwrap_or_default(),
            )
        })
        .collect()
}

/// Parse la sortie de `systemctl show --property=ActiveState
/// --property=SubState <unité>` ligne à ligne (`Clé=Valeur`) : l'ordre de
/// sortie de systemd n'est pas celui des options de la ligne de commande.
pub(crate) fn parse_show_output(text: &str) -> Option<UnitState> {
    let mut active = None;
    let mut sub = String::new();
    for line in text.lines() {
        match line.split_once('=') {
            Some(("ActiveState", value)) => active = Some(value.to_string()),
            Some(("SubState", value)) => sub = value.to_string(),
            _ => {}
        }
    }
    let active = active?;
    if active.is_empty() {
        return None;
    }
    Some(UnitState::Known {
        active: ActiveState::parse(&active),
        sub,
    })
}

/// États par service : `is-active` pour l'unité, sonde blackbox par `service`
/// (une seule requête Prometheus pour tout le tableau).
pub fn collect(
    facts: &Facts,
    systemctl: &dyn SystemCtl,
    probe: &dyn Probe,
    domain: Option<&str>,
) -> BTreeMap<String, ServiceStatus> {
    let probes = if domain.is_some() {
        probe.success_all()
    } else {
        BTreeMap::new()
    };
    let mut statuses = BTreeMap::new();
    for (name, service) in &facts.services {
        let mut status = ServiceStatus::default();
        if let Some(health) = &service.health {
            status.systemd_active = systemctl.is_active(&health.unit);
        }
        if service.port.is_some() && domain.is_some() {
            status.probe_success = probes.get(name).copied();
        }
        statuses.insert(name.clone(), status);
    }
    statuses
}

/// Cache court des états de services : le poll htmx est à 10 s, on ne relance
/// pas N `systemctl` + Prometheus à chaque requête (et le serveur mono-thread
/// reste réactif même si Prometheus est injoignable).
pub struct StatusCache {
    ttl: Duration,
    inner: Mutex<Option<(Instant, Arc<BTreeMap<String, ServiceStatus>>)>>,
}

impl StatusCache {
    pub fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            inner: Mutex::new(None),
        }
    }

    pub fn get_or_collect(
        &self,
        collect: impl FnOnce() -> BTreeMap<String, ServiceStatus>,
    ) -> Arc<BTreeMap<String, ServiceStatus>> {
        let mut inner = self.inner.lock().expect("verrou statuts");
        if let Some((at, statuses)) = inner.as_ref() {
            if at.elapsed() < self.ttl {
                return statuses.clone();
            }
        }
        let statuses = Arc::new(collect());
        *inner = Some((Instant::now(), statuses.clone()));
        statuses
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::{StartError, fakes::NoopSystemCtl};

    fn facts_fixture() -> Facts {
        Facts::from_json(
            r#"{
              "schema": 1,
              "host": "hyper",
              "services": {
                "up": {"port": 8090, "health": {"unit": "up.service"}},
                "down": {"port": 8091, "health": {"unit": "down.service"}}
              }
            }"#,
        )
        .expect("fixture")
    }

    struct UpSystemCtl;

    impl SystemCtl for UpSystemCtl {
        fn is_active(&self, unit: &str) -> Option<bool> {
            Some(unit == "up.service")
        }

        fn show(&self, _unit: &str) -> Option<UnitState> {
            None
        }

        fn start(&self, _unit: &str) -> Result<(), StartError> {
            Ok(())
        }
    }

    struct OneProbe;

    impl Probe for OneProbe {
        fn success_all(&self) -> BTreeMap<String, bool> {
            BTreeMap::from([("up".to_string(), true)])
        }
    }

    #[test]
    fn collect_maps_systemd_and_probe_states() {
        let facts = facts_fixture();
        let statuses = collect(&facts, &UpSystemCtl, &OneProbe, Some("logikdev.fr"));
        assert_eq!(statuses["up"].systemd_active, Some(true));
        assert_eq!(statuses["up"].probe_success, Some(true));
        assert_eq!(statuses["down"].systemd_active, Some(false));
        assert_eq!(statuses["down"].probe_success, None);
    }

    #[test]
    fn collect_without_domain_skips_probes() {
        let facts = facts_fixture();
        let statuses = collect(&facts, &NoopSystemCtl, &OneProbe, None);
        assert_eq!(statuses["up"].probe_success, None);
        assert_eq!(statuses["up"].systemd_active, None);
    }

    #[test]
    fn status_cache_serves_within_ttl_and_recollects_after() {
        let cache = StatusCache::new(Duration::from_millis(50));
        let mut calls = 0;
        let first = cache.get_or_collect(|| {
            calls += 1;
            BTreeMap::new()
        });
        let second = cache.get_or_collect(|| {
            calls += 1;
            BTreeMap::new()
        });
        assert_eq!(calls, 1);
        assert!(Arc::ptr_eq(&first, &second));

        std::thread::sleep(Duration::from_millis(60));
        let third = cache.get_or_collect(|| {
            calls += 1;
            BTreeMap::new()
        });
        assert_eq!(calls, 2);
        assert!(!Arc::ptr_eq(&first, &third));
    }

    #[test]
    fn unit_state_parses_show_output() {
        let state = parse_show_output("ActiveState=activating\nSubState=start\n").unwrap();
        assert_eq!(
            state,
            UnitState::Known {
                active: ActiveState::Activating,
                sub: "start".to_string(),
            }
        );
        let unknown = parse_show_output("ActiveState=wat\nSubState=x\n").unwrap();
        assert_eq!(
            unknown,
            UnitState::Known {
                active: ActiveState::Unknown("wat".to_string()),
                sub: "x".to_string(),
            }
        );
        assert!(parse_show_output("garbage").is_none());
    }
}
