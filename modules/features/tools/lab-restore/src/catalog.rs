use std::{collections::BTreeMap, fmt::Display, path::Path, str::FromStr};

use crate::{ShortId, Snapshot};

/// La cible « géographique » d'une sauvegarde.
///
/// Les deux dépôts que `restic.nix` tient pour chaque source, et rien d'autre :
/// il n'existe pas de troisième copie sur site, `/mnt/local` étant un volume du
/// disque système, donc pas un domaine de panne distinct.
///
/// L'ordre dérivé suit la proximité physique — [`Usb`](Target::Usb) avant
/// [`Hetzner`](Target::Hetzner) — ce qui est aussi l'ordre dans lequel on veut
/// restaurer : le disque local d'abord, l'offsite quand il a disparu.
///
/// Les noms acceptés sont ceux dont `restic.nix` indexe ses dépôts, en
/// minuscules et sans tolérance : une seule écriture désigne une cible, comme
/// pour [`SnapshotId`](crate::SnapshotId).
///
/// ```
/// use lab_restore::Target;
///
/// let target: Target = "usb".parse()?;
/// assert_eq!(Target::Usb, target);
/// assert_eq!("usb", target.as_str());
///
/// // Le disque local passe avant l'offsite.
/// assert!(Target::Usb < Target::Hetzner);
///
/// // Rien d'autre que la forme exacte.
/// assert_eq!(
///     "invalid target provided : USB",
///     "USB".parse::<Target>().unwrap_err().to_string()
/// );
/// # Ok::<(), lab_restore::TargetError>(())
/// ```
#[derive(Debug, PartialOrd, Ord, PartialEq, Eq, Clone, Copy, Hash)]
pub enum Target {
    /// Disque externe dédié, sur site (`/mnt/usb/restic/<source>`).
    Usb,
    /// Storage Box Hetzner, hors site, atteint en sftp
    /// (`sftp:<user>@<host>:/home/restic/<source>`).
    Hetzner,
}

impl Target {
    /// Le nom canonique de la cible, celui qu'attend [`FromStr`].
    ///
    /// `'static` et non lié à `&self` : les deux noms sont des littéraux, donc
    /// la chaîne rendue survit au `Target` dont elle vient.
    ///
    /// Ce `match` est exhaustif, donc vérifié par le compilateur — c'est la
    /// seule des deux tables du module à l'être, cf.
    /// [`from_str`](Target::from_str).
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Usb => "usb",
            Self::Hetzner => "hetzner",
        }
    }
}

impl FromStr for Target {
    type Err = TargetError;

    /// Lit un nom de cible tel qu'il s'écrit dans la configuration et sur la
    /// ligne de commande.
    ///
    /// Seules les formes exactes rendues par [`as_str`](Target::as_str) sont
    /// acceptées : ni majuscules, ni espaces de bordure, pour qu'une seule
    /// écriture désigne une cible — même règle que
    /// [`SnapshotId`](crate::SnapshotId).
    ///
    /// # Ce que le compilateur ne vérifie pas
    ///
    /// C'est une **seconde table**, jumelle de celle de
    /// [`as_str`](Target::as_str) : chaque nom est écrit deux fois dans le
    /// module, et rien n'oblige les deux sens à s'accorder. Un motif de `match`
    /// devant être une constante, il n'y a pas moyen d'écrire
    /// `Target::Usb.as_str() => …` ; et le bras `_` rend ce `match`
    /// non exhaustif par nature, donc une variante ajoutée serait **illisible
    /// sans aucun avertissement**, alors que son `as_str` fonctionnerait.
    ///
    /// Deux choix assumés plutôt que subis. Une troisième cible serait un
    /// changement d'architecture du homelab — il n'existe pas de troisième
    /// domaine de panne, cf. [`Target`] — et non une édition de routine ; et le
    /// compilateur n'est pas muet, le `match` exhaustif de `as_str` cassant
    /// vingt lignes plus haut. Les deux parades qui fermeraient vraiment le
    /// trou seraient de dériver l'enum d'une liste unique (`macro_rules!`) ou
    /// d'engendrer cette liste depuis l'enum (`strum::VariantArray`).
    ///
    /// Le filet, ici, est le test de round-trip : c'est lui, et lui seul, qui
    /// constate que les deux tables s'accordent.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "usb" => Ok(Self::Usb),
            "hetzner" => Ok(Self::Hetzner),
            _ => Err(TargetError(s.to_string())),
        }
    }
}

/// Raccourci sur [`FromStr`] pour une chaîne possédée (argument de CLI ou
/// sortie de désérialisation). La chaîne est seulement lue, jamais réutilisée.
impl TryFrom<String> for Target {
    type Error = TargetError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Target::from_str(&value)
    }
}

/// Rend le nom canonique, en déléguant à [`as_str`](Target::as_str) — les deux
/// ne peuvent donc pas diverger. Préférer `as_str` quand il faut un
/// `&'static str` sans allouer ; `Display` quand la cible s'insère dans un
/// `write!` ou un message.
impl Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Raccourci sur [`FromStr`], pour les appels `"…".try_into()`.
impl TryFrom<&str> for Target {
    type Error = TargetError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::from_str(value)
    }
}

/// La chaîne reçue ne désigne aucune [`Target`].
///
/// Erreur terminale : elle n'a pas de cause, la valeur fautive étant tout ce
/// qu'il y a à dire. Elle est conservée telle quelle — espaces et casse
/// compris — pour que le message rende exactement ce qui a été saisi.
#[derive(Debug, PartialEq, Eq)]
pub struct TargetError(String);

/// Rien à exposer de plus que [`Display`] : la variante est terminale, son
/// [`source`](std::error::Error::source) est donc `None`. L'`impl` est là pour
/// que l'erreur se compose comme les quatre autres du crate — remontable par
/// `?`, plaçable dans un `Box<dyn Error>`, utilisable comme cause.
impl std::error::Error for TargetError {}

/// Nomme la valeur refusée, sans énumérer les formes acceptées : celles-ci
/// relèvent de l'aide de la commande, pas du message d'erreur.
impl Display for TargetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid target provided : {}", self.0)
    }
}

