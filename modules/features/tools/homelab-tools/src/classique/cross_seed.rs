use std::fs;
use std::path::{Path, PathBuf};

/// `readlink -f -- "$p" 2>/dev/null || echo "$p"`.
pub fn canonical_or_raw(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Convention des constantes bash : `$linkdir/../medias` (mergerfs).
pub fn branches(link_dirs: &[PathBuf]) -> Vec<PathBuf> {
    link_dirs
        .iter()
        .filter_map(|dir| dir.parent().map(|parent| parent.join("medias")))
        .collect()
}

/// Préfixes testés par `cross_seed_hit` : le chemin canonique, puis sa
/// projection dans chaque branche quand il est sous `storage_root`.
pub fn prefixes(cpath: &Path, storage_root: &Path, branches: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = vec![cpath.to_path_buf()];
    if let Ok(relative) = cpath.strip_prefix(storage_root)
        && !relative.as_os_str().is_empty()
    {
        for branch in branches {
            out.push(branch.join(relative));
        }
    }
    out
}

/// `case "$target" in "$p" | "$p"/*)` : égal ou descendant, jamais frère.
pub fn targets_hit(targets: &[PathBuf], prefixes: &[PathBuf]) -> bool {
    targets
        .iter()
        .any(|target| prefixes.iter().any(|prefix| target.starts_with(prefix)))
}

pub fn hits(cpath: &Path, targets: &[PathBuf], storage_root: &Path, branches: &[PathBuf]) -> bool {
    targets_hit(
        targets,
        &prefixes(&canonical_or_raw(cpath), storage_root, branches),
    )
}

/// `find "$dir" -type l -exec readlink -f` récursif ; cibles irrésolues
/// (liens morts) ignorées, dossiers absents sautés.
pub fn collect_targets(link_dirs: &[PathBuf]) -> Vec<PathBuf> {
    collect_links(link_dirs)
        .into_iter()
        .map(|(_, target)| target)
        .collect()
}

/// Comme `collect_targets`, mais conserve le chemin du lien : nécessaire pour
/// retrouver le torrent cross-seed qui possède le lien (purge couplée du
/// farmer freeleech).
pub fn collect_links(link_dirs: &[PathBuf]) -> Vec<(PathBuf, PathBuf)> {
    let mut out = Vec::new();
    for dir in link_dirs {
        walk(dir, &mut out);
    }
    out
}

fn walk(dir: &Path, out: &mut Vec<(PathBuf, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            if let Ok(target) = fs::canonicalize(&path) {
                out.push((path, target));
            }
        } else if file_type.is_dir() {
            walk(&path, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ntfy::spool::tests::temp_dir;
    use std::os::unix::fs::symlink;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn branches_follow_the_medias_convention() {
        assert_eq!(
            branches(&[
                p("/mnt/medias1/cross-seed-links"),
                p("/mnt/medias2/cross-seed-links")
            ]),
            vec![p("/mnt/medias1/medias"), p("/mnt/medias2/medias")]
        );
    }

    #[test]
    fn prefixes_expand_under_storage_root_only() {
        let branch_list = vec![p("/mnt/medias1/medias"), p("/mnt/medias2/medias")];
        assert_eq!(
            prefixes(
                &p("/mnt/storage/medias/downloads/classique/X"),
                &p("/mnt/storage/medias"),
                &branch_list
            ),
            vec![
                p("/mnt/storage/medias/downloads/classique/X"),
                p("/mnt/medias1/medias/downloads/classique/X"),
                p("/mnt/medias2/medias/downloads/classique/X"),
            ]
        );
        assert_eq!(
            prefixes(&p("/autre/X"), &p("/mnt/storage/medias"), &branch_list),
            vec![p("/autre/X")]
        );
    }

    #[test]
    fn targets_hit_matches_exact_or_descendant_never_sibling() {
        let prefix_list = vec![p("/mnt/medias1/medias/downloads/classique/X")];
        assert!(targets_hit(
            &[p("/mnt/medias1/medias/downloads/classique/X")],
            &prefix_list
        ));
        assert!(targets_hit(
            &[p("/mnt/medias1/medias/downloads/classique/X/a.flac")],
            &prefix_list
        ));
        assert!(!targets_hit(
            &[p("/mnt/medias1/medias/downloads/classique/X2/a.flac")],
            &prefix_list
        ));
        assert!(!targets_hit(
            &[p("/mnt/medias1/medias/downloads/classique")],
            &prefix_list
        ));
    }

    #[test]
    fn collect_targets_recurses_keeps_resolvable_symlinks_skips_dangling() {
        let dir = temp_dir("cross-collect");
        let links = dir.join("cross-seed-links");
        let target = dir.join("medias/downloads/classique/X/a.flac");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"x").unwrap();
        fs::create_dir_all(links.join("sub")).unwrap();
        symlink(&target, links.join("sub/link")).unwrap();
        symlink(dir.join("absent"), links.join("dangling")).unwrap();
        fs::write(links.join("regular.txt"), b"x").unwrap();

        let targets = collect_targets(&[links, dir.join("absent-dir")]);
        assert_eq!(targets, vec![fs::canonicalize(&target).unwrap()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hits_canonicalizes_the_content_path_before_expanding() {
        let dir = temp_dir("cross-canon");
        let root = fs::canonicalize(&dir).unwrap();
        let storage = root.join("storage/medias");
        let album = storage.join("downloads/classique/X");
        fs::create_dir_all(&album).unwrap();
        let link = root.join("lien");
        symlink(&storage, &link).unwrap();
        let target = root.join("medias1/medias/downloads/classique/X/a.flac");

        let cpath = link.join("downloads/classique/X");
        assert!(hits(
            &cpath,
            &[target],
            &storage,
            &branches(&[root.join("medias1/cross-seed-links")])
        ));
        assert!(!hits(
            &cpath,
            &[root.join("medias1/medias/autre")],
            &storage,
            &branches(&[root.join("medias1/cross-seed-links")])
        ));
        let _ = fs::remove_dir_all(&dir);
    }
}
