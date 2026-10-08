//! `lab-doc` — documentation dérivée du flake (cf. `docs/lab-doc-plan.md`).
//!
//! Le markdown de `docs/` reste la source de vérité de la prose : le serveur
//! ne fait que le rendre, croisé avec les faits (`/etc/homelab/facts.json`)
//! produits par Nix.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "lab-doc", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Sert le site localement (htmx, fragments, recherche).
    Serve {
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, default_value_t = 3010)]
        port: u16,
        /// Racine du dépôt ou de son dossier docs (env : `LAB_DOC_DOCS_DIR`).
        #[arg(long, env = "LAB_DOC_DOCS_DIR")]
        docs_dir: PathBuf,
        /// Fichier de faits à croiser (env : `LAB_DOC_FACTS`).
        #[arg(long, env = "LAB_DOC_FACTS")]
        facts: Option<PathBuf>,
    },
    /// Exporte le site en statique dans un dossier (« bundle » hors ligne).
    Render {
        #[arg(long)]
        out: PathBuf,
        #[arg(long, env = "LAB_DOC_DOCS_DIR")]
        docs_dir: PathBuf,
        #[arg(long, env = "LAB_DOC_FACTS")]
        facts: Option<PathBuf>,
    },
    /// Cherche dans la prose et les faits (« où est X ? »).
    Find {
        #[arg(long, env = "LAB_DOC_DOCS_DIR")]
        docs_dir: PathBuf,
        #[arg(long, env = "LAB_DOC_FACTS")]
        facts: Option<PathBuf>,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        /// Termes de recherche (joints par des espaces).
        query: Vec<String>,
    },
    /// Compare deux facts.json (changelog de génération).
    Diff { old: PathBuf, new: PathBuf },
}

fn main() {
    let cli = Cli::parse();
    let env = lab_doc::env::Env::from_environment();
    match cli.command {
        Command::Serve {
            host,
            port,
            docs_dir,
            facts,
        } => {
            if let Err(err) = lab_doc::serve(&env, &host, port, &docs_dir, facts.as_deref()) {
                eprintln!("lab-doc: {err}");
                std::process::exit(1);
            }
        }
        Command::Render {
            out,
            docs_dir,
            facts,
        } => {
            if let Err(err) = lab_doc::render::render_site(&env, &docs_dir, facts.as_deref(), &out)
            {
                eprintln!("lab-doc render: {err}");
                std::process::exit(1);
            }
        }
        Command::Find {
            docs_dir,
            facts,
            limit,
            query,
        } => {
            if let Err(err) =
                lab_doc::find::run(&docs_dir, facts.as_deref(), &query.join(" "), limit)
            {
                eprintln!("lab-doc find: {err}");
                std::process::exit(1);
            }
        }
        Command::Diff { old, new } => {
            if let Err(err) = lab_doc::diffcmd::run(&old, &new) {
                eprintln!("lab-doc diff: {err}");
                std::process::exit(1);
            }
        }
    }
}
