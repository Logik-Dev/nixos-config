//! Rendu et navigation du markdown de `docs/`.
//!
//! Le markdown reste la source de vérité : ici on ne fait que le lire, le
//! convertir en HTML (pulldown-cmark) et réécrire les liens internes
//! `foo.md#ancre` vers les routes du serveur (`/doc/foo#ancre`).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, TagEnd, html};

/// Accepte une racine de dépôt (qui contient `docs/`) ou directement le
/// dossier `docs/`.
pub fn resolve_docs_dir(dir: &Path) -> PathBuf {
    let nested = dir.join("docs");
    if nested.join("SUMMARY.md").is_file() {
        nested
    } else {
        dir.to_path_buf()
    }
}

/// Tous les `.md` sous `docs/`, en chemins relatifs séparés par `/`.
pub fn list_markdown(docs: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![docs.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else if name.ends_with(".md")
                && let Ok(rel) = path.strip_prefix(docs)
            {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

/// `services.md` → `services`, `legacy-haos/README.md` → `legacy-haos/README`.
pub fn slug_for(rel: &str) -> String {
    rel.strip_suffix(".md").unwrap_or(rel).to_string()
}

/// Canonicalise un slug d'URL : composants `[A-Za-z0-9._-]`, pas de `..`, et
/// le fichier doit exister sous `docs/`. Retourne le chemin relatif.
pub fn canonical_slug(docs: &Path, slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    for comp in slug.split('/') {
        if comp.is_empty() || comp == "." || comp == ".." {
            return None;
        }
        if !comp
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return None;
        }
    }
    let rel = if slug.ends_with(".md") {
        slug.to_string()
    } else {
        format!("{slug}.md")
    };
    let full = docs.join(&rel);
    if full.is_file() { Some(rel) } else { None }
}

/// Titre d'une page : premier `# `, sinon le nom de fichier.
pub fn page_title(text: &str, rel: &str) -> String {
    text.lines()
        .find_map(|line| line.strip_prefix("# "))
        .map(|t| t.split(" {#").next().unwrap_or(t).trim().to_string())
        .unwrap_or_else(|| {
            Path::new(rel)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| rel.to_string())
        })
}

/// Options de rendu communes à `render` et `render_str`.
fn render_options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_SMART_PUNCTUATION
}

/// Entrée du sommaire « Sur cette page » (titres h2/h3 avec id généré).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TocEntry {
    pub level: u8,
    pub id: String,
    pub title: String,
}

/// Convertit le markdown d'une page en HTML, liens internes réécrits, avec le
/// sommaire des sections. Les titres sans `{#id}` reçoivent un id slugifié
/// (unicité par page) : les ancres restent stables pour le sommaire, les
/// permaliens et les liens croisés.
pub fn render_with_toc(docs: &Path, rel: &str) -> Option<(String, Vec<TocEntry>)> {
    let text = fs::read_to_string(docs.join(rel)).ok()?;
    let events: Vec<Event> = Parser::new_ext(&text, render_options())
        .map(|event| rewrite_link(docs, rel, event))
        .collect();
    let (events, toc) = with_heading_ids(events);
    let mut out = String::new();
    html::push_html(&mut out, events.into_iter());
    Some((out, toc))
}

/// Convertit le markdown d'une page en HTML, liens internes réécrits.
pub fn render(docs: &Path, rel: &str) -> Option<String> {
    render_with_toc(docs, rel).map(|(html, _)| html)
}

/// Rend du markdown « libre » (sans réécriture de liens) : pages générées
/// (référence des options), extraits.
pub fn render_str(text: &str) -> String {
    let mut out = String::new();
    html::push_html(&mut out, Parser::new_ext(text, render_options()));
    out
}

