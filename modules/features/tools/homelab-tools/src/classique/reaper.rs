use crate::classique::config::{self, Settings};
use crate::classique::cross_seed;
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq)]
pub struct Torrent {
    pub hash: String,
    pub name: String,
    pub content_path: String,
    pub ratio: f64,
    pub completion_on: i64,
    pub amount_left: i64,
}

pub fn parse_torrents(json: &str) -> Result<Vec<Torrent>, String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("JSON qBittorrent invalide : {e}"))?;
    let array = value
        .as_array()
        .ok_or("JSON qBittorrent inattendu (tableau attendu)")?;
    Ok(array
        .iter()
        .map(|torrent| Torrent {
            hash: value_str(torrent, "hash"),
            name: value_str(torrent, "name"),
            content_path: value_str(torrent, "content_path"),
            ratio: torrent.get("ratio").and_then(|v| v.as_f64()).unwrap_or(0.0),
            completion_on: value_int(torrent, "completion_on"),
            amount_left: value_int(torrent, "amount_left"),
        })
        .collect())
}

fn value_str(torrent: &serde_json::Value, key: &str) -> String {
    torrent
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

fn value_int(torrent: &serde_json::Value, key: &str) -> i64 {
    torrent
        .get(key)
        .and_then(|v| v.as_i64().or_else(|| v.as_u64().map(|n| n as i64)))
        .unwrap_or(0)
}

/// `amount_left == 0 and completion_on > 0` puis ratio OU âge.
pub fn is_candidate(torrent: &Torrent, now: i64, ratio: f64, days: i64) -> bool {
    torrent.amount_left == 0
        && torrent.completion_on > 0
        && (torrent.ratio >= ratio || now - torrent.completion_on >= days * 86400)
}

/// `(((.ratio // 0) * 100 | floor) / 100)`, rendu comme jq.
pub fn display_ratio(ratio: f64) -> String {
    format!("{}", (ratio * 100.0).floor() / 100.0)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Delete,
    SingleFile,
    Blocked(String),
}

/// Gardes du bash, dans l'ordre : pas un dossier, hors `torrent_dir`, sans
/// marqueur, cible d'un lien cross-seed.
pub fn verdict(
    torrent: &Torrent,
    torrent_dir: &Path,
    marker_dir: &Path,
    cross_hit: bool,
) -> Verdict {
    let content_path = Path::new(&torrent.content_path);
    if !content_path.is_dir() {
        return Verdict::SingleFile;
    }
    if content_path == torrent_dir || !content_path.starts_with(torrent_dir) {
        return Verdict::Blocked(format!("hors {}", torrent_dir.display()));
    }
    if !marker_dir.join(&torrent.hash).exists() {
        return Verdict::Blocked("sans marqueur".into());
    }
    if cross_hit {
        return Verdict::Blocked("cross-seed détecté".into());
    }
    Verdict::Delete
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Counters {
    pub deleted: usize,
    pub blocked: usize,
    pub failed: usize,
}

pub fn run(
    settings: &Settings,
    sleep: &dyn Fn(u64),
    log: &mut dyn Write,
) -> Result<Counters, String> {
    let agent = crate::qbt::agent();
    let sid = crate::qbt::login(
        &agent,
        &settings.qbt_base,
        &settings.qbt_user,
        &settings.qbt_password,
    )
    .map_err(|_| "échec de connexion qBittorrent, reaper reporté".to_string())?;

    let info = fetch_info(&agent, &settings.qbt_base, &sid)
        .map_err(|_| "réponse qBittorrent illisible, reaper reporté".to_string())?;
    let torrents = parse_torrents(&info)
        .map_err(|_| "réponse qBittorrent illisible, reaper reporté".to_string())?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let targets = cross_seed::collect_targets(&settings.cross_link_dirs);
    let branch_list = cross_seed::branches(&settings.cross_link_dirs);

    let mut deleted = 0usize;
    let mut blocked = 0usize;
    let mut failed = 0usize;
    let mut blocked_msg = String::new();

    for torrent in &torrents {
        if torrent.hash.is_empty() {
            continue;
        }
        if !is_candidate(torrent, now, settings.seed_ratio, settings.seed_days) {
            continue;
        }
        let cross_hit = cross_seed::hits(
            Path::new(&torrent.content_path),
            &targets,
            &settings.storage_root,
            &branch_list,
        );
        match verdict(
            torrent,
            &settings.torrent_dir,
            &settings.marker_dir,
            cross_hit,
        ) {
            Verdict::SingleFile => {
                let _ = writeln!(log, "single-file, ignoré (jamais purgé) : {}", torrent.name);
            }
            Verdict::Blocked(reason) => {
                let _ = writeln!(log, "seuil atteint, conservé ({reason}) : {}", torrent.name);
                blocked_msg.push_str(&format!("{} — {reason}\n", torrent.name));
                blocked += 1;
            }
            Verdict::Delete => {
                if deleted >= settings.max_deletions {
                    let _ = writeln!(
                        log,
                        "plafond CLASSIQUE_MAX_DELETIONS={} atteint, le reste attend la prochaine passe",
                        settings.max_deletions
                    );
                    break;
                }
                let age = (now - torrent.completion_on) / 86400;
                let ratio = display_ratio(torrent.ratio);
                if settings.dry_run {
                    let _ = writeln!(
                        log,
                        "dry-run : supprimerait (ratio {ratio}, {age} j) : {}",
                        torrent.name
                    );
                    deleted += 1;
                    notify(
                        settings,
                        sleep,
                        log,
                        "musical_note",
                        "low",
                        &format!(
                            "DRY-RUN — suppression du seed classique (ratio {ratio}, {age} j) : {}",
                            torrent.name
                        ),
                    );
                    continue;
                }
                match delete(&agent, &settings.qbt_base, &sid, &torrent.hash) {
                    Ok(()) => {
                        deleted += 1;
                        let _ =
                            writeln!(log, "supprimé (ratio {ratio}, {age} j) : {}", torrent.name);
                        notify(
                            settings,
                            sleep,
                            log,
                            "wastebasket",
                            "low",
                            &format!("Seed purgé (ratio {ratio}, {age} j) : {}", torrent.name),
                        );
                    }
                    Err(code) => {
                        let _ = writeln!(log, "échec suppression (HTTP {code}) : {}", torrent.name);
                        failed += 1;
                    }
                }
            }
        }
    }

    if blocked > 0 {
        notify(
            settings,
            sleep,
            log,
            "warning",
            "default",
            &format!("Seuils atteints sans marqueur / cross-seed détecté :\n{blocked_msg}"),
        );
    }

    let _ = writeln!(
        log,
        "reaper : {deleted} purgé(s), {blocked} conservé(s), {failed} échec(s)"
    );
    if failed > 0 {
        return Err(format!("{failed} suppression(s) en échec"));
    }
    Ok(Counters {
        deleted,
        blocked,
        failed,
    })
}

pub fn run_from_env() -> Result<Counters, String> {
    let env: HashMap<String, String> = std::env::vars().collect();
    let credentials_dir = env
        .get("CREDENTIALS_DIRECTORY")
        .ok_or("CREDENTIALS_DIRECTORY requis (LoadCredential musique.env)")?;
    let secret_path = Path::new(credentials_dir).join("musique.env");
    let secret = std::fs::read_to_string(&secret_path)
        .map_err(|e| format!("secret illisible ({}) : {e}", secret_path.display()))?;
    let settings = config::from_env(&env, &secret)?;
    run(
        &settings,
        &|seconds| std::thread::sleep(Duration::from_secs(seconds)),
        &mut std::io::stdout(),
    )
}

fn fetch_info(agent: &ureq::Agent, base: &str, sid: &str) -> Result<String, String> {
    agent
        .get(&format!("{base}/api/v2/torrents/info?category=classique"))
        .header("Cookie", sid)
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())
}

/// `torrents/delete` `deleteFiles=true` ; le code HTTP est conservé pour le
/// journal (`curl -w '%{http_code}'`), `?` pour une panne de transport.
fn delete(agent: &ureq::Agent, base: &str, sid: &str, hash: &str) -> Result<(), String> {
    agent
        .post(&format!("{base}/api/v2/torrents/delete"))
        .header("Cookie", sid)
        .send_form([("hashes", hash), ("deleteFiles", "true")])
        .map_err(|e| match &e {
            ureq::Error::StatusCode(code) => code.to_string(),
            _ => "?".to_string(),
        })?;
    Ok(())
}

/// Même enveloppe que l'ancien `homelab-tools ntfy publish` : succès ou spool,
/// jamais d'échec qui remonte (le message passe avant la sortie du reaper).
fn notify(
    settings: &Settings,
    sleep: &dyn Fn(u64),
    log: &mut dyn Write,
    tags: &str,
    priority: &str,
    body: &str,
) {
    let request = crate::ntfy::publish::Request {
        topic: "musique".into(),
        title: "🎼 Musique classique".into(),
        tags: tags.into(),
        priority: priority.into(),
        click: Some(settings.click.clone()),
        actions: None,
        body: body.as_bytes().to_vec(),
    };
    crate::ntfy::publish::run(&settings.ntfy, &request, sleep, &mut *log);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ntfy::spool::tests::temp_dir;
    use std::fs;

    const NOW: i64 = 1_800_000_000;

    fn torrent(hash: &str, ratio: f64, completion_on: i64) -> Torrent {
        Torrent {
            hash: hash.into(),
            name: format!("Album {hash}"),
            content_path: format!("/mnt/storage/medias/downloads/classique/{hash}"),
            ratio,
            completion_on,
            amount_left: 0,
        }
    }

    #[test]
    fn torrents_json_parses_fields_and_defaults_missing_ones() {
        let json = r#"[
            {"hash":"AB","name":"un","content_path":"/x","ratio":2.5,"completion_on":100,"amount_left":0},
            {"hash":"CD","name":"deux"}
        ]"#;
        let torrents = parse_torrents(json).unwrap();
        assert_eq!(
            torrents[0],
            Torrent {
                hash: "AB".into(),
                name: "un".into(),
                content_path: "/x".into(),
                ratio: 2.5,
                completion_on: 100,
                amount_left: 0,
            }
        );
        assert_eq!(torrents[1].ratio, 0.0);
        assert_eq!(torrents[1].completion_on, 0);
        assert_eq!(torrents[1].amount_left, 0);
    }

    #[test]
    fn torrents_json_rejects_non_array() {
        assert!(parse_torrents("{}").is_err());
        assert!(parse_torrents("pas du json").is_err());
    }

    #[test]
    fn candidates_require_completion_and_ratio_or_age() {
        assert!(is_candidate(&torrent("a", 2.5, NOW - 86400), NOW, 2.0, 30));
        assert!(is_candidate(&torrent("b", 2.0, NOW), NOW, 2.0, 30));
        assert!(is_candidate(
            &torrent("c", 0.5, NOW - 30 * 86400),
            NOW,
            2.0,
            30
        ));
        assert!(!is_candidate(
            &torrent("d", 0.5, NOW - 29 * 86400),
            NOW,
            2.0,
            30
        ));

        let mut incomplete = torrent("e", 5.0, NOW - 31 * 86400);
        incomplete.amount_left = 42;
        assert!(!is_candidate(&incomplete, NOW, 2.0, 30));

        let mut undated = torrent("f", 5.0, 0);
        undated.completion_on = 0;
        assert!(!is_candidate(&undated, NOW, 2.0, 30));
    }

    #[test]
    fn display_ratio_floors_like_jq() {
        assert_eq!(display_ratio(2.999), "2.99");
        assert_eq!(display_ratio(2.5), "2.5");
        assert_eq!(display_ratio(3.0), "3");
        assert_eq!(display_ratio(0.0), "0");
    }

    #[test]
    fn verdict_applies_the_bash_guards_in_order() {
        let dir = temp_dir("reaper-verdict");
        let torrent_dir = dir.join("classique");
        let marker_dir = dir.join("prepared");
        fs::create_dir_all(&torrent_dir).unwrap();
        fs::create_dir_all(&marker_dir).unwrap();

        let album_dir = torrent_dir.join("Album");
        fs::create_dir_all(&album_dir).unwrap();
        fs::write(album_dir.join("track.flac"), b"x").unwrap();

        let mut album = torrent("HASH1", 2.5, NOW);
        album.content_path = album_dir.display().to_string();
        assert_eq!(
            verdict(&album, &torrent_dir, &marker_dir, false),
            Verdict::Blocked("sans marqueur".into())
        );

        fs::write(marker_dir.join("HASH1"), b"").unwrap();
        assert_eq!(
            verdict(&album, &torrent_dir, &marker_dir, false),
            Verdict::Delete
        );
        assert_eq!(
            verdict(&album, &torrent_dir, &marker_dir, true),
            Verdict::Blocked("cross-seed détecté".into())
        );

        let single = torrent_dir.join("single.flac");
        fs::write(&single, b"x").unwrap();
        let mut file_torrent = album.clone();
        file_torrent.content_path = single.display().to_string();
        assert_eq!(
            verdict(&file_torrent, &torrent_dir, &marker_dir, true),
            Verdict::SingleFile
        );

        let elsewhere = dir.join("ailleurs");
        fs::create_dir_all(&elsewhere).unwrap();
        let mut outside = album.clone();
        outside.content_path = elsewhere.display().to_string();
        assert_eq!(
            verdict(&outside, &torrent_dir, &marker_dir, true),
            Verdict::Blocked(format!("hors {}", torrent_dir.display()))
        );

        let mut at_root = album.clone();
        at_root.content_path = torrent_dir.display().to_string();
        assert_eq!(
            verdict(&at_root, &torrent_dir, &marker_dir, false),
            Verdict::Blocked(format!("hors {}", torrent_dir.display()))
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