/// Le critère par lequel on désigne un snapshot dans un dépôt.
///
/// **Aucun** n'est garanti unique, pas même
/// [`Latest`](SnapshotSelector::Latest) : c'est pour ça que [`Repo::resolve`]
/// rend une [`Resolution`] à trois cas plutôt qu'un `Option`. Un critère qui
/// désigne plusieurs snapshots n'est pas une erreur, c'est une question à
/// reposer à l'utilisateur.
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum SnapshotSelector {
    /// Le snapshot le plus récent du dépôt, par [`Timestamp`](crate::Timestamp)
    /// — donc par instant réel, quel que soit le décalage horaire écrit par
    /// restic.
    ///
    /// Rend [`Ambiguous`](Resolution::Ambiguous) si plusieurs snapshots
    /// partagent l'instant le plus récent, plutôt que d'en élire un
    /// arbitrairement. Le cas ne se produit pas sur les dépôts du homelab — un
    /// timer par source exclut deux sauvegardes simultanées — mais rien dans
    /// restic ne l'interdit, et choisir en silence serait choisir pour
    /// l'utilisateur.
    Latest,
    /// Le préfixe court affiché par `restic snapshots`.
    ///
    /// Peut désigner plusieurs snapshots : restic ne promet pas l'unicité de ce
    /// préfixe, cf. [`ShortId`].
    ShortId(ShortId),
    /// Une étiquette `restic backup --tag`, en correspondance exacte.
    ///
    /// Les sauvegardes du homelab n'en posent pas, donc ce critère ne rend rien
    /// sur nos dépôts actuels.
    ByTag(String),
    /// Un chemin **couvert** par le snapshot, pas forcément une de ses racines.
    ///
    /// C'est le sens utile pour restaurer : on tape le fichier qu'on veut
    /// récupérer, et le snapshot qui le contient répond. `/mnt/ultra/traefik`
    /// désigne donc le snapshot dont la racine est `/mnt/ultra/traefik`, mais
    /// aussi `/mnt/ultra/traefik/acme.json`. L'inverse est faux : `/mnt/ultra`
    /// ne désigne rien, puisqu'aucun snapshot ne le couvre entièrement.
    ///
    /// La comparaison porte sur les **composants** du chemin, via
    /// [`Path::starts_with`] : `/mnt/ultra/traefik2` n'est pas dans
    /// `/mnt/ultra/traefik`, là où un préfixe d'octets le croirait.
    ByPath(String),
    /// L'hôte sur lequel la sauvegarde a tourné.
    ///
    /// Désigne en pratique tout le dépôt : une source n'est sauvegardée que
    /// depuis un hôte.
    ByHost(String),
}

/// Ce qu'un [`SnapshotSelector`] a désigné dans un dépôt.
///
/// Les trois cas sont distincts pour l'appelant : `Unique` se restaure,
/// `Ambiguous` se représente à l'utilisateur, `Empty` envoie chercher dans
/// l'autre cible. Un `Option<&Snapshot>` confondrait les deux derniers.
///
/// Tout est emprunté au dépôt : aucun [`Snapshot`] n'est copié, et `Ambiguous`
/// ne détient que des pointeurs. D'où le paramètre de durée de vie — une
/// `Resolution` ne survit pas au [`Repo`] dont elle vient.
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Resolution<'a> {
    /// Un seul snapshot correspond.
    Unique(&'a Snapshot),
    /// Plusieurs correspondent, dans l'ordre du dépôt.
    ///
    /// Toujours au moins deux **tel que [`Repo::resolve`] la construit** : les
    /// cas à zéro et à un sont rendus par les deux autres variantes. L'invariant
    /// n'est pas imposé par le type — les variantes d'un enum public sont
    /// constructibles — mais [`as_slice`](Resolution::as_slice) et
    /// [`iter`](Resolution::iter) restent corrects quoi qu'on y mette.
    Ambiguous(Vec<&'a Snapshot>),
    /// Aucun ne correspond — y compris quand le dépôt est vide.
    Empty,
}

impl<'a> Resolution<'a> {
    /// Le snapshot désigné, s'il n'y en a qu'un.
    ///
    /// `None` pour [`Ambiguous`](Resolution::Ambiguous) comme pour
    /// [`Empty`](Resolution::Empty) : c'est le raccourci pour « je ne restaure
    /// que si le critère est sans ambiguïté », pas un moyen de distinguer les
    /// deux autres cas — pour ça, filtrer sur les variantes.
    pub fn unique(&self) -> Option<&'a Snapshot> {
        match self {
            Self::Unique(s) => Some(*s),
            Self::Ambiguous(_) | Self::Empty => None,
        }
    }

    /// Les snapshots désignés, vus uniformément comme une tranche : zéro, un,
    /// ou plusieurs.
    ///
    /// [`Unique`](Resolution::Unique) détenant un `&Snapshot`,
    /// [`slice::from_ref`](std::slice::from_ref) en fait une tranche de
    /// longueur 1 sans rien allouer ni construire — les trois variantes se
    /// ramènent donc à `&[&Snapshot]`, d'où `len`, `is_empty` et l'indexation
    /// pour rien.
    pub fn as_slice(&self) -> &[&'a Snapshot] {
        match self {
            Self::Empty => &[],
            Self::Ambiguous(snapshots) => snapshots.as_slice(),
            Self::Unique(s) => std::slice::from_ref(s),
        }
    }

    /// Parcourt les snapshots désignés, sans distinguer les trois cas.
    ///
    /// Les `&Snapshot` rendus empruntent au [`Repo`], **pas** à cette
    /// `Resolution` : ils lui survivent, ce qui permet de collecter puis de
    /// jeter la résolution. C'est le rôle du `.copied()` — sans lui, les items
    /// seraient des `&&Snapshot` emprunés à la tranche, donc à `self`.
    ///
    /// ```
    /// use lab_restore::{Repo, Snapshot, SnapshotSelector, snapshots_from_str};
    ///
    /// let json = r#"[
    ///   {
    ///     "id": "ec8fefb10e18440e53c50d17c332d60da94c3f6e1b2668a333051d10dbf4c312",
    ///     "short_id": "ec8fefb1",
    ///     "hostname": "hyper",
    ///     "paths": ["/mnt/ultra/traefik"],
    ///     "time": "2026-09-24T21:13:38.612491724+02:00"
    ///   }
    /// ]"#;
    /// let repo = Repo::from(snapshots_from_str(json)?);
    ///
    /// // La résolution est détruite à l'accolade, les snapshots survivent.
    /// let kept: Vec<&Snapshot> = {
    ///     let resolution = repo.resolve(&SnapshotSelector::Latest);
    ///     resolution.iter().collect()
    /// };
    ///
    /// assert_eq!(1, kept.len());
    /// assert_eq!("hyper", kept[0].hostname());
    /// # Ok::<(), lab_restore::ParseError>(())
    /// ```
    pub fn iter(&self) -> impl Iterator<Item = &'a Snapshot> {
        self.as_slice().iter().copied()
    }
}

