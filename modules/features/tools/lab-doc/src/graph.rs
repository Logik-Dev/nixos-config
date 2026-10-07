//! Graphe d'architecture dérivé (phase 5, item 21) : services → routes →
//! Authelia → bases Postgres → netns VPN → racines restic, en mermaid généré.
//! Contrairement au diagramme ASCII de `monitoring.md`, il ne peut pas mentir :
//! tout vient de `facts.json`.

use lab_core::facts::Facts;

/// Associe chaque base PostgreSQL au service qui la porte, quand c'est
/// dérivable : `sonarr-main` → `sonarr`, `authelia-main` → `auth` (via
/// l'unité `authelia-main.service`).
pub fn postgres_mapping(facts: &Facts) -> Vec<(String, Option<String>)> {
    let Some(pg) = &facts.postgresql else {
        return Vec::new();
    };
    let mut mapping = Vec::new();
    for db in &pg.databases {
        let service = facts
            .services
            .iter()
            .find(|(name, service)| {
                db.as_str() == name.as_str()
                    || db.starts_with(&format!("{name}-"))
                    || service.health.as_ref().is_some_and(|health| {
                        health
                            .unit
                            .trim_end_matches(".service")
                            .starts_with(db.as_str())
                    })
            })
            .map(|(name, _)| name.clone());
        mapping.push((db.clone(), service));
    }
    mapping
}

fn node_id(name: &str) -> String {
    name.trim_start_matches('/')
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

pub fn mermaid(facts: &Facts) -> String {
    let mut out = String::new();
    out.push_str("flowchart LR\n");
    out.push_str("  wan((WAN)) --> traefik[\"Traefik<br/>:443\"]\n");

    let vpn_services: Vec<&str> = facts
        .vpn
        .as_ref()
        .map(|vpn| vpn.services.iter().map(String::as_str).collect())
        .unwrap_or_default();
    let vpn_address = facts
        .vpn
        .as_ref()
        .and_then(|vpn| vpn.address.as_deref())
        .unwrap_or("");
    let vpn_namespace = facts
        .vpn
        .as_ref()
        .map(|vpn| vpn.namespace.as_str())
        .unwrap_or("vpn");

    if !vpn_services.is_empty() {
        out.push_str(&format!(
            "  subgraph vpn[\"netns {vpn_namespace} — {vpn_address}\"]\n"
        ));
        for name in &vpn_services {
            let id = node_id(name);
            let port = facts
                .services
                .get(*name)
                .and_then(|service| service.port)
                .map(|port| format!(" :{port}"))
                .unwrap_or_default();
            out.push_str(&format!("    {id}[\"{name}{port}\"]\n"));
        }
        out.push_str("  end\n");
    }

    let gated = facts
        .services
        .values()
        .filter(|service| service.enable_authelia)
        .count();
    out.push_str(&format!(
        "  authelia[\"Authelia<br/>:9091\"] -. \"forwardAuth ({gated})\" .-> traefik\n"
    ));

    for (name, service) in &facts.services {
        let id = node_id(name);
        if vpn_services.contains(&name.as_str()) {
            // Déjà déclaré dans le sous-graphe : on ne relie que la route.
            out.push_str(&format!("  traefik --> {id}\n"));
        } else {
            let port = service
                .port
                .map(|port| format!("<br/>:{port}"))
                .unwrap_or_default();
            let category = service
                .category
                .as_deref()
                .map(|category| format!("<br/>{category}"))
                .unwrap_or_default();
            out.push_str(&format!(
                "  traefik -->|\"{name}\"| {id}[\"{name}{port}{category}\"]\n"
            ));
        }
    }

    let pg_edges = postgres_mapping(facts);
    if let Some(pg) = &facts.postgresql {
        let port = pg.port.map(|port| format!(" :{port}")).unwrap_or_default();
        out.push_str(&format!(
            "  pg[(\"PostgreSQL{port}<br/>{} bases\")]\n",
            pg.databases.len()
        ));
        for (db, service) in &pg_edges {
            if let Some(service) = service {
                out.push_str(&format!("  {} -. \"{db}\" .-> pg\n", node_id(service)));
            }
        }
    }

    if let Some(coverage) = &facts.backup_coverage {
        let mut roots: Vec<String> = coverage
            .sources
            .values()
            .flatten()
            .map(|path| storage_root(path))
            .collect();
        roots.sort();
        roots.dedup();
        if !roots.is_empty() {
            out.push_str("  restic[\"restic — usb + hetzner\"]\n");
            for root in &roots {
                out.push_str(&format!("  restic --> {0}[/\"{root}\"/]\n", node_id(root)));
            }
        }
    }

    out
}

/// Racine de stockage d'un chemin sauvegardé : `/mnt/ultra/x` → `/mnt/ultra`,
/// `/var/lib/private/x` → `/var/lib`.
fn storage_root(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    match parts.as_slice() {
        [] => "/".to_string(),
        ["mnt", share, ..] => format!("/mnt/{share}"),
        ["var", ..] => "/var".to_string(),
        [single, ..] => format!("/{single}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts_fixture() -> Facts {
        Facts::from_json(
            r#"{
              "schema": 1,
              "host": "hyper",
              "services": {
                "auth": {"port": 9091, "enableAuthelia": false,
                         "health": {"unit": "authelia-main.service"}},
                "sonarr": {"port": 8989, "enableAuthelia": true, "category": "Médias",
                           "health": {"unit": "sonarr.service"}},
                "qbittorrent": {"port": 8090, "enableAuthelia": true, "health": {"unit": "qbittorrent.service"}}
              },
              "vpn": {"namespace": "vpn", "address": "10.200.0.2",
                      "services": ["qbittorrent", "cross-seed"]},
              "postgresql": {"port": 5432,
                             "databases": ["authelia-main", "sonarr-main", "hass"]},
              "backupCoverage": {
                "sources": {"sonarr": ["/mnt/ultra/sonarr"], "adguard": ["/var/lib/private/AdGuardHome"]},
                "stateDirs": [], "mounts": []
              }
            }"#,
        )
        .expect("fixture")
    }

    #[test]
    fn graph_contains_routes_authelia_netns_and_storage() {
        let graph = mermaid(&facts_fixture());
        assert!(graph.contains("flowchart LR"));
        assert!(graph.contains("subgraph vpn[\"netns vpn — 10.200.0.2\"]"));
        assert!(graph.contains("qbittorrent[\"qbittorrent :8090\"]"));
        assert!(graph.contains("traefik -->|\"sonarr\"| sonarr[\"sonarr<br/>:8989<br/>Médias\"]"));
        assert!(graph.contains("forwardAuth (2)"));
        assert!(graph.contains("sonarr -. \"sonarr-main\" .-> pg"));
        assert!(
            graph.contains("restic --> mnt_ultra[/\"/mnt/ultra\"/]"),
            "graphe généré :\n{graph}"
        );
        assert!(graph.contains("restic --> var[/\"/var\"/]"));
    }

    #[test]
    fn postgres_mapping_resolves_via_service_name_or_unit() {
        let mapping = postgres_mapping(&facts_fixture());
        assert_eq!(
            mapping,
            vec![
                ("authelia-main".to_string(), Some("auth".to_string())),
                ("sonarr-main".to_string(), Some("sonarr".to_string())),
                ("hass".to_string(), None),
            ]
        );
    }
}
