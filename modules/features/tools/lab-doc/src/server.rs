//! Serveur HTTP minimal (tiny_http, synchrone — un utilisateur derrière
//! Traefik, l'async n'achète rien, cf. §5.6 du plan).

use std::error::Error;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use lab_core::facts::Facts;
use lab_core::markdown as md;
use tiny_http::{Header, Response, Server, StatusCode};

use crate::actions;
use crate::ctx::{Ctx, Live};
use crate::env::Env;
use crate::http::{header_value, mime_for, percent_decode};
use crate::pages;
use crate::ports::{
    CliGit, JournalAuditor, NoopNotify, Notify, Ntfy, PrometheusProbe, RealSystemCtl,
};
use crate::routes::{self, Route};
use crate::session::{Cooldowns, Sessions};
use crate::status::StatusCache;

/// Intervalle minimal entre deux déclenchements d'une même action.
const ACTION_COOLDOWN_SECS: u64 = 60;

/// Durée de validité du cache d'états (le poll htmx de `/services` est à 10 s).
const STATUS_CACHE_SECS: u64 = 5;

type Resp = Response<std::io::Cursor<Vec<u8>>>;

struct State {
    docs: PathBuf,
    repo: Option<PathBuf>,
    facts: FactsCache,
    assets: Option<PathBuf>,
    options_src: Option<PathBuf>,
    nav: md::Nav,
    sessions: Sessions,
    cooldowns: Cooldowns,
    status_cache: StatusCache,
    systemctl: RealSystemCtl,
    probe: PrometheusProbe,
    git: CliGit,
    notify: Box<dyn Notify>,
    auditor: JournalAuditor,
}

impl State {
    fn live(&self) -> Live<'_> {
        Live {
            systemctl: &self.systemctl,
            probe: &self.probe,
            notify: self.notify.as_ref(),
            auditor: &self.auditor,
            sessions: &self.sessions,
            cooldowns: &self.cooldowns,
        }
    }

    fn ctx<'a>(
        &'a self,
        live: Option<&'a Live<'a>>,
        facts: Option<&'a Facts>,
        query: Option<&'a str>,
        csrf: Option<&'a str>,
    ) -> Ctx<'a> {
        Ctx::new(
            &self.docs,
            self.repo.as_deref(),
            &self.nav,
            facts,
            &self.git,
        )
        .live(live)
        .query(query)
        .csrf(csrf)
        .assets(self.assets.as_deref())
        .options(self.options_src.as_deref())
        .status_cache(Some(&self.status_cache))
    }
}

/// Faits rechargés quand la cible du lien change (`/etc/homelab/facts.json` →
/// store) : un switch NixOS ne redémarre pas lab-doc, les pages ne doivent pas
/// servir l'ancien état. La mtime couvre aussi un fichier non symlinké.
struct FactsCache {
    path: Option<PathBuf>,
    inner: Mutex<Option<(PathBuf, Option<SystemTime>, Option<Arc<Facts>>)>>,
}

impl FactsCache {
    fn new(path: Option<&Path>) -> Self {
        Self {
            path: path.map(Path::to_path_buf),
            inner: Mutex::new(None),
        }
    }

    fn get(&self) -> Option<Arc<Facts>> {
        let path = self.path.as_ref()?;
        let key = fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        let modified = fs::metadata(path).and_then(|meta| meta.modified()).ok();
        let mut inner = self.inner.lock().expect("verrou facts");
        if let Some((cached, cached_modified, facts)) = inner.as_ref() {
            if cached == &key && cached_modified == &modified {
                return facts.clone();
            }
        }
        let facts = load_facts(Some(path)).map(Arc::new);
        *inner = Some((key, modified, facts.clone()));
        facts
    }
}