/// Les snapshots d'un dépôt restic, c'est-à-dire d'un couple (source, cible).
///
/// L'ordre du `Vec` est celui de la sortie de `restic snapshots --json`, du plus
/// ancien au plus récent — [`Resolution::Ambiguous`] le conserve.
#[derive(Debug, PartialEq, Eq)]
pub struct Repo {
    snapshots: Vec<Snapshot>,
}

/// Prend possession des snapshots lus par
/// [`snapshots_from_str`](crate::snapshots_from_str).
///
/// Aucune validation ici : elle a eu lieu à la lecture, et un dépôt vide est
/// légitime — c'est ce que rend restic sur un dépôt fraîchement initialisé.
impl From<Vec<Snapshot>> for Repo {
    fn from(snapshots: Vec<Snapshot>) -> Self {
        Self { snapshots }
    }
}

impl Repo {
    /// Tous les snapshots du dépôt, dans l'ordre où restic les a rendus.
    ///
    /// Pour lister ; pour chercher, passer par [`resolve`](Repo::resolve).
    pub fn snapshots(&self) -> &[Snapshot] {
        self.snapshots.as_slice()
    }

    /// Cherche les snapshots que `selector` désigne.
    ///
    /// Un seul passage sur le dépôt, aucun [`Snapshot`] copié, et aucune
    /// allocation sauf dans le cas [`Ambiguous`](Resolution::Ambiguous), où le
    /// `Vec` ne contient que des pointeurs. Seul
    /// [`Latest`](SnapshotSelector::Latest) en fait deux : un pour trouver
    /// l'instant maximal, un pour réunir ceux qui le partagent.
    ///
    /// Le sélecteur est pris par référence pour qu'un même critère serve sur
    /// les deux cibles d'une source sans être cloné.
    ///
    /// ```
    /// use lab_restore::{Repo, Resolution, SnapshotSelector, snapshots_from_str};
    ///
    /// let json = r#"[
    ///   {
    ///     "id": "ec8fefb10e18440e53c50d17c332d60da94c3f6e1b2668a333051d10dbf4c312",
    ///     "short_id": "ec8fefb1",
    ///     "hostname": "hyper",
    ///     "paths": ["/mnt/ultra/traefik"],
    ///     "time": "2026-09-24T21:13:38.612491724+02:00"
    ///   },
    ///   {
    ///     "id": "c4e6ea68d10a62bc964c3c0d5c8d30e5c701eb150f025b62d60109fcc10d2e7c",
    ///     "short_id": "c4e6ea68",
    ///     "hostname": "hyper",
    ///     "paths": ["/mnt/ultra/traefik"],
    ///     "time": "2026-09-30T21:55:47.900746563+02:00"
    ///   }
    /// ]"#;
    ///
    /// let repo = Repo::from(snapshots_from_str(json)?);
    ///
    /// // Un seul snapshot porte l'instant le plus récent.
    /// let Resolution::Unique(latest) = repo.resolve(&SnapshotSelector::Latest) else {
    ///     panic!("le plus récent devait être unique")
    /// };
    /// assert_eq!("c4e6ea68", latest.short_id().to_string());
    ///
    /// // L'hôte désigne les deux : à l'appelant de trancher.
    /// let host = SnapshotSelector::ByHost(String::from("hyper"));
    /// let Resolution::Ambiguous(found) = repo.resolve(&host) else {
    ///     panic!("les deux snapshots viennent du même hôte")
    /// };
    /// assert_eq!(2, found.len());
    ///
    /// // Un critère qui ne désigne rien n'est pas une erreur.
    /// let absent = SnapshotSelector::ByPath(String::from("/etc"));
    /// assert_eq!(Resolution::Empty, repo.resolve(&absent));
    /// # Ok::<(), lab_restore::ParseError>(())
    /// ```
    pub fn resolve(&self, selector: &SnapshotSelector) -> Resolution<'_> {
        match selector {
            SnapshotSelector::Latest => match self.snapshots.iter().max_by_key(|s| s.time()) {
                Some(max) => self.matching(|s| s.time() == max.time()),
                None => Resolution::Empty,
            },
            SnapshotSelector::ShortId(short_id) => self.matching(|s| *short_id == s.short_id()),
            SnapshotSelector::ByTag(tag) => {
                self.matching(|s| s.tags().is_some_and(|tags| tags.contains(tag)))
            }
            SnapshotSelector::ByPath(path) => {
                let path = Path::new(path);
                self.matching(|s| s.paths().iter().any(|root| path.starts_with(root)))
            }
            SnapshotSelector::ByHost(hostname) => self.matching(|s| hostname == s.hostname()),
        }
    }

    /// Classe en zéro, un, ou plusieurs — l'idiome qui donne les trois cas de
    /// [`Resolution`] en un seul parcours.
    ///
    /// Lire les deux premières correspondances avant de décider évite toute
    /// allocation quand il y en a zéro ou une, c'est-à-dire dans les cas où
    /// l'appelant n'a pas de liste à afficher. Au-delà, le `Vec` est
    /// pré-dimensionné à la taille du dépôt : `collect()` ne peut pas le faire
    /// — la borne basse du `size_hint` d'un `Filter` est 0 — et réallouerait
    /// plusieurs fois en grandissant.
    fn matching(&self, predicate: impl Fn(&Snapshot) -> bool) -> Resolution<'_> {
        let mut matches = self.snapshots.iter().filter(|s| predicate(s));

        match (matches.next(), matches.next()) {
            (None, _) => Resolution::Empty,
            (Some(single), None) => Resolution::Unique(single),
            (Some(first), Some(second)) => {
                let mut snapshots = Vec::with_capacity(self.snapshots.len());
                snapshots.push(first);
                snapshots.push(second);
                snapshots.extend(matches);
                Resolution::Ambiguous(snapshots)
            }
        }
    }
}

