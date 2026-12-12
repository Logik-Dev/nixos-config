use std::collections::HashMap;

const GB: i64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub torznab: Vec<String>,
    pub qbt_base: String,
    pub qbt_user: String,
    pub qbt_password: String,
    pub max_adds: i64,
    pub min_seeders: i64,
    pub min_leechers: i64,
    pub max_size: i64,
    pub max_total: i64,
    pub min_free: i64,
    pub clean_ratio: f64,
    pub clean_days: f64,
    pub fresh_weight: f64,
    pub fresh_halflife_h: f64,
    pub save_path: String,
    /// Répertoires des liens cross-seed : un contenu purgé qui est leur cible
    /// doit aussi voir ses doublons supprimés (sinon liens morts → `error`).
    pub cross_link_dirs: Vec<std::path::PathBuf>,
    pub allowed_prefixes: Vec<String>,
    pub storage_path: String,
    pub add_delay_ms: u64,
    pub dry_run: bool,
}

pub fn parse_qbt_url(raw: &str) -> Result<(String, String, String), String> {
    let (_, url) = raw
        .split_once(':')
        .ok_or_else(|| format!("URL qBittorrent invalide : {raw}"))?;
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| format!("URL qBittorrent invalide : {raw}"))?;
    let authority = rest.split('/').next().unwrap_or("");
    let (userinfo, hostport) = match authority.rsplit_once('@') {
        Some((userinfo, hostport)) => (Some(userinfo), hostport),
        None => (None, authority),
    };
    if hostport.is_empty() {
        return Err(format!("URL qBittorrent sans hôte : {raw}"));
    }
    let (user, password) = match userinfo {
        None => (String::new(), String::new()),
        Some(userinfo) => match userinfo.split_once(':') {
            Some((user, password)) => (percent_decode(user), percent_decode(password)),
            None => (percent_decode(userinfo), String::new()),
        },
    };
    Ok((format!("{scheme}://{hostport}"), user, password))
}

