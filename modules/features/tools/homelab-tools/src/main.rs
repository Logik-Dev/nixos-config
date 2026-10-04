use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "homelab-tools",
    version,
    about = "Outils du homelab",
    arg_required_else_help = true
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Farmer freeleech : Torznab -> qBittorrent, catégorie `freeleech`
    #[command(name = "freeleech-farmer")]
    FreeleechFarmer {
        /// Liste ce qui serait ajouté, sans rien modifier côté qBittorrent
        #[arg(long)]
        dry_run: bool,
    },
    /// Publie des notifications ntfy et rejoue le spool (remplace le bash de _ntfy.nix)
    #[command(name = "ntfy")]
    Ntfy {
        #[command(subcommand)]
        command: NtfyCommand,
    },
    /// Purge les seeds classique préparés (ratio ou âge) — remplace le bash de musique-import.nix
    #[command(name = "classique-reaper")]
    ClassiqueReaper,
}

#[derive(Subcommand)]
enum NtfyCommand {
    /// Publie une notification ; le corps arrive sur stdin, spoolé si ntfy est injoignable
    Publish {
        #[arg(long)]
        topic: String,
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "")]
        tags: String,
        #[arg(long, default_value = "default")]
        priority: String,
        /// URL ouverte au tap ; à défaut, NTFY_CLICK
        #[arg(long)]
        click: Option<String>,
        /// Boutons d'action ntfy ; à défaut, NTFY_ACTIONS
        #[arg(long)]
        actions: Option<String>,
    },
    /// Rejoue le spool et publie les métriques de profondeur (dead-man)
    Drain,
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Command::FreeleechFarmer { dry_run } => {
            if let Err(err) = homelab_tools::freeleech::run_from_env(dry_run) {
                eprintln!("[freeleech-farmer] ERROR: {err}");
                std::process::exit(1);
            }
        }
        Command::Ntfy { command } => match command {
            NtfyCommand::Publish {
                topic,
                title,
                tags,
                priority,
                click,
                actions,
            } => {
                let mut stdin = std::io::stdin().lock();
                let body = homelab_tools::ntfy::publish::read_body(&mut stdin);
                homelab_tools::ntfy::publish::run_from_env(homelab_tools::ntfy::publish::Request {
                    topic,
                    title,
                    tags,
                    priority,
                    click,
                    actions,
                    body,
                });
            }
            NtfyCommand::Drain => {
                if let Err(err) = homelab_tools::ntfy::drain_from_env() {
                    eprintln!("[ntfy] ERROR: {err}");
                    std::process::exit(1);
                }
            }
        },
        Command::ClassiqueReaper => {
            if let Err(err) = homelab_tools::classique::reaper::run_from_env() {
                eprintln!("[classique-reaper] ERROR: {err}");
                std::process::exit(1);
            }
        }
    }
}