/// Les dépôts d'une même source, indexés par cible.
///
/// Le [`BTreeMap`] n'est pas un choix d'implémentation indifférent : il itère
/// dans l'ordre de [`Ord`] sur [`Target`], donc `usb` avant `hetzner`, qui est
/// exactement l'ordre dans lequel on veut chercher un snapshot à restaurer — le
/// disque local d'abord, l'offsite quand il a disparu. Parcourir le catalogue,
/// c'est parcourir les cibles par préférence.
///
/// Se construit vide par [`Default`], puis se remplit par
/// [`insert`](Catalog::insert) — une cible à la fois, parce que lire un dépôt
/// peut échouer indépendamment de l'autre : l'offsite peut être injoignable
/// quand l'usb répond.
///
/// ```
/// use lab_restore::{Catalog, Repo, SnapshotSelector, Target, snapshots_from_str};
///
/// let json = r#"[
///   {
///     "id": "ec8fefb10e18440e53c50d17c332d60da94c3f6e1b2668a333051d10dbf4c312",
///     "short_id": "ec8fefb1",
///     "hostname": "hyper",
///     "paths": ["/mnt/ultra/traefik"],
///     "time": "2026-09-24T21:13:38.612491724+02:00"
///   }
/// ]"#;
///
/// let mut catalog = Catalog::default();
/// assert_eq!(None, catalog.insert(Target::Usb, Repo::from(snapshots_from_str(json)?)));
///
/// // L'usb répond, l'offsite n'a pas été lu.
/// let usb = catalog.repo(Target::Usb).expect("l'usb vient d'être inséré");
/// assert_eq!(1, usb.snapshots().len());
/// assert!(catalog.repo(Target::Hetzner).is_none());
///
/// assert!(usb.resolve(&SnapshotSelector::Latest).unique().is_some());
/// # Ok::<(), lab_restore::ParseError>(())
/// ```
#[derive(Debug, Default)]
pub struct Catalog(BTreeMap<Target, Repo>);

impl Catalog {
    /// Associe un dépôt à une cible, en rendant celui qu'elle portait déjà.
    ///
    /// Même contrat que [`BTreeMap::insert`].
    pub fn insert(&mut self, target: Target, repo: Repo) -> Option<Repo> {
        self.0.insert(target, repo)
    }

    /// Le dépôt d'une cible, `None` si elle n'a pas été renseignée.
    ///
    /// Une cible absente et une cible dont le dépôt est vide sont deux choses
    /// différentes : la première n'a pas été lue, la seconde n'a pas encore de
    /// sauvegarde.
    pub fn repo(&self, target: Target) -> Option<&Repo> {
        self.0.get(&target)
    }

    /// Parcourt les dépôts renseignés, de la cible la plus proche à la plus
    /// lointaine.
    ///
    /// L'ordre vient du [`BTreeMap`] et de l'[`Ord`] de [`Target`] : `usb`
    /// avant `hetzner`, soit l'ordre de préférence pour restaurer. Les cibles
    /// jamais insérées sont absentes — l'itérateur rend donc zéro, un ou deux
    /// éléments.
    ///
    /// Chaque dépôt vient avec sa cible, pour que l'appelant puisse dire *où*
    /// il a trouvé — « trouvé sur `usb` ». [`Target`] étant [`Copy`], le couple
    /// ne coûte rien de plus qu'une référence.
    pub fn iter(&self) -> impl Iterator<Item = (Target, &Repo)> {
        self.0.iter().map(|(t, r)| (*t, r))
    }

    /// Le premier snapshot que `selector` désigne **sans ambiguïté**, et la
    /// cible où il se trouve.
    ///
    /// Les cibles sont essayées dans l'ordre de [`iter`](Catalog::iter), donc
    /// `usb` avant `hetzner` : on restaure depuis le disque local quand il
    /// répond, depuis l'offsite seulement sinon. C'est tout l'intérêt du
    /// [`BTreeMap`] — la préférence est dans la structure, pas dans ce code.
    ///
    /// # Ce que `None` ne distingue pas
    ///
    /// Une cible qui répond [`Ambiguous`](Resolution::Ambiguous) est traitée
    /// comme une cible qui ne répond pas : la recherche continue, et si aucune
    /// ne tranche, le résultat est `None`. L'appelant ne peut donc pas savoir
    /// s'il n'y avait rien ou s'il y avait trop — exactement la distinction que
    /// [`Resolution`] préserve et que cette signature aplatit.
    ///
    /// C'est acceptable pour « restaure-moi ça, je te fais confiance », pas
    /// pour un message d'erreur utile. Un CLI qui veut dire « l'usb propose 3
    /// candidats, précisez » doit boucler lui-même sur
    /// [`iter`](Catalog::iter) et lire chaque [`Resolution`].
    ///
    /// ```
    /// use lab_restore::{Catalog, Repo, SnapshotSelector, Target, snapshots_from_str};
    ///
    /// fn repo(id: &str, time: &str) -> Repo {
    ///     let json = format!(
    ///         r#"[{{"id":"{id}","short_id":"{short}","hostname":"hyper",
    ///              "paths":["/mnt/ultra/traefik"],"time":"{time}"}}]"#,
    ///         short = &id[..8]
    ///     );
    ///     Repo::from(snapshots_from_str(&json).expect("json valide"))
    /// }
    ///
    /// let usb = repo(
    ///     "ec8fefb10e18440e53c50d17c332d60da94c3f6e1b2668a333051d10dbf4c312",
    ///     "2026-09-24T21:13:38+02:00",
    /// );
    /// let hetzner = repo(
    ///     "c4e6ea68d10a62bc964c3c0d5c8d30e5c701eb150f025b62d60109fcc10d2e7c",
    ///     "2026-09-30T21:55:47+02:00",
    /// );
    ///
    /// let mut catalog = Catalog::default();
    /// catalog.insert(Target::Hetzner, hetzner);
    /// catalog.insert(Target::Usb, usb);
    ///
    /// // Les deux cibles répondent : c'est l'usb qui gagne, même si son
    /// // snapshot est plus ancien et même s'il a été inséré en second.
    /// let (target, snapshot) = catalog
    ///     .resolve(&SnapshotSelector::Latest)
    ///     .expect("les deux cibles ont un snapshot");
    ///
    /// assert_eq!(Target::Usb, target);
    /// assert_eq!("ec8fefb1", snapshot.short_id().to_string());
    ///
    /// // Un critère que personne ne satisfait.
    /// let absent = SnapshotSelector::ByHost(String::from("nope"));
    /// assert_eq!(None, catalog.resolve(&absent).map(|(target, _)| target));
    /// ```
    pub fn resolve(&self, selector: &SnapshotSelector) -> Option<(Target, &Snapshot)> {
        self.iter().find_map(|(t, r)| match r.resolve(selector) {
            Resolution::Unique(snapshot) => Some((t, snapshot)),
            Resolution::Ambiguous(_) | Resolution::Empty => None,
        })
    }
}

