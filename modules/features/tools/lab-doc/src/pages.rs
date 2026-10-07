//! Templates maud : chaque balise est vérifiée à la compilation (une balise
//! non fermée casse le build), et les interpolations sont échappées.

use lab_core::facts::{Facts, Service};
use lab_core::markdown::{self, Nav};
use lab_core::search::{FactHit, Hit};
use maud::{DOCTYPE, Markup, PreEscaped, html};
use std::collections::BTreeMap;
use std::path::Path;

use crate::status::{ServiceStatus, UnitState};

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
.warn { background:#3a1d1d; border:1px solid #7f1d1d; border-radius:8px; padding:.6rem .9rem; margin:1rem 0; }
.warn strong { color:#f87171; }
.graph-scroll { overflow-x:auto; background:var(--panel); border:1px solid var(--border); border-radius:8px; padding:1rem; }
.graph-scroll .mermaid { margin:0; }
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
                div.card { div.n { (f.alerts.len()) } div.l { "règles d'alerte" } }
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
        @if facts.is_some() {
            p {
                a href="/services" { "Services" } " · "
                a href="/secrets" { "Secrets" } " · "
                a href="/alerts" { "Alertes & runbooks" } " · "
                a href="/backups" { "Couverture backup" } " · "
                a href="/graph" { "Graphe" } " · "
                a href="/diff" { "Diff générations" } " · "
                a href="/risques" { "Risques & péremption" } " · "
                a href="/options" { "Options" } " · "
                a href="/actions" { "Actions" }
            }
        }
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
                " — " a href="/services" { "services" } " · " a href="/secrets" { "secrets" } " · " a href="/alerts" { "alertes" }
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
                    tr id=(format!("svc-{name}")) {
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

/// État brut d'une unité pour `/actions` : contrairement aux pastilles de
/// `/services`, on affiche `ActiveState`/`SubState` tels quels — une unité
/// oneshot est `activating` pendant son exécution.
fn unit_state_badge(state: &UnitState) -> Markup {
    if state.active_state.is_empty() {
        return html! { span class="dot unknown" { "● inconnu" } };
    }
    let class = match state.active_state.as_str() {
        "active" => "ok",
        "failed" => "ko",
        _ => "unknown",
    };
    html! { span class=(format!("dot {class}")) { "● " (state.active_state) " (" (state.sub_state) ")" } }
}

/// Fragment de résultat d'une action, échangé par htmx dans `#result-<nom>`.
pub fn action_result(kind: &str, message: &str) -> String {
    html! { span class=(format!("dot {kind}")) { (message) } }.into_string()
}

/// Page `/actions` : l'allowlist `lab.actions` (phase 6) affiche l'état réel
/// des unités et, pour les actions directes, un bouton qui déclenche le
/// `systemctl start` autorisé par la règle polkit générée. Le jeton CSRF est
/// embarqué dans `hx-headers` quand le serveur en fournit un (le rendu
/// statique n'en a pas).
pub fn actions_page(
    facts: Option<&Facts>,
    states: &BTreeMap<String, UnitState>,
    csrf_token: Option<&str>,
    nav: &Nav,
) -> String {
    let content = match facts {
        None => html! { p { "Aucun fichier de faits chargé." } },
        Some(f) => html! {
            h1 { "Actions — " (f.host) }
            p {
                "Allowlist " code { "lab.actions" } " : chaque action correspond exactement à une unité systemd, "
                "déclarée en Nix et vérifiée par " code { "nix flake check" } ". Le démarrage est journalisé "
                "(journald + ntfy), limité à un déclenchement par minute, et les unités sensibles demandent une "
                "confirmation. L'ensemble de ces unités est exactement le pouvoir de l'interface : ni paramètre, "
                "ni endpoint générique."
            }
            @if f.actions.is_empty() {
                p { "Aucune action déclarée sur cet hôte." }
            } @else {
                div hx-headers=[csrf_token.map(|token| format!("{{\"X-CSRF-Token\":\"{token}\"}}"))] {
                    (actions_table(f, states, csrf_token.is_some()))
                }
            }
            @if csrf_token.is_some() {
                script {
                    // Les réponses 4xx/5xx (cooldown, CSRF) ne sont pas
                    // échangées par défaut : on les affiche dans la cellule.
                    "document.body.addEventListener('htmx:responseError', function (evt) {
                        var target = evt.detail.target;
                        if (target && target.id && target.id.indexOf('result-') === 0) {
                            target.innerHTML = '<span class=\"dot ko\">' + evt.detail.xhr.status + ' — ' + evt.detail.xhr.responseText + '</span>';
                        }
                    });"
                }
            }
        },
    };
    layout("Actions", nav, None, content)
}

/// `live` = page servie par le serveur (jeton CSRF présent) : le bundle
/// statique affiche l'allowlist mais aucun bouton — l'exécution n'existe que
/// sur l'hôte.
fn actions_table(f: &Facts, states: &BTreeMap<String, UnitState>, live: bool) -> Markup {
    html! {
        table {
            thead {
                tr {
                    th { "Action" }
                    th { "Unité" }
                    th { "État" }
                    th { "Confirmation" }
                    th { "Description" }
                    th { "Déclencher" }
                }
            }
            tbody {
                @for (name, action) in &f.actions {
                    tr id=(format!("action-{name}")) {
                        td { code { (name) } }
                        td { code { (action.unit) } }
                        td {
                            @match states.get(name) {
                                Some(state) => (unit_state_badge(state)),
                                None => (unit_state_badge(&UnitState::default())),
                            }
                        }
                        td { (if action.confirm { "requise" } else { "directe" }) }
                        td { (action.description) }
                        td {
                            @if live {
                                button hx-post=(format!("/actions/{name}"))
                                       hx-target=(format!("#result-{name}"))
                                       hx-swap="innerHTML"
                                       hx-confirm=[action.confirm.then(|| format!("Démarrer {} ?", action.unit))]
                                       hx-vals=[action.confirm.then(|| "{\"confirm\":\"oui\"}".to_string())] {
                                    "Démarrer"
                                }
                                span id=(format!("result-{name}")) {}
                            } @else {
                                "—"
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn secrets_page(
    facts: Option<&Facts>,
    infos: &BTreeMap<String, crate::secrets::SecretInfo>,
    nav: &Nav,
) -> String {
    let content = match facts {
        None => html! { p { "Aucun fichier de faits chargé." } },
        Some(f) => html! {
            h1 { "Secrets agenix — " (f.host) }
            div.warn {
                strong { "⚠ " } "La clé maîtresse de secours " code { "keys.txt" }
                " n'a pas de copie offsite (SEC-15, " a href="/doc/audit-2026-09" { "audit 2026-09" } ") : si m4 et le YubiKey disparaissent, les secrets sont perdus."
            }
            p { "Inventaire sans les valeurs : chemin, propriétaire, mode, source chiffrée, unités consommatrices et date du dernier rekey." }
            table {
                thead {
                    tr {
                        th { "Nom" }
                        th { "Chemin runtime" }
                        th { "Owner" }
                        th { "Mode" }
                        th { "Consommé par" }
                        th { "Rekey" }
                        th { "Fichier .age" }
                    }
                }
                tbody {
                    @for (name, secret) in &f.secrets {
                        tr {
                            td { code { (name) } }
                            td { code { (secret.path) } }
                            td { (secret.owner.as_deref().unwrap_or("—")) }
                            td { code { (secret.mode.as_deref().unwrap_or("—")) } }
                            td {
                                @match infos.get(name) {
                                    Some(info) if !info.consumers.is_empty() => {
                                        @for unit in &info.consumers {
                                            code { (unit) } " "
                                        }
                                    }
                                    _ => { "—" }
                                }
                            }
                            td {
                                @match infos.get(name).and_then(|info| info.rekey.as_deref()) {
                                    Some(date) => (date),
                                    None => "—",
                                }
                            }
                            td { code { (secret.rekey_file.as_deref().unwrap_or("—")) } }
                        }
                    }
                }
            }
        },
    };
    layout("Secrets", nav, None, content)
}

pub fn alerts_page(facts: Option<&Facts>, nav: &Nav) -> String {
    let content = match facts {
        None => html! { p { "Aucun fichier de faits chargé." } },
        Some(f) => html! {
            h1 { "Alertes Prometheus — " (f.host) }
            p {
                "Une page par règle, extraite de " code { "config.services.prometheus.rules" }
                " ; le clic des notifications ntfy pointe ici (" code { "runbook_url" } ")."
            }
            table {
                thead { tr { th { "Alerte" } th { "Sévérité" } th { "Résumé" } } }
                tbody {
                    @for alert in &f.alerts {
                        tr {
                            td { a href=(format!("/alerts/{}", alert.alert)) { code { (alert.alert) } } }
                            td { (alert.labels.get("severity").map(String::as_str).unwrap_or("—")) }
                            td { (alert.annotations.get("summary").map(String::as_str).unwrap_or("—")) }
                        }
                    }
                }
            }
        },
    };
    layout("Alertes", nav, None, content)
}

pub fn alert_page(facts: Option<&Facts>, nav: &Nav, name: &str) -> Option<String> {
    let f = facts?;
    let alert = f.alerts.iter().find(|alert| alert.alert == name)?;
    let content = html! {
        h1 { code { (alert.alert) } }
        p {
            "Sévérité : " (alert.labels.get("severity").map(String::as_str).unwrap_or("—"))
            @if let Some(duration) = &alert.for_seconds { " · pendant " code { (duration) } }
        }
        h2 { "Expression" }
        pre { code { (alert.expr) } }
        @if !alert.labels.is_empty() {
            h2 { "Labels" }
            table {
                tbody {
                    @for (key, value) in &alert.labels {
                        tr { td { code { (key) } } td { (value) } }
                    }
                }
            }
        }
        h2 { "Annotations" }
        table {
            tbody {
                @for (key, value) in &alert.annotations {
                    tr {
                        td { code { (key) } }
                        td {
                            @if key == "runbook_url" { a href=(value) { (value) } } @else { (value) }
                        }
                    }
                }
            }
        }
        p { "Contexte : " a href="/doc/monitoring#alertes" { "monitoring.md — Alertes" } }
    };
    Some(layout(&alert.alert, nav, None, content))
}

fn coverage_badge(status: &str) -> Markup {
    match status {
        "full" => html! { span class="dot ok" { "● couvert" } },
        "partial" => html! { span class="dot unknown" { "◐ partiel" } },
        _ => html! { span class="dot ko" { "○ non couvert" } },
    }
}

pub fn options_page(options_md: Option<&str>, nav: &Nav) -> String {
    let content = match options_md {
        Some(markdown) => html! {
            h1 { "Options maison" }
            p {
                "Référence générée par " code { "nixosOptionsDoc" } " au build (namespaces "
                code { "traefik" } ", " code { "musique" } ", " code { "gmail-cleanup" } ", " code { "backups" } ", "
                code { "notify" } ", " code { "vpn" } ", " code { "lab" } "). "
            }
            (PreEscaped(lab_core::markdown::render_str(markdown)))
        },
        None => html! {
            h1 { "Options maison" }
            p {
                "La référence des options est générée au build et vit dans le bundle hors ligne "
                "(" code { "lab-doc/options.html" } " dans " code { "lab-doc-bundle.tar.gz" } ") — elle n'est pas "
                "embarquée dans le service live, qui ne peut pas dépendre de sa propre éval d'options."
            }
        },
    };
    layout("Options", nav, None, content)
}

pub fn risk_page(
    items: &[crate::audit::AuditItem],
    freshness: &[crate::audit::DocFreshness],
    statut_filter: &str,
    nav: &Nav,
) -> String {
    let statuses: std::collections::BTreeSet<&str> =
        items.iter().map(|item| item.statut.as_str()).collect();
    let filtered: Vec<&crate::audit::AuditItem> = items
        .iter()
        .filter(|item| statut_filter.is_empty() || item.statut == statut_filter)
        .collect();
    let count = |status: &str| items.iter().filter(|item| item.statut == status).count();
    let content = html! {
        h1 { "Risques & péremption" }
        p {
            "IDs de l'audit suivis à la main (" code { "docs/audit-2026-09.md" } "), croisés avec la fraîcheur "
            "des documents (dernier commit git). « Périmé » = plan déclaré non commencé et non touché depuis > 90 jours."
        }
        div.cards {
            div.card { div.n { (items.len()) } div.l { "éléments d'audit" } }
            div.card { div.n { (count("fait")) } div.l { "faits" } }
            div.card { div.n { (count("en cours")) } div.l { "en cours" } }
            div.card { div.n { (count("à faire")) } div.l { "à faire" } }
            div.card { div.n { (freshness.iter().filter(|doc| doc.stale).count()) } div.l { "docs périmés" } }
        }
        form action="/risques" method="get" {
            "Statut : "
            select name="statut" {
                option value="" selected[statut_filter.is_empty()] { "tous" }
                @for status in &statuses {
                    option value=(status) selected[*status == statut_filter] { (status) }
                }
            }
            " " button type="submit" { "Filtrer" }
        }
        table {
            thead { tr { th { "ID" } th { "Statut" } th { "Résumé" } th { "Référence" } } }
            tbody {
                @for item in &filtered {
                    tr {
                        td { code { (item.id) } }
                        td { (item.statut) }
                        td { (item.resume) }
                        td { code { (item.reference) } }
                    }
                }
            }
        }
        h2 { "Fraîcheur des documents" }
        table {
            thead { tr { th { "Document" } th { "Dernier commit" } th { "Âge" } th { "Statut déclaré" } } }
            tbody {
                @for doc in freshness {
                    tr {
                        td { a href=(format!("/doc/{}", lab_core::markdown::slug_for(&doc.file))) { code { (doc.file) } } }
                        td { (doc.last_commit.as_deref().unwrap_or("—")) }
                        td {
                            @if doc.stale {
                                span class="dot ko" { "● " (doc.days.map_or("?".to_string(), |days| format!("{days} j"))) }
                            } @else {
                                (doc.days.map_or("—".to_string(), |days| format!("{days} j")))
                            }
                        }
                        td { (doc.declared.as_deref().unwrap_or("—")) }
                    }
                }
            }
        }
    };
    layout("Risques", nav, None, content)
}

pub fn diff_page(
    current: Option<&Facts>,
    previous: Option<&Facts>,
    previous_label: Option<&str>,
    nav: &Nav,
) -> String {
    let content = match (current, previous) {
        (Some(current), Some(previous)) => {
            let facts_diff = lab_core::diff::diff(previous, current);
            html! {
                h1 { "Diff de générations" }
                p {
                    "Changements de config entre " code { (previous_label.unwrap_or("la génération précédente")) }
                    " et la génération active (" code { "facts.json" } ") — ce que " code { "nix store diff-closures" }
                    " ne voit pas."
                }
                @if facts_diff.is_empty() {
                    p { "Aucun changement de config entre les deux générations." }
                } @else {
                    ul {
                        @for line in facts_diff.lines() {
                            li { code { (line) } }
                        }
                    }
                }
            }
        }
        _ => html! {
            h1 { "Diff de générations" }
            p { "Indisponible ici : pas de générations NixOS (ou pas de facts.json dans la précédente)." }
        },
    };
    layout("Diff", nav, None, content)
}

pub fn graph_page(facts: Option<&Facts>, nav: &Nav) -> String {
    let content = match facts {
        None => html! { p { "Aucun fichier de faits chargé." } },
        Some(f) => {
            let graph = crate::graph::mermaid(f);
            let mapping = crate::graph::postgres_mapping(f);
            html! {
                h1 { "Graphe d'architecture — " (f.host) }
                p {
                    "Généré depuis " code { "facts.json" } " à chaque requête : services, routes, Authelia, "
                    "netns VPN, bases PostgreSQL et racines restic. Il ne peut pas mentir, contrairement au "
                    "diagramme ASCII de " a href="/doc/monitoring" { "monitoring.md" } "."
                }
                div.graph-scroll {
                    pre class="mermaid" { (graph) }
                }
                @if !mapping.is_empty() {
                    h2 { "Bases PostgreSQL" }
                    table {
                        thead { tr { th { "Base" } th { "Service" } } }
                        tbody {
                            @for (db, service) in &mapping {
                                tr {
                                    td { code { (db) } }
                                    td {
                                        @if let Some(service) = service { code { (service) } } @else { "—" }
                                    }
                                }
                            }
                        }
                    }
                }
                script src="/assets/mermaid.min.js" {}
                script {
                    "mermaid.initialize({ startOnLoad: true, theme: 'dark', themeVariables: { fontSize: '16px' }, flowchart: { useMaxWidth: false } });"
                }
            }
        }
    };
    layout("Graphe", nav, None, content)
}

pub fn backups_page(facts: Option<&Facts>, nav: &Nav) -> String {
    let content = match facts.and_then(|f| f.backup_coverage.as_ref().map(|coverage| (f, coverage)))
    {
        None => html! { p { "Aucune donnée de couverture (faits absents ou hôte sans restic)." } },
        Some((f, coverage)) => {
            let full = coverage
                .state_dirs
                .iter()
                .filter(|entry| entry.status == "full")
                .count();
            let partial = coverage
                .state_dirs
                .iter()
                .filter(|entry| entry.status == "partial")
                .count();
            let none = coverage
                .state_dirs
                .iter()
                .filter(|entry| entry.status == "none")
                .count();
            let gaps = coverage
                .mounts
                .iter()
                .filter(|mount| mount.status == "none")
                .count();
            html! {
                h1 { "Couverture de sauvegarde — " (f.host) }
                p {
                    "Croisement des mounts et des " code { "StateDirectory" } " des unités avec les " code { "paths" }
                    " restic (" code { "backups.sources" } "). " code { "/var/lib/<x>" } " et " code { "/var/lib/private/<x>" }
                    " sont équivalents (DynamicUser). PostgreSQL n'apparaît pas ici : il est couvert par pgBackRest (PITR) + dump logique."
                }
                div.cards {
                    div.card { div.n { (full) } div.l { "état couvert" } }
                    div.card { div.n { (partial) } div.l { "état partiel" } }
                    div.card { div.n { (none) } div.l { "état non couvert" } }
                    div.card { div.n { (gaps) } div.l { "mount non couvert" } }
                }
                h2 { "Répertoires d'état (StateDirectory)" }
                table {
                    thead { tr { th { "Chemin" } th { "Unités" } th { "Couverture" } } }
                    tbody {
                        @for entry in &coverage.state_dirs {
                            tr {
                                td { code { (entry.path) } }
                                td {
                                    @for unit in &entry.units { code { (unit) } " " }
                                }
                                td { (coverage_badge(&entry.status)) }
                            }
                        }
                    }
                }
                h2 { "Mounts" }
                table {
                    thead { tr { th { "Point de montage" } th { "Couverture" } } }
                    tbody {
                        @for mount in &coverage.mounts {
                            tr { td { code { (mount.mount_point) } } td { (coverage_badge(&mount.status)) } }
                        }
                    }
                }
                h2 { "Sources restic" }
                table {
                    thead { tr { th { "Source" } th { "Chemins" } } }
                    tbody {
                        @for (name, paths) in &coverage.sources {
                            tr {
                                td { code { (name) } }
                                td {
                                    @for path in paths { code { (path) } " " }
                                }
                            }
                        }
                    }
                }
            }
        }
    };
    layout("Couverture backup", nav, None, content)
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

fn search_results_markup(hits: &[Hit], fact_hits: &[FactHit], query: &str) -> Markup {
    let total = hits.len() + fact_hits.len();
    html! {
        @if query.trim().is_empty() {
            p style="color:var(--muted)" {
                "Taper une requête (ex. “vpn”, “restic”, “8090”) — la recherche couvre la prose "
                "et les faits (port → service → hôte → unité → ancre de doc)."
            }
        } @else if total == 0 {
            p { "Aucun résultat pour " strong { (query) } "." }
        } @else {
            p style="color:var(--muted)" { (total) " résultat(s) pour " strong { (query) } }
            @if !fact_hits.is_empty() {
                h2 { "Faits" }
                @for hit in fact_hits {
                    div.search-hit {
                        span class="dot unknown" { (hit.kind) } " "
                        a href=(hit.href) { strong { (hit.title) } }
                        @if !hit.detail.is_empty() { " — " (hit.detail) }
                    }
                }
            }
            @if !hits.is_empty() {
                h2 { "Documentation" }
                @for hit in hits {
                    div.search-hit {
                        a href=(format!("/doc/{}", hit.slug)) { strong { (hit.title) } }
                        div.snippet { (hit.snippet) }
                    }
                }
            }
        }
    }
}

pub fn search_fragment(hits: &[Hit], fact_hits: &[FactHit], query: &str) -> Markup {
    search_results_markup(hits, fact_hits, query)
}

pub fn search_page(hits: &[Hit], fact_hits: &[FactHit], query: &str, nav: &Nav) -> String {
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
            (search_results_markup(hits, fact_hits, query))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn facts_with_actions() -> Facts {
        Facts::from_json(
            r#"{
              "schema": 1,
              "host": "hyper",
              "actions": {
                "musique-prepare": {"unit": "musique-prepare.service", "confirm": false, "description": "Prépare."},
                "gmail-cleanup": {"unit": "gmail-cleanup.service", "confirm": true, "description": "Nettoie."}
              }
            }"#,
        )
        .expect("facts de test")
    }

    #[test]
    fn action_result_escapes_messages() {
        let out = action_result("ko", "<script>alert(1)</script>");
        assert!(out.contains("&lt;script&gt;"));
        assert!(!out.contains("<script>"));
    }

    #[test]
    fn actions_page_confirms_sensitive_actions_and_is_read_only_offline() {
        let facts = facts_with_actions();
        let page = actions_page(Some(&facts), &BTreeMap::new(), Some("tok"), &Nav::default());
        assert!(page.contains("hx-post=\"/actions/musique-prepare\""));
        assert!(page.contains("hx-post=\"/actions/gmail-cleanup\""));
        assert!(page.contains("X-CSRF-Token"));
        // Une seule des deux actions est confirmée.
        assert_eq!(page.matches("hx-confirm").count(), 1);
        assert_eq!(page.matches("hx-vals").count(), 1);
        // Bundle statique : l'allowlist est visible, aucun bouton.
        let offline = actions_page(Some(&facts), &BTreeMap::new(), None, &Nav::default());
        assert!(!offline.contains("hx-post"));
        assert!(offline.contains("musique-prepare.service"));
    }
}
