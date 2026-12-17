# Workflows n8n versionnés

Un fichier `.json` par workflow (nom de fichier = ID n8n), exporté par
`n8n export:workflow --backup` depuis l'instance puis commité ici. L'unité n8n
les réimporte à chaque démarrage (`preStart`) et publie les IDs listés dans
`publishedIds` (`modules/features/home/n8n.nix`).

- Capture d'un workflow édité à l'UI : voir `~/Homelab/corpus/archive/n8n-workflows-plan.md` § 4.
- Pas de suppression déclarative : un fichier retiré du repo ne supprime rien
  en base (geste manuel à l'UI).
- Jamais de credentials ici : elles vivent dans la base, chiffrées par la clé
  agenix `n8n-encryption-key`.

Ce README n'est pas un `*.json` : l'import `--separate` l'ignore.
