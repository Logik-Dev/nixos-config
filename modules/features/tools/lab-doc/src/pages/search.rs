//! Recherche unifiée : prose de `docs/` et faits dérivés, page et fragment.

use lab_core::search::{self, FactHit, Hit};
use maud::{Markup, html};

use super::layout::{Page, layout};
use crate::ctx::Ctx;

fn search_results_markup(hits: &[Hit], fact_hits: &[FactHit], query: &str) -> Markup {
    let total = hits.len() + fact_hits.len();
    let tokens = search::tokenize(query);
    html! {
        @if query.trim().is_empty() {
            div.empty-state {
                "Taper une requête (ex. “vpn”, “restic”, “8090”) — la recherche couvre la prose "
                "et les faits (port → service → hôte → unité → ancre de doc)."
            }
        } @else if total == 0 {
            div.empty-state {
                "Aucun résultat pour " strong { (query) } "."
            }
        } @else {
            p.page-sub { (total) " résultat(s) pour " strong { (query) } }
            @if !fact_hits.is_empty() {
                h2 { "Faits" }
                @for hit in fact_hits {
                    div.search-hit {
                        span.hit-kind { (hit.kind) }
                        a.hit-title href=(hit.href) { (highlight(&hit.title, &tokens)) }
                        @if !hit.detail.is_empty() { div.hit-detail { (highlight(&hit.detail, &tokens)) } }
                    }
                }
            }
            @if !hits.is_empty() {
                h2 { "Documentation" }
                @for hit in hits {
                    div.search-hit {
                        a.hit-title href=(format!("/doc/{}", hit.slug)) { (highlight(&hit.title, &tokens)) }
                        div.snippet { (highlight(&hit.snippet, &tokens)) }
                    }
                }
            }
        }
    }
}

pub fn search_fragment(ctx: &Ctx) -> Markup {
    let query = ctx.query_param("q");
    let hits = search::search(ctx.docs, &query);
    let fact_hits = ctx
        .facts
        .map(|facts| search::search_facts(facts, &query))
        .unwrap_or_default();
    search_results_markup(&hits, &fact_hits, &query)
}

pub fn search_page(ctx: &Ctx) -> String {
    let query = ctx.query_param("q");
    let live = ctx.live.is_some();
    let hits = search::search(ctx.docs, &query);
    let fact_hits = ctx
        .facts
        .map(|facts| search::search_facts(facts, &query))
        .unwrap_or_default();
    let content = html! {
        h1.page-title { "Recherche" }
        p.page-sub { "Recherche unifiée : prose de " code { "docs/" } " et faits dérivés (services, timers, secrets, alertes, mounts, bases, netns)." }
        form.filter-bar action="/search" method="get" {
            input.search-page-input type="search" name="q" value=(query) aria-label="Requête";
            button.btn.btn-primary type="submit" { "Chercher" }
        }
        div #results
            hx-get=[live.then_some("/fragments/search")]
            hx-trigger=[live.then_some("keyup changed delay:200ms from:input[type=search]")]
            hx-target=[live.then_some("#results")]
            hx-include=[live.then_some("closest form")]
            aria-live="polite" {
            (search_results_markup(&hits, &fact_hits, &query))
        }
    };
    layout(
        Page::new("Recherche")
            .active("/search")
            .crumb("Recherche", None),
        ctx.nav,
        content,
    )
}

/// Surligne les tokens de la requête dans un texte (repli casse/accents).
/// Le découpage reste sur des frontières de mots et chaque morceau passe par
/// maud (échappement garanti) : aucune injection possible depuis la requête.
fn highlight(text: &str, tokens: &[String]) -> Markup {
    if tokens.is_empty() {
        return html! { (text) };
    }
    let mut parts: Vec<Markup> = Vec::new();
    let mut word = String::new();
    let flush = |word: &mut String, parts: &mut Vec<Markup>| {
        if word.is_empty() {
            return;
        }
        let folded = search::fold(word);
        if tokens.iter().any(|token| folded.contains(token.as_str())) {
            parts.push(html! { mark { (word.as_str()) } });
        } else {
            parts.push(html! { (word.as_str()) });
        }
        word.clear();
    };
    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '-' || ch == '_' {
            word.push(ch);
        } else {
            flush(&mut word, &mut parts);
            parts.push(html! { (ch) });
        }
    }
    flush(&mut word, &mut parts);
    html! { @for part in &parts { (part) } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lab_core::facts::Facts;
    use lab_core::markdown::Nav;

    use crate::pages::testing::{Ports, ctx};

    fn facts_fixture() -> Facts {
        Facts::from_json(r#"{"schema":1,"host":"hyper"}"#).expect("facts")
    }

    #[test]
    fn search_page_embeds_htmx_only_when_live() {
        let facts = facts_fixture();
        let nav = Nav::default();
        let ports = Ports::new();
        let live = ports.live();
        let live_ctx = ctx(Some(&facts), &nav)
            .live(Some(&live))
            .query(Some("q=vpn"));
        assert!(search_page(&live_ctx).contains("hx-get=\"/fragments/search\""));
        let offline = search_page(&ctx(Some(&facts), &nav).query(Some("q=vpn")));
        assert!(!offline.contains("hx-get"));
    }

    #[test]
    fn highlight_marks_tokens_without_injection() {
        let tokens = vec!["vpn".to_string(), "mediatheque".to_string()];
        let out = highlight("Le VPN de la Médiathèque <script>", &tokens).into_string();
        assert!(out.contains("<mark>VPN</mark>"));
        assert!(out.contains("<mark>Médiathèque</mark>"));
        assert!(out.contains("&lt;script&gt;"));
        assert!(!out.contains("<script>"));
        assert_eq!(highlight("rien", &[]).into_string(), "rien");
    }

    #[test]
    fn search_fragment_highlights_matches() {
        let hits = vec![Hit {
            slug: "vpn-netns-plan".to_string(),
            title: "Plan VPN".to_string(),
            snippet: "Le tunnel wg0 du netns".to_string(),
            score: 5,
        }];
        let out = search_results_markup(&hits, &[], "vpn").into_string();
        assert!(out.contains("<mark>VPN</mark>"));
        assert!(out.contains("href=\"/doc/vpn-netns-plan\""));
    }
}
