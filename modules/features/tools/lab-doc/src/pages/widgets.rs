//! Petits composants partagés : pastilles d'état.

use maud::{Markup, html};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dot {
    Ok,
    Ko,
    Unknown,
}

impl Dot {
    pub fn class(self) -> &'static str {
        match self {
            Dot::Ok => "ok",
            Dot::Ko => "ko",
            Dot::Unknown => "unknown",
        }
    }

    pub fn span(self, label: &str) -> Markup {
        html! { span class=(format!("dot {}", self.class())) { (label) } }
    }
}
