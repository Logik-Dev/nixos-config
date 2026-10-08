//! Pipeline des actions (phase 6) : une chaîne unique — CSRF, allowlist,
//! confirmation, cooldown, systemctl — dont l'issue passe par un seul
//! `finish` (audit + ntfy + réponse). L'ordre des contrôles est dans `run`,
//! et `systemctl start` n'existe que sur le dernier maillon.

use std::io::Cursor;

use tiny_http::Response;

use crate::ctx::{Ctx, Live};
use crate::http::{form_param, percent_decode};
use crate::pages::{self, Dot};
use crate::ports::StartError;

type Resp = Response<Cursor<Vec<u8>>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionName(String);

impl ActionName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ActionName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug)]
pub struct Outcome {
    pub name: ActionName,
    pub unit: String,
    pub message: String,
}

#[derive(Debug)]
pub enum Refusal {
    Method,
    Csrf(ActionName),
    FactsMissing(ActionName),
    Unknown(ActionName),
    ConfirmationRequired {
        name: ActionName,
        unit: String,
    },
    Cooldown {
        name: ActionName,
        unit: String,
        wait: u64,
    },
    SystemctlRefused {
        name: ActionName,
        unit: String,
        detail: String,
    },
    SystemctlError {
        name: ActionName,
        unit: String,
        detail: String,
    },
}

impl Refusal {
    /// La table des codes HTTP, à un seul endroit.
    pub fn status(&self) -> u16 {
        match self {
            Refusal::Method => 405,
            Refusal::Csrf(_) => 403,
            Refusal::FactsMissing(_) => 503,
            Refusal::Unknown(_) => 404,
            Refusal::ConfirmationRequired { .. } => 422,
            Refusal::Cooldown { .. } => 429,
            Refusal::SystemctlRefused { .. } => 502,
            Refusal::SystemctlError { .. } => 500,
        }
    }

    /// Classe de pastille : un refus est « ko », un cooldown « unknown ».
    pub fn dot(&self) -> Dot {
        match self {
            Refusal::Cooldown { .. } => Dot::Unknown,
            _ => Dot::Ko,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Refusal::Method => "méthode non supportée".to_string(),
            Refusal::Csrf(_) => {
                "jeton CSRF invalide ou session absente — recharger la page /actions.".to_string()
            }
            Refusal::FactsMissing(_) => "faits indisponibles".to_string(),
            Refusal::Unknown(name) => format!("action inconnue : {name}"),
            Refusal::ConfirmationRequired { name, .. } => {
                format!("action '{name}' : confirmation requise (unité sensible)")
            }
            Refusal::Cooldown { name, wait, .. } => {
                format!("action '{name}' : déjà déclenchée, réessayer dans {wait} s")
            }
            Refusal::SystemctlRefused { name, detail, .. } => {
                format!("action '{name}' : systemctl a refusé — {detail}")
            }
            Refusal::SystemctlError { name, detail, .. } => {
                format!("action '{name}' : impossible d'exécuter systemctl — {detail}")
            }
        }
    }

    /// (nom, unité, tag d'audit, détail) — une ligne par tentative, y compris
    /// refusée.
    fn audit(&self) -> (String, String, &'static str, String) {
        match self {
            Refusal::Method => ("-".to_string(), "-".to_string(), "methode", String::new()),
            Refusal::Csrf(name) => (
                name.to_string(),
                "-".to_string(),
                "csrf-refuse",
                String::new(),
            ),
            Refusal::FactsMissing(name) => (
                name.to_string(),
                "-".to_string(),
                "faits-indisponibles",
                String::new(),
            ),
            Refusal::Unknown(name) => {
                (name.to_string(), "-".to_string(), "inconnue", String::new())
            }
            Refusal::ConfirmationRequired { name, unit } => (
                name.to_string(),
                unit.clone(),
                "confirmation-absente",
                String::new(),
            ),
            Refusal::Cooldown { name, unit, wait } => (
                name.to_string(),
                unit.clone(),
                "cooldown",
                format!("retry_dans={wait}s"),
            ),
            Refusal::SystemctlRefused { name, unit, detail } => (
                name.to_string(),
                unit.clone(),
                "systemctl-refuse",
                detail.clone(),
            ),
            Refusal::SystemctlError { name, unit, detail } => (
                name.to_string(),
                unit.clone(),
                "systemctl-erreur",
                detail.clone(),
            ),
        }
    }

    fn notify_outcome(&self) -> Option<&'static str> {
        match self {
            Refusal::SystemctlRefused { .. } => Some("systemctl a refusé"),
            Refusal::SystemctlError { .. } => Some("erreur d'exécution"),
            _ => None,
        }
    }
}

