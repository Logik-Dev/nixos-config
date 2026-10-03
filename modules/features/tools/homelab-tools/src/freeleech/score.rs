use crate::freeleech::parse::Item;

/// Score de potentiel d'upload : rareté (leechers par seeder) + fraîcheur
/// (décroissance en 1/(1 + âge/demi-vie)), additionnées pour que l'un ou
/// l'autre suffise à classer un item.
pub fn swarm_score(item: &Item, now: i64, fresh_weight: f64, halflife_hours: f64) -> f64 {
    let scarcity = item.leechers as f64 / (item.seeders as f64 + 1.0);
    let freshness = match item.published {
        None => 0.0,
        Some(published) => {
            let age_hours = ((now - published) as f64 / 3600.0).max(0.0);
            1.0 / (1.0 + age_hours / halflife_hours)
        }
    };
    scarcity + fresh_weight * freshness
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(seeders: i64, leechers: i64, published: Option<i64>) -> Item {
        Item {
            title: String::new(),
            link: None,
            size: 0,
            seeders,
            leechers,
            published,
            hash: String::new(),
            cats: Vec::new(),
            freeleech: true,
        }
    }

    #[test]
    fn scarcity_is_leechers_per_seeder() {
        assert_eq!(swarm_score(&item(1, 20, None), 1000, 0.0, 6.0), 10.0);
        assert_eq!(swarm_score(&item(0, 0, None), 1000, 0.0, 6.0), 0.0);
    }

    #[test]
    fn freshness_decays_by_half_life_and_adds_to_scarcity() {
        let now = 1_000_000;
        let fresh = item(0, 0, Some(now));
        assert_eq!(swarm_score(&fresh, now, 2.0, 6.0), 2.0);

        let half = item(0, 0, Some(now - 6 * 3600));
        assert_eq!(swarm_score(&half, now, 2.0, 6.0), 1.0);

        let stale = item(0, 0, Some(now - 60 * 3600));
        assert!((swarm_score(&stale, now, 2.0, 6.0) - 2.0 / 11.0).abs() < 1e-9);
    }

    #[test]
    fn missing_publication_loses_only_freshness() {
        assert_eq!(swarm_score(&item(1, 20, None), 1000, 2.0, 6.0), 10.0);
    }

    #[test]
    fn future_publication_counts_as_brand_new() {
        assert_eq!(swarm_score(&item(0, 0, Some(2000)), 1000, 2.0, 6.0), 2.0);
    }
}
