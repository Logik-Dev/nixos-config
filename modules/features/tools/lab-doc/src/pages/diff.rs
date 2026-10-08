//! Page `/diff` : changements de config entre la génération précédente et
//! l'active, à partir des `facts.json`.

use maud::html;

use super::layout::{Page, layout};
use crate::ctx::Ctx;

pub fn diff_page(ctx: &Ctx) -> String {
    let content = match (ctx.facts_opt(), ctx.previous()) {
        (Some(current), Some((label, previous))) if current.schema == previous.schema => {
            let facts_diff = lab_core::diff::diff(previous, current);
            html! {
                h1.page-title { "Diff de générations" }
                p.page-sub {
                    "Changements de config entre " code { (label) }
                    " et la génération active (" code { "facts.json" } ") — ce que " code { "nix store diff-closures" }
                    " ne voit pas."
                }
                @if facts_diff.is_empty() {
                    div.empty-state { "Aucun changement de config entre les deux générations." }
                } @else {
                    ul {
                        @for line in facts_diff.lines() {
                            li { code { (line) } }
                        }
                    }
                }
            }
        }
        (Some(current), Some((_, previous))) => html! {
            h1.page-title { "Diff de générations" }
            div.empty-state {
                "Schémas de faits incompatibles (" code { (previous.schema) } " → " code { (current.schema) }
                ") : diff interrompu pour ne pas mentir."
            }
        },
        _ => html! {
            h1.page-title { "Diff de générations" }
            div.empty-state {
                "Indisponible ici : pas de générations NixOS (ou pas de facts.json dans la précédente)."
            }
        },
    };
    layout(
        Page::new("Diff")
            .active("/diff")
            .crumb("Le lab", None)
            .crumb("Diff", None),
        ctx.nav,
        content,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use lab_core::facts::Facts;
    use lab_core::markdown::Nav;

    use crate::pages::testing::ctx;

    #[test]
    fn diff_page_refuses_schema_mismatch() {
        let profiles = std::env::temp_dir().join(format!("lab-doc-diff-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&profiles);
        for (number, schema) in [(1u64, 2u32), (2, 1)] {
            let etc = profiles
                .join(format!("system-{number}-link"))
                .join("etc/homelab");
            std::fs::create_dir_all(&etc).unwrap();
            std::fs::write(
                etc.join("facts.json"),
                format!(r#"{{"schema":{schema},"host":"hyper"}}"#),
            )
            .unwrap();
        }
        let current = Facts::from_json(r#"{"schema":1,"host":"hyper"}"#).expect("facts");
        let nav = Nav::default();
        let page = diff_page(&ctx(Some(&current), &nav).previous_dir(&profiles));
        assert!(page.contains("Schémas de faits incompatibles"));
        let _ = std::fs::remove_dir_all(&profiles);
    }

    #[test]
    fn diff_page_is_unavailable_without_generations() {
        let current = Facts::from_json(r#"{"schema":1,"host":"hyper"}"#).expect("facts");
        let nav = Nav::default();
        let empty = std::env::temp_dir().join(format!("lab-doc-diff-vide-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&empty);
        std::fs::create_dir_all(&empty).unwrap();
        let page = diff_page(&ctx(Some(&current), &nav).previous_dir(&empty));
        assert!(page.contains("Indisponible ici"));
        let _ = std::fs::remove_dir_all(&empty);
    }
}
