//! Serveur `lab-doc` : rendu du markdown de `docs/` croisé avec les faits.

pub mod actions;
pub mod audit;
pub mod ctx;
pub mod diffcmd;
pub mod env;
pub mod find;
pub mod graph;
pub mod http;
pub mod pages;
pub mod ports;
pub mod render;
pub mod routes;
pub mod secrets;
pub mod server;
pub mod session;
pub mod status;

pub use server::run as serve;
