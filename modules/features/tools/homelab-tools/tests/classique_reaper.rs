mod common;

use common::{Request, Response, Stub};
use homelab_tools::classique::{config, reaper};
use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const SECRET: &str = "QBT_USER=user\nQBT_PASS=pass\n";

fn epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn info(items: Vec<String>) -> String {
    format!("[{}]", items.join(","))
}

fn torrent_json(
    hash: &str,
    name: &str,
    content_path: &Path,
    ratio: f64,
    completion_on: i64,
) -> String {
    format!(
        r#"{{"hash":"{hash}","name":"{name}","content_path":"{}","ratio":{ratio},"completion_on":{completion_on},"amount_left":0}}"#,
        content_path.display()
    )
}

fn stub(info_body: String, delete_status: u16) -> Stub {
    Stub::start(move |req: &Request| {
        let path = req.target.split('?').next().unwrap_or("");
        match path {
            "/api/v2/auth/login" => Response::ok("Ok.").with_header("Set-Cookie", "SID=abc"),
            "/api/v2/torrents/info" => Response::ok(info_body.clone()),
            "/api/v2/torrents/delete" => Response {
                status: delete_status,
                headers: Vec::new(),
                body: b"".to_vec(),
            },
            "/musique" => Response::ok(""),
            _ => Response {
                status: 404,
                headers: Vec::new(),
                body: b"not found".to_vec(),
            },
        }
    })
}

struct Fixture {
    _tempdir: common::TempDir,
    root: PathBuf,
    torrent_dir: PathBuf,
    marker_dir: PathBuf,
    storage_root: PathBuf,
    links: PathBuf,
    spool: PathBuf,
    log: Vec<u8>,
}

impl Fixture {
    fn new(tag: &str) -> Fixture {
        let dir = common::TempDir::new(tag);
        // Darwin : /var est un symlink vers /private/var, et le reaper
        // canonicalise les chemins avant de comparer (comme readlink -f).
        let root = fs::canonicalize(dir.path()).unwrap();
        let torrent_dir = root.join("storage/medias/downloads/classique");
        let marker_dir = root.join("var/musique/prepared");
        let storage_root = root.join("storage/medias");
        let links = root.join("medias1/cross-seed-links");
        let spool = root.join("spool");
        for path in [&torrent_dir, &marker_dir, &links, &spool] {
            fs::create_dir_all(path).unwrap();
        }
        Fixture {
            _tempdir: dir,
            root,
            torrent_dir,
            marker_dir,
            storage_root,
            links,
            spool,
            log: Vec::new(),
        }
    }

    fn album(&self, name: &str, hash: &str, with_marker: bool) -> PathBuf {
        let album = self.torrent_dir.join(name);
        fs::create_dir_all(&album).unwrap();
        fs::write(album.join("track.flac"), b"x").unwrap();
        if with_marker {
            fs::write(self.marker_dir.join(hash), b"").unwrap();
        }
        album
    }

    fn env(&self, stub: &Stub, overrides: &[(&str, &str)]) -> HashMap<String, String> {
        let mut env: HashMap<String, String> = HashMap::new();
        for (key, value) in [
            ("CLASSIQUE_QBT_BASE", stub.url()),
            (
                "CLASSIQUE_TORRENT_DIR",
                self.torrent_dir.display().to_string(),
            ),
            (
                "CLASSIQUE_MARKER_DIR",
                self.marker_dir.display().to_string(),
            ),
            (
                "CLASSIQUE_STORAGE_ROOT",
                self.storage_root.display().to_string(),
            ),
            ("CLASSIQUE_CROSS_LINKS", self.links.display().to_string()),
            ("NTFY_URL", stub.url()),
            ("NTFY_SPOOL_DIR", self.spool.display().to_string()),
            ("NTFY_ATTEMPT_DELAYS", "0".to_string()),
        ] {
            env.insert(key.to_string(), value);
        }
        for (key, value) in overrides {
            env.insert((*key).to_string(), (*value).to_string());
        }
        env
    }

    fn run(&mut self, env: &HashMap<String, String>) -> Result<reaper::Counters, String> {
        let settings = config::from_env(env, SECRET).unwrap();
        reaper::run(&settings, &|_| {}, &mut self.log)
    }

    fn log(&self) -> String {
        String::from_utf8_lossy(&self.log).into_owned()
    }
}

