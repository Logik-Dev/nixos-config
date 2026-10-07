//! Diff de deux `facts.json` : le changelog exact du lab entre deux
//! générations (« port slskd changé, deux alertes ajoutées ») — ce que
//! `nix store diff-closures` ne voit pas, puisqu'il ne compare que les paquets.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::facts::Facts;

#[derive(Debug, Default)]
pub struct FactsDiff {
    pub os_version: Option<(String, String)>,
    pub flake_rev: Option<(String, String)>,
    /// « service jellyfin », « alerte ResticRepoEmpty »…
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// « service slskd : port 5030 → 5040 »
    pub changed: Vec<String>,
}

impl FactsDiff {
    pub fn is_empty(&self) -> bool {
        self.os_version.is_none()
            && self.flake_rev.is_none()
            && self.added.is_empty()
            && self.removed.is_empty()
            && self.changed.is_empty()
    }

    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some((old, new)) = &self.os_version {
            lines.push(format!("OS : {old} → {new}"));
        }
        if let Some((old, new)) = &self.flake_rev {
            lines.push(format!("flake : {old} → {new}"));
        }
        lines.extend(self.added.iter().map(|item| format!("+ {item}")));
        lines.extend(self.removed.iter().map(|item| format!("- {item}")));
        lines.extend(self.changed.iter().map(|item| format!("~ {item}")));
        lines
    }
}

