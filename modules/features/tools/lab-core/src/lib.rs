//! Types partagés entre le CLI `homelab-tools` et le serveur `lab-doc` :
//! lecture des faits (`/etc/homelab/facts.json`, cf. `modules/features/tools/lab-facts.nix`)
//! et rendu du markdown de `docs/`.
//!
//! Règle du plan `docs/lab-doc-plan.md` : le markdown de `docs/` reste la
//! source de vérité de la prose ; ces types ne font que la refléter.

pub mod diff;
pub mod facts;
pub mod markdown;
pub mod search;