#[test]
fn deletes_marked_seed_and_notifies() {
    let mut fx = Fixture::new("reaper-delete");
    let album = fx.album("Album", "HASH1", true);
    let stub = stub(
        info(vec![torrent_json(
            "HASH1",
            "Album",
            &album,
            2.5,
            epoch() - 5 * 86400,
        )]),
        200,
    );
    let env = fx.env(&stub, &[]);
    let counters = fx.run(&env).unwrap();
    assert_eq!(
        (counters.deleted, counters.blocked, counters.failed),
        (1, 0, 0)
    );

    let infos = stub.requests_to("/api/v2/torrents/info");
    assert_eq!(infos.len(), 1);
    assert_eq!(infos[0].method, "GET");
    assert!(infos[0].target.contains("category=classique"));

    let deletes = stub.requests_to("/api/v2/torrents/delete");
    assert_eq!(deletes.len(), 1);
    let body = String::from_utf8_lossy(&deletes[0].body);
    assert!(body.contains("hashes=HASH1"), "{body}");
    assert!(body.contains("deleteFiles=true"), "{body}");
    assert_eq!(
        deletes[0].headers.get("cookie").map(String::as_str),
        Some("SID=abc")
    );

    let notifs = stub.requests_to("/musique");
    assert_eq!(notifs.len(), 1);
    assert_eq!(
        notifs[0].headers.get("title").map(String::as_str),
        Some("🎼 Musique classique")
    );
    assert_eq!(
        notifs[0].headers.get("tags").map(String::as_str),
        Some("wastebasket")
    );
    assert_eq!(
        notifs[0].headers.get("priority").map(String::as_str),
        Some("low")
    );
    assert_eq!(
        notifs[0].headers.get("click").map(String::as_str),
        Some("https://navidrome.hyper.logikdev.fr")
    );
    let notif_body = String::from_utf8_lossy(&notifs[0].body);
    assert!(
        notif_body.contains("Seed purgé (ratio 2.5, 5 j) : Album"),
        "{notif_body}"
    );

    let log = fx.log();
    assert!(log.contains("supprimé (ratio 2.5, 5 j) : Album"), "{log}");
    assert!(
        log.contains("reaper : 1 purgé(s), 0 conservé(s), 0 échec(s)"),
        "{log}"
    );
}

#[test]
fn age_alone_can_make_a_candidate() {
    let mut fx = Fixture::new("reaper-age");
    let album = fx.album("Vieux", "OLD1", true);
    let stub = stub(
        info(vec![torrent_json(
            "OLD1",
            "Vieux",
            &album,
            0.5,
            epoch() - 31 * 86400,
        )]),
        200,
    );
    let env = fx.env(&stub, &[]);
    let counters = fx.run(&env).unwrap();
    assert_eq!(
        (counters.deleted, counters.blocked, counters.failed),
        (1, 0, 0)
    );
    assert_eq!(stub.requests_to("/api/v2/torrents/delete").len(), 1);
}

#[test]
fn missing_marker_blocks_and_aggregates_warning() {
    let mut fx = Fixture::new("reaper-block");
    fx.album("Album A", "HASH1", false);
    fx.album("Album B", "HASH2", false);
    let stub = stub(
        info(vec![
            torrent_json(
                "HASH1",
                "Album A",
                &fx.torrent_dir.join("Album A"),
                3.0,
                epoch() - 40 * 86400,
            ),
            torrent_json(
                "HASH2",
                "Album B",
                &fx.torrent_dir.join("Album B"),
                3.0,
                epoch() - 40 * 86400,
            ),
        ]),
        200,
    );
    let env = fx.env(&stub, &[]);
    let counters = fx.run(&env).unwrap();
    assert_eq!(
        (counters.deleted, counters.blocked, counters.failed),
        (0, 2, 0)
    );
    assert!(stub.requests_to("/api/v2/torrents/delete").is_empty());

    let notifs = stub.requests_to("/musique");
    assert_eq!(notifs.len(), 1);
    assert_eq!(
        notifs[0].headers.get("tags").map(String::as_str),
        Some("warning")
    );
    assert_eq!(
        notifs[0].headers.get("priority").map(String::as_str),
        Some("default")
    );
    let body = String::from_utf8_lossy(&notifs[0].body);
    assert!(body.contains("Album A — sans marqueur"), "{body}");
    assert!(body.contains("Album B — sans marqueur"), "{body}");

    let log = fx.log();
    assert!(
        log.contains("seuil atteint, conservé (sans marqueur) : Album A"),
        "{log}"
    );
    assert!(
        log.contains("reaper : 0 purgé(s), 2 conservé(s), 0 échec(s)"),
        "{log}"
    );
}

