use super::config::Settings;
use super::spool::{self, Entry};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::time::{Duration, SystemTime};
use ureq::Agent;

pub const POST_TIMEOUT_SECS: u64 = 5;

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub topic: String,
    pub title: String,
    pub tags: String,
    pub priority: String,
    pub click: Option<String>,
    pub actions: Option<String>,
    pub body: Vec<u8>,
}

impl Request {
    /// Header order matters: it is the historical `_ntfy_headers` order, and
    /// the spool stores these lines verbatim. `Title`, `Priority` and `Tags`
    /// are always emitted (possibly empty), `Click`/`Actions` only when set.
    pub fn headers(&self) -> Vec<(String, String)> {
        let mut headers = vec![
            ("Title".to_string(), sanitize(&self.title)),
            ("Priority".to_string(), sanitize(&self.priority)),
            ("Tags".to_string(), sanitize(&self.tags)),
        ];
        for (name, value) in [("Click", &self.click), ("Actions", &self.actions)] {
            if let Some(value) = value {
                let value = sanitize(value);
                if !value.is_empty() {
                    headers.push((name.to_string(), value));
                }
            }
        }
        headers
    }
}

pub fn agent() -> Agent {
    Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(POST_TIMEOUT_SECS)))
        .build()
        .into()
}

/// Publishes `request`, retrying on the configured schedule and falling back
/// to the spool. Returns nothing on purpose: `push_ntfy` always returned 0,
/// and a notifier that kills its caller is worse than a late message.
pub fn run(cfg: &Settings, request: &Request, sleep: &dyn Fn(u64), log: &mut dyn Write) {
    let agent = agent();
    let headers = request.headers();

    for delay in &cfg.attempt_delays {
        if *delay > 0 {
            sleep(*delay);
        }
        if post(&agent, &cfg.url, &request.topic, &headers, &request.body).is_ok() {
            return;
        }
    }

    let entry = Entry {
        topic: request.topic.clone(),
        headers,
        body: request.body.clone(),
    };
    match spool::write(&cfg.spool_dir, &entry, SystemTime::now()) {
        Ok(path) => {
            let _ = writeln!(
                log,
                "push_ntfy: '{}' injoignable, message mis en attente dans {}",
                request.topic,
                path.display()
            );
        }
        Err(_) => {
            // Nothing left to try; make the loss loud in the journal rather
            // than silent (the bash version did the same).
            let _ = writeln!(
                log,
                "push_ntfy: '{}' injoignable ET spool impossible ({}) — MESSAGE PERDU : {}",
                request.topic,
                cfg.spool_dir.display(),
                sanitize(&request.title)
            );
        }
    }
}

pub fn run_from_env(mut request: Request) {
    let env: HashMap<String, String> = std::env::vars().collect();
    if request.click.is_none() {
        request.click = env.get("NTFY_CLICK").filter(|v| !v.is_empty()).cloned();
    }
    if request.actions.is_none() {
        request.actions = env.get("NTFY_ACTIONS").filter(|v| !v.is_empty()).cloned();
    }
    let cfg = Settings::from_env(&env);
    run(
        &cfg,
        &request,
        &|seconds| std::thread::sleep(Duration::from_secs(seconds)),
        &mut std::io::stderr(),
    );
}

