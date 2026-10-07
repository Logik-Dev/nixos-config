//! Templates maud : chaque balise est vérifiée à la compilation (une balise
//! non fermée casse le build), et les interpolations sont échappées.
//!
//! Le CSS et le JS vivent dans `src/assets/` (fichiers réels, embarqués par
//! `include_str!`) : le serveur les sert en mémoire, `render` les écrit dans le
//! bundle hors ligne. Les polices vendorées sont dans `LAB_DOC_ASSETS` et
//! référencées en URL relative depuis le CSS (compatible `file://`).

use lab_core::facts::{Facts, Service};
use lab_core::markdown::{self, Nav, TocEntry};
use lab_core::search::{FactHit, Hit};
use maud::{DOCTYPE, Markup, PreEscaped, html};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::status::{ServiceStatus, UnitState};

const STYLE: &str = include_str!("assets/style.css");
const APP_JS: &str = include_str!("assets/app.js");

/// Favicon inline (data URI) : identique sur le serveur et dans le bundle,
/// aucun asset à copier, `staticize` ne touche pas les data URIs.
const FAVICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'%3E%3Crect width='32' height='32' rx='7' fill='%237c9cff'/%3E%3Cpath d='M9 9h3.4v5.2h7.2V9H23v14h-3.4v-5.6h-7.2V23H9z' fill='%230b0e14'/%3E%3C/svg%3E";

/// Posé avant le CSS : évite le flash de thème (localStorage → système).
const THEME_INIT: &str = "(function(){try{var t=localStorage.getItem('lab-doc-theme');if(t!=='light'&&t!=='dark'){t=window.matchMedia('(prefers-color-scheme: light)').matches?'light':'dark';}document.documentElement.dataset.theme=t;}catch(e){document.documentElement.dataset.theme='dark';}})();";

pub fn style_css() -> &'static str {
    STYLE
}

pub fn app_js() -> &'static str {
    APP_JS
}

/// Icônes Lucide (MIT) inline : aucun asset, aucune requête, colorées par
/// `currentColor`.
fn icon(name: &str) -> Markup {
    let paths = match name {
        "menu" => r#"<path d="M4 6h16"/><path d="M4 12h16"/><path d="M4 18h16"/>"#,
        "search" => r#"<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>"#,
        "command" => {
            r#"<path d="M15 6v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3V6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3"/>"#
        }
        "sun" => {
            r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/>"#
        }
        "moon" => r#"<path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/>"#,
        "home" => {
            r#"<path d="m3 9 9-7 9 7v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><path d="M9 22V12h6v10"/>"#
        }
        "server" => {
            r#"<rect width="20" height="8" x="2" y="2" rx="2"/><rect width="20" height="8" x="2" y="14" rx="2"/><path d="M6 6h.01"/><path d="M6 18h.01"/>"#
        }
        "key" => {
            r#"<circle cx="7.5" cy="15.5" r="5.5"/><path d="m21 2-9.6 9.6"/><path d="m15.5 7.5 3 3L22 7l-3-3"/>"#
        }
        "bell" => {
            r#"<path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/>"#
        }
        "hard-drive" => {
            r#"<path d="M22 12H2"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/><path d="M6 16h.01"/><path d="M10 16h.01"/>"#
        }
        "share" => {
            r#"<circle cx="18" cy="5" r="3"/><circle cx="6" cy="12" r="3"/><circle cx="18" cy="19" r="3"/><path d="m8.59 13.51 6.83 3.98"/><path d="m15.41 6.51-6.82 3.98"/>"#
        }
        "git-branch" => {
            r#"<path d="M6 3v12"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/>"#
        }
        "alert-triangle" => {
            r#"<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z"/><path d="M12 9v4"/><path d="M12 17h.01"/>"#
        }
        "sliders" => {
            r#"<path d="M4 21v-7"/><path d="M4 10V3"/><path d="M12 21v-9"/><path d="M12 8V3"/><path d="M20 21v-5"/><path d="M20 12V3"/><path d="M2 14h4"/><path d="M10 8h4"/><path d="M18 16h4"/>"#
        }
        "play" => r#"<path d="M6 3v18l15-9z"/>"#,
        "activity" => r#"<path d="M22 12h-4l-3 9L9 3l-3 9H2"/>"#,
        "arrow-up" => r#"<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>"#,
        _ => r#"<circle cx="12" cy="12" r="9"/>"#,
    };
    PreEscaped(format!(
        r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{paths}</svg>"#
    ))
}

/// Pages dérivées des faits : la sidebar, le hub de l'accueil et la palette
/// partagent cette liste unique.
struct LabPage {
    href: &'static str,
    label: &'static str,
    icon: &'static str,
    desc: &'static str,
}

const LAB_PAGES: &[LabPage] = &[
    LabPage {
        href: "/services",
        label: "Services",
        icon: "server",
        desc: "Routes Traefik, unités systemd et sondes",
    },
    LabPage {
        href: "/secrets",
        label: "Secrets",
        icon: "key",
        desc: "Inventaire agenix, consommateurs et rekey",
    },
    LabPage {
        href: "/alerts",
        label: "Alertes",
        icon: "bell",
        desc: "Règles Prometheus et runbooks",
    },
    LabPage {
        href: "/backups",
        label: "Backups",
        icon: "hard-drive",
        desc: "Couverture restic des états et mounts",
    },
    LabPage {
        href: "/graph",
        label: "Graphe",
        icon: "share",
        desc: "Architecture dérivée des faits",
    },
    LabPage {
        href: "/diff",
        label: "Diff",
        icon: "git-branch",
        desc: "Changements entre générations",
    },
    LabPage {
        href: "/risques",
        label: "Risques",
        icon: "alert-triangle",
        desc: "Audit et péremption des documents",
    },
    LabPage {
        href: "/options",
        label: "Options",
        icon: "sliders",
        desc: "Référence des options maison",
    },
    LabPage {
        href: "/actions",
        label: "Actions",
        icon: "play",
        desc: "Allowlist d'unités déclenchables",
    },
    LabPage {
        href: "/hosts",
        label: "Hôte",
        icon: "activity",
        desc: "Timers, mounts et firewall",
    },
];

