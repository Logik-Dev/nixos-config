use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// One spooled notification. The on-disk format is the historical bash one,
/// byte for byte, because the Rust drain and the bash drain must be able to
/// replay each other's files:
///
/// ```text
/// Topic: <topic>\n
/// Title: <title>\n
/// Priority: <priority>\n
/// Tags: <tags>\n
/// [Click: <url>\n]
/// [Actions: <spec>\n]
/// \n
/// <body without trailing newline>
/// ```
///
/// Every line before the blank one is replayed verbatim as an HTTP header, so
/// a header added to the publisher needs no change in the drain.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub topic: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Entry {
    pub fn title(&self) -> String {
        self.headers
            .iter()
            .find(|(name, _)| name == "Title")
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(format!("Topic: {}\n", self.topic).as_bytes());
        for (name, value) in &self.headers {
            out.extend_from_slice(format!("{name}: {value}\n").as_bytes());
        }
        out.push(b'\n');
        out.extend_from_slice(&self.body);
        out
    }

    /// Parses a spooled file; `None` when no `Topic: ` line exists (the bash
    /// drain's "illisible (pas de Topic:)" case). Missing body or missing
    /// blank line degrade exactly like the sed-based reader did.
    pub fn parse(raw: &[u8]) -> Option<Entry> {
        let (block, body) = match find_subslice(raw, b"\n\n") {
            Some(pos) => (&raw[..pos], raw[pos + 2..].to_vec()),
            None => (raw, Vec::new()),
        };
        let mut topic = None;
        let mut headers = Vec::new();
        for line in block.split(|byte| *byte == b'\n') {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if line.is_empty() {
                continue;
            }
            if topic.is_none()
                && let Some(rest) = line.strip_prefix(b"Topic: ")
            {
                topic = Some(String::from_utf8_lossy(rest).into_owned());
                continue;
            }
            let text = String::from_utf8_lossy(line).into_owned();
            match text.split_once(':') {
                Some((name, value)) => {
                    headers.push((name.to_string(), value.trim_start().to_string()))
                }
                None => headers.push((text, String::new())),
            }
        }
        topic.map(|topic| Entry {
            topic,
            headers,
            body,
        })
    }
}

/// Writes `entry` as `<epoch>-<pid>-<random>.msg` via a `.part` file and an
/// atomic rename, so the drain never reads a half-written message and a
/// killed publisher leaves at most an orphan `.part` (purged after an hour).
pub fn write(dir: &Path, entry: &Entry, now: SystemTime) -> Result<PathBuf, String> {
    let name = format!(
        "{}-{}-{}.msg",
        epoch(now),
        std::process::id(),
        random_suffix()
    );
    let part = dir.join(format!("{name}.part"));
    let target = dir.join(&name);

    let result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&part)?;
        file.write_all(&entry.encode())?;
        drop(file);
        fs::rename(&part, &target)
    })();

    match result {
        Ok(()) => Ok(target),
        Err(err) => {
            let _ = fs::remove_file(&part);
            Err(format!("{} : {err}", part.display()))
        }
    }
}

