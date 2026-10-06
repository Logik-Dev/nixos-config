//! Inventaire des secrets (phase 5, item 23) : qui consomme quoi, et depuis
//! quand le `.age` a été rekeyé. Jamais de valeur de secret.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use lab_core::facts::Secret;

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
) -> BTreeMap<String, SecretInfo> {
    let units = read_systemd_units();
    let git = std::env::var("LAB_DOC_GIT").unwrap_or_else(|_| "git".to_string());

    let mut infos = BTreeMap::new();
    for (name, secret) in secrets {
        let consumers = units
            .iter()
            .filter(|(_, content)| content.contains(&secret.path))
            .map(|(unit, _)| unit.clone())
            .collect();
        let rekey = secret
            .rekey_file
            .as_deref()
            .and_then(|rekey_file| repo.and_then(|repo| rekey_date(repo, &git, rekey_file)));
        infos.insert(name.clone(), SecretInfo { consumers, rekey });
    }
    infos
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

/// `…/source/secrets/hosts/hyper/mqtt.age` → `git log -1 -- secrets/hosts/hyper/mqtt.age`.
fn rekey_date(repo: &Path, git: &str, rekey_file: &str) -> Option<String> {
    let marker = "secrets/hosts/";
    let rel = &rekey_file[rekey_file.find(marker)?..];
    let output = Command::new(git)
        .current_dir(repo)
        .args(["log", "-1", "--format=%cs", "--", rel])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let date = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if date.is_empty() { None } else { Some(date) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rekey_date_returns_none_outside_a_repo() {
        let empty = std::env::temp_dir();
        // Pas de dépôt git dans un dossier vide : échec silencieux, pas de panic.
        assert_eq!(
            rekey_date(
                &empty,
                "git",
                "/nix/store/x-source/secrets/hosts/hyper/a.age"
            ),
            None
        );
    }
}
