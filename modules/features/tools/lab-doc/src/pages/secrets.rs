//! Page `/secrets` : inventaire agenix sans les valeurs.

use maud::html;

use super::layout::{Page, layout};
use crate::ctx::Ctx;

pub fn secrets_page(ctx: &Ctx) -> String {
    let content = ctx.with_facts(|f| {
        let infos = crate::secrets::collect(ctx.repo, &f.secrets, ctx.git);
        html! {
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
        }
    });
    layout(
        Page::new("Secrets")
            .active("/secrets")
            .crumb("Le lab", None)
            .crumb("Secrets", None),
        ctx.nav,
        content,
    )
}
