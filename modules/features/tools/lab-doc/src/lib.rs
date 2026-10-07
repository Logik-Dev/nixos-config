//! Serveur `lab-doc` : rendu du markdown de `docs/` croisé avec les faits.

pub mod audit;
pub mod diffcmd;
pub mod find;
pub mod graph;
pub mod pages;
pub mod render;
pub mod secrets;
pub mod server;
pub mod status;

pub use server::run as serve;
