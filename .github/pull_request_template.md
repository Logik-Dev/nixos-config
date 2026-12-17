## Résumé

<!-- Ce que fait la PR, pourquoi, et le piège ou la décision tranchée. -->

## Documentation

- [ ] Documentation mise à jour dans `~/Homelab/corpus` si nécessaire (la doc Nixos n'est plus dans ce dépôt)
- [ ] `AGENTS.md` ou la fiche/les skills du corpus mis à jour si le workflow, les commandes ou les agents changent
- [ ] Aucun secret en clair, uniquement des références par nom

## Corpus / Kaneo

<!-- Lien vers la spec du corpus (ex. S-0005) et la tâche Kaneo associée, ou « sans objet ». -->

## Checklist

- [ ] `nix fmt` passé
- [ ] `nix flake check` vert localement (le job `check` de la CI le rejoue)
- [ ] Aucun secret dans le diff ni dans le store Nix
- [ ] Revue de l'agent CI lue (commentaire avec verdict `OK`/`FIX` ; boucle autofix max 3 tours)
- [ ] Label `automerge` posé par l'humain si merge automatique souhaité (check vert + verdict `OK`)
