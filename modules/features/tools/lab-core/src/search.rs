//! Recherche plein texte : minuscules + diacritiques normalisées (français),
//! score simple (occurrences, titre ×10), extrait de la première ligne qui
//! matche. L'index est reconstruit à chaque requête — ~9 000 lignes, coût
//! négligeable, et il voit ainsi les éditions Syncthing sans redémarrage.

use std::fs;
use std::path::Path;

use crate::facts::Facts;
use crate::markdown;

#[derive(Debug, Clone)]
pub struct Hit {
    pub slug: String,
    pub title: String,
    pub snippet: String,
    pub score: usize,
}

/// Résultat de la recherche unifiée côté faits (« où est X ? ») : port →
/// service → hôte → unité → ancre de doc.
#[derive(Debug, Clone)]
pub struct FactHit {
    /// `service`, `timer`, `secret`, `alerte`, `mount`, `base`, `vpn`.
    pub kind: &'static str,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub score: usize,
}

/// Minuscules + accents repliés vers l'ASCII (`é` → `e`, `œ` → `oe`).
pub fn fold(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' | 'À' | 'Â' | 'Ä' | 'Á' | 'Ã' | 'Å' => {
                out.push('a')
            }
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => out.push('e'),
            'î' | 'ï' | 'í' | 'ì' | 'Î' | 'Ï' | 'Í' | 'Ì' => out.push('i'),
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' | 'Ô' | 'Ö' | 'Ó' | 'Ò' | 'Õ' => out.push('o'),
            'ù' | 'û' | 'ü' | 'ú' | 'Ù' | 'Û' | 'Ü' | 'Ú' => out.push('u'),
            'ç' | 'Ç' => out.push('c'),
            'ñ' | 'Ñ' => out.push('n'),
            'œ' | 'Œ' => out.push_str("oe"),
            'æ' | 'Æ' => out.push_str("ae"),
            other => out.extend(other.to_lowercase()),
        }
    }
    out
}

/// Découpe un texte en tokens normalisés (≥ 2 caractères).
pub fn tokenize(input: &str) -> Vec<String> {
    fold(input)
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
        .filter(|t| t.len() >= 2)
        .map(str::to_string)
        .collect()
}

pub fn search(docs: &Path, query: &str) -> Vec<Hit> {
    let tokens = tokenize(query);
    if tokens.is_empty() {
        return Vec::new();
    }

    let mut hits: Vec<Hit> = Vec::new();
    for rel in markdown::list_markdown(docs) {
        let Ok(text) = fs::read_to_string(docs.join(&rel)) else {
            continue;
        };
        let folded = fold(&text);
        let title = markdown::page_title(&text, &rel);
        let folded_title = fold(&title);

        let mut score = 0usize;
        for token in &tokens {
            let in_body = folded.matches(token.as_str()).count();
            let in_title = folded_title.matches(token.as_str()).count() * 10;
            score += in_body + in_title;
        }
        if score == 0 {
            continue;
        }

        let snippet = text
            .lines()
            .find(|line| {
                let f = fold(line);
                tokens.iter().any(|t| f.contains(t.as_str()))
            })
            .map(|line| {
                let cleaned = line.trim_start_matches('#').trim().replace(['*', '`'], "");
                if cleaned.chars().count() > 200 {
                    cleaned.chars().take(197).collect::<String>() + "…"
                } else {
                    cleaned
                }
            })
            .unwrap_or_default();

        hits.push(Hit {
            slug: markdown::slug_for(&rel),
            title,
            snippet,
            score,
        });
    }

    hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.slug.cmp(&b.slug)));
    hits.truncate(20);
    hits
}

/// Tous les tokens doivent matcher au moins un champ (ET), le score est le
/// nombre de champs qui matchent.
fn fields_match(tokens: &[String], fields: &[&str]) -> Option<usize> {
    let folded: Vec<String> = fields.iter().map(|field| fold(field)).collect();
    if !tokens
        .iter()
        .all(|token| folded.iter().any(|field| field.contains(token.as_str())))
    {
        return None;
    }
    Some(
        fields
            .iter()
            .filter(|field| {
                let folded = fold(field);
                tokens.iter().any(|token| folded.contains(token.as_str()))
            })
            .count(),
    )
}

