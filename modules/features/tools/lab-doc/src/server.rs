//! Serveur HTTP minimal (tiny_http, synchrone — un utilisateur derrière
//! Traefik, l'async n'achète rien, cf. §5.6 du plan).

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lab_core::facts::Facts;
use lab_core::markdown as md;
use lab_core::search;
use tiny_http::{Header, Response, Server, StatusCode};

use crate::audit;
use crate::pages;
use crate::secrets;
use crate::status;

struct Config {
    docs: PathBuf,
    repo: Option<PathBuf>,
    facts: Option<Facts>,
    assets: Option<PathBuf>,
    nav: md::Nav,
    /// `sid` (cookie) → jeton CSRF de session (phase 6, étape 3). En mémoire :
    /// un restart invalide les sessions, l'utilisateur recharge la page.
    sessions: Mutex<HashMap<String, String>>,
    /// Dernier déclenchement par action (cooldown, étape 4).
    last_runs: Mutex<HashMap<String, Instant>>,
}

/// Intervalle minimal entre deux déclenchements d'une même action.
const ACTION_COOLDOWN_SECS: u64 = 60;

type Resp = Response<std::io::Cursor<Vec<u8>>>;

pub fn run(
    host: &str,
    port: u16,
    docs_dir: &Path,
    facts_path: Option<&Path>,
) -> Result<(), Box<dyn Error>> {
    let docs = md::resolve_docs_dir(docs_dir);
    let facts = load_facts(facts_path);
    let nav = md::parse_summary(&docs);
    let assets = std::env::var_os("LAB_DOC_ASSETS").map(PathBuf::from);

    eprintln!(
        "lab-doc: docs={} facts={} assets={} → http://{host}:{port}",
        docs.display(),
        facts_path.map_or_else(|| "<aucun>".to_string(), |p| p.display().to_string()),
        assets
            .as_deref()
            .map_or_else(|| "<aucun>".to_string(), |p| p.display().to_string()),
    );

    let repo = docs.parent().map(Path::to_path_buf);
    let cfg = Arc::new(Config {
        docs,
        repo,
        facts,
        assets,
        nav,
        sessions: Mutex::new(HashMap::new()),
        last_runs: Mutex::new(HashMap::new()),
    });

    let server = Server::http((host, port)).map_err(|err| format!("bind {host}:{port} : {err}"))?;
    for mut request in server.incoming_requests() {
        let method = request.method().as_str().to_string();
        let url = request.url().to_string();
        let cookie = header_value(request.headers(), "Cookie");
        let csrf = header_value(request.headers(), "X-CSRF-Token");
        // Seuls les POST portent un corps (form htmx) ; borné par prudence.
        let body = if method == "POST" {
            let mut buf = Vec::new();
            let _ = request.as_reader().take(64 * 1024).read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        } else {
            String::new()
        };
        let response = handle(
            &cfg,
            &method,
            &url,
            cookie.as_deref(),
            csrf.as_deref(),
            &body,
        );
        eprintln!("{method} {url} -> {}", response.status_code().0);
        let _ = request.respond(response);
    }
    Ok(())
}

fn header_value(headers: &[Header], name: &str) -> Option<String> {
    headers
        .iter()
        .find(|header| header.field.to_string().eq_ignore_ascii_case(name))
        .map(|header| header.value.as_str().to_string())
}

/// Avant-dernière génération NixOS qui porte un `facts.json`
/// (`/nix/var/nix/profiles/system-<n>-link/etc/homelab/facts.json`).
fn previous_generation_facts() -> Option<(String, PathBuf)> {
    let entries = fs::read_dir("/nix/var/nix/profiles").ok()?;
    let mut generations: Vec<(u64, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if let Some(number) = name
            .strip_prefix("system-")
            .and_then(|rest| rest.strip_suffix("-link"))
            .and_then(|number| number.parse::<u64>().ok())
        {
            let facts = entry.path().join("etc/homelab/facts.json");
            if facts.is_file() {
                generations.push((number, facts));
            }
        }
    }
    generations.sort_by_key(|(number, _)| *number);
    let (number, path) = generations.iter().rev().nth(1)?;
    Some((format!("system-{number}"), path.clone()))
}

