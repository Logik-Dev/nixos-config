//! Horodatage d'un snapshot restic : un instant, pas une heure locale.

use std::fmt::Display;
use std::str::FromStr;
use std::time::Duration;

/// L'instant d'une sauvegarde, lu depuis le champ `time` de restic.
///
/// Enveloppe un [`jiff::Timestamp`], qui dénote un **instant** sur la ligne du
/// temps, pas une heure murale : deux écritures du même instant sont le même
/// `Timestamp`, et [`Ord`] est donc un vrai ordre chronologique — là où
/// comparer les chaînes de restic ne marche que tant que tous les snapshots
/// partagent le même décalage horaire, ce que le passage à l'heure d'hiver
/// suffit à casser.
///
/// C'est un type du crate plutôt que `jiff::Timestamp` nu pour deux raisons :
/// jiff reste une dépendance privée, qu'une mise à jour majeure ne propagera
/// pas à nos appelants, et le catalogue n'expose qu'un seul type d'horodatage.
///
/// ```
/// use lab_restore::Timestamp;
///
/// // Le même instant, écrit deux fois.
/// let paris: Timestamp = "2026-09-24T21:13:38.612491724+02:00".parse()?;
/// let utc: Timestamp = "2026-09-24T19:13:38.612491724Z".parse()?;
/// assert_eq!(paris, utc);
///
/// // L'ordre est chronologique, pas lexicographique : comparées comme des
/// // chaînes, ces deux-là seraient dans l'autre sens.
/// let earlier: Timestamp = "2026-09-24T21:13:38+02:00".parse()?;
/// let later: Timestamp = "2026-09-24T20:00:00Z".parse()?;
/// assert!(earlier < later);
/// # Ok::<(), lab_restore::TimestampError>(())
/// ```
///
/// Contrairement à [`SnapshotId`](crate::SnapshotId), le type **ne fait pas de
/// round-trip** : cf. [`Display`].
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone, Copy)]
pub struct Timestamp(jiff::Timestamp);

impl Timestamp {
    /// Le temps écoulé de `earlier` jusqu'à cet instant, `None` si `earlier`
    /// lui est postérieur.
    ///
    /// L'[`Option`] encode la précondition plutôt que de la masquer : une durée
    /// négative n'existe pas dans [`Duration`], et la saturer à zéro — ce que
    /// fait [`Instant::duration_since`](std::time::Instant::duration_since) —
    /// rendrait deux instants mal ordonnés indiscernables de deux instants
    /// simultanés. Même instant, donc, `Some(0)`.
    ///
    /// Le retour est le [`Duration`] de la bibliothèque standard, pas le type
    /// de durée de jiff : la dépendance reste privée, cf. [`Timestamp`]. La
    /// précision à la nanoseconde est conservée de part et d'autre.
    ///
    /// ```
    /// use lab_restore::Timestamp;
    /// use std::time::Duration;
    ///
    /// let oldest: Timestamp = "2026-09-24T21:13:38+02:00".parse()?;
    /// let newest: Timestamp = "2026-10-14T04:15:53+02:00".parse()?;
    ///
    /// let span = newest.duration_since(oldest).expect("newest est postérieur");
    /// assert!(span > Duration::from_secs(7 * 24 * 60 * 60));
    ///
    /// // Dans l'autre sens, il n'y a pas de durée à rendre.
    /// assert_eq!(None, oldest.duration_since(newest));
    /// # Ok::<(), lab_restore::TimestampError>(())
    /// ```
    pub fn duration_since(&self, earlier: Timestamp) -> Option<Duration> {
        Duration::try_from(self.0.duration_since(earlier.0)).ok()
    }
}

impl FromStr for Timestamp {
    type Err = TimestampError;

    /// Lit un horodatage daté, heure et décalage compris.
    ///
    /// Le décalage est **obligatoire** — sans lui la chaîne ne désigne aucun
    /// instant — et la précision de restic (la nanoseconde) est conservée. Sont
    /// également acceptés, parce que jiff est plus large que RFC 3339 strict :
    /// une espace à la place du `T`, et un suffixe de fuseau IANA
    /// (`[Europe/Paris]`) qui est lu puis abandonné, l'instant se suffisant à
    /// lui-même.
    ///
    /// Tout le reste est refusé sans paniquer : date seule, heure sans
    /// décalage, composant hors bornes, chaîne vide, espaces de tête.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let timestamp = jiff::Timestamp::from_str(s).map_err(|e| TimestampError {
            value: s.to_string(),
            reason: e.to_string(),
        })?;
        Ok(Self(timestamp))
    }
}

