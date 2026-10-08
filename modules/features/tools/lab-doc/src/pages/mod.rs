//! Templates maud : chaque balise est vérifiée à la compilation (une balise
//! non fermée casse le build), et les interpolations sont échappées.
//!
//! Une page est une fonction pure d'un `Ctx` : elle ne sait pas d'où vient
//! l'état (serveur ou bundle hors ligne), et ne peut appeler un effet de bord
//! que si `Ctx.live` existe.

mod actions;
mod alerts;
mod backups;
mod diff;
mod doc;
mod graph;
mod hosts;
mod icons;
mod index;
mod layout;
mod options;
mod risques;
mod search;
mod secrets;
mod services;
mod widgets;

pub use actions::{action_result, actions_page};
pub use alerts::{alert_page, alerts_page};
pub use backups::backups_page;
pub use diff::diff_page;
pub use doc::{doc_page, not_found};
pub use graph::graph_page;
pub use hosts::{host_page, hosts_page};
pub use icons::Icon;
pub use index::index;
pub use layout::{Page, app_js, layout, style_css};
pub use options::options_page;
pub use risques::risk_page;
pub use search::{search_fragment, search_page};
pub use secrets::secrets_page;
pub use services::{services_fragment, services_page};
pub use widgets::Dot;

#[cfg(test)]
pub(crate) mod testing {
    use std::path::Path;
    use std::time::Duration;

    use lab_core::facts::Facts;
    use lab_core::markdown::Nav;

    use crate::ctx::{Ctx, Live};
    use crate::ports::NoopNotify;
    use crate::ports::fakes::{NOOP_GIT, NoopAuditor, NoopProbe, NoopSystemCtl};
    use crate::session::{Cooldowns, Sessions};

    pub struct Ports {
        pub systemctl: NoopSystemCtl,
        pub probe: NoopProbe,
        pub notify: NoopNotify,
        pub auditor: NoopAuditor,
        pub sessions: Sessions,
        pub cooldowns: Cooldowns,
    }

    impl Ports {
        pub fn new() -> Self {
            Self {
                systemctl: NoopSystemCtl,
                probe: NoopProbe,
                notify: NoopNotify,
                auditor: NoopAuditor,
                sessions: Sessions::default(),
                cooldowns: Cooldowns::new(Duration::from_secs(60)),
            }
        }

        pub fn live(&self) -> Live<'_> {
            Live {
                systemctl: &self.systemctl,
                probe: &self.probe,
                notify: &self.notify,
                auditor: &self.auditor,
                sessions: &self.sessions,
                cooldowns: &self.cooldowns,
            }
        }
    }

    pub fn ctx<'a>(facts: Option<&'a Facts>, nav: &'a Nav) -> Ctx<'a> {
        Ctx::new(Path::new("."), None, nav, facts, &NOOP_GIT)
    }
}
