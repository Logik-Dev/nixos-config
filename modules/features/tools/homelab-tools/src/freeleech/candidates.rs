use crate::freeleech::parse::Item;
use crate::freeleech::score::swarm_score;
use std::collections::HashSet;

pub struct Filters {
    pub max_size: i64,
    pub min_seeders: i64,
    pub min_leechers: i64,
    pub allowed_prefixes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TorrentInfo {
    pub hash: String,
    pub name: String,
    pub ratio: f64,
    pub added_on: i64,
    pub size: i64,
    /// Chemin réel du contenu (fichier ou dossier) ; sert à retrouver les
    /// doublons cross-seed qui pointent dedans avant purge.
    pub content_path: String,
}

pub fn is_candidate(item: &Item, filters: &Filters, have: &HashSet<String>) -> bool {
    if !item.freeleech || item.link.is_none() || item.hash.is_empty() {
        return false;
    }
    if have.contains(&item.hash) {
        return false;
    }
    if item.size == 0 || item.size > filters.max_size {
        return false;
    }
    if item.seeders < filters.min_seeders || item.leechers < filters.min_leechers {
        return false;
    }
    filters
        .allowed_prefixes
        .iter()
        .any(|prefix| item.cats.iter().any(|cat| cat.starts_with(prefix)))
}

pub fn select_candidates(
    feeds: Vec<Vec<Item>>,
    filters: &Filters,
    have: &HashSet<String>,
) -> Vec<Item> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for feed in feeds {
        for item in feed {
            if !is_candidate(&item, filters, have) {
                continue;
            }
            if !seen.insert(item.hash.clone()) {
                continue;
            }
            out.push(item);
        }
    }
    out
}

pub fn cleanup_indexes(
    info: &[TorrentInfo],
    now: i64,
    clean_ratio: f64,
    clean_days: f64,
) -> Vec<usize> {
    info.iter()
        .enumerate()
        .filter(|(_, torrent)| {
            let days = (now - torrent.added_on) as f64 / 86400.0;
            torrent.ratio >= clean_ratio || days >= clean_days
        })
        .map(|(index, _)| index)
        .collect()
}

pub fn rank(items: &mut [Item], now: i64, fresh_weight: f64, halflife_hours: f64) {
    items.sort_by(|a, b| {
        let score_a = swarm_score(a, now, fresh_weight, halflife_hours);
        let score_b = swarm_score(b, now, fresh_weight, halflife_hours);
        score_b.total_cmp(&score_a)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::freeleech::parse::Item;

    fn item(hash: &str, cats: &[&str]) -> Item {
        Item {
            title: format!("Titre {hash}"),
            link: Some(format!("http://indexer/{hash}")),
            size: 1024,
            seeders: 5,
            leechers: 5,
            published: Some(1_000_000),
            hash: hash.into(),
            cats: cats.iter().map(|c| c.to_string()).collect(),
            freeleech: true,
        }
    }

    fn filters() -> Filters {
        Filters {
            max_size: 10 * 1024,
            min_seeders: 1,
            min_leechers: 0,
            allowed_prefixes: vec!["2".into(), "3".into(), "5".into(), "7".into()],
        }
    }

    fn have() -> HashSet<String> {
        HashSet::new()
    }

    #[test]
    fn keeps_only_freeleech_items_with_link_hash_size_and_swarm() {
        let f = filters();
        let h = have();
        assert!(is_candidate(&item("aa", &["2000"]), &f, &h));

        let mut no_link = item("bb", &["2000"]);
        no_link.link = None;
        assert!(!is_candidate(&no_link, &f, &h));

        let mut no_hash = item("", &["2000"]);
        no_hash.hash = String::new();
        assert!(!is_candidate(&no_hash, &f, &h));

        let mut paid = item("cc", &["2000"]);
        paid.freeleech = false;
        assert!(!is_candidate(&paid, &f, &h));

        let mut zero = item("dd", &["2000"]);
        zero.size = 0;
        assert!(!is_candidate(&zero, &f, &h));

        let mut too_big = item("ee", &["2000"]);
        too_big.size = f.max_size + 1;
        assert!(!is_candidate(&too_big, &f, &h));

        let mut rare = item("ff", &["2000"]);
        rare.seeders = 0;
        assert!(!is_candidate(&rare, &f, &h));

        let mut crowded = item("gg", &["2000"]);
        crowded.leechers = 0;
        let mut f_leech = filters();
        f_leech.min_leechers = 1;
        assert!(!is_candidate(&crowded, &f_leech, &h));

        let mut wrong_cat = item("hh", &["1000"]);
        wrong_cat.freeleech = true;
        assert!(!is_candidate(&wrong_cat, &f, &h));

        let mut already = have();
        already.insert("aa".into());
        assert!(!is_candidate(&item("aa", &["2000"]), &f, &already));
    }

    #[test]
    fn select_deduplicates_across_feeds_and_preserves_order() {
        let feeds = vec![
            vec![item("aa", &["2000"]), item("bb", &["3000"])],
            vec![item("bb", &["3000"]), item("cc", &["5000"])],
        ];
        let out = select_candidates(feeds, &filters(), &have());
        let hashes: Vec<&str> = out.iter().map(|i| i.hash.as_str()).collect();
        assert_eq!(hashes, ["aa", "bb", "cc"]);
    }

    #[test]
    fn cleanup_targets_ratio_or_age_boundaries() {
        let now = 1_000_000;
        let info = vec![
            TorrentInfo {
                hash: "old".into(),
                name: "old".into(),
                content_path: String::new(),
                ratio: 0.0,
                added_on: now - 31 * 86400,
                size: 10,
            },
            TorrentInfo {
                hash: "ratio".into(),
                name: "ratio".into(),
                content_path: String::new(),
                ratio: 3.0,
                added_on: now,
                size: 10,
            },
            TorrentInfo {
                hash: "young".into(),
                name: "young".into(),
                content_path: String::new(),
                ratio: 2.99,
                added_on: now - 29 * 86400,
                size: 10,
            },
            TorrentInfo {
                hash: "exact".into(),
                name: "exact".into(),
                content_path: String::new(),
                ratio: 0.0,
                added_on: now - 30 * 86400,
                size: 0,
            },
        ];
        let out = cleanup_indexes(&info, now, 3.0, 30.0);
        assert_eq!(out, vec![0, 1, 3]);
    }

    #[test]
    fn cleanup_ignores_torrents_with_defaulted_fields() {
        let info = vec![TorrentInfo {
            hash: "x".into(),
            name: "x".into(),
            content_path: String::new(),
            ratio: 0.0,
            added_on: 1_000_000,
            size: 0,
        }];
        let out = cleanup_indexes(&info, 1_000_000, 3.0, 30.0);
        assert!(out.is_empty());
    }

    #[test]
    fn rank_sorts_by_descending_score_keeping_ties_stable() {
        let now = 1_000_000;
        let mut items = vec![
            item("scarce", &["2000"]),
            item("fresh", &["2000"]),
            item("other", &["2000"]),
        ];
        items[0].seeders = 1;
        items[0].leechers = 20;
        items[0].published = None;
        items[1].seeders = 0;
        items[1].leechers = 0;
        items[1].published = Some(now);
        items[2].seeders = 0;
        items[2].leechers = 0;
        items[2].published = Some(now);
        rank(&mut items, now, 2.0, 6.0);
        let hashes: Vec<&str> = items.iter().map(|i| i.hash.as_str()).collect();
        assert_eq!(hashes, ["scarce", "fresh", "other"]);
    }
}