/// POSTs one message. Any transport error AND any HTTP >= 400 is a failure
/// (the equivalent of `curl -f`), so an ACL rejection is never mistaken for a
/// delivered notification.
pub fn post(
    agent: &Agent,
    url: &str,
    topic: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<(), String> {
    let target = format!("{}/{}", url.trim_end_matches('/'), topic);
    let mut request = agent.post(&target);
    for (name, value) in headers {
        // NTYF header values carry raw UTF-8 (emoji, em-dash); `HeaderValue`
        // requires bytes, `&str` would be rejected as non-visible-ASCII.
        let value = ureq::http::HeaderValue::from_bytes(value.as_bytes())
            .map_err(|err| format!("en-tête {name} invalide : {err}"))?;
        request = request.header(name.as_str(), value);
    }
    request.send(body).map_err(|err| err.to_string())?;
    Ok(())
}

/// Mirrors `body="$(cat)"`: command substitution strips every trailing
/// newline. Without this the Rust spool would differ from the bash spool for
/// a body piped with a final newline, and the parity check would be the only
/// thing to notice.
pub fn read_body(reader: &mut dyn Read) -> Vec<u8> {
    let mut raw = Vec::new();
    if reader.read_to_end(&mut raw).is_err() {
        return Vec::new();
    }
    while raw.last() == Some(&b'\n') {
        raw.pop();
    }
    raw
}

fn sanitize(value: &str) -> String {
    value.chars().filter(|c| *c != '\n' && *c != '\r').collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ntfy::spool::tests::temp_dir;
    use std::cell::RefCell;
    use std::fs;
    use std::sync::Mutex;

    fn request() -> Request {
        Request {
            topic: "musique".into(),
            title: "🎼 Titre".into(),
            tags: "musical_note".into(),
            priority: "low".into(),
            click: None,
            actions: None,
            body: b"corps".to_vec(),
        }
    }

    fn settings(url: &str, spool: &std::path::Path) -> Settings {
        Settings {
            url: url.into(),
            spool_dir: spool.to_path_buf(),
            textfile_dir: spool.join("textfile"),
            attempt_delays: vec![0, 1, 2, 5],
        }
    }

    #[test]
    fn headers_are_ordered_sanitized_and_keep_empty_tags() {
        let mut req = request();
        req.title = "a\nb\rc".into();
        req.click = Some("https://click\n.example".into());
        req.tags = String::new();
        assert_eq!(
            req.headers(),
            vec![
                ("Title".to_string(), "abc".to_string()),
                ("Priority".to_string(), "low".to_string()),
                ("Tags".to_string(), String::new()),
                ("Click".to_string(), "https://click.example".to_string()),
            ]
        );
    }

    #[test]
    fn empty_click_or_actions_are_omitted() {
        let mut req = request();
        req.click = Some(String::new());
        req.actions = Some("\r\n".into());
        assert_eq!(req.headers().len(), 3);
    }

    #[test]
    fn retry_budget_stays_inside_the_oneshot_timeout() {
        let sleeps: u64 = crate::ntfy::config::DEFAULT_ATTEMPT_DELAYS.iter().sum();
        let worst =
            sleeps + crate::ntfy::config::DEFAULT_ATTEMPT_DELAYS.len() as u64 * POST_TIMEOUT_SECS;
        assert_eq!(worst, 28, "8 s de sleeps + 4 × 5 s de timeout");
        assert!(worst < 90, "DefaultTimeoutStartSec des unités appelantes");
    }

    #[test]
    fn first_attempt_success_never_sleeps_or_spools() {
        let stub = crate::ntfy::tests_support::Stub::start_ok();
        let dir = temp_dir("publish-ok");
        let sleeps = Mutex::new(Vec::new());
        let mut log = Vec::new();
        run(
            &settings(&stub.url(), &dir),
            &request(),
            &|seconds| sleeps.lock().unwrap().push(seconds),
            &mut log,
        );
        assert_eq!(stub.requests().len(), 1);
        assert!(sleeps.lock().unwrap().is_empty());
        assert!(log.is_empty());
        assert_eq!(count_msgs(&dir), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn retries_then_succeeds_without_spooling() {
        let stub = crate::ntfy::tests_support::Stub::start_sequence(vec![503, 503, 200]);
        let dir = temp_dir("publish-retry");
        let sleeps = RefCell::new(Vec::new());
        let mut log = Vec::new();
        run(
            &settings(&stub.url(), &dir),
            &request(),
            &|seconds| sleeps.borrow_mut().push(seconds),
            &mut log,
        );
        assert_eq!(stub.requests().len(), 3);
        assert_eq!(*sleeps.borrow(), vec![1, 2]);
        assert_eq!(count_msgs(&dir), 0);
        assert!(log.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn exhausted_retries_spool_the_exact_header_block_and_log() {
        let stub = crate::ntfy::tests_support::Stub::start_sequence(vec![503, 503, 503, 503]);
        let dir = temp_dir("publish-spool");
        let sleeps = RefCell::new(Vec::new());
        let mut log = Vec::new();
        let mut req = request();
        req.click = Some("https://navidrome.hyper.logikdev.fr".into());
        run(
            &settings(&stub.url(), &dir),
            &req,
            &|seconds| sleeps.borrow_mut().push(seconds),
            &mut log,
        );
        assert_eq!(stub.requests().len(), 4, "quatre tentatives, pas trois");
        assert_eq!(*sleeps.borrow(), vec![1, 2, 5]);
        let files = msg_files(&dir);
        assert_eq!(files.len(), 1);
        let expected = "Topic: musique\nTitle: 🎼 Titre\nPriority: low\nTags: musical_note\nClick: https://navidrome.hyper.logikdev.fr\n\ncorps";
        assert_eq!(
            String::from_utf8_lossy(&fs::read(&files[0]).unwrap()),
            expected
        );
        let log = String::from_utf8_lossy(&log);
        assert!(log.contains("mis en attente"), "journal attendu : {log}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unwritable_spool_makes_the_loss_loud() {
        let stub = crate::ntfy::tests_support::Stub::start_sequence(vec![503, 503, 503, 503]);
        let dir = temp_dir("publish-lost");
        let missing = dir.join("absent");
        let mut log = Vec::new();
        run(
            &settings(&stub.url(), &missing),
            &request(),
            &|_| {},
            &mut log,
        );
        let log = String::from_utf8_lossy(&log);
        assert!(log.contains("MESSAGE PERDU"), "journal attendu : {log}");
        assert!(log.contains("🎼 Titre"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_body_strips_trailing_newlines_like_command_substitution() {
        let mut raw: &[u8] = b"corps\n\n";
        assert_eq!(read_body(&mut raw), b"corps");
        let mut raw: &[u8] = b"\n\n";
        assert_eq!(read_body(&mut raw), b"");
        let mut raw: &[u8] = b"a\nb";
        assert_eq!(read_body(&mut raw), b"a\nb");
    }

    fn count_msgs(dir: &std::path::Path) -> usize {
        msg_files(dir).len()
    }

    fn msg_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        fs::read_dir(dir)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| path.extension().is_some_and(|ext| ext == "msg"))
                    .collect()
            })
            .unwrap_or_default()
    }
}
