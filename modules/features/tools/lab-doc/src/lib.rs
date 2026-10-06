//! Serveur `lab-doc` : rendu du markdown de `docs/` croisé avec les faits.

use std::error::Error;
use std::path::Path;

/// Sert le site sur `host:port`. `docs_dir` est la racine du dépôt (ou son
/// sous-dossier `docs/`).
pub fn serve(
    host: &str,
    port: u16,
    docs_dir: &Path,
    facts: Option<&Path>,
) -> Result<(), Box<dyn Error>> {
    let server = tiny_http::Server::http((host, port))
        .map_err(|err| format!("bind {host}:{port} : {err}"))?;
    eprintln!(
        "lab-doc: docs={} facts={} → http://{host}:{port}",
        docs_dir.display(),
        facts.map_or_else(|| "<aucun>".to_string(), |p| p.display().to_string()),
    );

    for request in server.incoming_requests() {
        let _ = request.respond(tiny_http::Response::from_string(
            "lab-doc : en construction\n",
        ));
    }
    Ok(())
}
