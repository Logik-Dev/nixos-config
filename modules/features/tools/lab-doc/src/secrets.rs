//! Inventaire des secrets (phase 5, item 23) : qui consomme quoi, et depuis
//! quand le `.age` a été rekeyé. Jamais de valeur de secret.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use lab_core::facts::Secret;

use crate::ports::Git;

#[derive(Debug, Clone, Default)]
pub struct SecretInfo {
    /// Unités systemd dont le fichier référence le chemin runtime du secret.
    pub consumers: Vec<String>,
    /// Date du dernier commit touchant le `.age` (`git log -1 --format=%cs`).
    pub rekey: Option<String>,
}

pub fn collect(
    repo: Option<&Path>,
    secrets: &BTreeMap<String, Secret>,
    git: &dyn Git,
) -> BTreeMap<String, SecretInfo> {
    let units = read_systemd_units();

    let mut infos = BTreeMap::new();
    for (name, secret) in secrets {
        let consumers = units
            .iter()
            .filter(|(_, content)| references_path(content, &secret.path))
            .map(|(unit, _)| unit.clone())
            .collect();
        let rekey = secret.rekey_file.as_deref().and_then(|rekey_file| {
            let rel = rekey_rel(rekey_file)?;
            repo.and_then(|repo| git.last_commit(repo, rel))
                .map(|commit| commit.date)
        });
        infos.insert(name.clone(), SecretInfo { consumers, rekey });
    }
    infos
}

/// `…/source/secrets/hosts/hyper/mqtt.age` → `secrets/hosts/hyper/mqtt.age`.
fn rekey_rel(rekey_file: &str) -> Option<&str> {
    let marker = "secrets/hosts/";
    Some(&rekey_file[rekey_file.find(marker)?..])
}

/// Vrai si le contenu de l'unité référence le chemin comme token complet :
/// `/run/agenix/foo` ne doit pas matcher `/run/agenix/foo-bar` ni
/// `/run/agenix/foobar`.
fn references_path(content: &str, path: &str) -> bool {
    content.match_indices(path).any(|(index, _)| {
        let before = content[..index].chars().next_back();
        let after = content[index + path.len()..].chars().next();
        before.is_none_or(|c| !is_path_char(c)) && after.is_none_or(|c| !is_path_char(c))
    })
}

fn is_path_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.')
}

/// Contenu de `/etc/systemd/system/*.service` (les unités NixOS y sont des
/// liens vers le store) : c'est là que vivent `LoadCredential`/`EnvironmentFile`.
fn read_systemd_units() -> Vec<(String, String)> {
    let mut units = Vec::new();
    let Ok(entries) = fs::read_dir("/etc/systemd/system") else {
        return units;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".service") {
            continue;
        }
        if let Ok(content) = fs::read_to_string(entry.path()) {
            units.push((name, content));
        }
    }
    units
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_path_matches_exact_tokens_only() {
        assert!(references_path(
            "EnvironmentFile=/run/agenix/foo\n",
            "/run/agenix/foo"
        ));
        assert!(references_path("\"/run/agenix/foo\"", "/run/agenix/foo"));
        assert!(!references_path("/run/agenix/foo-bar", "/run/agenix/foo"));
        assert!(!references_path("/run/agenix/foobar", "/run/agenix/foo"));
        assert!(!references_path("rien à voir", "/run/agenix/foo"));
    }

    #[test]
    fn rekey_rel_keeps_the_repo_relative_path() {
        assert_eq!(
            rekey_rel("/nix/store/x-source/secrets/hosts/hyper/mqtt.age"),
            Some("secrets/hosts/hyper/mqtt.age")
        );
        assert_eq!(rekey_rel("chemin/sans/marqueur.age"), None);
    }
}