#[test]
fn single_file_is_never_purged_nor_notified() {
    let mut fx = Fixture::new("reaper-single");
    let single = fx.torrent_dir.join("single.flac");
    fs::write(&single, b"x").unwrap();
    let stub = stub(
        info(vec![torrent_json(
            "SINGLE",
            "Un fichier",
            &single,
            5.0,
            epoch() - 90 * 86400,
        )]),
        200,
    );
    let env = fx.env(&stub, &[]);
    let counters = fx.run(&env).unwrap();
    assert_eq!(
        (counters.deleted, counters.blocked, counters.failed),
        (0, 0, 0)
    );
    assert!(stub.requests_to("/api/v2/torrents/delete").is_empty());
    assert!(stub.requests_to("/musique").is_empty());
    assert!(
        fx.log()
            .contains("single-file, ignoré (jamais purgé) : Un fichier"),
        "{}",
        fx.log()
    );
}

#[test]
fn torrent_outside_torrent_dir_is_blocked() {
    let mut fx = Fixture::new("reaper-outside");
    let elsewhere = fx.root.join("ailleurs/Album");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::write(fx.marker_dir.join("HASH1"), b"").unwrap();
    let stub = stub(
        info(vec![torrent_json(
            "HASH1",
            "Ailleurs",
            &elsewhere,
            3.0,
            epoch() - 40 * 86400,
        )]),
        200,
    );
    let env = fx.env(&stub, &[]);
    let counters = fx.run(&env).unwrap();
    assert_eq!(
        (counters.deleted, counters.blocked, counters.failed),
        (0, 1, 0)
    );
    assert!(stub.requests_to("/api/v2/torrents/delete").is_empty());
    let log = fx.log();
    assert!(
        log.contains(&format!(
            "conservé (hors {}) : Ailleurs",
            fx.torrent_dir.display()
        )),
        "{log}"
    );
}

#[test]
fn cross_seed_link_blocks_deletion() {
    let mut fx = Fixture::new("reaper-cross");
    let album = fx.album("Album", "HASH1", true);
    let branch = fx.root.join("medias1/medias/downloads/classique/Album");
    fs::create_dir_all(&branch).unwrap();
    let target = branch.join("track.flac");
    fs::write(&target, b"x").unwrap();
    let link_dir = fx.links.join("torrent-x");
    fs::create_dir_all(&link_dir).unwrap();
    symlink(&target, link_dir.join("track.flac")).unwrap();

    let stub = stub(
        info(vec![torrent_json(
            "HASH1",
            "Album",
            &album,
            3.0,
            epoch() - 40 * 86400,
        )]),
        200,
    );
    let env = fx.env(&stub, &[]);
    let counters = fx.run(&env).unwrap();
    assert_eq!(
        (counters.deleted, counters.blocked, counters.failed),
        (0, 1, 0)
    );
    assert!(stub.requests_to("/api/v2/torrents/delete").is_empty());
    assert!(
        fx.log().contains("conservé (cross-seed détecté) : Album"),
        "{}",
        fx.log()
    );
}

#[test]
fn dry_run_reports_without_mutating() {
    let mut fx = Fixture::new("reaper-dry");
    let album = fx.album("Album", "HASH1", true);
    let stub = stub(
        info(vec![torrent_json(
            "HASH1",
            "Album",
            &album,
            2.5,
            epoch() - 5 * 86400,
        )]),
        200,
    );
    let env = fx.env(&stub, &[("CLASSIQUE_DRY_RUN", "1")]);
    let counters = fx.run(&env).unwrap();
    assert_eq!(
        (counters.deleted, counters.blocked, counters.failed),
        (1, 0, 0)
    );
    assert!(stub.requests_to("/api/v2/torrents/delete").is_empty());
    let notifs = stub.requests_to("/musique");
    assert_eq!(notifs.len(), 1);
    let body = String::from_utf8_lossy(&notifs[0].body);
    assert!(
        body.contains("DRY-RUN — suppression du seed classique (ratio 2.5, 5 j) : Album"),
        "{body}"
    );
    assert!(
        fx.log()
            .contains("dry-run : supprimerait (ratio 2.5, 5 j) : Album"),
        "{}",
        fx.log()
    );
}

