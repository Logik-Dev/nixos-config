//! Page `/options` : référence `nixosOptionsDoc`, présente dans le bundle
//! hors ligne uniquement (le service live ne peut pas dépendre de sa propre
//! éval d'options).

use maud::{PreEscaped, html};

use super::layout::{Page, layout};
use crate::ctx::Ctx;

pub fn options_page(ctx: &Ctx) -> String {
    let content = match ctx.options_md() {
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
        ctx.nav,
        content,
    )
}
