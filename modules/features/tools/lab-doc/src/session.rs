//! Sessions CSRF et cooldown des actions : l'état en mémoire du serveur.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use subtle::ConstantTimeEq;

/// Jeton CSRF de session : comparaison à temps constant (c'est un secret).
#[derive(Debug, Clone)]
pub struct CsrfToken(String);

impl CsrfToken {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl PartialEq for CsrfToken {
    fn eq(&self, other: &Self) -> bool {
        self.0.as_bytes().ct_eq(other.0.as_bytes()).into()
    }
}

impl Eq for CsrfToken {}

/// `sid` (cookie) → jeton CSRF de session. En mémoire : un restart invalide
/// les sessions, l'utilisateur recharge la page.
#[derive(Default)]
pub struct Sessions {
    inner: Mutex<HashMap<String, CsrfToken>>,
}

impl Sessions {
    /// Session existante pour ce cookie, ou nouvelle session (`is_new`).
    pub fn ensure(&self, cookie: Option<&str>) -> (String, CsrfToken, bool) {
        let mut sessions = self.inner.lock().expect("verrou sessions");
        if let Some(sid) = cookie.and_then(cookie_sid) {
            if let Some(token) = sessions.get(sid) {
                return (sid.to_string(), token.clone(), false);
            }
        }
        let sid = random_hex(16);
        let token = CsrfToken(random_hex(32));
        if sessions.len() >= 128 {
            // Un utilisateur : au-delà, ce sont des sessions orphelines.
            sessions.clear();
        }
        sessions.insert(sid.clone(), token.clone());
        (sid, token, true)
    }

    /// Le cookie désigne une session connue et le jeton correspond.
    pub fn validate(&self, cookie: Option<&str>, token: Option<&str>) -> bool {
        let (Some(sid), Some(token)) = (cookie.and_then(cookie_sid), token) else {
            return false;
        };
        if token.is_empty() {
            return false;
        }
        let sessions = self.inner.lock().expect("verrou sessions");
        sessions
            .get(sid)
            .is_some_and(|expected| expected == &CsrfToken(token.to_string()))
    }
}

/// Intervalle minimal entre deux déclenchements d'une même action.
pub struct Cooldowns {
    window: Duration,
    inner: Mutex<HashMap<String, Instant>>,
}

impl Cooldowns {
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            inner: Mutex::new(HashMap::new()),
        }
    }

    /// Secondes restantes si l'action est déjà dans la fenêtre.
    pub fn remaining(&self, name: &str) -> Option<u64> {
        let last_runs = self.inner.lock().expect("verrou cooldown");
        remaining_in(self.window, *last_runs.get(name)?, Instant::now())
    }

    /// Enregistre un déclenchement (uniquement sur job réellement soumis).
    pub fn record(&self, name: &str) {
        self.inner
            .lock()
            .expect("verrou cooldown")
            .insert(name.to_string(), Instant::now());
    }
}

fn remaining_in(window: Duration, last: Instant, now: Instant) -> Option<u64> {
    let elapsed = now.saturating_duration_since(last);
    (elapsed < window).then(|| window.as_secs() - elapsed.as_secs())
}

fn cookie_sid(cookie: &str) -> Option<&str> {
    cookie.split(';').find_map(|part| {
        let (key, value) = part.trim().split_once('=')?;
        (key == "lab_doc_sid" && !value.is_empty()).then_some(value)
    })
}

/// 128 bits d'urandom (jamais devinable) ; repli xorshift horloge+pid si
/// `/dev/urandom` est inaccessible — le pire cas reste un identifiant aléatoire.
fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    let ok = fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut buf))
        .is_ok();
    if !ok {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let mut x = nanos ^ u128::from(std::process::id());
        for byte in &mut buf {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *byte = x as u8;
        }
    }
    buf.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_sid_requires_the_right_cookie() {
        assert_eq!(
            cookie_sid("a=b; lab_doc_sid=deadbeef; c=d"),
            Some("deadbeef")
        );
        assert_eq!(cookie_sid("lab_doc_sid="), None);
        assert_eq!(cookie_sid("other=1"), None);
    }

    #[test]
    fn validate_requires_known_session_and_equal_token() {
        let sessions = Sessions::default();
        let (sid, token, is_new) = sessions.ensure(None);
        assert!(is_new);
        let cookie = format!("lab_doc_sid={sid}");
        assert!(sessions.validate(Some(&cookie), Some(token.as_str())));
        assert!(!sessions.validate(Some(&cookie), Some("mauvais")));
        assert!(!sessions.validate(Some("lab_doc_sid=inconnu"), Some(token.as_str())));
        assert!(!sessions.validate(None, Some(token.as_str())));
        assert!(!sessions.validate(Some(&cookie), None));
        assert!(!sessions.validate(Some(&cookie), Some("")));

        let (sid2, token2, is_new2) = sessions.ensure(Some(&cookie));
        assert!(!is_new2);
        assert_eq!(sid2, sid);
        assert_eq!(token2.as_str(), token.as_str());
    }

    #[test]
    fn cooldown_window_is_sixty_seconds() {
        let now = Instant::now();
        assert_eq!(remaining_in(Duration::from_secs(60), now, now), Some(60));
        assert_eq!(
            remaining_in(Duration::from_secs(60), now - Duration::from_secs(30), now),
            Some(30)
        );
        assert_eq!(
            remaining_in(Duration::from_secs(60), now - Duration::from_secs(61), now),
            None
        );
    }

    #[test]
    fn cooldowns_record_blocks_a_second_run() {
        let cooldowns = Cooldowns::new(Duration::from_secs(60));
        assert_eq!(cooldowns.remaining("a"), None);
        cooldowns.record("a");
        assert!(cooldowns.remaining("a").is_some());
        assert_eq!(cooldowns.remaining("b"), None);
    }

    #[test]
    fn random_hex_is_hex_of_the_requested_size() {
        let token = random_hex(16);
        assert_eq!(token.len(), 32);
        assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
    }
}
