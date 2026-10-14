//! Snapshots restic : désérialisation de `restic snapshots --json`, puis
//! validation.
//!
//! Le module sépare deux représentations. [`RawSnapshot`] épouse le JSON de
//! restic sans rien promettre ; [`Snapshot`] est le même snapshot une fois ses
//! invariants vérifiés, et c'est le seul des deux qui sorte du crate. Le
//! passage de l'un à l'autre est un [`TryFrom`], donc le seul endroit où un
//! snapshot douteux puisse être refusé.
//!
//! Les deux erreurs suivent ce découpage : [`SnapshotError`] porte sur **un**
//! snapshot, [`ParseError`] sur le **document** entier.

use std::{fmt::Display, str::FromStr};

use serde::Deserialize;

use crate::{
    ShortId, SnapshotId, SnapshotIdError, Timestamp, TimestampError,
    snapshot::SnapshotError::{EmptyField, InvalidId, InvalidTime, ShortIdMismatch},
};

/// Pourquoi un snapshot du JSON restic est refusé.
///
/// Ne couvre que les données *contradictoires*, pas les données *pauvres* : un
/// `paths` vide ou un `tags` absent sont acceptés (cf. [`Snapshot`]). Les trois
/// variantes signalent donc une sortie restic corrompue ou mal lue, pas un
/// snapshot inhabituel.
///
/// Le type reste comparable ([`PartialEq`]) parce que ses variantes sont des
/// données pures, ce qui permet de l'asserter directement en test. C'est
/// précisément ce que [`ParseError`] ne peut pas offrir.
#[derive(Debug, PartialEq, Eq)]
pub enum SnapshotError {
    /// Le champ `id` n'est pas un identifiant restic valide.
    ///
    /// La cause exacte est dans le [`SnapshotIdError`], également accessible
    /// via [`Error::source`](std::error::Error::source).
    InvalidId(SnapshotIdError),
    /// Le champ `short_id` ne correspond pas au préfixe de `id`.
    ///
    /// `short_id` est une donnée redondante : restic la dérive de `id`. Un
    /// désaccord entre les deux ne décrit aucun snapshot réel et trahit une
    /// sortie tronquée ou recomposée à la main.
    ///
    /// `expected` est le [`ShortId`] calculé depuis `id` — la valeur de
    /// confiance ; `found` est la chaîne reçue, conservée telle quelle puisque
    /// rien ne garantit qu'elle soit un `ShortId` bien formé.
    ShortIdMismatch { expected: ShortId, found: String },
    /// Un champ obligatoire est vide ou ne contient que des espaces.
    ///
    /// `field` est le nom du champ tel qu'il apparaît dans le JSON restic.
    /// Seul `"hostname"` est contrôlé à ce jour : c'est ce qui distingue deux
    /// snapshots par ailleurs identiques, et restic le renseigne toujours.
    EmptyField { field: &'static str },
    /// Le champ `time` ne désigne pas un instant.
    ///
    /// La cause exacte est dans le [`TimestampError`], également accessible
    /// via [`Error::source`](std::error::Error::source).
    InvalidTime(TimestampError),
}

impl Display for SnapshotError {
    /// Ne décrit que la couche courante : la cause d'un [`InvalidId`] est dans
    /// [`Error::source`](std::error::Error::source), la recopier ici la ferait
    /// apparaître deux fois à l'affichage d'une chaîne d'erreurs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidId(_) => write!(f, "invalid snapshot id"),
            Self::EmptyField { field } => write!(f, "field {field} is empty"),
            Self::InvalidTime(_) => write!(f, "invalid timestamp"),
            Self::ShortIdMismatch { expected, found } => write!(
                f,
                "provided short_id : {found} does not match expected : {expected}"
            ),
        }
    }
}

impl std::error::Error for SnapshotError {
    /// Expose la cause sous-jacente de [`InvalidId`] et [`InvalidTime`], rien
    /// pour les deux variantes qui sont des causes terminales.
    ///
    /// Le `match` est exhaustif plutôt que fermé par `_ => None` : toute
    /// variante ajoutée ici devra trancher explicitement si elle a une cause.
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidId(e) => Some(e),
            Self::InvalidTime(e) => Some(e),
            Self::ShortIdMismatch { .. } | Self::EmptyField { .. } => None,
        }
    }
}

