//! Templates maud : chaque balise est vérifiée à la compilation (une balise
//! non fermée casse le build), et les interpolations sont échappées.

use lab_core::facts::{Facts, Service};
use lab_core::markdown::{self, Nav};
use lab_core::search::Hit;
use maud::{DOCTYPE, Markup, PreEscaped, html};
use std::collections::BTreeMap;
use std::path::Path;

use crate::status::ServiceStatus;

const STYLE: &str = r#"
:root { color-scheme: dark; --bg:#11141a; --panel:#171b23; --fg:#dce3ee; --muted:#8b95a7; --accent:#6ea8fe; --border:#2a3140; }
* { box-sizing: border-box; }
body { margin:0; background:var(--bg); color:var(--fg); font:15px/1.55 system-ui, sans-serif; }
a { color:var(--accent); text-decoration:none; }
a:hover { text-decoration:underline; }
header { display:flex; gap:1.5rem; align-items:center; padding:.7rem 1.2rem; border-bottom:1px solid var(--border); background:var(--panel); position:sticky; top:0; }
header .brand { font-weight:700; }
header form { margin-left:auto; }
input[type=search] { background:var(--bg); border:1px solid var(--border); color:var(--fg); padding:.35rem .6rem; border-radius:6px; min-width:16rem; }
.layout { display:grid; grid-template-columns: 19rem 1fr; min-height: calc(100vh - 3.2rem); }
nav.sidebar { border-right:1px solid var(--border); padding:1rem; overflow-y:auto; max-height: calc(100vh - 3.2rem); position:sticky; top:3.2rem; }
nav.sidebar h3 { margin:1rem 0 .3rem; font-size:.8rem; text-transform:uppercase; color:var(--muted); letter-spacing:.05em; }
nav.sidebar ul { list-style:none; margin:0; padding:0; }
nav.sidebar li a { display:block; padding:.15rem .4rem; border-radius:5px; color:var(--fg); }
nav.sidebar li a.active { background:var(--panel); color:var(--accent); }
main { padding:1.2rem 2rem 4rem; max-width: 62rem; }
main h1, main h2, main h3 { line-height:1.25; }
table { border-collapse:collapse; width:100%; margin:1rem 0; }
th, td { border:1px solid var(--border); padding:.35rem .6rem; text-align:left; vertical-align:top; }
th { background:var(--panel); }
code, pre { background:var(--panel); border:1px solid var(--border); border-radius:6px; }
code { padding:.1rem .3rem; }
pre { padding:.6rem .8rem; overflow-x:auto; }
pre code { border:0; padding:0; background:transparent; }
blockquote { border-left:3px solid var(--accent); margin:1rem 0; padding:.2rem 1rem; color:var(--muted); background:var(--panel); }
.cards { display:grid; grid-template-columns:repeat(auto-fit,minmax(11rem,1fr)); gap:.8rem; margin:1rem 0; }
.card { background:var(--panel); border:1px solid var(--border); border-radius:8px; padding:.8rem; }
.card .n { font-size:1.6rem; font-weight:700; }
.card .l { color:var(--muted); font-size:.85rem; }
.search-hit { border-bottom:1px solid var(--border); padding:.5rem 0; }
.search-hit .snippet { color:var(--muted); font-size:.92rem; }
.dot { font-size:.8rem; }
.dot.ok { color:#4ade80; }
.dot.ko { color:#f87171; }
.dot.unknown { color:#8b95a7; }
"#;

pub fn style_css() -> &'static str {
    STYLE
}

pub fn layout(title: &str, nav: &Nav, active: Option<&str>, content: Markup) -> String {
    html! {
        (DOCTYPE)
        html lang="fr" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (title) " — Homelab" }
                link rel="stylesheet" href="/assets/style.css";
                script src="/assets/htmx.min.js" defer {}
            }
            body {
                header {
                    a.brand href="/" { "Homelab — logikdev" }
                    form action="/search" method="get" {
                        input type="search" name="q" placeholder="Rechercher dans la doc…" autofocus;
                    }
                }
                div.layout {
                    nav.sidebar {
                        @for section in &nav.sections {
                            @if let Some(section_title) = &section.title {
                                h3 { (section_title) }
                            }
                            ul {
                                @for item in &section.items {
                                    li {
                                        a href=(format!("/doc/{}", item.slug))
                                          class=(if active == Some(item.slug.as_str()) { "active" } else { "" }) {
                                            (item.title)
                                        }
                                    }
                                }
                            }
                        }
                    }
                    main { (content) }
                }
            }
        }
    }
    .into_string()
}

fn service_url(facts: &Facts, name: &str) -> Option<String> {
    let domain = facts.constants.get("domain")?.as_str()?;
    Some(format!("https://{name}.{}.{}", facts.host, domain))
}

fn doc_link(service: &Service) -> Option<String> {
    let doc = service.doc.as_ref()?;
    let slug = markdown::slug_for(&doc.path);
    Some(format!("/doc/{slug}#{}", doc.anchor))
}

