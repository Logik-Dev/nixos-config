//! Pages `/alerts` et `/alerts/<nom>` : règles Prometheus et runbooks.

use maud::{Markup, html};

use super::layout::{Page, layout};
use crate::ctx::Ctx;

pub fn alerts_page(ctx: &Ctx) -> String {
    let content = ctx.with_facts(|f| {
        html! {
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
        }
    });
    layout(
        Page::new("Alertes")
            .active("/alerts")
            .crumb("Le lab", None)
            .crumb("Alertes", None),
        ctx.nav,
        content,
    )
}

pub fn alert_page(ctx: &Ctx, name: &str) -> Option<String> {
    let facts = ctx.facts?;
    let alert = facts.alerts.iter().find(|alert| alert.alert == name)?;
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
        ctx.nav,
        content,
    ))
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
