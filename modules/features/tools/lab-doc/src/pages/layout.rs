//! Gabarit commun : `<head>`, barre supérieure, sidebar (dérivée de `PAGES`),
//! fil d'Ariane, sommaire, palette et pied de page.

use lab_core::markdown::{Nav, TocEntry};
use maud::{DOCTYPE, Markup, PreEscaped, html};

use super::Icon;
use crate::routes::PAGES;

const STYLE: &str = include_str!("../assets/style.css");
const APP_JS: &str = include_str!("../assets/app.js");

/// Favicon inline (data URI) : identique sur le serveur et dans le bundle,
/// aucun asset à copier, `staticize` ne touche pas les data URIs.
const FAVICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'%3E%3Crect width='32' height='32' rx='7' fill='%237c9cff'/%3E%3Cpath d='M9 9h3.4v5.2h7.2V9H23v14h-3.4v-5.6h-7.2V23H9z' fill='%230b0e14'/%3E%3C/svg%3E";

/// Posé avant le CSS : évite le flash de thème (localStorage → système).
const THEME_INIT: &str = "(function(){try{var t=localStorage.getItem('lab-doc-theme');if(t!=='light'&&t!=='dark'){t=window.matchMedia('(prefers-color-scheme: light)').matches?'light':'dark';}document.documentElement.dataset.theme=t;}catch(e){document.documentElement.dataset.theme='dark';}})();";

pub fn style_css() -> &'static str {
    STYLE
}

pub fn app_js() -> &'static str {
    APP_JS
}

/// Métadonnées d'une page pour `layout` : fil d'Ariane, état actif de la
/// sidebar, sommaire « sur cette page » et navigation précédent/suivant.
pub struct Page<'a> {
    title: &'a str,
    active: Option<&'a str>,
    crumbs: Vec<(&'a str, Option<&'a str>)>,
    toc: Vec<TocEntry>,
    prev: Option<(&'a str, &'a str)>,
    next: Option<(&'a str, &'a str)>,
}

impl<'a> Page<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            active: None,
            crumbs: Vec::new(),
            toc: Vec::new(),
            prev: None,
            next: None,
        }
    }

    pub fn active(mut self, active: &'a str) -> Self {
        self.active = Some(active);
        self
    }

    pub fn crumb(mut self, label: &'a str, href: Option<&'a str>) -> Self {
        self.crumbs.push((label, href));
        self
    }

    pub fn toc(mut self, toc: Vec<TocEntry>) -> Self {
        self.toc = toc;
        self
    }

    pub fn prev_next(
        mut self,
        prev: Option<(&'a str, &'a str)>,
        next: Option<(&'a str, &'a str)>,
    ) -> Self {
        self.prev = prev;
        self.next = next;
        self
    }
}

