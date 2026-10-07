//! Tableau de risque et de péremption (phase 5, item 25) : IDs suivis à la
//! main (`P0-*`, `SEC-*`, `MON-*`, `BAK-*`, `CLN-*`, `FAC-*`, `ADD-*`,
//! `DOC-*`) extraits de `docs/audit-2026-09.md`, croisés avec la fraîcheur
//! (dernier commit) et le statut déclaré des documents.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use lab_core::markdown;

#[derive(Debug, Clone)]
pub struct AuditItem {
    pub id: String,
    pub statut: String,
    pub resume: String,
    pub reference: String,
}

/// Extrait les lignes de tableau `| ID | Statut | Constat | Référence | … |`.
pub fn parse_audit(markdown_text: &str) -> Vec<AuditItem> {
    let mut items = Vec::new();
    for line in markdown_text.lines() {
        let line = line.trim();
        if !line.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        if cells.len() < 4 {
            continue;
        }
        let id = cells[0];
        let is_id = id.split_once('-').is_some_and(|(prefix, number)| {
            !prefix.is_empty()
                && prefix
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
                && !number.is_empty()
                && number.chars().all(|c| c.is_ascii_digit())
        });
        if !is_id {
            continue;
        }
        items.push(AuditItem {
            id: id.to_string(),
            statut: strip_markdown(cells[1]),
            resume: strip_markdown(cells[2]),
            reference: strip_markdown(cells[3]),
        });
    }
    items
}

/// Retire l'emphase markdown et compacte les espaces.
fn strip_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' | '`' => {}
            '[' => {}
            ']' => {
                // `[texte](cible)` → texte ; on saute la cible.
                if chars.peek() == Some(&'(') {
                    for inner in chars.by_ref() {
                        if inner == ')' {
                            break;
                        }
                    }
                }
            }
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Clone)]
pub struct DocFreshness {
    pub file: String,
    pub last_commit: Option<String>,
    pub days: Option<i64>,
    /// Statut déclaré (`> Statut : …` en tête de fichier), plans uniquement.
    pub declared: Option<String>,
    pub stale: bool,
}

/// Fraîcheur par document : date du dernier commit, statut déclaré, et
/// « périmé » = plan déclaré non commencé et non touché depuis > 90 jours.
pub fn freshness(repo: &Path, docs: &Path, git: &str) -> Vec<DocFreshness> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default();

    let mut out = Vec::new();
    for rel in markdown::list_markdown(docs) {
        let path = docs.join(&rel);
        let (last_commit, days) = match Command::new(git)
            .current_dir(repo)
            .args(["log", "-1", "--format=%cs", "--", &format!("docs/{rel}")])
            .output()
        {
            Ok(output) if output.status.success() => {
                let date = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if date.is_empty() {
                    (None, None)
                } else {
                    let seconds = Command::new(git)
                        .current_dir(repo)
                        .args(["log", "-1", "--format=%ct", "--", &format!("docs/{rel}")])
                        .output()
                        .ok()
                        .and_then(|out| {
                            String::from_utf8_lossy(&out.stdout)
                                .trim()
                                .parse::<i64>()
                                .ok()
                        });
                    let days = seconds.map(|seconds| (now - seconds) / 86_400);
                    (Some(date), days)
                }
            }
            _ => (None, None),
        };

        let declared = fs::read_to_string(&path).ok().and_then(|text| {
            text.lines()
                .take(30)
                .find(|line| line.contains("Statut :"))
                .map(|line| strip_markdown(line.trim_start_matches(['>', '-', ' ', '*'])))
        });
        let stale = days.is_some_and(|days| days > 90)
            && declared.as_deref().is_some_and(|status| {
                let status = status.to_lowercase();
                status.contains("non commenc") || status.contains("aucune phase")
            });

        out.push(DocFreshness {
            file: rel,
            last_commit,
            days,
            declared,
            stale,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_audit_extracts_rows_and_ignores_headers() {
        let text = "\
| ID | Statut | Constat | Référence | Correction proposée |
|---|---|---|---|---|
| P0-1 | fait | **Webhook cassé** : URL `/alertmanager`. | `modules/x.nix:25` | Corrigé. |
| SEC-3 | en cours | **MQTT sans TLS** (`0.0.0.0:1883`). | `mqtt.nix:10` | 3b restant. |
| pas un id | fait | x | y | z |
";
        let items = parse_audit(text);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "P0-1");
        assert_eq!(items[0].statut, "fait");
        assert_eq!(items[0].resume, "Webhook cassé : URL /alertmanager.");
        assert_eq!(items[1].id, "SEC-3");
        assert_eq!(items[1].statut, "en cours");
    }

    #[test]
    fn strip_markdown_flattens_links_and_emphasis() {
        assert_eq!(
            strip_markdown("**Voir** [le plan](docs/x.md) `code`"),
            "Voir le plan code"
        );
    }
}