fn stats_cards(facts: Option<&Facts>) -> Markup {
    html! {
        div.cards {
            @if let Some(f) = facts {
                div.card { div.n { (f.services.len()) } div.l { "services Traefik" } }
                div.card { div.n { (f.timers.len()) } div.l { "timers systemd" } }
                div.card { div.n { (f.secrets.len()) } div.l { "secrets agenix" } }
                div.card { div.n { (f.mounts.len()) } div.l { "systèmes de fichiers" } }
            }
        }
    }
}

pub fn index(docs: &Path, nav: &Nav, facts: Option<&Facts>) -> String {
    let body = markdown::render(docs, "index.md")
        .unwrap_or_else(|| "<p>Aucun <code>index.md</code> trouvé.</p>".to_string());
    let heading = facts.map_or("Accueil".to_string(), |f| format!("Accueil — {}", f.host));
    let content = html! {
        (stats_cards(facts))
        (PreEscaped(body))
    };
    layout(&heading, nav, None, content)
}

pub fn doc_page(docs: &Path, nav: &Nav, rel: &str, facts: Option<&Facts>) -> String {
    let text = std::fs::read_to_string(docs.join(rel)).unwrap_or_default();
    let title = markdown::page_title(&text, rel);
    let body =
        markdown::render(docs, rel).unwrap_or_else(|| "<p>Page introuvable.</p>".to_string());
    let content = html! {
        (PreEscaped(body))
        @if let Some(f) = facts {
            p style="color:var(--muted);font-size:.85rem" {
                "Faits de " (f.host)
                @if let Some(v) = f.os_version() { " (" (v) ")" }
                " — " a href="/services" { "services" } " · " a href="/secrets" { "secrets" }
            }
        }
    };
    layout(&title, nav, Some(rel), content)
}

pub fn services_page(
    facts: Option<&Facts>,
    statuses: &BTreeMap<String, ServiceStatus>,
    nav: &Nav,
) -> String {
    let content = match facts {
        None => html! { p { "Aucun fichier de faits chargé (lancer avec --facts)." } },
        Some(_) => services_fragment(facts, statuses),
    };
    layout("Services", nav, None, content)
}

/// Fragment rafraîchi par htmx (`hx-trigger="every 10s"`) : le `<div>` porte
/// l'id et les attributs, pour que `outerHTML` remplace tout le bloc.
pub fn services_fragment(
    facts: Option<&Facts>,
    statuses: &BTreeMap<String, ServiceStatus>,
) -> Markup {
    html! {
        div id="services-status"
            hx-get="/fragments/services"
            hx-trigger="every 10s"
            hx-swap="outerHTML" {
            @match facts {
                None => p { "Aucun fait chargé." },
                Some(f) => (services_table(f, statuses)),
            }
        }
    }
}

fn state_dot(state: Option<bool>) -> Markup {
    let (class, label) = match state {
        Some(true) => ("ok", "actif"),
        Some(false) => ("ko", "inactif"),
        None => ("unknown", "inconnu"),
    };
    html! { span class=(format!("dot {class}")) title=(label) { "●" } }
}

fn services_table(facts: &Facts, statuses: &BTreeMap<String, ServiceStatus>) -> Markup {
    html! {
        h1 { "Services exposés — " (facts.host) }
        p { "Dérivé de " code { "traefik.services" } " via facts.json ; les liens pointent vers la doc déclarée par chaque service. Colonnes d'état : unité systemd (phase 4) et sonde blackbox " code { "probe_success{service=…}" } " (rafraîchies toutes les 10 s)." }
        table {
            thead {
                tr {
                    th { "Service" }
                    th { "Port" }
                    th { "Catégorie" }
                    th { "Authelia" }
                    th { "Système" }
                    th { "Sonde" }
                    th { "URL" }
                    th { "Doc" }
                }
            }
            tbody {
                @for (name, service) in &facts.services {
                    tr {
                        td { code { (name) } }
                        td { (service.port.map_or("—".to_string(), |p| p.to_string())) }
                        td { (service.category.as_deref().unwrap_or("—")) }
                        td { (if service.enable_authelia { "oui" } else { "non" }) }
                        td {
                            @match statuses.get(name) {
                                Some(status) => (state_dot(status.systemd_active)),
                                None => (state_dot(None)),
                            }
                        }
                        td {
                            @match statuses.get(name) {
                                Some(status) => (state_dot(status.probe_success)),
                                None => (state_dot(None)),
                            }
                        }
                        td {
                            @if let Some(url) = service_url(facts, name) {
                                a href=(url) { (url.trim_start_matches("https://")) }
                            } @else { "—" }
                        }
                        td {
                            @if let Some(link) = doc_link(service) {
                                a href=(link) { "doc" }
                            } @else { "—" }
                        }
                    }
                }
            }
        }
    }
}

