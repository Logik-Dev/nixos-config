use std::error::Error;
use std::{fmt::Display, str::FromStr};

use crate::SnapshotIdError::{InvalidCharacter, InvalidSize};

/// Pourquoi une chaîne n'est pas un identifiant de snapshot restic.
///
/// Les deux contrôles sont ordonnés : la taille d'abord, les caractères
/// ensuite. Une chaîne trop courte *et* non hexadécimale remonte donc
/// toujours [`InvalidSize`], jamais [`InvalidCharacter`].
#[derive(Debug, PartialEq, Eq)]
pub enum SnapshotIdError {
    /// La chaîne ne fait pas exactement 64 octets.
    ///
    /// `actual` est une longueur **en octets** (`str::len`) : une chaîne de
    /// 64 caractères dont certains sont multi-octets est rejetée ici, avec
    /// un `actual` supérieur à 64.
    InvalidSize { actual: usize },
    /// Un octet n'est pas un chiffre hexadécimal minuscule.
    ///
    /// `pos` est l'indice 0-indexé, en octets, du **premier** octet fautif —
    /// l'analyse s'arrête là, les suivants ne sont pas examinés.
    InvalidCharacter { pos: usize },
}

impl Error for SnapshotIdError {}

impl Display for SnapshotIdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSize { actual } => write!(
                f,
                "String provided is not 64 bytes long, actual size : {}",
                actual
            ),
            Self::InvalidCharacter { pos } => write!(
                f,
                "Invalid character at position {}, restic id must be hexadecimal string with lowercase characters",
                pos
            ),
        }
    }
}

/// Identifiant de snapshot restic valide par construction.
///
/// Un identifiant restic est le SHA-256 du snapshot, soit 32 octets rendus en
/// 64 caractères hexadécimaux. Seule la forme longue **minuscule** est
/// acceptée : les préfixes courts affichés par `restic snapshots` (8
/// caractères) ne sont pas des identifiants au sens de ce type, et le
/// majuscule est refusé pour qu'une seule chaîne corresponde à un identifiant
/// donné (clé stable de `HashMap`, comparaison d'octets suffisante).
///
/// La construction passe par [`FromStr`] (donc `str::parse`) ou les
/// [`TryFrom`] équivalents ; [`Display`] rerend la forme canonique, si bien que
/// `id.to_string().parse()` redonne le même identifiant et que
/// `s.parse::<SnapshotId>()?.to_string() == s` pour toute entrée acceptée.
///
/// ```
/// use lab_restore::{SnapshotId, SnapshotIdError};
///
/// let s = "ec8fefb10e18440e53c50d17c332d60da94c3f6e1b2668a333051d10dbf4c312";
/// let id: SnapshotId = s.parse()?;
/// assert_eq!(s, id.to_string());
///
/// assert_eq!(
///     Err(SnapshotIdError::InvalidSize { actual: 8 }),
///     "ec8fefb1".parse::<SnapshotId>()
/// );
/// # Ok::<(), SnapshotIdError>(())
/// ```
#[derive(Debug, PartialEq, Eq, Clone, Copy, Hash)]
pub struct SnapshotId([u8; 32]);

impl FromStr for SnapshotId {
    type Err = SnapshotIdError;

    /// Décode 64 caractères hexadécimaux minuscules en 32 octets.
    ///
    /// Contrôle la longueur ([`InvalidSize`]), puis décode paire par paire et
    /// s'arrête au premier octet non hexadécimal ([`InvalidCharacter`] avec sa
    /// position). Ne panique jamais, y compris sur de l'UTF-8 multi-octets.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        const CHARS_LEN: usize = 64;

        let len = s.len();

        if len != CHARS_LEN {
            return Err(InvalidSize { actual: len });
        }

        let mut arr = [0u8; 32];

        for ((i, current), pair) in arr.iter_mut().enumerate().zip(s.as_bytes().chunks_exact(2)) {
            let pos = i * 2;
            let upper = nibble(pair[0]).ok_or(InvalidCharacter { pos })?;
            let lower = nibble(pair[1]).ok_or(InvalidCharacter { pos: pos + 1 })?;
            *current = (upper << 4) | lower;
        }

        Ok(Self(arr))
    }
}

/// Valeur hexadécimale d'un octet ASCII, ou `None` s'il n'en est pas un.
///
/// Les majuscules ne sont pas acceptées (`b'A'..=b'F'` donne `None`), pour la
/// même raison que [`SnapshotId`] n'accepte que le minuscule.
///
/// L'octet ASCII `'f'` (102 en décimal) donne 15, `'0'` (48) donne 0 et `'1'`
/// (49) donne 1.
///
/// Privée : le décodage hexadécimal est défini une seule fois, ici, et ses deux
/// appelants ([`SnapshotId::from_str`] et [`ShortId::matches_str`]) vivent dans
/// ce module.
fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'0'..=b'9' => Some(byte - b'0'),
        _ => None,
    }
}