pub fn parse_secret(json: &str) -> Result<(Vec<String>, String, String, String), String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("secret JSON invalide : {e}"))?;
    let client = value
        .get("torrentClients")
        .and_then(|v| v.as_array())
        .and_then(|clients| clients.first())
        .and_then(|v| v.as_str())
        .ok_or("secret sans torrentClients")?;
    let (base, user, password) = parse_qbt_url(client)?;
    let torznab = value
        .get("torznab")
        .and_then(|v| v.as_array())
        .map(|feeds| {
            feeds
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    Ok((torznab, base, user, password))
}

pub fn from_secret(
    json: &str,
    env: &HashMap<String, String>,
    dry_run: bool,
) -> Result<Settings, String> {
    let (torznab, qbt_base, qbt_user, qbt_password) = parse_secret(json)?;
    let allowed_prefixes = env
        .get("FARMER_CAT_PREFIXES")
        .map(String::as_str)
        .unwrap_or("2,3,5,7")
        .split(',')
        .map(String::from)
        .collect();
    Ok(Settings {
        torznab,
        qbt_base,
        qbt_user,
        qbt_password,
        max_adds: env_int(env, "FARMER_MAX_ADDS", 5)?,
        min_seeders: env_int(env, "FARMER_MIN_SEEDERS", 1)?,
        min_leechers: env_int(env, "FARMER_MIN_LEECHERS", 0)?,
        max_size: env_int(env, "FARMER_MAX_SIZE_GB", 20)? * GB,
        max_total: env_int(env, "FARMER_MAX_TOTAL_GB", 100)? * GB,
        min_free: env_int(env, "FARMER_MIN_FREE_GB", 200)? * GB,
        clean_ratio: env_float(env, "FARMER_CLEAN_RATIO", 2.0)?,
        clean_days: env_float(env, "FARMER_CLEAN_DAYS", 14.0)?,
        fresh_weight: env_float(env, "FARMER_FRESH_WEIGHT", 2.0)?,
        fresh_halflife_h: env_float(env, "FARMER_FRESH_HALFLIFE_H", 6.0)?,
        save_path: env
            .get("FARMER_SAVE_PATH")
            .cloned()
            .unwrap_or_else(|| "/mnt/storage/medias/downloads/freeleech".into()),
        cross_link_dirs: env
            .get("FARMER_CROSS_LINKS")
            .map(|raw| {
                raw.split(':')
                    .filter(|s| !s.is_empty())
                    .map(std::path::PathBuf::from)
                    .collect::<Vec<_>>()
            })
            .filter(|dirs| !dirs.is_empty())
            .unwrap_or_else(|| {
                crate::classique::config::DEFAULT_CROSS_LINKS
                    .map(std::path::PathBuf::from)
                    .to_vec()
            }),
        allowed_prefixes,
        storage_path: "/mnt/storage".into(),
        add_delay_ms: 1000,
        dry_run,
    })
}

fn env_int(env: &HashMap<String, String>, key: &str, default: i64) -> Result<i64, String> {
    match env.get(key) {
        None => Ok(default),
        Some(raw) => raw
            .trim()
            .parse::<i64>()
            .map_err(|e| format!("{key} invalide ({raw}) : {e}")),
    }
}

fn env_float(env: &HashMap<String, String>, key: &str, default: f64) -> Result<f64, String> {
    match env.get(key) {
        None => Ok(default),
        Some(raw) => raw
            .trim()
            .parse::<f64>()
            .map_err(|e| format!("{key} invalide ({raw}) : {e}")),
    }
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(high), Some(low)) = (hex_value(bytes[i + 1]), hex_value(bytes[i + 2]))
        {
            out.push(high << 4 | low);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = r#"{
        "torrentClients": ["qbittorrent:http://logik%40dev:p%40ss%3Aword@127.0.0.1:8080"],
        "torznab": ["http://prowlarr:9696/1/api?apikey=x", "https://api.yggreborn.org/"]
    }"#;

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn qbt_url_splits_base_and_percent_decoded_credentials() {
        let (base, user, password) =
            parse_qbt_url("qbittorrent:http://logik%40dev:p%40ss%3Aword@127.0.0.1:8080").unwrap();
        assert_eq!(base, "http://127.0.0.1:8080");
        assert_eq!(user, "logik@dev");
        assert_eq!(password, "p@ss:word");
    }

    #[test]
    fn qbt_url_accepts_https_and_missing_port() {
        let (base, _, _) = parse_qbt_url("qbittorrent:https://qb.example.org").unwrap();
        assert_eq!(base, "https://qb.example.org");
    }

    #[test]
    fn qbt_url_rejects_garbage() {
        assert!(parse_qbt_url("qbittorrent:pas-une-url").is_err());
        assert!(parse_qbt_url("qbittorrent:http://user:pass@").is_err());
    }

    #[test]
    fn secret_yields_torznab_list_and_client() {
        let (torznab, base, user, password) = parse_secret(SECRET).unwrap();
        assert_eq!(
            torznab,
            vec![
                "http://prowlarr:9696/1/api?apikey=x".to_string(),
                "https://api.yggreborn.org/".to_string()
            ]
        );
        assert_eq!(base, "http://127.0.0.1:8080");
        assert_eq!(user, "logik@dev");
        assert_eq!(password, "p@ss:word");
    }

    #[test]
    fn secret_rejects_missing_client_or_invalid_json() {
        assert!(parse_secret("{}").is_err());
        assert!(parse_secret(r#"{"torrentClients": []}"#).is_err());
        assert!(parse_secret("pas du json").is_err());
    }

    #[test]
    fn defaults_mirror_the_python_farmer() {
        let s = from_secret(SECRET, &env(&[]), false).unwrap();
        assert_eq!(s.max_adds, 5);
        assert_eq!(s.min_seeders, 1);
        assert_eq!(s.min_leechers, 0);
        assert_eq!(s.max_size, 20 * GB);
        assert_eq!(s.max_total, 100 * GB);
        assert_eq!(s.min_free, 200 * GB);
        assert_eq!(s.clean_ratio, 2.0);
        assert_eq!(s.clean_days, 14.0);
        assert_eq!(s.fresh_weight, 2.0);
        assert_eq!(s.fresh_halflife_h, 6.0);
        assert_eq!(s.save_path, "/mnt/storage/medias/downloads/freeleech");
        assert_eq!(
            s.cross_link_dirs,
            vec![
                std::path::PathBuf::from("/mnt/medias1/cross-seed-links"),
                std::path::PathBuf::from("/mnt/medias2/cross-seed-links")
            ]
        );
        assert_eq!(s.allowed_prefixes, ["2", "3", "5", "7"]);
        assert_eq!(s.storage_path, "/mnt/storage");
        assert_eq!(s.add_delay_ms, 1000);
        assert!(!s.dry_run);
    }

    #[test]
    fn environment_overrides_defaults() {
        let s = from_secret(
            SECRET,
            &env(&[
                ("FARMER_MAX_ADDS", "15"),
                ("FARMER_MIN_SEEDERS", "2"),
                ("FARMER_MAX_SIZE_GB", "5"),
                ("FARMER_CLEAN_RATIO", "3.0"),
                ("FARMER_CLEAN_DAYS", "30"),
                ("FARMER_SAVE_PATH", "/autre/chemin"),
                ("FARMER_CROSS_LINKS", "/tmp/l1:/tmp/l2"),
                ("FARMER_CAT_PREFIXES", "2,7"),
            ]),
            true,
        )
        .unwrap();
        assert_eq!(s.max_adds, 15);
        assert_eq!(s.min_seeders, 2);
        assert_eq!(s.max_size, 5 * GB);
        assert_eq!(s.clean_ratio, 3.0);
        assert_eq!(s.clean_days, 30.0);
        assert_eq!(s.save_path, "/autre/chemin");
        assert_eq!(
            s.cross_link_dirs,
            vec![
                std::path::PathBuf::from("/tmp/l1"),
                std::path::PathBuf::from("/tmp/l2")
            ]
        );
        assert_eq!(s.allowed_prefixes, ["2", "7"]);
        assert!(s.dry_run);
    }

    #[test]
    fn invalid_number_is_a_named_error() {
        let err = from_secret(SECRET, &env(&[("FARMER_MAX_ADDS", "abc")]), false).unwrap_err();
        assert!(err.contains("FARMER_MAX_ADDS"), "erreur inattendue : {err}");
    }
}
