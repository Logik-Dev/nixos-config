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
    }
}
