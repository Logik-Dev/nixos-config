# rust-clones-plan — clones minimalistes (mécaniques du langage)

Ce document fige un **second axe** d'apprentissage Rust, complémentaire de
`rust-projects-plan.md` : recréer en miniature un projet existant pour
comprendre une *mécanique* du langage ou de son écosystème — pas pour produire
un outil du homelab.

Origine : conversation du 2026-10-19, où le choix hésitait entre un clone de
`nom` (combinateurs de parsing) et un clone de `sozu` (reverse proxy). Les deux
sont retenus, dans cet ordre, pour la raison exposée à la fiche C.

## Les deux axes, et pourquoi ils restent séparés

| | `rust-projects-plan.md` | ce document |
|---|---|---|
| Finalité | un outil déployé qui retire du nu | comprendre une mécanique |
| Moteur | une douleur réelle du homelab | un concept du langage |
| Durée d'une fiche | des semaines, par lots | un week-end |
| Emplacement | workspace `modules/features/tools/` | hors dépôt, `~/Dev/` |
| Sortie | paquet Nix + `checks.<crate>` | du code jetable, rien à déployer |

Les mélanger coûterait des deux côtés : un exercice d'apprentissage packagé en
Nix traîne un câblage sans valeur, et un outil du homelab bâti pour explorer un
concept finit déployé avec les choix de l'exercice.

## Règles communes

- **Hors dépôt, dans `~/Dev/<nom>/`.** La toolchain du profil m4 (`dev-rust`,
  `modules/features/dev/rust.nix`) couvre exactement ce cas — les projets sans
  devshell : `cargo new` suffit, aucun câblage. Rien n'entre dans le workspace
  Cargo du flake : `nix flake check` n'a pas à compiler du code d'exercice.
- **Zéro dépendance quand elle *est* le sujet.** Un micro-nom qui dépend de
  `nom` n'apprend rien. Les seules exceptions sont nommées par fiche (`mio`,
  `syn`/`quote`, `flate2`).
- **Lire l'original après, jamais avant.** On écrit sa version d'un mécanisme,
  puis on lit comment le projet réel traite le même point. L'écart est le
  cours ; le lire d'abord ne produit qu'une transcription.
- **Erreurs typées dès le début**, comme dans le plan principal : un `enum` et
  son `Display` écrits à la main, pas de `Result<_, String>`.
- **Supervision identique** : l'utilisateur code, l'assistant relit et discute
  du *pourquoi* (concept, invariant, test manquant) — jamais de patch prêt à
  coller.
- **Un seul chantier ouvert à la fois, tous axes confondus.** Une fiche d'ici
  s'intercale entre deux lots de `lab-restore`, elle ne tourne pas en
  parallèle.

## Concepts travaillés

| Concept | Fiche |
|---|---|
| Durées de vie sur des emprunts chaînés, zéro-copie | A |
| Generics et bounds, `impl Trait` en retour, bascule vers `dyn` | A |
| Récursion de types, et pourquoi le boxing devient obligatoire | A |
| `async`/`await`, annulation, backpressure | B |
| État partagé entre tâches, rechargement de config à chaud | B |
| Readiness I/O, machine à états par connexion, buffers | C |
| `Future`, `Pin`/`Unpin`, `Waker`, vtable `RawWaker`, `unsafe` utile | D |
| Macros procédurales (`syn`/`quote`), motif visiteur | E |
| I/O binaire, zlib, adressage par contenu | F |

## Fiche A — `micro-nom` (projet de démarrage)

**Objectif** : un jeu de combinateurs de parsing, et avec lui un parser JSON
zéro-copie complet.

**Périmètre, par lots :**

1. **Le trait.** Un seul, et tout en découle :

   ```rust
   trait Parser<'a, O> {
       fn parse(&self, input: &'a str) -> Result<(&'a str, O), Error<'a>>;
   }
   ```

   Puis une implémentation couvrante pour les `Fn(&'a str) -> …`, afin que des
   fermetures se composent comme des parseurs.

2. **Primitifs.** `tag`, `take_while`, `one_of`, `digit1`, et l'erreur typée
   qui porte le reste d'entrée et l'attente déçue.
3. **Combinateurs.** `map`, `and_then`, `alt`, `opt`, `many0`,
   `separated_list`, `delimited`.
4. **JSON.** Les chaînes restent des `&'a str` tant qu'aucune séquence
   d'échappement n'apparaît ; au premier `\n` il faut trancher entre allouer
   toujours et `Cow<'a, str>`. Cette décision est le cœur du lot.

**Le moment pédagogique** : `value` → `array` → `value` est récursif, et un
`impl Fn` ne peut pas se référencer lui-même. Il faut en sortir par
`Box<dyn Fn>` ou par une fonction nommée — et l'on comprend du même coup
pourquoi `nom` est bâti sur un trait plutôt que sur de simples fonctions, et ce
que la monomorphisation fait aux temps de compilation.

**Hors périmètre** : le parsing en flux (`&[u8]` incrémental), les macros de
`nom`, et les erreurs riches à la `VerboseError`.

**Critère d'acceptation** : le parser avale un `facts.json` réel
(cf. `lab-doc.md`) sans allouer pour les chaînes sans échappement, `cargo
clippy` est muet, et chaque combinateur arrive avec ses tests d'entrée
invalide.

## Fiche B — `micro-proxy` (tokio)

**Objectif** : un reverse proxy HTTP/1.1 minimal — ce que Traefik fait pour le
homelab (cf. `networking.md`), à l'échelle d'un fichier.

**Périmètre, par lots :**

1. **Frontière.** Listener TCP, parse de la request line et des en-têtes —
   **avec les combinateurs de la fiche A** : le bouclage est voulu, on
   consomme sa propre bibliothèque.