/// Raccourci sur [`FromStr`], pour les appels `"…".try_into()`.
impl TryFrom<&str> for SnapshotId {
    type Error = SnapshotIdError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        SnapshotId::from_str(value)
    }
}

/// Raccourci sur [`FromStr`] pour une chaîne possédée (sortie de désérialisation
/// ou de commande). La chaîne est seulement lue, jamais réutilisée.
impl TryFrom<String> for SnapshotId {
    type Error = SnapshotIdError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        SnapshotId::from_str(&value)
    }
}

/// Forme canonique : 64 caractères hexadécimaux minuscules, telle que restic
/// l'attend en argument.
impl Display for SnapshotId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for byte in self.0 {
            write!(f, "{:02x}", byte)?;
        }
        Ok(())
    }
}

/// Préfixe court d'un [`SnapshotId`], tel que `restic snapshots` l'affiche.
///
/// Les 4 premiers octets de l'identifiant, soit les 8 premiers caractères de sa
/// forme hexadécimale — `id.to_string().starts_with(&short.to_string())` est
/// donc toujours vrai.
///
/// C'est une étiquette d'affichage, pas une clé : restic ne promet rien sur
/// l'unicité de ce préfixe, et deux snapshots distincts peuvent très bien
/// partager le même `ShortId`. Les `impl` [`Eq`] et [`Hash`] sont là pour
/// regrouper *par* préfixe, pas pour identifier un snapshot.
///
/// La conversion ne va que dans un sens, par [`From`] depuis un
/// [`SnapshotId`] : les 28 octets manquants ne se reconstruisent pas. D'où
/// l'absence de [`FromStr`] ici, là où [`SnapshotId`] en a un — une chaîne de 8
/// caractères ne désigne un snapshot que relativement à un dépôt donné, c'est à
/// restic de la résoudre.
///
/// ```
/// use lab_restore::{ShortId, SnapshotId};
///
/// let s = "ec8fefb10e18440e53c50d17c332d60da94c3f6e1b2668a333051d10dbf4c312";
/// let id: SnapshotId = s.parse()?;
///
/// assert_eq!("ec8fefb1", ShortId::from(id).to_string());
/// # Ok::<(), lab_restore::SnapshotIdError>(())
/// ```
#[derive(Debug, PartialEq, Eq, Clone, Copy, Hash)]
pub struct ShortId([u8; 4]);

/// Tronque aux 4 premiers octets.
impl From<&SnapshotId> for ShortId {
    fn from(value: &SnapshotId) -> Self {
        // Un `SnapshotId` fait 32 octets : la tranche en fait exactement 4 et
        // la conversion en tableau ne peut pas échouer.
        Self(value.0[0..4].try_into().unwrap())
    }
}

/// Idem pour un [`SnapshotId`] possédé. Il est [`Copy`] : l'appelant garde le
/// sien, les deux `impl` sont interchangeables.
impl From<SnapshotId> for ShortId {
    fn from(value: SnapshotId) -> Self {
        ShortId::from(&value)
    }
}

/// Forme canonique : 8 caractères hexadécimaux minuscules, zéros de tête
/// compris — c'est le préfixe exact de ce que rend le [`Display`] de
/// [`SnapshotId`].
impl Display for ShortId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for byte in self.0 {
            write!(f, "{:02x}", byte)?;
        }
        Ok(())
    }
}