/// Ajoute un id aux titres qui n'en ont pas et extrait le sommaire (h2/h3).
/// Les `{#id}` explicites sont conservés tels quels : `docs-coverage` les
/// vérifie, on ne peut pas les réécrire.
fn with_heading_ids<'a>(events: Vec<Event<'a>>) -> (Vec<Event<'a>>, Vec<TocEntry>) {
    let mut out = Vec::with_capacity(events.len());
    let mut toc = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    let mut index = 0;
    while index < events.len() {
        match &events[index] {
            Event::Start(Tag::Heading {
                level,
                id,
                classes,
                attrs,
            }) => {
                let mut end = index + 1;
                let mut text = String::new();
                while end < events.len() {
                    match &events[end] {
                        Event::End(TagEnd::Heading(_)) => break,
                        Event::Text(part) | Event::Code(part) => text.push_str(part),
                        Event::SoftBreak | Event::HardBreak => text.push(' '),
                        _ => {}
                    }
                    end += 1;
                }
                let title = collapse_whitespace(&text);
                let slug = unique_slug(&title, id.as_deref(), &mut used);
                let level_number = heading_level_number(*level);
                if matches!(level_number, 2 | 3) {
                    toc.push(TocEntry {
                        level: level_number,
                        id: slug.clone(),
                        title,
                    });
                }
                out.push(Event::Start(Tag::Heading {
                    level: *level,
                    id: Some(CowStr::from(slug)),
                    classes: classes.clone(),
                    attrs: attrs.clone(),
                }));
                out.extend(events[index + 1..=end].iter().cloned());
                index = end + 1;
            }
            event => {
                out.push(event.clone());
                index += 1;
            }
        }
    }
    (out, toc)
}

fn heading_level_number(level: pulldown_cmark::HeadingLevel) -> u8 {
    match level {
        pulldown_cmark::HeadingLevel::H1 => 1,
        pulldown_cmark::HeadingLevel::H2 => 2,
        pulldown_cmark::HeadingLevel::H3 => 3,
        pulldown_cmark::HeadingLevel::H4 => 4,
        pulldown_cmark::HeadingLevel::H5 => 5,
        pulldown_cmark::HeadingLevel::H6 => 6,
    }
}

/// Id de titre : `{#id}` s'il existe (marqué comme utilisé), sinon un slug
/// ASCII (`É` → `e`) unique — `titre`, `titre-1`, `titre-2`…
fn unique_slug(title: &str, explicit: Option<&str>, used: &mut HashSet<String>) -> String {
    if let Some(id) = explicit.filter(|id| !id.is_empty()) {
        used.insert(id.to_string());
        return id.to_string();
    }
    let base = slugify(title);
    let mut candidate = base.clone();
    let mut counter = 1;
    while !used.insert(candidate.clone()) {
        candidate = format!("{base}-{counter}");
        counter += 1;
    }
    candidate
}

/// Slug façon GitHub : accents repliés, minuscules, tout le reste en `-`.
fn slugify(title: &str) -> String {
    let folded = crate::search::fold(title);
    let mut out = String::with_capacity(folded.len());
    let mut pending_dash = false;
    for ch in folded.chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_dash && !out.is_empty() {
                out.push('-');
            }
            pending_dash = false;
            out.push(ch);
        } else {
            pending_dash = true;
        }
    }
    if out.is_empty() {
        "section".to_string()
    } else {
        out
    }
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn rewrite_link<'a>(docs: &Path, rel: &str, event: Event<'a>) -> Event<'a> {
    if let Event::Start(Tag::Link {
        link_type,
        dest_url,
        title,
        id,
    }) = event
    {
        let rewritten = rewrite_dest(docs, rel, &dest_url)
            .map(CowStr::from)
            .unwrap_or(dest_url);
        Event::Start(Tag::Link {
            link_type,
            dest_url: rewritten,
            title,
            id,
        })
    } else {
        event
    }
}

