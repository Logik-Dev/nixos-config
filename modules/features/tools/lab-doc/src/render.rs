//! Export statique (`lab-doc render --out`) : le « bundle hors ligne » du plan
//! (§5.2, item 28) — les runbooks de restauration doivent rester lisibles quand
//! hyper est mort. Les URLs absolues du serveur sont réécrites en chemins
//! relatifs pour fonctionner aussi en `file://`.

use std::error::Error;
use std::fs;
use std::path::Path;

use lab_core::facts::Facts;
use lab_core::markdown as md;

use crate::pages;
use crate::server;

pub fn render_site(
    docs_dir: &Path,
    facts_path: Option<&Path>,
    out: &Path,
) -> Result<(), Box<dyn Error>> {
    let docs = md::resolve_docs_dir(docs_dir);
    let facts: Option<Facts> = server::load_facts(facts_path);
    let nav = md::parse_summary(&docs);
    let facts = facts.as_ref();

    fs::create_dir_all(out.join("assets"))?;
    fs::write(out.join("assets/style.css"), pages::style_css())?;
    fs::write(out.join("assets/app.js"), pages::app_js())?;
    if let Some(assets) = std::env::var_os("LAB_DOC_ASSETS") {
        // Copie tout le dossier d'assets (htmx, mermaid) pour le hors-ligne.
        if let Ok(entries) = fs::read_dir(Path::new(&assets)) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let target = out.join("assets").join(&name);
                if entry.path().is_file() {
                    fs::copy(entry.path(), target)?;
                }
            }
        }
    }

    write_page(out, "index.html", &pages::index(&docs, &nav, facts), 0)?;
    write_page(
        out,
        "services.html",
        &pages::services_page(facts, &std::collections::BTreeMap::new(), false, &nav),
        0,
    )?;
    write_page(
        out,
        "secrets.html",
        &pages::secrets_page(facts, &std::collections::BTreeMap::new(), &nav),
        0,
    )?;
    write_page(
        out,
        "actions.html",
        &pages::actions_page(facts, &std::collections::BTreeMap::new(), None, &nav),
        0,
    )?;
    write_page(out, "alerts.html", &pages::alerts_page(facts, &nav), 0)?;
    write_page(out, "backups.html", &pages::backups_page(facts, &nav), 0)?;
    write_page(out, "graph.html", &pages::graph_page(facts, &nav), 0)?;
    write_page(
        out,
        "diff.html",
        &pages::diff_page(facts, None, None, &nav),
        0,
    )?;

    // Tableau de risque : parsé au build du bundle (audit + git sur disque).
    let audit_items = fs::read_to_string(docs.join("audit-2026-09.md"))
        .map(|text| crate::audit::parse_audit(&text))
        .unwrap_or_default();
    let git = std::env::var("LAB_DOC_GIT").unwrap_or_else(|_| "git".to_string());
    let freshness = docs
        .parent()
        .map(|repo| crate::audit::freshness(repo, &docs, &git))
        .unwrap_or_default();
    write_page(
        out,
        "risques.html",
        &pages::risk_page(&audit_items, &freshness, "", &nav),
        0,
    )?;
    let options_md =
        std::env::var_os("LAB_DOC_OPTIONS_MD").and_then(|path| fs::read_to_string(path).ok());
    write_page(
        out,
        "options.html",
        &pages::options_page(options_md.as_deref(), &nav),
        0,
    )?;
    if let Some(f) = facts {
        for alert in &f.alerts {
            if let Some(page) = pages::alert_page(facts, &nav, &alert.alert) {
                write_page(out, &format!("alerts/{}.html", alert.alert), &page, 1)?;
            }
        }
    }
    let host = facts.map_or("", |f| f.host.as_str());
    if let Some(page) = pages::host_page(facts, &nav, host) {
        write_page(out, "hosts.html", &page, 0)?;
        write_page(
            out,
            &format!("hosts-{host}.html"),
            &pages::host_page(facts, &nav, host).unwrap_or_default(),
            0,
        )?;
    }
    write_page(
        out,
        "search.html",
        &pages::search_page(&[], &[], "", false, &nav),
        0,
    )?;

    for rel in md::list_markdown(&docs) {
        if rel == "SUMMARY.md" {
            continue; // TOC mdBook, pas une page de lecture
        }
        let slug = md::slug_for(&rel);
        let depth = slug.matches('/').count() + 1;
        let html = pages::doc_page(&docs, &nav, &rel, facts);
        write_page(out, &format!("doc/{slug}.html"), &html, depth)?;
    }

    eprintln!(
        "lab-doc render: {} page(s) → {}",
        md::list_markdown(&docs).len() + 4,
        out.display()
    );
    Ok(())
}