pub fn load_facts(path: Option<&Path>) -> Option<Facts> {
    let path = path?;
    match fs::read_to_string(path) {
        Ok(text) => match Facts::from_json(&text) {
            Ok(facts) => Some(facts),
            Err(err) => {
                eprintln!("lab-doc: facts invalides ({}): {err}", path.display());
                None
            }
        },
        Err(err) => {
            eprintln!("lab-doc: impossible de lire {} : {err}", path.display());
            None
        }
    }
}

fn handle(
    cfg: &Config,
    method: &str,
    url: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
    body: &str,
) -> Resp {
    let (path, query) = match url.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (url, None),
    };

    if method == "POST" {
        return handle_post(cfg, path, cookie, csrf, body);
    }

    match path {
        "/" => html(200, pages::index(&cfg.docs, &cfg.nav, cfg.facts.as_ref())),
        "/services" => {
            let statuses = cfg.facts.as_ref().map(status::collect).unwrap_or_default();
            html(
                200,
                pages::services_page(cfg.facts.as_ref(), &statuses, true, &cfg.nav),
            )
        }
        "/secrets" => {
            let infos = cfg
                .facts
                .as_ref()
                .map(|facts| secrets::collect(cfg.repo.as_deref(), &facts.secrets))
                .unwrap_or_default();
            html(
                200,
                pages::secrets_page(cfg.facts.as_ref(), &infos, &cfg.nav),
            )
        }
        "/alerts" => html(200, pages::alerts_page(cfg.facts.as_ref(), &cfg.nav)),
        "/backups" => html(200, pages::backups_page(cfg.facts.as_ref(), &cfg.nav)),
        "/graph" => html(200, pages::graph_page(cfg.facts.as_ref(), &cfg.nav)),
        "/diff" => {
            let (label, previous) = match previous_generation_facts() {
                Some((label, path)) => (
                    Some(label),
                    fs::read_to_string(&path)
                        .ok()
                        .and_then(|text| Facts::from_json(&text).ok()),
                ),
                None => (None, None),
            };
            html(
                200,
                pages::diff_page(
                    cfg.facts.as_ref(),
                    previous.as_ref(),
                    label.as_deref(),
                    &cfg.nav,
                ),
            )
        }
        "/risques" => {
            let statut = query_param(query, "statut");
            let items = fs::read_to_string(cfg.docs.join("audit-2026-09.md"))
                .map(|text| audit::parse_audit(&text))
                .unwrap_or_default();
            let git = std::env::var("LAB_DOC_GIT").unwrap_or_else(|_| "git".to_string());
            let freshness = cfg
                .repo
                .as_deref()
                .map(|repo| audit::freshness(repo, &cfg.docs, &git))
                .unwrap_or_default();
            html(200, pages::risk_page(&items, &freshness, &statut, &cfg.nav))
        }
        "/options" => {
            let options_md = std::env::var_os("LAB_DOC_OPTIONS_MD")
                .and_then(|path| fs::read_to_string(path).ok());
            html(200, pages::options_page(options_md.as_deref(), &cfg.nav))
        }
        "/actions" => {
            let states = cfg
                .facts
                .as_ref()
                .map(status::collect_actions)
                .unwrap_or_default();
            let (sid, token, is_new) = ensure_session(cfg, cookie);
            let body = pages::actions_page(cfg.facts.as_ref(), &states, Some(&token), &cfg.nav);
            let headers = if is_new {
                vec![session_cookie(&sid)]
            } else {
                vec![]
            };
            html_headers(200, body, headers)
        }
        _ if path.starts_with("/alerts/") => {
            let name = percent_decode(&path["/alerts/".len()..]);
            match pages::alert_page(cfg.facts.as_ref(), &cfg.nav, &name) {
                Some(page) => html(200, page),
                None => html(404, pages::not_found(&cfg.nav)),
            }
        }
        "/hosts" => {
            let host = cfg.facts.as_ref().map_or("", |f| f.host.as_str());
            match pages::host_page(cfg.facts.as_ref(), &cfg.nav, host) {
                Some(page) => html(200, page),
                None => html(404, pages::not_found(&cfg.nav)),
            }
        }
        "/search" => {
            let q = query_param(query, "q");
            let hits = search::search(&cfg.docs, &q);
            let fact_hits = cfg
                .facts
                .as_ref()
                .map(|facts| search::search_facts(facts, &q))
                .unwrap_or_default();
            html(
                200,
                pages::search_page(&hits, &fact_hits, &q, true, &cfg.nav),
            )
        }
        "/fragments/search" => {
            let q = query_param(query, "q");
            let hits = search::search(&cfg.docs, &q);
            let fact_hits = cfg
                .facts
                .as_ref()
                .map(|facts| search::search_facts(facts, &q))
                .unwrap_or_default();
            html(
                200,
                pages::search_fragment(&hits, &fact_hits, &q).into_string(),
            )
        }
        "/fragments/services" => {
            let statuses = cfg.facts.as_ref().map(status::collect).unwrap_or_default();
            html(
                200,
                pages::services_fragment(cfg.facts.as_ref(), &statuses, true).into_string(),
            )
        }
        "/assets/style.css" => asset(pages::style_css().as_bytes().to_vec(), "text/css"),
        "/assets/app.js" => asset(
            pages::app_js().as_bytes().to_vec(),
            "application/javascript",
        ),
        _ if path.starts_with("/assets/") => {
            let name = &path["/assets/".len()..];
            let safe = !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
            match (safe, cfg.assets.as_ref()) {
                (true, Some(dir)) => match fs::read(dir.join(name)) {
                    Ok(bytes) => asset(bytes, mime_for(name)),
                    Err(_) => html(404, format!("asset introuvable : {name}")),
                },
                _ => html(404, "asset indisponible (LAB_DOC_ASSETS)".to_string()),
            }
        }
        _ if path.starts_with("/hosts/") => {
            let host = percent_decode(&path["/hosts/".len()..]);
            match pages::host_page(cfg.facts.as_ref(), &cfg.nav, &host) {
                Some(page) => html(200, page),
                None => html(404, pages::not_found(&cfg.nav)),
            }
        }
        _ if path.starts_with("/doc/") => {
            let slug = percent_decode(&path["/doc/".len()..]);
            match md::canonical_slug(&cfg.docs, &slug) {
                Some(rel) => html(
                    200,
                    pages::doc_page(&cfg.docs, &cfg.nav, &rel, cfg.facts.as_ref()),
                ),
                None => html(404, pages::not_found(&cfg.nav)),
            }
        }
        _ => html(404, pages::not_found(&cfg.nav)),
    }
}

