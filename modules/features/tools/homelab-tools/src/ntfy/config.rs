use std::collections::HashMap;
use std::path::PathBuf;

pub const DEFAULT_URL: &str = "http://localhost:2586";
pub const DEFAULT_SPOOL_DIR: &str = "/var/lib/ntfy-spool";
pub const DEFAULT_TEXTFILE_DIR: &str = "/var/lib/node-exporter-textfile";

/// Same schedule as the bash `push_ntfy` (attemptDelays = "0 1 2 5"): the
/// first attempt is immediate, the three others sleep 1 + 2 + 5 s, and each
/// POST can burn 5 s of timeout — worst case 28 s, well inside the 90 s
/// DefaultTimeoutStartSec of the oneshot units that call this.
pub const DEFAULT_ATTEMPT_DELAYS: [u64; 4] = [0, 1, 2, 5];

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub url: String,
    pub spool_dir: PathBuf,
    pub textfile_dir: PathBuf,
    pub attempt_delays: Vec<u64>,
}

impl Settings {
    pub fn from_env(env: &HashMap<String, String>) -> Settings {
        Settings {
            url: env_string(env, "NTFY_URL", DEFAULT_URL),
            spool_dir: PathBuf::from(env_string(env, "NTFY_SPOOL_DIR", DEFAULT_SPOOL_DIR)),
            textfile_dir: PathBuf::from(env_string(env, "NTFY_TEXTFILE_DIR", DEFAULT_TEXTFILE_DIR)),
            attempt_delays: env_delays(env),
        }
    }
}

/// `''${VAR:-défaut}` semantics: an empty variable is treated as unset.
fn env_string(env: &HashMap<String, String>, key: &str, default: &str) -> String {
    env.get(key)
        .filter(|value| !value.is_empty())
        .cloned()
        .unwrap_or_else(|| default.to_string())
}

fn env_delays(env: &HashMap<String, String>) -> Vec<u64> {
    let Some(raw) = env.get("NTFY_ATTEMPT_DELAYS") else {
        return DEFAULT_ATTEMPT_DELAYS.to_vec();
    };
    let parsed: Option<Vec<u64>> = raw
        .split_whitespace()
        .map(|part| part.parse().ok())
        .collect();
    match parsed {
        Some(delays) if !delays.is_empty() => delays,
        _ => DEFAULT_ATTEMPT_DELAYS.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn defaults_mirror_the_bash_publisher() {
        let cfg = Settings::from_env(&env(&[]));
        assert_eq!(cfg.url, "http://localhost:2586");
        assert_eq!(cfg.spool_dir, PathBuf::from("/var/lib/ntfy-spool"));
        assert_eq!(
            cfg.textfile_dir,
            PathBuf::from("/var/lib/node-exporter-textfile")
        );
        assert_eq!(cfg.attempt_delays, vec![0, 1, 2, 5]);
    }

    #[test]
    fn environment_overrides_every_setting() {
        let cfg = Settings::from_env(&env(&[
            ("NTFY_URL", "http://127.0.0.1:9999"),
            ("NTFY_SPOOL_DIR", "/tmp/spool"),
            ("NTFY_TEXTFILE_DIR", "/tmp/textfile"),
            ("NTFY_ATTEMPT_DELAYS", "0 0"),
        ]));
        assert_eq!(cfg.url, "http://127.0.0.1:9999");
        assert_eq!(cfg.spool_dir, PathBuf::from("/tmp/spool"));
        assert_eq!(cfg.textfile_dir, PathBuf::from("/tmp/textfile"));
        assert_eq!(cfg.attempt_delays, vec![0, 0]);
    }

    #[test]
    fn empty_values_fall_back_to_defaults() {
        let cfg = Settings::from_env(&env(&[("NTFY_URL", ""), ("NTFY_SPOOL_DIR", "")]));
        assert_eq!(cfg.url, DEFAULT_URL);
        assert_eq!(cfg.spool_dir, PathBuf::from(DEFAULT_SPOOL_DIR));
    }

    #[test]
    fn invalid_delay_seam_falls_back_instead_of_breaking_production() {
        for raw in ["", "0 x 2", "abc"] {
            let cfg = Settings::from_env(&env(&[("NTFY_ATTEMPT_DELAYS", raw)]));
            assert_eq!(cfg.attempt_delays, DEFAULT_ATTEMPT_DELAYS.to_vec());
        }
    }

    #[test]
    fn default_sleep_budget_is_eight_seconds() {
        assert_eq!(DEFAULT_ATTEMPT_DELAYS.iter().sum::<u64>(), 8);
    }
}
