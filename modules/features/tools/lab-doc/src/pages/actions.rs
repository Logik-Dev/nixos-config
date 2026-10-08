//! Page `/actions` : l'allowlist `lab.actions` (phase 6) affiche l'état réel
//! des unités et, pour les actions directes, un bouton qui déclenche le
//! `systemctl start` autorisé par la règle polkit générée.

use std::collections::BTreeMap;

use lab_core::facts::Facts;
use maud::{Markup, html};

use super::layout::{Page, layout};
use super::widgets::Dot;
use crate::ctx::Ctx;
use crate::status::{ActiveState, UnitState};

pub fn actions_page(ctx: &Ctx) -> String {
    let content = ctx.with_facts(|f| {
        html! {
            h1.page-title { "Actions" }
            p.page-sub {
                "Allowlist " code { "lab.actions" } " : chaque action correspond exactement à une unité systemd, "
                "déclarée en Nix et vérifiée par " code { "nix flake check" } ". Le démarrage est journalisé "
                "(journald + ntfy), limité à un déclenchement par minute, et les unités sensibles demandent une "
                "confirmation. L'ensemble de ces unités est exactement le pouvoir de l'interface : ni paramètre, "
                "ni endpoint générique."
            }
            @if f.actions.is_empty() {
                div.empty-state { "Aucune action déclarée sur cet hôte." }
            } @else {
                div hx-headers=[ctx.csrf.map(|token| format!("{{\"X-CSRF-Token\":\"{token}\"}}"))] {
                    (actions_table(f, ctx.unit_states(), ctx.csrf.is_some()))
                }
            }
        }
    });
    layout(
        Page::new("Actions")
            .active("/actions")
            .crumb("Le lab", None)
            .crumb("Actions", None),
        ctx.nav,
        content,
    )
}

/// `live` = page servie par le serveur (jeton CSRF présent) : le bundle
/// statique affiche l'allowlist mais aucun bouton — l'exécution n'existe que
/// sur l'hôte.
fn actions_table(f: &Facts, states: &BTreeMap<String, UnitState>, live: bool) -> Markup {
    html! {
        div.table-wrap {
            table {
                thead {
                    tr {
                        th { "Action" }
                        th { "Unité" }
                        th { "État" }
                        th { "Confirmation" }
                        th { "Description" }
                        th { "Déclencher" }
                    }
                }
                tbody {
                    @for (name, action) in &f.actions {
                        tr id=(format!("action-{name}")) {
                            td { code { (name) } }
                            td { code { (action.unit) } }
                            td {
                                @match states.get(name) {
                                    Some(state) => (unit_state_badge(state)),
                                    None => (unit_state_badge(&UnitState::default())),
                                }
                            }
                            td {
                                @if action.confirm {
                                    span.badge.warn { "requise" }
                                } @else {
                                    span.badge { "directe" }
                                }
                            }
                            td { (action.description) }
                            td {
                                @if live {
                                    button.btn hx-post=(format!("/actions/{name}"))
                                           hx-target=(format!("#result-{name}"))
                                           hx-swap="innerHTML"
                                           hx-confirm=[action.confirm.then(|| format!("Démarrer {} ?", action.unit))]
                                           hx-vals=[action.confirm.then(|| "{\"confirm\":\"oui\"}".to_string())] {
                                        "Démarrer"
                                    }
                                    span #(format!("result-{name}")) aria-live="polite" {}
                                } @else {
                                    "—"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// État brut d'une unité : contrairement aux pastilles de `/services`, on
/// affiche `ActiveState`/`SubState` tels quels — une unité oneshot est
/// `activating` pendant son exécution.
fn unit_state_badge(state: &UnitState) -> Markup {
    match state {
        UnitState::Unknown => Dot::Unknown.span("inconnu"),
        UnitState::Known { active, sub } => {
            let dot = match active {
                ActiveState::Active => Dot::Ok,
                ActiveState::Failed => Dot::Ko,
                _ => Dot::Unknown,
            };
            html! { span class=(format!("dot {}", dot.class())) { (active.label()) " (" (sub) ")" } }
        }
    }
}

/// Fragment de résultat d'une action, échangé par htmx dans `#result-<nom>`.
pub fn action_result(kind: Dot, message: &str) -> String {
    html! { span class=(format!("dot {}", kind.class())) { (message) } }.into_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::testing::{Ports, ctx};

    fn facts_with_actions() -> Facts {
        Facts::from_json(
            r#"{
              "schema": 1,
              "host": "hyper",
              "actions": {
                "musique-prepare": {"unit": "musique-prepare.service", "confirm": false, "description": "Prépare."},
                "gmail-cleanup": {"unit": "gmail-cleanup.service", "confirm": true, "description": "Nettoie."}
              }
            }"#,
        )
        .expect("facts de test")
    }

    #[test]
    fn action_result_escapes_messages() {
        let out = action_result(Dot::Ko, "<script>alert(1)</script>");
        assert!(out.contains("&lt;script&gt;"));
        assert!(!out.contains("<script>"));
    }

    #[test]
    fn actions_page_confirms_sensitive_actions_and_is_read_only_offline() {
        let facts = facts_with_actions();
        let nav = lab_core::markdown::Nav::default();
        let ports = Ports::new();
        let live = ports.live();
        let live_ctx = ctx(Some(&facts), &nav).live(Some(&live)).csrf(Some("tok"));
        let page = actions_page(&live_ctx);
        assert!(page.contains("hx-post=\"/actions/musique-prepare\""));
        assert!(page.contains("hx-post=\"/actions/gmail-cleanup\""));
        assert!(page.contains("X-CSRF-Token"));
        // Une seule des deux actions est confirmée.
        assert_eq!(page.matches("hx-confirm").count(), 1);
        assert_eq!(page.matches("hx-vals").count(), 1);
        // Bundle statique : l'allowlist est visible, aucun bouton.
        let offline = actions_page(&ctx(Some(&facts), &nav));
        assert!(!offline.contains("hx-post"));
        assert!(offline.contains("musique-prepare.service"));
    }
}