/// POST réservés aux actions (phase 6, étape 3) : la chaîne d'auth est
/// éprouvée avant tout pouvoir — jeton de session valide, puis nom d'action
/// dans l'allowlist. Le déclenchement réel arrive à l'étape suivante.
fn handle_post(
    cfg: &Config,
    path: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
    body: &str,
) -> Resp {
    let Some(name) = path
        .strip_prefix("/actions/")
        .filter(|name| !name.is_empty())
    else {
        return action_result(405, "ko", "méthode non supportée");
    };
    let name = percent_decode(name);
    // Le jeton d'abord : sans lui, pas d'énumération des noms d'actions.
    if !csrf_valid(cfg, cookie, csrf) {
        audit(&name, "-", "csrf-refuse", "");
        return action_result(
            403,
            "ko",
            "jeton CSRF invalide ou session absente — recharger la page /actions.",
        );
    }
    let Some(facts) = cfg.facts.as_ref() else {
        return action_result(503, "ko", "faits indisponibles");
    };
    let Some(action) = facts.actions.get(&name) else {
        audit(&name, "-", "inconnue", "");
        return action_result(404, "ko", &format!("action inconnue : {name}"));
    };
    if action.confirm && form_param(body, "confirm").as_deref() != Some("oui") {
        // Le `hx-confirm` de l'UI ne suffit pas : le serveur exige le
        // paramètre, un POST direct sans confirmation est refusé.
        audit(&name, &action.unit, "confirmation-absente", "");
        return action_result(
            422,
            "unknown",
            &format!("action '{name}' : confirmation requise (unité sensible)"),
        );
    }
    run_action(cfg, &name, &action.unit)
}