2. **Routage.** Par `Host` ou préfixe de chemin, lu dans un TOML.
3. **Corps.** Streaming avec `Content-Length` *et*
   `Transfer-Encoding: chunked`.
4. **Ce qui fait un proxy.** Timeouts, en-têtes hop-by-hop retirés,
   `X-Forwarded-For`, arrêt propre, rechargement de config à chaud.

**Concepts** : `async`/`await` sur deux sockets à la fois, annulation (ce que
`select!` abandonne au milieu d'une écriture), backpressure quand l'amont est
plus lent que l'aval, état partagé entre tâches.

**Hors périmètre** : TLS, HTTP/2, health checks, métriques, équilibrage de
charge. Chacun est un projet en soi et aucun n'apporte de mécanique neuve ici.

## Fiche C — la même chose en `mio` (la variante sozu)

**Objectif** : refaire la boucle de la fiche B sans runtime — l'architecture de
`sozu`. Fonctionnalité identique, mais le registre de `Token`, la machine à
états par connexion et les buffers sont à écrire.

**Pourquoi après B et non à sa place** : avec la version tokio comme référence
fonctionnelle, on ne débogue qu'une chose à la fois, et la comparaison des deux
montre précisément ce que le runtime faisait. C'est à ce moment que le code de
`sozu` devient lisible — l'attaquer d'emblée, c'est trois semaines de `Token`
mal enregistrés sans rien apprendre sur Rust.

**Concepts** : readiness (epoll/kqueue) contre complétion, `WouldBlock` comme
cas nominal, et un `enum` d'états par connexion qui rend les transitions
illégales irreprésentables — le typestate du plan principal, mais sur un objet
qui vit dans une boucle d'événements.

**Hors périmètre** : le modèle multi-process de `sozu` (workers, socket
transmise, reload sans coupure).

## Fiche D — `micro-executor`

**Objectif** : un exécuteur async complet et minuscule — `block_on`, `spawn`,
une file de tâches, un reactor sur `mio`, et un `TcpStream` asynchrone maison.

**Concepts** : écrire des `Future` à la main (sans `async fn`), `Pin` et
`Unpin` — pourquoi ils existent, pas seulement comment les contourner —, la
vtable de `RawWaker`, et le peu d'`unsafe` qui est réellement nécessaire.

**Pourquoi c'est la fiche la plus rentable** : elle supprime définitivement la
magie d'`async`/`await`. Après elle, un `Future` qui ne progresse pas, un
`Waker` perdu ou un `Pin` qui résiste cessent d'être des mystères.

**Prérequis** : les fiches A et B. Écrire un exécuteur avant d'avoir souffert
d'un runtime, c'est résoudre un problème qu'on n'a pas encore rencontré.

## Fiche E — `micro-serde` et sa macro dérivée

**Objectif** : un trait de désérialisation et le `#[derive]` qui l'implémente,
sur un format volontairement trivial (`clé=valeur` par ligne). La macro est le
sujet ; le format n'est qu'un prétexte.

**Concepts** : `syn` et `quote`, la frontière entre macro procédurale et
`macro_rules!`, les erreurs de compilation lisibles
(`syn::Error::to_compile_error`), et le motif visiteur de serde — on comprend
pourquoi `Deserializer` et `Visitor` sont séparés en ayant heurté la raison.

**Utilité dérivée** : `lab-restore` et `lab-doc` reposent sur serde, et la
fiche C du plan principal (`lab-facts-core`) sera « surtout de la
désérialisation ». Savoir ce que `#[derive(Deserialize)]` engendre change la
façon de typer une frontière.

**Hors périmètre** : la sérialisation (le sens aller n'ajoute aucun concept) et
les attributs `#[serde(...)]` au-delà d'un seul — assez pour comprendre le
parsing d'attributs.

## Fiche F — `micro-git` (hors séquence)

**Objectif** : `init`, `hash-object`, `cat-file`, `write-tree`, `commit-tree`,
`log`.

**Concepts** : I/O binaire, zlib (`flate2`), SHA-1, adressage par contenu.
Beaucoup de pratique, peu de mécanique Rust neuve — d'où son rang.

**Pourquoi elle reste listée** : c'est la fiche d'un jour où l'envie est de
*fabriquer* plutôt que de comprendre un concept. Le modèle d'objets sert par
ailleurs au quotidien, le dépôt étant suivi par `jj` par-dessus git.

## Ordre conseillé

**A → B → D**, puis **E** ; **C** quand B fonctionne et que l'envie d'aller au
niveau de `sozu` prend le dessus ; **F** hors séquence.

- **A d'abord** : aucune dépendance, aucune I/O, aucun async — uniquement le
  système de types, qui est ce qui coûte le plus cher à l'apprentissage. Et son
  résultat est réutilisé en B.
- **B ensuite** : le premier vrai async, sur un objet dont la correction
  s'observe depuis l'extérieur (un `curl` répond ou ne répond pas).
- **D après B** : cf. le prérequis de la fiche.
- **E** à n'importe quel moment après A : elle ne dépend d'aucune autre.

Cet ordre tient parce que chaque fiche réutilise la précédente et qu'on ne
débogue jamais deux concepts neufs en même temps.

## Progression supervisée

| Étape | Qui | Contenu | Statut |
|---|---|---|---|
| 0 | assistant | ce document + entrée SUMMARY | fait (2026-10-19) |
| 1 | utilisateur | fiche A, lot 1 : le trait `Parser` et ses tests | à faire |

**Critère d'acceptation des lots** : `cargo fmt` et `cargo clippy` sans
avertissement, `cargo test` vert. Pas de `nix flake check` ici — ces crates
vivent hors du flake, par choix (cf. Règles communes).
