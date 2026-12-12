{ lib, ... }:
{
  # Dictée locale macOS (Handy) : le cask est déclaré dans system/homebrew.nix
  # (bundle stable dans /Applications, donc permissions micro/accessibilité
  # persistantes — contrairement à pkgs.handy dans /nix/store).
  #
  # Handy expose un hook exécuté juste avant le collage : le texte arrive sur
  # stdin, stdout est collé. On y corrige les termes techniques que Whisper
  # entend mal, sans passer par un LLM (déterministe, zéro latence).
  # Réglages UI à faire une fois : modèle Whisper Large v3 Turbo, langue
  # français, raccourci « hold » (Right Option), paste Clipboard, restaurer le
  # presse-papier, lancer au login. Custom Words (mêmes termes que le hook,
  # pour que le modèle les entende mieux) : opencode, Claude Code, NixOS,
  # nix-darwin, home-manager, flake-parts, qBittorrent, pgBackRest, Lidarr,
  # Navidrome, Traefik, Authelia, Tailscale, Syncthing, lab-doc, lab-facts,
  # homelab-tools, sonicmaster.
  flake.modules.homeManager.dictation =
    { pkgs, ... }:
    let
      hook = pkgs.writers.writeNuBin "handy-transcription" (
        builtins.readFile ./lib/handy-transcription.nu
      );
    in
    {
      home.file = lib.mkIf pkgs.stdenv.hostPlatform.isDarwin {
        # writeNuBin produit un paquet : Handy doit exécuter le binaire,
        # pas le dossier de la dérivation.
        "Library/Application Support/com.pais.handy/hooks/transcription".source =
          "${hook}/bin/handy-transcription";
      };
    };
}
