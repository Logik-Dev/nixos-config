//! Page `/services` et son fragment htmx : routes Traefik croisées avec l'état
//! systemd et les sondes blackbox.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use lab_core::facts::{Facts, Service};
use lab_core::markdown;
use maud::{Markup, html};

use super::layout::{Page, layout};
use super::widgets::Dot;
use crate::ctx::Ctx;
use crate::status::ServiceStatus;

pub fn services_page(ctx: &Ctx) -> String {
    let content = ctx.with_facts(|_| {
        html! {
            h1.page-title { "Services exposés" }
            p.page-sub {
                "Dérivé de " code { "traefik.services" } " via facts.json ; les liens pointent vers la doc déclarée par chaque service. "
                "Colonnes d'état : unité systemd et sonde blackbox " code { "probe_success{service=…}" } "."
            }
            (services_fragment(ctx))
        }
    });
    layout(
        Page::new("Services")
            .active("/services")
            .crumb("Le lab", None)
            .crumb("Services", None),
        ctx.nav,
        content,
    )
}

/// Fragment rafraîchi par htmx (`hx-trigger="every 10s"`) : le `<div>` porte
/// l'id et les attributs, pour que `outerHTML` remplace tout le bloc. Sans
/// `Ctx.live` (bundle hors ligne), aucun polling et aucune pastille d'état.
pub fn services_fragment(ctx: &Ctx) -> Markup {
    let live = ctx.live.is_some();
    html! {
        div #services-status
            hx-get=[live.then_some("/fragments/services")]
            hx-trigger=[live.then_some("every 10s")]
            hx-swap="outerHTML" {
            @match ctx.facts {
                None => p { "Aucun fait chargé." },
                Some(f) => (services_table(f, ctx.service_statuses(), live)),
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
    let (dot, label) = match state {
        Some(true) => (Dot::Ok, "actif"),
        Some(false) => (Dot::Ko, "inactif"),
        None => (Dot::Unknown, "inconnu"),
    };
    html! { span class=(format!("dot {}", dot.class())) role="img" aria-label=(label) title=(label) {} }
}

fn services_table(facts: &Facts, statuses: &BTreeMap<String, ServiceStatus>, live: bool) -> Markup {
    html! {
        @if live {
            (live_meta("état système + sonde"))
        }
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
                                @if live {
                                    @match statuses.get(name) {
                                        Some(status) => (state_dot(status.systemd_active)),
                                        None => (state_dot(None)),
                                    }
                                } @else { "—" }
                            }
                            td {
                                @if live {
                                    @match statuses.get(name) {
                                        Some(status) => (state_dot(status.probe_success)),
                                        None => (state_dot(None)),
                                    }
                                } @else { "—" }
                            }
                            td {
                                @if let Some(url) = facts.service_url(name) {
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

fn doc_link(service: &Service) -> Option<String> {
    let doc = service.doc.as_ref()?;
    let slug = markdown::slug_for(&doc.path);
    Some(format!("/doc/{slug}#{}", doc.anchor))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::testing::{Ports, ctx};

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
    fn services_fragment_polls_only_when_live() {
        let facts = facts_with_services();
        let nav = markdown::Nav::default();
        let ports = Ports::new();
        let live = ports.live();
        let live_ctx = ctx(Some(&facts), &nav).live(Some(&live));
        let live_html = services_fragment(&live_ctx).into_string();
        assert!(live_html.contains("hx-get=\"/fragments/services\""));
        assert!(live_html.contains("data-ts="));

        let offline = services_fragment(&ctx(Some(&facts), &nav)).into_string();
        assert!(!offline.contains("hx-get"));
        assert!(!offline.contains("live-meta"));
        assert!(offline.contains("qbittorrent"));
    }
}