/// Forme canonique : RFC 3339 **en UTC**, suffixe `Z`.
///
/// Ce n'est donc pas la chaîne que restic avait émise : `…21:13:38+02:00`
/// ressort en `…19:13:38Z`. Le décalage d'origine n'est pas conservé, un
/// instant ne le portant pas — c'est le prix de l'ordre total, et la raison
/// pour laquelle `s.parse::<Timestamp>()?.to_string() == s` ne vaut pas ici
/// alors qu'il vaut pour [`SnapshotId`](crate::SnapshotId).
///
/// Pour un affichage à l'heure de l'hôte, c'est au code d'affichage de
/// reprojeter l'instant dans un fuseau ; le catalogue, lui, n'en a pas besoin.
impl Display for Timestamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Pourquoi une chaîne n'est pas un horodatage.
///
/// Erreur terminale : elle n'a pas de [`source`](std::error::Error::source).
/// `reason` est le message de jiff figé en `String` plutôt que l'erreur
/// elle-même, pour que le type reste comparable ([`PartialEq`]) et donc
/// assertable en test — `jiff::Error` ne l'est pas. La contrepartie est que la
/// formulation suit la version de jiff : s'appuyer sur `value`, jamais sur le
/// texte de `reason`.
#[derive(Debug, PartialEq, Eq)]
pub struct TimestampError {
    value: String,
    reason: String,
}

impl Display for TimestampError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "invalid value '{}', reason : {}",
            self.value, self.reason
        )
    }
}

impl std::error::Error for TimestampError {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// L'horodatage du plus ancien snapshot `traefik`, cf. `tests/fixtures`.
    const RESTIC: &str = "2026-09-24T21:13:38.612491724+02:00";

    /// Le même instant en UTC, tel que [`Display`] le rend.
    const SAME_IN_UTC: &str = "2026-09-24T19:13:38.612491724Z";

    fn parse(s: &str) -> Timestamp {
        s.parse().expect("l'horodatage devait être valide")
    }

    fn error(s: &str) -> TimestampError {
        s.parse::<Timestamp>()
            .expect_err("l'horodatage devait être refusé")
    }

    #[test]
    fn restic_output_is_parsed() {
        assert_eq!(SAME_IN_UTC, parse(RESTIC).to_string());
    }

    #[test]
    fn display_normalises_to_utc_instead_of_round_tripping() {
        // Contrat explicite, contrairement à `SnapshotId` : la sortie n'est pas
        // l'entrée. Si ce test casse, c'est que le type conserve désormais le
        // décalage, et la doc de `Display` est à reprendre.
        assert_ne!(RESTIC, parse(RESTIC).to_string());
        assert_eq!(SAME_IN_UTC, parse(SAME_IN_UTC).to_string());
    }

    #[test]
    fn the_same_instant_written_two_ways_is_one_timestamp() {
        assert_eq!(parse(SAME_IN_UTC), parse(RESTIC));
    }

    #[test]
    fn equal_timestamps_hash_alike_and_differ_from_others() {
        let set: HashSet<Timestamp> = [RESTIC, SAME_IN_UTC, "2026-09-24T19:13:38Z"]
            .map(parse)
            .into_iter()
            .collect();

        assert_eq!(2, set.len());
    }

    #[test]
    fn ordering_is_chronological_not_lexicographic() {
        // Comparées comme des chaînes, ces deux-là seraient dans l'autre sens :
        // c'est tout l'intérêt de typer le champ.
        let earlier = "2026-09-24T21:13:38+02:00";
        let later = "2026-09-24T20:00:00Z";

        assert!(earlier > later, "les chaînes sont dans l'ordre inverse");
        assert!(parse(earlier) < parse(later));
    }