/// Pourquoi la sortie de `restic snapshots --json` n'a pas pu être lue.
///
/// Une couche au-dessus de [`SnapshotError`] : l'échec porte sur le document,
/// qu'il soit syntaxique ([`Json`](ParseError::Json)) ou localisé à un snapshot
/// ([`Snapshot`](ParseError::Snapshot)).
///
/// Volontairement pas [`PartialEq`] : `serde_json::Error` ne l'implémente pas,
/// et comparer deux erreurs de parsing n'a pas de sens. En test, passer par
/// `matches!` plutôt que `assert_eq!`.
#[derive(Debug)]
pub enum ParseError {
    /// L'entrée n'est pas un tableau JSON de snapshots.
    ///
    /// Couvre aussi bien le JSON invalide que le JSON valide de mauvaise forme
    /// (un objet au lieu d'un tableau, un `paths` qui n'est pas une liste de
    /// chaînes…). `serde_json::Error` conserve la catégorie, la ligne et la
    /// colonne.
    Json(serde_json::Error),
    /// Un snapshot du tableau n'a pas passé la validation.
    ///
    /// `index` est sa position 0-indexée dans le tableau JSON, soit la seule
    /// manière de le désigner : son `id` n'est justement pas digne de
    /// confiance. `source` dit ce qui n'allait pas.
    Snapshot { index: usize, source: SnapshotError },
}

impl Display for ParseError {
    /// Ne décrit que la couche courante : la cause est dans
    /// [`Error::source`](std::error::Error::source), la recopier ici la ferait
    /// apparaître deux fois à l'affichage d'une chaîne d'erreurs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(_) => write!(f, "malformed restic json output"),
            Self::Snapshot { index, .. } => write!(f, "invalid snapshot at index {index}"),
        }
    }
}

impl std::error::Error for ParseError {
    /// Les deux variantes ont une cause, d'où la chaîne complète
    /// `ParseError` → [`SnapshotError`] → [`SnapshotIdError`] ou
    /// [`TimestampError`].
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(e) => Some(e),
            Self::Snapshot { source, .. } => Some(source),
        }
    }
}

/// Permet le `?` sur [`serde_json::from_str`] dans [`snapshots_from_str`].
///
/// Seule conversion implicite du module, parce qu'elle est sans ambiguïté. Il
/// n'y a délibérément pas de `From<SnapshotError>` : construire un
/// [`ParseError::Snapshot`] exige un `index`, que seul l'appelant connaît, et un
/// `?` silencieux le perdrait.
impl From<serde_json::Error> for ParseError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

/// Un snapshot tel que `restic snapshots --json` le rend, avant validation.
///
/// Calque du JSON, donc entièrement en `String` : c'est le rôle de ce type
/// d'accepter n'importe quelle sortie syntaxiquement correcte, et celui de
/// [`Snapshot`] de la refuser. Il reste privé pour que cette porte soit la
/// seule — un `RawSnapshot` ne s'échappe jamais du module.
///
/// Les champs absents de la liste sont ignorés par serde — `tree`, `parent`,
/// `username`, `program_version` et `summary` pour restic 0.19.1 — ce qui laisse
/// restic enrichir ou alléger sa sortie sans casser la lecture. Les fixtures de
/// `tests/fixtures` en conservent une trace réelle.
#[derive(Deserialize)]
struct RawSnapshot {
    /// SHA-256 du snapshot, 64 caractères hexadécimaux attendus.
    id: String,
    /// Préfixe court affiché par restic, 8 caractères attendus. Redondant avec
    /// `id`, d'où le contrôle de cohérence à la validation.
    short_id: String,
    /// Hôte sur lequel la sauvegarde a tourné.
    hostname: String,
    /// Chemins sauvegardés. Peut être vide.
    paths: Vec<String>,
    /// Étiquettes `restic backup --tag`. Absent quand il n'y en a pas, d'où
    /// l'[`Option`] : serde la remplit à `None` si la clé manque.
    tags: Option<Vec<String>>,
    /// Horodatage de la sauvegarde, décodé en [`Timestamp`] à la validation.
    time: String,
}

