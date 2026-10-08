//! Export statique (`lab-doc render --out`) : le « bundle hors ligne » du plan
//! (§5.2, item 28) — les runbooks de restauration doivent rester lisibles quand
//! hyper est mort. Les URLs absolues du serveur sont réécrites en chemins
//! relatifs pour fonctionner aussi en `file://`.

use std::error::Error;
use std::fs;
use std::path::Path;

use lab_core::facts::Facts;
use lab_core::markdown as md;

use crate::ctx::Ctx;
use crate::env::Env;
use crate::pages;
use crate::ports::CliGit;
use crate::routes::PAGES;
use crate::server;

pub fn render_site(
    env: &Env,
    docs_dir: &Path,
    facts_path: Option<&Path>,
    out: &Path,
) -> Result<(), Box<dyn Error>> {
    let docs = md::resolve_docs_dir(docs_dir);
    let facts: Option<Facts> = server::load_facts(facts_path);
    let nav = md::parse_summary(&docs);
    let git = CliGit {
        bin: env.git.clone(),
    };
    let ctx = Ctx::new(&docs, docs.parent(), &nav, facts.as_ref(), &git)
        .assets(env.assets.as_deref())
        .options(env.options_md.as_deref());

    fs::create_dir_all(out.join("assets"))?;
    fs::write(out.join("assets/style.css"), pages::style_css())?;
    fs::write(out.join("assets/app.js"), pages::app_js())?;
    if let Some(assets) = env.assets.as_deref() {
        // Copie tout le dossier d'assets (htmx, mermaid, polices) pour le hors-ligne.
        if let Ok(entries) = fs::read_dir(assets) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let target = out.join("assets").join(&name);
                if entry.path().is_file() {
                    fs::copy(entry.path(), target)?;
                }
            }
        }
    }

    // Toutes les pages statiques viennent de la même table que le serveur.
    let mut pages_written = 0usize;
    for page in PAGES {
        write_page(out, page.file, &(page.render)(&ctx), 0)?;
        pages_written += 1;
    }

    // Pages paramétriques : une par alerte et une par hôte.
    if let Some(f) = facts.as_ref() {
        for alert in &f.alerts {
            if let Some(page) = pages::alert_page(&ctx, &alert.alert) {
                write_page(out, &format!("alerts/{}.html", alert.alert), &page, 1)?;
                pages_written += 1;
            }
        }
        if let Some(page) = pages::host_page(&ctx, &f.host) {
            write_page(out, &format!("hosts-{}.html", f.host), &page, 0)?;
            pages_written += 1;
        }
    }

    for rel in md::list_markdown(&docs) {
        if rel == "SUMMARY.md" {
            continue; // TOC mdBook, pas une page de lecture
        }
        let slug = md::slug_for(&rel);
        let depth = slug.matches('/').count() + 1;
        let html = pages::doc_page(&ctx, &rel);
        write_page(out, &format!("doc/{slug}.html"), &html, depth)?;
        pages_written += 1;
    }

    eprintln!(
        "lab-doc render: {pages_written} page(s) → {}",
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
    for page in PAGES {
        if url == page.route || url.starts_with(&format!("{}?", page.route)) {
            return format!("{prefix}{}", page.file);
        }
    }
    url.to_string()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::env::Env;

    fn env() -> Env {
        Env {
            assets: None,
            systemctl: PathBuf::from("/nonexistent/systemctl"),
            prometheus_url: "http://127.0.0.1:1".to_string(),
            git: PathBuf::from("/nonexistent/git"),
            ntfy: None,
            options_md: None,
        }
    }

    #[test]
    fn render_site_writes_every_page_and_no_absolute_internal_link() {
        let dir = std::env::temp_dir().join(format!("lab-doc-render-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let docs = dir.join("docs");
        fs::create_dir_all(&docs).unwrap();
        fs::write(
            docs.join("SUMMARY.md"),
            "# Accueil\n\n- [Index](index.md)\n",
        )
        .unwrap();
        fs::write(
            docs.join("index.md"),
            "# Accueil\n\nVoir [services](services.md).\n",
        )
        .unwrap();
        fs::write(docs.join("services.md"), "# Services\n").unwrap();
        let out = dir.join("out");
        render_site(&env(), &docs, None, &out).expect("export");

        for page in PAGES {
            assert!(
                out.join(page.file).is_file(),
                "fichier manquant : {}",
                page.file
            );
        }

        let mut stack = vec![out.clone()];
        while let Some(current) = stack.pop() {
            for entry in fs::read_dir(&current).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let text = fs::read_to_string(&path).unwrap();
                for attr in ["href=\"/", "src=\"/", "action=\"/"] {
                    assert!(
                        !text.contains(attr),
                        "{attr} absolu restant dans {}",
                        path.display()
                    );
                }
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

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
        assert_eq!(map_url("/risques?statut=fait", ""), "risques.html");
        assert_eq!(
            map_url("https://example.org/x", ""),
            "https://example.org/x"
        );
    }

    #[test]
    fn map_url_covers_every_page_of_the_table() {
        for page in PAGES {
            assert_eq!(map_url(page.route, ""), page.file, "route {}", page.route);
        }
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