/// Chaîne des contrôles : chaque refus est un `Err`, jamais un retour anticipé
/// silencieux. Le cooldown n'est consommé qu'après un job réellement soumis.
pub fn run(
    ctx: &Ctx,
    live: &Live,
    path: &str,
    cookie: Option<&str>,
    csrf: Option<&str>,
    body: &str,
) -> Result<Outcome, Refusal> {
    let Some(raw) = path
        .strip_prefix("/actions/")
        .filter(|name| !name.is_empty())
    else {
        return Err(Refusal::Method);
    };
    let name = ActionName(percent_decode(raw));
    // Le jeton d'abord : sans lui, pas d'énumération des noms d'actions.
    if !live.sessions.validate(cookie, csrf) {
        return Err(Refusal::Csrf(name));
    }
    let Some(facts) = ctx.facts_opt() else {
        return Err(Refusal::FactsMissing(name));
    };
    let Some(action) = facts.actions.get(name.as_str()) else {
        return Err(Refusal::Unknown(name));
    };
    if action.confirm && form_param(body, "confirm").as_deref() != Some("oui") {
        // Le `hx-confirm` de l'UI ne suffit pas : le serveur exige le
        // paramètre, un POST direct sans confirmation est refusé.
        return Err(Refusal::ConfirmationRequired {
            name,
            unit: action.unit.clone(),
        });
    }
    if let Some(wait) = live.cooldowns.remaining(name.as_str()) {
        return Err(Refusal::Cooldown {
            name,
            unit: action.unit.clone(),
            wait,
        });
    }
    match live.systemctl.start(&action.unit) {
        Ok(()) => {
            live.cooldowns.record(name.as_str());
            Ok(Outcome {
                message: format!(
                    "action '{name}' : démarrage de {} demandé (job systemd soumis)",
                    action.unit
                ),
                name,
                unit: action.unit.clone(),
            })
        }
        Err(StartError::Refused(detail)) => Err(Refusal::SystemctlRefused {
            name,
            unit: action.unit.clone(),
            detail,
        }),
        Err(StartError::Spawn(detail)) => Err(Refusal::SystemctlError {
            name,
            unit: action.unit.clone(),
            detail,
        }),
    }
}

/// Point de sortie unique : audit journald, ntfy si l'échec le justifie, et
/// fragment htmx. Oublier une trace d'audit devient impossible.
pub fn finish(live: &Live, result: Result<Outcome, Refusal>) -> Resp {
    match result {
        Ok(outcome) => {
            live.auditor.audit(&audit_line(
                outcome.name.as_str(),
                &outcome.unit,
                "job-soumis",
                "",
            ));
            live.notify.publish(
                &format!("lab-doc action : {}", outcome.name),
                &format!("unité {}\nrésultat : démarrage demandé", outcome.unit),
            );
            crate::server::html(200, pages::action_result(Dot::Ok, &outcome.message))
        }
        Err(refusal) => {
            let (name, unit, tag, detail) = refusal.audit();
            live.auditor.audit(&audit_line(&name, &unit, tag, &detail));
            if let Some(outcome) = refusal.notify_outcome() {
                live.notify.publish(
                    &format!("lab-doc action : {name}"),
                    &format!("unité {unit}\nrésultat : {outcome}\n{detail}"),
                );
            }
            crate::server::html(
                refusal.status(),
                pages::action_result(refusal.dot(), &refusal.message()),
            )
        }
    }
}

/// Trace d'audit append-only (journald est persistant, root-owned). Lecture :
/// `journalctl -u lab-doc -g 'audit '`.
fn audit_line(name: &str, unit: &str, result: &str, detail: &str) -> String {
    let detail = sanitize_field(detail);
    let suffix = if detail.is_empty() {
        String::new()
    } else {
        format!(" detail={detail}")
    };
    format!(
        "audit action={} unit={} result={}{suffix}",
        sanitize_field(name),
        sanitize_field(unit),
        sanitize_field(result)
    )
}

