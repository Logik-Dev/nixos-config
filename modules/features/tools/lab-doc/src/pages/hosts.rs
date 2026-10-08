//! Page `/hosts` (et `/hosts/<nom>`) : timers, mounts et firewall de l'hôte.

use maud::html;

use super::layout::{Page, layout};
use crate::ctx::Ctx;

/// L'hôte des faits actifs (`/hosts`), ou la page 404 si les faits manquent.
pub fn hosts_page(ctx: &Ctx) -> String {
    let host = ctx.facts.map_or("", |facts| facts.host.as_str());
    host_page(ctx, host).unwrap_or_else(|| super::doc::not_found(ctx))
}

pub fn host_page(ctx: &Ctx, requested: &str) -> Option<String> {
    let f = ctx.facts?;
    if requested != f.host {
        return None;
    }
    let title = format!("Hôte {}", f.host);
    let content = html! {
        h1.page-title { (title) }
        @if let Some(rev) = &f.flake_rev { p.page-sub { "flake : " code { (rev) } } }
        @if let Some(v) = f.os_version() { p.page-sub { "OS : " code { (v) } } }

        @if let Some(url) = f.grafana_url() {
            h2 { "Séries temporelles" }
            p {
                "Les graphes restent dans Grafana (l'en-tête Traefik " code { "X-Frame-Options: SAMEORIGIN" } " interdit l'iframe) : "
                a href=(url) { "tableau de bord Homelab" }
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
        ctx.nav,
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