pub fn layout(page: Page<'_>, nav: &Nav, content: Markup) -> String {
    let has_toc = !page.toc.is_empty();
    html! {
        (DOCTYPE)
        html lang="fr" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (page.title) " — Homelab" }
                meta name="theme-color" content="#0b0e14";
                link rel="icon" href=(FAVICON);
                link rel="stylesheet" href="/assets/style.css";
                script { (PreEscaped(THEME_INIT)) }
                script src="/assets/htmx.min.js" defer {}
                script src="/assets/app.js" defer {}
            }
            body {
                a.skip-link href="#main" { "Aller au contenu" }
                input #nav-toggle.nav-toggle-input type="checkbox" aria-label="Ouvrir la navigation";
                header.topbar {
                    label.nav-toggle-btn for="nav-toggle" title="Navigation" { (Icon::Menu) }
                    a.brand href="/" {
                        span.brand-mark { (Icon::Home) }
                        span.brand-text { "Homelab " em { "logikdev" } }
                    }
                    form.search-form action="/search" method="get" role="search" {
                        span.search-icon { (Icon::Search) }
                        input.search-input type="search" name="q" placeholder="Rechercher dans la doc…" aria-label="Rechercher dans la documentation";
                        kbd.kbd { "/" }
                    }
                    div.topbar-actions {
                        button.icon-btn.palette-open type="button" aria-haspopup="dialog" aria-controls="palette" aria-label="Ouvrir la palette de commandes" title="Palette de commandes (Ctrl+K)" {
                            (Icon::Command)
                        }
                        button #theme-toggle.icon-btn type="button" aria-pressed="false" aria-label="Basculer le thème clair / sombre" title="Thème clair / sombre" {
                            span.icon-sun { (Icon::Sun) }
                            span.icon-moon { (Icon::Moon) }
                        }
                    }
                }
                div class=(if has_toc { "layout" } else { "layout no-toc" }) {
                    nav.sidebar aria-label="Navigation" {
                        div.side-filter {
                            input #side-filter type="search" placeholder="Filtrer la navigation…" aria-label="Filtrer la navigation" autocomplete="off";
                        }
                        div.side-group {
                            div.side-heading { "Le lab" }
                            ul.side-list {
                                @for lab in PAGES.iter().filter(|page| page.in_sidebar) {
                                    li {
                                        a.side-link href=(lab.route)
                                          aria-current=[(page.active == Some(lab.route)).then_some("page")] {
                                            span.side-icon { (lab.icon) }
                                            span { (lab.label) }
                                        }
                                    }
                                }
                            }
                        }
                        div.side-group {
                            @for section in &nav.sections {
                                @if let Some(section_title) = &section.title {
                                    details.side-section open data-key=(section_title) {
                                        summary.side-section-title { (section_title) }
                                        ul.side-list {
                                            @for item in &section.items {
                                                li {
                                                    a.side-link href=(format!("/doc/{}", item.slug))
                                                      aria-current=[(page.active == Some(item.slug.as_str())).then_some("page")] {
                                                        span { (item.title) }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                } @else {
                                    ul.side-list {
                                        @for item in &section.items {
                                            li {
                                                a.side-link href=(format!("/doc/{}", item.slug))
                                                  aria-current=[(page.active == Some(item.slug.as_str())).then_some("page")] {
                                                    span { (item.title) }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        div.side-empty { "Aucune entrée ne correspond." }
                    }
                    main #main.content {
                        @if !page.crumbs.is_empty() {
                            nav.crumbs aria-label="Fil d'Ariane" {
                                a href="/" { "Accueil" }
                                @for (index, (label, href)) in page.crumbs.iter().enumerate() {
                                    span.crumb-sep { "/" }
                                    @if let Some(href) = href {
                                        a href=(href) { (label) }
                                    } @else if index + 1 == page.crumbs.len() {
                                        span aria-current="page" { (label) }
                                    } @else {
                                        span { (label) }
                                    }
                                }
                            }
                        }
                        (content)
                        @if page.prev.is_some() || page.next.is_some() {
                            nav.prev-next aria-label="Navigation dans la documentation" {
                                @if let Some((title, slug)) = page.prev {
                                    a.pn-link.prev href=(format!("/doc/{slug}")) {
                                        span.pn-label { "← Précédent" }
                                        span.pn-title { (title) }
                                    }
                                }
                                @if let Some((title, slug)) = page.next {
                                    a.pn-link.next href=(format!("/doc/{slug}")) {
                                        span.pn-label { "Suivant →" }
                                        span.pn-title { (title) }
                                    }
                                }
                            }
                        }
                        footer.footer {
                            span { "lab-doc — documentation dérivée du flake" }
                            span { "faits générés par " code { "lab-facts" } }
                        }
                    }
                    @if has_toc {
                        aside.toc aria-label="Sur cette page" {
                            div.toc-title { "Sur cette page" }
                            ul.toc-list {
                                @for entry in &page.toc {
                                    li class=[(entry.level == 3).then_some("toc-h3")] {
                                        a.toc-link href=(format!("#{}", entry.id)) { (entry.title) }
                                    }
                                }
                            }
                        }
                    }
                }
                label.nav-overlay for="nav-toggle" aria-hidden="true" {}
                dialog #palette.palette aria-label="Palette de commandes" {
                    div.palette-head {
                        span.palette-icon { (Icon::Search) }
                        input #palette-input.palette-input type="text" placeholder="Aller à une page…" autocomplete="off" spellcheck="false" aria-label="Rechercher une page";
                        kbd.kbd { "Esc" }
                    }
                    ul #palette-list.palette-list role="listbox" aria-label="Résultats" {}
                    div.palette-foot {
                        span { kbd.kbd { "↑↓" } " naviguer" }
                        span { kbd.kbd { "↵" } " ouvrir" }
                        span { kbd.kbd { "Ctrl K" } " fermer" }
                    }
                }
                dialog #confirm-dialog.confirm-dialog aria-labelledby="confirm-title" {
                    h2 #confirm-title.confirm-title { "Confirmer l'action" }
                    p #confirm-message.confirm-message {}
                    div.confirm-actions {
                        button #confirm-cancel.btn type="button" { "Annuler" }
                        button #confirm-ok.btn.btn-primary type="button" { "Confirmer" }
                    }
                }
                button #to-top.to-top type="button" aria-label="Revenir en haut" { (Icon::ArrowUp) }
            }
        }
    }
    .into_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_carries_theme_palette_and_accessibility_landmarks() {
        let page = layout(
            Page::new("Test").active("/services"),
            &Nav::default(),
            html! {},
        );
        assert!(page.contains("skip-link"));
        assert!(page.contains("id=\"palette\""));
        assert!(page.contains("id=\"theme-toggle\""));
        assert!(page.contains("/assets/app.js"));
        assert!(page.contains("lab-doc-theme"));
        assert!(page.contains("aria-current=\"page\""));
        assert!(page.contains("class=\"layout no-toc\""));
    }

    #[test]
    fn layout_renders_toc_and_crumbs() {
        let toc = vec![TocEntry {
            level: 2,
            id: "section".to_string(),
            title: "Section".to_string(),
        }];
        let page = layout(
            Page::new("Doc")
                .active("doc/x")
                .crumb("Architecture", None)
                .crumb("Doc", None)
                .toc(toc),
            &Nav::default(),
            html! {},
        );
        assert!(page.contains("Sur cette page"));
        assert!(page.contains("href=\"#section\""));
        assert!(page.contains("Fil d'Ariane"));
        assert!(!page.contains("class=\"no-toc\""));
    }

    #[test]
    fn layout_has_styled_confirm_dialog() {
        let page = layout(Page::new("Test"), &Nav::default(), html! {});
        assert!(page.contains("id=\"confirm-dialog\""));
        assert!(page.contains("id=\"confirm-ok\""));
        assert!(page.contains("id=\"confirm-cancel\""));
    }

    #[test]
    fn app_js_and_style_are_embedded() {
        assert!(style_css().contains("--accent"));
        assert!(app_js().contains("lab-doc-theme"));
    }
}