#[test]
fn cap_stops_after_max_deletions() {
    let mut fx = Fixture::new("reaper-cap");
    for (name, hash) in [("A", "H1"), ("B", "H2"), ("C", "H3")] {
        fx.album(name, hash, true);
    }
    let stub = stub(
        info(vec![
            torrent_json(
                "H1",
                "A",
                &fx.torrent_dir.join("A"),
                3.0,
                epoch() - 40 * 86400,
            ),
            torrent_json(
                "H2",
                "B",
                &fx.torrent_dir.join("B"),
                3.0,
                epoch() - 40 * 86400,
            ),
            torrent_json(
                "H3",
                "C",
                &fx.torrent_dir.join("C"),
                3.0,
                epoch() - 40 * 86400,
            ),
        ]),
        200,
    );
    let env = fx.env(&stub, &[("CLASSIQUE_MAX_DELETIONS", "2")]);
    let counters = fx.run(&env).unwrap();
    assert_eq!(
        (counters.deleted, counters.blocked, counters.failed),
        (2, 0, 0)
    );
    assert_eq!(stub.requests_to("/api/v2/torrents/delete").len(), 2);
    assert!(
        fx.log().contains(
            "plafond CLASSIQUE_MAX_DELETIONS=2 atteint, le reste attend la prochaine passe"
        ),
        "{}",
        fx.log()
    );
}

#[test]
fn delete_failure_is_counted_and_run_fails() {
    let mut fx = Fixture::new("reaper-fail");
    let album = fx.album("Album", "HASH1", true);
    let stub = stub(
        info(vec![torrent_json(
            "HASH1",
            "Album",
            &album,
            2.5,
            epoch() - 5 * 86400,
        )]),
        500,
    );
    let env = fx.env(&stub, &[]);
    let err = fx.run(&env).unwrap_err();
    assert!(err.contains("échec"), "{err}");
    assert!(stub.requests_to("/musique").is_empty());
    let log = fx.log();
    assert!(
        log.contains("échec suppression (HTTP 500) : Album"),
        "{log}"
    );
    assert!(
        log.contains("reaper : 0 purgé(s), 0 conservé(s), 1 échec(s)"),
        "{log}"
    );
}

#[test]
fn below_threshold_is_ignored_entirely() {
    let mut fx = Fixture::new("reaper-below");
    let album = fx.album("Jeune", "HASH1", true);
    let stub = stub(
        info(vec![torrent_json(
            "HASH1",
            "Jeune",
            &album,
            1.5,
            epoch() - 10 * 86400,
        )]),
        200,
    );
    let env = fx.env(&stub, &[]);
    let counters = fx.run(&env).unwrap();
    assert_eq!(
        (counters.deleted, counters.blocked, counters.failed),
        (0, 0, 0)
    );
    assert!(stub.requests_to("/api/v2/torrents/delete").is_empty());
    assert!(stub.requests_to("/musique").is_empty());
    assert!(
        fx.log()
            .contains("reaper : 0 purgé(s), 0 conservé(s), 0 échec(s)"),
        "{}",
        fx.log()
    );
}

#[test]
fn login_failure_is_reported() {
    let mut fx = Fixture::new("reaper-login");
    let stub = Stub::start(
        |req: &Request| match req.target.split('?').next().unwrap_or("") {
            "/api/v2/auth/login" => Response {
                status: 401,
                headers: Vec::new(),
                body: b"Unauthorized".to_vec(),
            },
            _ => Response::ok(""),
        },
    );
    let env = fx.env(&stub, &[]);
    let err = fx.run(&env).unwrap_err();
    assert!(err.contains("connexion"), "{err}");
    assert!(stub.requests_to("/api/v2/torrents/delete").is_empty());
}

#[test]
fn unreadable_info_is_reported() {
    let mut fx = Fixture::new("reaper-info");
    let stub = stub("pas du json".to_string(), 200);
    let env = fx.env(&stub, &[]);
    let err = fx.run(&env).unwrap_err();
    assert!(err.contains("illisible"), "{err}");
    assert!(stub.requests_to("/api/v2/torrents/delete").is_empty());
}