/// Enveloppe une réponse d'action dans le fragment attendu par htmx
/// (`#result-<nom>`), échappé par maud.
fn action_result(status: u16, kind: &str, message: &str) -> Resp {
    html(status, pages::action_result(kind, message))
}

/// Déclenche `systemctl --no-ask-password --no-block start <unité>` : c'est le
/// polkit généré depuis `lab.actions` qui autorise, pas lab-doc. `--no-block`
/// est obligatoire (les unités sont oneshot : sans lui le serveur mono-thread
/// attendrait la fin, jusqu'à 6 h).
fn run_action(cfg: &Config, name: &str, unit: &str) -> Resp {
    if let Some(wait) = cooldown_remaining(cfg, name) {
        audit(name, unit, "cooldown", &format!("retry_dans={wait}s"));
        return action_result(
            429,
            "unknown",
            &format!("action '{name}' : déjà déclenchée, réessayer dans {wait} s"),
        );
    }
    let systemctl = std::env::var("LAB_DOC_SYSTEMCTL").unwrap_or_else(|_| "systemctl".to_string());
    match Command::new(&systemctl)
        .args(["--no-ask-password", "--no-block", "start", unit])
        .output()
    {
        Ok(output) if output.status.success() => {
            audit(name, unit, "job-soumis", "");
            notify_action(name, unit, "démarrage demandé", "");
            action_result(
                200,
                "ok",
                &format!("action '{name}' : démarrage de {unit} demandé (job systemd soumis)"),
            )
        }
        Ok(output) => {
            let detail = first_line(&String::from_utf8_lossy(&output.stderr));
            audit(name, unit, "systemctl-refuse", &detail);
            notify_action(name, unit, "systemctl a refusé", &detail);
            action_result(
                502,
                "ko",
                &format!("action '{name}' : systemctl a refusé — {detail}"),
            )
        }
        Err(err) => {
            let detail = err.to_string();
            audit(name, unit, "systemctl-erreur", &detail);
            notify_action(name, unit, "erreur d'exécution", &detail);
            action_result(
                500,
                "ko",
                &format!("action '{name}' : impossible d'exécuter systemctl — {err}"),
            )
        }
    }
}

/// Trace d'audit append-only (journald est persistant, root-owned) : une ligne
/// par tentative d'action, y compris refusée. Lecture :
/// `journalctl -u lab-doc -g 'audit '`.
fn audit(name: &str, unit: &str, result: &str, detail: &str) {
    let detail = sanitize_field(detail);
    let suffix = if detail.is_empty() {
        String::new()
    } else {
        format!(" detail={detail}")
    };
    eprintln!(
        "audit action={} unit={} result={}{suffix}",
        sanitize_field(name),
        sanitize_field(unit),
        sanitize_field(result)
    );
}

fn sanitize_field(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_control() || c.is_whitespace() {
                '_'
            } else {
                c
            }
        })
        .take(80)
        .collect()
}

