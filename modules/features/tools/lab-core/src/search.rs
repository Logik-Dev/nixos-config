//! Recherche plein texte : minuscules + diacritiques normalisées (français),
//! score simple (occurrences, titre ×10), extrait de la première ligne qui
//! matche. L'index est reconstruit à chaque requête — ~9 000 lignes, coût
//! négligeable, et il voit ainsi les éditions Syncthing sans redémarrage.

use std::fs;
use std::path::Path;

use crate::markdown;

#[derive(Debug, Clone)]
pub struct Hit {
    pub slug: String,
    pub title: String,
    pub snippet: String,
    pub score: usize,
}

/// Minuscules + accents repliés vers l'ASCII (`é` → `e`, `œ` → `oe`).
pub fn fold(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' | 'À' | 'Â' | 'Ä' | 'Á' | 'Ã' | 'Å' => {
                out.push('a')
            }
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => out.push('e'),
            'î' | 'ï' | 'í' | 'ì' | 'Î' | 'Ï' | 'Í' | 'Ì' => out.push('i'),
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' | 'Ô' | 'Ö' | 'Ó' | 'Ò' | 'Õ' => out.push('o'),
            'ù' | 'û' | 'ü' | 'ú' | 'Ù' | 'Û' | 'Ü' | 'Ú' => out.push('u'),
            'ç' | 'Ç' => out.push('c'),
            'ñ' | 'Ñ' => out.push('n'),
            'œ' | 'Œ' => out.push_str("oe"),
            'æ' | 'Æ' => out.push_str("ae"),
            other => out.extend(other.to_lowercase()),
        }
    }
    out
}

/// Découpe un texte en tokens normalisés (≥ 2 caractères).
pub fn tokenize(input: &str) -> Vec<String> {
    fold(input)
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
        .filter(|t| t.len() >= 2)
        .map(str::to_string)
        .collect()
}

pub fn search(docs: &Path, query: &str) -> Vec<Hit> {
    let tokens = tokenize(query);
    if tokens.is_empty() {
        return Vec::new();
    }

    let mut hits: Vec<Hit> = Vec::new();
    for rel in markdown::list_markdown(docs) {
        let Ok(text) = fs::read_to_string(docs.join(&rel)) else {
            continue;
        };
        let folded = fold(&text);
        let title = markdown::page_title(&text, &rel);
        let folded_title = fold(&title);

        let mut score = 0usize;
        for token in &tokens {
            let in_body = folded.matches(token.as_str()).count();
            let in_title = folded_title.matches(token.as_str()).count() * 10;
            score += in_body + in_title;
        }
        if score == 0 {
            continue;
        }

        let snippet = text
            .lines()
            .find(|line| {
                let f = fold(line);
                tokens.iter().any(|t| f.contains(t.as_str()))
            })
            .map(|line| {
                let cleaned = line.trim_start_matches('#').trim().replace(['*', '`'], "");
                if cleaned.chars().count() > 200 {
                    cleaned.chars().take(197).collect::<String>() + "…"
                } else {
                    cleaned
                }
            })
            .unwrap_or_default();

        hits.push(Hit {
            slug: markdown::slug_for(&rel),
            title,
            snippet,
            score,
        });
    }

    hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.slug.cmp(&b.slug)));
    hits.truncate(20);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_replaces_french_diacritics() {
        assert_eq!(
            fold("Médiathèque — œufs à l'étuvée"),
            "mediatheque — oeufs a l'etuvee"
        );
        assert_eq!(fold("ÇA"), "ca");
    }

    #[test]
    fn tokenize_keeps_hyphens_and_drops_short_tokens() {
        assert_eq!(
            tokenize("Le vpn-torrent et x"),
            vec!["le", "vpn-torrent", "et"]
        );
    }
}
