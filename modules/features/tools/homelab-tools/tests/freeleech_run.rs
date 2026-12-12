mod common;

use common::{Request, Response, Stub};
use homelab_tools::freeleech::config::{Settings, from_secret};
use homelab_tools::freeleech::run;
use std::collections::HashMap;

fn feed_xml(host: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel>
  <item>
    <title>Item A</title>
    <size>1073741824</size>
    <enclosure url="http://{host}/torrents/a.torrent" length="1073741824" type="application/x-bittorrent"/>
    <torznab:attr name="category" value="2000"/>
    <torznab:attr name="seeders" value="10"/>
    <torznab:attr name="peers" value="30"/>
    <torznab:attr name="infohash" value="AAAA"/>
    <torznab:attr name="downloadvolumefactor" value="0"/>
  </item>
  <item>
    <title>Item B</title>
    <size>536870912</size>
    <enclosure url="http://{host}/torrents/b.torrent" length="536870912" type="application/x-bittorrent"/>
    <torznab:attr name="category" value="3000"/>
    <torznab:attr name="seeders" value="5"/>
    <torznab:attr name="leechers" value="5"/>
    <torznab:attr name="infohash" value="BBBB"/>
    <torznab:attr name="downloadvolumefactor" value="0"/>
  </item>
  <item>
    <title>Item C (payant)</title>
    <size>1024</size>
    <enclosure url="http://{host}/torrents/a.torrent" length="1024" type="application/x-bittorrent"/>
    <torznab:attr name="category" value="2000"/>
    <torznab:attr name="seeders" value="1"/>
    <torznab:attr name="infohash" value="CCCC"/>
    <torznab:attr name="downloadvolumefactor" value="1"/>
  </item>
  <item>
    <title>Item D (mauvaise catégorie)</title>
    <size>1024</size>
    <enclosure url="http://{host}/torrents/a.torrent" length="1024" type="application/x-bittorrent"/>
    <torznab:attr name="category" value="1000"/>
    <torznab:attr name="seeders" value="1"/>
    <torznab:attr name="infohash" value="DDDD"/>
    <torznab:attr name="downloadvolumefactor" value="0"/>
  </item>
  <item>
    <title>Item E (déjà présent)</title>
    <size>1024</size>
    <enclosure url="http://{host}/torrents/a.torrent" length="1024" type="application/x-bittorrent"/>
    <torznab:attr name="category" value="2000"/>
    <torznab:attr name="seeders" value="1"/>
    <torznab:attr name="infohash" value="KEEP"/>
    <torznab:attr name="downloadvolumefactor" value="0"/>
  </item>
</channel></rss>"#
    )
}

fn stub(add_conflict: bool) -> Stub {
    let now = 1_800_000_000i64;
    Stub::start(move |req: &Request| {
        let path = req.target.split('?').next().unwrap_or("");
        match path {
            "/api/v2/auth/login" => {
                Response::ok("Ok.").with_header("Set-Cookie", "SID=abc123; HttpOnly")
            }
            "/api/v2/torrents/createCategory" => Response::ok(""),
            "/api/v2/torrents/info" => Response::ok(format!(
                r#"[{{"hash":"OLDCLEAN","name":"vieux","ratio":4.0,"added_on":{now},"size":1000}},{{"hash":"KEEP","name":"jeune","ratio":1.0,"added_on":{now},"size":500}}]"#
            )),
            "/api/v2/torrents/delete" => Response::ok(""),
            "/api/v2/torrents/add" if add_conflict => Response {
                status: 409,
                headers: Vec::new(),
                body: b"Conflict".to_vec(),
            },
            "/api/v2/torrents/add" => Response::ok("Ok."),
            "/torznab" => {
                let host = req.headers.get("host").cloned().unwrap_or_default();
                Response::ok(feed_xml(&host))
            }
            "/torrents/a.torrent" | "/torrents/b.torrent" => {
                Response::ok("d4:infoe".as_bytes().to_vec())
            }
            _ => Response {
                status: 404,
                headers: Vec::new(),
                body: b"not found".to_vec(),
            },
        }
    })
}

fn settings(stub: &Stub, dry_run: bool) -> Settings {
    let client = stub.url().replace("http://", "http://user:pass@");
    let secret = format!(
        r#"{{"torrentClients":["qbittorrent:{client}"],"torznab":["{}/torznab?apikey=x"]}}"#,
        stub.url()
    );
    let mut settings = from_secret(&secret, &HashMap::new(), dry_run).unwrap();
    settings.min_free = 0;
    settings.add_delay_ms = 0;
    settings.storage_path = std::env::temp_dir().to_string_lossy().into_owned();
    settings
}

