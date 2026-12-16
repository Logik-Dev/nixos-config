## Résumé

<!-- Ce que fait la PR, pourquoi, et le piège ou la décision tranchée. -->

## Documentation

- [ ] `docs/` mis à jour et la page ajoutée/modifiée figure dans `docs/SUMMARY.md`
- [ ] `AGENTS.md` / `docs/opencode-skills.md` mis à jour si le workflow, les commandes ou les agents changent
- [ ] Aucun `docs/` hors `SUMMARY.md` (sinon `checks.docs-coverage` casse le check CI)

## Semis

<!-- Lien vers la spec/ticket du hub semis (ex. S-0005 / T-0021), ou « sans objet ». -->

## Checklist

- [ ] `nix fmt` passé
- [ ] `nix flake check` vert localement (le job `check` de la CI le rejoue)
- [ ] Aucun secret dans le diff ni dans le store Nix
- [ ] Revue de l'agent CI lue (commentaire avec verdict `OK`/`FIX` ; boucle autofix max 3 tours)
- [ ] Label `automerge` posé par l'humain si merge automatique souhaité (check vert + verdict `OK`)