/// `foo.md#ancre` relatif à la page → `/doc/foo#ancre`. `None` = inchangé
/// (lien externe, ancre locale, ou cible hors de `docs/`).
fn rewrite_dest(docs: &Path, rel: &str, dest: &str) -> Option<String> {
    if dest.starts_with("http://")
        || dest.starts_with("https://")
        || dest.starts_with("mailto:")
        || dest.starts_with('#')
        || dest.is_empty()
    {
        return None;
    }
    let (path_part, anchor) = match dest.split_once('#') {
        Some((p, a)) => (p, Some(a)),
        None => (dest, None),
    };
    if path_part.is_empty() {
        return None;
    }
    let base = Path::new(rel).parent().unwrap_or(Path::new(""));
    let resolved = normalize_join(base, path_part);
    let candidate = docs.join(&resolved);
    let full = if candidate.is_file() {
        candidate
    } else {
        let with_md = docs.join(format!("{resolved}.md"));
        if with_md.is_file() {
            with_md
        } else {
            return None;
        }
    };
    let rel_target = full
        .strip_prefix(docs)
        .ok()?
        .to_string_lossy()
        .replace('\\', "/");
    let slug = slug_for(&rel_target);
    Some(match anchor {
        Some(a) => format!("/doc/{slug}#{a}"),
        None => format!("/doc/{slug}"),
    })
}