pub fn run(
    env: &Env,
    host: &str,
    port: u16,
    docs_dir: &Path,
    facts_path: Option<&Path>,
) -> Result<(), Box<dyn Error>> {
    let docs = md::resolve_docs_dir(docs_dir);
    let nav = md::parse_summary(&docs);

    eprintln!(
        "lab-doc: docs={} facts={} assets={} → http://{host}:{port}",
        docs.display(),
        facts_path.map_or_else(|| "<aucun>".to_string(), |p| p.display().to_string()),
        env.assets
            .as_deref()
            .map_or_else(|| "<aucun>".to_string(), |p| p.display().to_string()),
    );

    let state = State {
        repo: docs.parent().map(Path::to_path_buf),
        docs,
        facts: FactsCache::new(facts_path),
        assets: env.assets.clone(),
        options_src: env.options_md.clone(),
        nav,
        sessions: Sessions::default(),
        cooldowns: Cooldowns::new(Duration::from_secs(ACTION_COOLDOWN_SECS)),
        status_cache: StatusCache::new(Duration::from_secs(STATUS_CACHE_SECS)),
        systemctl: RealSystemCtl {
            bin: env.systemctl.clone(),
        },
        probe: PrometheusProbe {
            base: env.prometheus_url.clone(),
        },
        git: CliGit {
            bin: env.git.clone(),
        },
        notify: match &env.ntfy {
            Some(bin) => Box::new(Ntfy { bin: bin.clone() }),
            None => Box::new(NoopNotify),
        },
        auditor: JournalAuditor,
    };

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
            &state,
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

pub fn load_facts(path: Option<&Path>) -> Option<Facts> {
    let path = path?;
    match fs::read_to_string(path) {
        Ok(text) => match Facts::from_json(&text) {
            Ok(facts) => {
                if facts.schema != lab_core::facts::CURRENT_SCHEMA {
                    eprintln!(
                        "lab-doc: facts schéma {} (attendu {}) : champs inconnus ignorés",
                        facts.schema,
                        lab_core::facts::CURRENT_SCHEMA
                    );
                }
                Some(facts)
            }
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
    state: &State,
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
        return handle_post(state, path, cookie, csrf, body);
    }

    let live = state.live();
    let facts = state.facts.get();
    // Le jeton CSRF n'existe que pour `/actions` (session créée à l'affichage).
    let (csrf_token, extra_headers) = if path == "/actions" {
        let (sid, token, is_new) = state.sessions.ensure(cookie);
        let headers = if is_new {
            vec![session_cookie(&sid)]
        } else {
            vec![]
        };
        (Some(token), headers)
    } else {
        (None, vec![])
    };
    let ctx = state.ctx(
        Some(&live),
        facts.as_deref(),
        query,
        csrf_token.as_ref().map(|token| token.as_str()),
    );

    match routes::resolve(path) {
        Route::Page(spec) => html_headers(200, (spec.render)(&ctx), extra_headers),
        Route::Doc { slug } => {
            let slug = percent_decode(slug);
            match md::canonical_slug(ctx.docs, &slug) {
                Some(rel) => html(200, pages::doc_page(&ctx, &rel)),
                None => html(404, pages::not_found(&ctx)),
            }
        }
        Route::Alert { name } => {
            let name = percent_decode(name);
            match pages::alert_page(&ctx, &name) {
                Some(page) => html(200, page),
                None => html(404, pages::not_found(&ctx)),
            }
        }
        Route::Host { name } => {
            let name = percent_decode(name);
            match pages::host_page(&ctx, &name) {
                Some(page) => html(200, page),
                None => html(404, pages::not_found(&ctx)),
            }
        }
        Route::FragmentSearch => html(200, pages::search_fragment(&ctx).into_string()),
        Route::FragmentServices => html(200, pages::services_fragment(&ctx).into_string()),
        Route::Asset { path } => asset(state, path),
        Route::NotFound => html(404, pages::not_found(&ctx)),
    }
}

/// POST réservés aux actions : la chaîne d'auth est éprouvée avant tout
/// pouvoir, et l'issue passe par le point unique `actions::finish`.
fn handle_post(
    state: &State,
    path: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
    body: &str,
) -> Resp {
    let live = state.live();
    let facts = state.facts.get();
    let ctx = state.ctx(Some(&live), facts.as_deref(), None, None);
    actions::finish(&live, actions::run(&ctx, &live, path, cookie, csrf, body))
}

fn asset(state: &State, name: &str) -> Resp {
    match name {
        "style.css" => asset_bytes(pages::style_css().as_bytes().to_vec(), "text/css"),
        "app.js" => asset_bytes(
            pages::app_js().as_bytes().to_vec(),
            "application/javascript",
        ),
        _ => {
            let safe = !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
            match (safe, state.assets.as_ref()) {
                (true, Some(dir)) => match fs::read(dir.join(name)) {
                    Ok(bytes) => asset_bytes(bytes, mime_for(name)),
                    Err(_) => html(404, format!("asset introuvable : {name}")),
                },
                _ => html(404, "asset indisponible (LAB_DOC_ASSETS)".to_string()),
            }
        }
    }
}

fn session_cookie(sid: &str) -> Header {
    Header::from_bytes(
        &b"Set-Cookie"[..],
        format!("lab_doc_sid={sid}; Path=/; HttpOnly; Secure; SameSite=Strict"),
    )
    .expect("cookie statique valide")
}

pub(crate) fn html(status: u16, body: String) -> Resp {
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

fn asset_bytes(bytes: Vec<u8>, mime: &str) -> Resp {
    let header = Header::from_bytes(&b"Content-Type"[..], mime.as_bytes().to_vec())
        .expect("en-tête statique valide");
    Response::from_data(bytes).with_header(header)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_cache_without_path_is_empty() {
        let cache = FactsCache::new(None);
        assert!(cache.get().is_none());
    }

    fn test_state(dir: &Path) -> State {
        let docs = dir.join("docs");
        fs::create_dir_all(&docs).unwrap();
        fs::write(
            dir.join("facts.json"),
            r#"{"schema":1,"host":"hyper","actions":{"x":{"unit":"x.service","description":"X."}}}"#,
        )
        .unwrap();
        State {
            docs,
            repo: Some(dir.to_path_buf()),
            facts: FactsCache::new(Some(&dir.join("facts.json"))),
            assets: None,
            options_src: None,
            nav: md::Nav::default(),
            sessions: Sessions::default(),
            cooldowns: Cooldowns::new(Duration::from_secs(60)),
            status_cache: StatusCache::new(Duration::from_secs(0)),
            systemctl: RealSystemCtl {
                bin: PathBuf::from("/nonexistent/systemctl"),
            },
            probe: PrometheusProbe {
                base: "http://127.0.0.1:1".to_string(),
            },
            git: CliGit {
                bin: PathBuf::from("/nonexistent/git"),
            },
            notify: Box::new(NoopNotify),
            auditor: JournalAuditor,
        }
    }

    #[test]
    fn router_serves_every_page_and_rejects_the_rest() {
        let dir = std::env::temp_dir().join(format!("lab-doc-router-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let state = test_state(&dir);

        for page in crate::routes::PAGES {
            let response = handle(&state, "GET", page.route, None, None, "");
            assert_eq!(response.status_code().0, 200, "route {}", page.route);
        }
        assert_eq!(
            handle(&state, "GET", "/inconnu", None, None, "")
                .status_code()
                .0,
            404
        );
        assert_eq!(
            handle(&state, "GET", "/doc/../../etc/passwd", None, None, "")
                .status_code()
                .0,
            404
        );
        assert_eq!(
            handle(&state, "GET", "/assets/style.css", None, None, "")
                .status_code()
                .0,
            200
        );
        assert_eq!(
            handle(&state, "POST", "/actions/x", None, None, "")
                .status_code()
                .0,
            403
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn facts_cache_reloads_when_the_symlink_target_changes() {
        use std::os::unix::fs::symlink;

        let dir = std::env::temp_dir().join(format!("lab-doc-facts-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.json"), r#"{"schema":1,"host":"hyper"}"#).unwrap();
        fs::write(dir.join("b.json"), r#"{"schema":1,"host":"m4"}"#).unwrap();
        let link = dir.join("facts.json");
        symlink("a.json", &link).unwrap();

        let cache = FactsCache::new(Some(&link));
        assert_eq!(cache.get().unwrap().host, "hyper");
        assert_eq!(cache.get().unwrap().host, "hyper");

        fs::remove_file(&link).unwrap();
        symlink("b.json", &link).unwrap();
        assert_eq!(cache.get().unwrap().host, "m4");

        let _ = fs::remove_dir_all(&dir);
    }
}