#[cfg(test)]
mod resolution {
    use super::*;
    use crate::snapshots_from_str;

    const ID_A: &str = "ec8fefb10e18440e53c50d17c332d60da94c3f6e1b2668a333051d10dbf4c312";
    const ID_B: &str = "c4e6ea68d10a62bc964c3c0d5c8d30e5c701eb150f025b62d60109fcc10d2e7c";
    /// Même préfixe de 4 octets que [`ID_A`] : restic ne promet pas l'unicité
    /// du `short_id`, et c'est le seul moyen d'exercer ce cas.
    const ID_A_TWIN: &str = "ec8fefb1ffffffffffffffffffffffffffffffffffffffffffffffffffffffff";

    const OLDER: &str = "2026-09-24T21:13:38.612491724+02:00";
    const NEWER: &str = "2026-09-30T21:55:47.900746563+02:00";

    /// Un snapshot JSON, `short_id` dérivé de l'id pour que la validation
    /// passe. `tags` est un fragment JSON, vide ou `"tags":[…],`.
    fn snapshot(id: &str, hostname: &str, paths: &[&str], tags: &str, time: &str) -> String {
        let paths = paths
            .iter()
            .map(|p| format!("\"{p}\""))
            .collect::<Vec<_>>()
            .join(",");

        format!(
            r#"{{"id":"{id}","short_id":"{short}","hostname":"{hostname}","paths":[{paths}],{tags}"time":"{time}"}}"#,
            short = &id[..8]
        )
    }

    fn repo(snapshots: &[String]) -> Repo {
        let json = format!("[{}]", snapshots.join(","));

        Repo::from(snapshots_from_str(&json).expect("les fixtures des tests doivent être valides"))
    }

    /// Deux snapshots du même hôte et du même chemin, l'un plus récent.
    fn two_snapshots() -> Repo {
        repo(&[
            snapshot(ID_A, "hyper", &["/mnt/ultra/traefik"], "", OLDER),
            snapshot(ID_B, "hyper", &["/mnt/ultra/traefik"], "", NEWER),
        ])
    }

    fn empty() -> Repo {
        Repo::from(Vec::new())
    }

    // ---------- Latest ----------

    #[test]
    fn latest_is_the_most_recent_not_the_first_of_the_repo() {
        // L'ordre du JSON est croissant : prendre le premier élément rendrait le
        // plus ANCIEN. Ce test est le garde-fou de cette confusion.
        let repo = two_snapshots();

        let Resolution::Unique(latest) = repo.resolve(&SnapshotSelector::Latest) else {
            panic!("le plus récent est unique")
        };

        assert_eq!(ID_B, latest.id().to_string());
    }

    #[test]
    fn latest_ignores_the_written_offset() {
        // Même instant écrit différemment : c'est l'instant qui ordonne, pas la
        // chaîne. Comparées lexicographiquement, ces deux-là seraient inversées.
        let repo = repo(&[
            snapshot(ID_A, "hyper", &["/a"], "", "2026-09-24T21:13:38+02:00"),
            snapshot(ID_B, "hyper", &["/b"], "", "2026-09-24T20:00:00Z"),
        ]);

        let Resolution::Unique(latest) = repo.resolve(&SnapshotSelector::Latest) else {
            panic!("unique")
        };

        assert_eq!(ID_B, latest.id().to_string());
    }

    #[test]
    fn latest_is_ambiguous_when_two_snapshots_share_the_most_recent_instant() {
        // Deux sauvegardes au même instant : rien dans restic ne l'interdit, et
        // `Latest` refuse d'élire arbitrairement.
        let repo = repo(&[
            snapshot(ID_A, "hyper", &["/a"], "", NEWER),
            snapshot(ID_B, "hyper", &["/b"], "", NEWER),
        ]);

        let resolution = repo.resolve(&SnapshotSelector::Latest);

        assert_eq!(2, resolution.as_slice().len());
        assert_eq!(None, resolution.unique());
    }

    #[test]
    fn latest_ignores_ties_on_an_older_instant() {
        // Deux ex æquo, mais pas sur l'instant le plus récent : le plus récent
        // reste unique.
        let repo = repo(&[
            snapshot(ID_A, "hyper", &["/a"], "", OLDER),
            snapshot(ID_A_TWIN, "hyper", &["/b"], "", OLDER),
            snapshot(ID_B, "hyper", &["/c"], "", NEWER),
        ]);

        assert_eq!(
            ID_B,
            repo.resolve(&SnapshotSelector::Latest)
                .unique()
                .expect("un seul snapshot porte l'instant le plus récent")
                .id()
                .to_string()
        );
    }

    #[test]
    fn latest_compares_instants_not_written_strings_on_ties() {
        // Le même instant écrit deux fois différemment : l'ex æquo doit être
        // détecté malgré les deux écritures.
        let repo = repo(&[
            snapshot(ID_A, "hyper", &["/a"], "", "2026-09-24T21:13:38+02:00"),
            snapshot(ID_B, "hyper", &["/b"], "", "2026-09-24T19:13:38Z"),
        ]);

        assert_eq!(2, repo.resolve(&SnapshotSelector::Latest).as_slice().len());
    }