/// Normalise `base/rel` avec `.` et `..`, sans toucher au disque.
fn normalize_join(base: &Path, rel: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let base = base.to_string_lossy().into_owned();
    for comp in base.split('/').chain(rel.split('/')) {
        match comp {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

/// Entrée du menu latéral (issue de `SUMMARY.md`).
#[derive(Debug, Clone)]
pub struct NavItem {
    pub title: String,
    pub slug: String,
}

/// Section du menu latéral (les entrées avant tout titre sont dans
/// `sections[0].title == None`).
#[derive(Debug, Clone)]
pub struct NavSection {
    pub title: Option<String>,
    pub items: Vec<NavItem>,
}

#[derive(Debug, Clone, Default)]
pub struct Nav {
    pub sections: Vec<NavSection>,
}

impl Nav {
    pub fn items(&self) -> impl Iterator<Item = &NavItem> {
        self.sections.iter().flat_map(|s| s.items.iter())
    }
}

/// Parse `SUMMARY.md` : sections (`# Titre`) et liens `[Titre](cible.md)`.
/// C'est la TOC unique partagée avec mdBook (cf. plan).
pub fn parse_summary(docs: &Path) -> Nav {
    let text = fs::read_to_string(docs.join("SUMMARY.md")).unwrap_or_default();
    let mut nav = Nav::default();
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(title) = trimmed
            .strip_prefix("# ")
            .or_else(|| trimmed.strip_prefix("## "))
        {
            nav.sections.push(NavSection {
                title: Some(title.trim().to_string()),
                items: Vec::new(),
            });
            continue;
        }
        let Some((title, target)) = parse_link(trimmed) else {
            continue;
        };
        if nav.sections.is_empty() {
            nav.sections.push(NavSection {
                title: None,
                items: Vec::new(),
            });
        }
        nav.sections
            .last_mut()
            .expect("section créée juste au-dessus")
            .items
            .push(NavItem {
                title,
                slug: slug_for(&target),
            });
    }
    nav
}

/// `- [Titre](cible.md#ancre)` → `(Titre, cible.md)`. Ignore les liens
/// externes et les entrées sans cible locale.
fn parse_link(line: &str) -> Option<(String, String)> {
    let start = line.find("](")?;
    let end = start + 2 + line[start + 2..].find(')')?;
    let title = line[..start]
        .trim_start_matches('-')
        .trim()
        .trim_start_matches('[')
        .trim()
        .to_string();
    let target = line[start + 2..end].trim();
    let target = target.split('#').next().unwrap_or(target).trim();
    if target.is_empty() || target.starts_with("http") || !target.ends_with(".md") {
        return None;
    }
    Some((title, target.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Fixture jetable dans le dossier temporaire système (pas de crate en
    /// plus : `tempdir` serait une dépendance pour trois tests).
    fn fixture(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lab-core-md-{}-{name}", std::process::id()));
        let docs = dir.join("docs");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(docs.join("legacy-haos")).unwrap();
        fs::write(
            docs.join("SUMMARY.md"),
            "# Accueil\n\n- [Index](index.md)\n\n# Plans\n\n- [Vieux](legacy-haos/README.md)\n",
        )
        .unwrap();
        fs::write(docs.join("index.md"), "# Accueil\n\nVoir [le vieux](legacy-haos/README.md#intro) et [services](services.md).\n").unwrap();
        fs::write(
            docs.join("services.md"),
            "# Services\n\n## Jellyfin {#jellyfin}\n",
        )
        .unwrap();
        fs::write(
            docs.join("legacy-haos/README.md"),
            "# Archive\n\n## Intro {#intro}\n",
        )
        .unwrap();
        docs
    }

    #[test]
    fn summary_parses_sections_and_slugs() {
        let docs = fixture("summary");
        let nav = parse_summary(&docs);
        assert_eq!(nav.sections.len(), 2);
        assert_eq!(nav.sections[0].title.as_deref(), Some("Accueil"));
        assert_eq!(nav.sections[1].items[0].slug, "legacy-haos/README");
    }

    #[test]
    fn canonical_slug_rejects_traversal_and_accepts_nested() {
        let docs = fixture("slug");
        assert!(canonical_slug(&docs, "../../etc/passwd").is_none());
        assert!(canonical_slug(&docs, "nope").is_none());
        assert_eq!(
            canonical_slug(&docs, "legacy-haos/README").as_deref(),
            Some("legacy-haos/README.md")
        );
        assert_eq!(
            canonical_slug(&docs, "services.md").as_deref(),
            Some("services.md")
        );
    }

    #[test]
    fn render_rewrites_internal_links_and_keeps_anchors() {
        let docs = fixture("render");
        let html = render(&docs, "index.md").expect("rendu");
        assert!(html.contains("href=\"/doc/legacy-haos/README#intro\""));
        assert!(html.contains("href=\"/doc/services\""));
    }

    #[test]
    fn render_supports_explicit_heading_anchors() {
        let docs = fixture("anchors");
        let html = render(&docs, "services.md").expect("rendu");
        assert!(html.contains("id=\"jellyfin\""));
    }

    #[test]
    fn title_strips_explicit_anchor() {
        let docs = fixture("title");
        let text = fs::read_to_string(docs.join("services.md")).unwrap();
        assert_eq!(page_title(&text, "services.md"), "Services");
    }

    #[test]
    fn heading_ids_are_generated_unique_and_accent_folded() {
        let docs = fixture("toc");
        fs::write(
            docs.join("toc.md"),
            "# Titre\n\n## Mise à jour\n\n## Mise à jour\n\n### Détails {#details-fixes}\n\n#### Hors sommaire\n",
        )
        .unwrap();
        let (html, toc) = render_with_toc(&docs, "toc.md").expect("rendu");
        assert!(html.contains("id=\"mise-a-jour\""));
        assert!(html.contains("id=\"mise-a-jour-1\""));
        assert!(html.contains("id=\"details-fixes\""));
        assert!(html.contains("id=\"hors-sommaire\""));
        assert_eq!(toc.len(), 3);
        assert_eq!(toc[0].level, 2);
        assert_eq!(toc[0].id, "mise-a-jour");
        assert_eq!(toc[0].title, "Mise à jour");
        assert_eq!(toc[2].level, 3);
        assert_eq!(toc[2].id, "details-fixes");
    }

    #[test]
    fn render_keeps_explicit_anchor_untouched() {
        let docs = fixture("explicit");
        let (html, toc) = render_with_toc(&docs, "services.md").expect("rendu");
        assert!(html.contains("id=\"jellyfin\""));
        assert_eq!(toc[0].id, "jellyfin");
    }

    #[test]
    fn render_plain_has_no_toc_and_still_renders() {
        let docs = fixture("plain");
        let html = render(&docs, "services.md").expect("rendu");
        assert!(html.contains("id=\"jellyfin\""));
    }
}
