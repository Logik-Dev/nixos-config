//! Page `/risques` : IDs d'audit croisés avec la fraîcheur des documents.

use maud::html;

use super::layout::{Page, layout};
use crate::ctx::Ctx;

pub fn risk_page(ctx: &Ctx) -> String {
    let statut_filter = ctx.query_param("statut");
    let items = ctx.audit();
    let freshness = ctx.freshness();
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
                    option value=(status) selected[*status == statut_filter.as_str()] { (status) }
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
        ctx.nav,
        content,
    )
}
