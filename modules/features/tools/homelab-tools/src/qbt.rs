use std::time::Duration;
use ureq::Agent;

/// Client HTTP partagé (freeleech, reaper classique) : timeout global de 30 s.
pub fn agent() -> Agent {
    Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into()
}

/// `POST /api/v2/auth/login`, renvoie le cookie `SID=<valeur>`.
pub fn login(agent: &Agent, base: &str, user: &str, password: &str) -> Result<String, String> {
    let response = agent
        .post(&format!("{base}/api/v2/auth/login"))
        .header("Referer", base)
        .send_form([("username", user), ("password", password)])
        .map_err(|e| e.to_string())?;
    let cookie = response
        .headers()
        .get("set-cookie")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    Ok(cookie.split(';').next().unwrap_or("").to_string())
}