impl ShortId {
    /// Ce préfixe s'écrit-il exactement comme `s` ?
    ///
    /// Équivalent à `self.to_string() == s`, sans allouer : le contrôle a lieu
    /// une fois par snapshot du catalogue, et [`Display`] construirait une
    /// `String` de 8 octets à chaque fois pour la jeter aussitôt. On décode donc
    /// `s` vers les octets plutôt que d'encoder les octets vers une chaîne, par
    /// le même décodeur hexadécimal que [`SnapshotId::from_str`].
    ///
    /// Aussi strict que [`SnapshotId`] : `"EC8FEFB1"` ne vaut pas `"ec8fefb1"`,
    /// pour qu'une seule écriture désigne un préfixe donné. Tout ce qui n'est
    /// pas huit chiffres hexadécimaux minuscules rend `false`, UTF-8
    /// multi-octets compris, et sans jamais paniquer.
    ///
    /// Le contrôle de longueur porte la correction de l'ensemble : [`zip`]
    /// s'arrête sur la plus courte des deux suites, donc sans lui `"ec8f"`
    /// vaudrait `"ec8fefb1"` — deux octets comparés, deux ignorés, `all` vrai.
    ///
    /// [`zip`]: Iterator::zip
    ///
    /// ```
    /// use lab_restore::{ShortId, SnapshotId};
    ///
    /// let id: SnapshotId =
    ///     "ec8fefb10e18440e53c50d17c332d60da94c3f6e1b2668a333051d10dbf4c312".parse()?;
    /// let short = ShortId::from(id);
    ///
    /// assert!(short.matches_str("ec8fefb1"));
    /// assert!(!short.matches_str("EC8FEFB1"));
    /// assert!(!short.matches_str("ec8fefb"));
    /// # Ok::<(), lab_restore::SnapshotIdError>(())
    /// ```
    pub fn matches_str(&self, s: &str) -> bool {
        let bytes = s.as_bytes();
        bytes.len() == 8
            && self
                .0
                .iter()
                .zip(bytes.chunks_exact(2))
                .all(|(byte, pair)| {
                    nibble(pair[0]) == Some(byte >> 4) && nibble(pair[1]) == Some(byte & 0x0f)
                })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const VALID: &str = "ec8fefb10e18440e53c50d17c332d60da94c3f6e1b2668a333051d10dbf4c312";

    #[test]
    fn string_with_64_hexadecimal_chars_is_valid() {
        assert_eq!(VALID, SnapshotId::from_str(VALID).unwrap().to_string());
    }

    #[test]
    fn empty_string_is_invalid() {
        assert_eq!(Err(InvalidSize { actual: 0 }), SnapshotId::from_str(""));
    }

    #[test]
    fn string_with_63_chars_is_invalid() {
        let mut shrinked = String::from(VALID);
        shrinked.truncate(63);

        assert_eq!(
            Err(InvalidSize { actual: 63 }),
            SnapshotId::try_from(shrinked)
        )
    }

    #[test]
    fn string_with_65_chars_is_invalid() {
        let mut too_long = String::from(VALID);
        too_long.push('e');
        assert_eq!(
            Err(InvalidSize { actual: 65 }),
            SnapshotId::try_from(too_long)
        );
    }

    #[test]
    fn non_hexadecimal_is_invalid() {
        let not_hexadecimal = String::from(VALID).replace("f", "z");
        assert_eq!(
            Err(InvalidCharacter { pos: 3 }),
            SnapshotId::try_from(not_hexadecimal)
        );
    }

    #[test]
    fn restic_short_id_is_invalid_as_a_size() {
        assert_eq!(
            Err(InvalidSize { actual: 8 }),
            SnapshotId::try_from(&VALID[..8])
        );
    }

    #[test]
    fn size_is_checked_before_characters() {
        assert_eq!(Err(InvalidSize { actual: 3 }), SnapshotId::from_str("zzz"));
    }

    #[test]
    fn all_zeros_and_all_fs_round_trip() {
        for s in ["0".repeat(64), "f".repeat(64)] {
            assert_eq!(s, SnapshotId::from_str(&s).unwrap().to_string());
        }
    }

    #[test]
    fn every_hexadecimal_digit_decodes_to_its_value() {
        // 0x00 0x11 … 0xff : chaque chiffre hexadécimal au moins une fois, en
        // position haute comme en position basse.
        let digits: String = "0123456789abcdef".chars().flat_map(|c| [c, c]).collect();
        let s = digits.repeat(2);
        let id = SnapshotId::from_str(&s).unwrap();

        assert_eq!(
            [
                0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
                0xee, 0xff, 0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb,
                0xcc, 0xdd, 0xee, 0xff,
            ],
            id.0
        );
        assert_eq!(s, id.to_string());
    }

    #[test]
    fn uppercase_hexadecimal_is_invalid() {
        let shouting = VALID.to_uppercase();
        assert_eq!(
            Err(InvalidCharacter { pos: 0 }),
            SnapshotId::try_from(shouting)
        );
    }

    #[test]
    fn single_uppercase_char_is_invalid_at_its_position() {
        // La paire 31 porte « 12 » : on remplace le dernier caractère par un HEX majuscule
        let mut tail = String::from(&VALID[..63]);
        tail.push('B');
        assert_eq!(
            Err(InvalidCharacter { pos: 63 }),
            SnapshotId::try_from(tail)
        );
    }

    #[test]
    fn position_is_reported_for_the_first_invalid_char_only() {
        let mut two_bad = String::from(VALID).into_bytes();
        two_bad[10] = b'g';
        two_bad[40] = b'g';
        let two_bad = String::from_utf8(two_bad).unwrap();

        assert_eq!(
            Err(InvalidCharacter { pos: 10 }),
            SnapshotId::try_from(two_bad)
        );
    }

    #[test]
    fn chars_bordering_the_hexadecimal_ranges_are_invalid() {
        // Voisins immédiats de '0'..'9', 'a'..'f' et de la plage majuscule.
        for bad in ['/', ':', '`', 'g', '@', 'G'] {
            let mut s = String::from(bad);
            s.push_str(&VALID[1..]);
            assert_eq!(
                Err(InvalidCharacter { pos: 0 }),
                SnapshotId::try_from(s),
                "{bad} devrait être refusé"
            );
        }
    }

    #[test]
    fn multibyte_chars_are_rejected_without_panicking() {
        // 64 caractères, mais 65 octets : la taille est en octets.
        let accented = format!("é{}", &VALID[..63]);
        assert_eq!(
            Err(InvalidSize { actual: 65 }),
            SnapshotId::try_from(accented)
        );

        // Et quand le compte d'octets tombe juste, c'est un caractère invalide.
        let sixty_four_bytes = format!("é{}", &VALID[..62]);
        assert_eq!(64, sixty_four_bytes.len());
        assert_eq!(
            Err(InvalidCharacter { pos: 0 }),
            SnapshotId::try_from(sixty_four_bytes)
        );
    }

    #[test]
    fn whitespace_is_not_trimmed() {
        let padded = format!(" {}", &VALID[..63]);
        assert_eq!(
            Err(InvalidCharacter { pos: 0 }),
            SnapshotId::try_from(padded)
        );
    }

    #[test]
    fn parse_and_try_from_agree() {
        let from_str = SnapshotId::from_str(VALID).unwrap();

        assert_eq!(from_str, VALID.parse::<SnapshotId>().unwrap());
        assert_eq!(from_str, SnapshotId::try_from(VALID).unwrap());
        assert_eq!(from_str, SnapshotId::try_from(String::from(VALID)).unwrap());
    }

    #[test]
    fn equal_ids_hash_alike_and_differ_from_others() {
        let id = SnapshotId::from_str(VALID).unwrap();
        let same = SnapshotId::from_str(VALID).unwrap();
        let other = SnapshotId::from_str(&"0".repeat(64)).unwrap();

        assert_eq!(id, same);
        assert_ne!(id, other);

        let set = HashSet::from([id, same, other]);
        assert_eq!(2, set.len());
    }

    #[test]
    fn errors_say_what_is_wrong() {
        assert_eq!(
            "String provided is not 64 bytes long, actual size : 12",
            InvalidSize { actual: 12 }.to_string()
        );
        assert_eq!(
            "Invalid character at position 7, restic id must be hexadecimal string with lowercase characters",
            InvalidCharacter { pos: 7 }.to_string()
        );
    }

    #[test]
    fn error_is_a_std_error() {
        let boxed: Box<dyn Error> = Box::new(InvalidSize { actual: 0 });
        assert!(boxed.source().is_none());
    }

    #[test]
    fn from_snapshot_id_gives_valid_short_id() {
        let snapshot_id = SnapshotId::try_from(VALID).unwrap();
        let expected_short = &VALID[0..8];
        assert_eq!(expected_short, ShortId::from(snapshot_id).to_string());
    }

    #[test]
    fn snapshot_id_starts_with_short_id() {
        let snapshot_id = SnapshotId::try_from(VALID).unwrap();
        let short_id = ShortId::from(snapshot_id);
        assert!(snapshot_id.to_string().starts_with(&short_id.to_string()));
    }

    #[test]
    fn snapshot_id_with_different_fifth_byte_gives_same_short() {
        // Le premier « 0 » de VALID est son 10e caractère, soit le 5e octet :
        // juste après le préfixe, donc invisible pour le `ShortId`.
        let original = SnapshotId::try_from(VALID).unwrap();
        let modified_fifth = SnapshotId::try_from(VALID.replacen("0", "f", 1)).unwrap();
        let mut set = HashSet::new();
        let short_from_original = ShortId::from(original);
        let short_from_modified = ShortId::from(modified_fifth);
        set.insert(short_from_original);
        set.insert(short_from_modified);
        assert_eq!(set.len(), 1);
        assert_eq!(short_from_original, short_from_modified);
    }

    #[test]
    fn short_id_is_the_same_by_value_or_by_reference() {
        let id = SnapshotId::try_from(VALID).unwrap();

        assert_eq!(ShortId::from(&id), ShortId::from(id));
    }

    #[test]
    fn short_id_keeps_the_leading_zeros_of_its_bytes() {
        let zeros = SnapshotId::from_str(&"0".repeat(64)).unwrap();
        assert_eq!("00000000", ShortId::from(zeros).to_string());

        // Premier octet à 0x0a : le zéro de tête ne doit pas sauter.
        let one_small_byte = SnapshotId::from_str(&format!("0a{}", &VALID[2..])).unwrap();
        assert_eq!("0a8fefb1", ShortId::from(one_small_byte).to_string());
    }

    #[test]
    fn short_id_changes_with_any_character_of_the_prefix() {
        let short = ShortId::from(SnapshotId::try_from(VALID).unwrap());

        // Les deux quartets des 4 octets retenus comptent, pas seulement les
        // octets eux-mêmes.
        for pos in 0..8 {
            let mut bytes = String::from(VALID).into_bytes();
            bytes[pos] = if bytes[pos] == b'0' { b'1' } else { b'0' };
            let tweaked = SnapshotId::try_from(String::from_utf8(bytes).unwrap()).unwrap();

            assert_ne!(
                short,
                ShortId::from(tweaked),
                "le caractère {pos} devrait changer le préfixe"
            );
        }
    }

    #[test]
    fn different_prefixes_give_different_short_ids() {
        let zeros = SnapshotId::from_str(&"0".repeat(64)).unwrap();
        let effs = SnapshotId::from_str(&"f".repeat(64)).unwrap();

        let set = HashSet::from([ShortId::from(zeros), ShortId::from(effs)]);
        assert_eq!(2, set.len());
    }

    #[test]
    fn byte_comparison_agrees_with_the_string_comparison() {
        // Le cœur de la comparaison sans allocation : `matches_str` doit rendre
        // exactement ce que rendait `computed.to_string() == provided`. On le
        // vérifie sur la forme exacte, sur toutes les variantes à un caractère
        // près — hexadécimal, majuscule, non hexadécimal, multi-octets — et sur
        // les longueurs voisines.
        let computed = ShortId::from(SnapshotId::try_from(VALID).unwrap());
        let printed = computed.to_string();

        for candidate in candidates(&printed) {
            assert_eq!(
                printed == candidate,
                computed.matches_str(&candidate),
                "candidat {candidate:?}"
            );
        }
    }

    #[test]
    fn a_short_id_of_the_wrong_length_never_matches() {
        let computed = ShortId::from(SnapshotId::try_from(VALID).unwrap());

        for candidate in ["", "ec8fefb", "ec8fefb10", &"ec8fefb1".repeat(2)] {
            assert!(!computed.matches_str(candidate), "candidat {candidate:?}");
        }
    }

    #[test]
    fn every_nibble_of_the_short_id_is_compared() {
        // Les huit chiffres comptent, pas seulement les premiers : une
        // comparaison qui s'arrêterait trop tôt laisserait passer l'une de ces
        // variantes.
        let computed = ShortId::from(SnapshotId::try_from(VALID).unwrap());
        let printed = computed.to_string();

        for position in 0..printed.len() {
            let original = printed.as_bytes()[position];
            let different = if original == b'0' { '1' } else { '0' };
            let candidate = format!(
                "{}{different}{}",
                &printed[..position],
                &printed[position + 1..]
            );

            assert!(
                !computed.matches_str(&candidate),
                "la position {position} n'est pas comparée ({candidate})"
            );
        }
    }

    #[test]
    fn multibyte_short_id_is_rejected_without_panicking() {
        // Huit octets, quatre caractères : la longueur en octets passe le
        // premier contrôle, c'est le décodage qui refuse.
        let computed = ShortId::from(SnapshotId::try_from(VALID).unwrap());
        let multibyte = "éééé";

        assert_eq!(8, multibyte.len());
        assert!(!computed.matches_str(multibyte));
    }

    /// Les chaînes à confronter à la forme imprimée : elle-même, la chaîne
    /// vide, toutes les variantes à un caractère près et les deux longueurs
    /// voisines. `printed` est de l'ASCII, le découpage par octets est donc sûr.
    fn candidates(printed: &str) -> Vec<String> {
        let mut candidates = vec![String::from(printed), String::new()];

        for position in 0..printed.len() {
            for replacement in "0123456789abcdefABCDEFzé ".chars() {
                candidates.push(format!(
                    "{}{replacement}{}",
                    &printed[..position],
                    &printed[position + 1..]
                ));
            }
        }

        candidates.push(String::from(&printed[..printed.len() - 1]));
        candidates.push(format!("{printed}0"));
        candidates
    }
}
