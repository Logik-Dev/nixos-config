//! Une seule vérité pour les routes : la table `PAGES` sert au serveur, à
//! l'export statique, aux liens de la sidebar, au hub d'accueil et à la
//! réécriture d'URL du bundle.

use crate::ctx::Ctx;
use crate::pages::{self, Icon};

pub struct PageSpec {
    pub route: &'static str,
    pub file: &'static str,
    pub label: &'static str,
    pub icon: Icon,
    pub desc: &'static str,
    pub in_sidebar: bool,
    pub in_hub: bool,
    pub render: fn(&Ctx) -> String,
}

pub const PAGES: &[PageSpec] = &[
    PageSpec {
        route: "/",
        file: "index.html",
        label: "Accueil",
        icon: Icon::Home,
        desc: "Accueil du lab",
        in_sidebar: false,
        in_hub: false,
        render: pages::index,
    },
    PageSpec {
        route: "/services",
        file: "services.html",
        label: "Services",
        icon: Icon::Server,
        desc: "Routes Traefik, unités systemd et sondes",
        in_sidebar: true,
        in_hub: true,
        render: pages::services_page,
    },
    PageSpec {
        route: "/secrets",
        file: "secrets.html",
        label: "Secrets",
        icon: Icon::Key,
        desc: "Inventaire agenix, consommateurs et rekey",
        in_sidebar: true,
        in_hub: true,
        render: pages::secrets_page,
    },
    PageSpec {
        route: "/alerts",
        file: "alerts.html",
        label: "Alertes",
        icon: Icon::Bell,
        desc: "Règles Prometheus et runbooks",
        in_sidebar: true,
        in_hub: true,
        render: pages::alerts_page,
    },
    PageSpec {
        route: "/backups",
        file: "backups.html",
        label: "Backups",
        icon: Icon::HardDrive,
        desc: "Couverture restic des états et mounts",
        in_sidebar: true,
        in_hub: true,
        render: pages::backups_page,
    },
    PageSpec {
        route: "/graph",
        file: "graph.html",
        label: "Graphe",
        icon: Icon::Share,
        desc: "Architecture dérivée des faits",
        in_sidebar: true,
        in_hub: true,
        render: pages::graph_page,
    },
    PageSpec {
        route: "/diff",
        file: "diff.html",
        label: "Diff",
        icon: Icon::GitBranch,
        desc: "Changements entre générations",
        in_sidebar: true,
        in_hub: true,
        render: pages::diff_page,
    },
    PageSpec {
        route: "/risques",
        file: "risques.html",
        label: "Risques",
        icon: Icon::AlertTriangle,
        desc: "Audit et péremption des documents",
        in_sidebar: true,
        in_hub: true,
        render: pages::risk_page,
    },
    PageSpec {
        route: "/options",
        file: "options.html",
        label: "Options",
        icon: Icon::Sliders,
        desc: "Référence des options maison",
        in_sidebar: true,
        in_hub: true,
        render: pages::options_page,
    },
    PageSpec {
        route: "/actions",
        file: "actions.html",
        label: "Actions",
        icon: Icon::Play,
        desc: "Allowlist d'unités déclenchables",
        in_sidebar: true,
        in_hub: true,
        render: pages::actions_page,
    },
    PageSpec {
        route: "/hosts",
        file: "hosts.html",
        label: "Hôte",
        icon: Icon::Activity,
        desc: "Timers, mounts et firewall",
        in_sidebar: true,
        in_hub: true,
        render: pages::hosts_page,
    },
    PageSpec {
        route: "/search",
        file: "search.html",
        label: "Recherche",
        icon: Icon::Search,
        desc: "Prose et faits",
        in_sidebar: false,
        in_hub: false,
        render: pages::search_page,
    },
];

pub enum Route<'a> {
    Page(&'static PageSpec),
    Doc { slug: &'a str },
    Alert { name: &'a str },
    Host { name: &'a str },
    FragmentSearch,
    FragmentServices,
    Asset { path: &'a str },
    NotFound,
}

pub fn resolve(path: &str) -> Route<'_> {
    if let Some(spec) = PAGES.iter().find(|page| page.route == path) {
        return Route::Page(spec);
    }
    if let Some(slug) = path.strip_prefix("/doc/") {
        return Route::Doc { slug };
    }
    if let Some(name) = path.strip_prefix("/alerts/") {
        return Route::Alert { name };
    }
    if let Some(name) = path.strip_prefix("/hosts/") {
        return Route::Host { name };
    }
    if path == "/fragments/search" {
        return Route::FragmentSearch;
    }
    if path == "/fragments/services" {
        return Route::FragmentServices;
    }
    if let Some(path) = path.strip_prefix("/assets/") {
        return Route::Asset { path };
    }
    Route::NotFound
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_page_has_a_unique_route_and_file() {
        let routes: HashSet<&str> = PAGES.iter().map(|page| page.route).collect();
        let files: HashSet<&str> = PAGES.iter().map(|page| page.file).collect();
        assert_eq!(routes.len(), PAGES.len());
        assert_eq!(files.len(), PAGES.len());
    }

    #[test]
    fn resolve_dispatches_pages_and_parameters() {
        assert!(matches!(resolve("/services"), Route::Page(spec) if spec.file == "services.html"));
        assert!(matches!(
            resolve("/doc/foo/bar"),
            Route::Doc { slug: "foo/bar" }
        ));
        assert!(matches!(
            resolve("/alerts/ResticRepoEmpty"),
            Route::Alert {
                name: "ResticRepoEmpty"
            }
        ));
        assert!(matches!(
            resolve("/hosts/hyper"),
            Route::Host { name: "hyper" }
        ));
        assert!(matches!(
            resolve("/fragments/search"),
            Route::FragmentSearch
        ));
        assert!(matches!(
            resolve("/fragments/services"),
            Route::FragmentServices
        ));
        assert!(matches!(
            resolve("/assets/app.js"),
            Route::Asset { path: "app.js" }
        ));
        assert!(matches!(resolve("/inconnu"), Route::NotFound));
        assert!(matches!(resolve("/hosts/"), Route::Host { name: "" }));
    }
}