/// Un snapshot restic dont les invariants sont vérifiés.
///
/// Obtenu uniquement par [`snapshots_from_str`], donc : `id` est un
/// [`SnapshotId`] valide, `short_id` en est bien le préfixe, `hostname` n'est
/// pas vide et `time` est un instant, comparable aux autres.
///
/// Ce qui n'est **pas** garanti, et volontairement : `paths` peut être vide et
/// `tags` absent. Ce type sert à *cataloguer*
/// — lister, chercher, afficher — et aucune de ces opérations n'a besoin de ces
/// invariants. Les imposer ici aurait un coût disproportionné : la lecture étant
/// tout-ou-rien, un seul snapshot atypique rendrait le catalogue entier
/// illisible, donc rien de restaurable. Un `paths` non vide est une précondition
/// du *plan de restauration*, et c'est là qu'elle sera exigée.
#[derive(Debug, PartialEq, Eq)]
pub struct Snapshot {
    id: SnapshotId,
    short_id: ShortId,
    hostname: String,
    paths: Vec<String>,
    tags: Option<Vec<String>>,
    time: Timestamp,
}

/// Lecture des champs. Rien n'est modifiable : un [`Snapshot`] décrit une
/// sauvegarde déjà prise, et ses invariants ne tiennent que parce que la
/// construction est le seul point d'entrée.
impl Snapshot {
    /// L'identifiant complet, celui à passer à `restic restore`.
    ///
    /// Rendu par valeur, [`SnapshotId`] étant [`Copy`] — l'appelant n'a pas à
    /// emprunter le snapshot pour en garder l'identifiant.
    pub fn id(&self) -> SnapshotId {
        self.id
    }

    /// Le préfixe court, tel que `restic snapshots` l'affiche.
    ///
    /// Dérivé de [`id`](Snapshot::id), donc toujours son préfixe. À réserver à
    /// l'affichage : restic ne promet pas son unicité, cf. [`ShortId`].
    pub fn short_id(&self) -> ShortId {
        self.short_id
    }

    /// L'hôte sur lequel la sauvegarde a tourné. Jamais vide.
    pub fn hostname(&self) -> &str {
        &self.hostname
    }

    /// Les chemins sauvegardés. **Possiblement vide**, cf. [`Snapshot`].
    pub fn paths(&self) -> &[String] {
        &self.paths
    }

    /// Les étiquettes `restic backup --tag`, `None` si la clé était absente.
    ///
    /// L'[`Option`] est conservée plutôt qu'aplatie en tranche vide : « restic
    /// n'a pas émis le champ » et « le snapshot n'a aucune étiquette » restent
    /// deux faits distincts, et seul le premier est ce que rendent nos dépôts.
    pub fn tags(&self) -> Option<&[String]> {
        self.tags.as_deref()
    }

    /// L'instant de la sauvegarde.
    ///
    /// Rendu par valeur, [`Timestamp`] étant [`Copy`]. Comparable et ordonnable
    /// : trier des snapshots par `time` donne l'ordre chronologique quel que
    /// soit le décalage horaire que restic avait écrit. Son [`Display`] rend de
    /// l'UTC, pas la chaîne d'origine.
    pub fn time(&self) -> Timestamp {
        self.time
    }
}

impl TryFrom<RawSnapshot> for Snapshot {
    type Error = SnapshotError;

    /// Valide un [`RawSnapshot`] : `id`, la cohérence de `short_id`, `time`,
    /// puis `hostname`.
    ///
    /// L'ordre est observable, la première erreur rencontrée étant rendue sans
    /// que les suivantes soient examinées. Les deux premiers contrôles
    /// s'enchaînent — `short_id` est comparé au préfixe recalculé depuis l'`id`
    /// déjà décodé — les deux derniers sont indépendants et pourraient être
    /// permutés.
    ///
    /// `short_id` n'est pas repris du JSON mais **dérivé** de l'`id` : le champ
    /// reçu ne sert qu'à détecter un désaccord ([`ShortIdMismatch`]), par
    /// [`ShortId::matches_str`] qui compare sans allouer. Les champs `paths` et
    /// `tags` sont les seuls transportés sans contrôle, cf. [`Snapshot`].
    fn try_from(raw: RawSnapshot) -> Result<Self, Self::Error> {
        let id = SnapshotId::try_from(raw.id).map_err(InvalidId)?;
        let short_id: ShortId = id.into();
        let hostname = raw.hostname;
        let paths = raw.paths;

        if !short_id.matches_str(&raw.short_id) {
            return Err(ShortIdMismatch {
                expected: short_id,
                found: raw.short_id,
            });
        };

        let time = Timestamp::from_str(&raw.time).map_err(InvalidTime)?;

        if hostname.trim().is_empty() {
            return Err(EmptyField { field: "hostname" });
        }

        Ok(Self {
            id,
            short_id,
            hostname,
            paths,
            time,
            tags: raw.tags,
        })
    }
}

