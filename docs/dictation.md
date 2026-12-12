# Dictée macOS (Handy) — installation et réglages

Handy remplace Wispr Flow/Superwhisper pour dicter dans n'importe quelle app,
y compris Alacritty/zellij pour piloter `opencode` et Claude Code. Tout tourne
en local sur le M4 ; aucun flux audio ne part sur un serveur.

## Installation déclarative

- `modules/features/system/homebrew.nix` : cask `handy` (bundle dans
  `/Applications`).
- `modules/features/tools/dictation.nix` : installe le hook
  `~/Library/Application Support/com.pais.handy/hooks/transcription`.
- `modules/features/tools/lib/handy-transcription.nu` : corrections
  déterministes des termes techniques (Whisper entend mal « opencode »,
  « NixOS », « qBittorrent »…).

Pourquoi le cask et pas `pkgs.handy` : macOS lie les permissions
micro/accessibilité au bundle ; un chemin dans `/nix/store` change à chaque
génération et redemande les autorisations. Le cask garde un chemin stable.

Déploiement : `sudo darwin-rebuild switch --flake .#m4`, puis ouvrir Handy.

## Réglages UI (une fois)

- Autoriser **Microphone** et **Accessibilité**.
- Modèle : **Whisper Large v3 Turbo** (français/anglais, code-switching).
  Parakeet V3 est plus rapide mais l'auto-détection peut basculer FR/EN.
- Langue : **Français** (ou Auto si tu dictes souvent en anglais).
- Raccourci : maintenir **Right Option** (le `Fn` ne marche que sur les
  claviers Apple).
- Paste : **Clipboard (Cmd+V)** ; ne pas utiliser Direct Input (casse l'AZERTY).
- Clipboard : **Don't Modify Clipboard** ; *Append Trailing Space* activé.
- Lancer au login : activé.
- Custom Words : `Handy`, `opencode`, `Claude Code`, `NixOS`, `nix-darwin`,
  `home-manager`, `flake-parts`, `qBittorrent`, `pgBackRest`, `Lidarr`,
  `Navidrome`, `Authelia`, `Tailscale`, `Syncthing`, `WireGuard`, `AirVPN`,
  `MagicDNS`, `PostgreSQL`, `Home Assistant`, `Music Assistant`, `lab-doc`,
  `lab-facts`, `homelab-tools`, `sonicmaster`.
- Debug → **Word Correction Threshold** : `0.12`. Le défaut `0.18`
  transformerait « trafic » en « Traefik » si ce mot était dans la liste
  (Soundex) ; `0.12` garde les jointures utiles (« open code »,
  « home manager ») sans ce faux positif. `Traefik` reste volontairement hors
  Custom Words ; le hook corrige l'orthographe exacte.

## Post-traitement (optionnel)

Le hook Nushell corrige déjà les termes de façon déterministe. Si tu veux en
plus une remise en forme, Handy a un **raccourci dédié** au post-traitement :

- **Apple Intelligence** (macOS 26, M4) : local, zéro configuration.
- **LM Studio** : provider *Custom*, base URL `http://localhost:1234/v1`.
  Prompt à garder conservateur (ne pas reformuler, ne pas traduire).

Pour du code, préférer le hook : un LLM peut réécrire un identifiant.

## Dépannage

- **Rien n'est collé** : vérifier Accessibilité, puis le presse-papier.
- **Le hook ne s'exécute pas** : il doit être exécutable et au bon chemin ;
  tester `printf 'open code' | /nix/store/.../bin/handy-transcription`.
- **Termes mal corrigés** : ajuster la liste dans
  `modules/features/tools/lib/handy-transcription.nu`, puis rebuild.
- **Après une mise à jour de l'app** : les permissions peuvent être à
  re-accorder (Réglages Système → Confidentialité).