/// Recherche « où est X ? » sur les faits : chaque entrée pointe vers la page
/// qui la porte (`/services`, `/secrets`, `/alerts/<nom>`, `/graph`…).
pub fn search_facts(facts: &Facts, query: &str) -> Vec<FactHit> {
    let tokens = tokenize(query);
    if tokens.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<FactHit> = Vec::new();

    for (name, service) in &facts.services {
        let port = service.port.map(|port| port.to_string());
        let mut fields = vec![name.as_str()];
        if let Some(port) = port.as_deref() {
            fields.push(port);
        }
        if let Some(category) = service.category.as_deref() {
            fields.push(category);
        }
        if let Some(health) = service.health.as_ref() {
            fields.push(health.unit.as_str());
        }
        if let Some(score) = fields_match(&tokens, &fields) {
            let mut detail = Vec::new();
            if let Some(port) = port {
                detail.push(format!(":{port}"));
            }
            if let Some(category) = &service.category {
                detail.push(category.clone());
            }
            if let Some(health) = &service.health {
                detail.push(health.unit.clone());
            }
            if let Some(doc) = &service.doc {
                detail.push(format!(
                    "/doc/{}#{}",
                    markdown::slug_for(&doc.path),
                    doc.anchor
                ));
            }
            hits.push(FactHit {
                kind: "service",
                title: name.clone(),
                detail: detail.join(" · "),
                href: format!("/services#svc-{name}"),
                score: score * 3,
            });
        }
    }

    for (name, timer) in &facts.timers {
        let fields = [name.as_str()];
        if let Some(score) = fields_match(&tokens, &fields) {
            hits.push(FactHit {
                kind: "timer",
                title: name.clone(),
                detail: format!("unité : {}", timer.unit.join(", ")),
                href: format!("/hosts/{}", facts.host),
                score,
            });
        }
    }

    for (name, secret) in &facts.secrets {
        let fields = [name.as_str(), secret.path.as_str()];
        if let Some(score) = fields_match(&tokens, &fields) {
            hits.push(FactHit {
                kind: "secret",
                title: name.clone(),
                detail: format!(
                    "{} · {}",
                    secret.path,
                    secret.owner.as_deref().unwrap_or("—")
                ),
                href: "/secrets".to_string(),
                score,
            });
        }
    }

    for alert in &facts.alerts {
        let summary = alert
            .annotations
            .get("summary")
            .map(String::as_str)
            .unwrap_or("");
        let fields = [alert.alert.as_str(), alert.expr.as_str(), summary];
        if let Some(score) = fields_match(&tokens, &fields) {
            hits.push(FactHit {
                kind: "alerte",
                title: alert.alert.clone(),
                detail: summary.to_string(),
                href: format!("/alerts/{}", alert.alert),
                score,
            });
        }
    }

    for mount in &facts.mounts {
        let fields = [mount.mount_point.as_str(), mount.device.as_str()];
        if let Some(score) = fields_match(&tokens, &fields) {
            hits.push(FactHit {
                kind: "mount",
                title: mount.mount_point.clone(),
                detail: mount.device.clone(),
                href: format!("/hosts/{}", facts.host),
                score,
            });
        }
    }

    if let Some(pg) = &facts.postgresql {
        for db in &pg.databases {
            let fields = [db.as_str()];
            if let Some(score) = fields_match(&tokens, &fields) {
                hits.push(FactHit {
                    kind: "base",
                    title: db.clone(),
                    detail: "PostgreSQL".to_string(),
                    href: "/graph".to_string(),
                    score,
                });
            }
        }
    }

    if let Some(vpn) = &facts.vpn {
        for service in &vpn.services {
            let fields = [service.as_str(), vpn.namespace.as_str()];
            if let Some(score) = fields_match(&tokens, &fields) {
                hits.push(FactHit {
                    kind: "vpn",
                    title: service.clone(),
                    detail: format!(
                        "netns {} ({})",
                        vpn.namespace,
                        vpn.address.as_deref().unwrap_or("—")
                    ),
                    href: "/graph".to_string(),
                    score,
                });
            }
        }
    }

    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.kind.cmp(b.kind))
            .then_with(|| a.title.cmp(&b.title))
    });
    hits.truncate(20);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_replaces_french_diacritics() {
        assert_eq!(
            fold("Médiathèque — œufs à l'étuvée"),
            "mediatheque — oeufs a l'etuvee"
        );
        assert_eq!(fold("ÇA"), "ca");
    }

    #[test]
    fn tokenize_keeps_hyphens_and_drops_short_tokens() {
        assert_eq!(
            tokenize("Le vpn-torrent et x"),
            vec!["le", "vpn-torrent", "et"]
        );
    }

    #[test]
    fn search_facts_finds_port_service_base_and_vpn() {
        let facts = Facts::from_json(
            r#"{
              "schema": 1,
              "host": "hyper",
              "services": {"qbittorrent": {"port": 8090, "category": "Médias",
                                           "health": {"unit": "qbittorrent.service"}}},
              "vpn": {"namespace": "vpn", "address": "10.200.0.2", "services": ["qbittorrent"]},
              "postgresql": {"port": 5432, "databases": ["n8n"]}
            }"#,
        )
        .expect("fixture");

        let by_port = search_facts(&facts, "8090");
        assert_eq!(by_port[0].kind, "service");
        assert_eq!(by_port[0].title, "qbittorrent");
        assert!(by_port[0].href.ends_with("#svc-qbittorrent"));

        let by_db = search_facts(&facts, "n8n");
        assert!(by_db.iter().any(|hit| hit.kind == "base"));

        let by_vpn = search_facts(&facts, "qbittorrent");
        assert!(by_vpn.iter().any(|hit| hit.kind == "vpn"));

        assert!(search_facts(&facts, "introuvable-xyz").is_empty());
    }
}
