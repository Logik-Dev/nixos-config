use super::config::Settings;
use super::publish;
use super::spool::{self, Entry};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Same TTL as the bash `find -mmin +60`: a `.part` this old can only come
/// from a publisher killed between the write and the rename.
pub const STALE_PART_AGE: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, PartialEq)]
pub struct DrainReport {
    pub replayed: usize,
    pub quarantined: usize,
    pub pending: usize,
    pub oldest_age: u64,
}

/// Replays the spool once and publishes the spool-depth metrics. Per-message
/// failures never abort the pass; only the metrics write can fail (the unit's
/// onFailure must fire if the dead-man goes blind, not when a message waits
/// for the next pass).
pub fn run(cfg: &Settings, log: &mut dyn Write) -> Result<DrainReport, String> {
    let agent = publish::agent();
    let now = SystemTime::now();

    purge_stale_parts(&cfg.spool_dir, now);

    let mut replayed = 0;
    let mut quarantined = 0;
    for path in message_files(&cfg.spool_dir) {
        let Ok(raw) = fs::read(&path) else {
            let _ = writeln!(log, "ntfy-spool: {} illisible", path.display());
            continue;
        };
        let Some(entry) = Entry::parse(&raw) else {
            let bad = path.with_extension("msg.bad");
            let _ = fs::rename(&path, &bad);
            let _ = writeln!(
                log,
                "ntfy-spool: {} illisible (pas de Topic:), mis de côté en .bad",
                path.display()
            );
            quarantined += 1;
            continue;
        };
        if publish::post(&agent, &cfg.url, &entry.topic, &entry.headers, &entry.body).is_ok() {
            let _ = fs::remove_file(&path);
            let _ = writeln!(
                log,
                "ntfy-spool: rejoué sur {} — {}",
                entry.topic,
                entry.title()
            );
            replayed += 1;
        }
    }

    let pending = message_files(&cfg.spool_dir).len();
    let oldest_age = oldest_age(&cfg.spool_dir, now);
    write_metrics(&cfg.textfile_dir, pending, oldest_age, spool::epoch(now))?;

    Ok(DrainReport {
        replayed,
        quarantined,
        pending,
        oldest_age,
    })
}

/// Byte-for-byte the textfile the bash drain produced; `ntfy-spool.prom` is
/// served forever by node-exporter, so the timestamp must be refreshed on
/// every pass or the dead-man (`VpnMonitorMissing`-style freshness check)
/// would read a frozen value.
pub fn render_metrics(pending: usize, oldest_age: u64, now: u64) -> String {
    format!(
        "# HELP ntfy_spool_pending Notifications ntfy non publiées en attente de rejeu.\n\
         # TYPE ntfy_spool_pending gauge\n\
         ntfy_spool_pending {pending}\n\
         # HELP ntfy_spool_oldest_age_seconds Âge du message en attente le plus ancien.\n\
         # TYPE ntfy_spool_oldest_age_seconds gauge\n\
         ntfy_spool_oldest_age_seconds {oldest_age}\n\
         # HELP ntfy_spool_drain_timestamp_seconds Dernier passage du drain (dead-man).\n\
         # TYPE ntfy_spool_drain_timestamp_seconds gauge\n\
         ntfy_spool_drain_timestamp_seconds {now}\n"
    )
}

fn write_metrics(dir: &Path, pending: usize, oldest_age: u64, now: u64) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|err| format!("textfile {} : {err}", dir.display()))?;
    let tmp = dir.join(".ntfy-spool.prom.tmp");
    let target = dir.join("ntfy-spool.prom");
    fs::write(&tmp, render_metrics(pending, oldest_age, now))
        .map_err(|err| format!("textfile {} : {err}", tmp.display()))?;
    fs::rename(&tmp, &target).map_err(|err| format!("textfile {} : {err}", target.display()))?;
    Ok(())
}

fn purge_stale_parts(dir: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.extension().is_none_or(|ext| ext != "part") {
            continue;
        }
        let Ok(metadata) = path.metadata() else {
            continue;
        };
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        if now
            .duration_since(modified)
            .is_ok_and(|age| age > STALE_PART_AGE)
        {
            let _ = fs::remove_file(&path);
        }
    }
}

fn message_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "msg"))
        .collect();
    // The bash glob is sorted; keep the replay order deterministic.
    files.sort();
    files
}

