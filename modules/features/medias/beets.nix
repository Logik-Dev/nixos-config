_: {
  flake.modules.nixos.beets =
    { pkgs, ... }:
    let
      beet = import ./lib/_beet-classique.nix { inherit pkgs; };
    in
    {
      environment.systemPackages = [
        pkgs.unflac
        beet.package
      ];
      systemd.tmpfiles.rules = [
        "d /mnt/ultra/beets-classique 2775 logikdev media - -"
        # Deux identités écrivent la DB (`beets` pour l'auto-import,
        # `logikdev` pour l'import `musique`) : sans groupe media inscriptible,
        # SQLite répond « attempt to write a readonly database ». `z` ne
        # corrige que l'existant (no-op si la DB n'existe pas encore).
        "z /mnt/ultra/beets-classique/library.db 0664 - media - -"
        "d /var/log/beets-classique 2775 logikdev media - -"
      ];

      # fetchart + `import -m` dépose les `cover.jpg` en 0600 (repli
      # cross-device de `beets.util.move` via `NamedTemporaryFile`) : Navidrome
      # (`navidrome:media`) répond « permission denied ». Le sweep post-import
      # de `musique-import.nix` couvre les imports ; cette passe root couvre
      # l'existant (restauration, fetchart manuel). Pas de règle tmpfiles `z` :
      # systemd refuse de traverser un changement de propriétaire (« unsafe
      # path transition ») — exactement le cas dossier `beets` sous `classique`
      # logikdev.
      systemd.services.beets-art-perms = {
        description = "Rendre les pochettes de la bibliothèque beets lisibles par Navidrome";
        unitConfig.RequiresMountsFor = [ "/mnt/storage" ];
        wantedBy = [ "multi-user.target" ];
        serviceConfig = {
          Type = "oneshot";
          ProtectSystem = "strict";
          ProtectHome = true;
          NoNewPrivileges = true;
          ReadWritePaths = [ beet.directory ];
        };
        script = ''
          [ -d ${beet.directory} ] || exit 0
          find ${beet.directory} -type f -name 'cover.*' ! -perm -040 -exec chmod g+r {} +
        '';
      };
      backups.sources.beets = {
        paths = [ "/mnt/ultra/beets-classique" ];
        manageService = false; # pas d'unité beets.service
      };
    };
}
