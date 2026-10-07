//! `lab-doc find` — recherche unifiée en CLI, réutilisable dans les runbooks
//! et l'on-call (« où est X ? ») : prose de `docs/` **et** faits.

use std::error::Error;
use std::path::Path;

use lab_core::markdown as md;
use lab_core::search;

use crate::server;

pub fn run(
    docs_dir: &Path,
    facts_path: Option<&Path>,
    query: &str,
    limit: usize,
) -> Result<(), Box<dyn Error>> {
    let docs = md::resolve_docs_dir(docs_dir);
    let facts = server::load_facts(facts_path);
    let doc_hits = search::search(&docs, query);
    let fact_hits = facts
        .as_ref()
        .map(|facts| search::search_facts(facts, query))
        .unwrap_or_default();

    if doc_hits.is_empty() && fact_hits.is_empty() {
        println!("aucun résultat pour « {query} »");
        return Ok(());
    }

    for hit in fact_hits.iter().take(limit) {
        println!(
            "{:<8} {:<24} {}  → {}",
            hit.kind, hit.title, hit.detail, hit.href
        );
    }
    for hit in doc_hits.iter().take(limit) {
        println!("{:<8} {:<24} {}", "doc", hit.slug, hit.snippet);
    }
    Ok(())
}