#[test]
fn run_adds_candidates_cleans_old_and_skips_known_hashes() {
    let stub = stub(false);
    let settings = settings(&stub, false);
    run(&settings).unwrap();

    let login = stub.requests_to("/api/v2/auth/login");
    assert_eq!(login.len(), 1);
    assert_eq!(
        login[0].headers.get("referer").map(String::as_str),
        Some(settings.qbt_base.as_str())
    );

    let info = stub.requests_to("/api/v2/torrents/info");
    assert_eq!(info.len(), 2, "freeleech + cross-seed-link");
    let freeleech = info
        .iter()
        .find(|r| String::from_utf8_lossy(&r.body).contains("category=freeleech"))
        .expect("requête freeleech");
    assert_eq!(freeleech.method, "POST");
    assert!(
        info.iter()
            .any(|r| String::from_utf8_lossy(&r.body).contains("category=cross-seed-link")),
        "la purge couplée interroge les doublons cross-seed"
    );

    let deletes = stub.requests_to("/api/v2/torrents/delete");
    assert_eq!(deletes.len(), 1, "seul OLDCLEAN doit être nettoyé");
    let delete_body = String::from_utf8_lossy(&deletes[0].body);
    assert!(delete_body.contains("hashes=OLDCLEAN"));
    assert!(delete_body.contains("deleteFiles=true"));

    let adds = stub.requests_to("/api/v2/torrents/add");
    assert_eq!(adds.len(), 2, "A et B seulement");
    let bodies: Vec<String> = adds
        .iter()
        .map(|r| String::from_utf8_lossy(&r.body).into_owned())
        .collect();
    assert!(bodies.iter().any(|b| {
        b.contains("filename=\"aaaa.torrent\"")
            && b.contains("name=\"category\"")
            && b.contains("freeleech")
            && b.contains("savepath")
    }));
    assert!(
        bodies
            .iter()
            .any(|b| b.contains("filename=\"bbbb.torrent\""))
    );
    assert!(
        !bodies
            .iter()
            .any(|b| b.contains("cccc") || b.contains("dddd") || b.contains("keep"))
    );

    let torznab = stub.requests_to("/torznab");
    assert_eq!(torznab.len(), 1);
    assert!(torznab[0].target.ends_with("t=search&limit=100"));

    let fetched = stub.requests_to("/torrents/a.torrent").len()
        + stub.requests_to("/torrents/b.torrent").len();
    assert_eq!(fetched, 2, "un .torrent téléchargé par candidat");
}

#[test]
fn dry_run_downloads_but_mutates_nothing() {
    let stub = stub(false);
    let settings = settings(&stub, true);
    run(&settings).unwrap();

    assert!(stub.requests_to("/api/v2/torrents/add").is_empty());
    assert!(stub.requests_to("/api/v2/torrents/delete").is_empty());
    let fetched = stub.requests_to("/torrents/a.torrent").len()
        + stub.requests_to("/torrents/b.torrent").len();
    assert_eq!(fetched, 2);
}

#[test]
fn duplicate_add_is_tolerated() {
    let stub = stub(true);
    let settings = settings(&stub, false);
    run(&settings).unwrap();
    assert_eq!(stub.requests_to("/api/v2/torrents/add").len(), 2);
}

#[test]
fn low_disk_space_skips_fetching_entirely() {
    let stub = stub(false);
    let mut settings = settings(&stub, false);
    settings.min_free = i64::MAX / 2;
    run(&settings).unwrap();

    assert!(stub.requests_to("/torznab").is_empty());
    assert!(stub.requests_to("/api/v2/torrents/add").is_empty());
}

/// Purge couplée : un doublon cross-seed dont le lien résout dans le contenu
/// freeleech purgé doit partir avec lui (sinon symlink mort → `error`).
#[test]
fn cleanup_purges_cross_seed_duplicates_of_the_purged_content() {
    let base = std::env::temp_dir().join(format!("homelab-fl-cs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let freeleech = base.join("freeleech/OLD");
    let links = base.join("links");
    std::fs::create_dir_all(&freeleech).unwrap();
    std::fs::create_dir_all(links.join("OLD")).unwrap();
    let episode = freeleech.join("E01.mkv");
    std::fs::write(&episode, b"x").unwrap();
    std::os::unix::fs::symlink(&episode, links.join("OLD/E01.mkv")).unwrap();

    let now = 1_800_000_000i64;
    let purged = freeleech.display().to_string();
    let dup_cp = links.join("OLD").display().to_string();
    let stub = Stub::start(move |req: &Request| {
        let path = req.target.split('?').next().unwrap_or("");
        let body = String::from_utf8_lossy(&req.body).into_owned();
        match path {
            "/api/v2/auth/login" => {
                Response::ok("Ok.").with_header("Set-Cookie", "SID=abc123; HttpOnly")
            }
            "/api/v2/torrents/createCategory" => Response::ok(""),
            "/api/v2/torrents/info" if body.contains("cross-seed-link") => {
                Response::ok(format!(r#"[{{"hash":"DUP","content_path":"{dup_cp}"}}]"#))
            }
            "/api/v2/torrents/info" => Response::ok(format!(
                r#"[{{"hash":"OLDCLEAN","name":"vieux","ratio":4.0,"added_on":{now},"size":1000,"content_path":"{purged}"}}]"#
            )),
            "/api/v2/torrents/delete" => Response::ok(""),
            "/torznab" => Response::ok(
                r#"<?xml version="1.0"?><rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel></channel></rss>"#,
            ),
            _ => Response {
                status: 404,
                headers: Vec::new(),
                body: b"not found".to_vec(),
            },
        }
    });

    let mut settings = settings(&stub, false);
    settings.cross_link_dirs = vec![links.clone()];
    run(&settings).unwrap();

    let deletes = stub.requests_to("/api/v2/torrents/delete");
    assert_eq!(deletes.len(), 2, "doublon cross-seed + torrent freeleech");
    let bodies: Vec<String> = deletes
        .iter()
        .map(|r| String::from_utf8_lossy(&r.body).into_owned())
        .collect();
    assert!(
        bodies
            .iter()
            .any(|b| b.contains("hashes=DUP") && b.contains("deleteFiles=true"))
    );
    assert!(
        bodies
            .iter()
            .any(|b| b.contains("hashes=OLDCLEAN") && b.contains("deleteFiles=true"))
    );

    let _ = std::fs::remove_dir_all(&base);
}
