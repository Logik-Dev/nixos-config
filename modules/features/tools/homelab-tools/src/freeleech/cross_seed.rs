use crate::classique::cross_seed::{canonical_or_raw, collect_links};
use crate::freeleech::qbt::Duplicate;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Hash des torrents cross-seed dont un lien résout dans `purged`.
///
/// `purged` est le `content_path` du torrent freeleech qu'on s'apprête à
/// supprimer (fichier ou dossier). Un doublon est concerné si le lien vit sous
/// son `content_path` (entrée de premier niveau dans `cross-seed-links`) et si
/// sa cible canonique est `purged` ou un descendant. Sans cette purge couplée,
/// supprimer la source laisse des symlinks morts → torrents en `error`
/// (vécu le 2026-12-12 : 4 doublons C411).
pub fn duplicates_for(
    purged: &Path,
    links: &[(PathBuf, PathBuf)],
    dups: &[Duplicate],
) -> Vec<String> {
    if purged.as_os_str().is_empty() {
        // `starts_with("")` matcherait tout : jamais de purge sans chemin.
        return Vec::new();
    }
    let purged = canonical_or_raw(purged);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (link, target) in links {
        if !target.starts_with(&purged) {
            continue;
        }
        for dup in dups {
            if dup.hash.is_empty() || dup.content_path.is_empty() {
                continue;
            }
            if link.starts_with(Path::new(&dup.content_path)) && seen.insert(dup.hash.clone()) {
                out.push(dup.hash.clone());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ntfy::spool::tests::temp_dir;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn matches_dir_content_and_single_file_links() {
        let dir = temp_dir("fl-cs");
        let freeleech = dir.join("downloads/freeleech");
        let links_dir = dir.join("medias1/cross-seed-links/C411");

        // Multi-fichiers : le lien vit sous un dossier de doublon.
        let show = freeleech.join("Show");
        fs::create_dir_all(&show).unwrap();
        let episode = show.join("E01.mkv");
        fs::write(&episode, b"x").unwrap();
        fs::create_dir_all(links_dir.join("Show")).unwrap();
        symlink(&episode, links_dir.join("Show/E01.mkv")).unwrap();

        // Mono-fichier : le doublon EST le lien.
        let movie = freeleech.join("Movie.mkv");
        fs::write(&movie, b"y").unwrap();
        symlink(&movie, links_dir.join("Movie.mkv")).unwrap();

        let links = collect_links(&[links_dir.clone()]);
        let dups = vec![
            Duplicate {
                hash: "multi".into(),
                content_path: links_dir.join("Show").display().to_string(),
            },
            Duplicate {
                hash: "single".into(),
                content_path: links_dir.join("Movie.mkv").display().to_string(),
            },
            Duplicate {
                hash: "other".into(),
                content_path: links_dir.join("Other").display().to_string(),
            },
        ];

        assert_eq!(
            duplicates_for(&show, &links, &dups),
            vec!["multi".to_string()]
        );
        assert_eq!(
            duplicates_for(&movie, &links, &dups),
            vec!["single".to_string()]
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ignores_links_pointing_outside_and_empty_paths() {
        let dir = temp_dir("fl-cs-out");
        let freeleech = dir.join("downloads/freeleech");
        fs::create_dir_all(&freeleech).unwrap();
        let purged = freeleech.join("A");
        fs::create_dir_all(&purged).unwrap();
        let other = freeleech.join("B");
        fs::create_dir_all(&other).unwrap();
        let file = other.join("x.mkv");
        fs::write(&file, b"x").unwrap();
        let links_dir = dir.join("links");
        fs::create_dir_all(&links_dir).unwrap();
        symlink(&file, links_dir.join("x.mkv")).unwrap();

        let links = collect_links(&[links_dir.clone()]);
        let dups = vec![
            Duplicate {
                hash: String::new(),
                content_path: links_dir.join("x.mkv").display().to_string(),
            },
            Duplicate {
                hash: "h".into(),
                content_path: String::new(),
            },
            Duplicate {
                hash: "h2".into(),
                content_path: links_dir.join("x.mkv").display().to_string(),
            },
        ];

        // Le lien pointe vers B, pas vers A ; hash/chemins vides ignorés.
        assert!(duplicates_for(&purged, &links, &dups).is_empty());
        // Un `content_path` vide ne doit jamais matcher tous les liens.
        assert!(duplicates_for(Path::new(""), &links, &dups).is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
