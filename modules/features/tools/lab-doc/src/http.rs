//! Petits utilitaires HTTP (zéro dépendance) : en-têtes, pourcentages,
//! paramètres de query et de formulaire, types MIME.

use std::path::Path;

use tiny_http::Header;

pub fn header_value(headers: &[Header], name: &str) -> Option<String> {
    headers
        .iter()
        .find(|header| header.field.to_string().eq_ignore_ascii_case(name))
        .map(|header| header.value.as_str().to_string())
}

pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3])
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok());
                match hex {
                    Some(byte) => {
                        out.push(byte);
                        i += 3;
                    }
                    None => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Paramètre d'une query string (`?q=…`).
pub fn query_param(query: Option<&str>, key: &str) -> String {
    let Some(query) = query else {
        return String::new();
    };
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return percent_decode(v);
        }
    }
    String::new()
}

/// Paramètre d'un corps `application/x-www-form-urlencoded` (htmx `hx-vals`).
pub fn form_param(body: &str, key: &str) -> Option<String> {
    body.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name == key).then(|| percent_decode(value))
    })
}

pub fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or("").trim().to_string()
}

pub fn mime_for(name: &str) -> &'static str {
    match Path::new(name).extension().and_then(|ext| ext.to_str()) {
        Some("js") => "application/javascript",
        Some("css") => "text/css",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_decode_handles_utf8_and_spaces() {
        assert_eq!(percent_decode("vpn%20torrent"), "vpn torrent");
        assert_eq!(percent_decode("caf%C3%A9"), "café");
        assert_eq!(percent_decode("a+b"), "a b");
        assert_eq!(percent_decode("100%"), "100%");
    }

    #[test]
    fn query_param_extracts_key() {
        assert_eq!(query_param(Some("q=vpn&x=1"), "q"), "vpn");
        assert_eq!(query_param(Some("x=1&q=restic"), "q"), "restic");
        assert_eq!(query_param(Some("x=1"), "q"), "");
        assert_eq!(query_param(None, "q"), "");
    }

    #[test]
    fn form_param_reads_confirmation() {
        assert_eq!(
            form_param("confirm=oui", "confirm"),
            Some("oui".to_string())
        );
        assert_eq!(
            form_param("a=1&confirm=oui", "confirm"),
            Some("oui".to_string())
        );
        assert_eq!(
            form_param("confirm=o%75i", "confirm"),
            Some("oui".to_string())
        );
        assert_eq!(form_param("a=1", "confirm"), None);
        assert_eq!(form_param("", "confirm"), None);
    }

    #[test]
    fn mime_for_common_assets() {
        assert_eq!(mime_for("htmx.min.js"), "application/javascript");
        assert_eq!(mime_for("style.css"), "text/css");
        assert_eq!(mime_for("data.bin"), "application/octet-stream");
    }

    #[test]
    fn first_line_keeps_only_the_headline() {
        assert_eq!(first_line("refus\nsuite\n"), "refus");
        assert_eq!(first_line(""), "");
    }
}