pub fn secrets_page(facts: Option<&Facts>, nav: &Nav) -> String {
    let content = match facts {
        None => html! { p { "Aucun fichier de faits chargé." } },
        Some(f) => html! {
            h1 { "Secrets agenix — " (f.host) }
            p { "Inventaire sans les valeurs : chemin, propriétaire, mode, source chiffrée." }
            table {
                thead { tr { th { "Nom" } th { "Chemin runtime" } th { "Owner" } th { "Mode" } th { "Fichier .age" } } }
                tbody {
                    @for (name, secret) in &f.secrets {
                        tr {
                            td { code { (name) } }
                            td { code { (secret.path) } }
                            td { (secret.owner.as_deref().unwrap_or("—")) }
                            td { code { (secret.mode.as_deref().unwrap_or("—")) } }
                            td { code { (secret.rekey_file.as_deref().unwrap_or("—")) } }
                        }
                    }
                }
            }
        },
    };
    layout("Secrets", nav, None, content)
}

pub fn host_page(facts: Option<&Facts>, nav: &Nav, requested: &str) -> Option<String> {
    let f = facts?;
    if requested != f.host {
        return None;
    }
    let content = html! {
        h1 { "Hôte " (f.host) }
        @if let Some(rev) = &f.flake_rev { p { "flake : " code { (rev) } } }
        @if let Some(v) = f.os_version() { p { "OS : " code { (v) } } }

        @if let Some(domain) = f.constants.get("domain").and_then(|v| v.as_str()) {
            h2 { "Séries temporelles" }
            p {
                "Les graphes restent dans Grafana (l'en-tête Traefik " code { "X-Frame-Options: SAMEORIGIN" } " interdit l'iframe) : "
                a href=(format!("https://grafana.{}.{domain}/d/homelab/homelab?from=now-24h&to=now&kiosk", f.host)) { "tableau de bord Homelab" }
            }
        }

        h2 { "Timers" }
        table {
            thead { tr { th { "Unité" } th { "OnCalendar" } } }
            tbody {
                @for (name, timer) in &f.timers {
                    tr { td { code { (name) } } td { (format_oncalendar(timer.on_calendar.as_ref())) } }
                }
            }
        }

        h2 { "Mounts" }
        table {
            thead { tr { th { "Point de montage" } th { "Device" } th { "Type" } } }
            tbody {
                @for mount in &f.mounts {
                    tr { td { code { (mount.mount_point) } } td { code { (mount.device) } } td { (mount.fs_type) } }
                }
            }
        }

        @if let Some(fw) = &f.firewall {
            h2 { "Firewall" }
            p { "TCP : " code { (join_ports(&fw.allowed_tcp_ports)) } }
            p { "UDP : " code { (join_ports(&fw.allowed_udp_ports)) } }
        }

        @if let Some(launchd) = &f.launchd {
            h2 { "Launchd" }
            pre { code { (serde_json::to_string_pretty(launchd).unwrap_or_default()) } }
        }
        @if let Some(brew) = &f.homebrew {
            h2 { "Homebrew" }
            pre { code { (serde_json::to_string_pretty(brew).unwrap_or_default()) } }
        }
    };
    Some(layout(&format!("Hôte {}", f.host), nav, None, content))
}

fn join_ports(ports: &[u16]) -> String {
    if ports.is_empty() {
        "—".to_string()
    } else {
        ports
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn format_oncalendar(value: Option<&serde_json::Value>) -> String {
    match value {
        None | Some(serde_json::Value::Null) => "—".to_string(),
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .map(|v| v.as_str().unwrap_or("?"))
            .collect::<Vec<_>>()
            .join(", "),
        Some(other) => other.to_string(),
    }
}

fn search_results_markup(hits: &[Hit], query: &str) -> Markup {
    html! {
        @if query.trim().is_empty() {
            p style="color:var(--muted)" { "Taper une requête (ex. “vpn”, “restic”, “nufmt”)." }
        } @else if hits.is_empty() {
            p { "Aucun résultat pour " strong { (query) } "." }
        } @else {
            p style="color:var(--muted)" { (hits.len()) " résultat(s) pour " strong { (query) } }
            @for hit in hits {
                div.search-hit {
                    a href=(format!("/doc/{}", hit.slug)) { strong { (hit.title) } }
                    div.snippet { (hit.snippet) }
                }
            }
        }
    }
}

pub fn search_fragment(hits: &[Hit], query: &str) -> Markup {
    search_results_markup(hits, query)
}

pub fn search_page(hits: &[Hit], query: &str, nav: &Nav) -> String {
    let content = html! {
        h1 { "Recherche" }
        form action="/search" method="get" {
            input type="search" name="q" value=(query) style="min-width:24rem";
            " " button type="submit" { "Chercher" }
        }
        div
            id="results"
            hx-get="/fragments/search"
            hx-trigger="keyup changed delay:200ms from:input[type=search]"
            hx-target="#results"
            hx-include="closest form" {
            (search_results_markup(hits, query))
        }
    };
    layout("Recherche", nav, None, content)
}

pub fn not_found(nav: &Nav) -> String {
    layout(
        "Introuvable",
        nav,
        None,
        html! { h1 { "404" } p { "Cette page n'existe pas." } },
    )
}