fn sanitize_field(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_control() || c.is_whitespace() {
                '_'
            } else {
                c
            }
        })
        .take(80)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Duration;

    use lab_core::facts::Facts;
    use lab_core::markdown::Nav;

    use super::*;
    use crate::pages::testing::ctx;
    use crate::ports::fakes::NoopProbe;
    use crate::ports::{Auditor, Notify, SystemCtl};
    use crate::session::{Cooldowns, Sessions};
    use crate::status::UnitState;

    struct FakeSystemCtl {
        fail: bool,
    }

    impl SystemCtl for FakeSystemCtl {
        fn is_active(&self, _unit: &str) -> Option<bool> {
            None
        }

        fn show(&self, _unit: &str) -> Option<UnitState> {
            None
        }

        fn start(&self, _unit: &str) -> Result<(), StartError> {
            if self.fail {
                Err(StartError::Refused("polkit".to_string()))
            } else {
                Ok(())
            }
        }
    }

    #[derive(Default)]
    struct RecordingAuditor {
        lines: Mutex<Vec<String>>,
    }

    impl Auditor for RecordingAuditor {
        fn audit(&self, line: &str) {
            self.lines.lock().unwrap().push(line.to_string());
        }
    }

    #[derive(Default)]
    struct RecordingNotify {
        messages: Mutex<Vec<String>>,
    }

    impl Notify for RecordingNotify {
        fn publish(&self, title: &str, body: &str) {
            self.messages
                .lock()
                .unwrap()
                .push(format!("{title}\n{body}"));
        }
    }

    struct World {
        systemctl: FakeSystemCtl,
        probe: NoopProbe,
        notify: RecordingNotify,
        auditor: RecordingAuditor,
        sessions: Sessions,
        cooldowns: Cooldowns,
    }

    impl World {
        fn new(fail: bool) -> Self {
            Self {
                systemctl: FakeSystemCtl { fail },
                probe: NoopProbe,
                notify: RecordingNotify::default(),
                auditor: RecordingAuditor::default(),
                sessions: Sessions::default(),
                cooldowns: Cooldowns::new(Duration::from_secs(60)),
            }
        }

        fn live(&self) -> Live<'_> {
            Live {
                systemctl: &self.systemctl,
                probe: &self.probe,
                notify: &self.notify,
                auditor: &self.auditor,
                sessions: &self.sessions,
                cooldowns: &self.cooldowns,
            }
        }

        fn session(&self) -> (String, String) {
            let (sid, token, _) = self.sessions.ensure(None);
            (format!("lab_doc_sid={sid}"), token.as_str().to_string())
        }
    }

    fn facts() -> Facts {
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
    fn csrf_is_checked_before_enumerating_actions() {
        let world = World::new(false);
        let live = world.live();
        let facts = facts();
        let nav = Nav::default();
        let ctx = ctx(Some(&facts), &nav);
        let refusal = run(
            &ctx,
            &live,
            "/actions/inexistante",
            Some("lab_doc_sid=inconnu"),
            Some("jeton"),
            "",
        )
        .unwrap_err();
        assert!(matches!(refusal, Refusal::Csrf(_)));
        assert_eq!(refusal.status(), 403);
    }

    #[test]
    fn unknown_action_is_a_404_and_confirmation_a_422() {
        let world = World::new(false);
        let live = world.live();
        let facts = facts();
        let nav = Nav::default();
        let ctx = ctx(Some(&facts), &nav);
        let (cookie, token) = world.session();
        let unknown = run(
            &ctx,
            &live,
            "/actions/inexistante",
            Some(&cookie),
            Some(&token),
            "",
        )
        .unwrap_err();
        assert!(matches!(unknown, Refusal::Unknown(_)));
        assert_eq!(unknown.status(), 404);

        let confirm = run(
            &ctx,
            &live,
            "/actions/gmail-cleanup",
            Some(&cookie),
            Some(&token),
            "",
        )
        .unwrap_err();
        assert!(matches!(confirm, Refusal::ConfirmationRequired { .. }));
        assert_eq!(confirm.status(), 422);
        assert_eq!(confirm.dot(), Dot::Ko);
    }

    #[test]
    fn cooldown_only_after_a_submitted_job() {
        let world = World::new(true);
        let live = world.live();
        let facts = facts();
        let nav = Nav::default();
        let ctx = ctx(Some(&facts), &nav);
        let (cookie, token) = world.session();
        let refused = run(
            &ctx,
            &live,
            "/actions/musique-prepare",
            Some(&cookie),
            Some(&token),
            "",
        )
        .unwrap_err();
        assert!(matches!(refused, Refusal::SystemctlRefused { .. }));
        // Un refus systemctl ne consomme pas le cooldown.
        assert_eq!(world.cooldowns.remaining("musique-prepare"), None);

        let world = World::new(false);
        let live = world.live();
        let (cookie, token) = world.session();
        assert!(
            run(
                &ctx,
                &live,
                "/actions/musique-prepare",
                Some(&cookie),
                Some(&token),
                ""
            )
            .is_ok()
        );
        let second = run(
            &ctx,
            &live,
            "/actions/musique-prepare",
            Some(&cookie),
            Some(&token),
            "",
        )
        .unwrap_err();
        assert!(matches!(second, Refusal::Cooldown { .. }));
        assert_eq!(second.status(), 429);
    }

    #[test]
    fn finish_audits_and_notifies_every_attempt() {
        let world = World::new(false);
        let live = world.live();
        let facts = facts();
        let nav = Nav::default();
        let ctx = ctx(Some(&facts), &nav);
        let (cookie, token) = world.session();
        let response = finish(
            &live,
            run(
                &ctx,
                &live,
                "/actions/musique-prepare",
                Some(&cookie),
                Some(&token),
                "",
            ),
        );
        assert_eq!(response.status_code().0, 200);
        assert!(
            world.auditor.lines.lock().unwrap()[0].contains("result=job-soumis"),
            "audit: {:?}",
            world.auditor.lines.lock().unwrap()
        );
        assert!(world.notify.messages.lock().unwrap()[0].contains("démarrage demandé"));

        let csrf_refusal = finish(
            &live,
            run(&ctx, &live, "/actions/musique-prepare", None, None, ""),
        );
        assert_eq!(csrf_refusal.status_code().0, 403);
        assert!(world.auditor.lines.lock().unwrap()[1].contains("result=csrf-refuse"));
        assert_eq!(world.notify.messages.lock().unwrap().len(), 1);
    }
}