pub fn epoch(now: SystemTime) -> u64 {
    now.duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn random_suffix() -> u16 {
    use std::io::Read;
    let mut buffer = [0u8; 2];
    if let Ok(mut urandom) = fs::File::open("/dev/urandom")
        && urandom.read_exact(&mut buffer).is_ok()
    {
        return u16::from_le_bytes(buffer);
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u16)
        .unwrap_or(0);
    nanos ^ (std::process::id() as u16)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::time::Duration;

    fn entry(body: &str) -> Entry {
        Entry {
            topic: "musique".into(),
            headers: vec![
                ("Title".into(), "🎼 Musique classique".into()),
                ("Priority".into(), "low".into()),
                ("Tags".into(), "musical_note".into()),
                ("Click".into(), "https://navidrome.hyper.logikdev.fr".into()),
            ],
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn encode_is_the_historical_bash_format() {
        let encoded = entry("corps 🎼").encode();
        let expected = "Topic: musique\nTitle: 🎼 Musique classique\nPriority: low\nTags: musical_note\nClick: https://navidrome.hyper.logikdev.fr\n\ncorps 🎼";
        assert_eq!(String::from_utf8_lossy(&encoded), expected);
        assert!(
            encoded.ends_with("corps 🎼".as_bytes()),
            "pas de newline ajouté après le corps"
        );
    }

    #[test]
    fn parse_round_trips_an_encoded_entry() {
        let original = entry("ligne 1\nligne 2");
        let parsed = Entry::parse(&original.encode()).unwrap();
        assert_eq!(parsed, original);
    }

    #[test]
    fn parse_reads_a_file_written_by_the_bash_publisher() {
        // Octets produits par `_ntfy_spool` (printf du header block + corps).
        let raw = b"Topic: service-failure\nTitle: \xf0\x9f\x94\xa5 cf-ddns en \xc3\xa9chec\nPriority: high\nTags: rotating_light\nClick: https://home.hyper.logikdev.fr\nActions: view, Grafana, https://grafana.hyper.logikdev.fr\n\ncorps\nsur plusieurs lignes";
        let parsed = Entry::parse(raw).unwrap();
        assert_eq!(parsed.topic, "service-failure");
        assert_eq!(parsed.title(), "🔥 cf-ddns en échec");
        assert_eq!(
            parsed.headers,
            vec![
                ("Title".to_string(), "🔥 cf-ddns en échec".to_string()),
                ("Priority".to_string(), "high".to_string()),
                ("Tags".to_string(), "rotating_light".to_string()),
                (
                    "Click".to_string(),
                    "https://home.hyper.logikdev.fr".to_string()
                ),
                (
                    "Actions".to_string(),
                    "view, Grafana, https://grafana.hyper.logikdev.fr".to_string()
                ),
            ]
        );
        assert_eq!(
            String::from_utf8_lossy(&parsed.body),
            "corps\nsur plusieurs lignes"
        );
    }

    #[test]
    fn parse_requires_a_topic_line() {
        assert!(Entry::parse(b"Title: sans topic\nPriority: low\n\ncorps").is_none());
        assert!(Entry::parse(b"").is_none());
    }

    #[test]
    fn parse_without_blank_line_yields_an_empty_body() {
        let parsed = Entry::parse(b"Topic: a\nTitle: A\nPriority: low").unwrap();
        assert_eq!(parsed.topic, "a");
        assert!(parsed.body.is_empty());
    }

    #[test]
    fn write_leaves_only_a_msg_and_never_a_part() {
        let dir = crate::ntfy::spool::tests::temp_dir("spool-write");
        let path = write(&dir, &entry("corps"), SystemTime::now()).unwrap();
        assert_eq!(path.extension().unwrap(), "msg");
        let name = path.file_name().unwrap().to_string_lossy();
        let parts: Vec<&str> = name.split('-').collect();
        assert_eq!(parts.len(), 3, "format <epoch>-<pid>-<random>.msg : {name}");
        assert!(parts[0].parse::<u64>().is_ok(), "epoch attendu : {name}");
        assert!(parts[1].parse::<u32>().is_ok(), "pid attendu : {name}");
        assert!(parts[2].ends_with(".msg"));
        assert_eq!(fs::read(&path).unwrap(), entry("corps").encode());
        assert!(
            !fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .any(|e| e.path().extension().is_some_and(|ext| ext == "part")),
            "le .part doit avoir été renommé"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_reports_and_cleans_up_an_unwritable_directory() {
        let dir = crate::ntfy::spool::tests::temp_dir("spool-fail");
        let missing = dir.join("absent");
        let err = write(&missing, &entry("x"), SystemTime::now()).unwrap_err();
        assert!(err.contains("absent"), "erreur attendue : {err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn filename_epoch_uses_the_provided_clock() {
        let dir = crate::ntfy::spool::tests::temp_dir("spool-clock");
        let now = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let path = write(&dir, &entry("x"), now).unwrap();
        assert!(
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("1800000000-")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    pub fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "homelab-tools-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }
}