/// Métadonnées d'une page pour `layout` : fil d'Ariane, état actif de la
/// sidebar, sommaire « sur cette page » et navigation précédent/suivant.
pub struct Page<'a> {
    title: &'a str,
    active: Option<&'a str>,
    crumbs: Vec<(&'a str, Option<&'a str>)>,
    toc: Vec<TocEntry>,
    prev: Option<(&'a str, &'a str)>,
    next: Option<(&'a str, &'a str)>,
}

impl<'a> Page<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            active: None,
            crumbs: Vec::new(),
            toc: Vec::new(),
            prev: None,
            next: None,
        }
    }

    pub fn active(mut self, active: &'a str) -> Self {
        self.active = Some(active);
        self
    }

    pub fn crumb(mut self, label: &'a str, href: Option<&'a str>) -> Self {
        self.crumbs.push((label, href));
        self
    }

    pub fn toc(mut self, toc: Vec<TocEntry>) -> Self {
        self.toc = toc;
        self
    }

    pub fn prev_next(
        mut self,
        prev: Option<(&'a str, &'a str)>,
        next: Option<(&'a str, &'a str)>,
    ) -> Self {
        self.prev = prev;
        self.next = next;
        self
    }
}

pub fn layout(page: Page<'_>, nav: &Nav, content: Markup) -> String {
    let has_toc = !page.toc.is_empty();
    html! {
        (DOCTYPE)
        html lang="fr" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (page.title) " — Homelab" }
                meta name="theme-color" content="#0b0e14";
                link rel="icon" href=(FAVICON);
                link rel="stylesheet" href="/assets/style.css";
                script { (PreEscaped(THEME_INIT)) }
                script src="/assets/htmx.min.js" defer {}
                script src="/assets/app.js" defer {}
            }
            body {
                a.skip-link href="#main" { "Aller au contenu" }
                input #nav-toggle.nav-toggle-input type="checkbox" aria-label="Ouvrir la navigation";
                header.topbar {
                    label.nav-toggle-btn for="nav-toggle" title="Navigation" { (icon("menu")) }
                    a.brand href="/" {
                        span.brand-mark { (icon("home")) }
                        span.brand-text { "Homelab " em { "logikdev" } }
                    }
                    form.search-form action="/search" method="get" role="search" {
                        span.search-icon { (icon("search")) }
                        input.search-input type="search" name="q" placeholder="Rechercher dans la doc…" aria-label="Rechercher dans la documentation";
                        kbd.kbd { "/" }
                    }
                    div.topbar-actions {
                        button.icon-btn.palette-open type="button" aria-haspopup="dialog" aria-controls="palette" aria-label="Ouvrir la palette de commandes" title="Palette de commandes (Ctrl+K)" {
                            (icon("command"))
                        }
                        button #theme-toggle.icon-btn type="button" aria-pressed="false" aria-label="Basculer le thème clair / sombre" title="Thème clair / sombre" {
                            span.icon-sun { (icon("sun")) }
                            span.icon-moon { (icon("moon")) }
                        }
                    }
                }
                div class=(if has_toc { "layout" } else { "layout no-toc" }) {
                    nav.sidebar aria-label="Navigation" {
                        div.side-filter {
                            input #side-filter type="search" placeholder="Filtrer la navigation…" aria-label="Filtrer la navigation" autocomplete="off";
                        }
                        div.side-group {
                            div.side-heading { "Le lab" }
                            ul.side-list {
                                @for lab in LAB_PAGES {
                                    li {
                                        a.side-link href=(lab.href)
                                          aria-current=[(page.active == Some(lab.href)).then_some("page")] {
                                            span.side-icon { (icon(lab.icon)) }
                                            span { (lab.label) }
                                        }
                                    }
                                }
                            }
                        }
                        div.side-group {
                            @for section in &nav.sections {
                                @if let Some(section_title) = &section.title {
                                    details.side-section open data-key=(section_title) {
                                        summary.side-section-title { (section_title) }
                                        ul.side-list {
                                            @for item in &section.items {
                                                li {
                                                    a.side-link href=(format!("/doc/{}", item.slug))
                                                      aria-current=[(page.active == Some(item.slug.as_str())).then_some("page")] {
                                                        span { (item.title) }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                } @else {
                                    ul.side-list {
                                        @for item in &section.items {
                                            li {
                                                a.side-link href=(format!("/doc/{}", item.slug))
                                                  aria-current=[(page.active == Some(item.slug.as_str())).then_some("page")] {
                                                    span { (item.title) }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        div.side-empty { "Aucune entrée ne correspond." }
                    }
                    main #main.content {
                        @if !page.crumbs.is_empty() {
                            nav.crumbs aria-label="Fil d'Ariane" {
                                a href="/" { "Accueil" }
                                @for (index, (label, href)) in page.crumbs.iter().enumerate() {
                                    span.crumb-sep { "/" }
                                    @if let Some(href) = href {
                                        a href=(href) { (label) }
                                    } @else if index + 1 == page.crumbs.len() {
                                        span aria-current="page" { (label) }
                                    } @else {
                                        span { (label) }
                                    }
                                }
                            }
                        }
                        (content)
                        @if page.prev.is_some() || page.next.is_some() {
                            nav.prev-next aria-label="Navigation dans la documentation" {
                                @if let Some((title, slug)) = page.prev {
                                    a.pn-link.prev href=(format!("/doc/{slug}")) {
                                        span.pn-label { "← Précédent" }
                                        span.pn-title { (title) }
                                    }
                                }
                                @if let Some((title, slug)) = page.next {
                                    a.pn-link.next href=(format!("/doc/{slug}")) {
                                        span.pn-label { "Suivant →" }
                                        span.pn-title { (title) }
                                    }
                                }
                            }
                        }
                        footer.footer {
                            span { "lab-doc — documentation dérivée du flake" }
                            span { "faits générés par " code { "lab-facts" } }
                        }
                    }
                    @if has_toc {
                        aside.toc aria-label="Sur cette page" {
                            div.toc-title { "Sur cette page" }
                            ul.toc-list {
                                @for entry in &page.toc {
                                    li class=[(entry.level == 3).then_some("toc-h3")] {
                                        a.toc-link href=(format!("#{}", entry.id)) { (entry.title) }
                                    }
                                }
                            }
                        }
                    }
                }
                label.nav-overlay for="nav-toggle" aria-hidden="true" {}
                dialog #palette.palette aria-label="Palette de commandes" {
                    div.palette-head {
                        span.palette-icon { (icon("search")) }
                        input #palette-input.palette-input type="text" placeholder="Aller à une page…" autocomplete="off" spellcheck="false" aria-label="Rechercher une page";
                        kbd.kbd { "Esc" }
                    }
                    ul #palette-list.palette-list role="listbox" aria-label="Résultats" {}
                    div.palette-foot {
                        span { kbd.kbd { "↑↓" } " naviguer" }
                        span { kbd.kbd { "↵" } " ouvrir" }
                        span { kbd.kbd { "Ctrl K" } " fermer" }
                    }
                }
                dialog #confirm-dialog.confirm-dialog aria-labelledby="confirm-title" {
                    h2 #confirm-title.confirm-title { "Confirmer l'action" }
                    p #confirm-message.confirm-message {}
                    div.confirm-actions {
                        button #confirm-cancel.btn type="button" { "Annuler" }
                        button #confirm-ok.btn.btn-primary type="button" { "Confirmer" }
                    }
                }
                button #to-top.to-top type="button" aria-label="Revenir en haut" { (icon("arrow-up")) }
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
        div.stats {
            @if let Some(f) = facts {
                div.stat { div.stat-value { (f.services.len()) } div.stat-label { "services Traefik" } }
                div.stat { div.stat-value { (f.timers.len()) } div.stat-label { "timers systemd" } }
                div.stat { div.stat-value { (f.secrets.len()) } div.stat-label { "secrets agenix" } }
                div.stat { div.stat-value { (f.mounts.len()) } div.stat-label { "systèmes de fichiers" } }
                div.stat { div.stat-value { (f.alerts.len()) } div.stat-label { "règles d'alerte" } }
            }
        }
    }
}

fn hub_cards() -> Markup {
    html! {
        div.hub {
            @for lab in LAB_PAGES {
                a.hub-card href=(lab.href) {
                    span.hub-icon { (icon(lab.icon)) }
                    span.hub-title { (lab.label) }
                    span.hub-desc { (lab.desc) }
                }
            }
        }
    }
}

pub fn index(docs: &Path, nav: &Nav, facts: Option<&Facts>) -> String {
    let body = markdown::render(docs, "index.md")
        .unwrap_or_else(|| "<p>Aucun <code>index.md</code> trouvé.</p>".to_string());
    let heading = facts.map_or("Accueil".to_string(), |f| format!("Accueil — {}", f.host));
    let content = html! {
        @if facts.is_some() {
            (stats_cards(facts))
            (hub_cards())
        }
        (PreEscaped(body))
    };
    layout(Page::new(&heading).active("/"), nav, content)
}

/// Voisins d'une page dans l'ordre de `SUMMARY.md` (précédent / suivant).
fn doc_neighbors<'a>(
    nav: &'a Nav,
    rel: &str,
) -> (Option<(&'a str, &'a str)>, Option<(&'a str, &'a str)>) {
    let slug = markdown::slug_for(rel);
    let items: Vec<&markdown::NavItem> = nav.items().collect();
    match items.iter().position(|item| item.slug == slug) {
        Some(index) => (
            index
                .checked_sub(1)
                .map(|prev| (items[prev].title.as_str(), items[prev].slug.as_str())),
            items
                .get(index + 1)
                .map(|next| (next.title.as_str(), next.slug.as_str())),
        ),
        None => (None, None),
    }
}

pub fn doc_page(docs: &Path, nav: &Nav, rel: &str, facts: Option<&Facts>) -> String {
    let text = std::fs::read_to_string(docs.join(rel)).unwrap_or_default();
    let title = markdown::page_title(&text, rel);
    let (body, toc) = markdown::render_with_toc(docs, rel)
        .unwrap_or_else(|| ("<p>Page introuvable.</p>".to_string(), Vec::new()));
    let (prev, next) = doc_neighbors(nav, rel);
    let slug = markdown::slug_for(rel);
    let section = nav
        .sections
        .iter()
        .find(|section| section.items.iter().any(|item| item.slug == slug))
        .and_then(|section| section.title.as_deref());
    let mut page = Page::new(&title).active(rel).toc(toc).prev_next(prev, next);
    if let Some(section) = section {
        page = page.crumb(section, None);
    }
    page = page.crumb(&title, None);
    let content = html! {
        (PreEscaped(body))
        @if let Some(f) = facts {
            p.page-sub {
                "Faits de " (f.host)
                @if let Some(v) = f.os_version() { " (" (v) ")" }
                " — " a href="/services" { "services" } " · " a href="/secrets" { "secrets" } " · " a href="/alerts" { "alertes" }
            }
        }
    };
    layout(page, nav, content)
}

pub fn services_page(
    facts: Option<&Facts>,
    statuses: &BTreeMap<String, ServiceStatus>,
    live: bool,
    nav: &Nav,
) -> String {
    let content = match facts {
        None => html! {
            div.empty-state { "Aucun fichier de faits chargé (lancer avec " code { "--facts" } ")." }
        },
        Some(_) => html! {
            h1.page-title { "Services exposés" }
            p.page-sub {
                "Dérivé de " code { "traefik.services" } " via facts.json ; les liens pointent vers la doc déclarée par chaque service. "
                "Colonnes d'état : unité systemd et sonde blackbox " code { "probe_success{service=…}" } "."
            }
            (services_fragment(facts, statuses, live))
        },
    };
    layout(
        Page::new("Services")
            .active("/services")
            .crumb("Le lab", None)
            .crumb("Services", None),
        nav,
        content,
    )
}

/// Fragment rafraîchi par htmx (`hx-trigger="every 10s"`) : le `<div>` porte
/// l'id et les attributs, pour que `outerHTML` remplace tout le bloc. `live`
/// est faux dans le bundle hors ligne (pas de polling en `file://`).
pub fn services_fragment(
    facts: Option<&Facts>,
    statuses: &BTreeMap<String, ServiceStatus>,
    live: bool,
) -> Markup {
    html! {
        div #services-status
            hx-get=[live.then_some("/fragments/services")]
            hx-trigger=[live.then_some("every 10s")]
            hx-swap="outerHTML" {
            @match facts {
                None => p { "Aucun fait chargé." },
                Some(f) => (services_table(f, statuses)),
            }
        }
    }
}

/// Horodatage du dernier rafraîchissement : le JS le rend relatif
/// (« il y a 3 s »), sans dépendance.
fn live_meta(label: &str) -> Markup {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    html! {
        div.live-meta {
            span.dot.ok title="rafraîchi automatiquement" { "live" }
            span { (label) " — maj " time data-ts=(timestamp) { "à l'instant" } }
        }
    }
}

fn state_dot(state: Option<bool>) -> Markup {
    let (class, label) = match state {
        Some(true) => ("ok", "actif"),
        Some(false) => ("ko", "inactif"),
        None => ("unknown", "inconnu"),
    };
    html! { span class=(format!("dot {class}")) role="img" aria-label=(label) title=(label) {} }
}

fn services_table(facts: &Facts, statuses: &BTreeMap<String, ServiceStatus>) -> Markup {
    html! {
        (live_meta("état système + sonde"))
        div.table-wrap {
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
                            td.num { (service.port.map_or("—".to_string(), |p| p.to_string())) }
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
}

/// État brut d'une unité pour `/actions` : contrairement aux pastilles de
/// `/services`, on affiche `ActiveState`/`SubState` tels quels — une unité
/// oneshot est `activating` pendant son exécution.
fn unit_state_badge(state: &UnitState) -> Markup {
    if state.active_state.is_empty() {
        return html! { span class="dot unknown" { "inconnu" } };
    }
    let class = match state.active_state.as_str() {
        "active" => "ok",
        "failed" => "ko",
        _ => "unknown",
    };
    html! { span class=(format!("dot {class}")) { (state.active_state) " (" (state.sub_state) ")" } }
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
        None => html! { div.empty-state { "Aucun fichier de faits chargé." } },
        Some(f) => html! {
            h1.page-title { "Actions" }
            p.page-sub {
                "Allowlist " code { "lab.actions" } " : chaque action correspond exactement à une unité systemd, "
                "déclarée en Nix et vérifiée par " code { "nix flake check" } ". Le démarrage est journalisé "
                "(journald + ntfy), limité à un déclenchement par minute, et les unités sensibles demandent une "
                "confirmation. L'ensemble de ces unités est exactement le pouvoir de l'interface : ni paramètre, "
                "ni endpoint générique."
            }
            @if f.actions.is_empty() {
                div.empty-state { "Aucune action déclarée sur cet hôte." }
            } @else {
                div hx-headers=[csrf_token.map(|token| format!("{{\"X-CSRF-Token\":\"{token}\"}}"))] {
                    (actions_table(f, states, csrf_token.is_some()))
                }
            }
        },
    };
    layout(
        Page::new("Actions")
            .active("/actions")
            .crumb("Le lab", None)
            .crumb("Actions", None),
        nav,
        content,
    )
}

/// `live` = page servie par le serveur (jeton CSRF présent) : le bundle
/// statique affiche l'allowlist mais aucun bouton — l'exécution n'existe que
/// sur l'hôte.
fn actions_table(f: &Facts, states: &BTreeMap<String, UnitState>, live: bool) -> Markup {
    html! {
        div.table-wrap {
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
                            td {
                                @if action.confirm {
                                    span.badge.warn { "requise" }
                                } @else {
                                    span.badge { "directe" }
                                }
                            }
                            td { (action.description) }
                            td {
                                @if live {
                                    button.btn hx-post=(format!("/actions/{name}"))
                                           hx-target=(format!("#result-{name}"))
                                           hx-swap="innerHTML"
                                           hx-confirm=[action.confirm.then(|| format!("Démarrer {} ?", action.unit))]
                                           hx-vals=[action.confirm.then(|| "{\"confirm\":\"oui\"}".to_string())] {
                                        "Démarrer"
                                    }
                                    span #(format!("result-{name}")) aria-live="polite" {}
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
}

pub fn secrets_page(
    facts: Option<&Facts>,
    infos: &BTreeMap<String, crate::secrets::SecretInfo>,
    nav: &Nav,
) -> String {
    let content = match facts {
        None => html! { div.empty-state { "Aucun fichier de faits chargé." } },
        Some(f) => html! {
            h1.page-title { "Secrets agenix" }
            p.page-sub { "Inventaire sans les valeurs : chemin, propriétaire, mode, source chiffrée, unités consommatrices et date du dernier rekey." }
            div.warn {
                strong { "⚠ SEC-15 " }
                "La clé maîtresse de secours " code { "keys.txt" }
                " n'a pas de copie offsite (" a href="/doc/audit-2026-09" { "audit 2026-09" } ") : si m4 et le YubiKey disparaissent, les secrets sont perdus."
            }
            div.table-wrap {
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
            }
        },
    };
    layout(
        Page::new("Secrets")
            .active("/secrets")
            .crumb("Le lab", None)
            .crumb("Secrets", None),
        nav,
        content,
    )
}

fn severity_badge(severity: &str) -> Markup {
    let class = match severity {
        "critical" => "ko",
        "warning" => "warn",
        "info" => "info",
        _ => "",
    };
    html! { span class=(format!("badge {class}")) { (severity) } }
}

pub fn alerts_page(facts: Option<&Facts>, nav: &Nav) -> String {
    let content = match facts {
        None => html! { div.empty-state { "Aucun fichier de faits chargé." } },
        Some(f) => html! {
            h1.page-title { "Alertes Prometheus" }
            p.page-sub {
                "Une page par règle, extraite de " code { "config.services.prometheus.rules" }
                " ; le clic des notifications ntfy pointe ici (" code { "runbook_url" } ")."
            }
            div.table-wrap {
                table {
                    thead { tr { th { "Alerte" } th { "Sévérité" } th { "Résumé" } } }
                    tbody {
                        @for alert in &f.alerts {
                            tr {
                                td { a href=(format!("/alerts/{}", alert.alert)) { code { (alert.alert) } } }
                                td { (severity_badge(alert.labels.get("severity").map(String::as_str).unwrap_or("—"))) }
                                td { (alert.annotations.get("summary").map(String::as_str).unwrap_or("—")) }
                            }
                        }
                    }
                }
            }
        },
    };
    layout(
        Page::new("Alertes")
            .active("/alerts")
            .crumb("Le lab", None)
            .crumb("Alertes", None),
        nav,
        content,
    )
}

pub fn alert_page(facts: Option<&Facts>, nav: &Nav, name: &str) -> Option<String> {
    let f = facts?;
    let alert = f.alerts.iter().find(|alert| alert.alert == name)?;
    let content = html! {
        h1.page-title { code { (alert.alert) } }
        p.page-sub {
            "Sévérité : " (severity_badge(alert.labels.get("severity").map(String::as_str).unwrap_or("—")))
            @if let Some(duration) = &alert.for_seconds { " · pendant " code { (duration) } }
        }
        h2 { "Expression" }
        pre { code { (alert.expr) } }
        @if !alert.labels.is_empty() {
            h2 { "Labels" }
            div.table-wrap {
                table {
                    tbody {
                        @for (key, value) in &alert.labels {
                            tr { td { code { (key) } } td { (value) } }
                        }
                    }
                }
            }
        }
        h2 { "Annotations" }
        div.table-wrap {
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
        }
        p { "Contexte : " a href="/doc/monitoring#alertes" { "monitoring.md — Alertes" } }
    };
    Some(layout(
        Page::new(&alert.alert)
            .active("/alerts")
            .crumb("Le lab", None)
            .crumb("Alertes", Some("/alerts"))
            .crumb(&alert.alert, None),
        nav,
        content,
    ))
}

fn coverage_badge(status: &str) -> Markup {
    match status {
        "full" => html! { span.dot.ok { "couvert" } },
        "partial" => html! { span.dot.unknown { "partiel" } },
        _ => html! { span.dot.ko { "non couvert" } },
    }
}

pub fn options_page(options_md: Option<&str>, nav: &Nav) -> String {
    let content = match options_md {
        Some(markdown) => html! {
            h1.page-title { "Options maison" }
            p.page-sub {
                "Référence générée par " code { "nixosOptionsDoc" } " au build (namespaces "
                code { "traefik" } ", " code { "musique" } ", " code { "gmail-cleanup" } ", " code { "backups" } ", "
                code { "notify" } ", " code { "vpn" } ", " code { "lab" } "). "
            }
            (PreEscaped(lab_core::markdown::render_str(markdown)))
        },
        None => html! {
            h1.page-title { "Options maison" }
            div.empty-state {
                "La référence des options est générée au build et vit dans le bundle hors ligne "
                "(" code { "lab-doc/options.html" } " dans " code { "lab-doc-bundle.tar.gz" } ") — elle n'est pas "
                "embarquée dans le service live, qui ne peut pas dépendre de sa propre éval d'options."
            }
        },
    };
    layout(
        Page::new("Options")
            .active("/options")
            .crumb("Le lab", None)
            .crumb("Options", None),
        nav,
        content,
    )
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
        h1.page-title { "Risques & péremption" }
        p.page-sub {
            "IDs de l'audit suivis à la main (" code { "docs/audit-2026-09.md" } "), croisés avec la fraîcheur "
            "des documents (dernier commit git). « Périmé » = plan déclaré non commencé et non touché depuis > 90 jours."
        }
        div.stats {
            div.stat { div.stat-value { (items.len()) } div.stat-label { "éléments d'audit" } }
            div.stat { div.stat-value { (count("fait")) } div.stat-label { "faits" } }
            div.stat { div.stat-value { (count("en cours")) } div.stat-label { "en cours" } }
            div.stat { div.stat-value { (count("à faire")) } div.stat-label { "à faire" } }
            div.stat { div.stat-value { (freshness.iter().filter(|doc| doc.stale).count()) } div.stat-label { "docs périmés" } }
        }
        form.filter-bar action="/risques" method="get" {
            "Statut :"
            select name="statut" aria-label="Filtrer par statut" {
                option value="" selected[statut_filter.is_empty()] { "tous" }
                @for status in &statuses {
                    option value=(status) selected[*status == statut_filter] { (status) }
                }
            }
            button.btn type="submit" { "Filtrer" }
        }
        div.table-wrap {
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
        }
        h2 { "Fraîcheur des documents" }
        div.table-wrap {
            table {
                thead { tr { th { "Document" } th { "Dernier commit" } th { "Âge" } th { "Statut déclaré" } } }
                tbody {
                    @for doc in freshness {
                        tr {
                            td { a href=(format!("/doc/{}", lab_core::markdown::slug_for(&doc.file))) { code { (doc.file) } } }
                            td { (doc.last_commit.as_deref().unwrap_or("—")) }
                            td {
                                @if doc.stale {
                                    span.dot.ko { (doc.days.map_or("?".to_string(), |days| format!("{days} j"))) }
                                } @else {
                                    (doc.days.map_or("—".to_string(), |days| format!("{days} j")))
                                }
                            }
                            td { (doc.declared.as_deref().unwrap_or("—")) }
                        }
                    }
                }
            }
        }
    };
    layout(
        Page::new("Risques")
            .active("/risques")
            .crumb("Le lab", None)
            .crumb("Risques", None),
        nav,
        content,
    )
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
                h1.page-title { "Diff de générations" }
                p.page-sub {
                    "Changements de config entre " code { (previous_label.unwrap_or("la génération précédente")) }
                    " et la génération active (" code { "facts.json" } ") — ce que " code { "nix store diff-closures" }
                    " ne voit pas."
                }
                @if facts_diff.is_empty() {
                    div.empty-state { "Aucun changement de config entre les deux générations." }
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
            h1.page-title { "Diff de générations" }
            div.empty-state {
                "Indisponible ici : pas de générations NixOS (ou pas de facts.json dans la précédente)."
            }
        },
    };
    layout(
        Page::new("Diff")
            .active("/diff")
            .crumb("Le lab", None)
            .crumb("Diff", None),
        nav,
        content,
    )
}

pub fn graph_page(facts: Option<&Facts>, nav: &Nav) -> String {
    let content = match facts {
        None => html! { div.empty-state { "Aucun fichier de faits chargé." } },
        Some(f) => {
            let graph = crate::graph::mermaid(f);
            let mapping = crate::graph::postgres_mapping(f);
            html! {
                h1.page-title { "Graphe d'architecture" }
                p.page-sub {
                    "Généré depuis " code { "facts.json" } " à chaque requête : services, routes, Authelia, "
                    "netns VPN, bases PostgreSQL et racines restic. Il ne peut pas mentir, contrairement au "
                    "diagramme ASCII de " a href="/doc/monitoring" { "monitoring.md" } "."
                }
                div.graph-scroll {
                    pre class="mermaid" { (graph) }
                }
                @if !mapping.is_empty() {
                    h2 { "Bases PostgreSQL" }
                    div.table-wrap {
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
                }
                script src="/assets/mermaid.min.js" {}
                script {
                    "mermaid.initialize({ startOnLoad: true, theme: 'dark', themeVariables: { fontSize: '16px' }, flowchart: { useMaxWidth: false } });"
                }
            }
        }
    };
    layout(
        Page::new("Graphe")
            .active("/graph")
            .crumb("Le lab", None)
            .crumb("Graphe", None),
        nav,
        content,
    )
}

pub fn backups_page(facts: Option<&Facts>, nav: &Nav) -> String {
    let content = match facts.and_then(|f| f.backup_coverage.as_ref().map(|coverage| (f, coverage)))
    {
        None => {
            html! { div.empty-state { "Aucune donnée de couverture (faits absents ou hôte sans restic)." } }
        }
        Some((_, coverage)) => {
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
                h1.page-title { "Couverture de sauvegarde" }
                p.page-sub {
                    "Croisement des mounts et des " code { "StateDirectory" } " des unités avec les " code { "paths" }
                    " restic (" code { "backups.sources" } "). " code { "/var/lib/<x>" } " et " code { "/var/lib/private/<x>" }
                    " sont équivalents (DynamicUser). PostgreSQL n'apparaît pas ici : il est couvert par pgBackRest (PITR) + dump logique."
                }
                div.stats {
                    div.stat { div.stat-value { (full) } div.stat-label { "état couvert" } }
                    div.stat { div.stat-value { (partial) } div.stat-label { "état partiel" } }
                    div.stat { div.stat-value { (none) } div.stat-label { "état non couvert" } }
                    div.stat { div.stat-value { (gaps) } div.stat-label { "mount non couvert" } }
                }
                h2 { "Répertoires d'état (StateDirectory)" }
                div.table-wrap {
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
                }
                h2 { "Mounts" }
                div.table-wrap {
                    table {
                        thead { tr { th { "Point de montage" } th { "Couverture" } } }
                        tbody {
                            @for mount in &coverage.mounts {
                                tr { td { code { (mount.mount_point) } } td { (coverage_badge(&mount.status)) } }
                            }
                        }
                    }
                }
                h2 { "Sources restic" }
                div.table-wrap {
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
        }
    };
    layout(
        Page::new("Couverture backup")
            .active("/backups")
            .crumb("Le lab", None)
            .crumb("Backups", None),
        nav,
        content,
    )
}

pub fn host_page(facts: Option<&Facts>, nav: &Nav, requested: &str) -> Option<String> {
    let f = facts?;
    if requested != f.host {
        return None;
    }
    let title = format!("Hôte {}", f.host);
    let content = html! {
        h1.page-title { (title) }
        @if let Some(rev) = &f.flake_rev { p.page-sub { "flake : " code { (rev) } } }
        @if let Some(v) = f.os_version() { p.page-sub { "OS : " code { (v) } } }

        @if let Some(domain) = f.constants.get("domain").and_then(|v| v.as_str()) {
            h2 { "Séries temporelles" }
            p {
                "Les graphes restent dans Grafana (l'en-tête Traefik " code { "X-Frame-Options: SAMEORIGIN" } " interdit l'iframe) : "
                a href=(format!("https://grafana.{}.{domain}/d/homelab/homelab?from=now-24h&to=now&kiosk", f.host)) { "tableau de bord Homelab" }
            }
        }

        h2 { "Timers" }
        div.table-wrap {
            table {
                thead { tr { th { "Unité" } th { "OnCalendar" } } }
                tbody {
                    @for (name, timer) in &f.timers {
                        tr { td { code { (name) } } td { (format_oncalendar(timer.on_calendar.as_ref())) } }
                    }
                }
            }
        }

        h2 { "Mounts" }
        div.table-wrap {
            table {
                thead { tr { th { "Point de montage" } th { "Device" } th { "Type" } } }
                tbody {
                    @for mount in &f.mounts {
                        tr { td { code { (mount.mount_point) } } td { code { (mount.device) } } td { (mount.fs_type) } }
                    }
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
    Some(layout(
        Page::new(&title)
            .active("/hosts")
            .crumb("Le lab", None)
            .crumb(&title, None),
        nav,
        content,
    ))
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

/// Surligne les tokens de la requête dans un texte (repli casse/accents).
/// Le découpage reste sur des frontières de mots et chaque morceau passe par
/// maud (échappement garanti) : aucune injection possible depuis la requête.
fn highlight(text: &str, tokens: &[String]) -> Markup {
    if tokens.is_empty() {
        return html! { (text) };
    }
    let mut parts: Vec<Markup> = Vec::new();
    let mut word = String::new();
    let flush = |word: &mut String, parts: &mut Vec<Markup>| {
        if word.is_empty() {
            return;
        }
        let folded = lab_core::search::fold(word);
        if tokens.iter().any(|token| folded.contains(token.as_str())) {
            parts.push(html! { mark { (word.as_str()) } });
        } else {
            parts.push(html! { (word.as_str()) });
        }
        word.clear();
    };
    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '-' || ch == '_' {
            word.push(ch);
        } else {
            flush(&mut word, &mut parts);
            parts.push(html! { (ch) });
        }
    }
    flush(&mut word, &mut parts);
    html! { @for part in &parts { (part) } }
}

fn search_results_markup(hits: &[Hit], fact_hits: &[FactHit], query: &str) -> Markup {
    let total = hits.len() + fact_hits.len();
    let tokens = lab_core::search::tokenize(query);
    html! {
        @if query.trim().is_empty() {
            div.empty-state {
                "Taper une requête (ex. “vpn”, “restic”, “8090”) — la recherche couvre la prose "
                "et les faits (port → service → hôte → unité → ancre de doc)."
            }
        } @else if total == 0 {
            div.empty-state {
                "Aucun résultat pour " strong { (query) } "."
            }
        } @else {
            p.page-sub { (total) " résultat(s) pour " strong { (query) } }
            @if !fact_hits.is_empty() {
                h2 { "Faits" }
                @for hit in fact_hits {
                    div.search-hit {
                        span.hit-kind { (hit.kind) }
                        a.hit-title href=(hit.href) { (highlight(&hit.title, &tokens)) }
                        @if !hit.detail.is_empty() { div.hit-detail { (highlight(&hit.detail, &tokens)) } }
                    }
                }
            }
            @if !hits.is_empty() {
                h2 { "Documentation" }
                @for hit in hits {
                    div.search-hit {
                        a.hit-title href=(format!("/doc/{}", hit.slug)) { (highlight(&hit.title, &tokens)) }
                        div.snippet { (highlight(&hit.snippet, &tokens)) }
                    }
                }
            }
        }
    }
}

pub fn search_fragment(hits: &[Hit], fact_hits: &[FactHit], query: &str) -> Markup {
    search_results_markup(hits, fact_hits, query)
}

pub fn search_page(
    hits: &[Hit],
    fact_hits: &[FactHit],
    query: &str,
    live: bool,
    nav: &Nav,
) -> String {
    let content = html! {
        h1.page-title { "Recherche" }
        p.page-sub { "Recherche unifiée : prose de " code { "docs/" } " et faits dérivés (services, timers, secrets, alertes, mounts, bases, netns)." }
        form.filter-bar action="/search" method="get" {
            input.search-page-input type="search" name="q" value=(query) aria-label="Requête";
            button.btn.btn-primary type="submit" { "Chercher" }
        }
        div #results
            hx-get=[live.then_some("/fragments/search")]
            hx-trigger=[live.then_some("keyup changed delay:200ms from:input[type=search]")]
            hx-target=[live.then_some("#results")]
            hx-include=[live.then_some("closest form")]
            aria-live="polite" {
            (search_results_markup(hits, fact_hits, query))
        }
    };
    layout(
        Page::new("Recherche")
            .active("/search")
            .crumb("Recherche", None),
        nav,
        content,
    )
}

pub fn not_found(nav: &Nav) -> String {
    let content = html! {
        div.empty-state {
            h1.page-title { "404" }
            p { "Cette page n'existe pas." }
            p {
                a.btn href="/" { "Retour à l'accueil" }
                " "
                a.btn href="/search" { "Rechercher" }
            }
        }
    };
    layout(Page::new("Introuvable"), nav, content)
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

    fn facts_with_services() -> Facts {
        Facts::from_json(
            r#"{
              "schema": 1,
              "host": "hyper",
              "services": {"qbittorrent": {"port": 8090, "category": "Médias",
                                           "health": {"unit": "qbittorrent.service"}}}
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

    #[test]
    fn layout_carries_theme_palette_and_accessibility_landmarks() {
        let page = layout(
            Page::new("Test").active("/services"),
            &Nav::default(),
            html! {},
        );
        assert!(page.contains("skip-link"));
        assert!(page.contains("id=\"palette\""));
        assert!(page.contains("id=\"theme-toggle\""));
        assert!(page.contains("/assets/app.js"));
        assert!(page.contains("lab-doc-theme"));
        assert!(page.contains("aria-current=\"page\""));
        assert!(page.contains("class=\"layout no-toc\""));
    }

    #[test]
    fn layout_renders_toc_and_crumbs() {
        let toc = vec![TocEntry {
            level: 2,
            id: "section".to_string(),
            title: "Section".to_string(),
        }];
        let page = layout(
            Page::new("Doc")
                .active("doc/x")
                .crumb("Architecture", None)
                .crumb("Doc", None)
                .toc(toc),
            &Nav::default(),
            html! {},
        );
        assert!(page.contains("Sur cette page"));
        assert!(page.contains("href=\"#section\""));
        assert!(page.contains("Fil d'Ariane"));
        assert!(!page.contains("class=\"no-toc\""));
    }

    #[test]
    fn services_fragment_polls_only_when_live() {
        let facts = facts_with_services();
        let live = services_fragment(Some(&facts), &BTreeMap::new(), true).into_string();
        assert!(live.contains("hx-get=\"/fragments/services\""));
        assert!(live.contains("data-ts="));
        let offline = services_fragment(Some(&facts), &BTreeMap::new(), false).into_string();
        assert!(!offline.contains("hx-get"));
        assert!(offline.contains("qbittorrent"));
    }

    #[test]
    fn search_page_embeds_htmx_only_when_live() {
        let live = search_page(&[], &[], "vpn", true, &Nav::default());
        assert!(live.contains("hx-get=\"/fragments/search\""));
        let offline = search_page(&[], &[], "vpn", false, &Nav::default());
        assert!(!offline.contains("hx-get"));
    }

    #[test]
    fn highlight_marks_tokens_without_injection() {
        let tokens = vec!["vpn".to_string(), "mediatheque".to_string()];
        let out = highlight("Le VPN de la Médiathèque <script>", &tokens).into_string();
        assert!(out.contains("<mark>VPN</mark>"));
        assert!(out.contains("<mark>Médiathèque</mark>"));
        assert!(out.contains("&lt;script&gt;"));
        assert!(!out.contains("<script>"));
        assert_eq!(highlight("rien", &[]).into_string(), "rien");
    }

    #[test]
    fn search_fragment_highlights_matches() {
        let hits = vec![Hit {
            slug: "vpn-netns-plan".to_string(),
            title: "Plan VPN".to_string(),
            snippet: "Le tunnel wg0 du netns".to_string(),
            score: 5,
        }];
        let out = search_fragment(&hits, &[], "vpn").into_string();
        assert!(out.contains("<mark>VPN</mark>"));
        assert!(out.contains("href=\"/doc/vpn-netns-plan\""));
    }

    #[test]
    fn layout_has_styled_confirm_dialog() {
        let page = layout(Page::new("Test"), &Nav::default(), html! {});
        assert!(page.contains("id=\"confirm-dialog\""));
        assert!(page.contains("id=\"confirm-ok\""));
        assert!(page.contains("id=\"confirm-cancel\""));
    }

    #[test]
    fn app_js_and_style_are_embedded() {
        assert!(style_css().contains("--accent"));
        assert!(app_js().contains("lab-doc-theme"));
    }
}