fn oldest_age(dir: &Path, now: SystemTime) -> u64 {
    message_files(dir)
        .iter()
        .filter_map(|path| path.metadata().and_then(|meta| meta.modified()).ok())
        .filter_map(|modified| now.duration_since(modified).ok())
        .map(|age| age.as_secs())
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ntfy::config::Settings;
    use std::time::Duration;

    fn settings(url: &str, spool: &Path) -> Settings {
        Settings {
            url: url.into(),
            spool_dir: spool.to_path_buf(),
            textfile_dir: spool.join("textfile"),
            attempt_delays: vec![0],
        }
    }

    fn write_msg(dir: &Path, name: &str, raw: &str, age: Option<Duration>) {
        let path = dir.join(name);
        fs::write(&path, raw).unwrap();
        if let Some(age) = age {
            let handle = fs::File::options().write(true).open(&path).unwrap();
            handle.set_modified(SystemTime::now() - age).unwrap();
        }
    }

    #[test]
    fn metrics_are_the_exact_historical_textfile() {
        let rendered = render_metrics(2, 3600, 1_800_000_000);
        let expected = "\
# HELP ntfy_spool_pending Notifications ntfy non publiées en attente de rejeu.
# TYPE ntfy_spool_pending gauge
ntfy_spool_pending 2
# HELP ntfy_spool_oldest_age_seconds Âge du message en attente le plus ancien.
# TYPE ntfy_spool_oldest_age_seconds gauge
ntfy_spool_oldest_age_seconds 3600
# HELP ntfy_spool_drain_timestamp_seconds Dernier passage du drain (dead-man).
# TYPE ntfy_spool_drain_timestamp_seconds gauge
ntfy_spool_drain_timestamp_seconds 1800000000
";
        assert_eq!(rendered, expected);
    }

    #[test]
    fn replay_removes_message_and_posts_it_verbatim() {
        let stub = crate::ntfy::tests_support::Stub::start_sequence(vec![200]);
        let dir = spool::tests::temp_dir("drain-unit-ok");
        write_msg(
            &dir,
            "1700000000-1-1.msg",
            "Topic: backup-verify\nTitle: Backup verify\nPriority: default\nTags: white_check_mark\n\ncorps",
            None,
        );
        let mut log = Vec::new();
        let report = run(&settings(&stub.url(), &dir), &mut log).unwrap();

        assert_eq!(report.replayed, 1);
        assert_eq!(report.pending, 0);
        assert!(!dir.join("1700000000-1-1.msg").exists());
        assert!(!dir.join("1700000000-1-1.msg.bad").exists());
        let requests = stub.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].target, "/backup-verify");
        assert_eq!(requests[0].body, b"corps");
        assert!(
            String::from_utf8_lossy(&log).contains("rejoué sur backup-verify"),
            "journal : {}",
            String::from_utf8_lossy(&log)
        );
        assert!(dir.join("textfile/ntfy-spool.prom").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_replay_keeps_the_message_silently() {
        let dir = spool::tests::temp_dir("drain-unit-down");
        // Port fermé : rien n'écoute, le POST échoue.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        write_msg(
            &dir,
            "1700000000-1-1.msg",
            "Topic: a\nTitle: A\nPriority: low\nTags: x\n\ncorps",
            Some(Duration::from_secs(60)),
        );
        let mut log = Vec::new();
        let report = run(&settings(&format!("http://{addr}"), &dir), &mut log).unwrap();

        assert_eq!(report.replayed, 0);
        assert_eq!(report.pending, 1);
        assert_eq!(report.oldest_age, 60);
        assert!(dir.join("1700000000-1-1.msg").exists());
        assert!(
            log.is_empty(),
            "un rejeu raté reste silencieux (métrique pending > 0), obtenu : {}",
            String::from_utf8_lossy(&log)
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn topicless_file_is_quarantined_and_stale_parts_purged() {
        let stub = crate::ntfy::tests_support::Stub::start_sequence(vec![200]);
        let dir = spool::tests::temp_dir("drain-unit-bad");
        write_msg(&dir, "a.msg", "Title: sans topic\n\ncorps", None);
        write_msg(
            &dir,
            "vieux.part",
            "orphelin",
            Some(STALE_PART_AGE + Duration::from_secs(60)),
        );
        write_msg(&dir, "frais.part", "frais", None);
        let mut log = Vec::new();
        let report = run(&settings(&stub.url(), &dir), &mut log).unwrap();

        assert_eq!(report.quarantined, 1);
        assert!(dir.join("a.msg.bad").exists());
        assert!(!dir.join("vieux.part").exists());
        assert!(dir.join("frais.part").exists());
        assert!(String::from_utf8_lossy(&log).contains("illisible"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_directories_still_publish_a_fresh_timestamp() {
        let stub = crate::ntfy::tests_support::Stub::start_sequence(vec![200]);
        let root = spool::tests::temp_dir("drain-unit-missing");
        let cfg = settings(&stub.url(), &root.join("absent"));
        let mut log = Vec::new();
        let report = run(&cfg, &mut log).unwrap();
        assert_eq!(report.pending, 0);
        let prom = fs::read_to_string(root.join("absent/textfile/ntfy-spool.prom")).unwrap();
        assert!(prom.contains("ntfy_spool_pending 0"));
        let _ = fs::remove_dir_all(&root);
    }
}
