use crate::ntfy::config::Settings as NtfySettings;
use std::collections::HashMap;
use std::path::PathBuf;

pub const DEFAULT_TORRENT_DIR: &str = "/mnt/storage/medias/downloads/classique";
pub const DEFAULT_MARKER_DIR: &str = "/var/lib/musique/prepared";
pub const DEFAULT_STORAGE_ROOT: &str = "/mnt/storage/medias";
pub const DEFAULT_CROSS_LINKS: [&str; 2] = [
    "/mnt/medias1/cross-seed-links",
    "/mnt/medias2/cross-seed-links",
];
pub const DEFAULT_CLICK: &str = "https://navidrome.hyper.logikdev.fr";

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub qbt_base: String,
    pub qbt_user: String,
    pub qbt_password: String,
    pub torrent_dir: PathBuf,
    pub marker_dir: PathBuf,
    pub storage_root: PathBuf,
    pub cross_link_dirs: Vec<PathBuf>,
    pub seed_ratio: f64,
    pub seed_days: i64,
    pub max_deletions: usize,
    pub dry_run: bool,
    pub click: String,
    pub ntfy: NtfySettings,
}

/// `musique.env` (QBT_USER/QBT_PASS bruts), le format que le bash sourçait.
pub fn parse_secret(text: &str) -> Result<(String, String), String> {
    let mut user = None;
    let mut password = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value
            .trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .to_string();
        match key.trim() {
            "QBT_USER" => user = Some(value),
            "QBT_PASS" => password = Some(value),
            _ => {}
        }
    }
    match (user, password) {
        (Some(user), Some(password)) => Ok((user, password)),
        (None, _) => Err("musique.env sans QBT_USER".into()),
        (_, None) => Err("musique.env sans QBT_PASS".into()),
    }
}

pub fn from_env(env: &HashMap<String, String>, secret: &str) -> Result<Settings, String> {
    let (qbt_user, qbt_password) = parse_secret(secret)?;
    let qbt_base =
        env_string(env, "CLASSIQUE_QBT_BASE").ok_or("CLASSIQUE_QBT_BASE requis".to_string())?;
    let seed_ratio = match env_string(env, "CLASSIQUE_SEED_RATIO") {
        None => 2.0,
        Some(raw) => raw
            .parse::<f64>()
            .map_err(|e| format!("CLASSIQUE_SEED_RATIO invalide ({raw}) : {e}"))?,
    };
    let cross_link_dirs = match env_string(env, "CLASSIQUE_CROSS_LINKS") {
        None => DEFAULT_CROSS_LINKS.map(PathBuf::from).to_vec(),
        Some(raw) => raw
            .split(':')
            .filter(|part| !part.is_empty())
            .map(PathBuf::from)
            .collect(),
    };
    Ok(Settings {
        qbt_base,
        qbt_user,
        qbt_password,
        torrent_dir: PathBuf::from(
            env_string(env, "CLASSIQUE_TORRENT_DIR").unwrap_or_else(|| DEFAULT_TORRENT_DIR.into()),
        ),
        marker_dir: PathBuf::from(
            env_string(env, "CLASSIQUE_MARKER_DIR").unwrap_or_else(|| DEFAULT_MARKER_DIR.into()),
        ),
        storage_root: PathBuf::from(
            env_string(env, "CLASSIQUE_STORAGE_ROOT")
                .unwrap_or_else(|| DEFAULT_STORAGE_ROOT.into()),
        ),
        cross_link_dirs,
        seed_ratio,
        seed_days: env_number(env, "CLASSIQUE_SEED_DAYS", 30),
        max_deletions: env_number(env, "CLASSIQUE_MAX_DELETIONS", 5) as usize,
        dry_run: env
            .get("CLASSIQUE_DRY_RUN")
            .is_some_and(|value| value == "1"),
        click: env_string(env, "CLASSIQUE_CLICK").unwrap_or_else(|| DEFAULT_CLICK.into()),
        ntfy: NtfySettings::from_env(env),
    })
}

/// `''${VAR:-défaut}` : une variable vide vaut non définie.
fn env_string(env: &HashMap<String, String>, key: &str) -> Option<String> {
    env.get(key).filter(|value| !value.is_empty()).cloned()
}