/// Notification ntfy best-effort (`homelab-tools ntfy publish`, phase 6) :
/// jamais bloquante (publish peut prendre ~28 s) et silencieuse en l'absence
/// de `LAB_DOC_NTFY` (exécution locale).
fn notify_action(name: &str, unit: &str, outcome: &str, detail: &str) {
    let Ok(ntfy) = std::env::var("LAB_DOC_NTFY") else {
        return;
    };
    let title = format!("lab-doc action : {name}");
    let mut body = format!("unité {unit}\nrésultat : {outcome}");
    if !detail.is_empty() {
        body.push_str(&format!("\n{detail}"));
    }
    std::thread::spawn(move || {
        let Ok(mut child) = Command::new(ntfy)
            .args([
                "ntfy",
                "publish",
                "--topic",
                "homelab-alerts",
                "--title",
                &title,
                "--tags",
                "robot",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(body.as_bytes());
        }
        let _ = child.wait();
    });
}

/// Vrai si l'action est dans la fenêtre de cooldown ; dans ce cas renvoie les
/// secondes restantes, sinon enregistre le déclenchement.
fn cooldown_remaining(cfg: &Config, name: &str) -> Option<u64> {
    let mut last_runs = cfg.last_runs.lock().expect("verrou cooldown");
    let now = Instant::now();
    if let Some(last) = last_runs.get(name) {
        if let Some(wait) = remaining_cooldown(*last, now) {
            return Some(wait);
        }
    }
    last_runs.insert(name.to_string(), now);
    None
}

fn remaining_cooldown(last: Instant, now: Instant) -> Option<u64> {
    let elapsed = now.saturating_duration_since(last);
    (elapsed < Duration::from_secs(ACTION_COOLDOWN_SECS))
        .then(|| ACTION_COOLDOWN_SECS - elapsed.as_secs())
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or("").trim().to_string()
}

/// Session CSRF : le cookie `lab_doc_sid` porte un identifiant aléatoire, le
/// jeton correspondant vit en mémoire. Un cookie inconnu (service redémarré,
/// carte effacée) obtient une nouvelle session.
fn ensure_session(cfg: &Config, cookie: Option<&str>) -> (String, String, bool) {
    let mut sessions = cfg.sessions.lock().expect("verrou sessions");
    if let Some(sid) = cookie.and_then(cookie_sid) {
        if let Some(token) = sessions.get(sid) {
            return (sid.to_string(), token.clone(), false);
        }
    }
    let sid = random_hex(16);
    let token = random_hex(32);
    if sessions.len() >= 128 {
        // Un utilisateur : au-delà, ce sont des sessions orphelines.
        sessions.clear();
    }
    sessions.insert(sid.clone(), token.clone());
    (sid, token, true)
}

fn csrf_valid(cfg: &Config, cookie: Option<&str>, csrf: Option<&str>) -> bool {
    let sessions = cfg.sessions.lock().expect("verrou sessions");
    token_matches(&sessions, cookie.and_then(cookie_sid), csrf)
}

fn token_matches(
    sessions: &HashMap<String, String>,
    sid: Option<&str>,
    token: Option<&str>,
) -> bool {
    let (Some(sid), Some(token)) = (sid, token) else {
        return false;
    };
    !token.is_empty() && sessions.get(sid).is_some_and(|expected| expected == token)
}

fn cookie_sid(cookie: &str) -> Option<&str> {
    cookie.split(';').find_map(|part| {
        let (key, value) = part.trim().split_once('=')?;
        (key == "lab_doc_sid" && !value.is_empty()).then_some(value)
    })
}

fn session_cookie(sid: &str) -> Header {
    Header::from_bytes(
        &b"Set-Cookie"[..],
        format!("lab_doc_sid={sid}; Path=/; HttpOnly; Secure; SameSite=Strict"),
    )
    .expect("cookie statique valide")
}

/// 128 bits d'urandom (jamais devinable) ; repli xorshift horloge+pid si
/// `/dev/urandom` est inaccessible — le pire cas reste un identifiant aléatoire.
fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    let ok = fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut buf))
        .is_ok();
    if !ok {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let mut x = nanos ^ u128::from(std::process::id());
        for byte in &mut buf {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *byte = x as u8;
        }
    }
    buf.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn html(status: u16, body: String) -> Resp {
    html_headers(status, body, vec![])
}

fn html_headers(status: u16, body: String, extra: Vec<Header>) -> Resp {
    let content_type = Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..])
        .expect("en-tête statique valide");
    let mut response = Response::from_data(body.into_bytes())
        .with_status_code(StatusCode(status))
        .with_header(content_type);
    for header in extra {
        response.add_header(header);
    }
    response
}

fn asset(bytes: Vec<u8>, mime: &str) -> Resp {
    let header = Header::from_bytes(&b"Content-Type"[..], mime.as_bytes().to_vec())
        .expect("en-tête statique valide");
    Response::from_data(bytes).with_header(header)
}