fn write_page(out: &Path, rel: &str, html: &str, depth: usize) -> Result<(), Box<dyn Error>> {
    let path = out.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, staticize(html, depth))?;
    Ok(())
}

/// Réécrit les URLs absolues du serveur en chemins relatifs (`depth` = niveau
/// du fichier sous la racine de l'export).
fn staticize(html: &str, depth: usize) -> String {
    let prefix = "../".repeat(depth);
    let mut out = String::with_capacity(html.len());
    let bytes = html.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Un attribut est toujours précédé d'un espace (ou du début du
        // document) : évite de réécrire un `href="` présent dans une valeur.
        let at_attribute = i == 0 || bytes[i - 1].is_ascii_whitespace();
        let attr = at_attribute
            .then(|| {
                ["href=\"", "src=\"", "action=\""]
                    .iter()
                    .find(|attr| html[i..].starts_with(**attr))
            })
            .flatten();
        if let Some(attr) = attr {
            out.push_str(attr);
            i += attr.len();
            let start = i;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            out.push_str(&map_url(&html[start..i], &prefix));
        } else {
            let ch = html[i..]
                .chars()
                .next()
                .expect("index sur frontière de char");
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn map_url(url: &str, prefix: &str) -> String {
    if let Some(rest) = url.strip_prefix("/doc/") {
        let (path, anchor) = match rest.split_once('#') {
            Some((path, anchor)) => (path, Some(anchor)),
            None => (rest, None),
        };
        let mut mapped = format!("{prefix}doc/{path}.html");
        if let Some(anchor) = anchor {
            mapped.push('#');
            mapped.push_str(anchor);
        }
        return mapped;
    }
    if let Some(rest) = url.strip_prefix("/assets/") {
        return format!("{prefix}assets/{rest}");
    }
    if let Some(rest) = url.strip_prefix("/alerts/") {
        return format!("{prefix}alerts/{rest}.html");
    }
    if let Some(rest) = url.strip_prefix("/hosts/") {
        return format!("{prefix}hosts-{rest}.html");
    }
    for (route, file) in [
        ("/services", "services.html"),
        ("/secrets", "secrets.html"),
        ("/alerts", "alerts.html"),
        ("/backups", "backups.html"),
        ("/graph", "graph.html"),
        ("/diff", "diff.html"),
        ("/risques", "risques.html"),
        ("/options", "options.html"),
        ("/actions", "actions.html"),
        ("/hosts", "hosts.html"),
        ("/search", "search.html"),
    ] {
        if url == route || url.starts_with(&format!("{route}?")) {
            return format!("{prefix}{file}");
        }
    }
    if url == "/" {
        return format!("{prefix}index.html");
    }
    url.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_url_rewrites_server_routes() {
        assert_eq!(map_url("/doc/services", ""), "doc/services.html");
        assert_eq!(
            map_url("/doc/legacy-haos/README#intro", "../"),
            "../doc/legacy-haos/README.html#intro"
        );
        assert_eq!(map_url("/assets/style.css", ""), "assets/style.css");
        assert_eq!(map_url("/services", ""), "services.html");
        assert_eq!(map_url("/actions", ""), "actions.html");
        assert_eq!(map_url("/hosts/hyper", "../"), "../hosts-hyper.html");
        assert_eq!(map_url("/", "../"), "../index.html");
        assert_eq!(
            map_url("https://example.org/x", ""),
            "https://example.org/x"
        );
    }

    #[test]
    fn staticize_leaves_other_attributes_alone() {
        let html = r#"<a href="/doc/foo" data-x="href="/doc/bar"">x</a>"#;
        let out = staticize(html, 1);
        assert!(out.contains(r#"href="../doc/foo.html""#));
        assert!(out.contains(r#"data-x="href="/doc/bar""#));
    }

    #[test]
    fn staticize_rewrites_form_actions() {
        let html = r#"<form action="/search" method="get">"#;
        let out = staticize(html, 0);
        assert!(out.contains(r#"action="search.html""#));
    }
}