    #[test]
    fn latest_of_an_empty_repo_is_empty() {
        assert_eq!(
            Resolution::Empty,
            empty().resolve(&SnapshotSelector::Latest)
        );
    }

    #[test]
    fn latest_of_a_single_snapshot_is_that_snapshot() {
        let repo = repo(&[snapshot(ID_A, "hyper", &["/a"], "", OLDER)]);

        assert_eq!(
            ID_A,
            repo.resolve(&SnapshotSelector::Latest)
                .unique()
                .expect("un seul snapshot")
                .id()
                .to_string()
        );
    }

    // ---------- ShortId ----------

    #[test]
    fn a_short_id_designates_its_snapshot() {
        let repo = two_snapshots();
        let short = ShortId::from(ID_A.parse::<crate::SnapshotId>().unwrap());

        assert_eq!(
            ID_A,
            repo.resolve(&SnapshotSelector::ShortId(short))
                .unique()
                .expect("un seul snapshot porte ce préfixe")
                .id()
                .to_string()
        );
    }

    #[test]
    fn a_short_id_shared_by_two_snapshots_is_ambiguous() {
        // Le cas que la doc de `ShortId` annonce comme possible : restic ne
        // promet pas l'unicité du préfixe.
        let repo = repo(&[
            snapshot(ID_A, "hyper", &["/a"], "", OLDER),
            snapshot(ID_A_TWIN, "hyper", &["/b"], "", NEWER),
        ]);
        let short = ShortId::from(ID_A.parse::<crate::SnapshotId>().unwrap());

        let resolution = repo.resolve(&SnapshotSelector::ShortId(short));

        assert_eq!(2, resolution.as_slice().len());
        assert_eq!(None, resolution.unique());
    }

    #[test]
    fn an_unknown_short_id_is_empty() {
        let short = ShortId::from(ID_A.parse::<crate::SnapshotId>().unwrap());
        let repo = repo(&[snapshot(ID_B, "hyper", &["/a"], "", OLDER)]);

        assert_eq!(
            Resolution::Empty,
            repo.resolve(&SnapshotSelector::ShortId(short))
        );
    }

    // ---------- ByTag ----------

