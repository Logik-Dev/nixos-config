//! Serveur HTTP minimal (tiny_http, synchrone — un utilisateur derrière
//! Traefik, l'async n'achète rien, cf. §5.6 du plan).

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
}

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
    });

    let server = Server::http((host, port)).map_err(|err| format!("bind {host}:{port} : {err}"))?;
    for request in server.incoming_requests() {
        let method = request.method().as_str().to_string();
        let url = request.url().to_string();
        let response = handle(&cfg, &url);
        eprintln!("{method} {url} -> {}", response.status_code().0);
        let _ = request.respond(response);
    }
    Ok(())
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

fn handle(cfg: &Config, url: &str) -> Resp {
    let (path, query) = match url.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (url, None),
    };

    match path {
        "/" => html(200, pages::index(&cfg.docs, &cfg.nav, cfg.facts.as_ref())),
        "/services" => {
            let statuses = cfg.facts.as_ref().map(status::collect).unwrap_or_default();
            html(
                200,
                pages::services_page(cfg.facts.as_ref(), &statuses, &cfg.nav),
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
            html(
                200,
                pages::actions_page(cfg.facts.as_ref(), &states, &cfg.nav),
            )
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
            html(200, pages::search_page(&hits, &fact_hits, &q, &cfg.nav))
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
                pages::services_fragment(cfg.facts.as_ref(), &statuses).into_string(),
            )
        }
        "/assets/style.css" => asset(pages::style_css().as_bytes().to_vec(), "text/css"),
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

fn html(status: u16, body: String) -> Resp {
    let header = Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..])
        .expect("en-tête statique valide");
    Response::from_data(body.into_bytes())
        .with_status_code(StatusCode(status))
        .with_header(header)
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
}