    #[test]
    fn ordering_survives_a_change_of_offset() {
        // Un snapshot de fin octobre (heure d'été, +02:00) précède un snapshot
        // de début novembre (heure d'hiver, +01:00) : le cas que la comparaison
        // de chaînes gérait par accident tant que le décalage ne bougeait pas.
        let summer = parse("2026-10-25T02:30:00+02:00");
        let winter = parse("2026-10-25T02:30:00+01:00");

        assert!(summer < winter);
    }

    #[test]
    fn nanoseconds_are_kept() {
        // restic horodate à la nanoseconde : tronquer fusionnerait des
        // snapshots distincts.
        let instant = parse("2026-09-24T19:13:38.000000001Z");

        assert_ne!(parse("2026-09-24T19:13:38Z"), instant);
        assert_eq!("2026-09-24T19:13:38.000000001Z", instant.to_string());
    }

    #[test]
    fn duration_since_measures_the_elapsed_time() {
        let earlier = parse("2026-09-24T19:13:38Z");
        let later = parse("2026-09-25T19:13:38Z");

        assert_eq!(
            Some(Duration::from_secs(24 * 60 * 60)),
            later.duration_since(earlier)
        );
    }

    #[test]
    fn duration_since_is_none_when_the_order_is_reversed() {
        let earlier = parse("2026-09-24T19:13:38Z");
        let later = parse("2026-09-25T19:13:38Z");

        assert_eq!(None, earlier.duration_since(later));
    }

    #[test]
    fn duration_since_is_zero_between_two_writings_of_one_instant() {
        // Zéro et non `None` : les deux chaînes désignent le même instant, elles
        // ne sont pas mal ordonnées.
        assert_eq!(
            Some(Duration::ZERO),
            parse(RESTIC).duration_since(parse(SAME_IN_UTC))
        );
    }

    #[test]
    fn duration_since_keeps_the_nanosecond() {
        let instant = parse("2026-09-24T19:13:38.000000001Z");

        assert_eq!(
            Some(Duration::from_nanos(1)),
            instant.duration_since(parse("2026-09-24T19:13:38Z"))
        );
    }

    #[test]
    fn duration_since_crosses_an_offset_change() {
        // Une heure sépare ces deux-là, pas zéro : c'est le même cadran mais pas
        // le même instant, l'heure d'hiver ayant pris effet entre les deux.
        let summer = parse("2026-10-25T02:30:00+02:00");
        let winter = parse("2026-10-25T02:30:00+01:00");

        assert_eq!(
            Some(Duration::from_secs(60 * 60)),
            winter.duration_since(summer)
        );
    }

    #[test]
    fn an_offset_is_required() {
        assert_eq!("2026-09-24T21:13:38", error("2026-09-24T21:13:38").value);
    }

    #[test]
    fn a_date_alone_is_rejected() {
        assert_eq!("2026-09-24", error("2026-09-24").value);
    }

    #[test]
    fn an_out_of_range_component_is_rejected() {
        assert_eq!(
            "2026-13-24T21:13:38+02:00",
            error("2026-13-24T21:13:38+02:00").value
        );
    }

    #[test]
    fn empty_string_is_invalid() {
        assert_eq!("", error("").value);
    }

    #[test]
    fn whitespace_is_not_trimmed() {
        let padded = format!(" {RESTIC} ");

        assert_eq!(padded, error(&padded).value);
    }

    #[test]
    fn a_space_is_accepted_instead_of_the_t_separator() {
        // jiff est plus large que RFC 3339 strict. Fige la laxité plutôt que de
        // la découvrir sur une sortie restic inattendue.
        assert_eq!(parse(SAME_IN_UTC), parse("2026-09-24 19:13:38.612491724Z"));
    }

    #[test]
    fn an_iana_zone_suffix_is_read_then_dropped() {
        let annotated = format!("{RESTIC}[Europe/Paris]");

        assert_eq!(parse(RESTIC), parse(&annotated));
    }

    #[test]
    fn the_error_reports_the_offending_value_and_a_reason() {
        let error = error("2026-09-24");

        // La formulation vient de jiff et suivra ses versions : on vérifie
        // qu'il y en a une, pas laquelle.
        assert!(!error.reason.is_empty());
        assert!(error.to_string().contains("2026-09-24"));
    }

    #[test]
    fn error_is_a_terminal_std_error() {
        let error = error("");

        assert!(std::error::Error::source(&error).is_none());
    }
}