fn fmt_value(value: &Value) -> String {
    match value {
        Value::Null => "—".to_string(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn diff_map<T, F>(
    kind: &str,
    old: &BTreeMap<String, T>,
    new: &BTreeMap<String, T>,
    describe: F,
    diff: &mut FactsDiff,
) where
    F: Fn(&T) -> BTreeMap<&'static str, String>,
{
    for (name, value) in old {
        match new.get(name) {
            None => diff.removed.push(format!("{kind} {name}")),
            Some(new_value) => {
                let old_fields = describe(value);
                let new_fields = describe(new_value);
                for (field, old_value) in &old_fields {
                    if let Some(new_value) = new_fields.get(field)
                        && new_value != old_value
                    {
                        diff.changed
                            .push(format!("{kind} {name} : {field} {old_value} → {new_value}"));
                    }
                }
            }
        }
    }
    for name in new.keys() {
        if !old.contains_key(name) {
            diff.added.push(format!("{kind} {name}"));
        }
    }
}

fn diff_set(kind: &str, old: &[String], new: &[String], diff: &mut FactsDiff) {
    for item in old {
        if !new.contains(item) {
            diff.removed.push(format!("{kind} {item}"));
        }
    }
    for item in new {
        if !old.contains(item) {
            diff.added.push(format!("{kind} {item}"));
        }
    }
}

pub fn diff(old: &Facts, new: &Facts) -> FactsDiff {
    let mut diff = FactsDiff::default();

    match (old.os_version(), new.os_version()) {
        (Some(old), Some(new)) if old != new => {
            diff.os_version = Some((old.to_string(), new.to_string()));
        }
        (None, Some(new)) => diff.os_version = Some(("—".to_string(), new.to_string())),
        _ => {}
    }
    match (&old.flake_rev, &new.flake_rev) {
        (Some(old), Some(new)) if old != new => {
            diff.flake_rev = Some((old.clone(), new.clone()));
        }
        (None, Some(new)) => diff.flake_rev = Some(("—".to_string(), new.clone())),
        _ => {}
    }

    diff_map(
        "service",
        &old.services,
        &new.services,
        |service| {
            let mut fields = BTreeMap::new();
            fields.insert(
                "port",
                service
                    .port
                    .map(|port| port.to_string())
                    .unwrap_or_else(|| "—".to_string()),
            );
            fields.insert(
                "catégorie",
                service.category.clone().unwrap_or_else(|| "—".to_string()),
            );
            fields.insert(
                "authelia",
                if service.enable_authelia {
                    "oui"
                } else {
                    "non"
                }
                .to_string(),
            );
            fields.insert(
                "unité",
                service
                    .health
                    .as_ref()
                    .map(|health| health.unit.clone())
                    .unwrap_or_else(|| "—".to_string()),
            );
            fields.insert(
                "doc",
                service
                    .doc
                    .as_ref()
                    .map(|doc| format!("{}#{}", doc.path, doc.anchor))
                    .unwrap_or_else(|| "—".to_string()),
            );
            fields
        },
        &mut diff,
    );

    diff_map(
        "timer",
        &old.timers,
        &new.timers,
        |timer| {
            let mut fields = BTreeMap::new();
            fields.insert(
                "OnCalendar",
                timer
                    .on_calendar
                    .as_ref()
                    .map(fmt_value)
                    .unwrap_or_else(|| "—".to_string()),
            );
            fields
        },
        &mut diff,
    );

    diff_map(
        "secret",
        &old.secrets,
        &new.secrets,
        |secret| {
            let mut fields = BTreeMap::new();
            fields.insert(
                "owner",
                secret.owner.clone().unwrap_or_else(|| "—".to_string()),
            );
            fields.insert(
                "mode",
                secret.mode.clone().unwrap_or_else(|| "—".to_string()),
            );
            fields
        },
        &mut diff,
    );

    let old_alerts: Vec<String> = old.alerts.iter().map(|alert| alert.alert.clone()).collect();
    let new_alerts: Vec<String> = new.alerts.iter().map(|alert| alert.alert.clone()).collect();
    diff_set("alerte", &old_alerts, &new_alerts, &mut diff);

    let old_mounts: Vec<String> = old
        .mounts
        .iter()
        .map(|mount| mount.mount_point.clone())
        .collect();
    let new_mounts: Vec<String> = new
        .mounts
        .iter()
        .map(|mount| mount.mount_point.clone())
        .collect();
    diff_set("mount", &old_mounts, &new_mounts, &mut diff);

    let old_dbs = old
        .postgresql
        .as_ref()
        .map(|pg| pg.databases.clone())
        .unwrap_or_default();
    let new_dbs = new
        .postgresql
        .as_ref()
        .map(|pg| pg.databases.clone())
        .unwrap_or_default();
    diff_set("base", &old_dbs, &new_dbs, &mut diff);

    let old_vpn = old
        .vpn
        .as_ref()
        .map(|vpn| vpn.services.clone())
        .unwrap_or_default();
    let new_vpn = new
        .vpn
        .as_ref()
        .map(|vpn| vpn.services.clone())
        .unwrap_or_default();
    diff_set("netns", &old_vpn, &new_vpn, &mut diff);

    diff
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(services: &str, alerts: &str) -> Facts {
        Facts::from_json(&format!(
            r#"{{"schema":1,"host":"hyper","services":{services},"alerts":{alerts}}}"#
        ))
        .expect("fixture")
    }

    #[test]
    fn diff_reports_added_removed_and_changed() {
        let old = facts(
            r#"{"slskd":{"port":5030,"enableAuthelia":true,"health":{"unit":"slskd.service"}}}"#,
            r#"[{"alert":"ResticRepoEmpty","annotations":{}}]"#,
        );
        let new = facts(
            r#"{"slskd":{"port":5040,"enableAuthelia":false,"health":{"unit":"slskd.service"}},
                "jellyfin":{"port":8096,"health":{"unit":"jellyfin.service"}}}"#,
            r#"[{"alert":"ResticRepoEmpty","annotations":{}},{"alert":"VpnTunnelDown","annotations":{}}]"#,
        );
        let diff = diff(&old, &new);
        assert!(!diff.is_empty());
        assert!(diff.added.contains(&"service jellyfin".to_string()));
        assert!(diff.added.contains(&"alerte VpnTunnelDown".to_string()));
        assert!(
            diff.changed
                .contains(&"service slskd : port 5030 → 5040".to_string())
        );
        assert!(
            diff.changed
                .contains(&"service slskd : authelia oui → non".to_string())
        );
    }

    #[test]
    fn diff_of_identical_facts_is_empty() {
        let a = facts(
            r#"{"jellyfin":{"port":8096,"health":{"unit":"jellyfin.service"}}}"#,
            "[]",
        );
        assert!(diff(&a, &a).is_empty());
    }
}
