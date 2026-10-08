//! Page `/backups` : couverture restic des mounts et `StateDirectory`.

use lab_core::facts::Coverage;
use maud::{Markup, html};

use super::layout::{Page, layout};
use crate::ctx::Ctx;

pub fn backups_page(ctx: &Ctx) -> String {
    let content = match ctx
        .facts
        .and_then(|f| f.backup_coverage.as_ref().map(|coverage| (f, coverage)))
    {
        None => {
            html! { div.empty-state { "Aucune donnée de couverture (faits absents ou hôte sans restic)." } }
        }
        Some((_, coverage)) => {
            let full = coverage
                .state_dirs
                .iter()
                .filter(|entry| entry.status == Coverage::Full)
                .count();
            let partial = coverage
                .state_dirs
                .iter()
                .filter(|entry| entry.status == Coverage::Partial)
                .count();
            let none = coverage
                .state_dirs
                .iter()
                .filter(|entry| entry.status == Coverage::None)
                .count();
            let gaps = coverage
                .mounts
                .iter()
                .filter(|mount| mount.status == Coverage::None)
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
                                    td { (coverage_badge(entry.status)) }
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
                                tr { td { code { (mount.mount_point) } } td { (coverage_badge(mount.status)) } }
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
        ctx.nav,
        content,
    )
}

fn coverage_badge(status: Coverage) -> Markup {
    match status {
        Coverage::Full => html! { span.dot.ok { "couvert" } },
        Coverage::Partial => html! { span.dot.unknown { "partiel" } },
        Coverage::None => html! { span.dot.ko { "non couvert" } },
        Coverage::Unknown => html! { span.dot.unknown { "inconnu" } },
    }
}