/// `num()` du bash : tout ce qui n'est pas un entier non signé retombe sur le
/// défaut (le plafond ne doit pas être désarmé par une valeur illisible).
fn env_number(env: &HashMap<String, String>, key: &str, default: i64) -> i64 {
    let Some(raw) = env_string(env, key) else {
        return default;
    };
    if !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return default;
    }
    raw.parse::<i64>().unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "QBT_USER=logikdev\nQBT_PASS=p@ss word\n";
    const BASE: &str = "http://10.200.0.2:8090";

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        let mut map: HashMap<String, String> = HashMap::new();
        map.insert("CLASSIQUE_QBT_BASE".to_string(), BASE.to_string());
        for (key, value) in pairs {
            map.insert((*key).to_string(), (*value).to_string());
        }
        map
    }

    #[test]
    fn defaults_mirror_the_bash_reaper() {
        let s = from_env(&env(&[]), SECRET).unwrap();
        assert_eq!(s.qbt_base, BASE);
        assert_eq!(s.qbt_user, "logikdev");
        assert_eq!(s.qbt_password, "p@ss word");
        assert_eq!(s.torrent_dir, PathBuf::from(DEFAULT_TORRENT_DIR));
        assert_eq!(s.marker_dir, PathBuf::from(DEFAULT_MARKER_DIR));
        assert_eq!(s.storage_root, PathBuf::from(DEFAULT_STORAGE_ROOT));
        assert_eq!(
            s.cross_link_dirs,
            DEFAULT_CROSS_LINKS.map(PathBuf::from).to_vec()
        );
        assert_eq!(s.seed_ratio, 2.0);
        assert_eq!(s.seed_days, 30);
        assert_eq!(s.max_deletions, 5);
        assert!(!s.dry_run);
        assert_eq!(s.click, DEFAULT_CLICK);
        assert_eq!(s.ntfy, NtfySettings::from_env(&env(&[])));
    }

    #[test]
    fn environment_overrides_every_setting() {
        let s = from_env(
            &env(&[
                ("CLASSIQUE_QBT_BASE", "http://127.0.0.1:9999"),
                ("CLASSIQUE_TORRENT_DIR", "/tmp/torrents"),
                ("CLASSIQUE_MARKER_DIR", "/tmp/markers"),
                ("CLASSIQUE_STORAGE_ROOT", "/tmp/storage"),
                ("CLASSIQUE_CROSS_LINKS", "/tmp/l1:/tmp/l2"),
                ("CLASSIQUE_SEED_RATIO", "3.5"),
                ("CLASSIQUE_SEED_DAYS", "10"),
                ("CLASSIQUE_MAX_DELETIONS", "2"),
                ("CLASSIQUE_DRY_RUN", "1"),
                ("CLASSIQUE_CLICK", "https://exemple.test"),
                ("NTFY_URL", "http://127.0.0.1:1"),
                ("NTFY_SPOOL_DIR", "/tmp/spool"),
                ("NTFY_ATTEMPT_DELAYS", "0"),
            ]),
            SECRET,
        )
        .unwrap();
        assert_eq!(s.qbt_base, "http://127.0.0.1:9999");
        assert_eq!(s.torrent_dir, PathBuf::from("/tmp/torrents"));
        assert_eq!(s.marker_dir, PathBuf::from("/tmp/markers"));
        assert_eq!(s.storage_root, PathBuf::from("/tmp/storage"));
        assert_eq!(
            s.cross_link_dirs,
            vec![PathBuf::from("/tmp/l1"), PathBuf::from("/tmp/l2")]
        );
        assert_eq!(s.seed_ratio, 3.5);
        assert_eq!(s.seed_days, 10);
        assert_eq!(s.max_deletions, 2);
        assert!(s.dry_run);
        assert_eq!(s.click, "https://exemple.test");
        assert_eq!(s.ntfy.url, "http://127.0.0.1:1");
        assert_eq!(s.ntfy.spool_dir, PathBuf::from("/tmp/spool"));
        assert_eq!(s.ntfy.attempt_delays, vec![0]);
    }

    #[test]
    fn non_numeric_thresholds_fall_back_like_the_bash_num_helper() {
        for raw in ["", "abc", "12x", "-1", "1.5"] {
            let s = from_env(&env(&[("CLASSIQUE_SEED_DAYS", raw)]), SECRET).unwrap();
            assert_eq!(s.seed_days, 30, "CLASSIQUE_SEED_DAYS={raw}");
            let s = from_env(&env(&[("CLASSIQUE_MAX_DELETIONS", raw)]), SECRET).unwrap();
            assert_eq!(s.max_deletions, 5, "CLASSIQUE_MAX_DELETIONS={raw}");
        }
        let s = from_env(
            &env(&[
                ("CLASSIQUE_SEED_DAYS", "007"),
                ("CLASSIQUE_MAX_DELETIONS", "0"),
            ]),
            SECRET,
        )
        .unwrap();
        assert_eq!(s.seed_days, 7);
        assert_eq!(s.max_deletions, 0);
    }

    #[test]
    fn empty_cross_links_fall_back_to_the_two_medias_roots() {
        let s = from_env(&env(&[("CLASSIQUE_CROSS_LINKS", "")]), SECRET).unwrap();
        assert_eq!(
            s.cross_link_dirs,
            DEFAULT_CROSS_LINKS.map(PathBuf::from).to_vec()
        );
    }

    #[test]
    fn dry_run_only_for_the_bash_sentinel() {
        for (raw, expected) in [("1", true), ("0", false), ("true", false), ("", false)] {
            let s = from_env(&env(&[("CLASSIQUE_DRY_RUN", raw)]), SECRET).unwrap();
            assert_eq!(s.dry_run, expected, "CLASSIQUE_DRY_RUN={raw}");
        }
    }

    #[test]
    fn invalid_ratio_is_a_named_error() {
        let err = from_env(&env(&[("CLASSIQUE_SEED_RATIO", "abc")]), SECRET).unwrap_err();
        assert!(
            err.contains("CLASSIQUE_SEED_RATIO"),
            "erreur inattendue : {err}"
        );
    }

    #[test]
    fn missing_qbt_base_is_a_named_error() {
        let err = from_env(&HashMap::new(), SECRET).unwrap_err();
        assert!(
            err.contains("CLASSIQUE_QBT_BASE"),
            "erreur inattendue : {err}"
        );
    }

    #[test]
    fn secret_must_carry_user_and_password() {
        assert!(parse_secret("QBT_USER=a\n").is_err());
        assert!(parse_secret("QBT_PASS=b\n").is_err());
        assert!(parse_secret("").is_err());
        let (user, password) = parse_secret("QBT_USER=a\nQBT_PASS=b\n").unwrap();
        assert_eq!((user.as_str(), password.as_str()), ("a", "b"));
    }
}
