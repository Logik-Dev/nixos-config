//! Accueil : stats dérivées des faits, hub des pages et `index.md`.

use lab_core::markdown;
use maud::{Markup, PreEscaped, html};

use super::layout::{Page, layout};
use crate::ctx::Ctx;
use crate::routes::PAGES;

pub fn index(ctx: &Ctx) -> String {
    let body = markdown::render(ctx.docs, "index.md")
        .unwrap_or_else(|| "<p>Aucun <code>index.md</code> trouvé.</p>".to_string());
    let heading = ctx.facts.map_or("Accueil".to_string(), |facts| {
        format!("Accueil — {}", facts.host)
    });
    let content = html! {
        @if ctx.facts.is_some() {
            (stats_cards(ctx))
            (hub_cards())
        }
        (PreEscaped(body))
    };
    layout(Page::new(&heading).active("/"), ctx.nav, content)
}

fn stats_cards(ctx: &Ctx) -> Markup {
    html! {
        div.stats {
            @if let Some(f) = ctx.facts {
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
            @for lab in PAGES.iter().filter(|page| page.in_hub) {
                a.hub-card href=(lab.route) {
                    span.hub-icon { (lab.icon) }
                    span.hub-title { (lab.label) }
                    span.hub-desc { (lab.desc) }
                }
            }
        }
    }
}