    #[test]
    fn a_tag_designates_the_snapshots_carrying_it() {
        let repo = repo(&[
            snapshot(ID_A, "hyper", &["/a"], r#""tags":["daily"],"#, OLDER),
            snapshot(ID_B, "hyper", &["/b"], r#""tags":["manual"],"#, NEWER),
        ]);

        assert_eq!(
            ID_A,
            repo.resolve(&SnapshotSelector::ByTag(String::from("daily")))
                .unique()
                .expect("un seul porte daily")
                .id()
                .to_string()
        );
    }

    #[test]
    fn a_tag_is_matched_exactly() {
        let repo = repo(&[snapshot(
            ID_A,
            "hyper",
            &["/a"],
            r#""tags":["daily"],"#,
            OLDER,
        )]);

        assert_eq!(
            Resolution::Empty,
            repo.resolve(&SnapshotSelector::ByTag(String::from("dai")))
        );
    }

    #[test]
    fn untagged_snapshots_match_no_tag() {
        // Exerce le `is_some_and` : `tags()` vaut `None`, pas `Some(&[])`, sur
        // les sauvegardes du homelab.
        let repo = two_snapshots();

        assert_eq!(None, repo.snapshots()[0].tags());
        assert_eq!(
            Resolution::Empty,
            repo.resolve(&SnapshotSelector::ByTag(String::from("daily")))
        );
    }

    // ---------- ByPath ----------

    #[test]
    fn a_path_designates_the_snapshot_that_covers_it() {
        let repo = repo(&[
            snapshot(ID_A, "hyper", &["/mnt/ultra/traefik"], "", OLDER),
            snapshot(ID_B, "hyper", &["/mnt/ultra/immich"], "", NEWER),
        ]);
        let file = SnapshotSelector::ByPath(String::from("/mnt/ultra/traefik/acme.json"));

        assert_eq!(
            ID_A,
            repo.resolve(&file)
                .unique()
                .expect("le snapshot de traefik couvre ce fichier")
                .id()
                .to_string()
        );
    }

    #[test]
    fn a_root_designates_its_own_snapshot() {
        let repo = two_snapshots();
        let root = SnapshotSelector::ByPath(String::from("/mnt/ultra/traefik"));

        assert_eq!(2, repo.resolve(&root).as_slice().len());
    }

    #[test]
    fn a_sibling_directory_is_not_covered() {
        // `str::starts_with` dirait oui : `/mnt/ultra/traefik2` commence bien
        // par `/mnt/ultra/traefik`. La comparaison porte sur les composants.
        let repo = repo(&[snapshot(ID_A, "hyper", &["/mnt/ultra/traefik"], "", OLDER)]);
        let sibling = SnapshotSelector::ByPath(String::from("/mnt/ultra/traefik2/acme.json"));

        assert_eq!(Resolution::Empty, repo.resolve(&sibling));
    }

    #[test]
    fn a_parent_of_the_root_is_not_covered() {
        let repo = repo(&[snapshot(ID_A, "hyper", &["/mnt/ultra/traefik"], "", OLDER)]);
        let parent = SnapshotSelector::ByPath(String::from("/mnt/ultra"));

        assert_eq!(Resolution::Empty, repo.resolve(&parent));
    }

    #[test]
    fn a_snapshot_with_no_path_covers_nothing() {
        // `paths` vide est accepté à la lecture, cf. `Snapshot`.
        let repo = repo(&[snapshot(ID_A, "hyper", &[], "", OLDER)]);

        assert_eq!(
            Resolution::Empty,
            repo.resolve(&SnapshotSelector::ByPath(String::from("/mnt/ultra")))
        );
    }

    // ---------- ByHost ----------

    #[test]
    fn a_host_designates_all_its_snapshots() {
        let repo = two_snapshots();

        assert_eq!(
            2,
            repo.resolve(&SnapshotSelector::ByHost(String::from("hyper")))
                .as_slice()
                .len()
        );
    }

    #[test]
    fn an_unknown_host_is_empty() {
        assert_eq!(
            Resolution::Empty,
            two_snapshots().resolve(&SnapshotSelector::ByHost(String::from("nope")))
        );
    }

    // ---------- Resolution ----------

    #[test]
    fn ambiguous_preserves_the_repo_order() {
        let repo = two_snapshots();
        let host = SnapshotSelector::ByHost(String::from("hyper"));

        let ids: Vec<String> = repo
            .resolve(&host)
            .iter()
            .map(|s| s.id().to_string())
            .collect();

        assert_eq!(vec![String::from(ID_A), String::from(ID_B)], ids);
    }

    #[test]
    fn as_slice_covers_the_three_variants() {
        let repo = two_snapshots();
        let host = SnapshotSelector::ByHost(String::from("hyper"));

        assert_eq!(
            0,
            empty().resolve(&SnapshotSelector::Latest).as_slice().len()
        );
        assert_eq!(1, repo.resolve(&SnapshotSelector::Latest).as_slice().len());
        assert_eq!(2, repo.resolve(&host).as_slice().len());
    }

    #[test]
    fn unique_is_some_only_for_the_unique_variant() {
        let repo = two_snapshots();
        let host = SnapshotSelector::ByHost(String::from("hyper"));

        assert!(repo.resolve(&SnapshotSelector::Latest).unique().is_some());
        assert_eq!(None, repo.resolve(&host).unique());
        assert_eq!(None, empty().resolve(&SnapshotSelector::Latest).unique());
    }

    #[test]
    fn iter_yields_snapshots_that_outlive_the_resolution() {
        let repo = two_snapshots();

        let kept: Vec<&Snapshot> = {
            let resolution = repo.resolve(&SnapshotSelector::ByHost(String::from("hyper")));
            resolution.iter().collect()
        };

        assert_eq!(2, kept.len());
    }

    #[test]
    fn resolution_borrows_the_repo_snapshots_without_copying_them() {
        let repo = two_snapshots();

        let found = repo
            .resolve(&SnapshotSelector::Latest)
            .unique()
            .expect("unique");

        assert!(std::ptr::eq(found, &repo.snapshots()[1]));
    }

    // ---------- Repo / Catalog ----------

    #[test]
    fn snapshots_exposes_the_whole_repo_in_order() {
        let repo = two_snapshots();

        assert_eq!(2, repo.snapshots().len());
        assert_eq!(ID_A, repo.snapshots()[0].id().to_string());
    }

    #[test]
    fn an_empty_repo_has_no_snapshot() {
        assert!(empty().snapshots().is_empty());
    }

    #[test]
    fn a_catalog_starts_empty() {
        let catalog = Catalog::default();

        assert!(catalog.repo(Target::Usb).is_none());
        assert!(catalog.repo(Target::Hetzner).is_none());
    }

    #[test]
    fn inserting_a_target_twice_returns_the_previous_repo() {
        let mut catalog = Catalog::default();

        assert_eq!(None, catalog.insert(Target::Usb, two_snapshots()));
        assert_eq!(Some(two_snapshots()), catalog.insert(Target::Usb, empty()));
        assert!(
            catalog
                .repo(Target::Usb)
                .expect("la cible est renseignée")
                .snapshots()
                .is_empty()
        );
    }

    #[test]
    fn iter_visits_the_nearest_target_first() {
        // L'ordre du BTreeMap sur `Target` : usb avant hetzner, quel que soit
        // l'ordre d'insertion.
        let mut catalog = Catalog::default();
        catalog.insert(Target::Hetzner, empty());
        catalog.insert(Target::Usb, two_snapshots());

        let sizes: Vec<usize> = catalog
            .iter()
            .map(|(_, repo)| repo.snapshots().len())
            .collect();

        assert_eq!(vec![2, 0], sizes);
    }

    #[test]
    fn iter_skips_the_targets_never_inserted() {
        let mut catalog = Catalog::default();

        assert_eq!(0, catalog.iter().count());

        catalog.insert(Target::Hetzner, two_snapshots());

        assert_eq!(1, catalog.iter().count());
    }

    #[test]
    fn catalog_resolve_prefers_the_nearest_target() {
        // Les deux cibles répondent : l'usb gagne, quel que soit l'ordre
        // d'insertion et même si son snapshot est plus ancien.
        let mut catalog = Catalog::default();
        catalog.insert(
            Target::Hetzner,
            repo(&[snapshot(ID_B, "hyper", &["/a"], "", NEWER)]),
        );
        catalog.insert(
            Target::Usb,
            repo(&[snapshot(ID_A, "hyper", &["/a"], "", OLDER)]),
        );

        let (target, snapshot) = catalog
            .resolve(&SnapshotSelector::Latest)
            .expect("les deux cibles répondent");

        assert_eq!(Target::Usb, target);
        assert_eq!(ID_A, snapshot.id().to_string());
    }

    #[test]
    fn catalog_resolve_falls_back_to_the_offsite() {
        // L'usb n'a pas le critère : on continue sur l'offsite au lieu de
        // rendre None.
        let mut catalog = Catalog::default();
        catalog.insert(
            Target::Usb,
            repo(&[snapshot(ID_A, "hyper", &["/a"], "", OLDER)]),
        );
        catalog.insert(
            Target::Hetzner,
            repo(&[snapshot(ID_B, "autre-hote", &["/a"], "", NEWER)]),
        );

        let host = SnapshotSelector::ByHost(String::from("autre-hote"));
        let (target, snapshot) = catalog.resolve(&host).expect("l'offsite répond");

        assert_eq!(Target::Hetzner, target);
        assert_eq!(ID_B, snapshot.id().to_string());
    }

    #[test]
    fn catalog_resolve_skips_an_ambiguous_target() {
        // Ce que documente `Catalog::resolve` : une cible ambiguë est traitée
        // comme une cible muette, et la recherche continue.
        let mut catalog = Catalog::default();
        catalog.insert(
            Target::Usb,
            repo(&[
                snapshot(ID_A, "hyper", &["/a"], "", OLDER),
                snapshot(ID_A_TWIN, "hyper", &["/b"], "", NEWER),
            ]),
        );
        catalog.insert(
            Target::Hetzner,
            repo(&[snapshot(ID_B, "hyper", &["/c"], "", OLDER)]),
        );

        let host = SnapshotSelector::ByHost(String::from("hyper"));
        let (target, snapshot) = catalog.resolve(&host).expect("l'offsite tranche");

        assert_eq!(Target::Hetzner, target);
        assert_eq!(ID_B, snapshot.id().to_string());
    }

    #[test]
    fn catalog_resolve_is_none_when_every_target_is_ambiguous() {
        // La limite assumée de la signature : `None` ne dit pas s'il n'y avait
        // rien ou s'il y avait trop.
        let ambiguous = || {
            repo(&[
                snapshot(ID_A, "hyper", &["/a"], "", OLDER),
                snapshot(ID_A_TWIN, "hyper", &["/b"], "", OLDER),
            ])
        };
        let mut catalog = Catalog::default();
        catalog.insert(Target::Usb, ambiguous());
        catalog.insert(Target::Hetzner, ambiguous());

        let host = SnapshotSelector::ByHost(String::from("hyper"));

        assert_eq!(None, catalog.resolve(&host).map(|(target, _)| target));
        // Pourtant chaque cible avait deux candidats.
        for (_, repo) in catalog.iter() {
            assert_eq!(2, repo.resolve(&host).as_slice().len());
        }
    }

    #[test]
    fn catalog_resolve_is_none_on_an_empty_catalog() {
        assert_eq!(
            None,
            Catalog::default()
                .resolve(&SnapshotSelector::Latest)
                .map(|(target, _)| target)
        );
    }

    #[test]
    fn catalog_resolve_ignores_a_target_with_an_empty_repo() {
        let mut catalog = Catalog::default();
        catalog.insert(Target::Usb, empty());
        catalog.insert(
            Target::Hetzner,
            repo(&[snapshot(ID_B, "hyper", &["/a"], "", OLDER)]),
        );

        assert_eq!(
            Some(Target::Hetzner),
            catalog
                .resolve(&SnapshotSelector::Latest)
                .map(|(target, _)| target)
        );
    }

    #[test]
    fn catalog_resolve_borrows_the_snapshot_of_the_right_repo() {
        let mut catalog = Catalog::default();
        catalog.insert(Target::Usb, empty());
        catalog.insert(
            Target::Hetzner,
            repo(&[snapshot(ID_B, "hyper", &["/a"], "", OLDER)]),
        );

        let (_, found) = catalog
            .resolve(&SnapshotSelector::Latest)
            .expect("l'offsite répond");

        let hetzner = catalog.repo(Target::Hetzner).expect("renseignée");
        assert!(std::ptr::eq(found, &hetzner.snapshots()[0]));
    }

    #[test]
    fn each_target_holds_its_own_repo() {
        let mut catalog = Catalog::default();
        catalog.insert(Target::Usb, two_snapshots());
        catalog.insert(Target::Hetzner, empty());

        assert_eq!(2, catalog.repo(Target::Usb).unwrap().snapshots().len());
        assert_eq!(0, catalog.repo(Target::Hetzner).unwrap().snapshots().len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les deux cibles, pour les tests qui doivent toutes les couvrir.
    const ALL: [Target; 2] = [Target::Usb, Target::Hetzner];

    #[test]
    fn every_variant_is_covered_by_these_tests() {
        // Ce `match` exhaustif n'a pas d'autre rôle que de casser la
        // compilation si une variante est ajoutée : il faut alors l'inscrire
        // dans `ALL`, sans quoi les tests ci-dessous ne la verraient pas. Il
        // force à prendre acte ; il ne prouve pas que `ALL` soit complet, cf.
        // `Target::from_str`.
        for target in ALL {
            match target {
                Target::Usb | Target::Hetzner => (),
            }
        }
    }

    #[test]
    fn targets_are_spelled_as_in_the_configuration() {
        // Les clés dont `restic.nix` indexe ses dépôts. Les littéraux sont
        // répétés ici exprès : c'est la valeur attendue, pas une dérivation du
        // code testé.
        assert_eq!("usb", Target::Usb.as_str());
        assert_eq!("hetzner", Target::Hetzner.as_str());
    }

    #[test]
    fn every_target_round_trips() {
        // Le seul contrôle que les deux tables du module s'accordent : le nom
        // rendu par `as_str` doit être relu par `from_str` vers la même
        // variante, cf. `Target::from_str`.
        for target in ALL {
            assert_eq!(Ok(target), target.as_str().parse(), "{target}");
        }
    }

    #[test]
    fn display_agrees_with_as_str() {
        for target in ALL {
            assert_eq!(target.as_str(), target.to_string(), "{target}");
        }
    }

    #[test]
    fn parse_and_try_from_agree() {
        for target in ALL {
            let name = target.as_str();

            assert_eq!(Ok(target), name.parse());
            assert_eq!(Ok(target), Target::try_from(name));
            assert_eq!(Ok(target), Target::try_from(String::from(name)));
        }
    }

    #[test]
    fn uppercase_target_is_forbidden() {
        let invalid_target = "USB";
        assert_eq!(
            TargetError(invalid_target.to_string()),
            Target::from_str(invalid_target).expect_err("expect error")
        )
    }

    #[test]
    fn invalid_target_is_displayed_by_target_error() {
        // Une valeur qui ne pourra jamais devenir une cible, pour que ce test
        // ne tombe pas le jour où une variante est ajoutée.
        let invalid_target = "nope";
        assert!(
            Target::from_str(invalid_target)
                .expect_err("invalid target must display provided value in error")
                .to_string()
                .contains(invalid_target)
        );
    }

    #[test]
    fn usb_is_the_nearest_target() {
        assert!(Target::Usb < Target::Hetzner);
    }

    #[test]
    fn target_does_not_trim_input() {
        assert!(Target::from_str(" usb").is_err());
        assert!(Target::from_str("usb ").is_err());
    }

    #[test]
    fn the_refused_value_is_reported_as_received() {
        // Ce que promet la docstring de `TargetError` : la valeur est conservée
        // telle quelle, espaces compris.
        assert_eq!(
            TargetError(String::from(" usb ")),
            Target::from_str(" usb ").expect_err("les espaces ne sont pas rognés")
        );
    }

    #[test]
    fn empty_target_is_invalid() {
        assert!(Target::from_str("").is_err());
    }
}