/// Lit la sortie de `restic snapshots --json` en snapshots validés.
///
/// Tout-ou-rien : un seul snapshot invalide fait échouer l'ensemble, avec son
/// `index` dans le tableau. L'ordre du JSON est préservé.
///
/// # Errors
///
/// [`ParseError::Json`] si l'entrée n'est pas un tableau JSON de snapshots,
/// [`ParseError::Snapshot`] si l'un d'eux ne passe pas la validation décrite
/// par [`Snapshot`].
///
/// ```
/// use lab_restore::{ParseError, snapshots_from_str};
///
/// // Snapshot réel du dépôt `traefik`, `summary` abrégé : les champs non
/// // repris sont ignorés, et `tags` est absent faute d'étiquette.
/// let json = r#"[
///   {
///     "time": "2026-09-24T21:13:38.612491724+02:00",
///     "tree": "0e1c86008a60640f09cae91756f6d31a0916022db74512c4793a917599c0fc68",
///     "paths": ["/mnt/ultra/traefik"],
///     "hostname": "hyper",
///     "username": "root",
///     "program_version": "restic 0.19.1",
///     "summary": { "files_new": 1, "data_added": 419003 },
///     "id": "ec8fefb10e18440e53c50d17c332d60da94c3f6e1b2668a333051d10dbf4c312",
///     "short_id": "ec8fefb1"
///   }
/// ]"#;
///
/// let snapshots = snapshots_from_str(json)?;
///
/// assert_eq!(1, snapshots.len());
/// assert_eq!("hyper", snapshots[0].hostname());
/// assert_eq!(["/mnt/ultra/traefik"], *snapshots[0].paths());
/// assert_eq!("ec8fefb1", snapshots[0].short_id().to_string());
/// assert_eq!(None, snapshots[0].tags());
///
/// // Un `short_id` qui contredit l'`id` est refusé, localisé par son index.
/// let incoherent = json.replace("ec8fefb1\"", "deadbeef\"");
/// assert!(matches!(
///     snapshots_from_str(&incoherent),
///     Err(ParseError::Snapshot { index: 0, .. })
/// ));
/// # Ok::<(), ParseError>(())
/// ```
pub fn snapshots_from_str(s: &str) -> Result<Vec<Snapshot>, ParseError> {
    let raws: Vec<RawSnapshot> = serde_json::from_str(s)?;
    raws.into_iter()
        .enumerate()
        .map(|(index, raw)| {
            Snapshot::try_from(raw).map_err(|source| ParseError::Snapshot { index, source })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Premier snapshot réel du dépôt `traefik`, cf. `tests/fixtures`.
    const VALID_ID: &str = "ec8fefb10e18440e53c50d17c332d60da94c3f6e1b2668a333051d10dbf4c312";

    /// L'horodatage de `MINIMAL`, tel que [`Timestamp`] le rend.
    const SAME_TIME_IN_UTC: &str = "2026-09-24T19:13:38.612491724Z";

    /// Tableau d'un seul snapshot, réduit aux six champs que lit
    /// [`RawSnapshot`]. Les tests en dérivent leurs cas par `replace`.
    const MINIMAL: &str = r#"[
      {
        "id": "ec8fefb10e18440e53c50d17c332d60da94c3f6e1b2668a333051d10dbf4c312",
        "short_id": "ec8fefb1",
        "hostname": "hyper",
        "paths": ["/mnt/ultra/traefik"],
        "time": "2026-09-24T21:13:38.612491724+02:00"
      }
    ]"#;

    /// Les snapshots d'une entrée valide, ou échec du test.
    fn parsed(json: &str) -> Vec<Snapshot> {
        snapshots_from_str(json).expect("l'entrée devait être valide")
    }

    /// L'index et la cause d'un [`ParseError::Snapshot`], ou échec du test.
    fn rejected(json: &str) -> (usize, SnapshotError) {
        match snapshots_from_str(json) {
            Err(ParseError::Snapshot { index, source }) => (index, source),
            other => panic!("attendu ParseError::Snapshot, obtenu {other:?}"),
        }
    }

    /// Les [`Display`] de la chaîne d'erreurs, du plus externe au plus interne.
    fn chain(error: &dyn std::error::Error) -> Vec<String> {
        let mut messages = vec![error.to_string()];
        let mut current = error.source();

        while let Some(error) = current {
            messages.push(error.to_string());
            current = error.source();
        }

        messages
    }

    #[test]
    fn minimal_snapshot_is_parsed() {
        let snapshots = parsed(MINIMAL);

        assert_eq!(1, snapshots.len());
        assert_eq!("hyper", snapshots[0].hostname);
        assert_eq!(["/mnt/ultra/traefik"], *snapshots[0].paths);
        assert_eq!(
            Timestamp::from_str("2026-09-24T21:13:38.612491724+02:00").unwrap(),
            snapshots[0].time
        );
    }

    #[test]
    fn short_id_is_derived_from_id_not_copied_from_json() {
        let id: SnapshotId = VALID_ID.parse().unwrap();

        assert_eq!(ShortId::from(id), parsed(MINIMAL)[0].short_id);
    }

    #[test]
    fn unknown_fields_are_ignored() {
        // Les champs que restic 0.19.1 émet en plus des six lus.
        let verbose = MINIMAL.replace(
            r#""hostname": "hyper","#,
            r#""hostname": "hyper",
            "tree": "0e1c86008a60640f09cae91756f6d31a0916022db74512c4793a917599c0fc68",
            "parent": "732598b892e2ab4f1ffa9f2d8e0e9e6cae8298134070da110cc633c9047609c1",
            "username": "root",
            "program_version": "restic 0.19.1",
            "summary": { "files_new": 1, "data_added": 419003 },"#,
        );

        assert_eq!(parsed(MINIMAL), parsed(&verbose));
    }

    #[test]
    fn missing_tags_is_none() {
        assert_eq!(None, parsed(MINIMAL)[0].tags);
    }

    #[test]
    fn null_tags_is_none() {
        let tagged = MINIMAL.replace(
            r#""hostname": "hyper","#,
            r#""hostname": "hyper", "tags": null,"#,
        );
        assert!(parsed(&tagged)[0].tags.is_none())
    }

    #[test]
    fn tags_are_kept_when_present() {
        let tagged = MINIMAL.replace(
            r#""hostname": "hyper","#,
            r#""hostname": "hyper", "tags": ["daily", "config"],"#,
        );

        assert_eq!(
            Some(vec![String::from("daily"), String::from("config")]),
            parsed(&tagged)[0].tags
        );
    }

    #[test]
    fn empty_tags_array_is_not_confused_with_an_absent_one() {
        // restic omet la clé plutôt que d'émettre `[]`, mais les deux formes
        // sont distinctes à la lecture et aucune n'est une erreur.
        let empty = MINIMAL.replace(
            r#""hostname": "hyper","#,
            r#""hostname": "hyper", "tags": [],"#,
        );

        assert_eq!(Some(vec![]), parsed(&empty)[0].tags);
    }

    #[test]
    fn empty_paths_is_accepted() {
        // Choix délibéré, cf. `Snapshot` : la lecture étant tout-ou-rien, un
        // snapshot sans chemin ne doit pas rendre le catalogue illisible. La
        // contrainte appartient au plan de restauration.
        let no_paths = MINIMAL.replace(r#"["/mnt/ultra/traefik"]"#, "[]");

        assert!(parsed(&no_paths)[0].paths.is_empty());
    }

    #[test]
    fn empty_path_string_is_accepted() {
        let blank = MINIMAL.replace(r#""/mnt/ultra/traefik""#, r#""""#);

        assert_eq!([""], *parsed(&blank)[0].paths);
    }

    #[test]
    fn empty_array_holds_no_snapshot() {
        assert_eq!(0, parsed("[]").len());
    }

    #[test]
    fn order_of_the_json_array_is_preserved() {
        let second_id = "c4e6ea68d10a62bc964c3c0d5c8d30e5c701eb150f025b62d60109fcc10d2e7c";
        let second = MINIMAL
            .replace(VALID_ID, second_id)
            .replace("ec8fefb1\"", "c4e6ea68\"");
        let both = format!("[{},{}]", first_element(MINIMAL), first_element(&second));

        let snapshots = parsed(&both);

        assert_eq!(2, snapshots.len());
        assert_eq!(VALID_ID, snapshots[0].id.to_string());
        assert_eq!(second_id, snapshots[1].id.to_string());
    }

    #[test]
    fn invalid_id_is_rejected_with_its_cause() {
        let short = MINIMAL.replace(VALID_ID, "ec8fefb1");

        assert_eq!(
            (0, InvalidId(SnapshotIdError::InvalidSize { actual: 8 })),
            rejected(&short)
        );
    }

    #[test]
    fn short_id_contradicting_the_id_is_rejected() {
        let id: SnapshotId = VALID_ID.parse().unwrap();
        let incoherent = MINIMAL.replace("ec8fefb1\"", "deadbeef\"");

        assert_eq!(
            (
                0,
                ShortIdMismatch {
                    expected: ShortId::from(id),
                    found: String::from("deadbeef"),
                }
            ),
            rejected(&incoherent)
        );
    }

    #[test]
    fn empty_hostname_is_rejected() {
        let anonymous = MINIMAL.replace(r#""hyper""#, r#""""#);

        assert_eq!((0, EmptyField { field: "hostname" }), rejected(&anonymous));
    }

    #[test]
    fn whitespace_only_hostname_is_rejected() {
        let blank = MINIMAL.replace(r#""hyper""#, r#""  \t ""#);

        assert_eq!((0, EmptyField { field: "hostname" }), rejected(&blank));
    }

    #[test]
    fn an_unparsable_time_is_rejected_with_its_cause() {
        let no_offset = MINIMAL.replace(".612491724+02:00", "");

        let (index, source) = rejected(&no_offset);

        assert_eq!(0, index);
        assert_eq!(
            InvalidTime(
                "2026-09-24T21:13:38"
                    .parse::<Timestamp>()
                    .expect_err("un horodatage sans décalage devait être refusé")
            ),
            source
        );
    }

    #[test]
    fn the_time_is_normalised_to_an_instant() {
        // Le décalage écrit par restic ne survit pas à la lecture : deux
        // snapshots identiques au décalage près sont le même instant.
        let in_utc = MINIMAL.replace("2026-09-24T21:13:38.612491724+02:00", SAME_TIME_IN_UTC);

        assert_eq!(parsed(MINIMAL), parsed(&in_utc));
    }

    #[test]
    fn snapshots_can_be_ordered_by_time() {
        // Ce que le champ typé rend possible : les deux horodatages ci-dessous
        // sont dans l'ordre inverse si on les compare comme des chaînes.
        let later = MINIMAL.replace(
            "2026-09-24T21:13:38.612491724+02:00",
            "2026-09-24T20:00:00Z",
        );
        let unordered = format!("[{},{}]", first_element(&later), first_element(MINIMAL));
        let mut snapshots = parsed(&unordered);

        snapshots.sort_by_key(Snapshot::time);
        let times: Vec<String> = snapshots.iter().map(|s| s.time().to_string()).collect();

        assert_eq!([SAME_TIME_IN_UTC, "2026-09-24T20:00:00Z"], *times);
    }

    #[test]
    fn the_time_is_checked_before_the_hostname() {
        // L'ordre des deux derniers contrôles est arbitraire mais observable :
        // ce test dit lequel est en vigueur, pour qu'une permutation se voie.
        let both_wrong = MINIMAL
            .replace(".612491724+02:00", "")
            .replace(r#""hyper""#, r#""""#);

        let (_, source) = rejected(&both_wrong);

        assert!(
            matches!(source, InvalidTime(_)),
            "attendu InvalidTime, obtenu {source:?}"
        );
    }

    #[test]
    fn index_locates_the_faulty_snapshot() {
        let faulty = MINIMAL.replace(r#""hyper""#, r#""""#);
        let three = format!(
            "[{},{},{}]",
            first_element(MINIMAL),
            first_element(&faulty),
            first_element(MINIMAL)
        );

        assert_eq!((1, EmptyField { field: "hostname" }), rejected(&three));
    }

    #[test]
    fn validation_stops_at_the_first_faulty_snapshot() {
        // Le second défaut est d'une autre nature : s'il remontait, c'est que
        // la validation ne court-circuite pas.
        let no_hostname = MINIMAL.replace(r#""hyper""#, r#""""#);
        let bad_id = MINIMAL.replace(VALID_ID, "ec8fefb1");
        let both = format!(
            "[{},{}]",
            first_element(&no_hostname),
            first_element(&bad_id)
        );

        assert_eq!((0, EmptyField { field: "hostname" }), rejected(&both));
    }

    #[test]
    fn truncated_json_is_a_json_error() {
        assert_json_error(r#"[{"id": "ec8fefb1"#);
    }

    #[test]
    fn object_instead_of_array_is_a_json_error() {
        assert_json_error(MINIMAL.trim().trim_start_matches('[').trim_end_matches(']'));
    }

    #[test]
    fn wrong_field_type_is_a_json_error() {
        // `paths` est une liste : une chaîne est refusée à la désérialisation,
        // avant toute validation.
        assert_json_error(&MINIMAL.replace(r#"["/mnt/ultra/traefik"]"#, r#""/mnt/ultra/traefik""#));
    }

    #[test]
    fn missing_required_field_is_a_json_error() {
        assert_json_error(&MINIMAL.replace(r#""hostname": "hyper","#, ""));
    }

    #[test]
    fn null_is_a_json_error() {
        // restic 0.19.1 rend `[]` sur un résultat vide, vérifié sur le dépôt
        // `traefik` avec `--host inexistant` : `null` n'est donc pas une sortie
        // attendue, et ce test fige le fait qu'elle serait signalée comme
        // malformée plutôt que lue comme un dépôt vide.
        assert_json_error("null");
    }

    #[test]
    fn the_id_error_chain_names_each_layer_exactly_once() {
        let short = MINIMAL.replace(VALID_ID, "ec8fefb1");
        let error = snapshots_from_str(&short).expect_err("l'id devait être refusé");

        assert_eq!(
            [
                "invalid snapshot at index 0",
                "invalid snapshot id",
                "String provided is not 64 bytes long, actual size : 8",
            ],
            *chain(&error)
        );
    }

    #[test]
    fn uppercase_short_id_is_rejected_and_reported_as_received() {
        let id: SnapshotId = VALID_ID.parse().unwrap();
        let shouting = MINIMAL.replace("ec8fefb1\"", "EC8FEFB1\"");

        assert_eq!(
            (
                0,
                ShortIdMismatch {
                    expected: ShortId::from(id),
                    found: String::from("EC8FEFB1"),
                }
            ),
            rejected(&shouting)
        );
    }

    #[test]
    fn truncated_short_id_is_rejected() {
        let truncated = MINIMAL.replace("ec8fefb1\"", "ec8fefb\"");

        assert_eq!(
            (
                0,
                ShortIdMismatch {
                    expected: ShortId::from(VALID_ID.parse::<SnapshotId>().unwrap()),
                    found: String::from("ec8fefb"),
                }
            ),
            rejected(&truncated)
        );
    }

    #[test]
    fn the_time_error_chain_names_each_layer_exactly_once() {
        let no_offset = MINIMAL.replace(".612491724+02:00", "");
        let error = snapshots_from_str(&no_offset).expect_err("l'horodatage devait être refusé");
        let chain = chain(&error);

        assert_eq!(3, chain.len(), "chaîne : {chain:?}");

        // Les deux premières couches sont les nôtres, assertables au mot près.
        assert_eq!(
            ["invalid snapshot at index 0", "invalid timestamp"],
            chain[..2]
        );

        // La troisième vient de jiff : on vérifie qu'elle nomme la valeur
        // fautive, pas sa formulation, cf. `TimestampError`.
        assert!(
            chain[2].contains("2026-09-24T21:13:38"),
            "la cause ne nomme pas la valeur refusée : {}",
            chain[2]
        );
        assert_ne!(chain[1], chain[2]);
    }

    /// Le seul élément d'un tableau d'un snapshot, accolades comprises, pour
    /// recomposer des tableaux à plusieurs éléments.
    fn first_element(json: &str) -> &str {
        json.trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .trim()
    }

    /// Vérifie que l'entrée échoue à la désérialisation, pas à la validation.
    fn assert_json_error(json: &str) {
        let error = snapshots_from_str(json);

        assert!(
            matches!(error, Err(ParseError::Json(_))),
            "attendu ParseError::Json, obtenu {error:?}"
        );
    }
}
