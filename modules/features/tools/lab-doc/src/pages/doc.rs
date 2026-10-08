//! Pages de documentation (`/doc/<slug>`) et 404.

use lab_core::markdown;
use maud::{PreEscaped, html};

use super::layout::{Page, layout};
use crate::ctx::Ctx;

/// Voisins d'une page dans l'ordre de `SUMMARY.md` (précédent / suivant).
fn doc_neighbors<'a>(
    nav: &'a markdown::Nav,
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

pub fn doc_page(ctx: &Ctx, rel: &str) -> String {
    let text = std::fs::read_to_string(ctx.docs.join(rel)).unwrap_or_default();
    let title = markdown::page_title(&text, rel);
    let (body, toc) = markdown::render_with_toc(ctx.docs, rel)
        .unwrap_or_else(|| ("<p>Page introuvable.</p>".to_string(), Vec::new()));
    let (prev, next) = doc_neighbors(ctx.nav, rel);
    let slug = markdown::slug_for(rel);
    let section = ctx
        .nav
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
        @if let Some(f) = ctx.facts {
            p.page-sub {
                "Faits de " (f.host)
                @if let Some(v) = f.os_version() { " (" (v) ")" }
                " — " a href="/services" { "services" } " · " a href="/secrets" { "secrets" } " · " a href="/alerts" { "alertes" }
            }
        }
    };
    layout(page, ctx.nav, content)
}

pub fn not_found(ctx: &Ctx) -> String {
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
    layout(Page::new("Introuvable"), ctx.nav, content)
}