fn mime_for(name: &str) -> &'static str {
    match Path::new(name).extension().and_then(|ext| ext.to_str()) {
        Some("js") => "application/javascript",
        Some("css") => "text/css",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

/// Paramètre d'un corps `application/x-www-form-urlencoded` (htmx `hx-vals`).
fn form_param(body: &str, key: &str) -> Option<String> {
    body.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name == key).then(|| percent_decode(value))
    })
}

fn query_param(query: Option<&str>, key: &str) -> String {
    let Some(query) = query else {
        return String::new();
    };
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return percent_decode(v);
        }
    }
    String::new()
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3])
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok());
                match hex {
                    Some(byte) => {
                        out.push(byte);
                        i += 3;
                    }
                    None => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_decode_handles_utf8_and_spaces() {
        assert_eq!(percent_decode("vpn%20torrent"), "vpn torrent");
        assert_eq!(percent_decode("caf%C3%A9"), "café");
        assert_eq!(percent_decode("a+b"), "a b");
        assert_eq!(percent_decode("100%"), "100%");
    }

    #[test]
    fn query_param_extracts_key() {
        assert_eq!(query_param(Some("q=vpn&x=1"), "q"), "vpn");
        assert_eq!(query_param(Some("x=1&q=restic"), "q"), "restic");
        assert_eq!(query_param(Some("x=1"), "q"), "");
        assert_eq!(query_param(None, "q"), "");
    }

    #[test]
    fn mime_for_common_assets() {
        assert_eq!(mime_for("htmx.min.js"), "application/javascript");
        assert_eq!(mime_for("style.css"), "text/css");
        assert_eq!(mime_for("data.bin"), "application/octet-stream");
    }

    #[test]
    fn cookie_sid_requires_the_right_cookie() {
        assert_eq!(
            cookie_sid("a=b; lab_doc_sid=deadbeef; c=d"),
            Some("deadbeef")
        );
        assert_eq!(cookie_sid("lab_doc_sid="), None);
        assert_eq!(cookie_sid("other=1"), None);
    }

    #[test]
    fn token_matches_requires_known_session_and_equal_token() {
        let mut sessions = HashMap::new();
        sessions.insert("sid1".to_string(), "tok1".to_string());
        assert!(token_matches(&sessions, Some("sid1"), Some("tok1")));
        assert!(!token_matches(&sessions, Some("sid1"), Some("tok2")));
        assert!(!token_matches(&sessions, Some("sid2"), Some("tok1")));
        assert!(!token_matches(&sessions, None, Some("tok1")));
        assert!(!token_matches(&sessions, Some("sid1"), None));
        assert!(!token_matches(&sessions, Some("sid1"), Some("")));
    }

    #[test]
    fn random_hex_is_hex_of_the_requested_size() {
        let token = random_hex(16);
        assert_eq!(token.len(), 32);
        assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn cooldown_window_is_sixty_seconds() {
        let now = Instant::now();
        assert_eq!(remaining_cooldown(now, now), Some(60));
        assert_eq!(
            remaining_cooldown(now - Duration::from_secs(30), now),
            Some(30)
        );
        assert_eq!(remaining_cooldown(now - Duration::from_secs(61), now), None);
    }

    #[test]
    fn first_line_keeps_only_the_headline() {
        assert_eq!(first_line("refus\nsuite\n"), "refus");
        assert_eq!(first_line(""), "");
    }

    #[test]
    fn form_param_reads_confirmation() {
        assert_eq!(
            form_param("confirm=oui", "confirm"),
            Some("oui".to_string())
        );
        assert_eq!(
            form_param("a=1&confirm=oui", "confirm"),
            Some("oui".to_string())
        );
        assert_eq!(
            form_param("confirm=o%75i", "confirm"),
            Some("oui".to_string())
        );
        assert_eq!(form_param("a=1", "confirm"), None);
        assert_eq!(form_param("", "confirm"), None);
    }

    #[test]
    fn sanitize_field_neutralizes_log_injection() {
        assert_eq!(sanitize_field("musique-prepare"), "musique-prepare");
        assert_eq!(sanitize_field("a b\nc=1"), "a_b_c=1");
        assert_eq!(sanitize_field(""), "");
        assert_eq!(sanitize_field(&"x".repeat(200)).len(), 80);
    }
}
