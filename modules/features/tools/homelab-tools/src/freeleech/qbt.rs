use crate::freeleech::candidates::TorrentInfo;
use ureq::Agent;

pub use crate::qbt::{agent, login};

#[derive(Debug, PartialEq)]
pub enum AddError {
    Duplicate,
    Other(String),
}

pub fn create_category(
    agent: &Agent,
    base: &str,
    sid: &str,
    category: &str,
    save_path: &str,
) -> Result<(), String> {
    agent
        .post(&format!("{base}/api/v2/torrents/createCategory"))
        .header("Cookie", sid)
        .send_form([("category", category), ("savePath", save_path)])
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn torrents_info(
    agent: &Agent,
    base: &str,
    sid: &str,
    category: &str,
    now: i64,
) -> Result<Vec<TorrentInfo>, String> {
    let body = agent
        .post(&format!("{base}/api/v2/torrents/info"))
        .header("Cookie", sid)
        .send_form([("category", category)])
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    parse_torrents(&body, now)
}

pub fn delete_torrents(agent: &Agent, base: &str, sid: &str, hashes: &str) -> Result<(), String> {
    agent
        .post(&format!("{base}/api/v2/torrents/delete"))
        .header("Cookie", sid)
        .send_form([("hashes", hashes), ("deleteFiles", "true")])
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn add_torrent_file(
    agent: &Agent,
    base: &str,
    sid: &str,
    torrent: &[u8],
    filename: &str,
    params: &[(&str, &str)],
) -> Result<(), AddError> {
    let boundary = random_boundary();
    let body = multipart_body(params, filename, torrent, &boundary);
    match agent
        .post(&format!("{base}/api/v2/torrents/add"))
        .header("Cookie", sid)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .send(body)
    {
        Ok(_) => Ok(()),
        Err(ureq::Error::StatusCode(409)) => Err(AddError::Duplicate),
        Err(e) => Err(AddError::Other(e.to_string())),
    }
}

pub fn multipart_body(
    params: &[(&str, &str)],
    filename: &str,
    torrent: &[u8],
    boundary: &str,
) -> Vec<u8> {
    let mut body = Vec::new();
    for (key, value) in params {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"torrents\"; \
             filename=\"{filename}\"\r\nContent-Type: application/x-bittorrent\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(torrent);
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    body
}

pub fn parse_torrents(json: &str, now: i64) -> Result<Vec<TorrentInfo>, String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("JSON qBittorrent invalide : {e}"))?;
    let array = value
        .as_array()
        .ok_or("JSON qBittorrent inattendu (tableau attendu)")?;
    Ok(array
        .iter()
        .map(|torrent| TorrentInfo {
            hash: torrent
                .get("hash")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            name: torrent
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            ratio: torrent.get("ratio").and_then(|v| v.as_f64()).unwrap_or(0.0),
            added_on: torrent
                .get("added_on")
                .and_then(|v| v.as_i64())
                .or_else(|| {
                    torrent
                        .get("added_on")
                        .and_then(|v| v.as_u64())
                        .map(|v| v as i64)
                })
                .unwrap_or(now),
            size: torrent.get("size").and_then(|v| v.as_i64()).unwrap_or(0),
            content_path: torrent
                .get("content_path")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
        })
        .collect())
}

/// Doublon cross-seed : seul le couple (hash, chemin du lien) est utile pour
/// la purge couplée.
#[derive(Debug, Clone, PartialEq)]
pub struct Duplicate {
    pub hash: String,
    pub content_path: String,
}

pub fn parse_duplicates(json: &str) -> Result<Vec<Duplicate>, String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("JSON qBittorrent invalide : {e}"))?;
    let array = value
        .as_array()
        .ok_or("JSON qBittorrent inattendu (tableau attendu)")?;
    Ok(array
        .iter()
        .map(|torrent| Duplicate {
            hash: torrent
                .get("hash")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            content_path: torrent
                .get("content_path")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
        })
        .collect())
}

/// Torrents de la catégorie `cross-seed-link` (doublons qui seedent via des
/// symlinks vers la bibliothèque ou les downloads).
pub fn cross_seed_duplicates(
    agent: &Agent,
    base: &str,
    sid: &str,
) -> Result<Vec<Duplicate>, String> {
    let body = agent
        .post(&format!("{base}/api/v2/torrents/info"))
        .header("Cookie", sid)
        .send_form([("category", "cross-seed-link")])
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    parse_duplicates(&body)
}

fn random_boundary() -> String {
    use std::io::Read;
    let mut buffer = [0u8; 8];
    if let Ok(mut urandom) = std::fs::File::open("/dev/urandom")
        && urandom.read_exact(&mut buffer).is_ok()
    {
        return format!("----freeleech{:016x}", u64::from_le_bytes(buffer));
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    format!(
        "----freeleech{:016x}",
        nanos ^ (std::process::id() as u64) << 32
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multipart_body_has_params_then_torrent() {
        let body = multipart_body(
            &[("category", "freeleech"), ("tags", "freeleech")],
            "abcd.torrent",
            b"d4:infoe",
            "BOUND",
        );
        let expected = concat!(
            "--BOUND\r\n",
            "Content-Disposition: form-data; name=\"category\"\r\n\r\n",
            "freeleech\r\n",
            "--BOUND\r\n",
            "Content-Disposition: form-data; name=\"tags\"\r\n\r\n",
            "freeleech\r\n",
            "--BOUND\r\n",
            "Content-Disposition: form-data; name=\"torrents\"; filename=\"abcd.torrent\"\r\n",
            "Content-Type: application/x-bittorrent\r\n\r\n",
            "d4:infoe",
            "\r\n--BOUND--\r\n",
        );
        assert_eq!(body, expected.as_bytes());
    }

    #[test]
    fn torrents_json_parses_and_defaults_missing_fields() {
        let json = r#"[
            {"hash":"AbCd","name":"un","ratio":2.5,"added_on":1000,"size":42},
            {"hash":"ef","name":"deux"}
        ]"#;
        let torrents = parse_torrents(json, 777).unwrap();
        assert_eq!(
            torrents[0],
            TorrentInfo {
                hash: "AbCd".into(),
                name: "un".into(),
                content_path: String::new(),
                ratio: 2.5,
                added_on: 1000,
                size: 42,
            }
        );
        assert_eq!(torrents[1].ratio, 0.0);
        assert_eq!(torrents[1].added_on, 777);
        assert_eq!(torrents[1].size, 0);
    }

    #[test]
    fn torrents_json_rejects_non_array() {
        assert!(parse_torrents("{}", 0).is_err());
        assert!(parse_torrents("pas du json", 0).is_err());
    }

    #[test]
    fn duplicates_json_keeps_hash_and_content_path() {
        let json = r#"[
            {"hash":"aa","content_path":"/mnt/medias1/cross-seed-links/X"},
            {"hash":"bb"}
        ]"#;
        let dups = parse_duplicates(json).unwrap();
        assert_eq!(
            dups[0],
            Duplicate {
                hash: "aa".into(),
                content_path: "/mnt/medias1/cross-seed-links/X".into(),
            }
        );
        assert_eq!(dups[1].content_path, "");
    }
}
