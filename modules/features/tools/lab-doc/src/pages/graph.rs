//! Page `/graph` : graphe mermaid dérivé des faits, à chaque requête.

use maud::html;

use super::layout::{Page, layout};
use crate::ctx::Ctx;

pub fn graph_page(ctx: &Ctx) -> String {
    let content = ctx.with_facts(|f| {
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
    });
    layout(
        Page::new("Graphe")
            .active("/graph")
            .crumb("Le lab", None)
            .crumb("Graphe", None),
        ctx.nav,
        content,
    )
}
